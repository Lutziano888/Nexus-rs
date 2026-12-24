//! The frames (`<iframe>`) of the page on screen: each has a [`Page`] and scripts of its own. They live on the thread
//! of the page's scripts and are reached from there through [`nexus_js::FrameHost`].
//!
//! The window calls [`step`] after anything ran (frames that came, went or want to go somewhere), hands the loads it
//! gets to threads, brings the results back with [`loaded`], and calls [`draw`] before it paints. A frame's picture is
//! part of the page's display list (see `ImageLookup::frame`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_dom::{Document, NodeId};
pub use nexus_js::switches;
use nexus_js::{Js, LayoutOut, MouseKind, VmScripting};
use nexus_net::{Client, ScriptRequest};
use nexus_paint::DisplayList;
use nexus_text::Fonts;

use crate::{document_base, FileLoader, ImageRequest, NetLoader, Page, Probe, ResourceLoader, Target, Update, Url};

/// More frames in a page stay empty.
const MAX_FRAMES: usize = 40;
/// Frames in frames deeper than this stay empty.
const MAX_DEPTH: usize = 4;
/// Documents a frame showed before that scripts may still hold on to.
const KEEP_OLD: usize = 8;
/// A frame that was sent somewhere more often stays where it is.
const MAX_HOPS: u32 = 60;
/// The size of a frame that has no box (yet).
const NO_BOX: (f32, f32) = (300.0, 150.0);

/// What `sandbox` takes away; all false without the attribute.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sandbox {
    on: bool,
    no_scripts: bool,
    own_origin: bool,
    no_forms: bool,
    stay: bool,
}

impl Sandbox {
    fn of(value: Option<&str>) -> Sandbox {
        let Some(value) = value else { return Sandbox::default() };
        let has = |t: &str| value.split_ascii_whitespace().any(|x| x.eq_ignore_ascii_case(t));
        Sandbox {
            on: true,
            no_scripts: !has("allow-scripts"),
            own_origin: !has("allow-same-origin"),
            no_forms: !has("allow-forms"),
            stay: !has("allow-top-navigation"),
        }
    }

    /// Both apply: a frame in a sandbox is in it too.
    fn and(self, o: Sandbox) -> Sandbox {
        Sandbox {
            on: self.on || o.on,
            no_scripts: self.no_scripts || o.no_scripts,
            own_origin: self.own_origin || o.own_origin,
            no_forms: self.no_forms || o.no_forms,
            stay: self.stay || o.stay,
        }
    }
}

/// The attributes that say what a frame shows.
#[derive(Clone, Debug, Default, PartialEq)]
struct Asked {
    src: Option<String>,
    srcdoc: Option<String>,
}

struct Frame {
    id: u32,
    parent: u32,
    /// The `<iframe>` in the parent's document.
    node: NodeId,
    sandbox: Sandbox,
    /// Made by `Box::into_raw`, freed when the frame is. Scripts reach the document through a pointer of their own
    /// while the engine works on the page, so nobody holds a reference across a call into scripts.
    page: Cell<*mut Page>,
    js: RefCell<Option<Js>>,
    /// The number of its realm in nexus-js, once there is one.
    realm: Cell<Option<u32>>,
    asked: RefCell<Option<Asked>>,
    /// The address of the document and the one its origin is taken from.
    url: RefCell<String>,
    site: RefCell<String>,
    referrer: RefCell<String>,
    /// What addresses in an empty document or a `srcdoc` are relative to: the page around it.
    base: RefCell<String>,
    /// The load under way, and where it goes.
    serial: Cell<u64>,
    towards: RefCell<Option<String>>,
    /// Where a script sent it.
    go: RefCell<Option<Go>>,
    /// The `<iframe>` still has to get its `load` event.
    announce: Cell<bool>,
    /// How often its scripts and links sent it somewhere.
    hops: Cell<u32>,
    scroll: Cell<f32>,
    size: Cell<(f32, f32)>,
    /// Its first scripts run: the page itself is at work.
    running: Cell<bool>,
    /// The document changed, or only its picture.
    dirty: Cell<bool>,
    repaint: Cell<bool>,
    picture: RefCell<Option<Arc<DisplayList>>>,
}

impl Drop for Frame {
    fn drop(&mut self) {
        // The scripts hold a pointer to the document: they go first.
        *self.js.borrow_mut() = None;
        // From `Box::into_raw`; nothing else frees it.
        drop(unsafe { Box::from_raw(self.page.get()) });
    }
}

/// A document a frame showed before.
struct Old {
    js: Option<Js>,
    _page: Box<Page>,
}

enum Go {
    To(String),
    Send { url: Url, body: Vec<u8> },
}

/// The page around the frames.
#[derive(Default)]
struct Main {
    url: Option<Url>,
    /// Set while the page's boxes are up to date with its document.
    device: Option<Device>,
}

#[derive(Default)]
struct State {
    main: RefCell<Main>,
    list: RefCell<Vec<Rc<Frame>>>,
    old: RefCell<Vec<Old>>,
    next: Cell<u32>,
    serial: Cell<u64>,
    /// The fonts of the window while scripts may ask for a layout.
    fonts: Cell<Option<*mut Fonts>>,
}

thread_local! {
    /// Never dropped with the thread: the state of V8 that the scripts need for it may be gone by then.
    static STATE: std::mem::ManuallyDrop<State> = std::mem::ManuallyDrop::new(State::default());
}

fn frames() -> Vec<Rc<Frame>> {
    STATE.with(|s| s.list.borrow().clone())
}

fn frame(id: u32) -> Option<Rc<Frame>> {
    STATE.with(|s| s.list.borrow().iter().find(|f| f.id == id).cloned())
}

/// Whether the page on screen has frames.
pub fn any() -> bool {
    STATE.with(|s| !s.list.borrow().is_empty())
}

/// Another page comes on screen (or none): its frames start from nothing.
pub fn begin(page: Option<&Page>) {
    static HOST: Host = Host;
    nexus_js::set_frame_host(&HOST);
    let gone = STATE.with(|s| {
        *s.main.borrow_mut() = Main { url: page.and_then(|p| p.address.clone()), device: page.map(|p| p.device) };
        (std::mem::take(&mut *s.list.borrow_mut()), std::mem::take(&mut *s.old.borrow_mut()))
    });
    drop(gone);
}

/// While it lives, scripts of frames can have their documents laid out with these fonts.
struct Lent(Option<*mut Fonts>);

impl Drop for Lent {
    fn drop(&mut self) {
        STATE.with(|s| s.fonts.set(self.0));
    }
}

/// Runs `f`, in which the scripts of the page may run, with `fonts` at hand for measurements in frames.
pub fn with_fonts<R>(fonts: *mut Fonts, f: impl FnOnce() -> R) -> R {
    let _lent = Lent(STATE.with(|s| s.fonts.replace(Some(fonts))));
    f()
}

impl Frame {
    /// The page of the frame. Callers must not keep it across a call into scripts.
    #[allow(clippy::mut_from_ref)]
    fn page(&self) -> &mut Page {
        // Set at birth, exchanged in `show`, freed in `drop`; used on this thread only, see above.
        unsafe { &mut *self.page.get() }
    }

    /// The document for a call into the frame's scripts.
    fn doc(&self) -> *mut Document {
        unsafe { &raw mut (*self.page.get()).doc }
    }

    fn new(id: u32, parent: u32, node: NodeId, sandbox: Sandbox, device: &Device) -> Frame {
        let mut page = Page::load(b"", None, None, &crate::NoLoader, device);
        page.frame = id;
        let f = Frame {
            id,
            parent,
            node,
            sandbox,
            page: Cell::new(Box::into_raw(Box::new(page))),
            js: RefCell::new(None),
            realm: Cell::new(None),
            asked: RefCell::new(None),
            url: RefCell::new("about:blank".into()),
            site: RefCell::default(),
            referrer: RefCell::default(),
            base: RefCell::default(),
            serial: Cell::new(0),
            towards: RefCell::new(None),
            go: RefCell::new(None),
            announce: Cell::new(false),
            hops: Cell::new(0),
            scroll: Cell::new(0.0),
            size: Cell::new(NO_BOX),
            running: Cell::new(false),
            dirty: Cell::new(true),
            repaint: Cell::new(true),
            picture: RefCell::new(None),
        };
        *f.site.borrow_mut() = f.site_of("about:blank", &site(parent));
        *f.referrer.borrow_mut() = address(parent);
        *f.base.borrow_mut() = around_base(parent);
        f
    }

    /// The address that gives a document at `url` its origin; `from`: that of the document that made it.
    fn site_of(&self, url: &str, from: &str) -> String {
        if self.sandbox.own_origin || url.starts_with("data:") {
            let n = STATE.with(|s| s.serial.replace(s.serial.get() + 1));
            return format!("null:{}-{n}", self.id);
        }
        if url.starts_with("about:") { from.to_owned() } else { url.to_owned() }
    }

    /// The scripts of the document, made when somebody asks for them.
    fn scripts(&self) -> Option<VmScripting> {
        // With a sandbox that lets the page in, there is a window without scripts of its own; otherwise nobody could
        // ever look at one.
        if self.sandbox.no_scripts && self.sandbox.own_origin {
            return None;
        }
        let mut js = VmScripting::for_frame(self.id, self.doc(), &self.site.borrow())?;
        self.realm.set(Some(js.realm()));
        js.set_location(&self.url.borrow());
        Some(js)
    }

    /// Exchanges the document. What scripts of others still hold of the old one lives on for a while.
    fn show(&self, mut page: Page, url: String, site: String) {
        page.frame = self.id;
        let old = self.page.replace(Box::into_raw(Box::new(page)));
        // From `Box::into_raw`, and no longer in the frame.
        let old = Old { js: self.js.borrow_mut().take(), _page: unsafe { Box::from_raw(old) } };
        bury(old);
        self.realm.set(None);
        *self.url.borrow_mut() = url;
        *self.site.borrow_mut() = site;
        self.scroll.set(0.0);
        self.dirty.set(true);
        *self.picture.borrow_mut() = None;
    }

    /// Runs `f` on the scripts, if there are any and they are not running already.
    fn with_js<R>(&self, f: impl FnOnce(&mut Js, &mut Document) -> R) -> Option<R> {
        let mut js = self.js.try_borrow_mut().ok()?;
        // Kept in place by the page until it is exchanged, which waits for the scripts (`js` is borrowed).
        let doc = unsafe { &mut *self.doc() };
        js.as_mut().map(|js| f(js, doc))
    }

    /// Brings styles and boxes up to date.
    fn lay_out(&self, fonts: &mut Fonts) -> LayoutOut {
        let page = self.page();
        if page.restyle_changes(fonts) == Update::Relayout || page.boxes.is_none() {
            page.layout(fonts);
        }
        page.places()
    }

    fn event(&self, target: Option<NodeId>, ty: &str) {
        self.with_js(|js, doc| js.dispatch(doc, target, ty, false, "Event", &[]));
    }
}

fn bury(old: Old) {
    let gone = STATE.with(|s| {
        let mut list = s.old.borrow_mut();
        list.push(old);
        (list.len() > KEEP_OLD).then(|| list.remove(0))
    });
    // Never the scripts that run: only `step` and `loaded` get here, between them.
    drop(gone.map(|o| (o.js, o._page)));
}

fn address(id: u32) -> String {
    if id == 0 {
        return STATE.with(|s| s.main.borrow().url.as_ref().map(ToString::to_string)).unwrap_or_else(|| "about:blank".into());
    }
    frame(id).map(|f| f.url.borrow().clone()).unwrap_or_default()
}

/// What addresses in the document of `id` are relative to, as far as its own address says.
fn around_base(id: u32) -> String {
    let own = address(id);
    match frame(id) {
        Some(f) if own.starts_with("about:") => f.base.borrow().clone(),
        _ => own,
    }
}

fn site(id: u32) -> String {
    if id == 0 { address(0) } else { frame(id).map(|f| f.site.borrow().clone()).unwrap_or_default() }
}

fn depth(id: u32) -> usize {
    std::iter::successors(Some(id), |&i| frame(i).map(|f| f.parent)).take(MAX_DEPTH + 2).count()
}

/// The frame of the `<iframe>` `node` in the document `doc` of `parent`, made if need be.
fn ensure(parent: u32, node: NodeId, doc: &Document) -> Option<Rc<Frame>> {
    if let Some(f) = STATE.with(|s| s.list.borrow().iter().find(|f| f.parent == parent && f.node == node).cloned()) {
        return Some(f);
    }
    if !doc.is_connected(node) || depth(parent) > MAX_DEPTH || STATE.with(|s| s.list.borrow().len()) >= MAX_FRAMES {
        return None;
    }
    let device = STATE.with(|s| s.main.borrow().device)?;
    let around = frame(parent).map(|f| f.sandbox).unwrap_or_default();
    let sandbox = Sandbox::of(doc.attr(node, "sandbox")).and(around);
    let id = STATE.with(|s| {
        s.next.set(s.next.get() + 1);
        s.next.get()
    });
    let device = Device { width: NO_BOX.0, height: NO_BOX.1, ..device };
    let f = Rc::new(Frame::new(id, parent, node, sandbox, &device));
    STATE.with(|s| s.list.borrow_mut().push(f.clone()));
    Some(f)
}

/// Takes the frames away whose element is gone, with those inside them.
fn sweep(doc: &Document) {
    let mut kept: Vec<u32> = vec![0];
    let mut gone = Vec::new();
    // A frame stands behind the one it is in.
    for f in frames() {
        let there = kept.contains(&f.parent)
            && match f.parent {
                0 => doc.is_connected(f.node),
                p => frame(p).is_some_and(|p| p.page().doc.is_connected(f.node)),
            };
        if there { kept.push(f.id) } else { gone.push(f) }
    }
    if gone.is_empty() {
        return;
    }
    STATE.with(|s| s.list.borrow_mut().retain(|f| kept.contains(&f.id)));
    for f in gone {
        if focused() == Some(f.id) {
            FOCUS.with(|c| c.set(None));
        }
        // Its scripts may still be on the stack of what called us; the last owner frees it.
        drop(f);
    }
}

/// Something a frame has to show: [`FrameLoad::run`] gets it on another thread.
pub struct FrameLoad {
    pub frame: u32,
    pub serial: u64,
    what: What,
    device: Device,
    /// The address of the page around it, and those of all pages around it.
    referrer: String,
    around: Vec<String>,
    no_scripts: bool,
}

enum What {
    /// `srcdoc`, with the base address of the page it stands in.
    Html(String, Option<Url>),
    Get(Url),
    Post(Url, Vec<u8>),
}

/// The result of a [`FrameLoad`].
pub struct FrameLoaded {
    pub frame: u32,
    pub serial: u64,
    /// The document with its address; `None`: nothing that can be shown.
    page: Option<Box<(Page, String)>>,
    /// It is something that is left out: the frame takes no room.
    blocked: bool,
}

impl FrameLoad {
    /// Where it goes, for messages.
    pub fn url(&self) -> &str {
        match &self.what {
            What::Html(..) => "about:srcdoc",
            What::Get(u) | What::Post(u, _) => u.as_str(),
        }
    }

    /// Loads it over the network (or from a file, which only pages from files may ask for).
    pub fn run(self, client: &Client) -> FrameLoaded {
        if let What::Get(url) = &self.what
            && url.scheme() == "file"
        {
            return self.run_with(&FileLoader);
        }
        let document = match &self.what {
            What::Html(..) => client.clone(),
            What::Get(url) | What::Post(url, _) => client.for_page(url),
        };
        let loader = NetLoader::new(&document);
        let (url, method, body) = match &self.what {
            What::Html(..) => return self.run_with(&loader),
            What::Get(url) => (url, "GET", Vec::new()),
            What::Post(url, body) => (url, "POST", body.clone()),
        };
        let left_out = |url: &Url| client.ask(url, nexus_net::What::Frame) != nexus_net::Answer::Go;
        if left_out(url) {
            return FrameLoaded { blocked: true, ..self.nothing() };
        }
        let mut headers = vec![("accept".to_owned(), "text/html,*/*;q=0.8".to_owned())];
        if method == "POST" {
            headers.push(("content-type".into(), "application/x-www-form-urlencoded".into()));
        }
        let from = Url::parse(&self.referrer).ok();
        if let Some(from) = from.as_ref().filter(|u| matches!(u.scheme(), "http" | "https") && !(u.scheme() == "https" && url.scheme() == "http")) {
            // Like browsers: the whole address within an origin, else only the origin.
            let mut r = from.clone();
            r.set_fragment(None);
            if from.origin() != url.origin() {
                r.set_path("/");
                r.set_query(None);
            }
            headers.push(("referer".into(), r.into()));
        }
        // A page may not use the user's sessions elsewhere: the site of another domain in a frame gets no cookies.
        if !self.around.iter().all(|a| Url::parse(a).is_ok_and(|a| related(&a, url))) {
            headers.push(("x-nexus-omit-cookies".into(), "1".into()));
        }
        let reply = client.for_browser().send(&ScriptRequest { method: method.into(), url: url.clone(), headers, body });
        let Ok(reply) = reply else { return self.nothing() };
        if reply.url != *url && left_out(&reply.url) {
            return FrameLoaded { blocked: true, ..self.nothing() };
        }
        document.arrived_at(&reply.url);
        let head = |name: &str| reply.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect::<Vec<_>>();
        if !may_be_framed(&reply.url, &head("x-frame-options"), &head("content-security-policy"), &self.around) {
            return self.nothing();
        }
        let kind = head("content-type").first().map(|s| (*s).to_owned());
        self.page_of(&reply.body, kind.as_deref(), reply.url, &loader)
    }

    /// Loads it from `loader` alone.
    pub fn run_with(self, loader: &dyn ResourceLoader) -> FrameLoaded {
        match &self.what {
            What::Html(html, base) => {
                let mut page = Page::load(html.as_bytes(), Some("text/html; charset=utf-8"), base.as_ref(), loader, &self.device);
                self.strip(&mut page);
                FrameLoaded { frame: self.frame, serial: self.serial, page: Some(Box::new((page, "about:srcdoc".into()))), blocked: false }
            }
            What::Get(url) | What::Post(url, _) => match loader.load(url) {
                Some(body) => {
                    let url = url.clone();
                    self.page_of(&body, None, url, loader)
                }
                None => self.nothing(),
            },
        }
    }

    fn nothing(&self) -> FrameLoaded {
        FrameLoaded { frame: self.frame, serial: self.serial, page: None, blocked: false }
    }

    fn strip(&self, page: &mut Page) {
        if self.no_scripts {
            page.scripts.clear();
            page.modules = Default::default();
            page.module_nodes.clear();
        }
    }

    fn page_of(&self, body: &[u8], kind: Option<&str>, url: Url, loader: &dyn ResourceLoader) -> FrameLoaded {
        let mime = kind.and_then(|k| k.split(';').next()).unwrap_or("").trim().to_ascii_lowercase();
        let made;
        let (body, kind) = match mime.as_str() {
            "" | "text/html" | "application/xhtml+xml" => (body, kind),
            m if m.starts_with("image/") => {
                made = format!("<!doctype html><body style=margin:0><img src=\"{}\">", escape(url.as_str()));
                (made.as_bytes(), Some("text/html; charset=utf-8"))
            }
            "text/plain" | "application/json" => {
                made = format!("<!doctype html><pre>{}</pre>", escape(&String::from_utf8_lossy(body)));
                (made.as_bytes(), Some("text/html; charset=utf-8"))
            }
            _ => return self.nothing(),
        };
        let mut page = Page::load(body, kind, Some(&url), loader, &self.device);
        self.strip(&mut page);
        FrameLoaded { frame: self.frame, serial: self.serial, page: Some(Box::new((page, url.into()))), blocked: false }
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// Whether two addresses are of one site: the same scheme, and one host is the other or a part of it. Stricter than
/// browsers, which know the list of public suffixes: `a.example.org` and `b.example.org` count as two.
fn related(a: &Url, b: &Url) -> bool {
    let (Some(x), Some(y)) = (a.host_str(), b.host_str()) else { return a.scheme() == b.scheme() };
    let inside = |x: &str, y: &str| y.contains('.') && x.strip_suffix(y).is_some_and(|r| r.ends_with('.'));
    let bare = |h: &str| h.strip_prefix("www.").unwrap_or(h).to_owned();
    let (x, y) = (bare(x), bare(y));
    a.scheme() == b.scheme() && (x == y || inside(&x, &y) || inside(&y, &x))
}

/// `X-Frame-Options` and `frame-ancestors`: whether the page at `url` wants to be shown inside the pages `around`.
fn may_be_framed(url: &Url, options: &[&str], policies: &[&str], around: &[String]) -> bool {
    let same = |a: &String| Url::parse(a).is_ok_and(|a| a.origin() == url.origin());
    let ancestors: Vec<&str> = policies
        .iter()
        .flat_map(|p| p.split([';', ',']))
        .filter_map(|d| d.trim().split_once(char::is_whitespace).or(Some((d.trim(), ""))))
        .filter(|(name, _)| name.eq_ignore_ascii_case("frame-ancestors"))
        .map(|(_, v)| v.trim())
        .collect();
    if ancestors.is_empty() {
        return options.iter().flat_map(|o| o.split(',')).all(|o| match o.trim().to_ascii_lowercase().as_str() {
            "deny" => false,
            "sameorigin" => around.iter().all(same),
            _ => true,
        });
    }
    ancestors.iter().all(|list| {
        around.iter().all(|a| {
            list.split_ascii_whitespace().any(|s| match s.to_ascii_lowercase().as_str() {
                "'none'" => false,
                "'self'" => same(a),
                s => Url::parse(a).is_ok_and(|a| source_matches(s, &a, url)),
            })
        })
    })
}

/// One source of a policy (`https:`, `*.example.org`, `https://example.org:8443`) against the address `a`.
fn source_matches(source: &str, a: &Url, page: &Url) -> bool {
    if source == "*" {
        return matches!(a.scheme(), "http" | "https");
    }
    if let Some(scheme) = source.strip_suffix(':') {
        return a.scheme() == scheme;
    }
    let (scheme, rest) = source.split_once("://").map_or((page.scheme(), source), |(s, r)| (s, r));
    let host = rest.split('/').next().unwrap_or("");
    let (host, port) = host.rsplit_once(':').map_or((host, None), |(h, p)| (h, Some(p)));
    let port_fits = match port {
        Some("*") => true,
        Some(p) => a.port_or_known_default().is_some_and(|q| q.to_string() == p),
        None => a.port().is_none(),
    };
    let name = a.host_str().unwrap_or("");
    let host_fits = host.strip_prefix("*.").map_or(name == host, |h| name.strip_suffix(h).is_some_and(|r| r.ends_with('.')));
    (a.scheme() == scheme || (scheme == "http" && a.scheme() == "https")) && host_fits && port_fits
}

/// What came of [`step`].
#[derive(Default)]
pub struct Step {
    pub loads: Vec<FrameLoad>,
    /// Something in a frame changed: [`draw`] has work.
    pub changed: bool,
}

/// Looks after the frames of `page`: new and gone ones, new addresses, what their scripts asked for. Cheap without any.
pub fn step(page: &mut Page, fonts: &mut Fonts, scroll: f32) -> Step {
    let mut out = Step::default();
    if (page.doc.frames().is_empty() && !any()) || !crate::script::uses_v8() {
        return out;
    }
    sweep(&page.doc);
    let mut at = 0;
    look(0, &page.doc);
    while let Some(f) = STATE.with(|s| s.list.borrow().get(at).cloned()) {
        look(f.id, &f.page().doc);
        at += 1;
    }
    for f in frames() {
        out.loads.extend(start(&f, page, scroll));
        f.with_js(|js, _| {
            if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
                for line in js.take_console() {
                    eprintln!("js[frame {}]: {line}", f.id);
                }
            }
            if js.take_dirty() {
                f.dirty.set(true);
            }
        });
        out.changed |= f.dirty.get() || f.repaint.get();
    }
    let due: Vec<_> = frames().into_iter().filter(|f| f.announce.take()).collect();
    if !due.is_empty() {
        with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
            for f in due {
                nexus_js::fire(f.parent, f.node, "load");
            }
        }));
        // What the listeners did with their frames.
        let next = step(page, fonts, scroll);
        out.loads.extend(next.loads);
        out.changed |= next.changed;
    }
    out
}

/// The frames in one document: every `<iframe>` has one, and what its attributes ask for is where it goes.
fn look(parent: u32, doc: &Document) {
    for &n in doc.frames() {
        if !doc.is_connected(n) {
            continue;
        }
        let Some(f) = ensure(parent, n, doc) else { continue };
        let asked = Asked { src: doc.attr(n, "src").map(str::to_owned), srcdoc: doc.attr(n, "srcdoc").map(str::to_owned) };
        if f.asked.borrow().as_ref() != Some(&asked) {
            // `loading=lazy` is told by `start`, which leaves this for the next time.
            f.asked.replace(Some(asked));
            *f.go.borrow_mut() = Some(Go::To(String::new()));
        }
    }
}

/// The page and place a frame stands in: the content box of its element there.
fn place(f: &Frame, page: &Page) -> Option<nexus_layout::Rect> {
    let of = |p: &Page| p.boxes.as_ref().and_then(|t| t.box_of(f.node).map(|b| t.get(b).geo.content_box()));
    if f.parent == 0 { of(page) } else { frame(f.parent).and_then(|p| of(p.page())) }
}

/// Where `f` was sent since the last time.
fn start(f: &Rc<Frame>, page: &Page, scroll: f32) -> Option<FrameLoad> {
    // What its own scripts want comes first.
    let own = f.with_js(|js, _| {
        let form = js.take_form();
        (form, js.take_navigation(), js.take_scroll(), js.take_address())
    });
    if let Some((form, nav, to, address)) = own {
        if let Some(form) = form.filter(|_| !f.sandbox.no_forms)
            && let Ok(url) = Url::parse(&form.url)
        {
            *f.go.borrow_mut() = Some(match form.body {
                Some(body) => Go::Send { url, body },
                None => Go::To(form.url),
            });
        } else if let Some(nav) = nav {
            *f.go.borrow_mut() = Some(Go::To(nav));
        }
        if let Some(to) = to {
            scroll_to(f, to);
        }
        if let Some(address) = address {
            *f.url.borrow_mut() = address;
        }
    }
    let first = matches!(&*f.go.borrow(), Some(Go::To(u)) if u.is_empty());
    if first && f.parent == 0 && page.doc.attr(f.node, "loading").is_some_and(|l| l.eq_ignore_ascii_case("lazy")) {
        let near = place(f, page).is_some_and(|r| r.y < scroll + 3.0 * page.viewport.1 && r.y + r.height > scroll - 2.0 * page.viewport.1);
        if !near {
            return None;
        }
    }
    let go = f.go.borrow_mut().take()?;
    let around: Vec<String> = std::iter::successors(Some(f.parent), |&i| frame(i).map(|f| f.parent)).map(site).collect();
    let mut site_from = site(f.parent);
    let mut referrer = address(f.parent);
    if referrer.starts_with("about:") {
        referrer = site_from.clone();
    }
    let what = match go {
        Go::Send { url, body } => {
            referrer = f.url.borrow().clone();
            Some(What::Post(url, body))
        }
        Go::To(url) => {
            // Scripts that send a frame round and round.
            if !url.is_empty() && f.hops.replace(f.hops.get() + 1) >= MAX_HOPS {
                return None;
            }
            let asked = f.asked.borrow().clone().unwrap_or_default();
            let base = parent_base(f, page);
            if let Some(base) = &base {
                *f.base.borrow_mut() = base.to_string();
            }
            if !url.is_empty() {
                // A script or a link inside: `about:blank` then has the origin of the frame itself.
                site_from = f.site.borrow().clone();
                Url::parse(&url).ok().map(What::Get)
            } else if let Some(html) = asked.srcdoc {
                Some(What::Html(html, base))
            } else {
                let src = asked.src.unwrap_or_default();
                let src = src.trim();
                if src.is_empty() { None } else { crate::resolve(base.as_ref(), src).map(What::Get) }
            }
        }
    };
    let here = Url::parse(&site_from).ok();
    let what = what.filter(|w| match w {
        What::Html(..) => true,
        What::Get(u) | What::Post(u, _) => {
            let secure = around.iter().any(|a| a.starts_with("https:"));
            // A page in itself would go on for ever.
            let plain = |u: &str| u.split('#').next().unwrap_or("").to_owned();
            let nested = std::iter::successors(Some(f.parent), |&i| frame(i).map(|f| f.parent)).filter(|&i| plain(&address(i)) == plain(u.as_str())).count();
            nested < 2
                && match u.scheme() {
                    "http" => !secure,
                    "https" | "data" => true,
                    "file" => here.as_ref().is_some_and(|h| h.scheme() == "file"),
                    _ => false,
                }
        }
    });
    let serial = STATE.with(|s| {
        s.serial.set(s.serial.get() + 1);
        s.serial.get()
    });
    f.serial.set(serial);
    let Some(mut what) = what else {
        // Nothing to load: the empty document it has already, or a new one.
        *f.towards.borrow_mut() = None;
        if *f.url.borrow() != "about:blank" {
            let site = f.site_of("about:blank", &site_from);
            f.show(Page::load(b"", None, None, &crate::NoLoader, &f.page().device), "about:blank".into(), site);
        }
        f.announce.set(true);
        return None;
    };
    let mut data = None;
    if let What::Get(u) = &what
        && u.scheme() == "data"
    {
        data = Some(crate::image_service::data_url(u.as_str()).map(|b| String::from_utf8_lossy(&b).into_owned()).filter(|_| u.path().starts_with("text/html")).unwrap_or_default());
        *f.towards.borrow_mut() = Some(u.to_string());
    }
    if let Some(html) = data {
        what = What::Html(html, None);
    } else {
        *f.towards.borrow_mut() = match &what {
            What::Html(..) => Some("about:srcdoc".into()),
            What::Get(u) | What::Post(u, _) => Some(u.to_string()),
        };
    }
    *f.referrer.borrow_mut() = referrer.clone();
    let size = place(f, page).map_or(NO_BOX, |r| (r.width, r.height));
    let device = Device { width: size.0, height: size.1, ..page.device };
    Some(FrameLoad { frame: f.id, serial, what, device, referrer, around, no_scripts: f.sandbox.no_scripts })
}

/// What addresses in the attributes of the `<iframe>` are relative to.
fn parent_base(f: &Frame, page: &Page) -> Option<Url> {
    let own = |p: &Page| document_base(&p.doc, p.address.as_ref()).or_else(|| p.base.clone());
    if f.parent == 0 {
        return own(page);
    }
    let parent = frame(f.parent)?;
    own(parent.page()).or_else(|| parent_base(&parent, page))
}

/// A load is done: the frame shows the document, whose scripts run now. False when the frame is gone or elsewhere.
pub fn loaded(page: &mut Page, fonts: &mut Fonts, done: FrameLoaded) -> bool {
    let Some(f) = frame(done.frame).filter(|f| f.serial.get() == done.serial) else { return false };
    let towards = f.towards.borrow_mut().take().unwrap_or_default();
    let from = site(f.parent);
    let mark = |doc: &mut nexus_dom::Document| match done.blocked {
        true => _ = doc.set_attr(f.node, crate::left_out::BLOCKED, ""),
        false if doc.attr(f.node, crate::left_out::BLOCKED).is_some() => doc.remove_attr(f.node, crate::left_out::BLOCKED),
        false => {}
    };
    if f.parent == 0 { mark(&mut page.doc) } else if let Some(p) = frame(f.parent) { mark(&mut p.page().doc) }
    match done.page {
        Some(new) => {
            let (new, url) = *new;
            let url = if towards.starts_with("data:") { towards } else { url };
            let site = f.site_of(&url, &from);
            f.show(new, url, site);
        }
        None => {
            // What an error page is of is nobody's business: an origin of its own.
            let blank = Page::load(b"", None, None, &crate::NoLoader, &f.page().device);
            let site = f.site_of("data:", &from);
            f.show(blank, "about:blank".into(), site);
        }
    }
    let size = place(&f, page).map_or(NO_BOX, |r| (r.width, r.height));
    f.size.set(size);
    f.page().canvases.source = page.canvases.source.clone();
    f.page().resize(&Device { width: size.0, height: size.1, ..page.device }, fonts);
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
        // Lent by `with_fonts` a line above.
        let fonts = STATE.with(|s| s.fonts.get());
        f.running.set(true);
        let js = fonts.and_then(|fonts| f.page().run_vm(unsafe { &mut *fonts }, true));
        f.running.set(false);
        // Somebody may have reached in before it was there, or it has none.
        if let Some(js) = js {
            *f.js.borrow_mut() = Some(Js::from(js));
        }
    }));
    f.dirty.set(true);
    f.announce.set(true);
    true
}

/// The scripts of the page in frame `id`, for `Page::run_vm`.
pub(crate) fn scripts_for(id: u32) -> Option<VmScripting> {
    frame(id)?.scripts()
}

/// Before the page is painted: sizes, layout and picture of the frames that changed. True when the page must paint.
pub fn draw(page: &mut Page, fonts: &mut Fonts) -> bool {
    if !any() {
        return false;
    }
    let (scale, dark) = (page.device.scale, page.device.dark);
    let list = frames();
    // From outside in: a frame's size comes from the page around it.
    for f in &list {
        let size = place(f, page).map_or(NO_BOX, |r| (r.width, r.height));
        let resized = f.size.replace(size) != size || f.page().device.scale != scale || f.page().device.dark != dark;
        if resized {
            f.page().resize(&Device { width: size.0, height: size.1, ..page.device }, fonts);
        }
        let animating = f.page().animating();
        if animating && f.page().tick_animations(Instant::now()) != Update::None {
            f.dirty.set(true);
        }
        let events = f.page().take_animation_events();
        if !events.is_empty() {
            with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || f.with_js(|js, doc| events.iter().for_each(|e| e.dispatch(js, doc)))));
        }
        if !resized && !f.dirty.get() && f.page().boxes.is_some() {
            continue;
        }
        f.dirty.set(false);
        f.repaint.set(true);
        let (rects, viewport) = f.lay_out(fonts);
        let styles = f.page();
        f.with_js(|js, _| {
            js.set_layout(rects, viewport);
            if js.wants_styles() {
                js.set_styles(styles.style_snapshot());
            }
        });
        if resized {
            with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || f.event(None, "resize")));
        }
    }
    let mut painted = false;
    // From inside out: a frame is part of the picture of the one around it.
    for f in list.iter().rev() {
        if !f.repaint.take() {
            continue;
        }
        f.page().paint(fonts);
        *f.picture.borrow_mut() = None;
        match frame(f.parent) {
            Some(p) => p.repaint.set(true),
            None => painted = true,
        }
    }
    painted
}

/// What the `<iframe>` `node` of frame `parent` shows, for the painter.
pub(crate) fn picture(parent: u32, node: NodeId) -> Option<Arc<DisplayList>> {
    let f = STATE.try_with(|s| s.list.borrow().iter().find(|f| f.parent == parent && f.node == node).cloned()).ok()??;
    if let Some(p) = &*f.picture.borrow() {
        return Some(p.clone());
    }
    let (w, h) = f.size.get();
    let list = Arc::new(f.page().display.as_ref()?.flattened(w, h, f.scroll.get()));
    *f.picture.borrow_mut() = Some(list.clone());
    Some(list)
}

// ---- pictures --------------------------------------------------------------------------------------------------

pub fn image_requests() -> Vec<ImageRequest> {
    frames().iter().flat_map(|f| f.page().image_requests(f.scroll.get())).collect()
}

/// The header result of an image; true when [`draw`] has work.
pub fn image_probed(key: &str, probe: &Probe) -> bool {
    let mut any = false;
    for f in frames() {
        match f.page().image_probed(key, probe.clone()) {
            Update::None => continue,
            Update::Repaint => f.repaint.set(true),
            Update::Relayout => {
                f.page().boxes = None;
                f.dirty.set(true);
            }
        }
        any = true;
    }
    any
}

/// Tells the scripts of the frames which of their pictures arrived.
pub fn tell_loaded_images(page: &mut Page, fonts: &mut Fonts) {
    if !any() {
        return;
    }
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
        for f in frames() {
            for (n, ok) in f.page().take_loaded_images() {
                f.event(Some(n), if ok { "load" } else { "error" });
            }
        }
    }));
}

/// The sizes the pictures in frames are painted at, see [`Page::wanted_sizes_in`].
pub fn wanted_sizes(scale: f32) -> Vec<(Arc<str>, u32, u32)> {
    frames().iter().flat_map(|f| {
        let (from, to) = crate::near(f.scroll.get(), f.size.get().1);
        f.page().wanted_sizes_in(scale, from, to)
    }).collect()
}

/// See [`Page::image_awaited`].
pub fn image_awaited(key: &str) -> bool {
    frames().iter().any(|f| f.page().image_awaited(key))
}

/// See [`Page::images_waiting`].
pub fn images_waiting() -> bool {
    frames().iter().any(|f| f.page().images_waiting())
}

/// Whether scripts in frames drew on their canvases, see [`Page::canvas_changed`].
pub fn canvas_changed() -> bool {
    frames().iter().any(|f| f.page().canvas_changed())
}

/// See [`Page::canvas_busy`].
pub fn canvas_busy() -> bool {
    frames().iter().any(|f| f.page().canvas_busy())
}

/// The bitmaps of the canvases in frames, see [`Page::canvas_frames`]; [`draw`] lays out what must be.
pub fn canvas_frames(has: &dyn Fn(&str) -> bool, wait: bool) -> Vec<(Arc<str>, nexus_image::Bitmap)> {
    let mut out = Vec::new();
    for f in frames() {
        let (new, relayout) = f.page().canvas_frames(has, wait);
        out.extend(new);
        if relayout {
            f.page().boxes = None;
            f.dirty.set(true);
        }
    }
    out
}

/// Whether something in a frame moves by itself.
pub fn animating() -> bool {
    frames().iter().any(|f| f.page().animating())
}

// ---- timers ----------------------------------------------------------------------------------------------------

fn run_timers(budget: Option<Duration>) -> usize {
    let now = Instant::now();
    frames().iter().filter_map(|f| f.with_js(|js, doc| js.run_due_timers_within(doc, now, budget))).sum()
}

fn next_timer(any: bool) -> Option<Instant> {
    let due = |f: &Rc<Frame>| f.js.try_borrow().ok()?.as_ref().and_then(|js| if any { js.next_wakeup() } else { js.next_timer_due() });
    frames().iter().filter_map(due).min()
}

/// When the scripts of the frames are due, for a page without scripts of its own (else the page's know).
pub fn next_wakeup() -> Option<Instant> {
    next_timer(true)
}

/// Runs what is due in the frames of a page without scripts of its own.
pub fn run_due(page: &mut Page, fonts: &mut Fonts, budget: Duration) {
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || run_timers(Some(budget))));
}

// ---- mouse -----------------------------------------------------------------------------------------------------

thread_local! {
    /// The frame that has the keyboard.
    static FOCUS: Cell<Option<u32>> = const { Cell::new(None) };
    /// The frame the mouse is over.
    static HOVER: Cell<Option<u32>> = const { Cell::new(None) };
    /// The frame whose scripts were told last that the mouse is there.
    static MOUSE: Cell<Option<u32>> = const { Cell::new(None) };
}

fn focused() -> Option<u32> {
    FOCUS.with(Cell::get)
}

/// A place in a frame: the element there, in the coordinates of the frame's document.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub frame: u32,
    pub node: NodeId,
    pub x: f32,
    pub y: f32,
    client_y: f32,
}

/// What lies in the frame of the `<iframe>` `node` of `page` at the document position (`x`, `y`).
pub fn hit(page: &Page, node: NodeId, x: f32, y: f32) -> Option<Hit> {
    let (mut parent, mut node, mut x, mut y) = (0, node, x, y);
    let mut found = None;
    loop {
        let f = STATE.with(|s| s.list.borrow().iter().find(|f| f.parent == parent && f.node == node).cloned());
        let Some(f) = f else { return found };
        let Some(at) = place(&f, page) else { return found };
        let (cx, cy) = (x - at.x, y - at.y);
        if cx < 0.0 || cy < 0.0 || cx >= at.width || cy >= at.height {
            return found;
        }
        let (fx, fy) = (cx, cy + f.scroll.get());
        // Where nothing lies the root of the frame's document does.
        let n = f.page().element_at_scrolled(fx, fy, f.scroll.get(), at.height).or_else(|| f.page().doc.find_first("html"));
        let Some(n) = n else { return found };
        found = Some(Hit { frame: f.id, node: n, x: fx, y: fy, client_y: cy });
        (parent, node, x, y) = (f.id, n, fx, fy);
    }
}

/// `:hover` in the frames; true when [`draw`] has work.
pub fn hover(at: Option<Hit>) -> bool {
    let before = HOVER.with(|h| h.replace(at.map(|h| h.frame)));
    let mut changed = false;
    let mut set = |id: u32, node: Option<NodeId>| {
        if let Some(f) = frame(id) {
            let update = f.page().set_hover(node);
            if update == Update::Relayout {
                f.page().boxes = None;
                f.dirty.set(true);
            }
            if update != Update::None {
                f.repaint.set(true);
                changed = true;
            }
        }
    };
    if let Some(b) = before.filter(|&b| at.is_none_or(|h| h.frame != b)) {
        set(b, None);
    }
    if let Some(h) = at {
        set(h.frame, Some(h.node));
    }
    changed
}

/// The mouse pointer over a place in a frame.
pub fn cursor(at: Hit) -> nexus_css::Cursor {
    frame(at.frame).map_or(nexus_css::Cursor::Auto, |f| f.page().cursor_of(at.node))
}

/// The address of the link at a place in a frame.
pub fn link(at: Hit) -> Option<Url> {
    frame(at.frame)?.page().link_of_node(at.node)
}

/// The wheel over a frame: the innermost one that still can scrolls. False: it is the page's turn.
pub fn wheel(page: &mut Page, fonts: &mut Fonts, at: Hit, dy: f32) -> bool {
    let mut id = at.frame;
    while let Some(f) = frame(id) {
        if scroll_to(&f, f.scroll.get() + dy) {
            with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || f.event(None, "scroll")));
            return true;
        }
        id = f.parent;
    }
    false
}

fn scroll_to(f: &Frame, y: f32) -> bool {
    let most = (f.page().content_height() - f.size.get().1).max(0.0);
    let y = y.clamp(0.0, most);
    if f.scroll.replace(y) == y {
        return false;
    }
    f.with_js(|js, _| js.set_scroll(y));
    f.repaint.set(true);
    true
}

/// Tells the scripts of a frame what the mouse did there; see [`Js::mouse`].
fn mouse(page: &mut Page, fonts: &mut Fonts, at: Hit, kind: MouseKind, props: &[(&str, f64)]) -> bool {
    let Some(f) = frame(at.frame) else { return true };
    // Where the mouse is in the window of the frame.
    let props = [props, &[("clientX", f64::from(at.x)), ("clientY", f64::from(at.client_y))]].concat();
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || f.with_js(|js, doc| js.mouse(doc, kind, Some(at.node), &props)))).unwrap_or(true)
}

/// The mouse moved to a place in a frame (or to none): the frame it was in before hears that it left. `props`: what the
/// events carry besides the place.
pub fn mouse_move(page: &mut Page, fonts: &mut Fonts, at: Option<Hit>, kind: MouseKind, props: &[(&str, f64)]) {
    let before = MOUSE.with(|m| m.replace(at.map(|h| h.frame)));
    if let Some(f) = before.filter(|&b| at.is_none_or(|h| h.frame != b)).and_then(frame) {
        with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || f.with_js(|js, doc| js.mouse(doc, MouseKind::Look, None, props))));
    }
    if let Some(at) = at {
        mouse(page, fonts, at, kind, props);
    }
}

/// A click at a place in a frame, as [`hit`] found it: [`mouse_down`] and [`mouse_up`] there.
pub fn click(page: &mut Page, fonts: &mut Fonts, at: Hit) -> Option<Target> {
    let pressed = mouse_down(page, fonts, at, &[("button", 0.0), ("buttons", 1.0), ("detail", 1.0)])?;
    mouse_up(page, fonts, pressed, at, &[("button", 0.0), ("buttons", 0.0), ("detail", 1.0)])
}

/// The mouse button goes down at a place in a frame. What [`mouse_up`] is to be told then; `None` when an open list took
/// the click.
pub fn mouse_down(page: &mut Page, fonts: &mut Fonts, at: Hit, props: &[(&str, f64)]) -> Option<Hit> {
    let f = frame(at.frame)?;
    if let Some(open) = f.page().open_select() {
        // The list takes the click: a row is picked, elsewhere it closes.
        let inside = |r: &nexus_layout::Rect| at.x >= r.x && at.x < r.x + r.width && at.y >= r.y && at.y < r.y + r.height;
        let (row, of) = (open.options.iter().find(|(_, r)| inside(r)).map(|o| o.0), open.node);
        f.page().set_open_select(None);
        f.dirty.set(true);
        if let Some(select) = row.and_then(|o| f.page().choose_option(o)) {
            with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
                f.with_js(|js, doc| {
                    for ty in ["input", "change"] {
                        js.dispatch(doc, Some(select), ty, true, "Event", &[]);
                    }
                })
            }));
        }
        if row.is_some() || of == at.node {
            return None;
        }
    }
    let go_on = mouse(page, fonts, at, MouseKind::Down, props);
    FOCUS.with(|c| c.set(Some(f.id)));
    if !go_on {
        return Some(at);
    }
    let new = f.page().click_focus(at.node);
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || focus(&f, new)));
    if f.page().doc.local_name(at.node) == Some("select") && f.page().doc.attr(at.node, "disabled").is_none() {
        f.page().set_open_select(Some(at.node));
        f.page().boxes = None;
        f.dirty.set(true);
        return None;
    }
    if crate::is_text_control(&f.page().doc, at.node) {
        let head = f.page().caret_at(at.node, at.x, at.y, fonts);
        f.page().caret = Some(crate::Caret { node: at.node, anchor: head, head });
        f.page().boxes = None;
        f.dirty.set(true);
    }
    Some(at)
}

/// The mouse button that went down at `pressed` goes up at `at`: a click where both are. The address the page itself is
/// to go to, if any (a link with `target=_top`).
pub fn mouse_up(page: &mut Page, fonts: &mut Fonts, pressed: Hit, at: Hit, props: &[(&str, f64)]) -> Option<Target> {
    let f = frame(at.frame)?;
    let node = (pressed.frame == at.frame).then(|| crate::click_target(&f.page().doc, pressed.node, at.node)).flatten();
    if !mouse(page, fonts, at, MouseKind::Up, props) {
        return None;
    }
    let node = node?;
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || act(&f, node)))
}

/// What a click on `node` does by itself: sends a form, switches a control or follows a link.
fn act(f: &Rc<Frame>, node: NodeId) -> Option<Target> {
    if let Some(button) = crate::submitter(&f.page().doc, node) {
        return submit(f, button, Some(button));
    }
    if let Some(changed) = crate::activate(&mut f.page().doc, node) {
        f.with_js(|js, doc| js.dispatch(doc, Some(changed), "change", true, "Event", &[]));
        f.dirty.set(true);
        return None;
    }
    let url = f.page().link_of_node(node)?;
    let doc = &f.page().doc;
    let anchor = doc.around(node).into_iter().find(|&n| doc.attr(n, "href").is_some());
    let target = anchor.and_then(|a| doc.attr(a, "target")).unwrap_or("").to_ascii_lowercase();
    send(f, &target, Target::Url(url))
}

/// Moves the focus within the frame and tells its scripts.
fn focus(f: &Frame, new: Option<NodeId>) {
    let old = f.page().focus;
    if old != new {
        f.with_js(|js, doc| js.focus_change(doc, old, new));
        f.page().set_focus(new);
        f.dirty.set(true);
    }
}

// ---- keyboard --------------------------------------------------------------------------------------------------

fn keyboard() -> Option<Rc<Frame>> {
    focused().and_then(frame)
}

/// Closes the open list of a select in the frame with the keyboard; true when there was one.
pub fn close_select() -> bool {
    let Some(f) = keyboard().filter(|f| f.page().open_select().is_some()) else { return false };
    f.page().set_open_select(None);
    f.dirty.set(true);
    true
}

/// Whether the keys go to a frame.
pub fn has_keyboard() -> bool {
    keyboard().is_some()
}

/// The page itself gets the keyboard back: something else in it was clicked, or Tab left the frame.
pub fn blur(page: &mut Page, fonts: &mut Fonts) {
    if let Some(f) = keyboard() {
        with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || focus(&f, None)));
    }
    FOCUS.with(|c| c.set(None));
}

/// Sends `keydown`, `keypress` or `keyup` (`key` and `code` as scripts read them) to the frame with the keyboard; false when a handler called
/// `preventDefault`.
pub fn key(page: &mut Page, fonts: &mut Fonts, ty: &str, (key, code): (&str, &str), props: &[(&str, f64)]) -> bool {
    let Some(f) = keyboard() else { return true };
    let target = f.page().focus.or_else(|| f.page().doc.find_first("body"));
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
        f.with_js(|js, doc| js.dispatch_ex(doc, target, ty, true, "KeyboardEvent", props, &[("key", key), ("code", code)]))
    }))
    .unwrap_or(true)
}

/// The text field with the caret in the frame with the keyboard: whether it has several lines.
pub fn field() -> Option<bool> {
    let f = keyboard()?;
    let caret = f.page().caret?;
    Some(f.page().doc.local_name(caret.node) == Some("textarea"))
}

/// The selected text of that field; a password field gives none away.
pub fn selected_text() -> Option<String> {
    let f = keyboard()?;
    let caret = f.page().caret?;
    let doc = &f.page().doc;
    if doc.attr(caret.node, "type").is_some_and(|t| t.eq_ignore_ascii_case("password")) {
        return None;
    }
    crate::control_value(doc, caret.node)?.get(caret.selection()?).map(str::to_owned)
}

/// Edits that field and tells the scripts of the frame. False: there is nothing to type into.
pub fn edit(page: &mut Page, fonts: &mut Fonts, edit: crate::Edit) -> bool {
    let Some(f) = keyboard() else { return false };
    let Some(caret) = f.page().caret else { return false };
    let Some(out) = crate::edit(&mut f.page().doc, caret.node, caret.anchor, caret.head, edit) else { return false };
    f.page().caret = Some(out.caret);
    if out.text_changed {
        with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
            f.with_js(|js, doc| {
                js.set_selection(Some(out.caret.node), out.caret.anchor, out.caret.head);
                js.dispatch(doc, Some(caret.node), "input", true, "Event", &[]);
            })
        }));
    }
    f.page().boxes = None;
    f.dirty.set(true);
    true
}

/// Enter in a field of one line sends its form.
pub fn enter(page: &mut Page, fonts: &mut Fonts) -> Option<Target> {
    let f = keyboard()?;
    let node = f.page().caret?.node;
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || submit(&f, node, None)))
}

/// Enter or Space on a focused link or control of the frame, which is a click on it. `None`: it is none that takes
/// the key.
pub fn press(page: &mut Page, fonts: &mut Fonts, space: bool) -> Option<Option<Target>> {
    let f = keyboard()?;
    let node = f.page().focus?;
    if f.page().doc.local_name(node) == Some("select") {
        f.page().set_open_select(Some(node));
        f.page().boxes = None;
        f.dirty.set(true);
        return Some(None);
    }
    if !crate::pressed_by(&f.page().doc, node, space) {
        return None;
    }
    Some(with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || {
        let go_on = f.with_js(|js, doc| js.dispatch(doc, Some(node), "click", true, "MouseEvent", &[]));
        if go_on.unwrap_or(true) { act(&f, node) } else { None }
    })))
}

/// Tab inside the frame. False: there is nothing more in this direction, the page goes on.
pub fn tab(page: &mut Page, fonts: &mut Fonts, backward: bool) -> bool {
    let Some(f) = keyboard() else { return false };
    if f.page().boxes.is_none() {
        draw(page, fonts);
        // The window still has to hear of it.
        f.dirty.set(true);
    }
    let order = f.page().boxes.as_ref().map(|t| crate::focus_order(&f.page().doc, t)).unwrap_or_default();
    let at = f.page().focus.and_then(|c| order.iter().position(|&n| n == c));
    let next = match at {
        Some(i) if backward => i.checked_sub(1),
        Some(i) => Some(i + 1),
        None if backward => order.len().checked_sub(1),
        None => Some(0),
    };
    let Some(&next) = next.and_then(|i| order.get(i)) else {
        blur(page, fonts);
        return false;
    };
    with_fonts(fonts, || nexus_js::with_page(&mut page.doc, || focus(&f, Some(next))));
    if crate::is_text_control(&f.page().doc, next) {
        let len = crate::control_value(&f.page().doc, next).map_or(0, |v| v.len());
        f.page().caret = Some(crate::Caret { node: next, anchor: len, head: len });
        f.page().boxes = None;
    }
    true
}

/// Scrolls the frame with the keyboard by so many of its heights and px. False: it is the page's turn.
pub fn scroll(page: &mut Page, fonts: &mut Fonts, heights: f32, px: f32) -> bool {
    let Some(f) = keyboard() else { return false };
    let size = f.size.get().1;
    let at = Hit { frame: f.id, node: f.page().doc.root(), x: 0.0, y: 0.0, client_y: 0.0 };
    wheel(page, fonts, at, heights * size + px)
}

/// Sends the form of `control`; its scripts have their say first.
fn submit(f: &Rc<Frame>, control: NodeId, pressed: Option<NodeId>) -> Option<Target> {
    if crate::invalid_control(f.page(), control).is_some() || f.sandbox.no_forms {
        return None;
    }
    let go = match f.js.try_borrow_mut() {
        Ok(mut js) => js.as_mut().is_none_or(|js| crate::announce_submit(f.page(), js, control)),
        Err(_) => true,
    };
    f.dirty.set(true);
    if !go {
        return None;
    }
    let target = crate::submission(f.page(), control, pressed)?;
    let doc = &f.page().doc;
    let form = doc.around(control).into_iter().find(|&n| doc.local_name(n) == Some("form"));
    let name = form.and_then(|n| doc.attr(n, "target")).unwrap_or("").to_ascii_lowercase();
    send(f, &name, target)
}

/// Where a link or form of frame `f` leads: the frame itself, one around it, or (returned) the page.
fn send(f: &Rc<Frame>, target: &str, to: Target) -> Option<Target> {
    let into = match target {
        "" | "_self" => f.id,
        "_parent" => f.parent,
        // There is one window for a tab: what asks for a new one takes the page's place, as links of the page do.
        _ => 0,
    };
    let Some(g) = frame(into) else { return Some(to).filter(|_| !f.sandbox.stay) };
    let same_page = matches!(&to, Target::Url(u) if u.fragment().is_some() && crate::fragment_only(&Url::parse(&g.url.borrow()).ok()?, u));
    if same_page && let Target::Url(u) = &to {
        let top = u.fragment().and_then(|x| g.page().anchor_top(x)).unwrap_or(0.0);
        *g.url.borrow_mut() = u.to_string();
        g.with_js(|js, doc| js.fragment(doc, u.as_str()));
        scroll_to(&g, top);
        return None;
    }
    *g.go.borrow_mut() = Some(match to {
        Target::Post { url, body } => Go::Send { url, body },
        Target::Url(u) => Go::To(u.into()),
        Target::File(_) => return None,
    });
    None
}

// ---- for the scripts -------------------------------------------------------------------------------------------

struct Host;

impl nexus_js::FrameHost for Host {
    fn frame_of(&self, parent: u32, node: NodeId) -> Option<(u32, Option<String>)> {
        let f = STATE.with(|s| s.list.borrow().iter().find(|f| f.parent == parent && f.node == node).cloned()).or_else(|| {
            let make = |doc: &Document| ensure(parent, node, doc);
            if parent == 0 { nexus_js::with_lent(make).flatten() } else { frame(parent).and_then(|p| make(&p.page().doc)) }
        })?;
        // On its way already, or about to be sent by its attributes.
        let mut to = f.towards.borrow().clone();
        if f.asked.borrow().is_none() {
            let src = |doc: &Document| match (doc.attr(node, "srcdoc"), doc.attr(node, "src")) {
                (None, Some(src)) => crate::resolve(document_base(doc, Url::parse(&site(parent)).ok().as_ref()).as_ref(), src.trim()).map(|u| u.to_string()),
                _ => None,
            };
            to = if parent == 0 { nexus_js::with_lent(src).flatten() } else { frame(parent).and_then(|p| src(&p.page().doc)) };
        }
        Some((f.id, to.filter(|t| t.starts_with("http"))))
    }

    fn realm(&self, id: u32) -> Option<u32> {
        let f = frame(id)?;
        if let Some(r) = f.realm.get() {
            return Some(r);
        }
        let mut js = f.scripts()?;
        js.set_layout(f.page().node_rects(), f.page().viewport);
        // Not yet loaded, there is nothing to wait for: the empty document is complete.
        js.finish_loading(unsafe { &mut *f.doc() });
        let _ = js.take_dirty();
        let realm = js.realm();
        *f.js.borrow_mut() = Some(Js::from(js));
        Some(realm)
    }

    fn parent(&self, id: u32) -> Option<(u32, NodeId)> {
        frame(id).map(|f| (f.parent, f.node))
    }

    fn children(&self, id: u32) -> Vec<u32> {
        let order = |doc: &Document| {
            // The scripts may have added one a moment ago.
            for &n in doc.frames() {
                ensure(id, n, doc);
            }
            let mut list: Vec<_> = frames().into_iter().filter(|f| f.parent == id && doc.is_connected(f.node)).collect();
            if list.len() > 1 {
                let place: Vec<NodeId> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("iframe")).collect();
                list.sort_by_key(|f| place.iter().position(|&n| n == f.node));
            }
            list.iter().map(|f| f.id).collect()
        };
        if id == 0 { nexus_js::with_lent(order).unwrap_or_default() } else { frame(id).map(|f| order(&f.page().doc)).unwrap_or_default() }
    }

    fn navigate(&self, id: u32, url: &str) {
        if let Some(f) = frame(id) {
            *f.go.borrow_mut() = Some(Go::To(url.to_owned()));
        }
    }

    fn layout(&self, id: u32) -> Option<LayoutOut> {
        let f = frame(id)?;
        if f.running.get() {
            return None;
        }
        let fonts = STATE.with(|s| s.fonts.get())?;
        // Lent by `with_fonts` for the time scripts run.
        Some(f.lay_out(unsafe { &mut *fonts }))
    }

    fn answer(&self, id: u32, ask: &nexus_js::Ask) -> Option<nexus_js::Answer> {
        let f = frame(id).filter(|f| !f.running.get())?;
        let fonts = STATE.with(|s| s.fonts.get())?;
        Some(f.page().answer(unsafe { &mut *fonts }, ask))
    }

    fn run_timers(&self, budget: Option<Duration>) -> usize {
        run_timers(budget)
    }

    fn next_timer(&self, any: bool) -> Option<Instant> {
        next_timer(any)
    }

    fn about(&self, id: u32) -> nexus_js::About {
        let Some(f) = frame(id) else { return Default::default() };
        let name = |doc: &Document| doc.attr(f.node, "name").unwrap_or("").to_owned();
        let name = if f.parent == 0 { nexus_js::with_lent(name).unwrap_or_default() } else { frame(f.parent).map(|p| name(&p.page().doc)).unwrap_or_default() };
        let mut referrer = f.referrer.borrow().clone();
        // Like the header: another origin hears only the origin.
        if let (Ok(mut r), Ok(u)) = (Url::parse(&referrer), Url::parse(&f.url.borrow()))
            && matches!(r.scheme(), "http" | "https")
            && u.scheme() != "about"
            && r.origin() != u.origin()
        {
            r.set_path("/");
            r.set_query(None);
            r.set_fragment(None);
            referrer = r.into();
        }
        if !referrer.starts_with("http") {
            referrer.clear();
        }
        let base = if f.url.borrow().starts_with("about:") { f.base.borrow().clone() } else { String::new() };
        nexus_js::About { name, referrer, base, no_scripts: f.sandbox.no_scripts }
    }

    fn may_leave(&self, id: u32) -> bool {
        frame(id).is_none_or(|f| !f.sandbox.stay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_page_says_who_may_frame_it() {
        let page = url("https://a.test/x");
        let own = vec!["https://a.test/".to_owned()];
        let other = vec!["https://b.test/".to_owned()];
        assert!(may_be_framed(&page, &[], &[], &other));
        assert!(!may_be_framed(&page, &["DENY"], &[], &own));
        assert!(may_be_framed(&page, &["SAMEORIGIN"], &[], &own));
        assert!(!may_be_framed(&page, &["SAMEORIGIN"], &[], &other));
        assert!(!may_be_framed(&page, &[], &["default-src *; frame-ancestors 'none'"], &own));
        assert!(may_be_framed(&page, &["DENY"], &["frame-ancestors 'self' https://*.b.test"], &own), "the policy counts, not the old header");
        assert!(may_be_framed(&page, &[], &["frame-ancestors https://*.b.test"], &["https://x.b.test/".to_owned()]));
        assert!(!may_be_framed(&page, &[], &["frame-ancestors https://*.b.test"], &other));
        // All pages around it count, not only the next one.
        assert!(!may_be_framed(&page, &["SAMEORIGIN"], &[], &[own[0].clone(), other[0].clone()]));
    }

    #[test]
    fn a_sandbox_takes_everything_not_allowed() {
        assert_eq!(Sandbox::of(None), Sandbox::default());
        let s = Sandbox::of(Some("allow-scripts"));
        assert!(!s.no_scripts && s.own_origin && s.no_forms && s.stay);
        assert!(Sandbox::default().and(s).own_origin, "a frame in a sandboxed one is sandboxed");
    }

    #[test]
    fn cookies_go_to_the_same_site_only() {
        assert!(related(&url("https://www.a.test/"), &url("https://a.test/")));
        assert!(related(&url("https://a.test/"), &url("https://x.a.test/")));
        assert!(!related(&url("https://a.test/"), &url("https://b.test/")));
        assert!(!related(&url("https://bada.test/"), &url("https://a.test/")));
    }
}

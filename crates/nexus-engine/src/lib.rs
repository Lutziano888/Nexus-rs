//! Nexus engine: loads a page (HTML and its stylesheets), computes styles and lays it out.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nexus_css::{
    compute_styles_indexed, dirty_for_changes, has_changed_nodes, RuleIndex, parse_media_query_list, gone_nodes, recompute_changed, recompute_styles, state_changed_since, Interaction, ComputedStyle, parse_stylesheet, ua_stylesheet, CssRule, Cursor, Device, FontFace, Origin,
    Rgba, StyleMap, Stylesheet,
};
pub use nexus_dom::Document;
use nexus_dom::parse_html_bytes;
use nexus_layout::{build_box_tree_with, layout_with, rebuild_box_tree, BoxKind, BoxTree, Level, Rect, Stale};
use nexus_paint::{build_display_list_with, element_top, inline_rects, hit_test, hit_test_scrolled, DisplayList, ImageLookup, Item, Radii};
use nexus_text::Fonts;
pub use url::Url;

mod activate;
mod anim;
mod canvas;
mod easel;
mod edit;
mod focus;
mod form;
pub mod frames;
mod image_service;
mod late;
mod web_fonts;
mod left_out;
mod select;
mod images;
mod load;
mod media;
mod script;

pub use anim::AnimationEvent;
pub use activate::{activate, click_target, is_clickable, pressed_by};
pub use edit::{control_value, edit, is_text_control, Caret, Edit, Edited, Move};
pub use focus::focus_order;
pub use form::{announce_submit, invalid_control, submission, submitter};
pub use select::OpenSelect;
pub use nexus_dom::NodeId;
pub use nexus_js::{look_while_scripts_run, Js, MouseKind, NetReply, NetRequest, Scripting};
mod nav;
mod shadow_sheets;
mod scroll;
mod srcset;
pub use image_service::{data_url, ImageEvent, ImageService, ImageSource};
pub use media::{release_media_host, MediaHub, MediaTick};
pub use nexus_media::{Frame as VideoFrame, Next as NextPicture, Viewer};
pub use images::{near, ImageRequest, ImageStats, MAX_IMAGES, PageImages, Probe, Update};
pub use late::{Feed, Plan, Wake};
pub use web_fonts::LateFonts;
pub use load::{error_page, escape, load_own, load_target, load_target_early, LoadError, Loaded, NetLoader, Target};
pub use nav::{
    fragment_only, interpret_input, link_allowed, split_fragment, OWN, START, Action, Entry, History, Navigator, Search, Session,
};
pub use nexus_net::Client;
pub use script::{PageScript, When};
pub use scroll::Scroll;
pub use srcset::{parse_srcset, select_image, source_size, Candidate, Descriptor};

/// `@import` nesting deeper than this is ignored.
const MAX_IMPORT_DEPTH: usize = 4;
/// Budget of one page for linked and imported stylesheets: at most this many sheets, this many loads (failed
/// ones included) and this many distinct URLs announced or loaded (bounds the fan-out of hostile pages).
const MAX_SHEETS: usize = 256;

/// Fetches subresources (stylesheets, later images and fonts).
pub trait ResourceLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>>;

    /// Announces URLs that `load` will be asked for next, so a loader can fetch them in parallel.
    fn prefetch(&self, _urls: &[Url]) {}

    /// Like `load` for a script, which may be larger than a stylesheet.
    fn load_script(&self, url: &Url) -> Option<Vec<u8>> {
        self.load(url)
    }

    /// Like `prefetch` for scripts.
    fn prefetch_scripts(&self, urls: &[Url]) {
        self.prefetch(urls);
    }

    /// Announces the stylesheets and classic scripts the page's markup names, before the first of them is asked
    /// for, so a loader can fetch both kinds at once. A loader that cannot need not do anything.
    fn prefetch_page(&self, _sheets: &[Url], _scripts: &[Url]) {}

    /// Starts fetching the scripts that do not stand in the way of the page's first picture and says where they arrive.
    /// `None`: this loader does not do that, and `load_script` is asked for them before the page is there.
    fn fetch_late(&self, _plan: Plan) -> Option<Arc<Feed>> {
        None
    }

    /// Lets the page be shown before its `@font-face` files are here. `None`: they are all asked for with `load` before.
    fn late_fonts(&self) -> Option<LateFonts> {
        None
    }

    /// The client that makes the requests of the page, if it comes from the network: it knows what is left out there.
    fn client(&self) -> Option<nexus_net::Client> {
        None
    }
}

/// Loads nothing: pages render with inline styles only.
pub struct NoLoader;

impl ResourceLoader for NoLoader {
    fn load(&self, _url: &Url) -> Option<Vec<u8>> {
        None
    }
}

/// In-memory resources keyed by absolute URL (for tests).
pub struct MapLoader(pub HashMap<String, Vec<u8>>);

impl ResourceLoader for MapLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        self.0.get(url.as_str()).cloned()
    }
}

/// Resources of a saved corpus page: `url.txt` holds the page URL, `resources.txt`
/// lines `absolute-url<TAB>relative-path`. `Send` and `Sync`: the image service shares it in an `Arc`.
pub struct CorpusLoader {
    files: HashMap<String, PathBuf>,
}

impl CorpusLoader {
    pub fn open(dir: &Path) -> Option<(CorpusLoader, Url)> {
        let base = Url::parse(std::fs::read_to_string(dir.join("url.txt")).ok()?.trim()).ok()?;
        let manifest = std::fs::read_to_string(dir.join("resources.txt")).ok()?;
        let files = manifest
            .lines()
            .filter_map(|line| {
                let (url, path) = line.split_once('\t')?;
                let url = Url::parse(url.trim()).ok()?;
                let rel = Path::new(path.trim());
                // Only plain relative paths inside the corpus directory.
                if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
                    return None;
                }
                Some((url.as_str().to_owned(), dir.join(rel)))
            })
            .collect();
        Some((CorpusLoader { files }, base))
    }

    /// The local file of `url`, if the manifest lists it.
    pub(crate) fn path(&self, url: &Url) -> Option<&Path> {
        self.files.get(url.as_str()).map(PathBuf::as_path)
    }
}

impl ResourceLoader for CorpusLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        std::fs::read(self.path(url)?).ok()
    }
}

/// Reads subresources of a page opened from a file: `file:` URLs from disk, nothing else.
pub struct FileLoader;

impl ResourceLoader for FileLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        if url.scheme() != "file" {
            return None;
        }
        std::fs::read(url.to_file_path().ok()?).ok()
    }
}

/// Wall-clock time of the loading phases, in milliseconds; the layout phases are 0 until
/// [`Page::layout`] runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    /// Fetching the HTML over the network (0 for files).
    pub net_ms: f64,
    pub parse_ms: f64,
    /// Running the page's scripts.
    pub js_ms: f64,
    pub css_ms: f64,
    /// Fetching the `@font-face` files.
    pub fonts_ms: f64,
    pub style_ms: f64,
    /// Building the box tree.
    pub box_ms: f64,
    pub layout_ms: f64,
    /// Building the display list.
    pub paint_ms: f64,
}

/// The scripts a page lets wait: `defer`, modules and `async` do not stand in the way of its first picture.
struct Rest {
    /// `defer` and modules in document order: each waits for those before it.
    parsed: VecDeque<Late>,
    /// `async` ones.
    whenever: Vec<Late>,
    /// `DOMContentLoaded` was sent.
    told: bool,
    /// How many scripts ran before them.
    ran: usize,
    started: Instant,
}

/// A script of [`Rest`].
enum Late {
    Classic(PageScript),
    Module { node: usize, key: String, here: bool },
}

impl Late {
    fn here(&self) -> bool {
        match self {
            Late::Classic(s) => s.here,
            Late::Module { here, .. } => *here,
        }
    }

    fn node(&self) -> usize {
        match self {
            Late::Classic(s) => s.node,
            Late::Module { node, .. } => *node,
        }
    }
}

/// A font file a page brought with `@font-face`, with the family and descriptors it stands for.
#[derive(Clone)]
pub struct PageFont {
    pub family: Arc<str>,
    pub weight: u16,
    pub italic: bool,
    /// The rule's `unicode-range`; empty for every code point.
    pub ranges: Vec<(u32, u32)>,
    pub data: Vec<u8>,
}

/// A loaded page: DOM, author stylesheets (cascade order), computed styles and, after
/// [`Page::layout`], its boxes.
pub struct Page {
    pub doc: Document,
    pub styles: StyleMap,
    /// Author stylesheets in cascade order; the UA sheet comes before them.
    pub stylesheets: Vec<Stylesheet>,
    /// The rules of the sheets above, ready to match, with the device they were picked for; `None` until a styling
    /// needs them and after the sheets changed.
    rules: Option<(Device, RuleIndex)>,
    /// What the interaction state was when `styles` were computed.
    styled_ix: Option<Interaction>,
    /// What changed in the document since `boxes` were made.
    stale: Stale,
    /// Where each of `stylesheets` came from (document order), so `<style>`s the scripts add, change or remove can
    /// be picked up again without loading the linked sheets a second time.
    sheet_sources: Vec<SheetSource>,
    /// What the document's sheets, the device and the base address were when the sheets were last picked up.
    sheets_seen: Option<(u64, Device, Option<Url>)>,
    /// Advertising and the like that is not shown: its sheets come after `stylesheets`.
    left_out: left_out::LeftOut,
    /// The sheets inside shadow trees.
    shadow_sheets: shadow_sheets::ShadowSheets,
    /// The `@font-face` files of the page, registered in [`Page::layout`].
    pub page_fonts: Vec<PageFont>,
    /// Those that come once some text needs them.
    late_fonts: Option<web_fonts::Desk>,
    pub timings: Timings,
    /// Width and height of the viewport, from the device the page was loaded for.
    pub viewport: (f32, f32),
    /// The laid-out box tree; `None` before [`Page::layout`].
    pub boxes: Option<BoxTree>,
    /// The device the styles were last computed for.
    pub device: Device,
    /// The display list; `None` before [`Page::paint`].
    pub display: Option<Arc<DisplayList>>,
    /// The list of before the latest layout, for [`Page::take_painted`].
    outdated: Option<Arc<DisplayList>>,
    /// How often [`Page::layout`] has run.
    pub layout_count: u32,
    /// What changed in the boxes since [`Page::paint`]: see [`Page::unpainted`].
    unpainted: Update,
    /// The boxes are those of the current styles (a restyle that did not say otherwise has been laid out).
    boxes_current: bool,
    /// The address of the page itself: what its scripts see as `location` and what its origin is.
    pub address: Option<Url>,
    /// The `#part` it was opened with (without the `#`), for `location`; set before its scripts start.
    pub fragment: Option<String>,
    /// The number of the frame it is shown in; 0 for a page of its own.
    pub(crate) frame: u32,
    /// The document base URL (the first `<base href>`, else the page URL), for resolving links.
    pub base: Option<Url>,
    /// The page's images: chosen sources, requests and what their headers said.
    pub images: PageImages,
    /// The page's `<video>` and `<audio>` players (shared with the scripts, which reach them through `__media`).
    pub media: Arc<Mutex<MediaHub>>,
    pub(crate) canvases: canvas::CanvasHub,
    /// The text of the page's classic scripts, fetched but not run yet: see [`Page::run_scripts`].
    pub scripts: Vec<PageScript>,
    /// What is left to run once the page was painted: see [`Page::start_scripts`].
    rest: Option<Rest>,
    /// Nobody saw or asked for the styles so far, so no transition starts from them.
    unseen: bool,
    /// The page's module scripts and what they import.
    pub modules: nexus_js::ModuleSet,
    /// The arena index of the element of each entry of `modules`.
    pub module_nodes: Vec<usize>,
    /// The scripts still on their way when the page was loaded arrive here.
    feed: Option<Arc<Feed>>,
    /// The module scripts among them.
    late_modules: HashSet<String>,
    /// The element with the focus (`:focus`, `:focus-visible`, `:focus-within`); set by the window on a click.
    pub focus: Option<NodeId>,
    /// The element under the mouse (`:hover`) and the one being pressed (`:active`); see [`Page::set_hover`].
    hover: Option<NodeId>,
    active: Option<NodeId>,
    /// The focused text control with the caret and the selection's anchor; set by the window.
    pub caret: Option<Caret>,
    /// Where the caret goes in the picture, from the last layout: its rect and color.
    caret_paint: Option<(Rect, Rgba)>,
    /// Where the selection is painted, from the last layout.
    selection_paint: Option<SelectionPaint>,
    /// The `select` whose list is open (set by the window); the layout builds the list.
    select_node: Option<NodeId>,
    /// The open list with its rows, from the last layout.
    open_select: Option<OpenSelect>,
    /// The picture of the open list, painted over the page.
    select_display: Option<DisplayList>,
    /// Running transitions.
    anim: anim::Animator,
    /// Tells this page from others, so that [`Fonts`] holds the `@font-face` faces of the laid out page only.
    id: u64,
}

fn ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Diagnostics: with `NEXUS_PERF=1`, writes how long a step of the work took since `t` to stderr, with the time
/// since the first such line.
pub fn perf(t: Instant, what: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    if let Some(start) = ON.get_or_init(|| std::env::var_os("NEXUS_PERF").map(|_| Instant::now())) {
        eprintln!("perf: {:8.3} s  {:7.1} ms  {what}", start.elapsed().as_secs_f64(), ms_since(t));
    }
}

impl Page {
    pub fn load(
        html: &[u8],
        content_type: Option<&str>,
        base_url: Option<&Url>,
        loader: &dyn ResourceLoader,
        device: &Device,
    ) -> Page {
        nexus_js::set_prefers_dark(device.dark);
        let t = Instant::now();
        let mut doc = parse_html_bytes(html, content_type);
        doc.adopt_shadow_roots();
        script::drop_noscript_content(&mut doc);
        let parse_ms = ms_since(t);
        perf(t, format_args!("load: parsed ({} bytes)", html.len()));

        let t = Instant::now();
        let (mut modules, feed, late_modules);
        {
            let base = document_base(&doc, base_url);
            modules = script::module_scripts(&doc, base.as_ref());
            let plan = script::late_plan(&doc, base.as_ref(), &modules);
            late_modules = plan.modules().map(str::to_owned).collect();
            feed = if plan.wanted.is_empty() { None } else { loader.fetch_late(plan) };
            loader.prefetch_page(&linked_sheets(&doc, base.as_ref(), device), &script::classic_script_urls(&doc, base.as_ref(), feed.is_some()));
        }
        let scripts = script::collect_scripts(&doc, document_base(&doc, base_url).as_ref(), loader, feed.is_some());
        perf(t, format_args!("load: {} scripts here", scripts.len()));
        let t_modules = Instant::now();
        if feed.is_none() {
            modules.fetch(loader);
        }
        let script::ModuleScripts { set: modules, nodes: module_nodes, .. } = modules;
        perf(t_modules, format_args!("load: {} modules here", modules.entries.len()));
        let js_ms = ms_since(t);

        let t = Instant::now();
        let base = document_base(&doc, base_url);
        let sheet_sources = collect_stylesheets(&doc, base.as_ref(), loader, device);
        let left_out = left_out::LeftOut::new(loader.client(), &doc);
        let mut stylesheets: Vec<Stylesheet> = sheet_sources.iter().flat_map(|s| s.sheets.iter().cloned()).collect();
        stylesheets.extend(left_out.sheets.iter().cloned());
        let css_ms = ms_since(t);
        perf(t, format_args!("load: {} sheets here", stylesheets.len()));

        let t = Instant::now();
        let mut late_fonts = loader.late_fonts().map(web_fonts::Desk::new);
        let page_fonts = match &mut late_fonts {
            Some(desk) => {
                desk.add(&all_font_faces(&stylesheets, device), base.as_ref());
                Vec::new()
            }
            None => load_fonts(&stylesheets, base.as_ref(), loader, device),
        };
        let fonts_ms = ms_since(t);
        perf(t, format_args!("load: {} fonts here", page_fonts.len()));

        let t = Instant::now();
        for s in &sheet_sources {
            if doc.local_name(s.el) == Some("link") {
                doc.set_link_state(s.el, if s.sheets.is_empty() { nexus_dom::LinkState::Failed } else { nexus_dom::LinkState::Loaded });
            }
        }
        let mut shadow_sheets = shadow_sheets::ShadowSheets::default();
        shadow_sheets.refresh(&doc, device, base.as_ref());
        let mut rules = None;
        let index = rule_index(&mut rules, &doc, &stylesheets, device);
        let mut styles = compute_styles_indexed(&doc, index, &shadow_sheets.scopes, device, Interaction::default());
        // The next restyle goes on from these styles.
        doc.track_changes();
        let mut anim = anim::Animator::new();
        // What the page starts with: no transition leads to it.
        anim.update(&mut styles, Instant::now(), false, &doc, &[&stylesheets, &shadow_sheets.keyframes], device);
        let style_ms = ms_since(t);
        perf(t, format_args!("load: styled"));
        if let Some(desk) = &mut late_fonts {
            desk.ask(desk.needed(&doc, &styles));
        }
        let images = PageImages::new(&doc, base_url, base.as_ref(), device, &styles);
        let id = PAGE_IDS.fetch_add(1, Ordering::Relaxed);
        if let Some(desk) = late_fonts.as_ref().filter(|d| d.loading()) {
            let t = Instant::now();
            desk.wait(FONTS_WAIT);
            perf(t, format_args!("load: waited for fonts"));
        }

        Page {
            doc,
            styles,
            stylesheets,
            rules,
            styled_ix: Some(Interaction::default()),
            stale: Stale::default(),
            unseen: false,
            rest: None,
            fragment: None,
            sheet_sources,
            sheets_seen: None,
            left_out,
            shadow_sheets,
            page_fonts,
            late_fonts,
            timings: Timings { parse_ms, js_ms, css_ms, fonts_ms, style_ms, ..Timings::default() },
            viewport: (device.width, device.height),
            boxes: None,
            device: *device,
            display: None,
            outdated: None,
            layout_count: 0,
            unpainted: Update::None,
            boxes_current: false,
            address: base_url.cloned(),
            frame: 0,
            base,
            images,
            media: Arc::new(Mutex::new(MediaHub::new(id))),
            canvases: canvas::CanvasHub::new(id),
            scripts,
            modules,
            module_nodes,
            feed,
            late_modules,
            focus: None,
            hover: None,
            active: None,
            caret: None,
            caret_paint: None,
            selection_paint: None,
            select_node: None,
            open_select: None,
            select_display: None,
            anim,
            id,
        }
    }

    /// The display list painted last, also if a layout has dropped it since: a frame that shows it can be compared
    /// with the next one.
    pub fn take_painted(&mut self) -> Option<Arc<DisplayList>> {
        self.display.take().or_else(|| self.outdated.take())
    }

    /// Has `fonts` hold the faces the page brought along.
    fn use_fonts(&mut self, fonts: &mut Fonts) {
        let new = if self.frame == 0 { fonts.begin_page(self.id) } else { fonts.begin_page_beside(self.id) };
        if new {
            for f in &self.page_fonts {
                fonts.add_face(&f.family, f.weight, f.italic, f.ranges.clone(), f.data.clone());
            }
        }
        if let Some(desk) = &mut self.late_fonts {
            desk.tell(fonts, new);
        }
    }

    /// Has the fonts fetched that some text turned out to need.
    fn ask_fonts(&mut self, fonts: &mut Fonts) {
        if let Some(desk) = &mut self.late_fonts {
            desk.ask(fonts.take_asked());
        }
    }

    /// Brings the fonts that came since (see [`load_target_early`]) into the page: [`Update::Repaint`] if it was laid
    /// out again with them.
    pub fn take_fonts(&mut self, js: Option<&mut Js>, fonts: &mut Fonts) -> Update {
        let Some(desk) = &mut self.late_fonts else { return Update::None };
        let came = desk.take();
        if came.over.is_empty() && came.overdue.is_empty() {
            return Update::None;
        }
        self.use_fonts(fonts);
        for f in came.fonts {
            fonts.add_face(&f.family, f.weight, f.italic, f.ranges.clone(), f.data.clone());
            self.page_fonts.push(f);
        }
        fonts.end_promises(|face| came.over.contains(&face));
        fonts.show_waiting(|face| came.overdue.contains(&face));
        let shown = self.boxes.is_some();
        if shown {
            let t = Instant::now();
            self.restyle_changes(fonts);
            let units = self.shadow_sheets.scopes.units.clone();
            if units.measure_again(|style| nexus_layout::font_measure(fonts, style)) {
                let ix = self.interaction();
                let index = rule_index(&mut self.rules, &self.doc, &self.stylesheets, &self.device);
                let scopes = &self.shadow_sheets.scopes;
                scopes.memory.forget();
                self.styles = compute_styles_indexed(&self.doc, index, scopes, &self.device, ix);
                self.anim.update(&mut self.styles, Instant::now(), false, &self.doc, &[&self.stylesheets, &self.shadow_sheets.keyframes], &self.device);
                self.stale.everything();
            }
            self.layout(fonts);
            perf(t, format_args!("fonts that came: {}", came.over.len()));
        }
        if let Some(Js::Vm(js)) = js {
            if shown {
                js.set_layout(self.node_rects(), self.viewport);
            }
            if self.late_fonts.as_ref().is_some_and(|d| !d.loading()) {
                self.live(fonts, &mut |_| (), |doc| js.fonts_done(doc));
            }
        }
        if shown { Update::Repaint } else { Update::None }
    }

    /// Measures the fonts that `ch` and `ex` were used with for the first time and computes the styles again; false if
    /// there are none.
    fn learn_font_units(&mut self, fonts: &mut Fonts) -> bool {
        let units = self.shadow_sheets.scopes.units.clone();
        if !units.learn(|style| nexus_layout::font_measure(fonts, style)) {
            return false;
        }
        let t = Instant::now();
        let ix = self.interaction();
        let mut users = units.take_users();
        let same_rules = self.rules.as_ref().is_some_and(|(d, _)| *d == self.device);
        // The root's font size is what `rem` is.
        let everywhere = users.iter().any(|&n| self.doc.parent_element(n).is_none()) || forced_full_restyle();
        let index = rule_index(&mut self.rules, &self.doc, &self.stylesheets, &self.device);
        let scopes = &self.shadow_sheets.scopes;
        if everywhere || !same_rules || self.styles.len() != self.doc.len() {
            self.styles = compute_styles_indexed(&self.doc, index, scopes, &self.device, ix);
            perf(t, format_args!("styles again for ch and ex"));
            return true;
        }
        // What moves holds its animated value; the animator wants the cascade's.
        users.extend(self.anim.nodes());
        self.styles = recompute_changed(&self.doc, index, scopes, &self.device, ix, &self.styles, &users, &[]);
        if restyle_check() {
            scopes.memory.forget();
            let full = compute_styles_indexed(&self.doc, index, scopes, &self.device, ix);
            report_differences(&self.doc, &self.styles, &full, users.len());
        }
        perf(t, format_args!("styles again for ch and ex ({} elements)", users.len()));
        true
    }

    /// Builds the box tree with `fonts` and lays it out in the viewport. The display list no longer matches
    /// the boxes and is dropped: call [`Page::paint`] next.
    pub fn layout(&mut self, fonts: &mut Fonts) {
        self.use_fonts(fonts);
        // What the styles were computed without: `ch` and `ex` of fonts met for the first time.
        if self.learn_font_units(fonts) {
            self.anim.update(&mut self.styles, Instant::now(), false, &self.doc, &[&self.stylesheets, &self.shadow_sheets.keyframes], &self.device);
        }
        let t = Instant::now();
        let states = self.layout_states();
        if self.doc.has_changes() {
            // The boxes are asked for before the styles.
            self.stale.everything();
        }
        let mut tree = rebuild_box_tree(&self.doc, &self.styles, fonts, &states, self.boxes.take(), &std::mem::take(&mut self.stale));
        self.ask_fonts(fonts);
        self.timings.box_ms = ms_since(t);
        perf(t, format_args!("boxes ({} of {} taken over)", tree.taken_over(), tree.boxes.len()));

        let t = Instant::now();
        nexus_layout::layout(&mut tree, self.viewport.0, self.viewport.1);
        self.timings.layout_ms = ms_since(t);
        perf(t, format_args!("layout ({} of {} boxes)", tree.layout_work(), tree.boxes.len()));
        // `NEXUS_LAYOUT_CHECK=1`: build and lay out a second tree without reusing anything, within the layout or from the one before, and report what differs.
        if std::env::var_os("NEXUS_LAYOUT_CHECK").is_some() {
            let mut plain = build_box_tree_with(&self.doc, &self.styles, fonts, &states);
            layout_with(&mut plain, self.viewport.0, self.viewport.1, false);
            let made = |t: &BoxTree| -> Vec<String> {
                let boxes = t.boxes.iter().map(|b| format!("{:?}", (b.source, &b.kind, b.level, &b.children, b.marker, b.item, b.control)));
                let texts = t.inlines.iter().map(|c| format!("{:?}", (c.carried, &c.text, c.items.len(), &c.runs)));
                boxes.chain(texts).chain(t.inline_boxes.iter().map(|b| format!("{:?}", (b.source, b.metrics, b.parent)))).collect()
            };
            let (a, b) = (made(&tree), made(&plain));
            if let Some(i) = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)) {
                eprintln!("boxes check: {i} of {}/{}: {:?} / {:?}", a.len(), b.len(), a.get(i), b.get(i));
            }
            if let Some((a, _)) = tree.boxes.iter().zip(&plain.boxes).find(|(a, b)| a.style != b.style) {
                eprintln!("boxes check: another style for {:?}", a.source);
            }
            let wrong = (0..tree.boxes.len().min(plain.boxes.len()))
                .filter(|&i| format!("{:?}", tree.boxes[i].geo) != format!("{:?}", plain.boxes[i].geo))
                .collect::<Vec<_>>();
            let lines = tree.inlines.iter().zip(&plain.inlines).filter(|(a, b)| format!("{:?}{:?}", a.lines, a.frags) != format!("{:?}{:?}", b.lines, b.frags)).count();
            eprintln!("layout check: {} boxes, {} different, {} text blocks different", tree.boxes.len(), wrong.len(), lines);
            for &i in wrong.iter().take(3) {
                eprintln!("  box {i} {:?}: {:?} / {:?}", tree.boxes[i].source, tree.boxes[i].geo, plain.boxes[i].geo);
            }
        }
        self.boxes = Some(tree);
        self.outdated = self.display.take().or(self.outdated.take());
        self.layout_count += 1;
        self.unpainted = Update::Relayout;
        self.boxes_current = true;
        self.images.invalidate();
        // The caret, the selection and the open select list follow the text and the boxes.
        self.caret_paint = self.caret_position(fonts);
        self.selection_paint = self.selection_rects(fonts);
        self.open_select = None;
        self.select_display = None;
        if let Some(node) = self.select_node {
            if let Some(tree) = self.boxes.as_ref() {
                if let Some((open, list)) = select::build(&self.doc, tree, node, fonts) {
                    self.open_select = Some(open);
                    self.select_display = Some(list);
                }
            }
        }
    }

    /// What the layout builds the replaced boxes of images and videos from.
    fn layout_states(&self) -> nexus_layout::ImageStates {
        let mut states = self.images.states();
        self.media.lock().unwrap_or_else(|e| e.into_inner()).extend_states(&mut states);
        self.canvases.extend_states(&mut states);
        states
    }

    /// Makes the scripts of this thread reach the players of this page (call before running a script of the page).
    pub fn media_install(&self) {
        let host: Arc<Mutex<dyn nexus_js::MediaHost>> = self.media.clone();
        nexus_js::set_media_host(Some(host));
    }

    /// Where the media files of the page may come from (the same as for its images).
    pub fn set_media_source(&mut self, source: ImageSource) {
        self.canvases.source = source.clone();
        self.media.lock().unwrap_or_else(|e| e.into_inner()).set_source(source);
    }

    /// Whether a script waits for a picture that [`Page::image_requests`] was not asked for yet.
    pub fn images_waiting(&self) -> bool {
        self.images.loose_waiting()
    }

    /// Whether a script waits for the picture `key` without it being in the document.
    pub fn image_awaited(&self, key: &str) -> bool {
        self.images.awaited(key)
    }

    /// Whether the scripts drew on a canvas since the last [`Page::canvas_frames`].
    pub fn canvas_changed(&self) -> bool {
        self.canvases.changed()
    }

    /// Whether what the scripts drew on a canvas is not there yet: another thread draws it.
    pub fn canvas_busy(&self) -> bool {
        self.canvases.busy()
    }

    /// The bitmaps of the canvases that changed or that `has` does not hold, by their keys; true if the page must be
    /// laid out to show one of them for the first time. Without `wait` those that are [`Page::canvas_busy`] come later.
    pub fn canvas_frames(&mut self, has: &dyn Fn(&str) -> bool, wait: bool) -> (Vec<(Arc<str>, nexus_image::Bitmap)>, bool) {
        (self.canvases.frames(has, wait), std::mem::take(&mut self.canvases.relayout))
    }

    /// Starts the players of the `<video>` and `<audio>` elements the document names (throttled; `force` always).
    pub fn media_scan(&self, force: bool) {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).scan(&self.doc, self.base.as_ref(), force);
    }

    /// The pictures and events due now, see [`MediaTick`].
    pub fn media_tick(&self) -> MediaTick {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).tick()
    }

    /// The one video that plays now (the key of its picture), see [`MediaHub::moving`].
    pub fn media_moving(&self) -> Option<Arc<str>> {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).moving()
    }

    /// Who shows the pictures of the video `key`, see [`MediaHub::view_pictures`].
    pub fn media_view(&self, key: &str) -> Option<nexus_media::Viewer> {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).view_pictures(key)
    }

    /// Whether a player is playing or loading (the window keeps ticking).
    pub fn media_busy(&self) -> bool {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).busy()
    }

    /// A click on the `<video>`/`<audio>` at `node` (or below it) at the document position `x`, `y`: play, pause,
    /// seek or mute as the controls say. True if the player took the click.
    pub fn media_click(&self, node: NodeId, x: f32, y: f32) -> bool {
        let Some(tree) = &self.boxes else { return false };
        for n in self.doc.around(node) {
            if matches!(self.doc.local_name(n), Some("video" | "audio")) {
                let Some(id) = tree.box_of(n) else { return false };
                let content = tree.get(id).geo.content_box();
                return self.media.lock().unwrap_or_else(|e| e.into_inner()).click(n, content, x, y);
            }
        }
        false
    }

    /// Builds the display list from the laid-out boxes; does nothing before [`Page::layout`].
    pub fn paint(&mut self, fonts: &Fonts) {
        self.settle_pictures();
        let Some(tree) = &self.boxes else { return };
        self.unpainted = Update::None;
        let t = Instant::now();
        let mut list = {
            let media = self.media.lock().unwrap_or_else(|e| e.into_inner());
            build_display_list_with(&self.doc, tree, fonts, &MediaLookup { images: &self.images, media: &media, frame: self.frame })
        };
        // The selection lies under the text of its field; the caret is a hairline over it.
        if let Some(selection) = &self.selection_paint {
            let at = list.items.iter().position(|item| match item {
                Item::Text { x, y, .. } => {
                    *y >= selection.content.y - 1.0
                        && *y <= selection.content.y + selection.content.height + 1.0
                        && *x >= selection.content.x - 1.0
                        && *x <= selection.content.x + selection.content.width + 1.0
                }
                _ => false,
            });
            if let Some(at) = at {
                for (i, (rect, color)) in selection.rects.iter().enumerate() {
                    list.items.insert(at + i, Item::Rect { rect: *rect, color: *color, radii: Radii::default() });
                    list.bounds.insert(at + i, *rect);
                }
            }
        }
        if let Some((rect, color)) = self.caret_paint {
            list.push(Item::Rect { rect, color, radii: Radii::default() });
        }
        // An open select list lies over the page.
        if let Some(display) = &self.select_display {
            list.append(display.clone());
        }
        self.display = Some(Arc::new(list));
        self.timings.paint_ms = ms_since(t);
        perf(t, format_args!("display list"));
    }

    /// Runs the page's scripts (once, on the thread that keeps the returned realm for events and timers), then
    /// restyles for what they changed. `None` when the page has no script. The scripts are dropped afterwards.
    pub fn run_scripts(&mut self) -> Option<nexus_js::Scripting> {
        let scripts = std::mem::take(&mut self.scripts);
        let modules = std::mem::take(&mut self.modules);
        let t = Instant::now();
        let js = script::run_scripts(&mut self.doc, scripts, modules, self.base.as_ref());
        self.timings.js_ms += ms_since(t);
        // Styles are only computed again when a script changed the document.
        let mut js = js;
        if js.as_mut().is_some_and(nexus_js::Scripting::take_dirty) || script::uses_vm() {
            self.restyle_quiet();
        }
        js
    }

    /// Like [`Page::run_scripts`], but on the Nexus engine (`NEXUS_ENGINE=vm`) the scripts see the layout: it is
    /// computed before the scripts run and again whenever they changed the document, so `getBoundingClientRect` and
    /// `offsetWidth` answer with real boxes. Falls back to [`Page::run_scripts`] for the other engine.
    pub fn run_scripts_with_layout(&mut self, fonts: &mut Fonts) -> Option<nexus_js::Scripting> {
        if !script::uses_vm() {
            return self.run_scripts();
        }
        let _ = self.run_vm(fonts, false);
        None
    }

    /// Like [`Page::run_scripts_with_layout`], but keeps the realm of either engine for events and timers.
    pub fn run_scripts_live(&mut self, fonts: &mut Fonts) -> Option<Js> {
        if script::uses_vm() {
            return self.run_vm(fonts, true).map(Js::from);
        }
        self.run_scripts().map(Js::from)
    }

    /// Like [`Page::run_scripts_live`], but stops where a browser may show the page: once it is parsed and the scripts
    /// in the parser's way ran. With [`Page::scripts_left`] then lay it out, paint it and call [`Page::finish_scripts`].
    pub fn start_scripts(&mut self, fonts: &mut Fonts) -> Option<Js> {
        if !script::uses_vm() {
            return self.run_scripts().map(Js::from);
        }
        let mut js = self.begin_vm(fonts)?;
        if self.rest.as_ref().is_some_and(|r| r.parsed.is_empty() && r.whenever.is_empty()) {
            self.end_vm(&mut js, fonts, true);
        }
        js.take_dirty();
        self.restyle_quiet();
        Some(Js::from(js))
    }

    /// Runs what [`Page::start_scripts`] left, as far as it has arrived: with [`Page::scripts_left`] the page is not
    /// loaded yet, and this is to be called again when more came (see [`load_target_early`]). What it changed is still to be styled: [`Page::restyle_changes`].
    pub fn finish_scripts(&mut self, js: &mut Js, fonts: &mut Fonts) {
        let Js::Vm(js) = js else { return };
        // What was hidden after the scripts measured is not in their layout.
        if self.end_vm(js, fonts, true) && js.measured_layout_is_current() {
            if self.restyle_changes(fonts) == Update::Relayout {
                self.layout(fonts);
            }
            js.set_layout(self.node_rects(), self.viewport);
        }
    }

    /// Runs one script of the page and tells its element how that went.
    fn run_one(&mut self, js: &mut nexus_js::VmScripting, fonts: &mut Fonts, i: usize, s: &PageScript, report: bool) {
        let t = Instant::now();
        if let Some(source) = &s.source {
            let r = self.live(fonts, &mut |_| (), |doc| js.run_script_at(doc, source, Some(s.node), s.url.as_deref()));
            if report {
                let head: String = source.chars().take(60).collect::<String>().replace('\n', " ");
                match r {
                    Ok(()) => eprintln!("run[vm]: #{i} ok {:.0} ms  {head}", ms_since(t)),
                    Err(e) => eprintln!("run[vm]: #{i} ERROR {e}  [{head}]"),
                }
            }
        }
        // A script that throws has loaded all the same.
        if s.url.is_some() {
            self.live(fonts, &mut |_| (), |doc| js.dispatch(doc, Some(NodeId::from_index(s.node)), if s.source.is_some() { "load" } else { "error" }, false));
        }
        self.after_script_run(js, fonts, report);
    }

    fn after_script_run(&mut self, js: &mut nexus_js::VmScripting, fonts: &mut Fonts, report: bool) {
        if report {
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
        }
        // The page itself is styled and laid out when a script measures (see `live`) or it is shown.
        if self.frame != 0 && js.take_dirty() {
            self.restyle_quiet();
            self.layout(fonts);
            js.set_layout(self.node_rects(), self.viewport);
        }
    }

    /// `live`: the window keeps the realm and goes on with the timers itself, a bit each frame, so the first paint
    /// does not wait for the page to settle; otherwise the timers run here until the page is quiet or the budget ends.
    fn run_vm(&mut self, fonts: &mut Fonts, live: bool) -> Option<nexus_js::VmScripting> {
        let mut js = self.begin_vm(fonts)?;
        self.end_vm(&mut js, fonts, live);
        while self.rest.is_some() {
            if let Some(feed) = self.feed.clone() {
                let arrived = feed.wait(Duration::from_millis(50));
                self.arrive(&mut js, arrived);
            }
            self.end_vm(&mut js, fonts, live);
        }
        js.take_dirty();
        self.restyle_quiet();
        Some(js)
    }

    /// The scripts that stand in the parser's way; the others are left in `rest`.
    fn begin_vm(&mut self, fonts: &mut Fonts) -> Option<nexus_js::VmScripting> {
        let mut scripts = std::mem::take(&mut self.scripts);
        let module_nodes = std::mem::take(&mut self.module_nodes);
        let mut modules = std::mem::take(&mut self.modules);
        if !nexus_js::VmScripting::runs_modules() {
            modules = nexus_js::ModuleSet::default();
        }
        // A page can do without a `<script>` and still have handlers in its attributes.
        if scripts.is_empty() && modules.is_empty() && !(script::uses_v8() && script::has_handlers(&self.doc)) {
            return None;
        }
        let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
        let started = Instant::now();
        nexus_js::set_form_encoder(form::encode_for_script);
        let mut js = if self.frame == 0 {
            // The scripts of the page before must not find frames of this one, nor the other way round.
            frames::begin(Some(self));
            let mut js = nexus_js::VmScripting::new();
            if let Some(mut l) = self.address.clone().or_else(|| self.base.clone()) {
                if self.fragment.is_some() {
                    l.set_fragment(self.fragment.as_deref());
                }
                js.set_location(l.as_str());
            }
            js
        } else {
            frames::scripts_for(self.frame)?
        };
        js.set_modules(&mut modules, self.base.clone());
        if self.frame == 0 {
            js.set_viewport(self.viewport);
            // Until a script asks for styles or places, or the page is shown.
            self.unseen = true;
        } else {
            self.restyle_quiet();
            self.layout(fonts);
            js.set_layout(self.node_rects(), self.viewport);
        }
        if !self.left_out.script.is_empty() {
            if let Err(e) = js.run_script(&mut self.doc, &self.left_out.script, None) && report {
                eprintln!("left out: {e}");
            }
            // It may have emptied some.
            for s in scripts.iter_mut().filter(|s| s.url.is_none()) {
                s.source = Some(self.doc.text_content(NodeId::from_index(s.node)));
            }
        }
        // Diagnostics: `NEXUS_JS_PRELUDE=<file>` runs before the page's scripts, to hook what they call.
        if let Some(code) = std::env::var_os("NEXUS_JS_PRELUDE").and_then(|f| std::fs::read_to_string(f).ok()) {
            if let Err(e) = js.run_script(&mut self.doc, &code, None) {
                eprintln!("prelude: {e}");
            }
        }
        // Scripts that stand in the parser's way first, then what waits for the parsed page (`defer` and modules, in
        // document order), then `async`.
        let (now, later): (Vec<_>, Vec<_>) = scripts.into_iter().partition(|s| s.when == When::Now);
        let (mut parsed, mut whenever) = (Vec::new(), Vec::new());
        for s in later {
            if s.when == When::Parsed { &mut parsed } else { &mut whenever }.push(Late::Classic(s));
        }
        for (key, &node) in modules.entries.iter().zip(&module_nodes) {
            // One without anything to fetch is here already.
            let late = Late::Module { node, key: key.clone(), here: self.feed.is_none() || !self.late_modules.contains(key) };
            let any_time = self.doc.attr(NodeId::from_index(node), "async").is_some();
            if any_time { &mut whenever } else { &mut parsed }.push(late);
        }
        // The parser numbers the nodes in document order.
        parsed.sort_by_key(Late::node);
        whenever.sort_by_key(Late::node);
        for (i, s) in now.iter().enumerate() {
            self.run_one(&mut js, fonts, i, s, report);
        }
        perf(started, format_args!("scripts: {} in the parser's way done", now.len()));
        self.timings.js_ms += ms_since(started);
        self.rest = Some(Rest { parsed: parsed.into(), whenever, told: false, ran: now.len(), started });
        Some(js)
    }

    /// Takes over what the loader fetched while the page was shown.
    fn arrive(&mut self, js: &mut nexus_js::VmScripting, came: late::Arrived) {
        let Some(rest) = &mut self.rest else { return };
        let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
        let (mut scripts, modules): (HashMap<usize, Option<String>>, HashSet<String>) = (came.scripts.into_iter().collect(), came.modules.into_iter().collect());
        js.add_modules(came.sources, came.missing);
        for late in rest.parsed.iter_mut().chain(&mut rest.whenever) {
            match late {
                Late::Classic(s) => {
                    if let Some(source) = scripts.remove(&s.node) {
                        if report {
                            let size = source.as_ref().map_or("NOT loaded".to_owned(), |t| format!("{} bytes", t.len()));
                            eprintln!("load: script {} ({size})", s.url.as_deref().unwrap_or_default());
                        }
                        (s.source, s.here) = (source, true);
                    }
                }
                Late::Module { key, here, .. } => *here |= modules.contains(key),
            }
        }
    }

    fn run_late(&mut self, js: &mut nexus_js::VmScripting, fonts: &mut Fonts, i: usize, late: &Late, report: bool) {
        let (node, key) = match late {
            Late::Classic(s) => return self.run_one(js, fonts, i, s, report),
            Late::Module { node, key, .. } => (*node, key),
        };
        let t = Instant::now();
        let r = self.live(fonts, &mut |_| (), |doc| js.run_module(doc, key));
        if !key.contains("#inline-module-") {
            let ty = if r.is_ok() { "load" } else { "error" };
            self.live(fonts, &mut |_| (), |doc| js.dispatch(doc, Some(NodeId::from_index(node)), ty, false));
        }
        if report {
            match r {
                Ok(()) => eprintln!("run[vm]: module {key} ok {:.0} ms", ms_since(t)),
                Err(e) => eprintln!("run[vm]: module {key} ERROR {e}"),
            }
        }
        self.after_script_run(js, fonts, report);
    }

    /// Runs what [`Page::begin_vm`] left, as far as it is here, and tells the scripts that the page is parsed and, once
    /// nothing is left, loaded. True if a `<noscript>` they brought was hidden after that.
    fn end_vm(&mut self, js: &mut nexus_js::VmScripting, fonts: &mut Fonts, live: bool) -> bool {
        if self.rest.is_some() && let Some(came) = self.feed.as_ref().map(|f| f.take()) {
            self.arrive(js, came);
        }
        let Some(mut rest) = self.rest.take() else { return false };
        let (report, pass) = (std::env::var_os("NEXUS_JS_CONSOLE").is_some(), Instant::now());
        let started = rest.started;
        self.live(fonts, &mut |_| (), |doc| js.parsed(doc));
        while let Some(late) = rest.parsed.pop_front_if(|l| l.here()) {
            self.run_late(js, fonts, rest.ran, &late, report);
            rest.ran += 1;
        }
        perf(started, format_args!("scripts: deferred ones and modules done, {} on their way", rest.parsed.len()));
        for late in rest.whenever.extract_if(.., |l| l.here()).collect::<Vec<_>>() {
            self.run_late(js, fonts, rest.ran, &late, report);
            rest.ran += 1;
        }
        if !rest.parsed.is_empty() || !rest.whenever.is_empty() {
            if rest.parsed.is_empty() && !std::mem::replace(&mut rest.told, true) {
                self.live(fonts, &mut |_| (), |doc| js.content_loaded(doc));
            }
            if report {
                for line in js.take_console() {
                    eprintln!("js: {line}");
                }
            }
            self.rest = Some(rest);
            self.timings.js_ms += ms_since(pass);
            return self.hide_noscripts();
        }
        self.feed = None;
        self.live(fonts, &mut |_| (), |doc| js.finish_loading(doc));
        perf(started, format_args!("scripts: all {} done", rest.ran));
        let mut relayouts = 0;
        // How long scripts may keep running after the page loaded (NEXUS_JS_BUDGET_MS overrides, for measuring).
        let budget = Duration::from_millis(std::env::var("NEXUS_JS_BUDGET_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(8000));
        let budget = if live && std::env::var_os("NEXUS_JS_BUDGET_MS").is_none() { Duration::ZERO } else { budget };
        let mut last_change = Duration::ZERO;
        let mut idle = Duration::ZERO;
        let mark = std::env::var("NEXUS_MARK").ok();
        // Observers and timers look at the places of the page, also if no script changed or measured anything.
        if !live && self.frame == 0 {
            js.take_dirty();
            self.restyle_quiet();
            self.layout(fonts);
            js.set_layout(self.node_rects(), self.viewport);
        }
        // The page is there: its own loading, slow on a busy machine, does not count.
        let settling = Instant::now();
        while settling.elapsed() < budget {
            if js.take_dirty() && relayouts < 200 {
                relayouts += 1;
                last_change = started.elapsed();
                self.restyle_quiet();
                self.layout(fonts);
                js.set_layout(self.node_rects(), self.viewport);
            }
            // Measuring: `NEXUS_MARK=<tag>` stops at the first element with that tag and says when that was.
            if let Some(tag) = &mark {
                if self.doc.find_first(tag).is_some() {
                    eprintln!("mark: {tag} after {:.0} ms (since the scripts started), waiting for timers/network {:.0} ms", ms_since(started), idle.as_secs_f64() * 1000.0);
                    break;
                }
            }
            if self.live(fonts, &mut |_| (), |doc| js.run_due_timers(doc)) == 0 {
                // Nothing due: wait for the next one-shot timer (pages chain delayed jobs), else the page is idle.
                match js.next_timer_in() {
                    Some(ms) => {
                        let t = Instant::now();
                        std::thread::sleep(Duration::from_millis((ms as u64).clamp(1, 50)));
                        idle += t.elapsed();
                    }
                    None => {
                        if !js.take_dirty() {
                            break;
                        }
                    }
                }
            }
        }
        // Diagnostics: `NEXUS_EVAL=<file>` runs a script after the page settled; its console output is printed.
        if let Some(src) = std::env::var_os("NEXUS_EVAL").and_then(|f| std::fs::read_to_string(f).ok()) {
            if let Err(e) = self.live(fonts, &mut |_| (), |doc| js.run(doc, &src)) {
                eprintln!("eval: {e}");
            }
            for line in js.take_console() {
                eprintln!("eval: {line}");
            }
        }
        if report {
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
            eprintln!("run[vm]: total {:.0} ms (waiting {:.0} ms), {relayouts} layouts, last change at {:.0} ms", ms_since(started), idle.as_secs_f64() * 1000.0, last_change.as_secs_f64() * 1000.0);
        }
        self.timings.js_ms += ms_since(pass);
        self.hide_noscripts()
    }

    /// Hides each `<noscript>` the scripts brought; true if there was one.
    fn hide_noscripts(&mut self) -> bool {
        let noscripts: Vec<_> = self.doc.descendants(self.doc.root()).filter(|&n| self.doc.local_name(n) == Some("noscript") && self.doc.attr(n, "hidden").is_none()).collect();
        for &n in &noscripts {
            self.doc.set_attr(n, "hidden", "");
        }
        !noscripts.is_empty()
    }

    /// Whether scripts of the page wait for its first picture: see [`Page::start_scripts`].
    pub fn scripts_left(&self) -> bool {
        self.rest.is_some()
    }

    /// Computes the styles again from the stored sheets (the document changed); call [`Page::layout`] and
    /// [`Page::paint`] next.
    pub fn restyle(&mut self) {
        self.restyle_at(Instant::now());
    }

    /// Like [`Page::restyle`] after scripts changed the document, saying what is left to do. `Relayout`: call
    /// [`Page::layout`], then [`Page::paint`]. `Repaint`: only colors, transforms and the like differ, the boxes
    /// have them already: call [`Page::paint`]. `None`: the picture is as before (attributes such as `aria-*`).
    pub fn restyle_changes(&mut self, fonts: &mut Fonts) -> Update {
        self.restyle_with(Instant::now(), true, Some(fonts))
    }

    /// Runs `f`, which runs scripts, with the page's document. What the scripts measure or ask of the styles while they
    /// run is brought up to date for them first, as browsers do; `laid_out` hears of each layout made for that.
    pub fn live<R>(&mut self, fonts: &mut Fonts, laid_out: &mut dyn FnMut(&mut Page), f: impl FnOnce(&mut Document) -> R) -> R {
        // A frame's scripts reach their page through `FrameHost`.
        if self.frame != 0 {
            return f(&mut self.doc);
        }
        // The layout needs the whole page: it takes the document back for a moment.
        let mut doc = std::mem::take(&mut self.doc);
        let r = {
            let page = std::cell::RefCell::new((&mut *self, fonts));
            let mut layouter = |d: &mut Document| {
                let (page, fonts) = &mut *page.borrow_mut();
                std::mem::swap(&mut page.doc, d);
                if page.restyle_changes(fonts) == Update::Relayout || page.boxes.is_none() {
                    page.layout(fonts);
                }
                laid_out(page);
                let out = page.places();
                std::mem::swap(&mut page.doc, d);
                out
            };
            let mut styler = |d: &mut Document, ask: &nexus_js::Ask| {
                let (page, fonts) = &mut *page.borrow_mut();
                std::mem::swap(&mut page.doc, d);
                let out = page.answer(fonts, ask);
                std::mem::swap(&mut page.doc, d);
                out
            };
            let _measures = nexus_js::install_layouter(&mut layouter);
            let _styles = nexus_js::install_styler(&mut styler);
            f(&mut doc)
        };
        self.doc = doc;
        r
    }

    /// What a script asks of the page while it runs.
    pub(crate) fn answer(&mut self, fonts: &mut Fonts, ask: &nexus_js::Ask) -> nexus_js::Answer {
        // The first question about a place, before the page was laid out at all.
        if self.boxes.is_none() && (matches!(ask, nexus_js::Ask::Hit { .. }) || matches!(ask, nexus_js::Ask::Style(s) if s.name == "transform")) {
            self.restyle_changes(fonts);
            self.layout(fonts);
        }
        // Another page, that of a frame say, may have used its own fonts since; or this one was never laid out.
        if matches!(ask, nexus_js::Ask::Canvas(_)) {
            self.use_fonts(fonts);
        }
        match ask {
            nexus_js::Ask::Style(ask) => nexus_js::Answer::Text(self.computed(fonts, ask)),
            nexus_js::Ask::Hit { x, y, scroll } => nexus_js::Answer::Node(self.element_at_scrolled(*x, *y, *scroll, self.viewport.1)),
            nexus_js::Ask::Canvas(ask) => nexus_js::Answer::Canvas(match (ask.op, ask.node) {
                // The size of an `<img>`'s picture, once the page has it.
                ("natural", Some(n)) => {
                    let shown = self.images.ready_img(n).map(|(_, w, h, density)| (w as f32 / density, h as f32 / density));
                    let size = shown.or_else(|| self.images.size_at(ask.texts.first()?).map(|(w, h)| (w as f32, h as f32)));
                    size.map_or(nexus_js::CanvasAnswer::Nothing, |(w, h)| nexus_js::CanvasAnswer::Nums(vec![f64::from(w), f64::from(h)]))
                }
                ("load", Some(n)) => {
                    let ok = ask.texts.first().is_some_and(|url| self.images.load_loose(n, url));
                    nexus_js::CanvasAnswer::Nums(vec![f64::from(u8::from(ok))])
                }
                // `document.fonts`: has the fonts of a text fetched and says whether some are on their way.
                ("fonts", _) => {
                    if let [font, text] = &ask.texts[..] {
                        self.canvases.measure(fonts, font, text);
                        self.ask_fonts(fonts);
                    }
                    let loading = self.late_fonts.as_ref().is_some_and(|d| d.loading());
                    nexus_js::CanvasAnswer::Nums(vec![f64::from(u8::from(loading))])
                }
                _ => {
                    // What is on a canvas stays as it was drawn.
                    fonts.reveal(true);
                    let answer = self.canvases.answer(fonts, self.address.as_ref(), ask);
                    fonts.reveal(false);
                    self.ask_fonts(fonts);
                    answer
                }
            }),
        }
    }

    fn computed(&mut self, fonts: &mut Fonts, ask: &nexus_js::StyleAsk) -> Option<String> {
        if ask.stale {
            // What is left to do after this is noted: see `boxes_current` and `unpainted`.
            self.restyle_changes(fonts);
        }
        let style = match ask.pseudo {
            nexus_js::Pseudo::None => self.styles.get(ask.node),
            nexus_js::Pseudo::Before => self.styles.before(ask.node),
            nexus_js::Pseudo::After => self.styles.after(ask.node),
        }?;
        if ask.name == "transform" {
            let size = self.boxes.as_ref().and_then(|t| t.node_rects().find(|(n, _)| *n == ask.node)).map_or((0.0, 0.0), |(_, r)| (r.width, r.height));
            return Some(style.transform_text(size.0, size.1));
        }
        style.property(ask.name)
    }

    /// Like [`Page::restyle`] at `now`; a changed value with a `transition` starts moving.
    pub fn restyle_at(&mut self, now: Instant) {
        self.restyle_with(now, true, None);
    }

    /// Restyles without transitions: for changes the page made while loading.
    pub fn restyle_quiet(&mut self) {
        self.restyle_with(Instant::now(), false, None);
    }

    /// With `fonts`, text that only changes its digits is exchanged in the boxes (see [`BoxTree::retext`]).
    fn restyle_with(&mut self, now: Instant, transitions: bool, mut fonts: Option<&mut Fonts>) -> Update {
        let t = Instant::now();
        let transitions = !std::mem::take(&mut self.unseen) && transitions;
        let boxes_current = std::mem::replace(&mut self.boxes_current, false);
        // Reading all sheets of a large page takes longer than most restyles.
        let seen = Some((self.doc.sheets_version(), self.device, self.base.clone()));
        let (mut new_sheets, mut rehosted) = (false, Vec::new());
        if self.sheets_seen != seen {
            new_sheets = self.refresh_stylesheets();
            if let Some(desk) = self.late_fonts.as_mut().filter(|_| new_sheets) {
                desk.add(&all_font_faces(&self.stylesheets, &self.device), self.base.as_ref());
            }
            rehosted = self.shadow_sheets.refresh(&self.doc, &self.device, self.base.as_ref());
            self.sheets_seen = seen;
        }
        new_sheets |= !rehosted.is_empty();
        let ix = self.interaction();
        // What the document changed since the styles were computed, if that is known (see `Document::take_changes`).
        let loose = self.doc.take_loose();
        let changes = self.doc.take_changes();
        match &changes {
            Some(changes) => self.stale.note(&self.doc, changes, &loose),
            None => self.stale.everything(),
        }
        let gone = changes.as_ref().and_then(|changes| gone_nodes(&self.doc, changes, loose));
        let sheets_before = self.left_out.sheets.len();
        if self.left_out.look(&self.doc, changes.as_deref()) {
            self.stylesheets.extend(self.left_out.sheets[sheets_before..].iter().cloned());
            self.rules = None;
            new_sheets = true;
        }
        let same_rules = self.rules.as_ref().is_some_and(|(d, _)| *d == self.device);
        let same_state = self.styled_ix == Some(ix);
        // Nothing changed since the boxes were made (a page with counters is styled as a whole otherwise).
        let unchanged = same_rules && same_state && !new_sheets && changes.as_ref().is_some_and(Vec::is_empty);
        if boxes_current && unchanged && self.caret.is_none() && self.select_node.is_none() && self.anim.nodes().is_empty() {
            self.boxes_current = true;
            return Update::None;
        }
        let index = rule_index(&mut self.rules, &self.doc, &self.stylesheets, &self.device);
        let scopes = &self.shadow_sheets.scopes;
        let mut partial = None;
        let mut touched = None;
        let why = match () {
            () if changes.is_none() => "changes not known",
            () if !same_rules => "other rules",
            () if !same_state => "other state",
            () => "first time",
        };
        let mut quiet = false;
        let mut texts = Vec::new();
        let mut pictures = Vec::new();
        if let Some(changes) = changes.filter(|_| same_rules && same_state && !self.styles.is_empty() && !forced_full_restyle()) {
            quiet = boxes_current && !new_sheets && self.caret.is_none() && self.select_node.is_none() && changes.iter().all(|c| {
                if only_styles_change(&self.doc, c) {
                    return true;
                }
                if let Some(img) = picture_swap(&self.doc, c) {
                    pictures.push(img);
                    return true;
                }
                let Some(element) = text_swap(&self.doc, c).filter(|_| fonts.is_some()) else { return false };
                texts.extend(element.filter(|e| !texts.contains(e)));
                true
            });
            let mut dirty = if self.doc.has_shadows() {
                let mut reach = index.reach().clone();
                reach.merge(scopes.reach());
                dirty_for_changes(&self.doc, &changes, &reach)
            } else {
                dirty_for_changes(&self.doc, &changes, index.reach())
            };
            dirty.extend(has_changed_nodes(&self.doc, &mut self.styles, &[index.reach(), scopes.reach()], ix, Some(&changes)));
            for host in rehosted {
                dirty.extend(self.doc.flat().descendants(host).filter(|&n| self.doc.element(n).is_some()));
            }
            // What is under the mouse may be somewhere else now.
            dirty.extend(state_changed_since(&self.doc, &sheets_of(&self.doc, &self.stylesheets), scopes, &self.device, &self.styles, ix));
            // What moves holds its animated value in the old styles; the animator wants the cascade's.
            dirty.extend(self.anim.nodes());
            touched = Some(images::touched_pictures(&self.doc, &changes, dirty.iter()));
            partial = Some((changes.len(), dirty, gone));
        }
        let mut old = None;
        match &partial {
            Some((_, dirty, gone)) => {
                let new = match gone {
                    Some(gone) => recompute_changed(&self.doc, index, scopes, &self.device, ix, &self.styles, dirty, gone),
                    None => recompute_styles(&self.doc, index, scopes, &self.device, ix, &self.styles, dirty),
                };
                old = Some(std::mem::replace(&mut self.styles, new)).filter(|_| quiet);
                if restyle_check() {
                    scopes.memory.forget();
                    let full = compute_styles_indexed(&self.doc, index, scopes, &self.device, ix);
                    report_differences(&self.doc, &self.styles, &full, dirty.len());
                }
            }
            None => self.styles = compute_styles_indexed(&self.doc, index, scopes, &self.device, ix),
        }
        self.styled_ix = Some(ix);
        if let Some(fonts) = fonts.as_deref_mut() {
            self.use_fonts(fonts);
            self.learn_font_units(fonts);
        }
        self.doc.track_changes();
        self.anim.update(&mut self.styles, now, transitions, &self.doc, &[&self.stylesheets, &self.shadow_sheets.keyframes], &self.device);
        self.timings.style_ms = ms_since(t);
        // Boxes that only need other paint (or to move) take it now; no box tree and layout again.
        let patched = old.and_then(|old| self.patch_changed(&old)).and_then(|update| match fonts {
            Some(fonts) if !texts.is_empty() => Some(if self.retext(&texts, fonts)? { Update::Repaint } else { update }),
            _ => Some(update),
        });
        let patched = patched.and_then(|update| Some(update.max(self.swap_pictures(&pictures)?)));
        let update = match patched {
            Some(update) => update,
            None => {
                self.images.select(&self.doc, &self.device, &self.styles, touched.as_ref());
                Update::Relayout
            }
        };
        self.boxes_current = update != Update::Relayout;
        if update == Update::Repaint {
            self.unpainted = self.unpainted.max(update);
        }
        match &partial {
            Some((changes, dirty, _)) => perf(t, format_args!("restyle (partial: {changes} changes, {} elements, {update:?})", dirty.len())),
            None => perf(t, format_args!("restyle (all: {why})")),
        }
        update
    }

    /// Gives the boxes of the `<img>`s `nodes`, whose `src` changed, their new pictures; `None` if a layout is needed
    /// for one of them.
    fn swap_pictures(&mut self, nodes: &[NodeId]) -> Option<Update> {
        let mut update = Update::None;
        for &n in nodes {
            let id = self.boxes.as_ref()?.box_of(n)?;
            let before = match &self.boxes.as_ref()?.get(id).kind {
                BoxKind::Replaced { image, .. } => image.clone(),
                _ => return None,
            };
            if !self.images.reselect(&self.doc, &self.device, n, &self.styles) {
                return None;
            }
            self.show_picture(n);
            if let Some(BoxKind::Replaced { image, .. }) = self.boxes.as_ref().map(|t| &t.get(id).kind)
                && *image != before
            {
                update = Update::Repaint;
            }
        }
        Some(update)
    }

    /// Brings the pictures made of the inline `<svg>`s up to date, in the boxes too.
    fn settle_pictures(&mut self) {
        for n in self.images.settle(&self.doc, &self.styles) {
            self.show_picture(n);
        }
    }

    /// Puts the picture of the `<img>` `n`, as far as it is known, into its box, whose size does not depend on it.
    fn show_picture(&mut self, n: NodeId) {
        let Some(tree) = self.boxes.as_mut() else { return };
        let Some(id) = tree.box_of(n) else { return };
        let BoxKind::Replaced { natural_w, natural_h, ratio, image } = &mut tree.boxes[id.0 as usize].kind else { return };
        self.stale.patched(n);
        if self.doc.local_name(n) == Some("svg") {
            *image = self.images.ready_img(n).map(|(key, ..)| key);
            return;
        }
        (*natural_w, *natural_h, *ratio, *image) = (0.0, 0.0, None, None);
        let Some((key, w, h, density)) = self.images.ready_img(n).filter(|&(_, w, h, _)| w > 0 && h > 0) else { return };
        let d = if density.is_finite() && density > 0.0 { density } else { 1.0 };
        (*natural_w, *natural_h) = (w as f32 / d, h as f32 / d);
        *ratio = Some(w as f32 / h as f32);
        *image = Some(key);
    }

    /// Exchanges the digits of the text of `elements` in the boxes. Whether any box changed; `None` if a layout is
    /// needed for one of them.
    fn retext(&mut self, elements: &[NodeId], fonts: &mut Fonts) -> Option<bool> {
        self.use_fonts(fonts);
        let changed = self.retext_boxes(elements, fonts);
        self.ask_fonts(fonts);
        changed
    }

    fn retext_boxes(&mut self, elements: &[NodeId], fonts: &mut Fonts) -> Option<bool> {
        let tree = self.boxes.as_mut()?;
        let mut changed = false;
        for &element in elements {
            let mut up = std::iter::successors(Some(element), |&n| self.doc.parent_element(n));
            if up.any(|n| self.styles.get(n).is_some_and(|s| s.reset.display == nexus_css::Display::None)) {
                continue;
            }
            let text = self.doc.node(element).first_child.map(|c| &self.doc.node(c).data);
            let Some(nexus_dom::NodeData::Text(text)) = text else { return None };
            if !tree.retext(element, text, fonts) {
                return None;
            }
            // What is beside the digits may have moved a little.
            tree.shifts += 1;
            changed = true;
        }
        Some(changed)
    }

    /// Brings the boxes up to the styles, which were `old` when they were laid out, if paint and `translate` are all
    /// that differ; `None` (and the boxes are to be built again) if more does.
    fn patch_changed(&mut self, old: &StyleMap) -> Option<Update> {
        if !old.same_pseudos(&self.styles) {
            return None;
        }
        let tree = self.boxes.as_ref()?;
        let (mut changed, mut moved) = (Vec::new(), Vec::new());
        let mut recolored = std::collections::HashMap::new();
        for node in self.styles.table().unlike(old.table()) {
            let (was, now) = (old.get(node), self.styles.get(node));
            if was == now {
                continue;
            }
            let (Some(was), Some(now)) = (was, now) else { return None };
            let mut probe = now.clone();
            copy_paint(&mut probe, was);
            // Pages show a picture (`visibility`) once it has a source; its box has no content that inherits it.
            if self.doc.local_name(node) == Some("img")
                && tree.box_of(node).is_some_and(|id| matches!(tree.get(id).kind, BoxKind::Replaced { .. }))
                && probe.inherited.visibility != was.inherited.visibility
            {
                Arc::make_mut(&mut probe.inherited).visibility = was.inherited.visibility;
            }
            // `translate` is applied by the layout: `copy_paint` hides it, so it is compared by itself.
            let (a, b) = (&was.reset, &now.reset);
            if probe != *was || a.transformed != b.transformed || !self.can_patch(node, was, now) {
                return None;
            }
            if was.inherited.color != now.inherited.color {
                recolored.insert(node, now.inherited.color);
            }
            changed.push(node);
            if a.translate != b.translate
                && let Some(id) = tree.box_of(node)
            {
                let bx = tree.get(id);
                if matches!(bx.level, Level::Block | Level::Atomic | Level::Float | Level::OutOfFlow) {
                    let size = bx.geo.border_box();
                    let dx = b.translate[0].resolve(size.width) - a.translate[0].resolve(size.width);
                    let dy = b.translate[1].resolve(size.height) - a.translate[1].resolve(size.height);
                    if !(dx.is_finite() && dy.is_finite()) {
                        return None;
                    }
                    moved.push((id, dx, dy));
                }
            }
        }
        if changed.is_empty() {
            return Some(Update::None);
        }
        let tree = self.boxes.as_mut()?;
        for (id, dx, dy) in moved {
            if !tree.shift_subtree(id, dx, dy) {
                return None;
            }
        }
        tree.recolor_text(&recolored);
        self.patch_boxes(&changed);
        Some(Update::Repaint)
    }

    /// Whether the boxes can take the new paint of `node`, or need to be built again for it.
    fn can_patch(&self, node: NodeId, was: &ComputedStyle, now: &ComputedStyle) -> bool {
        let Some(tree) = self.boxes.as_ref() else { return false };
        if was.inherited.color != now.inherited.color {
            // A picture or a control may be drawn in the text color, and a list marker has a box of its own.
            let drawn = matches!(
                self.doc.local_name(node),
                Some("input" | "textarea" | "select" | "img" | "svg" | "video" | "audio" | "canvas" | "iframe" | "object" | "embed" | "meter" | "progress")
            );
            let mut up = std::iter::successors(self.doc.parent_element(node), |&p| self.doc.parent_element(p));
            if drawn || up.any(|p| self.doc.local_name(p) == Some("svg")) || tree.box_of(node).is_some_and(|b| tree.get(b).marker.is_some()) {
                return false;
            }
        }
        // An inline box without a background may have no fragment on the lines it continues through.
        let clear = |s: &ComputedStyle| s.reset.background_color == nexus_css::Rgba::TRANSPARENT;
        !clear(was) || clear(now) || tree.inline_fragments_complete(node)
    }

    /// Picks up `<style>` elements a script added, changed or removed (linked sheets are kept as loaded); `true` if
    /// the sheets changed.
    fn refresh_stylesheets(&mut self) -> bool {
        let device = self.device;
        let mut now: Vec<(NodeId, String)> = Vec::new();
        for el in self.doc.descendants(self.doc.root()) {
            match self.doc.local_name(el) {
                Some("style") => {
                    if is_css_style(&self.doc, el) && media_matches(&self.doc, el, &device) {
                        now.push((el, self.doc.text_content(el)));
                    }
                }
                Some("link") => {
                    if let Some(url) = link_url(&self.doc, el, self.base.as_ref(), &device) {
                        now.push((el, url.to_string()));
                    }
                }
                _ => {}
            }
        }
        // A linked sheet that is not there yet (or whose load failed) stays out. One that a script loaded since (see
        // `Document::set_link_sheets`) has another key than when it came with the page.
        let known: HashSet<(NodeId, &str)> = self.sheet_sources.iter().map(|s| (s.el, s.key.as_str())).collect();
        now.retain_mut(|(el, key)| {
            if self.doc.local_name(*el) == Some("style") || known.contains(&(*el, key.as_str())) {
                return true;
            }
            let there = !self.doc.link_sheets(*el, key).is_empty();
            key.insert_str(0, LATER);
            there
        });
        // What scripts gave to the document itself comes last.
        for (i, css) in self.doc.adopted_sheets(self.doc.root()).enumerate() {
            now.push((NodeId::from_index(i), format!("{ADOPTED}{css}")));
        }
        if now.len() == self.sheet_sources.len()
            && now.iter().zip(&self.sheet_sources).all(|((el, key), old)| *el == old.el && *key == old.key)
        {
            return false;
        }
        let mut old: HashMap<NodeId, SheetSource> = std::mem::take(&mut self.sheet_sources).into_iter().map(|s| (s.el, s)).collect();
        let mut sources = Vec::with_capacity(now.len());
        for (el, key) in now {
            match old.remove(&el) {
                Some(prev) if prev.key == key => sources.push(prev),
                _ => {
                    let mut imports = Imports { chain: Vec::new(), sheets: 0, loads: 0, urls: HashSet::new() };
                    let mut sheets = Vec::new();
                    if let Some(url) = key.strip_prefix(LATER) {
                        for (from, css) in self.doc.link_sheets(el, url) {
                            add_sheet(css, Url::parse(from).ok().as_ref(), true, &NoLoader, &device, 0, &mut imports, &mut sheets);
                        }
                    } else if let Some(css) = key.strip_prefix(ADOPTED) {
                        add_sheet(css, self.base.as_ref(), false, &NoLoader, &device, 0, &mut imports, &mut sheets);
                    } else if self.doc.local_name(el) == Some("style") {
                        add_sheet(&key, self.base.as_ref(), false, &NoLoader, &device, 0, &mut imports, &mut sheets);
                    }
                    sources.push(SheetSource { el, key, sheets });
                }
            }
        }
        self.stylesheets = sources.iter().flat_map(|s| s.sheets.iter().cloned()).collect();
        self.stylesheets.extend(self.left_out.sheets.iter().cloned());
        self.sheet_sources = sources;
        self.rules = None;
        true
    }

    /// Whether a transition is running: call [`Page::tick_animations`] every frame.
    pub fn animating(&self) -> bool {
        self.anim.animating()
    }

    /// Moves the running transitions to `now`. `Repaint`: the boxes took the new values, call [`Page::paint`];
    /// `Relayout`: call [`Page::layout`], then `paint`.
    pub fn tick_animations(&mut self, now: Instant) -> Update {
        let (update, nodes) = self.anim.tick(&mut self.styles, now);
        if update == Update::Repaint {
            self.patch_boxes(&nodes);
        }
        update
    }

    /// What happened to the `animation`s and `transition`s since the last call; for [`AnimationEvent::dispatch`].
    pub fn take_animation_events(&mut self) -> Vec<AnimationEvent> {
        std::mem::take(&mut self.anim.events)
    }

    /// Copies the animated values of the styles of `nodes` into their boxes (no layout depends on them).
    fn patch_boxes(&mut self, nodes: &[NodeId]) {
        let Some(tree) = self.boxes.as_mut() else { return };
        let patch = copy_paint;
        for &n in nodes {
            let Some(src) = self.styles.get(n) else { continue };
            self.stale.patched(n);
            if let Some(id) = tree.box_of(n) {
                let b = &mut tree.boxes[id.0 as usize];
                patch(&mut b.style, src);
                if matches!(b.kind, BoxKind::Replaced { .. }) {
                    Arc::make_mut(&mut b.style.inherited).visibility = src.inherited.visibility;
                }
            }
            for ib in tree.inline_boxes.iter_mut().filter(|b| b.source == nexus_layout::Source::Element(n)) {
                patch(&mut ib.style, src);
            }
        }
    }

    /// Border boxes `(node index, [x, y, width, height])` of the last layout, for the script realm.
    pub fn node_rects(&self) -> Vec<(usize, [f32; 4])> {
        let Some(tree) = &self.boxes else { return Vec::new() };
        // Inline elements first: one that has a box as well (`<img>`) is what its box is.
        inline_rects(tree).into_iter().chain(tree.node_rects()).map(|(n, r)| (n.index(), [r.x, r.y, r.width, r.height])).collect()
    }

    /// What a layouter hands to the scripts: the boxes, unless they have these already.
    pub(crate) fn places(&self) -> nexus_js::LayoutOut {
        let shifts = self.boxes.as_ref().map_or(0, |t| t.shifts);
        let same = nexus_js::same_places((u64::from(self.layout_count) << 32) | u64::from(shifts));
        (if same { Vec::new() } else { self.node_rects() }, self.viewport)
    }

    /// Script-visible computed values of the elements with a style (for `getComputedStyle`).
    pub fn style_snapshot(&self) -> Vec<(usize, std::sync::Arc<Vec<(&'static str, String)>>)> {
        const NAMES: [&str; 32] = [
            "display", "position", "float", "visibility", "overflow-x", "overflow-y", "text-align", "opacity", "width",
            "height", "margin-top", "margin-right", "margin-bottom", "margin-left", "padding-top", "padding-right",
            "padding-bottom", "padding-left", "font-size", "font-weight", "color", "background-color", "content", "z-index",
            "top", "right", "bottom", "left", "min-width", "min-height", "box-sizing", "line-height",
        ];
        // These values depend on the shared style structs only, and a page has a few hundred distinct ones for
        // thousands of elements: format each pair once.
        let mut memo: std::collections::HashMap<(usize, usize), std::sync::Arc<Vec<(&'static str, String)>>> = std::collections::HashMap::new();
        let mut out = Vec::new();
        for n in self.doc.descendants_deep(self.doc.root()) {
            let Some(st) = self.styles.get(n) else { continue };
            let key = (std::sync::Arc::as_ptr(&st.inherited) as usize, std::sync::Arc::as_ptr(&st.reset) as usize);
            let values = memo
                .entry(key)
                .or_insert_with(|| std::sync::Arc::new(NAMES.iter().filter_map(|k| st.property(k).map(|v| (*k, v))).collect()))
                .clone();
            out.push((n.index(), values));
        }
        out
    }

    /// The element at (`x`, `y`) like [`Page::link_at_scrolled`].
    pub fn element_at_scrolled(&self, x: f32, y: f32, scroll: f32, view_h: f32) -> Option<NodeId> {
        hit_test_scrolled(self.boxes.as_ref()?, x, y, scroll, view_h)
    }

    /// The computed `cursor` of `node` (inherited from its ancestors); [`Cursor::Auto`] for a node without a
    /// style or on a page not styled yet. The window asks this for the element under the mouse.
    pub fn cursor_of(&self, node: NodeId) -> Cursor {
        self.styles.get(node).map_or(Cursor::Auto, |s| s.inherited.cursor)
    }

    /// The element a click on `node` gives the focus to: the link or control around it, else none. Needs a layout.
    pub fn click_focus(&self, node: NodeId) -> Option<NodeId> {
        focus::click_focus(&self.doc, self.boxes.as_ref()?, node)
    }

    /// Gives the focus to `node`, or takes it away with `None`; recomputes the styles (`:focus`, `:focus-visible`,
    /// `:focus-within`) and returns whether that changed anything. The caret goes with the old focus. Call
    /// [`Page::layout`] and [`Page::paint`] next.
    pub fn set_focus(&mut self, node: Option<NodeId>) -> bool {
        if self.focus == node {
            return false;
        }
        self.focus = node;
        self.caret = None;
        self.restyle();
        true
    }

    fn interaction(&self) -> Interaction {
        Interaction { focus: self.focus, hover: self.hover, active: self.active }
    }

    /// The element under the mouse: `:hover` matches it and its ancestors. Restyles only what the change reaches
    /// (see [`state_changed_nodes`]); `Repaint` if only colors and the like differ, `Relayout` if more.
    pub fn set_hover(&mut self, node: Option<NodeId>) -> Update {
        if self.hover == node {
            return Update::None;
        }
        self.hover = node;
        self.state_changed()
    }

    /// The element being pressed (`:active`), or `None` once the button is up.
    pub fn set_active(&mut self, node: Option<NodeId>) -> Update {
        if self.active == node {
            return Update::None;
        }
        self.active = node;
        self.state_changed()
    }

    fn state_changed(&mut self) -> Update {
        let after = self.interaction();
        self.styled_ix = Some(after);
        let t = Instant::now();
        let sheets = sheets_of(&self.doc, &self.stylesheets);
        let mut dirty = state_changed_since(&self.doc, &sheets, &self.shadow_sheets.scopes, &self.device, &self.styles, after);
        if !self.styles.is_empty() {
            let index = rule_index(&mut self.rules, &self.doc, &self.stylesheets, &self.device);
            dirty.extend(has_changed_nodes(&self.doc, &mut self.styles, &[index.reach(), self.shadow_sheets.scopes.reach()], after, None));
        }
        perf(t, format_args!("hover: which elements ({})", dirty.len()));
        if dirty.is_empty() {
            return Update::None;
        }
        let step = Instant::now();
        let index = rule_index(&mut self.rules, &self.doc, &self.stylesheets, &self.device);
        let new = recompute_changed(&self.doc, index, &self.shadow_sheets.scopes, &self.device, after, &self.styles, &dirty, &[]);
        let old = std::mem::replace(&mut self.styles, new);
        perf(step, format_args!("hover: styles again"));
        let step = Instant::now();
        self.anim.update(&mut self.styles, Instant::now(), true, &self.doc, &[&self.stylesheets, &self.shadow_sheets.keyframes], &self.device);
        self.timings.style_ms = ms_since(t);
        self.images.select(&self.doc, &self.device, &self.styles, None);
        // Boxes that wait for a layout already (a script changed the page) cannot be patched into being current.
        let update = if self.boxes_current { self.patch_changed(&old).unwrap_or(Update::Relayout) } else { Update::Relayout };
        self.boxes_current = update != Update::Relayout;
        if update == Update::Repaint {
            self.unpainted = self.unpainted.max(update);
        }
        perf(step, format_args!("hover: compare and patch"));
        update
    }

    /// The caret's byte offset in the value of text control `node` for a click at (`x`, `y`) in document px.
    pub fn caret_at(&self, node: NodeId, x: f32, y: f32, fonts: &mut Fonts) -> usize {
        edit::caret_at(&self.doc, self.boxes.as_ref(), node, x, y, fonts)
    }

    /// The open list of a `select`, with its rows, from the last layout.
    pub fn open_select(&self) -> Option<&OpenSelect> {
        self.open_select.as_ref()
    }

    /// Opens the list of `select`, or closes it with `None`; the next layout builds the list.
    pub fn set_open_select(&mut self, node: Option<NodeId>) {
        if self.select_node == node {
            return;
        }
        self.select_node = node;
        self.open_select = None;
        self.select_display = None;
    }

    /// Picks `option` in its select and closes the list; returns the select, which `input` and `change` go to.
    pub fn choose_option(&mut self, option: NodeId) -> Option<NodeId> {
        let doc = &mut self.doc;
        let select = std::iter::successors(Some(option), |&n| doc.node(n).parent).find(|&n| doc.local_name(n) == Some("select"))?;
        let others: Vec<NodeId> = doc.descendants(select).filter(|&n| n != option && doc.local_name(n) == Some("option")).collect();
        for n in others {
            doc.remove_attr(n, "selected");
        }
        doc.set_attr(option, "selected", "");
        self.set_open_select(None);
        Some(select)
    }

    /// Where the caret goes in the picture: the text color (`caret-color`) at the value's caret on its line.
    /// `None` without a caret or before [`Page::layout`].
    fn caret_position(&self, fonts: &mut Fonts) -> Option<(Rect, Rgba)> {
        let caret = self.caret?;
        let (node, index) = (caret.node, caret.head);
        if !is_text_control(&self.doc, node) {
            return None;
        }
        let tree = self.boxes.as_ref()?;
        let b = tree.get(tree.box_of(node)?);
        if !matches!(b.kind, BoxKind::Replaced { .. }) {
            return None;
        }
        let content = b.geo.content_box();
        let value = control_value(&self.doc, node)?;
        let index = index.min(value.len());
        let before = value.get(..index)?;
        let line = before.matches('\n').count();
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let prefix = edit::shown(&self.doc, node, &value[start..index]);
        let style = &b.style.inherited;
        let metrics = nexus_layout::line_metrics(fonts, style);
        let line_height = metrics.line_height.max(metrics.font_size).max(1.0);
        let width = nexus_layout::text_width(fonts, style, &prefix);
        let x = (content.x + width).clamp(content.x, (content.x + content.width - 1.0).max(content.x));
        let y = content.y + line as f32 * line_height;
        let height = (metrics.ascent + metrics.descent).min(content.height).max(1.0);
        let color = style.caret_color.unwrap_or(style.color);
        Some((Rect { x, y, width: 1.0, height }, color))
    }

    /// The highlight rects of the selection, one per line, in `::selection`'s background color (a light blue as
    /// in Chrome without such a rule). `None` without a selection or before [`Page::layout`].
    fn selection_rects(&self, fonts: &mut Fonts) -> Option<SelectionPaint> {
        let caret = self.caret?;
        let range = caret.selection()?;
        let node = caret.node;
        if !is_text_control(&self.doc, node) {
            return None;
        }
        let tree = self.boxes.as_ref()?;
        let b = tree.get(tree.box_of(node)?);
        if !matches!(b.kind, BoxKind::Replaced { .. }) {
            return None;
        }
        let content = b.geo.content_box();
        let value = control_value(&self.doc, node)?;
        let end = range.end.min(value.len());
        if range.start >= end {
            return None;
        }
        let style = &b.style.inherited;
        let metrics = nexus_layout::line_metrics(fonts, style);
        let line_height = metrics.line_height.max(metrics.font_size).max(1.0);
        let color = self
            .styles
            .selection(node)
            .map(|s| s.reset.background_color)
            .filter(|c| c.a > 0)
            .unwrap_or(Rgba { r: 0xb4, g: 0xd5, b: 0xfe, a: 255 });
        let mut rects = Vec::new();
        let mut pos = range.start;
        let mut line = value[..pos].matches('\n').count();
        let mut x = content.x + w(&self.doc, fonts, style, node, &value[..pos]);
        let mut y = content.y + line as f32 * line_height;
        while pos < end {
            let line_end_at = edit::line_end(&value, pos);
            let take = end.min(line_end_at);
            let width = if take == pos {
                // A selected line break: a small block, as wide as a space.
                4.0
            } else {
                w(&self.doc, fonts, style, node, &value[pos..take]).max(1.0)
            };
            rects.push((Rect { x, y, width, height: line_height }, color));
            pos = take;
            if take == line_end_at && take < end {
                pos += 1;
                line += 1;
                x = content.x;
                y = content.y + line as f32 * line_height;
            } else {
                x += width;
            }
        }
        Some(SelectionPaint { content, rects })
    }

    /// Adapts the page to a new window size. A different width or scale factor recomputes the styles (`@media`,
    /// `vw`) from the stored sheets, lays out and paints again and returns true. A different
    /// height only updates the stored height: no new layout, the result is false.
    pub fn resize(&mut self, device: &Device, fonts: &mut Fonts) -> bool {
        let restyle = device.width != self.device.width || device.scale != self.device.scale || device.dark != self.device.dark;
        self.viewport = (device.width, device.height);
        if !restyle {
            self.device.height = device.height;
            return false;
        }
        self.device = *device;
        nexus_js::set_prefers_dark(device.dark);
        let t = Instant::now();
        self.shadow_sheets.refresh(&self.doc, device, self.base.as_ref());
        self.styles = styles_for(&self.doc, &self.stylesheets, &self.shadow_sheets.scopes, device, self.interaction());
        self.anim.update(&mut self.styles, Instant::now(), false, &self.doc, &[&self.stylesheets, &self.shadow_sheets.keyframes], device);
        self.timings.style_ms = ms_since(t);
        self.images.select(&self.doc, device, &self.styles, None);
        self.layout(fonts);
        self.paint(fonts);
        true
    }

    /// Images due now and not asked for yet, visible ones first, then document order; at most 512 keys per page.
    /// Due are `<img>`s without `loading=lazy` that have a box, and lazy ones and background layers whose box
    /// is [`near`] what is shown at `scroll_y`. Nothing before [`Page::layout`].
    pub fn image_requests(&mut self, scroll_y: f32) -> Vec<ImageRequest> {
        self.settle_pictures();
        self.images.requests(&self.doc, self.boxes.as_ref(), scroll_y, self.viewport.1)
    }

    /// What the page's `<meta http-equiv="refresh">` asks for: after that time go to that address, `None` for the
    /// page itself again. The first one that can be read counts.
    pub fn refresh(&self) -> Option<(std::time::Duration, Option<Url>)> {
        let doc = &self.doc;
        doc.descendants(doc.root())
            .filter(|&n| doc.local_name(n) == Some("meta"))
            .filter(|&n| doc.attr(n, "http-equiv").is_some_and(|v| v.trim().eq_ignore_ascii_case("refresh")))
            .find_map(|n| nav::parse_refresh(doc.attr(n, "content")?, self.base.as_ref()))
    }

    /// What the display list lacks: a script that measures the page has it styled and laid out in between, and the
    /// next [`Page::restyle_changes`] finds nothing new. `Relayout`: laid out since the last [`Page::paint`].
    pub fn unpainted(&self) -> Update {
        self.unpainted
    }

    /// The `<img>`s whose picture loaded (`true`) or failed since the last call: scripts get their `load` or `error`.
    pub fn take_loaded_images(&mut self) -> Vec<(NodeId, bool)> {
        self.images.take_loaded()
    }

    /// Records the header result of `key`; what the page must do so it shows. An `<img>` whose size does not
    /// depend on the image gets it in its box at once (a repaint is enough).
    pub fn image_probed(&mut self, key: &str, probe: Probe) -> Update {
        let (update, fixed) = self.images.probed(&self.doc, &self.styles, key, probe);
        for n in fixed {
            self.show_picture(n);
        }
        update
    }

    /// Device size each key is painted at in the current display list (largest use; each side never above the
    /// image's; then capped to `MAX_BITMAP` keeping that ratio), for ready images only, sorted by key.
    pub fn wanted_sizes(&self, scale: f32) -> Vec<(Arc<str>, u32, u32)> {
        self.wanted_sizes_in(scale, f32::NEG_INFINITY, f32::INFINITY)
    }

    /// [`Page::wanted_sizes`] counting only the images whose painted area meets the document rows from `top` to
    /// `bottom` (CSS px, `bottom` excluded); a side that is not finite is unbounded. The window passes what is [`near`],
    /// so the bitmaps it keeps stay within its budget.
    pub fn wanted_sizes_in(&self, scale: f32, top: f32, bottom: f32) -> Vec<(Arc<str>, u32, u32)> {
        self.images.wanted(self.display.as_deref(), scale, top, bottom)
    }

    pub fn image_stats(&self) -> ImageStats {
        self.images.stats()
    }

    /// Height of the document in CSS px (0 before [`Page::paint`]).
    pub fn content_height(&self) -> f32 {
        self.display.as_ref().map_or(0.0, |d| d.extent.height)
    }

    /// The target of the link at (`x`, `y`) (document coordinates in CSS px): of the first `a` or `area` with an
    /// `href` at or above the element hit there, resolved against [`Page::base`]. `None` before [`Page::layout`],
    /// without such a link, for an empty `href` or one that does not resolve. Any scheme is returned.
    pub fn link_at(&self, x: f32, y: f32) -> Option<Url> {
        let hit = hit_test(self.boxes.as_ref()?, x, y)?;
        self.link_of(hit)
    }

    /// Like [`Page::link_at`] for a window `view_h` CSS px high with the page scrolled by `scroll` px: (`x`, `y`) is
    /// the point in document coordinates (the window row plus the scroll). `fixed` and `sticky` boxes are where
    /// they are painted.
    pub fn link_at_scrolled(&self, x: f32, y: f32, scroll: f32, view_h: f32) -> Option<Url> {
        let hit = hit_test_scrolled(self.boxes.as_ref()?, x, y, scroll, view_h)?;
        self.link_of(hit)
    }

    /// The target of the link `node` (an `a` or `area` with an `href`, or an element inside one), resolved against
    /// [`Page::base`].
    pub fn link_of_node(&self, node: NodeId) -> Option<Url> {
        self.link_of(node)
    }

    /// The link of the first `a` or `area` with an `href` at or above `hit`.
    fn link_of(&self, hit: NodeId) -> Option<Url> {
        let d = &self.doc;
        let link = d.around(hit)
            .into_iter()
            .find(|&n| matches!(d.local_name(n), Some("a" | "area")) && d.attr(n, "href").is_some())?;
        let href = d.attr(link, "href")?.trim();
        if href.is_empty() {
            return None;
        }
        resolve(self.base.as_ref(), href)
    }

    /// The top (document coordinates in CSS px) of the target of `#fragment` (without the `#`): the fragment is
    /// percent-decoded (UTF-8, invalid bytes replaced); the first element with that `id`, else the first `a` with
    /// that `name` (`None` if it has no box). Without such an element: 0 for an empty fragment or `top` (any case),
    /// else `None`. Always `None` before [`Page::layout`].
    pub fn anchor_top(&self, fragment: &str) -> Option<f32> {
        let tree = self.boxes.as_ref()?;
        let name = percent_decode(fragment);
        if !name.is_empty() {
            let d = &self.doc;
            let target = d
                .descendants(d.root())
                .find(|&n| d.attr(n, "id") == Some(&name))
                .or_else(|| {
                    d.descendants(d.root()).find(|&n| d.local_name(n) == Some("a") && d.attr(n, "name") == Some(&name))
                });
            if let Some(n) = target {
                return element_top(tree, n);
            }
        }
        (name.is_empty() || name.eq_ignore_ascii_case("top")).then_some(0.0)
    }
}

/// The width of `value` as `node` shows it (a password in bullets).
fn w(doc: &Document, fonts: &mut Fonts, style: &nexus_css::InheritedStyle, node: NodeId, value: &str) -> f32 {
    nexus_layout::text_width(fonts, style, &edit::shown(doc, node, value))
}

/// The highlight rects of a selection and the content box of its text.
struct SelectionPaint {
    content: Rect,
    rects: Vec<(Rect, Rgba)>,
}

/// `s` with every `%` and two hex digits replaced by that byte, as UTF-8 (invalid sequences become U+FFFD); a `%`
/// without two hex digits stays as it is.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |k: usize| bytes.get(k).and_then(|&b| (b as char).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    nexus_net::text_of(out)
}

/// Computed styles of `doc` with the UA sheet followed by the author sheets.
fn sheets_of<'a>(doc: &Document, author: &'a [Stylesheet]) -> Vec<&'a Stylesheet> {
    let mut sheets: Vec<&Stylesheet> = Vec::with_capacity(author.len() + 2);
    sheets.push(ua_stylesheet());
    if doc.quirks_mode != nexus_dom::QuirksMode::NoQuirks {
        sheets.push(nexus_css::ua_quirks_stylesheet());
    }
    sheets.extend(author.iter());
    sheets
}

/// The index of `cache` if it is for `device`, else one built now.
fn rule_index<'a>(cache: &'a mut Option<(Device, RuleIndex)>, doc: &Document, author: &[Stylesheet], device: &Device) -> &'a RuleIndex {
    if cache.as_ref().is_none_or(|(d, _)| d != device) {
        *cache = Some((*device, RuleIndex::new(&sheets_of(doc, author), device)));
    }
    &cache.as_ref().expect("filled above").1
}

/// Diagnostics: where the styles of a partial computation (`now`) are not those of a `full` one.
fn report_differences(doc: &Document, now: &StyleMap, full: &StyleMap, dirty: usize) {
    let wrong = (0..doc.len())
        .map(NodeId::from_index)
        .filter(|&n| now.get(n) != full.get(n) || now.before(n) != full.before(n) || now.after(n) != full.after(n))
        .collect::<Vec<_>>();
    eprintln!("restyle check: {dirty} dirty, {} different", wrong.len());
    for n in wrong.iter().take(5) {
        eprintln!("  different: <{}> id={:?} class={:?}", doc.local_name(*n).unwrap_or("-"), doc.attr(*n, "id"), doc.attr(*n, "class"));
        let (a, b) = (format!("{:?}", now.get(*n)), format!("{:?}", full.get(*n)));
        let fields: Vec<_> = a.split(", ").zip(b.split(", ")).filter(|(x, y)| x != y).take(4).collect();
        eprintln!("    now {fields:?}");
    }
}

/// `NEXUS_FULL_RESTYLE=1`: always style everything again (to compare against the partial restyle).
fn forced_full_restyle() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NEXUS_FULL_RESTYLE").is_some())
}

/// `NEXUS_RESTYLE_CHECK=1`: after each partial restyle, style everything again and report the differences.
fn restyle_check() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NEXUS_RESTYLE_CHECK").is_some())
}

fn styles_for(doc: &Document, author: &[Stylesheet], scopes: &nexus_css::Scopes, device: &Device, ix: Interaction) -> StyleMap {
    compute_styles_indexed(doc, &RuleIndex::new(&sheets_of(doc, author), device), scopes, device, ix)
}

/// Whether `change` can alter the picture only through styles: an attribute that neither layout nor paint read
/// themselves, outside of inline `<svg>` (whose markup is its picture).
fn only_styles_change(doc: &Document, change: &nexus_dom::Change) -> bool {
    let nexus_dom::Change::Attr(node, name) = change else { return false };
    let name: &str = name;
    let styles_only = matches!(name, "class" | "style" | "id" | "role" | "tabindex" | "title") || name.starts_with("data-") || name.starts_with("aria-");
    // Nothing but style sheets reads the attributes of a custom element (`<my-picture loaded>`).
    let custom = !matches!(name, "dir" | "lang" | "slot") && doc.local_name(*node).is_some_and(|n| n.contains('-'));
    (styles_only || custom) && std::iter::successors(Some(*node), |&n| doc.node(n).parent).all(|n| doc.local_name(n) != Some("svg"))
}

/// The `<img>` whose `src` alone decides its picture, if `change` is that `src`.
fn picture_swap(doc: &Document, change: &nexus_dom::Change) -> Option<NodeId> {
    let nexus_dom::Change::Attr(node, name) = change else { return None };
    let name: &str = name;
    let picture = doc.parent_element(*node).is_some_and(|p| doc.local_name(p) == Some("picture"));
    (name == "src" && doc.local_name(*node) == Some("img") && doc.attr(*node, "srcset").is_none() && !picture).then_some(*node)
}

/// The element whose only text a change of a text node may have exchanged; `Some(None)` for a text node that is gone
/// again, `None` for any other change.
fn text_swap(doc: &Document, change: &nexus_dom::Change) -> Option<Option<NodeId>> {
    use nexus_dom::Change;
    let is_text = |n: NodeId| matches!(doc.node(n).data, nexus_dom::NodeData::Text(_));
    let element = match *change {
        Change::Text(t) | Change::Added(t) if is_text(t) => match doc.node(t).parent {
            Some(parent) => parent,
            None => return Some(None),
        },
        Change::Removed { parent, node, .. } if is_text(node) => parent,
        _ => return None,
    };
    let alone = doc.node(element).first_child.is_some_and(|c| is_text(c) && doc.node(c).next_sibling.is_none());
    // Not where the markup is drawn (inline `<svg>`) or read as a sheet.
    let read = matches!(doc.local_name(element), Some("style" | "script"))
        || std::iter::successors(Some(element), |&n| doc.node(n).parent).any(|n| doc.local_name(n) == Some("svg"));
    (alone && !read).then_some(Some(element))
}

/// Copies the values that only change the picture (colors, opacity, transform) from `src` to `dst`.
fn copy_paint(dst: &mut ComputedStyle, src: &ComputedStyle) {
    let r = Arc::make_mut(&mut dst.reset);
    r.opacity = src.reset.opacity;
    r.background_color = src.reset.background_color;
    r.transform = src.reset.transform.clone();
    r.translate = src.reset.translate;
    r.transformed = src.reset.transformed;
    r.border_color = src.reset.border_color;
    r.filter = src.reset.filter.clone();
    r.backdrop_filter = src.reset.backdrop_filter.clone();
    r.mix_blend_mode = src.reset.mix_blend_mode;
    r.clip_path = src.reset.clip_path.clone();
    r.outline_color = src.reset.outline_color;
    r.text_decoration_color = src.reset.text_decoration_color;
    Arc::make_mut(&mut dst.inherited).color = src.inherited.color;
}

impl ImageLookup for Page {
    fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)> {
        self.images.background(url)
    }
}

/// A page opened from a file and the encoding its HTML was decoded with.
pub struct OpenedFile {
    pub page: Page,
    pub encoding: &'static str,
}

/// WHATWG "binary data byte" sniff on the first 8 KiB: control bytes that never occur
/// in text mean binary. Files with a byte-order mark (e.g. UTF-16) are always text.
fn looks_binary(bytes: &[u8]) -> bool {
    if nexus_dom::encoding_rs::Encoding::for_bom(bytes).is_some() {
        return false;
    }
    bytes[..bytes.len().min(8 * 1024)]
        .iter()
        .any(|&b| matches!(b, 0x00..=0x08 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F))
}

/// Why a file could not be opened as a page.
enum FileError {
    Unreadable(std::io::Error),
    Binary,
}

/// Loads the HTML file at `path`. If `url.txt` and `resources.txt` lie next to it (a saved corpus
/// page), linked stylesheets are loaded from there and `content-type.txt` is honored.
pub fn open_file(path: &Path, device: &Device) -> Result<OpenedFile, String> {
    let file_url = std::path::absolute(path).ok().and_then(|p| Url::from_file_path(p).ok());
    match open_path(path, file_url.as_ref(), device) {
        Ok(p) => Ok(p.opened),
        Err(FileError::Unreadable(e)) => Err(format!("cannot read {}: {e}", path.display())),
        Err(FileError::Binary) => Err("not an HTML/text file".into()),
    }
}

/// A file opened as a page; for a corpus page also the URL from `url.txt` and its resources.
struct OpenedPath {
    opened: OpenedFile,
    corpus: Option<(Url, Arc<CorpusLoader>)>,
}

/// [`open_file`] with `file_url` as the page URL of a plain file; also returns the URL from `url.txt` and the
/// loader of a corpus page.
fn open_path(path: &Path, file_url: Option<&Url>, device: &Device) -> Result<OpenedPath, FileError> {
    let bytes = std::fs::read(path).map_err(FileError::Unreadable)?;
    if looks_binary(&bytes) {
        return Err(FileError::Binary);
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let (corpus, content_type) = match CorpusLoader::open(dir) {
        Some((loader, base)) => {
            let ct = std::fs::read_to_string(dir.join("content-type.txt")).ok().map(|s| s.trim().to_owned());
            (Some((base, Arc::new(loader))), ct.filter(|s| !s.is_empty()))
        }
        None => (None, None),
    };
    let encoding = nexus_dom::decode_html(&bytes, content_type.as_deref()).encoding.name();
    let page_url = corpus.as_ref().map(|(url, _)| url).or(file_url);
    let loader: &dyn ResourceLoader = match &corpus {
        Some((_, loader)) => loader.as_ref(),
        None => &FileLoader,
    };
    let page = Page::load(&bytes, content_type.as_deref(), page_url, loader, device);
    Ok(OpenedPath { opened: OpenedFile { page, encoding }, corpus })
}

/// The document base URL: the first `<base href>`, resolved against the page URL.
fn document_base(doc: &Document, page_url: Option<&Url>) -> Option<Url> {
    let href = doc
        .descendants(doc.root())
        .find(|&n| doc.local_name(n) == Some("base") && doc.attr(n, "href").is_some())
        .and_then(|n| doc.attr(n, "href"));
    match href.and_then(|h| resolve(page_url, h)) {
        Some(url) => Some(url),
        None => page_url.cloned(),
    }
}

fn resolve(base: Option<&Url>, href: &str) -> Option<Url> {
    let href = href.trim();
    match base {
        Some(b) => b.join(href).ok(),
        None => Url::parse(href).ok(),
    }
}

fn media_matches(doc: &Document, el: NodeId, device: &Device) -> bool {
    doc.attr(el, "media").is_none_or(|m| parse_media_query_list(m).evaluate(device))
}

/// CSS bytes as text: UTF-8 with replacement characters, without a byte-order mark.
fn decode_css(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    nexus_net::text_of_slice(bytes)
}

/// The next [`Page::id`].
static PAGE_IDS: AtomicU64 = AtomicU64::new(0);

/// At most this many `@font-face` files per page.
const MAX_FONTS: usize = 32;

/// A page that can be shown before its fonts are here still waits this long for those its text needs: text that
/// changes its look right away is worse. Browsers do so for preloaded ones.
const FONTS_WAIT: Duration = Duration::from_millis(50);

/// Fetches one file per `@font-face` rule that applies to `device`: the first source in a format the font
/// database reads. A missing or unreadable file leaves the family to the fallback.
fn load_fonts(sheets: &[Stylesheet], base: Option<&Url>, loader: &dyn ResourceLoader, device: &Device) -> Vec<PageFont> {
    let mut rules = all_font_faces(sheets, device);
    rules.truncate(MAX_FONTS);
    let urls: Vec<Url> = rules
        .iter()
        .filter_map(|f| f.sources.iter().find(|s| readable_format(s.format.as_deref())))
        .filter_map(|s| absolute(base, &s.url))
        .collect();
    if !urls.is_empty() {
        loader.prefetch(&urls);
    }
    let mut out = Vec::new();
    for face in rules {
        let Some(source) = face.sources.iter().find(|s| readable_format(s.format.as_deref())) else { continue };
        let Some(url) = absolute(base, &source.url) else { continue };
        let Some(data) = loader.load(&url) else { continue };
        out.push(PageFont {
            family: face.family.clone(),
            weight: face.weight,
            italic: face.italic,
            ranges: face.unicode_range.clone(),
            data,
        });
    }
    out
}

/// The `@font-face` rules of `sheets` that apply to `device` and to text of the normal width, in their order.
fn all_font_faces<'a>(sheets: &'a [Stylesheet], device: &Device) -> Vec<&'a FontFace> {
    let mut rules = Vec::new();
    for sheet in sheets {
        font_face_rules(&sheet.rules, device, &mut rules);
    }
    // All text has the normal width: of each family only the faces that fit that best count, whatever their weight.
    let mut best: HashMap<String, (bool, f32)> = HashMap::new();
    let name = |f: &FontFace| f.family.trim().to_lowercase();
    for f in &rules {
        let rank = best.entry(name(f)).or_insert_with(|| f.stretch_rank());
        if f.stretch_rank() < *rank {
            *rank = f.stretch_rank();
        }
    }
    rules.retain(|f| best.get(&name(f)).is_none_or(|b| f.stretch_rank() == *b));
    rules
}

fn font_face_rules<'a>(rules: &'a [CssRule], device: &Device, out: &mut Vec<&'a FontFace>) {
    for rule in rules {
        match rule {
            CssRule::FontFace(f) => out.push(f),
            CssRule::Media(q, inner) if q.evaluate(device) => font_face_rules(inner, device, out),
            _ => {}
        }
    }
}

/// Whether Nexus reads this `format()`; `None` (no `format()`) is tried.
fn readable_format(format: Option<&str>) -> bool {
    matches!(format, None | Some("truetype" | "opentype" | "ttf" | "otf" | "sfnt" | "woff" | "woff2"))
}

/// `href` against `base`; an absolute `href` stays as it is.
fn absolute(base: Option<&Url>, href: &str) -> Option<Url> {
    match base {
        Some(base) => base.join(href).ok(),
        None => Url::parse(href).ok(),
    }
}

/// What the key of a sheet source starts with if a script loaded or adopted the sheet.
const LATER: &str = "\0later ";
const ADOPTED: &str = "\0adopted ";

/// Whether the `<style>` at `el` holds CSS.
fn is_css_style(doc: &Document, el: NodeId) -> bool {
    doc.attr(el, "type").is_none_or(|t| t.is_empty() || t.trim().eq_ignore_ascii_case("text/css"))
}

/// One `<style>` or `<link rel=stylesheet>` and the sheets it gave (its imports first, then itself).
struct SheetSource {
    el: NodeId,
    /// The text of a `<style>`, the URL of a `<link>`: the sheets are kept while this stays the same.
    key: String,
    sheets: Vec<Stylesheet>,
}

/// The stylesheets the page links, each once, at most `MAX_SHEETS`.
fn linked_sheets(doc: &Document, base: Option<&Url>, device: &Device) -> Vec<Url> {
    let mut seen = HashSet::new();
    doc.descendants(doc.root())
        .filter_map(|el| link_url(doc, el, base, device))
        .filter(|url| seen.insert(url.clone()))
        .take(MAX_SHEETS)
        .collect()
}

/// `<style>` and `<link rel=stylesheet>` in document order, with imports first.
fn collect_stylesheets(
    doc: &Document,
    base: Option<&Url>,
    loader: &dyn ResourceLoader,
    device: &Device,
) -> Vec<SheetSource> {
    let mut out = Vec::new();
    let mut imports = Imports { chain: Vec::new(), sheets: 0, loads: 0, urls: HashSet::new() };
    let first = linked_sheets(doc, base, device);
    imports.urls.extend(first.iter().cloned());
    if !first.is_empty() {
        loader.prefetch(&first);
    }
    for el in doc.descendants(doc.root()) {
        match doc.local_name(el) {
            Some("style") => {
                if is_css_style(doc, el) && media_matches(doc, el, device) {
                    let key = doc.text_content(el);
                    let mut sheets = Vec::new();
                    add_sheet(&key, base, false, loader, device, 0, &mut imports, &mut sheets);
                    out.push(SheetSource { el, key, sheets });
                }
            }
            Some("link") => {
                let Some(url) = link_url(doc, el, base, device) else { continue };
                if let Some(bytes) = imports.load(&url, loader) {
                    let mut sheets = Vec::new();
                    add_sheet(&decode_css(&bytes), Some(&url), true, loader, device, 0, &mut imports, &mut sheets);
                    out.push(SheetSource { el, key: url.to_string(), sheets });
                } else {
                    out.push(SheetSource { el, key: url.to_string(), sheets: Vec::new() });
                }
            }
            _ => {}
        }
    }
    out
}

/// The absolute URL of a `<link rel=stylesheet>` that applies to `device`; `None` for anything else.
fn link_url(doc: &Document, el: NodeId, base: Option<&Url>, device: &Device) -> Option<Url> {
    if doc.local_name(el) != Some("link") {
        return None;
    }
    let rel = doc.attr(el, "rel").unwrap_or("");
    let has = |token: &str| rel.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case(token));
    if !has("stylesheet") || has("alternate") || !media_matches(doc, el, device) {
        return None;
    }
    let href = doc.attr(el, "href").filter(|h| !h.trim().is_empty())?;
    resolve(base, href)
}

/// Parses `css`, appends its (media-matching) imports recursively, then the sheet itself.
fn add_sheet(
    css: &str,
    sheet_url: Option<&Url>,
    // Whether `sheet_url` is the sheet's own URL (not the document's, as for `<style>`); `url()`s resolve against it.
    external: bool,
    loader: &dyn ResourceLoader,
    device: &Device,
    depth: usize,
    imports: &mut Imports,
    out: &mut Vec<Stylesheet>,
) {
    imports.sheets += 1;
    let mut sheet = parse_stylesheet(css, Origin::Author);
    if let (true, Some(u)) = (external, sheet_url) {
        sheet.resolve_urls(&|s| u.join(s).ok().map(|j| std::sync::Arc::from(j.as_str())));
    }
    if depth < MAX_IMPORT_DEPTH {
        imports.chain.extend(sheet_url.cloned());
        // Only as many imports as the budget can still load are wanted, and only new URLs are announced.
        let room = MAX_SHEETS.saturating_sub(imports.sheets.max(imports.loads));
        let (mut wanted, mut fresh) = (Vec::new(), Vec::new());
        for rule in &sheet.rules {
            if wanted.len() >= room {
                break;
            }
            let CssRule::Import(href, media) = rule else { continue };
            if !media.evaluate(device) {
                continue;
            }
            let Some(url) = resolve(sheet_url, href) else { continue };
            // A cycle: the sheet is already being imported further up.
            if imports.chain.contains(&url) {
                continue;
            }
            if !imports.urls.contains(&url) {
                if imports.urls.len() >= MAX_SHEETS {
                    continue;
                }
                imports.urls.insert(url.clone());
                fresh.push(url.clone());
            }
            wanted.push(url);
        }
        if !fresh.is_empty() {
            loader.prefetch(&fresh);
        }
        for url in wanted {
            if let Some(bytes) = imports.load(&url, loader) {
                add_sheet(&decode_css(&bytes), Some(&url), true, loader, device, depth + 1, imports, out);
            }
        }
        if sheet_url.is_some() {
            imports.chain.pop();
        }
    }
    out.push(sheet);
}

/// State of following `@import`s on one page.
struct Imports {
    /// URLs of the sheets whose imports are being followed, outermost first.
    chain: Vec<Url>,
    /// Stylesheets started so far (inline, linked and imported).
    sheets: usize,
    /// Stylesheet loads asked of the loader so far, failed ones included.
    loads: usize,
    /// Distinct stylesheet URLs announced or loaded so far; at most `MAX_SHEETS`.
    urls: HashSet<Url>,
}

impl Imports {
    /// Loads the stylesheet at `url` if the budget allows: sheets and loads below `MAX_SHEETS`, and `url` known
    /// already or a new URL still fits.
    fn load(&mut self, url: &Url, loader: &dyn ResourceLoader) -> Option<Vec<u8>> {
        if self.sheets >= MAX_SHEETS || self.loads >= MAX_SHEETS {
            return None;
        }
        if !self.urls.contains(url) {
            if self.urls.len() >= MAX_SHEETS {
                return None;
            }
            self.urls.insert(url.clone());
        }
        self.loads += 1;
        loader.load(url)
    }
}

/// The images of the page and the controls of its media elements, for the display list.
struct MediaLookup<'a> {
    images: &'a PageImages,
    media: &'a MediaHub,
    /// The number of the frame the page is in.
    frame: u32,
}

impl ImageLookup for MediaLookup<'_> {
    fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)> {
        self.images.background(url)
    }

    fn media(&self, node: NodeId) -> Option<nexus_paint::MediaView> {
        self.media.view(node)
    }

    fn frame(&self, node: NodeId) -> Option<Arc<DisplayList>> {
        frames::picture(self.frame, node)
    }
}

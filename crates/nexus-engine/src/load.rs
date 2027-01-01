//! One entry point for loading a page from a file, a corpus copy or the network; the loader for
//! stylesheets from the network; the page shown when loading fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use nexus_css::Device;
use nexus_net::{Client, Kind, NetError, Response, ScriptRequest};

use crate::late::{self, Feed, Plan, Wake};
use crate::{looks_binary, ms_since, open_path, FileError, ImageSource, LateFonts, NoLoader, Page, ResourceLoader, Url};

/// Shown when a file cannot be read.
const FILE_UNREADABLE: &str = "Die Datei kann nicht gelesen werden.";
/// Shown for content that is not HTML (images, PDF, …).
const NOT_A_PAGE: &str = "Diese Art von Inhalt kann Lazuli nicht anzeigen.";
/// The page at [`crate::START`].
const START_PAGE: &str = include_str!("start.html");
/// Heading of the error page.
const ERROR_TITLE: &str = "Seite kann nicht geladen werden";

/// What to load: a file or a URL (without fragment). A `file:` URL loads the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    File(PathBuf),
    Url(Url),
    /// A page fetched with `POST` (a form submit) and its `application/x-www-form-urlencoded` body.
    Post { url: Url, body: Vec<u8> },
}

/// A loaded page (styled, not laid out yet) and where it came from.
pub struct Loaded {
    pub page: Page,
    /// Where the page came from: the final URL after redirects, or the absolute `file:` URL of a file.
    pub load_url: Url,
    /// What links resolve against: the URL from `url.txt` of a corpus page, else `load_url`.
    pub doc_url: Url,
    /// The encoding the HTML was decoded with.
    pub encoding: &'static str,
    /// Where the page's images come from: the network for an `http(s)` page, the corpus copies for a corpus page,
    /// files (and the network) for a plain file. A page shown with [`error_page`] has `ImageSource::default()`.
    pub images: ImageSource,
}

/// A page that could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    /// The URL or path as requested.
    pub url: String,
    /// What went wrong, in German for the user.
    pub message: String,
}

impl LoadError {
    fn new(url: impl Into<String>, message: &str) -> LoadError {
        LoadError { url: url.into(), message: message.to_owned() }
    }
}

/// Loads `target`: a file (with its corpus stylesheets) or an `http(s)` page with its stylesheets over `client`.
pub fn load_target(target: &Target, device: &Device, client: &Client) -> Result<Loaded, LoadError> {
    load_with(target, device, client, None)
}

/// Like [`load_target`], but a page from the network does not wait for the scripts that let it be shown before them
/// (`defer`, `async`, modules): `wake` is called, from any thread, when some came. Show the page then, and call
/// [`Page::finish_scripts`] each time as long as [`Page::scripts_left`].
pub fn load_target_early(target: &Target, device: &Device, client: &Client, wake: Wake) -> Result<Loaded, LoadError> {
    load_with(target, device, client, crate::script::uses_vm().then_some(wake))
}

fn load_with(target: &Target, device: &Device, client: &Client, wake: Option<Wake>) -> Result<Loaded, LoadError> {
    match target {
        Target::File(path) => load_file(path, &path.display().to_string(), None, device, client),
        Target::Url(url) if url.scheme() == "file" => match url.to_file_path() {
            Ok(path) => load_file(&path, url.as_str(), url.query(), device, client),
            Err(()) => Err(LoadError::new(url.as_str(), FILE_UNREADABLE)),
        },
        Target::Url(url) if url.as_str() == crate::START => Ok(load_own(START_PAGE, url, device)),
        Target::Url(url) => load_url(url, device, client, wake),
        Target::Post { url, body } => load_post(url, body, device, client, wake),
    }
}

/// The page `html` of the browser itself as if it came from `url`.
pub fn load_own(html: &str, url: &Url, device: &Device) -> Loaded {
    let page = Page::load(html.as_bytes(), Some("text/html; charset=utf-8"), Some(url), &NoLoader, device);
    Loaded { page, load_url: url.clone(), doc_url: url.clone(), encoding: "UTF-8", images: ImageSource::default() }
}

/// Loads `url` with a `POST` of `body`, as a form submit sends it.
fn load_post(url: &Url, body: &[u8], device: &Device, client: &Client, wake: Option<Wake>) -> Result<Loaded, LoadError> {
    let client = &client.for_browser();
    let t = Instant::now();
    let request = ScriptRequest {
        method: "POST".to_owned(),
        url: url.clone(),
        headers: vec![("content-type".to_owned(), "application/x-www-form-urlencoded".to_owned())],
        body: body.to_vec(),
    };
    let res = client.send(&request).map_err(|e| LoadError::new(url.as_str(), e.message()))?;
    let net_ms = ms_since(t);
    let content_type = res
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.clone());
    if !is_page(content_type.as_deref(), &res.body) {
        return Err(LoadError::new(url.as_str(), NOT_A_PAGE));
    }
    dump_html(&res.url, &res.body);
    let encoding = nexus_dom::decode_html(&res.body, content_type.as_deref()).encoding.name();
    let client = &client.for_page(&res.url);
    let loader = NetLoader::early(client, wake);
    let mut page = Page::load(&res.body, content_type.as_deref(), Some(&res.url), &loader, device);
    page.timings.net_ms = net_ms;
    let images = ImageSource { client: Some(client.clone()), ..ImageSource::default() };
    Ok(Loaded { page, load_url: res.url.clone(), doc_url: res.url, encoding, images })
}

fn load_file(path: &Path, requested: &str, query: Option<&str>, device: &Device, client: &Client) -> Result<Loaded, LoadError> {
    let mut file_url = std::path::absolute(path)
        .ok()
        .and_then(|p| Url::from_file_path(p).ok())
        .ok_or_else(|| LoadError::new(requested, FILE_UNREADABLE))?;
    // The page keeps the query a form sent (the bar and `location.search` show it), also when it comes from a file.
    if let Some(query) = query {
        file_url.set_query(Some(query));
    }
    match open_path(path, Some(&file_url), device) {
        Ok(p) => {
            let (doc_url, images) = match p.corpus {
                Some((url, corpus)) => (url, ImageSource { corpus: Some(corpus), ..ImageSource::default() }),
                None => (file_url.clone(), ImageSource { client: Some(client.clone()), files: true, ..ImageSource::default() }),
            };
            Ok(Loaded { page: p.opened.page, load_url: file_url, doc_url, encoding: p.opened.encoding, images })
        }
        Err(FileError::Unreadable(_)) => Err(LoadError::new(requested, FILE_UNREADABLE)),
        Err(FileError::Binary) => Err(LoadError::new(requested, NOT_A_PAGE)),
    }
}

/// Diagnostics: with `NEXUS_DUMP_HTML=<dir>` every loaded document is saved there as `<n>.html` (and its URL in `<n>.url`).
fn dump_html(url: &Url, body: &[u8]) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let Some(dir) = std::env::var_os("NEXUS_DUMP_HTML") else { return };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let _ = std::fs::write(dir.join(format!("{n}.html")), body);
    let _ = std::fs::write(dir.join(format!("{n}.url")), url.as_str());
}

fn load_url(url: &Url, device: &Device, client: &Client, wake: Option<Wake>) -> Result<Loaded, LoadError> {
    let client = &client.for_browser().for_page(url);
    let t = Instant::now();
    let loader = NetLoader::early(client, wake);
    // Like a browser's preload scanner: while the document is still arriving, start fetching the scripts and
    // stylesheets already in it (the server sends the head first and builds the rest for another half second).
    // `NEXUS_PRELOAD=0` waits for the whole document first, as before.
    let res = if std::env::var_os("NEXUS_PRELOAD").is_some_and(|v| v == "0") {
        client.fetch(url, Kind::Document)
    } else {
        let mut scanner = PreloadScanner::default();
        let mut found = Vec::new();
        client.fetch_streaming(url, Kind::Document, &mut |base, body| {
            client.arrived_at(base);
            found.clear();
            scanner.scan(body, base, &mut found);
            for (u, k, waits) in found.drain(..) {
                loader.start_early(u, k, waits);
            }
            for u in scanner.take_preconnect() {
                client.preconnect(&u);
            }
        })
    }
    .map_err(|e| LoadError::new(url.as_str(), e.message()))?;
    client.arrived_at(&res.url);
    let net_ms = ms_since(t);
    crate::perf(t, format_args!("load: document here ({} bytes)", res.body.len()));
    if !is_page(res.content_type.as_deref(), &res.body) {
        return Err(LoadError::new(url.as_str(), NOT_A_PAGE));
    }
    dump_html(&res.url, &res.body);
    let content_type = res.content_type.as_deref();
    let encoding = nexus_dom::decode_html(&res.body, content_type).encoding.name();
    let mut page = Page::load(&res.body, content_type, Some(&res.url), &loader, device);
    page.timings.net_ms = net_ms;
    let images = ImageSource { client: Some(client.clone()), ..ImageSource::default() };
    Ok(Loaded { page, load_url: res.url.clone(), doc_url: res.url, encoding, images })
}

/// Whether a response is shown as a page: HTML or XHTML by its type; without a type, anything that is
/// not binary.
fn is_page(content_type: Option<&str>, body: &[u8]) -> bool {
    let mime = content_type.map(|ct| ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase());
    match mime.as_deref() {
        None | Some("") => !looks_binary(body),
        Some(mime) => mime == "text/html" || mime == "application/xhtml+xml",
    }
}

/// The page shown instead of one that could not be loaded: heading, message and URL.
pub fn error_page(err: &LoadError, device: &Device) -> Page {
    let html = format!(
        "<!DOCTYPE html><html lang=de><head><meta charset=utf-8><title>{ERROR_TITLE}</title>\
         <style>body{{font-family:sans-serif;margin:40px}}</style></head>\
         <body><h1>{ERROR_TITLE}</h1><p>{}</p><p>{}</p></body></html>",
        escape(&err.message),
        escape(&err.url),
    );
    Page::load(html.as_bytes(), Some("text/html; charset=utf-8"), None, &NoLoader, device)
}

/// `text` with the HTML special characters escaped.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// One fetch of a loader: empty while it is under way, then the body (`None`: failed or not 2xx).
struct Slot {
    done: Mutex<Option<Option<Vec<u8>>>>,
    cv: Condvar,
}

impl Slot {
    fn new() -> Arc<Slot> {
        Arc::new(Slot { done: Mutex::new(None), cv: Condvar::new() })
    }

    fn fill(&self, body: Option<Vec<u8>>) {
        let mut d = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if d.is_none() {
            *d = Some(body);
        }
        self.cv.notify_all();
    }

    fn wait(&self) -> Option<Vec<u8>> {
        let mut d = self.done.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(body) = d.as_ref() {
                return body.clone();
            }
            d = self.cv.wait(d).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Fills its slot with "failed" when dropped unfilled (a fetch thread that panicked must not leave a waiter hanging).
struct FillOnDrop(Arc<Slot>);

impl Drop for FillOnDrop {
    fn drop(&mut self) {
        self.0.fill(None);
    }
}

/// Loads stylesheets over the network for one page. `prefetch` fetches in parallel and keeps the bodies
/// until the loader is dropped; only 2xx bodies count as stylesheets. Fetches that were started early (while the
/// document was still arriving, see [`PreloadScanner`]) are waited for instead of being started again.
pub struct NetLoader<'a> {
    client: &'a Client,
    /// Fetched stylesheets and scripts by URL without fragment.
    cache: Arc<Mutex<HashMap<String, Arc<Slot>>>>,
    /// Early fetches under way: those the first picture waits for, and the others, which take no place away from them.
    early: [Arc<AtomicUsize>; 2],
    /// Whom to tell that a script came which the first picture did not wait for; `None`: it waits for all of them.
    wake: Mutex<Option<Wake>>,
    /// The same for fonts.
    fonts_wake: Mutex<Option<Wake>>,
}

impl<'a> NetLoader<'a> {
    pub fn new(client: &'a Client) -> NetLoader<'a> {
        NetLoader { client, cache: Arc::new(Mutex::new(HashMap::new())), early: Default::default(), wake: Mutex::new(None), fonts_wake: Mutex::new(None) }
    }

    /// For a page that is shown before all of it is here, if there is somebody to `wake`.
    fn early(client: &'a Client, wake: Option<Wake>) -> NetLoader<'a> {
        let Some(wake) = wake else { return NetLoader::new(client) };
        let shared = Arc::new(Mutex::new(wake));
        let one = || -> Option<Wake> {
            let shared = shared.clone();
            Some(Box::new(move || (shared.lock().unwrap_or_else(|e| e.into_inner()))()))
        };
        NetLoader { wake: Mutex::new(one()), fonts_wake: Mutex::new(one()), ..NetLoader::new(client) }
    }

    fn cache(&self) -> MutexGuard<'_, HashMap<String, Arc<Slot>>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts fetching `url` on its own thread now, unless it is under way or done already (or too much is under way:
    /// then the normal path fetches it later).
    fn start_early(&self, url: Url, kind: Kind, waits: bool) {
        const MAX_EARLY: usize = 8;
        let early = &self.early[usize::from(waits)];
        let k = key(&url);
        let slot = {
            let mut cache = self.cache();
            if cache.contains_key(&k) || early.load(Ordering::SeqCst) >= MAX_EARLY {
                return;
            }
            let slot = Slot::new();
            cache.insert(k, slot.clone());
            slot
        };
        early.fetch_add(1, Ordering::SeqCst);
        let (client, under_way) = (self.client.clone(), early.clone());
        let spawned = std::thread::Builder::new().spawn({
            let slot = slot.clone();
            move || {
                let guard = FillOnDrop(slot.clone());
                slot.fill(ok_body(client.fetch(&url, kind)));
                under_way.fetch_sub(1, Ordering::SeqCst);
                drop(guard);
            }
        });
        if spawned.is_err() {
            early.fetch_sub(1, Ordering::SeqCst);
            slot.fill(None);
        }
    }
}

/// The cache key: the URL without its fragment (fetches leave it out too).
fn key(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    url.into()
}

fn ok_body(res: Result<Response, NetError>) -> Option<Vec<u8>> {
    match res {
        Ok(r) if (200..300).contains(&r.status) => Some(r.body),
        _ => None,
    }
}

impl NetLoader<'_> {
    fn get(&self, url: &Url, kind: Kind) -> Option<Vec<u8>> {
        let key = key(url);
        let (slot, mine) = {
            let mut cache = self.cache();
            match cache.get(&key) {
                Some(s) => (s.clone(), false),
                None => {
                    let s = Slot::new();
                    cache.insert(key, s.clone());
                    (s, true)
                }
            }
        };
        if !mine {
            return slot.wait();
        }
        let guard = FillOnDrop(slot.clone());
        let body = ok_body(self.client.fetch(url, kind));
        slot.fill(body.clone());
        drop(guard);
        body
    }

    fn get_many(&self, urls: &[Url], kind: Kind) {
        let wanted: Vec<(Url, Arc<Slot>)> = {
            let mut cache = self.cache();
            let mut out = Vec::new();
            for url in urls {
                let k = key(url);
                if !cache.contains_key(&k) {
                    let slot = Slot::new();
                    cache.insert(k, slot.clone());
                    out.push((url.clone(), slot));
                }
            }
            out
        };
        if wanted.is_empty() {
            return;
        }
        let guards: Vec<FillOnDrop> = wanted.iter().map(|(_, s)| FillOnDrop(s.clone())).collect();
        let list: Vec<Url> = wanted.iter().map(|(u, _)| u.clone()).collect();
        let results = self.client.fetch_many(&list, kind);
        for ((_, slot), res) in wanted.iter().zip(results) {
            slot.fill(ok_body(res));
        }
        drop(guards);
    }
}

/// What a browser's preload scanner does: reads the start of a document while the rest is still arriving and finds
/// the scripts and stylesheets to fetch. Call [`PreloadScanner::scan`] with the body so far each time more came; every
/// resource is reported once, with whether the first picture does without it (`defer`, `async`, modules). Text inside inline `<script>`, `<style>` and `<noscript>` is not looked at.
#[derive(Default)]
pub(crate) struct PreloadScanner {
    /// Hosts named by `<link rel=preconnect|dns-prefetch>` that nobody has taken yet (see [`PreloadScanner::take_preconnect`]).
    preconnect: Vec<Url>,
    pos: usize,
    /// Inside an inline element until its end tag (the name).
    skip_to: Option<&'static str>,
    seen: HashSet<String>,
}

fn find_ci(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

/// Parses the attributes of the tag whose name ends at `i`; returns them and the position after `>`, or `None` when
/// the tag is not complete yet.
fn tag_attrs(b: &[u8], mut i: usize) -> Option<(Vec<(String, String)>, usize)> {
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        if b[i] == b'>' {
            return Some((attrs, i + 1));
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'/' | b'>') {
            i += 1;
        }
        let name = String::from_utf8_lossy(&b[start..i]).to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= b.len() {
                return None;
            }
            if b[i] == b'"' || b[i] == b'\'' {
                let q = b[i];
                let from = i + 1;
                let end = b[from..].iter().position(|&c| c == q)? + from;
                value = String::from_utf8_lossy(&b[from..end]).into_owned();
                i = end + 1;
            } else {
                let from = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                if i >= b.len() {
                    return None;
                }
                value = String::from_utf8_lossy(&b[from..i]).into_owned();
            }
        }
        if !name.is_empty() {
            attrs.push((name, value));
        }
    }
}

impl PreloadScanner {
    /// The `https` URLs of `preconnect` / `dns-prefetch` hints found since the last call (each origin once).
    pub(crate) fn take_preconnect(&mut self) -> Vec<Url> {
        std::mem::take(&mut self.preconnect)
    }

    /// The new `(url, kind)` pairs found in `html` (the whole body so far, resolved against `base`).
    pub(crate) fn scan(&mut self, html: &[u8], base: &Url, out: &mut Vec<(Url, Kind, bool)>) {
        let mut i = self.pos;
        loop {
            if let Some(end_tag) = self.skip_to {
                let close = format!("</{end_tag}");
                match find_ci(html, close.as_bytes(), i) {
                    Some(at) => {
                        self.skip_to = None;
                        i = at + close.len();
                    }
                    None => {
                        // The end tag may be cut in two: look again from a little before the end.
                        self.pos = i.max(html.len().saturating_sub(close.len()));
                        return;
                    }
                }
                continue;
            }
            let Some(lt) = html[i..].iter().position(|&c| c == b'<').map(|p| p + i) else {
                self.pos = html.len();
                return;
            };
            if html.len() - lt < 4 && b"<!--".starts_with(&html[lt..]) {
                // Maybe the start of a comment: wait for more.
                self.pos = lt;
                return;
            }
            if html[lt..].starts_with(b"<!--") {
                match find_ci(html, b"-->", lt + 4) {
                    Some(at) => {
                        i = at + 3;
                        continue;
                    }
                    None => {
                        self.pos = lt;
                        return;
                    }
                }
            }
            let mut j = lt + 1;
            while j < html.len() && (html[j].is_ascii_alphanumeric() || html[j] == b'-') {
                j += 1;
            }
            if j >= html.len() {
                self.pos = lt;
                return;
            }
            let name = String::from_utf8_lossy(&html[lt + 1..j]).to_ascii_lowercase();
            if !matches!(name.as_str(), "script" | "link" | "style" | "noscript") {
                i = j.max(lt + 1);
                continue;
            }
            let Some((attrs, end)) = tag_attrs(html, j) else {
                self.pos = lt;
                return;
            };
            let attr = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
            match name.as_str() {
                "script" => {
                    match attr("src") {
                        Some(src) => {
                            let classic = crate::script::is_classic_type(attr("type"));
                            let module = attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("module"));
                            if module || classic && attr("nomodule").is_none() {
                                if let Some(url) = crate::script::early_script_url(base, &src.replace("&amp;", "&")) {
                                    if self.seen.insert(url.to_string()) {
                                        let waits = module || attr("async").is_some() || attr("defer").is_some();
                                        out.push((url, Kind::Script, waits));
                                    }
                                }
                            }
                        }
                        None => self.skip_to = Some("script"),
                    }
                    // A script with a source has no content worth reading, but its end tag follows: skip to it too.
                    if attr("src").is_some() {
                        self.skip_to = Some("script");
                    }
                }
                "link" => {
                    let rel = attr("rel").unwrap_or("").to_ascii_lowercase();
                    let tokens: Vec<&str> = rel.split_ascii_whitespace().collect();
                    let media_ok = attr("media").map_or(true, |m| {
                        let m = m.trim().to_ascii_lowercase();
                        m.is_empty() || m == "all" || m == "screen"
                    });
                    if (tokens.contains(&"preconnect") || tokens.contains(&"dns-prefetch")) && let Some(href) = attr("href") && let Ok(u) = base.join(&href.replace("&amp;", "&")) {
                        if u.scheme() == "https" && u.host_str().is_some() && self.seen.insert(format!("preconnect {}", u.origin().ascii_serialization())) && self.seen.len() < 64 {
                            self.preconnect.push(u);
                        }
                    }
                    if tokens.contains(&"stylesheet") && !tokens.contains(&"alternate") && media_ok && attr("disabled").is_none() {
                        if let Some(href) = attr("href") {
                            if let Ok(url) = base.join(href.trim().replace("&amp;", "&").as_str()) {
                                if matches!(url.scheme(), "http" | "https") && self.seen.insert(url.to_string()) {
                                    out.push((url, Kind::Stylesheet, false));
                                }
                            }
                        }
                    }
                }
                "style" => self.skip_to = Some("style"),
                _ => self.skip_to = Some("noscript"),
            }
            i = end;
        }
    }
}

impl ResourceLoader for NetLoader<'_> {
    fn fetch_late(&self, plan: Plan) -> Option<Arc<Feed>> {
        const WORKERS: usize = 8;
        let wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        let feed = Feed::new(wake);
        let workers = plan.wanted.len().min(WORKERS);
        let plan = Arc::new(Mutex::new(plan));
        let mut started = 0;
        for _ in 0..workers {
            let (client, cache, early) = (self.client.clone(), self.cache.clone(), self.early.clone());
            let (plan, feed) = (plan.clone(), Arc::downgrade(&feed));
            let thread = std::thread::Builder::new().name("late scripts".into());
            started += usize::from(thread.spawn(move || late::work(&plan, &feed, &NetLoader { cache, early, ..NetLoader::new(&client) })).is_ok());
        }
        // Without threads the page waits, as it would without this.
        if started == 0 {
            late::work(&plan, &Arc::downgrade(&feed), self);
        }
        Some(feed)
    }

    fn late_fonts(&self) -> Option<LateFonts> {
        let wake = self.fonts_wake.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        let client = self.client.clone();
        Some(LateFonts { fetch: Arc::new(move |url| ok_body(client.fetch(url, Kind::Stylesheet))), wake })
    }

    fn client(&self) -> Option<Client> {
        Some(self.client.clone())
    }

    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        self.get(url, Kind::Stylesheet)
    }

    fn prefetch(&self, urls: &[Url]) {
        self.get_many(urls, Kind::Stylesheet);
    }

    fn load_script(&self, url: &Url) -> Option<Vec<u8>> {
        self.get(url, Kind::Script)
    }

    fn prefetch_scripts(&self, urls: &[Url]) {
        self.get_many(urls, Kind::Script);
    }

    fn prefetch_page(&self, sheets: &[Url], scripts: &[Url]) {
        std::thread::scope(|scope| {
            scope.spawn(|| self.get_many(scripts, Kind::Script));
            self.get_many(sheets, Kind::Stylesheet);
        });
    }
}

#[cfg(test)]
mod scanner_tests {
    use super::*;

    fn scan_all(html: &str, chunk: usize) -> Vec<(String, Kind, bool)> {
        let base = Url::parse("https://example.test/a/page.html").unwrap();
        let mut sc = PreloadScanner::default();
        let mut out = Vec::new();
        let bytes = html.as_bytes();
        let mut end = chunk.min(bytes.len());
        loop {
            sc.scan(&bytes[..end], &base, &mut out);
            if end == bytes.len() {
                break;
            }
            end = (end + chunk).min(bytes.len());
        }
        out.into_iter().map(|(u, k, w)| (u.to_string(), k, w)).collect()
    }

    const DOC: &str = r#"<!DOCTYPE html><html><head>
        <link rel="stylesheet" href="/s.css?a=1&amp;b=2">
        <link rel=stylesheet href=rel.css>
        <link rel="stylesheet" media="print" href="/print.css">
        <link rel="alternate stylesheet" href="/alt.css">
        <link rel="icon" href="/favicon.ico">
        <script src="https://cdn.test/lib.js" async></script>
        <script type="module" src="/mod.js"></script>
        <script nomodule src="/old.js"></script>
        <script>var s = "<script src='/inline-string.js'><\/script>"; var l = '<link rel=stylesheet href=/no.css>';</script>
        <!-- <script src="/commented.js"></script> -->
        <style>a { background: url("<script src=/x.js>") }</style>
        <noscript><link rel="stylesheet" href="/noscript.css"></noscript>
        <script src='/last.js'></script>
        </head><body><script src="/body.js"></script></body></html>"#;

    #[test]
    fn finds_what_a_browser_would_fetch_and_nothing_inside_inline_text() {
        let found = scan_all(DOC, 1 << 20);
        let urls: Vec<&str> = found.iter().map(|(u, ..)| u.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://example.test/s.css?a=1&b=2",
                "https://example.test/a/rel.css",
                "https://cdn.test/lib.js",
                "https://example.test/mod.js",
                "https://example.test/last.js",
                "https://example.test/body.js",
            ]
        );
        assert_eq!(found[0].1, Kind::Stylesheet);
        assert_eq!(found[2].1, Kind::Script);
        assert_eq!(found.iter().map(|f| f.2).collect::<Vec<_>>(), [false, false, true, true, false, false]);
    }

    #[test]
    fn the_same_result_however_the_document_is_cut() {
        let whole = scan_all(DOC, 1 << 20);
        for chunk in [1, 2, 3, 5, 7, 13, 64, 100] {
            assert_eq!(scan_all(DOC, chunk), whole, "chunk size {chunk}");
        }
    }

    #[test]
    fn a_script_for_the_player_is_left_out_as_the_loader_leaves_it_out() {
        let found = scan_all(r#"<script src="/s/player/abc/player_ias.vflset/de_DE/base.js"></script><script src="/ok.js"></script>"#, 10);
        assert_eq!(found.len(), 1);
        assert!(found[0].0.ends_with("/ok.js"));
    }

    #[test]
    fn finds_preconnect_hints_once_per_origin_and_only_https() {
        let base = Url::parse("https://example.test/a/page.html").unwrap();
        let html = r#"<head><link rel="preconnect" href="https://img.example.test">
            <link rel="dns-prefetch" href="https://img.example.test/other">
            <link rel="preconnect" href="//cdn.example.test/">
            <link rel="preconnect" href="http://plain.example.test">
            <!-- <link rel="preconnect" href="https://hidden.example.test"> -->"#;
        for chunk in [1, 7, html.len()] {
            let mut sc = PreloadScanner::default();
            let mut out = Vec::new();
            let mut got = Vec::new();
            let mut end = chunk.min(html.len());
            loop {
                sc.scan(&html.as_bytes()[..end], &base, &mut out);
                got.extend(sc.take_preconnect().into_iter().map(|u| u.host_str().unwrap().to_owned()));
                if end == html.len() {
                    break;
                }
                end = (end + chunk).min(html.len());
            }
            assert_eq!(got, ["img.example.test", "cdn.example.test"], "chunk {chunk}");
        }
    }
}

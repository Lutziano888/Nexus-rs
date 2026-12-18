//! One entry point for loading a page from a file, a corpus copy or the network; the loader for
//! stylesheets from the network; the page shown when loading fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use nexus_css::Device;
use nexus_net::{Client, Kind, NetError, Response, ScriptRequest};

use crate::{looks_binary, ms_since, open_path, FileError, ImageSource, NoLoader, Page, ResourceLoader, Url};

/// Shown when a file cannot be read.
const FILE_UNREADABLE: &str = "Die Datei kann nicht gelesen werden.";
/// Shown for content that is not HTML (images, PDF, …).
const NOT_A_PAGE: &str = "Diese Art von Inhalt kann Nexus nicht anzeigen.";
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
    match target {
        Target::File(path) => load_file(path, &path.display().to_string(), None, device, client),
        Target::Url(url) if url.scheme() == "file" => match url.to_file_path() {
            Ok(path) => load_file(&path, url.as_str(), url.query(), device, client),
            Err(()) => Err(LoadError::new(url.as_str(), FILE_UNREADABLE)),
        },
        Target::Url(url) => load_url(url, device, client),
        Target::Post { url, body } => load_post(url, body, device, client),
    }
}

/// Loads `url` with a `POST` of `body`, as a form submit sends it.
fn load_post(url: &Url, body: &[u8], device: &Device, client: &Client) -> Result<Loaded, LoadError> {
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
    let loader = NetLoader::new(client);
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
                None => (file_url.clone(), ImageSource { client: Some(client.clone()), corpus: None, files: true }),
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

fn load_url(url: &Url, device: &Device, client: &Client) -> Result<Loaded, LoadError> {
    let t = Instant::now();
    let res = client.fetch(url, Kind::Document).map_err(|e| LoadError::new(url.as_str(), e.message()))?;
    let net_ms = ms_since(t);
    if !is_page(res.content_type.as_deref(), &res.body) {
        return Err(LoadError::new(url.as_str(), NOT_A_PAGE));
    }
    dump_html(&res.url, &res.body);
    let content_type = res.content_type.as_deref();
    let encoding = nexus_dom::decode_html(&res.body, content_type).encoding.name();
    let loader = NetLoader::new(client);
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
fn escape(text: &str) -> String {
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

/// Loads stylesheets over the network for one page. `prefetch` fetches in parallel and keeps the bodies
/// until the loader is dropped; only 2xx bodies count as stylesheets.
pub struct NetLoader<'a> {
    client: &'a Client,
    /// Fetched stylesheets by URL without fragment; `None` for failed fetches and non-2xx responses.
    cache: Mutex<HashMap<String, Option<Vec<u8>>>>,
}

impl<'a> NetLoader<'a> {
    pub fn new(client: &'a Client) -> NetLoader<'a> {
        NetLoader { client, cache: Mutex::new(HashMap::new()) }
    }

    fn cache(&self) -> MutexGuard<'_, HashMap<String, Option<Vec<u8>>>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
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
        if let Some(body) = self.cache().get(&key) {
            return body.clone();
        }
        let body = ok_body(self.client.fetch(url, kind));
        self.cache().insert(key, body.clone());
        body
    }

    fn get_many(&self, urls: &[Url], kind: Kind) {
        let wanted: Vec<Url> = {
            let cache = self.cache();
            let mut seen = HashSet::new();
            urls.iter().filter(|url| !cache.contains_key(&key(url)) && seen.insert(key(url))).cloned().collect()
        };
        if wanted.is_empty() {
            return;
        }
        let results = self.client.fetch_many(&wanted, kind);
        let mut cache = self.cache();
        for (url, res) in wanted.iter().zip(results) {
            cache.insert(key(url), ok_body(res));
        }
    }
}

impl ResourceLoader for NetLoader<'_> {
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

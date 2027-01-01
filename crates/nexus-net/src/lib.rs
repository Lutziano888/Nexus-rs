//! Nexus net: HTTP(S) fetching over ureq (rustls with ring) with the browser's limits.
//!
//! One [`Client`] shares connections and cookies between all its fetches. Bodies are
//! bounded: a document over its limit is cut off, a stylesheet or an image over its limit is an error.

use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use url::Url;

#[cfg(feature = "test-server")]
mod test_server;
#[cfg(feature = "test-server")]
pub use test_server::{Reply, Request, TestServer};

/// The User-Agent sent with every request.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1";

/// The `User-Agent` the browser sends: [`USER_AGENT`], or `NEXUS_USER_AGENT` (to try how a site reacts to another one).
pub fn user_agent() -> &'static str {
    static UA: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    UA.get_or_init(|| std::env::var("NEXUS_USER_AGENT").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| USER_AGENT.to_owned()))
}
/// The Accept-Language sent with every request.
pub const ACCEPT_LANGUAGE: &str = "de,en;q=0.8";
/// Most fetches `fetch_many` runs at the same time.
pub const MAX_PARALLEL: usize = 6;
/// Requests at the same time to a server that speaks HTTP/2.
pub const MAX_PARALLEL_H2: usize = 24;

/// Limits of one fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Time to resolve the name and open the connection (TLS included).
    pub connect: Duration,
    /// Time for the whole fetch: redirects, headers and body.
    pub total: Duration,
    /// Most redirects followed.
    pub redirects: u32,
    /// Most body bytes of a document; more are cut off.
    pub html_bytes: u64,
    /// Most body bytes of a stylesheet; more is an error.
    pub css_bytes: u64,
    /// Most body bytes of an image; more is an error.
    pub image_bytes: u64,
    /// Most body bytes of a script; more is an error.
    pub script_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            connect: Duration::from_secs(10),
            total: Duration::from_secs(30),
            redirects: 10,
            html_bytes: 16 << 20,
            css_bytes: 4 << 20,
            image_bytes: 16 << 20,
            script_bytes: 16 << 20,
        }
    }
}

/// What is fetched; picks the size limit and the Accept header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Stylesheet,
    Image,
    Script,
}

impl Kind {
    fn accept(self) -> &'static str {
        match self {
            Kind::Document => "text/html,*/*;q=0.8",
            Kind::Stylesheet => "text/css,*/*;q=0.1",
            Kind::Script => "*/*",
            Kind::Image => "image/webp,image/png,image/jpeg,image/gif,*/*;q=0.5",
        }
    }
}

/// A header that never leaves: the request goes out without the user's cookies.
const OMIT_COOKIES: &str = "x-nexus-omit-cookies";

/// Tells the script's side where the answer came from in the end.
const FINAL_URL: &str = "x-nexus-url";
/// Behind the content type of a cached answer: its server lets every origin read it.
const FOR_ALL: &str = "; nexus-any-origin";

/// A request made by a script.
#[derive(Clone, Debug)]
pub struct ScriptRequest {
    pub method: String,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// The answer to a [`ScriptRequest`], any status; header names are lower case.
#[derive(Clone, Debug)]
pub struct ScriptReply {
    pub url: Url,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// A response with any status (4xx and 5xx included).
#[derive(Clone, Debug)]
pub struct Response {
    /// The final URL after redirects.
    pub url: Url,
    pub status: u16,
    pub content_type: Option<String>,
    /// The decoded body (gzip and brotli undone).
    pub body: Vec<u8>,
    /// True if the body was cut off at the document limit.
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetErrorKind {
    /// Not an http or https URL.
    Scheme,
    /// The host name does not resolve.
    Dns,
    Connect,
    Tls,
    Timeout,
    TooManyRedirects,
    /// A stylesheet or an image over its size limit.
    TooLarge,
    /// The page may not load this (see [`Gate`]).
    Blocked,
    /// Anything else: bad HTTP, bad encoding, bad URL.
    Protocol,
}

/// A failed fetch: the kind decides the message, `detail` is for logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetError {
    pub kind: NetErrorKind,
    pub detail: String,
}

impl NetError {
    /// The German message shown to the user.
    pub fn message(&self) -> &'static str {
        match self.kind {
            NetErrorKind::Scheme => "Diese Adresse kann Lazuli nicht öffnen.",
            NetErrorKind::Dns => "Der Server wurde nicht gefunden.",
            NetErrorKind::Connect => "Keine Verbindung zum Server.",
            NetErrorKind::Tls => "Die sichere Verbindung ist fehlgeschlagen.",
            NetErrorKind::Timeout => "Der Server hat nicht rechtzeitig geantwortet.",
            NetErrorKind::TooManyRedirects => "Zu viele Weiterleitungen.",
            NetErrorKind::Blocked => "Das wird nicht geladen.",
            NetErrorKind::TooLarge | NetErrorKind::Protocol => "Die Antwort des Servers ist fehlerhaft.",
        }
    }

    fn from_ureq(err: ureq::Error) -> NetError {
        NetError { kind: kind_of(&err), detail: err.to_string() }
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message(), self.detail)
    }
}

impl std::error::Error for NetError {}

/// Windows: `WSAHOST_NOT_FOUND` and `WSANO_DATA`, what name resolution fails with.
const WSAHOST_NOT_FOUND: i32 = 11001;
const WSANO_DATA: i32 = 11004;

fn kind_of(err: &ureq::Error) -> NetErrorKind {
    use ureq::Error as E;
    match err {
        E::HostNotFound => NetErrorKind::Dns,
        E::Io(e) => match e.raw_os_error() {
            Some(WSAHOST_NOT_FOUND | WSANO_DATA) => NetErrorKind::Dns,
            _ if e.kind() == std::io::ErrorKind::TimedOut => NetErrorKind::Timeout,
            _ => NetErrorKind::Connect,
        },
        E::ConnectionFailed => NetErrorKind::Connect,
        E::Timeout(_) => NetErrorKind::Timeout,
        E::Tls(_) | E::Rustls(_) | E::Pem(_) | E::TlsRequired => NetErrorKind::Tls,
        E::TooManyRedirects => NetErrorKind::TooManyRedirects,
        E::BodyExceedsLimit(_) => NetErrorKind::TooLarge,
        _ => NetErrorKind::Protocol,
    }
}

mod gate;
mod h2;
mod import;

/// Text of a byte buffer, invalid UTF-8 replaced by U+FFFD. Valid text (nearly always) is checked once and taken over
/// without copying; `String::from_utf8_lossy` is several times slower on the 10 MB scripts a page loads.
pub fn text_of(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

/// Like [`text_of`] for a borrowed buffer.
pub fn text_of_slice(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}
pub use gate::{Answer, Extras, From, Gate, What};
pub use import::Imported;

/// An HTTP(S) client. Clones share connections and cookies.
#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
    /// HTTP/2 connections (`https` only); `None` with `NEXUS_H2=0`. See `h2.rs`.
    h2: Option<std::sync::Arc<h2::H2Pool>>,
    limits: Limits,
    jar: std::sync::Arc<std::sync::Mutex<cookie_store::CookieStore>>,
    /// Directory of the on-disk cache for scripts and stylesheets (see [`Client::set_cache_dir`]).
    cache: std::sync::Arc<std::sync::Mutex<Option<std::path::PathBuf>>>,
    /// Asked about what pages load; see `gate.rs`.
    gate: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<dyn Gate>>>>,
    /// The document whose requests this client makes, if it is for one.
    page: Option<gate::ForPage>,
}

impl Default for Client {
    fn default() -> Client {
        Client::new()
    }
}

/// Extra trust anchors from `NEXUS_CA_BUNDLE` / `SSL_CERT_FILE` (PEM), for TLS-intercepting proxies.
fn tls_config() -> ureq::tls::TlsConfig {
    let mut b = ureq::tls::TlsConfig::builder();
    for var in ["NEXUS_CA_BUNDLE", "SSL_CERT_FILE"] {
        let Ok(path) = std::env::var(var) else { continue };
        let Ok(data) = std::fs::read(&path) else { continue };
        let certs: Vec<_> = ureq::tls::parse_pem(&data)
            .filter_map(|i| match i { Ok(ureq::tls::PemItem::Certificate(c)) => Some(c), _ => None })
            .collect();
        if !certs.is_empty() {
            b = b.root_certs(ureq::tls::RootCerts::new_with_certs(&certs));
            break;
        }
    }
    b.build()
}

/// How long (seconds) a response may be kept on disk: `Cache-Control: max-age` unless the server forbids it
/// (`no-store`, `no-cache`, `private`) or the answer depends on request headers other than the encoding.
fn cache_max_age(headers: &http::HeaderMap) -> u64 {
    let vary_ok = headers.get_all("vary").iter().all(|v| {
        v.to_str().is_ok_and(|v| v.split(',').map(str::trim).all(|n| n.is_empty() || n.eq_ignore_ascii_case("accept-encoding") || n.eq_ignore_ascii_case("origin")))
    });
    if !vary_ok || headers.contains_key("set-cookie") {
        return 0;
    }
    headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .filter(|c| !c.contains("no-store") && !c.contains("no-cache") && !c.contains("private"))
        .and_then(|c| c.split(',').find_map(|d| d.trim().strip_prefix("max-age=")?.parse::<u64>().ok()))
        .unwrap_or(0)
}

/// `NEXUS_WEB_CACHE`: `0` = no on-disk cache, `basic` = only scripts and stylesheets (how it was before), anything
/// else / unset = scripts, stylesheets, small pictures and script GETs.
fn cache_level() -> u8 {
    match std::env::var("NEXUS_WEB_CACHE").as_deref() {
        Ok("0") => 0,
        Ok("basic") => 1,
        _ => 2,
    }
}

/// Total size of the disk cache that is allowed before the oldest entries go; checked once per process.
const CACHE_LIMIT: u64 = 600 * 1024 * 1024;
const CACHE_KEEP: u64 = 450 * 1024 * 1024;

/// Deletes the oldest `.bin` entries of the web cache when the directory is over [`CACHE_LIMIT`].
fn trim_cache(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = rd
        .filter_map(|e| {
            let e = e.ok()?;
            let path = e.path();
            if path.extension()? != "bin" {
                return None;
            }
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= CACHE_LIMIT {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= CACHE_KEEP {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

impl Client {
    pub fn new() -> Client {
        Client::with_limits(Limits::default())
    }

    pub fn with_limits(limits: Limits) -> Client {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(limits.connect))
            .timeout_global(Some(limits.total))
            .user_agent(user_agent())
            .tls_config(tls_config())
            .build();
        let h2 = h2::H2Pool::new(limits.connect, limits.total, user_agent()).map(std::sync::Arc::new);
        Client { agent: ureq::Agent::new_with_config(config), h2, limits, jar: Default::default(), gate: Default::default(), page: None, cache: std::sync::Arc::new(std::sync::Mutex::new(std::env::var_os("NEXUS_CACHE_DIR").map(Into::into))) }
    }

    /// The `name=value; ...` string a script on `url` may read (no `HttpOnly` cookies).
    pub fn script_cookies(&self, url: &Url) -> String {
        let jar = self.jar.lock().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<_> = jar.matches(url).into_iter().filter(|c| !c.http_only().unwrap_or(false)).collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.path().map_or(0, str::len)));
        list.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; ")
    }

    /// Stores a cookie a script set with `document.cookie = raw` (ignored when it is `HttpOnly` or invalid).
    pub fn set_script_cookie(&self, url: &Url, raw: &str) {
        if raw.to_ascii_lowercase().split(';').skip(1).any(|a| a.trim() == "httponly") {
            return;
        }
        let mut jar = self.jar.lock().unwrap_or_else(|e| e.into_inner());
        let _ = jar.parse(raw, url);
    }

    /// Loads persistent cookies saved by [`Client::save_cookies`] (a missing or bad file changes nothing).
    pub fn load_cookies(&self, path: &std::path::Path) {
        let Ok(f) = std::fs::File::open(path) else { return };
        if let Ok(store) = cookie_store::serde::json::load(std::io::BufReader::new(f)) {
            *self.jar.lock().unwrap_or_else(|e| e.into_inner()) = store;
        }
    }

    /// Writes the persistent (not session) cookies to `path`; `false` if that failed.
    pub fn save_cookies(&self, path: &std::path::Path) -> bool {
        let mut json = Vec::new();
        let ok = cookie_store::serde::json::save(&self.jar.lock().unwrap_or_else(|e| e.into_inner()), &mut json).is_ok();
        if !ok {
            return false;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, path)).is_ok()
    }

    /// Runs one request with the jar's cookies, following redirects itself so that every `Set-Cookie` on the way is
    /// kept. Returns the final response and its URL.
    fn call(&self, method: &str, url: &Url, headers: &[(String, String)], body: &[u8], what: Option<What>) -> Result<(h2::Raw, Url), NetError> {
        let mut method = method.to_owned();
        let mut body = body.to_vec();
        let mut url = url.clone();
        url.set_fragment(None);
        let bad = |d: String| NetError { kind: NetErrorKind::Protocol, detail: d };
        // A script's request to another origin, without the user's cookies: none are sent, none are taken.
        let omit = headers.iter().any(|(n, _)| n == OMIT_COOKIES);
        let headers: Vec<(String, String)> = headers.iter().filter(|(n, _)| n != OMIT_COOKIES).cloned().collect();
        let headers = headers.as_slice();
        for _ in 0..=self.limits.redirects {
            let mut b = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
            for (n, v) in headers {
                b = b.header(n.as_str(), v.as_str());
            }
            let cookie = if omit { String::new() } else {
                let jar = self.jar.lock().unwrap_or_else(|e| e.into_inner());
                jar.get_request_values(&url).map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; ")
            };
            if !cookie.is_empty() {
                b = b.header("cookie", &cookie);
            }
            let req = b.body(body.clone()).map_err(|e| bad(e.to_string()))?;
            let res = self.run_once(&method, &url, headers, &cookie, req, &body)?;
            if !omit {
                let mut jar = self.jar.lock().unwrap_or_else(|e| e.into_inner());
                for v in res.headers.get_all("set-cookie") {
                    if let Ok(text) = v.to_str() {
                        let _ = jar.parse(text, &url);
                    }
                }
            }
            let status = res.status;
            let location = res.headers.get("location").and_then(|v| v.to_str().ok()).and_then(|l| url.join(l).ok());
            match (status, location) {
                (301 | 302 | 303 | 307 | 308, Some(next)) => {
                    if status == 303 || (matches!(status, 301 | 302) && method == "POST") {
                        method = "GET".to_owned();
                        body.clear();
                    }
                    url = next;
                    url.set_fragment(None);
                    if !matches!(url.scheme(), "http" | "https") {
                        return Err(NetError { kind: NetErrorKind::Scheme, detail: format!("scheme {}", url.scheme()) });
                    }
                    // Not even by a detour.
                    if let Some(what) = what && self.ask(&url, what) != Answer::Go {
                        return Err(NetError { kind: NetErrorKind::Blocked, detail: url.to_string() });
                    }
                }
                _ => return Ok((res, url)),
            }
        }
        Err(NetError::from_ureq(ureq::Error::TooManyRedirects))
    }

    /// Opens the connection to `url`'s host ahead of time (`<link rel=preconnect>`); only does something for
    /// `https` with HTTP/2. Returns at once.
    pub fn preconnect(&self, url: &Url) {
        if let (Some(pool), "https", Some(host)) = (&self.h2, url.scheme(), url.host_str()) {
            pool.preconnect(host, url.port_or_known_default().unwrap_or(443));
        }
    }

    /// One request without redirects: over HTTP/2 when the origin offers it, otherwise (or when that fails before
    /// anything was sent that cannot be repeated) over HTTP/1.1 with `ureq`.
    fn run_once(&self, method: &str, url: &Url, headers: &[(String, String)], cookie: &str, req: ureq::http::Request<Vec<u8>>, body: &[u8]) -> Result<h2::Raw, NetError> {
        if let Some(pool) = &self.h2 {
            let mut hs: Vec<(String, String)> = headers.to_vec();
            if !cookie.is_empty() {
                hs.push(("cookie".to_owned(), cookie.to_owned()));
            }
            match pool.request(method, url, &hs, body) {
                Some(Ok(raw)) => return Ok(raw),
                Some(Err(e)) => return Err(NetError::from_ureq(ureq::Error::from(e))),
                None => {}
            }
        }
        let res = self.agent.run(req).map_err(NetError::from_ureq)?;
        let (parts, body) = res.into_parts();
        Ok(h2::Raw { status: parts.status.as_u16(), headers: parts.headers, body: Box::new(body.into_reader()) })
    }

    /// Keeps scripts and stylesheets that the server allows to cache (`Cache-Control: max-age` of an hour or more)
    /// in `dir`, and serves them from there until they expire. Without a directory nothing is cached.
    pub fn set_cache_dir(&self, dir: std::path::PathBuf) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
    }

    fn cache_file(&self, url: &Url) -> Option<std::path::PathBuf> {
        let dir = self.cache.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        // FNV-1a: stable across runs and Rust versions.
        let h = url.as_str().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
        Some(dir.join(format!("{h:016x}.bin")))
    }

    /// A fresh cache entry: `expiry\nfinal url\ncontent type\n` then the body.
    fn cache_read(&self, url: &Url) -> Option<Response> {
        let data = std::fs::read(self.cache_file(url)?).ok()?;
        let mut parts = data.splitn(4, |&b| b == b'\n');
        let expiry: u64 = std::str::from_utf8(parts.next()?).ok()?.parse().ok()?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        if expiry <= now {
            return None;
        }
        let final_url = Url::parse(std::str::from_utf8(parts.next()?).ok()?).ok()?;
        let ct = std::str::from_utf8(parts.next()?).ok()?;
        let body = parts.next()?.to_vec();
        Some(Response { url: final_url, status: 200, content_type: (!ct.is_empty()).then(|| ct.to_owned()), body, truncated: false })
    }

    fn cache_write(&self, url: &Url, res: &Response, max_age: u64) {
        let Some(path) = self.cache_file(url) else { return };
        static TRIMMED: std::sync::Once = std::sync::Once::new();
        if let Some(dir) = path.parent() {
            TRIMMED.call_once(|| trim_cache(dir));
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut data = format!("{}\n{}\n{}\n", now + max_age, res.url, res.content_type.as_deref().unwrap_or("")).into_bytes();
        data.extend_from_slice(&res.body);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, data).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    /// The source of a script a page loads while it runs, through the disk cache; `None` unless the status is 2xx.
    pub fn module_text(&self, url: &Url) -> Option<String> {
        let res = self.fetch(url, Kind::Script);
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            match &res {
                Ok(r) if (200..300).contains(&r.status) => {}
                Ok(r) => eprintln!("load: {url} -> {}", r.status),
                Err(e) => eprintln!("load: {url} -> {e:?}"),
            }
        }
        let res = res.ok().filter(|r| (200..300).contains(&r.status))?;
        Some(text_of(res.body))
    }

    /// Fetches `url` (without its fragment) with GET, following redirects.
    pub fn fetch(&self, url: &Url, kind: Kind) -> Result<Response, NetError> {
        self.fetch_with(url, kind, None)
    }

    /// Like [`Client::fetch`] for a document, but `progress(final url, body so far)` is called each time more of the
    /// body has arrived, so that the caller can start on what it already sees (a browser's preload scanner).
    pub fn fetch_streaming(&self, url: &Url, kind: Kind, progress: &mut dyn FnMut(&Url, &[u8])) -> Result<Response, NetError> {
        self.fetch_with(url, kind, Some(progress))
    }

    fn fetch_with(&self, url: &Url, kind: Kind, mut progress: Option<&mut dyn FnMut(&Url, &[u8])>) -> Result<Response, NetError> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(NetError { kind: NetErrorKind::Scheme, detail: format!("scheme {}", url.scheme()) });
        }
        let mut target = url.clone();
        target.set_fragment(None);
        if let Some(what) = kind.what() && let Some(instead) = self.stopped(&target, what)? {
            return Ok(instead);
        }
        let cacheable = match cache_level() {
            0 => false,
            1 => matches!(kind, Kind::Script | Kind::Stylesheet),
            _ => matches!(kind, Kind::Script | Kind::Stylesheet | Kind::Image),
        };
        if cacheable && let Some(mut hit) = self.cache_read(&target) {
            hit.content_type = hit.content_type.map(|c| c.trim_end_matches(FOR_ALL).to_owned());
            return Ok(hit);
        }
        let headers = vec![("accept".to_owned(), kind.accept().to_owned()), ("accept-language".to_owned(), ACCEPT_LANGUAGE.to_owned())];
        let (mut res, final_url) = self.call("GET", &target, &headers, &[], kind.what())?;
        let status = res.status;
        let content_type = res.headers.get("content-type").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let max_age = cache_max_age(&res.headers);
        let (body, truncated) = match kind {
            Kind::Document => {
                let limit = self.limits.html_bytes;
                let mut body = Vec::new();
                let mut reader = (&mut res.body).take(limit.saturating_add(1));
                let mut buf = vec![0u8; 32 * 1024];
                loop {
                    let n = reader.read(&mut buf).map_err(|e| NetError::from_ureq(ureq::Error::from(e)))?;
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&buf[..n]);
                    if let Some(p) = progress.as_mut() {
                        p(&final_url, &body);
                    }
                }
                let truncated = body.len() as u64 > limit;
                if truncated {
                    body.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                }
                (body, truncated)
            }
            Kind::Stylesheet | Kind::Image | Kind::Script => {
                let limit = match kind {
                    Kind::Image => self.limits.image_bytes,
                    Kind::Script => self.limits.script_bytes,
                    _ => self.limits.css_bytes,
                };
                let mut body = Vec::new();
                (&mut res.body)
                    .take(limit.saturating_add(1))
                    .read_to_end(&mut body)
                    .map_err(|e| NetError::from_ureq(ureq::Error::from(e)))?;
                if body.len() as u64 > limit {
                    return Err(NetError::from_ureq(ureq::Error::BodyExceedsLimit(limit)));
                }
                (body, false)
            }
        };
        let response = Response { url: final_url, status, content_type, body, truncated };
        // Pictures: only small ones (a page's thumbnails would fill the disk).
        let fits = kind != Kind::Image || response.body.len() <= 512 * 1024;
        if cacheable && status == 200 && max_age >= 3600 && fits {
            self.cache_write(&target, &response, max_age);
        }
        Ok(response)
    }

    /// Sends a script's request (`fetch`/`XMLHttpRequest`): any method, headers and body, redirects followed. The
    /// body is cut off at `html_bytes`.
    pub fn send(&self, req: &ScriptRequest) -> Result<ScriptReply, NetError> {
        if !matches!(req.url.scheme(), "http" | "https") {
            return Err(NetError { kind: NetErrorKind::Scheme, detail: format!("scheme {}", req.url.scheme()) });
        }
        let mut target = req.url.clone();
        target.set_fragment(None);
        if let Some(instead) = self.stopped(&target, What::Fetch)? {
            return Ok(gate::reply(instead));
        }
        let mut headers: Vec<(String, String)> = req.headers.clone();
        if !headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("accept")) {
            headers.push(("accept".to_owned(), "*/*".to_owned()));
        }
        headers.push(("accept-language".to_owned(), ACCEPT_LANGUAGE.to_owned()));
        // A plain GET (no body, no cache/auth/range headers from the script) may come from, and go to, the disk cache.
        let plain = cache_level() >= 2
            && req.method == "GET"
            && req.body.is_empty()
            && !req.headers.iter().any(|(n, _)| ["cache-control", "pragma", "authorization", "range", "if-none-match", "if-modified-since"].iter().any(|h| n.eq_ignore_ascii_case(h)));
        // To another origin: a kept answer is as good as a new one only if it is known to be free for everybody.
        let origin = req.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("origin"));
        if plain && let Some(hit) = self.cache_read(&target) && (!origin || hit.content_type.as_deref().is_some_and(|c| c.ends_with(FOR_ALL))) {
            let mut headers = vec![("x-nexus-cache".to_owned(), "hit".to_owned()), (FINAL_URL.to_owned(), hit.url.to_string())];
            if let Some(ct) = hit.content_type {
                if ct.ends_with(FOR_ALL) {
                    headers.push(("access-control-allow-origin".to_owned(), "*".to_owned()));
                }
                headers.push(("content-type".to_owned(), ct.trim_end_matches(FOR_ALL).to_owned()));
            }
            return Ok(ScriptReply { url: hit.url, status: 200, headers, body: hit.body });
        }
        let (mut res, url) = self.call(&req.method, &target, &headers, &req.body, Some(What::Fetch))?;
        let status = res.status;
        let max_age = cache_max_age(&res.headers);
        let content_type = res.headers.get("content-type").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let for_all = res.headers.get("access-control-allow-origin").is_some_and(|v| v == "*");
        let mut headers: Vec<(String, String)> = res
            .headers
            .iter()
            .filter_map(|(n, v)| Some((n.as_str().to_string(), v.to_str().ok()?.to_string())))
            .filter(|(n, _)| !n.starts_with("x-nexus-"))
            .collect();
        headers.push((FINAL_URL.to_owned(), url.to_string()));
        let limit = self.limits.html_bytes;
        let mut body = Vec::new();
        (&mut res.body)
            .take(limit)
            .read_to_end(&mut body)
            .map_err(|e| NetError::from_ureq(ureq::Error::from(e)))?;
        if plain && status == 200 && max_age >= 3600 && (body.len() as u64) < limit && body.len() <= 2 * 1024 * 1024 {
            let kept_type = if for_all { Some(content_type.unwrap_or_default() + FOR_ALL) } else { content_type };
            let stored = Response { url: url.clone(), status, content_type: kept_type, body, truncated: false };
            self.cache_write(&target, &stored, max_age);
            return Ok(ScriptReply { url, status, headers, body: stored.body });
        }
        Ok(ScriptReply { url, status, headers, body })
    }

    /// Fetches a media file (`<video>`, `<audio>`): the whole body (2xx only), at most `max` bytes (more is an
    /// error), with its content type. The cookies and redirects are those of every other request.
    pub fn fetch_media(&self, url: &Url, max: u64) -> Result<(Vec<u8>, Option<String>), NetError> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(NetError { kind: NetErrorKind::Scheme, detail: format!("scheme {}", url.scheme()) });
        }
        if let Some(instead) = self.stopped(url, What::Media)? {
            return Ok((instead.body, instead.content_type));
        }
        let headers = vec![("accept".to_owned(), "video/*,audio/*;q=0.9,*/*;q=0.5".to_owned()), ("accept-language".to_owned(), ACCEPT_LANGUAGE.to_owned())];
        let (mut res, _) = self.call("GET", url, &headers, &[], Some(What::Media))?;
        if !(200..300).contains(&res.status) {
            return Err(NetError { kind: NetErrorKind::Protocol, detail: format!("status {}", res.status) });
        }
        let content_type = res.headers.get("content-type").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let mut body = Vec::new();
        (&mut res.body).take(max + 1).read_to_end(&mut body).map_err(|e| NetError::from_ureq(ureq::Error::from(e)))?;
        if body.len() as u64 > max {
            return Err(NetError { kind: NetErrorKind::Protocol, detail: "media file too large".to_owned() });
        }
        Ok((body, content_type))
    }

    /// How many requests to the server of `url` may run at the same time: over HTTP/2 they share one connection,
    /// otherwise each needs its own and a server gets at most [`MAX_PARALLEL`].
    pub fn parallel_to(&self, url: &Url) -> usize {
        if self.h2.as_ref().is_some_and(|pool| pool.connected(url)) { MAX_PARALLEL_H2 } else { MAX_PARALLEL }
    }

    /// Fetches all `urls` with at most [`MAX_PARALLEL`] at a time; results in input order.
    pub fn fetch_many(&self, urls: &[Url], kind: Kind) -> Vec<Result<Response, NetError>> {
        let next = AtomicUsize::new(0);
        let workers = urls.len().min(MAX_PARALLEL);
        let mut slots: Vec<Option<Result<Response, NetError>>> = (0..urls.len()).map(|_| None).collect();
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(url) = urls.get(i) else { break };
                            done.push((i, self.fetch(url, kind)));
                        }
                        done
                    })
                })
                .collect();
            for handle in handles {
                for (i, res) in handle.join().unwrap_or_default() {
                    slots[i] = Some(res);
                }
            }
        });
        slots
            .into_iter()
            .map(|slot| {
                slot.unwrap_or_else(|| {
                    Err(NetError { kind: NetErrorKind::Protocol, detail: "fetch thread failed".to_string() })
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).expect("url")
    }

    /// The cookie names a request to `url` would send, `HttpOnly` ones included.
    fn sent(c: &Client, url: &str) -> Vec<String> {
        let jar = c.jar.lock().expect("jar");
        let mut names: Vec<String> = jar.get_request_values(&u(url)).map(|(n, _)| n.to_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn cookies_exported_from_another_browser_are_merged_and_kept() {
        let c = Client::new();
        c.set_script_cookie(&u("https://a.test/"), "old=1; Max-Age=3600");
        let txt = "\u{feff}# Netscape HTTP Cookie File\r\n\r\n\
            #HttpOnly_.g.test\tTRUE\t/\tTRUE\t4000000000\tSID\ts1\r\n\
            www.g.test\tFALSE\t/\tFALSE\t4000000000\thost\th\r\n\
            .g.test\tTRUE\t/\tFALSE\t4000000000\t__Secure-x\tx\r\n\
            www.g.test\tFALSE\t/\tTRUE\t4000000000\t__Host-y\ty\r\n\
            .g.test\tTRUE\t/\tFALSE\t1000\tgone\t0\r\n\
            .g.test\tTRUE\t/\tFALSE\t0\ttmp\t0\r\n\
            nonsense\r\n";
        assert_eq!(c.import_cookies(txt), Imported { added: 4, expired: 1, session: 1, unreadable: vec![9] });
        let json = r#"[{"domain":".j.test","name":"J","value":"1","secure":true,"httpOnly":true,"expirationDate":4000000000.5},
            {"domain":"j.test","hostOnly":true,"name":"K","value":"2","session":true},
            {"name":"nowhere","value":"3"},
            {"domain":".j.test","name":"bad","value":"1; Domain=evil.test","expirationDate":4000000000}]"#;
        assert_eq!(c.import_cookies(json), Imported { added: 1, expired: 0, session: 1, unreadable: vec![3, 4] });
        let path = std::env::temp_dir().join(format!("nexus-import-{}.json", std::process::id()));
        assert!(c.save_cookies(&path));
        let d = Client::new();
        d.load_cookies(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(sent(&d, "https://www.g.test/"), ["SID", "__Host-y", "__Secure-x", "host"]);
        assert_eq!(sent(&d, "https://sub.g.test/"), ["SID", "__Secure-x"], "host-only cookies stay with their host");
        assert_eq!(sent(&d, "http://www.g.test/"), ["host"], "secure cookies only go out over https");
        assert_eq!(d.script_cookies(&u("https://sub.g.test/")), "__Secure-x=x", "scripts do not see HttpOnly ones");
        assert_eq!(sent(&d, "https://www.j.test/"), ["J"]);
        assert_eq!(sent(&d, "https://a.test/"), ["old"], "what was there stays");
    }

    #[test]
    fn script_cookies_follow_domain_path_secure_and_httponly() {
        let c = Client::new();
        let u = |s: &str| Url::parse(s).unwrap();
        c.set_script_cookie(&u("https://www.a.test/x/y"), "a=1; Path=/");
        c.set_script_cookie(&u("https://www.a.test/x/y"), "b=2; Domain=a.test; Path=/x; Max-Age=3600");
        c.set_script_cookie(&u("https://www.a.test/x/y"), "h=3; HttpOnly");
        c.set_script_cookie(&u("https://www.a.test/x/y"), "s=4; Secure");
        assert_eq!(c.script_cookies(&u("https://www.a.test/x/z")), "b=2; a=1; s=4");
        assert_eq!(c.script_cookies(&u("https://www.a.test/other")), "a=1");
        assert_eq!(c.script_cookies(&u("http://www.a.test/x/z")), "b=2; a=1");
        assert_eq!(c.script_cookies(&u("https://api.a.test/x")), "b=2");
        assert_eq!(c.script_cookies(&u("https://b.test/")), "");
        // Only persistent cookies survive a save and load.
        let path = std::env::temp_dir().join(format!("nexus-cookies-{}.json", std::process::id()));
        c.save_cookies(&path);
        let d = Client::new();
        d.load_cookies(&path);
        assert_eq!(d.script_cookies(&u("https://www.a.test/x/z")), "b=2");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn dns_errors_are_mapped() {
        assert_eq!(kind_of(&ureq::Error::HostNotFound), NetErrorKind::Dns);
        let io = std::io::Error::from_raw_os_error(11001);
        assert_eq!(kind_of(&ureq::Error::Io(io)), NetErrorKind::Dns);
        let io = std::io::Error::from_raw_os_error(11004);
        assert_eq!(kind_of(&ureq::Error::Io(io)), NetErrorKind::Dns);
    }

    #[test]
    fn other_errors_are_mapped() {
        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        assert_eq!(kind_of(&ureq::Error::Io(refused)), NetErrorKind::Connect);
        assert_eq!(kind_of(&ureq::Error::TooManyRedirects), NetErrorKind::TooManyRedirects);
        assert_eq!(kind_of(&ureq::Error::BodyExceedsLimit(1)), NetErrorKind::TooLarge);
        assert_eq!(kind_of(&ureq::Error::Tls("bad")), NetErrorKind::Tls);
        assert_eq!(kind_of(&ureq::Error::BadUri("x".into())), NetErrorKind::Protocol);
    }
}

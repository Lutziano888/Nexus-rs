//! ES modules: the page's module graph is fetched up front (by the engine, with [`import_specifiers`] and
//! [`ImportMap::resolve`]); the realm then resolves `import` against those sources.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::rc::Rc;

use boa_engine::module::{ModuleLoader, Referrer};
use boa_engine::object::JsObject;
use boa_engine::{js_string, Context, JsNativeError, JsResult, JsString, JsValue, Module, Source};
use url::Url;

/// The module scripts of a page: entry URLs in document order and the text of every module reached from them.
#[derive(Default)]
pub struct ModuleSet {
    pub entries: Vec<String>,
    pub sources: HashMap<String, String>,
    /// The text of the page's `<script type="importmap">`.
    pub import_map: Option<String>,
}

impl ModuleSet {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A parsed import map (`imports` and `scopes`).
#[derive(Default, Clone)]
pub struct ImportMap {
    imports: Vec<(String, String)>,
    scopes: Vec<(String, Vec<(String, String)>)>,
    base: Option<Url>,
}

fn pairs(v: Option<&serde_json::Value>) -> Vec<(String, String)> {
    v.and_then(|v| v.as_object())
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// The part of `spec` after `key`, when `key` ends in `/` and prefixes it.
fn lookup(table: &[(String, String)], spec: &str) -> Option<String> {
    let mut best: Option<(&str, &str)> = None;
    for (k, v) in table {
        if k == spec {
            return Some(v.clone());
        }
        if k.ends_with('/') && spec.starts_with(k.as_str()) && best.is_none_or(|(b, _)| k.len() > b.len()) {
            best = Some((k, v));
        }
    }
    best.map(|(k, v)| format!("{v}{}", &spec[k.len()..]))
}

impl ImportMap {
    pub fn parse(text: &str, base: Option<Url>) -> ImportMap {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return ImportMap { base, ..Default::default() } };
        let scopes = v
            .get("scopes")
            .and_then(|s| s.as_object())
            .map(|o| o.iter().map(|(k, v)| (k.clone(), pairs(Some(v)))).collect())
            .unwrap_or_default();
        ImportMap { imports: pairs(v.get("imports")), scopes, base }
    }

    /// The absolute URL `spec` names when imported from `referrer` (`None`: a bare name without a mapping).
    pub fn resolve(&self, spec: &str, referrer: Option<&Url>) -> Option<Url> {
        let relative = spec.starts_with('/') || spec.starts_with("./") || spec.starts_with("../");
        if !relative {
            if let Ok(u) = Url::parse(spec) {
                return Some(u);
            }
            let mut found = None;
            if let Some(r) = referrer {
                let mut scopes: Vec<_> = self
                    .scopes
                    .iter()
                    .filter(|(k, _)| self.base.as_ref().map_or_else(|| Url::parse(k).ok(), |b| b.join(k).ok()).is_some_and(|k| r.as_str().starts_with(k.as_str())))
                    .collect();
                scopes.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
                found = scopes.iter().find_map(|(_, t)| lookup(t, spec));
            }
            let target = found.or_else(|| lookup(&self.imports, spec))?;
            let base = self.base.as_ref().or(referrer)?;
            return base.join(&target).ok();
        }
        referrer.or(self.base.as_ref())?.join(spec).ok()
    }
}

/// The string literals that follow `from`, `import` and `import(` in `src`: a rough scan that may name a few modules
/// too many (strings and comments are not told apart) but never misses a static or literal dynamic import.
pub fn import_specifiers(src: &str) -> Vec<String> {
    scan_imports(src, true)
}

/// Like [`import_specifiers`], without `import("…")`: what a module needs before it can run.
pub fn static_imports(src: &str) -> Vec<String> {
    scan_imports(src, false)
}

fn scan_imports(src: &str, dynamic: bool) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let word = |i: usize, w: &str| {
        b[i..].starts_with(w.as_bytes())
            && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'$' || b[i - 1] == b'.'))
            && b.get(i + w.len()).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$'))
    };
    while i < b.len() {
        let w = if b[i] == b'f' && word(i, "from") {
            4
        } else if b[i] == b'i' && word(i, "import") {
            6
        } else {
            i += 1;
            continue;
        };
        let mut j = i + w;
        let is_import = w == 6;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if is_import && b.get(j) == Some(&b'(') {
            if !dynamic {
                i = j;
                continue;
            }
            j += 1;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
        }
        if let Some(&q) = b.get(j).filter(|c| matches!(**c, b'"' | b'\'' | b'`')) {
            let start = j + 1;
            let mut k = start;
            while k < b.len() && b[k] != q && b[k] != b'\n' && b[k] != b'\\' {
                k += 1;
            }
            if k < b.len() && b[k] == q && k > start {
                if let Ok(s) = std::str::from_utf8(&b[start..k]) {
                    if !s.contains("${") {
                        out.push(s.to_string());
                    }
                }
            }
        }
        i += w;
    }
    out.sort();
    out.dedup();
    out
}

type ModuleFetch = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
static MODULE_FETCH: std::sync::OnceLock<ModuleFetch> = std::sync::OnceLock::new();

/// Lets the realm fetch a module nobody asked for up front (a computed `import()`, a lazy route): `fetch(url)` gives
/// its text. It blocks the script that imports it. Without it such an import fails.
pub fn set_module_fetch(fetch: ModuleFetch) {
    let _ = MODULE_FETCH.set(fetch);
}

/// A blocking HTTP exchange of the host: `(page, method, url, headers, body)` to `(status, headers, body)`. `page` is the
/// address of the document that asks, empty where that is not known.
pub type HttpFetch = Box<dyn Fn(&str, &str, &str, &[(String, String)], &[u8]) -> Option<(u16, Vec<(String, String)>, Vec<u8>)> + Send + Sync>;
static HTTP_FETCH: std::sync::OnceLock<HttpFetch> = std::sync::OnceLock::new();

/// Installs the host's blocking HTTP exchange (any method) for the VM's `fetch` and `XMLHttpRequest`.
pub fn set_http_fetch(fetch: HttpFetch) {
    let _ = HTTP_FETCH.set(fetch);
}

pub(crate) fn http_fetch(page: &str, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Option<(u16, Vec<(String, String)>, Vec<u8>)> {
    HTTP_FETCH.get().and_then(|f| f(page, method, url, headers, body))
}

/// What the form `form` sends when the button `pressed` (if any) submits it, for a document at `location`.
pub type FormEncoder = fn(doc: &nexus_dom::Document, location: &str, form: nexus_dom::NodeId, pressed: Option<nexus_dom::NodeId>) -> Option<FormData>;

/// A form a script sent: where it goes, and the body of a `POST` (`None` for a `GET`, whose data is in the address).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormData {
    pub url: String,
    pub body: Option<Vec<u8>>,
}
static FORM_ENCODER: std::sync::OnceLock<FormEncoder> = std::sync::OnceLock::new();

/// Installs the host's encoding of forms, for `form.submit()`.
pub fn set_form_encoder(encode: FormEncoder) {
    let _ = FORM_ENCODER.set(encode);
}

pub(crate) fn encode_form(doc: &nexus_dom::Document, location: &str, form: nexus_dom::NodeId, pressed: Option<nexus_dom::NodeId>) -> Option<FormData> {
    FORM_ENCODER.get().and_then(|f| f(doc, location, form, pressed))
}

/// Whether a module can be fetched when a script asks for it.
pub fn fetches_modules() -> bool {
    MODULE_FETCH.get().is_some()
}

/// The text at `url` through the host's blocking fetch, when one is installed.
pub(crate) fn fetch_text(url: &str) -> Option<String> {
    MODULE_FETCH.get().and_then(|f| f(url))
}

/// The realm's module loader.
pub(crate) struct Loader {
    sources: RefCell<HashMap<String, String>>,
    map: RefCell<ImportMap>,
    cache: RefCell<HashMap<String, Module>>,
    base: RefCell<Option<Url>>,
}

impl Loader {
    pub(crate) fn new() -> Loader {
        Loader { sources: RefCell::default(), map: RefCell::default(), cache: RefCell::default(), base: RefCell::default() }
    }

    pub(crate) fn install(&self, set: ModuleSet, base: Option<Url>) {
        *self.sources.borrow_mut() = set.sources;
        *self.map.borrow_mut() = ImportMap::parse(set.import_map.as_deref().unwrap_or(""), base.clone());
        *self.base.borrow_mut() = base;
    }

    /// The module at `key`, parsed once.
    pub(crate) fn module(&self, key: &str, json: bool, cx: &mut Context) -> JsResult<Module> {
        if let Some(m) = self.cache.borrow().get(key) {
            return Ok(m.clone());
        }
        let known = self.sources.borrow().get(key).cloned();
        let fetched = || MODULE_FETCH.get().filter(|_| key.starts_with("http")).and_then(|f| f(key));
        let text = known
            .or_else(fetched)
            .ok_or_else(|| JsNativeError::typ().with_message(format!("module not found: {key}")))?;
        self.sources.borrow_mut().insert(key.to_string(), text.clone());
        let m = if json {
            Module::parse_json(JsString::from(text.as_str()), cx)?
        } else {
            Module::parse(Source::from_bytes(text.as_str()).with_path(Path::new(key)), None, cx)?
        };
        self.cache.borrow_mut().insert(key.to_string(), m.clone());
        Ok(m)
    }

    /// Source lines near the `(url:line:col)` positions of a stack trace, for the console.
    pub(crate) fn context(&self, trace: &str) -> String {
        let sources = self.sources.borrow();
        let mut out = String::new();
        let mut seen = Vec::new();
        for part in trace.split("at ").skip(1) {
            let pos = part.trim().trim_end_matches(')').rsplit('(').next().unwrap_or("");
            let mut it = pos.rsplitn(3, ':');
            let (Some(c), Some(l), Some(url)) = (it.next(), it.next(), it.next()) else { continue };
            let (Ok(l), Ok(c)) = (l.parse::<usize>(), c.parse::<usize>()) else { continue };
            if seen.contains(&pos) || seen.len() >= 4 {
                continue;
            }
            seen.push(pos);
            let Some(line) = sources.get(url).and_then(|s| s.lines().nth(l.saturating_sub(1))) else { continue };
            let chars: Vec<char> = line.chars().collect();
            let c = c.saturating_sub(1).min(chars.len());
            let before: String = chars[c.saturating_sub(100)..c].iter().collect();
            let reach = if seen.len() == 1 { 900 } else { 60 };
            let after: String = chars[c..(c + reach).min(chars.len())].iter().collect();
            out.push_str(&format!("\n  [{l}:{}] {before}⟦HERE⟧{after}", c + 1));
        }
        out
    }

    fn resolve(&self, spec: &str, referrer: Option<&str>) -> Option<Url> {
        let r = referrer.and_then(|r| Url::parse(r).ok()).or_else(|| self.base.borrow().clone());
        self.map.borrow().resolve(spec, r.as_ref())
    }
}

impl ModuleLoader for Loader {
    fn load_imported_module(
        self: Rc<Self>,
        referrer: Referrer,
        request: boa_engine::module::ModuleRequest,
        context: &RefCell<&mut Context>,
    ) -> impl Future<Output = JsResult<Module>> {
        let spec = request.specifier().to_std_string_escaped();
        let r = (|| {
            let url = self
                .resolve(&spec, referrer.path().and_then(|p| p.to_str()))
                .ok_or_else(|| JsNativeError::typ().with_message(format!("cannot resolve module `{spec}`")))?;
            let json = request.attributes().iter().any(|a| a.key() == &js_string!("type") && a.value() == &js_string!("json")) || url.path().ends_with(".json");
            self.module(url.as_str(), json, &mut context.borrow_mut())
        })();
        std::future::ready(r)
    }

    fn init_import_meta(self: Rc<Self>, import_meta: &JsObject, module: &Module, context: &mut Context) {
        if let Some(p) = module.path().and_then(|p| p.to_str()) {
            let _ = import_meta.set(js_string!("url"), JsValue::from(JsString::from(p)), false, context);
        }
    }
}

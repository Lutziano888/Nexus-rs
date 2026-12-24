//! Running the page's `<script>`s before styles are computed.

use nexus_dom::Document;
use nexus_js::{ImportMap, ModuleSet, Scripting};
use url::Url;

use crate::ResourceLoader;

/// Scripts run per page, and the longest external script that is fetched.
const MAX_SCRIPTS: usize = 200;

/// Whether a `type` attribute names classic JavaScript (modules, JSON and templates are not run).
pub(crate) fn is_classic_type(t: Option<&str>) -> bool {
    is_classic(t)
}

fn is_classic(t: Option<&str>) -> bool {
    let Some(t) = t else { return true };
    let t = t.trim().to_ascii_lowercase();
    matches!(
        t.as_str(),
        "" | "text/javascript" | "application/javascript" | "text/ecmascript" | "application/ecmascript" | "text/jscript"
    )
}

/// Modules fetched per page.
const MAX_MODULES: usize = 2000;

/// The page's `<script type="module">`s with every module they import (fetched through `loader`) and its import map.
/// The second part is the arena index of the element of each entry.
pub(crate) fn collect_modules(doc: &Document, base: Option<&Url>, loader: &dyn ResourceLoader) -> (ModuleSet, Vec<usize>) {
    let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
    let mut set = ModuleSet::default();
    let mut nodes = Vec::new();
    let scripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("script")).collect();
    for &n in &scripts {
        if doc.attr(n, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap")) && set.import_map.is_none() {
            set.import_map = Some(doc.text_content(n));
        }
    }
    let map = ImportMap::parse(set.import_map.as_deref().unwrap_or(""), base.cloned());
    let home = base.cloned().or_else(|| Url::parse("https://nexus.invalid/").ok());
    // What `import()` names is fetched when it is asked for, if that can be done: a store has hundreds of such files,
    // and the page would wait for all of them.
    let needed = if uses_v8() && nexus_js::fetches_modules() { nexus_js::static_imports } else { nexus_js::import_specifiers };
    let mut queue: Vec<Url> = Vec::new();
    for (i, &n) in scripts.iter().enumerate() {
        if !doc.attr(n, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("module")) {
            continue;
        }
        match doc.attr(n, "src") {
            Some(src) => {
                if let Some(url) = home.as_ref().and_then(|h| h.join(src.trim()).ok()) {
                    set.entries.push(url.to_string());
                    nodes.push(n.index());
                    queue.push(url);
                }
            }
            None => {
                let Some(mut key) = home.clone() else { continue };
                key.set_fragment(Some(&format!("inline-module-{i}")));
                let text = doc.text_content(n);
                for spec in needed(&text) {
                    if let Some(u) = map.resolve(&spec, Some(&key)) {
                        queue.push(u);
                    }
                }
                set.entries.push(key.to_string());
                nodes.push(n.index());
                set.sources.insert(key.to_string(), text);
            }
        }
    }
    while !queue.is_empty() && set.sources.len() < MAX_MODULES {
        let batch: Vec<Url> = std::mem::take(&mut queue).into_iter().filter(|u| !set.sources.contains_key(u.as_str())).collect();
        loader.prefetch_scripts(&batch);
        for url in batch {
            if set.sources.contains_key(url.as_str()) {
                continue;
            }
            let Some(bytes) = loader.load_script(&url) else {
                if report {
                    eprintln!("load: module NOT loaded {url}");
                }
                continue;
            };
            let text = nexus_net::text_of_slice(&bytes);
            if report {
                eprintln!("load: module {url} ({} bytes)", bytes.len());
            }
            if !url.path().ends_with(".json") {
                for spec in needed(&text) {
                    if let Some(u) = map.resolve(&spec, Some(&url)) {
                        queue.push(u);
                    }
                }
            }
            set.sources.insert(url.to_string(), text);
        }
    }
    (set, nodes)
}

/// YouTube's player bundle (`/s/player/<hash>/.../base.js`): only needed for video playback.
fn is_player_script(url: &Url) -> bool {
    let p = url.path();
    p.starts_with("/s/player/") && p.ends_with("/base.js")
}

/// The Web Animations polyfill: `compat.js` provides `animate`, and the polyfill's per-frame timeline update costs
/// ~100 ms a frame in the interpreter.
fn is_animation_polyfill(url: &Url) -> bool {
    url.path().contains("/web-animations-next")
}

/// With scripting on, a browser reads what is inside `<noscript>` as text, so none of its styles, scripts or
/// refreshes may apply. A page without a script keeps it: nothing else would take its place.
pub(crate) fn drop_noscript_content(doc: &mut Document) {
    let count = |doc: &Document, from| doc.descendants(from).filter(|&n| doc.local_name(n) == Some("script")).count();
    let noscripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("noscript")).collect();
    let inside: usize = noscripts.iter().map(|&n| count(doc, n)).sum();
    if count(doc, doc.root()) <= inside {
        return;
    }
    for n in noscripts {
        let children: Vec<_> = doc.children(n).collect();
        for child in children {
            doc.detach(child);
        }
        // It shows nothing, not even as an empty item of a flex box.
        doc.set_attr(n, "hidden", "");
    }
}

/// The classic script elements that count, in document order.
fn classic_scripts(doc: &Document) -> impl Iterator<Item = nexus_dom::NodeId> + '_ {
    doc.descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("script") && is_classic(doc.attr(n, "type")) && doc.attr(n, "nomodule").is_none())
        .take(MAX_SCRIPTS)
}

fn script_url(base: Option<&Url>, src: &str) -> Option<Url> {
    base.and_then(|b| b.join(src.trim()).ok()).or_else(|| Url::parse(src.trim()).ok())
}

/// The URL of the script `src` names, unless `collect_scripts` leaves it out (the player, the animation polyfill).
pub(crate) fn early_script_url(base: &Url, src: &str) -> Option<Url> {
    let url = script_url(Some(base), src)?;
    let player = std::env::var_os("NEXUS_PLAYER").is_some();
    (player || !(is_player_script(&url) || is_animation_polyfill(&url))).then_some(url)
}

/// The external classic scripts that `collect_scripts` is going to read, for fetching them ahead.
pub(crate) fn classic_script_urls(doc: &Document, base: Option<&Url>) -> Vec<Url> {
    let player = std::env::var_os("NEXUS_PLAYER").is_some();
    classic_scripts(doc)
        .filter_map(|n| script_url(base, doc.attr(n, "src")?))
        .filter(|url| player || !(is_player_script(url) || is_animation_polyfill(url)))
        .collect()
}

/// When a script runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Where it stands: the parser waits for it.
    Now,
    /// Once the page is parsed, in document order with the module scripts (`defer`).
    Parsed,
    /// Whenever it has arrived (`async`): here after the deferred ones, so whatever it leans on is there, and before
    /// `DOMContentLoaded`, so it can still wait for that.
    Whenever,
}

/// A classic script of the page.
#[derive(Clone, Debug)]
pub struct PageScript {
    /// `None` when it could not be fetched: its element gets an `error` event.
    pub source: Option<String>,
    /// The arena index of its element (for `document.currentScript` while it runs).
    pub node: usize,
    /// Its address; `None` for a script inside the page.
    pub url: Option<String>,
    pub when: When,
}

/// The page's classic scripts in document order (external ones fetched through `loader`). Run later, on the thread that
/// owns the realm.
pub(crate) fn collect_scripts(doc: &Document, base: Option<&Url>, loader: &dyn ResourceLoader) -> Vec<PageScript> {
    let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
    let mut out = Vec::new();
    if report {
        for n in doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("script")) {
            let t = doc.attr(n, "type");
            if !is_classic(t) || doc.attr(n, "nomodule").is_some() {
                eprintln!("load: skipped script type={:?} nomodule={} src={:?}", t, doc.attr(n, "nomodule").is_some(), doc.attr(n, "src"));
            }
        }
    }
    for n in classic_scripts(doc) {
        match doc.attr(n, "src") {
            Some(src) => {
                let Some(url) = script_url(base, src) else {
                    if report {
                        eprintln!("load: bad script url {src}");
                    }
                    continue;
                };
                if is_player_script(&url) && std::env::var_os("NEXUS_PLAYER").is_none() {
                    // Video playback is not supported; the 3 MB player script only costs seconds in the interpreter.
                    if report {
                        eprintln!("load: script skipped (player) {url}");
                    }
                    continue;
                }
                if is_animation_polyfill(&url) && std::env::var_os("NEXUS_PLAYER").is_none() {
                    if report {
                        eprintln!("load: script skipped (animation polyfill) {url}");
                    }
                    continue;
                }
                let source = loader.load_script(&url).map(|bytes| nexus_net::text_of_slice(&bytes));
                if report {
                    match &source {
                        Some(text) => eprintln!("load: script {url} ({} bytes)", text.len()),
                        None => eprintln!("load: script NOT loaded {url}"),
                    }
                }
                let when = match (doc.attr(n, "async"), doc.attr(n, "defer")) {
                    (Some(_), _) => When::Whenever,
                    (None, Some(_)) => When::Parsed,
                    (None, None) => When::Now,
                };
                out.push(PageScript { source, node: n.index(), url: Some(url.to_string()), when });
            }
            None => {
                if report {
                    eprintln!("load: inline script ({} bytes)", doc.text_content(n).len());
                }
                out.push(PageScript { source: Some(doc.text_content(n)), node: n.index(), url: None, when: When::Now });
            }
        }
    }
    out
}

/// Runs `sources` in a new realm, hides `<noscript>` like a browser with scripting on and sends `DOMContentLoaded`
/// and `load`. Errors only reach the console. The realm belongs to the calling thread.
/// Whether the pages' scripts run on the Nexus engine (`NEXUS_ENGINE=vm`); that path has no realm to ask for changes.
pub(crate) fn uses_vm() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "vm" || v == "v8")
}

/// Whether frames get scripts: only V8 has realms side by side.
pub(crate) fn uses_v8() -> bool {
    uses_vm() && nexus_js::VmScripting::runs_modules()
}

/// Whether an element has a handler in an attribute (`onclick`).
pub(crate) fn has_handlers(doc: &Document) -> bool {
    doc.descendants(doc.root()).filter_map(|n| doc.element(n)).any(|e| e.attrs.iter().any(|a| a.name.local.starts_with("on")))
}

/// Runs the scripts in a new realm of the Boa engine, in document order.
pub(crate) fn run_scripts(doc: &mut Document, scripts: Vec<PageScript>, modules: ModuleSet, location: Option<&Url>) -> Option<Scripting> {
    let (sources, nodes): (Vec<String>, Vec<usize>) = scripts.into_iter().filter_map(|s| Some((s.source?, s.node))).unzip();
    if sources.is_empty() && modules.is_empty() {
        return None;
    }
    if uses_vm() {
        run_scripts_vm(doc, &sources, &nodes, location);
        return None;
    }
    let mut js = Scripting::new();
    if let Some(l) = location {
        js.set_location(l.as_str());
    }
    let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
    for (i, source) in sources.iter().enumerate() {
        let t = std::time::Instant::now();
        let r = js.run(doc, source);
        if report {
            let head: String = source.chars().take(60).collect::<String>().replace('\n', " ");
            match r {
                Ok(()) => eprintln!("run: #{i} ok {:.0} ms  {head}", t.elapsed().as_secs_f64() * 1e3),
                Err(e) => eprintln!("run: #{i} ERROR {e}  [{head}]"),
            }
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
        }
    }
    if !modules.is_empty() {
        let t = std::time::Instant::now();
        for (key, r) in js.run_modules(doc, modules, location.cloned()) {
            if report {
                match r {
                    Ok(()) => eprintln!("run: module {key} ok {:.0} ms", t.elapsed().as_secs_f64() * 1e3),
                    Err(e) => eprintln!("run: module {key} ERROR {e}"),
                }
                for line in js.take_console() {
                    eprintln!("js: {line}");
                }
            }
        }
    }
    let noscripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("noscript")).collect();
    for n in noscripts {
        doc.set_attr(n, "hidden", "");
    }
    js.finish_loading(doc);
    Some(js)
}

/// The same page run on the Nexus engine (`NEXUS_ENGINE=vm`): scripts, then timers for a short while. This path has no
/// interactivity yet: the realm is dropped when the page's scripts have settled.
fn run_scripts_vm(doc: &mut Document, sources: &[String], nodes: &[usize], location: Option<&Url>) {
    let mut js = nexus_js::VmScripting::new();
    if let Some(l) = location {
        js.set_location(l.as_str());
    }
    let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
    let started = std::time::Instant::now();
    for (i, source) in sources.iter().enumerate() {
        let t = std::time::Instant::now();
        let r = js.run_script(doc, source, nodes.get(i).copied());
        if report {
            let head: String = source.chars().take(60).collect::<String>().replace('\n', " ");
            match r {
                Ok(()) => eprintln!("run[vm]: #{i} ok {:.0} ms  {head}", t.elapsed().as_secs_f64() * 1e3),
                Err(e) => eprintln!("run[vm]: #{i} ERROR {e}  [{head}]"),
            }
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
        }
    }
    js.finish_loading(doc);
    // Let timers run for up to a second, as long as they keep finding work.
    while started.elapsed() < std::time::Duration::from_secs(5) {
        if js.run_due_timers(doc) == 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            if js.run_due_timers(doc) == 0 {
                break;
            }
        }
    }
    if report {
        for line in js.take_console() {
            eprintln!("js: {line}");
        }
        eprintln!("run[vm]: total {:.0} ms", started.elapsed().as_secs_f64() * 1e3);
    }
    let noscripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("noscript")).collect();
    for n in noscripts {
        doc.set_attr(n, "hidden", "");
    }
}

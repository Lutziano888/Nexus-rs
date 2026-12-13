//! Running the page's `<script>`s before styles are computed.

use nexus_dom::Document;
use nexus_js::Scripting;
use url::Url;

use crate::ResourceLoader;

/// Scripts run per page, and the longest external script that is fetched.
const MAX_SCRIPTS: usize = 200;

/// Whether a `type` attribute names classic JavaScript (modules, JSON and templates are not run).
fn is_classic(t: Option<&str>) -> bool {
    let Some(t) = t else { return true };
    let t = t.trim().to_ascii_lowercase();
    matches!(
        t.as_str(),
        "" | "text/javascript" | "application/javascript" | "text/ecmascript" | "application/ecmascript" | "text/jscript"
    )
}

/// The text of the page's classic scripts in document order (external ones fetched through `loader`; `async` and
/// `defer` count as plain). Run later, on the thread that owns the realm.
pub(crate) fn collect_scripts(doc: &Document, base: Option<&Url>, loader: &dyn ResourceLoader) -> Vec<String> {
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
    for n in doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("script") && is_classic(doc.attr(n, "type")) && doc.attr(n, "nomodule").is_none())
        .take(MAX_SCRIPTS)
    {
        match doc.attr(n, "src") {
            Some(src) => {
                let Some(url) = base.and_then(|b| b.join(src.trim()).ok()).or_else(|| Url::parse(src.trim()).ok()) else {
                    if report {
                        eprintln!("load: bad script url {src}");
                    }
                    continue;
                };
                if let Some(bytes) = loader.load(&url) {
                    if report {
                        eprintln!("load: script {url} ({} bytes)", bytes.len());
                    }
                    out.push(String::from_utf8_lossy(&bytes).into_owned());
                } else if report {
                    eprintln!("load: script NOT loaded {url}");
                }
            }
            None => {
                if report {
                    eprintln!("load: inline script ({} bytes)", doc.text_content(n).len());
                }
                out.push(doc.text_content(n));
            }
        }
    }
    out
}

/// Runs `sources` in a new realm, hides `<noscript>` like a browser with scripting on and sends `DOMContentLoaded`
/// and `load`. Errors only reach the console. The realm belongs to the calling thread.
pub(crate) fn run_scripts(doc: &mut Document, sources: &[String], location: Option<&Url>) -> Option<Scripting> {
    if sources.is_empty() {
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
    let noscripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("noscript")).collect();
    for n in noscripts {
        doc.set_attr(n, "hidden", "");
    }
    js.finish_loading(doc);
    Some(js)
}

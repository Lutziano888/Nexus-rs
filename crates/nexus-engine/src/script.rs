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

/// Runs the page's classic scripts in document order (external ones through `loader`, `async` and `defer` like plain
/// ones) and, when there was any, hides `<noscript>` like a browser with scripting on. Returns the realm so
/// the caller can keep it for events, or `None` when the page has no script. Errors only reach the console.
pub(crate) fn run_scripts(doc: &mut Document, base: Option<&Url>, loader: &dyn ResourceLoader) -> Option<Scripting> {
    let scripts: Vec<_> = doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("script") && is_classic(doc.attr(n, "type")) && doc.attr(n, "nomodule").is_none())
        .take(MAX_SCRIPTS)
        .collect();
    if scripts.is_empty() {
        return None;
    }
    let mut js = Scripting::new();
    for n in scripts {
        let source = match doc.attr(n, "src") {
            Some(src) => {
                let Some(url) = base.and_then(|b| b.join(src.trim()).ok()).or_else(|| Url::parse(src.trim()).ok()) else {
                    continue;
                };
                match loader.load(&url) {
                    Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                    None => continue,
                }
            }
            None => doc.text_content(n),
        };
        let _ = js.run(doc, &source);
    }
    let noscripts: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("noscript")).collect();
    for n in noscripts {
        doc.set_attr(n, "hidden", "");
    }
    js.take_dirty();
    Some(js)
}

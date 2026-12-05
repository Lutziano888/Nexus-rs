//! Nexus engine: loads a page (HTML and its stylesheets), computes styles and lays it out.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use nexus_css::{
    compute_styles, parse_media_query_list, parse_stylesheet, ua_stylesheet, CssRule, Device, Origin, StyleMap,
    Stylesheet,
};
use nexus_dom::{parse_html_bytes, Document, NodeId};
use nexus_layout::{build_box_tree, layout, BoxTree};
use nexus_text::Fonts;
pub use url::Url;

/// `@import` nesting deeper than this is ignored.
const MAX_IMPORT_DEPTH: usize = 4;
/// Imports are not followed once a page has this many stylesheets (bounds the fan-out of
/// sheets that import others several times).
const MAX_SHEETS: usize = 256;

/// Fetches subresources (stylesheets, later images and fonts).
pub trait ResourceLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>>;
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
/// lines `absolute-url<TAB>relative-path`.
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
}

impl ResourceLoader for CorpusLoader {
    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        std::fs::read(self.files.get(url.as_str())?).ok()
    }
}

/// Wall-clock time of the loading phases, in milliseconds; the layout phases are 0 until
/// [`Page::layout`] runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    pub parse_ms: f64,
    pub css_ms: f64,
    pub style_ms: f64,
    /// Building the box tree.
    pub box_ms: f64,
    pub layout_ms: f64,
}

/// A loaded page: DOM, author stylesheets (cascade order), computed styles and, after
/// [`Page::layout`], its boxes.
pub struct Page {
    pub doc: Document,
    pub styles: StyleMap,
    /// Author stylesheets in cascade order; the UA sheet comes before them.
    pub stylesheets: Vec<Stylesheet>,
    pub timings: Timings,
    /// Width and height of the viewport, from the device the page was loaded for.
    pub viewport: (f32, f32),
    /// The laid-out box tree; `None` before [`Page::layout`].
    pub boxes: Option<BoxTree>,
}

fn ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

impl Page {
    pub fn load(
        html: &[u8],
        content_type: Option<&str>,
        base_url: Option<&Url>,
        loader: &dyn ResourceLoader,
        device: &Device,
    ) -> Page {
        let t = Instant::now();
        let doc = parse_html_bytes(html, content_type);
        let parse_ms = ms_since(t);

        let t = Instant::now();
        let base = document_base(&doc, base_url);
        let stylesheets = collect_stylesheets(&doc, base.as_ref(), loader, device);
        let css_ms = ms_since(t);

        let t = Instant::now();
        let mut sheets: Vec<&Stylesheet> = Vec::with_capacity(stylesheets.len() + 1);
        sheets.push(ua_stylesheet());
        sheets.extend(stylesheets.iter());
        let styles = compute_styles(&doc, &sheets, device);
        let style_ms = ms_since(t);

        Page {
            doc,
            styles,
            stylesheets,
            timings: Timings { parse_ms, css_ms, style_ms, ..Timings::default() },
            viewport: (device.width, device.height),
            boxes: None,
        }
    }

    /// Builds the box tree with `fonts` and lays it out in the viewport.
    pub fn layout(&mut self, fonts: &mut Fonts) {
        let t = Instant::now();
        let mut tree = build_box_tree(&self.doc, &self.styles, fonts);
        self.timings.box_ms = ms_since(t);

        let t = Instant::now();
        layout(&mut tree, self.viewport.0, self.viewport.1);
        self.timings.layout_ms = ms_since(t);
        self.boxes = Some(tree);
    }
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
    String::from_utf8_lossy(bytes).into_owned()
}

/// `<style>` and `<link rel=stylesheet>` in document order, with imports first.
fn collect_stylesheets(doc: &Document, base: Option<&Url>, loader: &dyn ResourceLoader, device: &Device) -> Vec<Stylesheet> {
    let mut out = Vec::new();
    let mut imports = Imports { chain: Vec::new(), sheets: 0 };
    for el in doc.descendants(doc.root()) {
        match doc.local_name(el) {
            Some("style") => {
                let is_css = doc.attr(el, "type").is_none_or(|t| t.is_empty() || t.trim().eq_ignore_ascii_case("text/css"));
                if is_css && media_matches(doc, el, device) {
                    add_sheet(&doc.text_content(el), base, loader, device, 0, &mut imports, &mut out);
                }
            }
            Some("link") => {
                let rel = doc.attr(el, "rel").unwrap_or("");
                let has = |token: &str| rel.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case(token));
                if !has("stylesheet") || has("alternate") || !media_matches(doc, el, device) {
                    continue;
                }
                let Some(url) = doc.attr(el, "href").filter(|h| !h.trim().is_empty()).and_then(|h| resolve(base, h)) else {
                    continue;
                };
                if let Some(bytes) = loader.load(&url) {
                    add_sheet(&decode_css(&bytes), Some(&url), loader, device, 0, &mut imports, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

/// Parses `css`, appends its (media-matching) imports recursively, then the sheet itself.
fn add_sheet(
    css: &str,
    sheet_url: Option<&Url>,
    loader: &dyn ResourceLoader,
    device: &Device,
    depth: usize,
    imports: &mut Imports,
    out: &mut Vec<Stylesheet>,
) {
    imports.sheets += 1;
    let sheet = parse_stylesheet(css, Origin::Author);
    if depth < MAX_IMPORT_DEPTH {
        imports.chain.extend(sheet_url.cloned());
        for rule in &sheet.rules {
            let CssRule::Import(href, media) = rule else { continue };
            if imports.sheets >= MAX_SHEETS || !media.evaluate(device) {
                continue;
            }
            let Some(url) = resolve(sheet_url, href) else { continue };
            // A cycle: the sheet is already being imported further up.
            if imports.chain.contains(&url) {
                continue;
            }
            if let Some(bytes) = loader.load(&url) {
                add_sheet(&decode_css(&bytes), Some(&url), loader, device, depth + 1, imports, out);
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
    /// Stylesheets started so far.
    sheets: usize,
}

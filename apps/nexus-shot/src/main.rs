//! nexus-shot: loads an HTML file without a window, computes its styles, lays it out and
//! reports statistics. Later milestones add PNG output.
//!
//! If `url.txt` and `resources.txt` lie next to the file (a saved corpus page), linked
//! stylesheets are loaded from there and `content-type.txt` is honored.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use nexus_css::{ua_stylesheet, Device};
use nexus_engine::{CorpusLoader, NoLoader, Page, ResourceLoader, Url};
use nexus_text::Fonts;

const USAGE: &str = "usage: nexus-shot <file.html> [--dump] [--styles] [--layout] [--rects]";

struct Args {
    path: String,
    dump: bool,
    styles: bool,
    layout: bool,
    rects: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut path = None;
    let (mut dump, mut styles, mut layout, mut rects) = (false, false, false, false);
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--dump" => dump = true,
            "--styles" => styles = true,
            "--layout" => layout = true,
            "--rects" => rects = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            _ if path.is_some() => return Err(format!("more than one file given\n{USAGE}")),
            _ => path = Some(a),
        }
    }
    let path = path.ok_or_else(|| USAGE.to_string())?;
    Ok(Args { path, dump, styles, layout, rects })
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

/// One line per styled element: `<indent><tag>[#id][.class…] <summary>`.
fn print_styles(page: &Page) {
    let doc = &page.doc;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for el in doc.descendants(doc.root()) {
        let Some(style) = page.styles.get(el) else { continue };
        let depth = std::iter::successors(doc.parent_element(el), |&p| doc.parent_element(p)).count();
        let mut label = doc.local_name(el).unwrap_or("?").to_owned();
        if let Some(id) = doc.attr(el, "id") {
            label.push('#');
            label.push_str(id);
        }
        for class in doc.attr(el, "class").unwrap_or("").split_ascii_whitespace() {
            label.push('.');
            label.push_str(class);
        }
        let _ = writeln!(out, "{:indent$}{label} {}", "", style.summary(), indent = depth * 2);
    }
}

/// `id x y width height` of the border box of every element with an `id` and a box, in
/// document order.
fn print_rects(page: &Page) {
    let Some(boxes) = &page.boxes else { return };
    let rects = boxes.element_rects();
    let doc = &page.doc;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for el in doc.descendants(doc.root()) {
        let (Some(id), Some(r)) = (doc.attr(el, "id"), rects.get(&el)) else { continue };
        // `+ 0.0` turns -0 into 0.
        let _ = writeln!(out, "{id} {} {} {} {}", r.x + 0.0, r.y + 0.0, r.width + 0.0, r.height + 0.0);
    }
}

fn run() -> Result<(), String> {
    // The font scan runs in the background while the page loads.
    let mut fonts = Fonts::system();
    let args = parse_args()?;
    let bytes = std::fs::read(&args.path).map_err(|e| format!("cannot read {}: {e}", args.path))?;
    if looks_binary(&bytes) {
        return Err("not an HTML/text file".into());
    }

    let dir = Path::new(&args.path).parent().unwrap_or(Path::new("."));
    let (loader, base, content_type): (Box<dyn ResourceLoader>, Option<Url>, Option<String>) = match CorpusLoader::open(dir) {
        Some((loader, base)) => {
            let ct = std::fs::read_to_string(dir.join("content-type.txt")).ok().map(|s| s.trim().to_owned());
            (Box::new(loader), Some(base), ct.filter(|s| !s.is_empty()))
        }
        None => (Box::new(NoLoader), None, None),
    };
    let mut page = Page::load(&bytes, content_type.as_deref(), base.as_ref(), loader.as_ref(), &Device::DESKTOP);
    let t = Instant::now();
    fonts.ready();
    let fonts_ms = t.elapsed().as_secs_f64() * 1000.0;
    page.layout(&mut fonts);
    let ram_mb = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
    let encoding = nexus_dom::decode_html(&bytes, content_type.as_deref()).encoding.name();

    if args.dump {
        println!("{}", page.doc.dump());
    }
    if args.styles {
        print_styles(&page);
    }
    if args.layout
        && let (Some(boxes), Some(root)) = (&page.boxes, page.doc.element_children(page.doc.root()).next())
    {
        println!("{}", boxes.dump(&page.doc, root));
    }
    if args.rects {
        print_rects(&page);
    }
    let t = page.timings;
    let rules = ua_stylesheet().style_rule_count() + page.stylesheets.iter().map(|s| s.style_rule_count()).sum::<usize>();
    let (inherited, reset) = page.styles.distinct();
    let (boxes, lines) = page.boxes.as_ref().map_or((0, 0), |b| (b.boxes.len(), b.line_count()));
    println!(
        "nodes={} parse_ms={:.1} css_ms={:.1} style_ms={:.1} sheets={} rules={rules} styles={inherited}/{reset} boxes={boxes} lines={lines} fonts_ms={fonts_ms:.1} box_ms={:.1} layout_ms={:.1} faces={} ram_mb={ram_mb:.1} encoding={encoding}",
        page.doc.len(),
        t.parse_ms,
        t.css_ms,
        t.style_ms,
        page.stylesheets.len() + 1,
        t.box_ms,
        t.layout_ms,
        fonts.loaded_faces(),
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.starts_with("usage:") {
                eprintln!("{e}");
            } else {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

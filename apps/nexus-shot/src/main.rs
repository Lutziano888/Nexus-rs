//! nexus-shot: loads an HTML file or an `http(s)` URL without a window, computes its styles, lays it
//! out, paints one frame and reports statistics. Optionally writes the frame as PNG or benchmarks scrolling.
//!
//! If `url.txt` and `resources.txt` lie next to the file (a saved corpus page), linked
//! stylesheets are loaded from there and `content-type.txt` is honored.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use nexus_css::{ua_stylesheet, Device};
use nexus_engine::{load_target, open_file, Client, Page, Target, Url};
use nexus_paint::Frame;
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};

const USAGE: &str = concat!(
    "usage: nexus-shot <file.html|url> [--dump] [--styles] [--layout] [--rects] [--png <file>] [--scale <s>]",
    " [--scroll <css-px>] [--bench-scroll]"
);

struct Args {
    path: String,
    dump: bool,
    styles: bool,
    layout: bool,
    rects: bool,
    png: Option<String>,
    scale: f32,
    scroll: f32,
    bench_scroll: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        path: String::new(),
        dump: false,
        styles: false,
        layout: false,
        rects: false,
        png: None,
        scale: 1.0,
        scroll: 0.0,
        bench_scroll: false,
    };
    let mut path = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dump" => args.dump = true,
            "--styles" => args.styles = true,
            "--layout" => args.layout = true,
            "--rects" => args.rects = true,
            "--bench-scroll" => args.bench_scroll = true,
            "--png" => args.png = Some(it.next().ok_or_else(|| format!("--png needs a file\n{USAGE}"))?),
            "--scale" => {
                let v = it.next().ok_or_else(|| format!("--scale needs a number\n{USAGE}"))?;
                args.scale = match v.parse::<f32>() {
                    Ok(s) if s.is_finite() && (0.25..=4.0).contains(&s) => s,
                    _ => return Err(format!("--scale must be a number from 0.25 to 4, got {v}")),
                };
            }
            "--scroll" => {
                let v = it.next().ok_or_else(|| format!("--scroll needs a number\n{USAGE}"))?;
                args.scroll = match v.parse::<f32>() {
                    Ok(s) if s.is_finite() => s,
                    _ => return Err(format!("--scroll must be a finite number of CSS px, got {v}")),
                };
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            _ if path.is_some() => return Err(format!("more than one file given\n{USAGE}")),
            _ => path = Some(a),
        }
    }
    args.path = path.ok_or_else(|| USAGE.to_string())?;
    Ok(args)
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

/// Scroll positions of the benchmark: 0 to the end of the document in steps of 100 CSS px.
fn bench_positions(content_height: f32) -> Vec<f32> {
    let last = content_height - Device::DESKTOP.height;
    let mut v = vec![0.0];
    let mut y = 100.0;
    while y <= last {
        v.push(y);
        y += 100.0;
    }
    v
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Scrolls through the page one frame per step (shift plus band) and prints the frame times.
fn bench_scroll(page: &Page, frame: &mut Frame, fonts: &Fonts, glyphs: &mut GlyphCache) {
    let Some(list) = &page.display else { return };
    // The first position is the initial full frame and not a scroll step.
    frame.invalidate();
    frame.render(list, 0.0, fonts, glyphs);
    let mut times: Vec<f64> = bench_positions(page.content_height())[1..]
        .iter()
        .map(|&y| frame.render(list, y, fonts, glyphs).ms)
        .collect();
    let frames = times.len();
    let max = times.iter().copied().fold(0.0, f64::max);
    let median_ms = median(&mut times);
    let mut full: Vec<f64> = (0..5)
        .map(|_| {
            frame.invalidate();
            frame.render(list, 0.0, fonts, glyphs).ms
        })
        .collect();
    println!("bench frames={frames} median_ms={median_ms:.2} max_ms={max:.2} full_ms={:.2}", median(&mut full));
}

/// Whether `arg` is loaded over the network.
fn is_url(arg: &str) -> bool {
    arg.starts_with("http://") || arg.starts_with("https://")
}

/// Loads `arg`: an `http(s)` URL over the network, anything else as a file.
fn open(arg: &str, device: &Device) -> Result<(Page, &'static str), String> {
    if is_url(arg) {
        let mut url = Url::parse(arg).map_err(|e| format!("invalid URL {arg}: {e}"))?;
        url.set_fragment(None);
        let loaded = load_target(&Target::Url(url), device, &Client::new())
            .map_err(|e| format!("{} ({})", e.message, e.url))?;
        return Ok((loaded.page, loaded.encoding));
    }
    let opened = open_file(Path::new(arg), device)?;
    Ok((opened.page, opened.encoding))
}

fn run(start: Instant) -> Result<(), String> {
    // The font scan runs in the background while the page loads.
    let mut fonts = Fonts::system();
    let args = parse_args()?;
    let (mut page, encoding) = open(&args.path, &Device { scale: args.scale, ..Device::DESKTOP })?;

    let t = Instant::now();
    fonts.ready();
    let fonts_ms = t.elapsed().as_secs_f64() * 1000.0;
    page.layout(&mut fonts);
    page.paint(&fonts);

    let (w, h) = ((1280.0 * args.scale).round() as u32, (800.0 * args.scale).round() as u32);
    let mut frame = Frame::new(w, h, args.scale).ok_or_else(|| format!("cannot allocate a {w}x{h} frame"))?;
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let (mut items, mut placed, mut raster_ms) = (0, 0, 0.0);
    if let Some(list) = &page.display {
        raster_ms = frame.render(list, args.scroll, &fonts, &mut glyphs).ms;
        items = list.items.len();
        placed = list.glyphs.len();
    }
    let first_paint_ms = start.elapsed().as_secs_f64() * 1000.0;
    let ram_mb = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
    let glyph_kb = glyphs.bytes() / 1024;
    if let Some(png) = &args.png {
        frame.save_png(Path::new(png))?;
    }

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
    // Fetching the HTML (stylesheet fetches count to css_ms); only for pages from the network.
    let net = if is_url(&args.path) { format!(" net_ms={:.1}", t.net_ms) } else { String::new() };
    println!(
        "nodes={}{net} parse_ms={:.1} css_ms={:.1} style_ms={:.1} sheets={} rules={rules} styles={inherited}/{reset} boxes={boxes} lines={lines} fonts_ms={fonts_ms:.1} box_ms={:.1} layout_ms={:.1} items={items} glyphs={placed} paint_ms={:.1} raster_ms={raster_ms:.1} first_paint_ms={first_paint_ms:.1} glyph_kb={glyph_kb} faces={} ram_mb={ram_mb:.1} encoding={encoding}",
        page.doc.len(),
        t.parse_ms,
        t.css_ms,
        t.style_ms,
        page.stylesheets.len() + 1,
        t.box_ms,
        t.layout_ms,
        t.paint_ms,
        fonts.loaded_faces(),
    );
    if args.bench_scroll {
        bench_scroll(&page, &mut frame, &fonts, &mut glyphs);
    }
    Ok(())
}

fn main() -> ExitCode {
    let start = Instant::now();
    match run(start) {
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

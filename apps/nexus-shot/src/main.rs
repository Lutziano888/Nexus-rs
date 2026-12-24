//! nexus-shot: loads an HTML file or an `http(s)` URL without a window, computes its styles, lays it
//! out, paints one frame and reports statistics. Optionally writes the frame as PNG or benchmarks scrolling.
//!
//! If `url.txt` and `resources.txt` lie next to the file (a saved corpus page), linked
//! stylesheets and images are loaded from there and `content-type.txt` is honored.
//!
//! With `--settle <s>` the timers and `fetch`/XHR requests of the scripts run for up to `s` seconds before the
//! frame, like in the window (requests one after another).
//!
//! After the first frame (`first_paint_ms`) it waits for the images of the first screen and the ones not
//! `loading=lazy`, lays out again and renders the frame that `--png` writes with them. It reads the headers of all
//! of them but decodes only those painted in the frame, so on image-heavy pages the decoded cache keeps them all.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_css::{ua_stylesheet, Device};
use nexus_engine::{
    frames, load_target, open_file, Client, CorpusLoader, ImageEvent, ImageService, ImageSource, Page, Probe, Target, Update,
    Js, NetReply, Url,
};
use nexus_image::{DecodedCache, DECODED_BUDGET};
use nexus_net::ScriptRequest;
use nexus_paint::{Bitmaps, Frame};
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};

const USAGE: &str = concat!(
    "usage: nexus-shot <file.html|url> [--dump] [--styles] [--layout] [--rects] [--png <file>] [--scale <s>]",
    " [--scroll <css-px>] [--bench-scroll] [--images] [--settle <seconds>]"
);

/// Rounds of fetching, laying out and decoding: a new layout can bring new images into the first screen.
const IMAGE_ROUNDS: usize = 3;
/// Longest wait for one event of the image service; then the images still waited for count as broken.
const IMAGE_WAIT: Duration = Duration::from_secs(30);
/// The generation of the only page.
const GENERATION: u64 = 1;

/// The viewport: 1280x800, or `NEXUS_VIEW=WxH` (e.g. `1919x990` for a maximised window).
fn desktop() -> Device {
    let mut d = Device::DESKTOP;
    if let Some((w, h)) = std::env::var("NEXUS_VIEW").ok().as_deref().and_then(|v| v.split_once('x')) {
        if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
            d.width = w;
            d.height = h;
        }
    }
    d
}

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
    images: bool,
    settle: f32,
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
        images: false,
        settle: 0.0,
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
            "--images" => args.images = true,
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
            "--settle" => {
                let v = it.next().ok_or_else(|| format!("--settle needs a number\n{USAGE}"))?;
                args.settle = match v.parse::<f32>() {
                    Ok(s) if (0.0..=60.0).contains(&s) => s,
                    _ => return Err(format!("--settle must be seconds from 0 to 60, got {v}")),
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
    let last = content_height - desktop().height;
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
fn bench_scroll(page: &Page, frame: &mut Frame, fonts: &Fonts, glyphs: &mut GlyphCache, images: &dyn Bitmaps) {
    let Some(list) = &page.display else { return };
    // The first position is the initial full frame and not a scroll step.
    frame.invalidate();
    frame.render_with(list, 0.0, fonts, glyphs, images);
    let mut times: Vec<f64> = bench_positions(page.content_height())[1..]
        .iter()
        .map(|&y| frame.render_with(list, y, fonts, glyphs, images).ms)
        .collect();
    let frames = times.len();
    let max = times.iter().copied().fold(0.0, f64::max);
    let median_ms = median(&mut times);
    let mut full: Vec<f64> = (0..5)
        .map(|_| {
            frame.invalidate();
            frame.render_with(list, 0.0, fonts, glyphs, images).ms
        })
        .collect();
    println!("bench frames={frames} median_ms={median_ms:.2} max_ms={max:.2} full_ms={:.2}", median(&mut full));
}

/// Whether `arg` is loaded over the network.
fn is_url(arg: &str) -> bool {
    arg.starts_with("http://") || arg.starts_with("https://")
}

/// Runs what the scripts left to do, like the window does between frames: their requests (one after another) and
/// the timers that come due within `limit`. Changes to the document are styled and laid out again.
fn settle(page: &mut Page, js: &mut Js, fonts: &mut Fonts, client: &Client, limit: Duration) {
    let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
    let view = (desktop().width, desktop().height);
    let end = Instant::now() + limit;
    let mut dirty = true;
    // Where the time goes (reported with `NEXUS_JS_CONSOLE`): relayout, style snapshots, requests, timers.
    let (mut t_layout, mut t_styles, mut t_net, mut t_timers, mut rounds) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u32);
    while Instant::now() < end {
        rounds += 1;
        let t0 = Instant::now();
        if dirty {
            page.restyle_quiet();
            page.layout(fonts);
            js.set_layout(page.node_rects(), view);
        }
        t_layout += t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        // Only a restyle changes what `getComputedStyle` answers.
        if js.wants_styles() && (dirty || !js.has_styles()) {
            js.set_styles(page.style_snapshot());
        }
        t_styles += t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        let requests = js.take_requests();
        let idle = requests.is_empty();
        // Requests of one round go out in parallel (a page like YouTube asks for ~100 icons at once).
        let mut jobs = Vec::new();
        for r in requests {
            let Ok(url) = Url::parse(&r.url) else { continue };
            let body = r.body_bytes();
            jobs.push((r.id, ScriptRequest { method: r.method, url, headers: r.headers, body }));
        }
        let mut answers: Vec<Option<Result<_, _>>> = (0..jobs.len()).map(|_| None).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Option<Result<_, _>>>> = (0..jobs.len()).map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|sc| {
            for _ in 0..jobs.len().min(12) {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some((_, req)) = jobs.get(i) else { break };
                    *slots[i].lock().unwrap() = Some(client.send(req));
                });
            }
        });
        for (slot, a) in slots.into_iter().zip(answers.iter_mut()) {
            *a = slot.into_inner().unwrap();
        }
        for ((id, req), answer) in jobs.into_iter().zip(answers) {
            let answer = answer.expect("answered");
            if report {
                match &answer {
                    Ok(a) => {
                        eprintln!("net: {} {} -> {} ({} bytes)", req.method, req.url, a.status, a.body.len());
                        if a.status >= 400 {
                            let body = String::from_utf8_lossy(&a.body[..a.body.len().min(300)]).replace('\n', " ");
                            eprintln!("net:   request body {} bytes, headers {:?}; reply: {body}", req.body.len(), req.headers.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>());
                        }
                    }
                    Err(e) => eprintln!("net: {} {} failed: {e:?}", req.method, req.url),
                }
            }
            let reply = answer
                .map(|a| NetReply { status: a.status, url: a.url.to_string(), headers: a.headers, body: a.body })
                .map_err(|_| ());
            js.net_done(&mut page.doc, id, reply);
        }
        // The frames: what they are to show is loaded at once, all together.
        let loads = frames::step(page, fonts, 0.0).loads;
        let framed = !loads.is_empty();
        let done: Vec<_> = std::thread::scope(|sc| {
            let jobs: Vec<_> = loads.into_iter().map(|l| sc.spawn(move || l.run(client))).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        for d in done {
            frames::loaded(page, fonts, d);
        }
        frames::draw(page, fonts);
        t_net += t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        // A timer may start a request: it is only idle after a round in which no timer ran either.
        let ran = frames::with_fonts(fonts, || js.run_due_timers(&mut page.doc, Instant::now()));
        t_timers += t0.elapsed().as_secs_f64();
        if report {
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
        }
        dirty = js.take_dirty();
        if idle && ran == 0 && !dirty && !framed {
            match js.next_timer_due() {
                Some(due) if due < end => std::thread::sleep(due.saturating_duration_since(Instant::now())),
                _ => break,
            }
        }
    }
    if report {
        eprintln!("settle: rounds={rounds} layout={t_layout:.1}s styles={t_styles:.1}s net={t_net:.1}s timers={t_timers:.1}s");
        for (ms, n, what) in nexus_js::timer_profile(12) {
            eprintln!("profile: {ms:8.0} ms {n:6} calls  {what}");
        }
    }
    if dirty {
        page.restyle_quiet();
    }
}

/// Loads `arg`: an `http(s)` URL over the network, anything else as a file. Also returns where the images of an
/// `http(s)` page come from (`None` for a file: see [`file_images`]).
fn open(arg: &str, device: &Device, client: &Client) -> Result<(Page, &'static str, Option<ImageSource>), String> {
    if is_url(arg) {
        let mut url = Url::parse(arg).map_err(|e| format!("invalid URL {arg}: {e}"))?;
        url.set_fragment(None);
        let loaded = load_target(&Target::Url(url), device, client)
            .map_err(|e| format!("{} ({})", e.message, e.url))?;
        return Ok((loaded.page, loaded.encoding, Some(loaded.images)));
    }
    let opened = open_file(Path::new(arg), device)?;
    Ok((opened.page, opened.encoding, None))
}

/// Where the images of the file page `path` come from, as `load_target` decides it: the copies of a corpus page
/// (never the network), else `file:` images and the network.
fn file_images(path: &Path) -> ImageSource {
    let dir = path.parent().unwrap_or(Path::new("."));
    match CorpusLoader::open(dir) {
        Some((corpus, _)) => ImageSource { corpus: Some(Arc::new(corpus)), ..ImageSource::default() },
        None => ImageSource { client: Some(Client::new()), files: true, ..ImageSource::default() },
    }
}

/// What waiting for the images gave: the decoded bitmaps, the time spent waiting for the service and the URLs
/// requested, in order.
struct LoadedImages {
    decoded: DecodedCache,
    ms: f64,
    urls: Vec<String>,
}

/// Applies `update` to the page.
fn apply(page: &mut Page, fonts: &mut Fonts, update: Update) {
    match update {
        Update::None => {}
        Update::Repaint => page.paint(fonts),
        Update::Relayout => {
            page.layout(fonts);
            page.paint(fonts);
        }
    }
}

/// The image service of one page and the keys it is waited for; results of keys given up are ignored.
struct Waiter {
    rx: Receiver<ImageEvent>,
    given_up: HashSet<Arc<str>>,
    ms: f64,
}

impl Waiter {
    /// Waits until no key of `pending` is left: a `Probed` goes to the page, a `Decoded` into `decoded`. After
    /// [`IMAGE_WAIT`] without an event, the keys left count as broken. Returns what the page must do.
    fn wait(&mut self, page: &mut Page, decoded: &mut DecodedCache, mut pending: HashSet<Arc<str>>) -> Update {
        let t = Instant::now();
        let mut update = Update::None;
        let mut note = |page: &mut Page, key: &str, probe: Probe| {
            update = update.max(page.image_probed(key, probe));
            frames::image_probed(key, &probe);
        };
        while !pending.is_empty() {
            let Ok(event) = self.rx.recv_timeout(IMAGE_WAIT) else {
                for key in pending.drain() {
                    note(page, &key, Probe::Broken);
                    self.given_up.insert(key);
                }
                break;
            };
            let key = match event {
                ImageEvent::Probed { key, .. } | ImageEvent::Decoded { key, .. } if self.given_up.contains(&key) => {
                    continue;
                }
                ImageEvent::Probed { key, probe, .. } => {
                    note(page, &key, probe);
                    key
                }
                ImageEvent::Decoded { key, bitmap, .. } => {
                    decoded.insert(key.clone(), bitmap);
                    key
                }
            };
            pending.remove(&key);
        }
        self.ms += t.elapsed().as_secs_f64() * 1000.0;
        update
    }
}

/// Waits for the images of the first screen at `scroll` (and those not `lazy`) from `source`: in up to
/// [`IMAGE_ROUNDS`] rounds it requests what the page wants, waits for the headers, lays out or paints again,
/// decodes the images painted in the frame (`view` CSS px from `scroll` down) at their size for `scale` and waits
/// for the bitmaps.
fn load_images(page: &mut Page, fonts: &mut Fonts, source: ImageSource, scroll: f32, view: f32, scale: f32)
    -> LoadedImages {
    let (tx, rx) = channel();
    // `notify` runs under the service lock: it only sends.
    let service = ImageService::new(Box::new(move |e| {
        let _ = tx.send(e);
    }));
    service.start_page(GENERATION, source);
    let mut waiter = Waiter { rx, given_up: HashSet::new(), ms: 0.0 };
    let mut decoded = DecodedCache::new(DECODED_BUDGET);
    let mut urls = Vec::new();
    for _ in 0..IMAGE_ROUNDS {
        let mut requests = page.image_requests(scroll);
        requests.extend(frames::image_requests());
        let fresh = !requests.is_empty();
        let pending: HashSet<Arc<str>> = requests.iter().map(|r| r.key.clone()).collect();
        urls.extend(requests.iter().map(|r| r.url.to_string()));
        service.request(GENERATION, requests);
        let update = waiter.wait(page, &mut decoded, pending);
        apply(page, fonts, update);
        if frames::draw(page, fonts) {
            page.paint(fonts);
        }

        let mut wanted = HashSet::new();
        for (key, w, h) in page.wanted_sizes_in(scale, scroll, scroll + view).into_iter().chain(frames::wanted_sizes(scale)) {
            if decoded.size_of(&key) != Some((w, h)) && !waiter.given_up.contains(&key) {
                service.decode(GENERATION, key.clone(), w, h);
                wanted.insert(key);
            }
        }
        let decode_work = !wanted.is_empty();
        // A decode that fails reports the image broken.
        let update = waiter.wait(page, &mut decoded, wanted);
        apply(page, fonts, update);
        // Nothing new: the next round would find nothing either.
        if !fresh && !decode_work {
            break;
        }
    }
    LoadedImages { decoded, ms: waiter.ms, urls }
}

fn run(start: Instant) -> Result<(), String> {
    // The font scan runs in the background while the page loads.
    let mut fonts = Fonts::system();
    let args = parse_args()?;
    // Shared with the scripts' requests of `--settle`: they send the cookies of the page load.
    let client = Client::new();
    // Diagnostics: `NEXUS_COOKIES=<cookies.json>` loads a cookie jar saved by the window app (e.g. a consent cookie).
    if let Some(f) = std::env::var_os("NEXUS_COOKIES") {
        client.load_cookies(std::path::Path::new(&f));
    }
    let modules = client.clone();
    // A computed `import()` (lazy routes) fetches its module like in the window.
    nexus_js::set_module_fetch(Box::new(move |url| {
        let text = modules.module_text(&Url::parse(url).ok()?);
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("load: module on demand {url} ok={}", text.is_some());
        }
        text
    }));
    let http = client.clone();
    nexus_js::set_http_fetch(Box::new(move |_page, method, url, headers, body| {
        let req = ScriptRequest { method: method.into(), url: Url::parse(url).ok()?, headers: headers.to_vec(), body: body.to_vec() };
        let started = Instant::now();
        let r = http.send(&req).ok();
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("load: {method} {url} -> {} ({:.0} ms)", r.as_ref().map_or(0, |r| r.status), started.elapsed().as_secs_f64() * 1000.0);
        }
        let r = r?;
        Some((r.status, r.headers, r.body))
    }));
    let (mut page, encoding, source) = open(&args.path, &Device { scale: args.scale, ..desktop() }, &client)?;

    let t = Instant::now();
    fonts.ready();
    let fonts_ms = t.elapsed().as_secs_f64() * 1000.0;
    // With `--settle` the realm stays alive (as in the window: timers and image `load` events go on afterwards);
    // otherwise the timers run to the end here.
    let mut realm = if args.settle > 0.0 { page.run_scripts_live(&mut fonts) } else { page.run_scripts_with_layout(&mut fonts).map(Js::from) };
    if let (Some(js), true) = (&mut realm, std::env::var_os("NEXUS_JS_CONSOLE").is_some()) {
        for line in js.take_console() {
            eprintln!("js: {line}");
        }
    }
    if let Some(js) = &mut realm
        && args.settle > 0.0
    {
        settle(&mut page, js, &mut fonts, &client, Duration::from_secs_f32(args.settle));
    }
    // Diagnostics: `NEXUS_EVAL=<file>` runs a script after the page settled; its console output is printed.
    if let (Some(js), Some(f)) = (&mut realm, std::env::var_os("NEXUS_EVAL"))
        && let Ok(src) = std::fs::read_to_string(f)
    {
        if let Err(e) = js.run(&mut page.doc, &src) {
            eprintln!("eval: {e}");
        }
        for line in js.take_console() {
            eprintln!("eval: {line}");
        }
        // `NEXUS_EVAL_SETTLE=<seconds>`: let the page react to what the script did, then print the console again.
        if let Some(s) = std::env::var("NEXUS_EVAL_SETTLE").ok().and_then(|s| s.parse::<f32>().ok()) {
            settle(&mut page, js, &mut fonts, &client, Duration::from_secs_f32(s));
            for line in js.take_console() {
                eprintln!("eval: {line}");
            }
        }
    }
    // Diagnostics: the document as the scripts left it.
    if let Some(f) = std::env::var_os("NEXUS_DUMP_DOM") {
        let root = page.doc.root();
        let _ = std::fs::write(f, page.doc.outer_html(root));
    }
    page.layout(&mut fonts);
    frames::draw(&mut page, &mut fonts);
    // Diagnostics: `NEXUS_DUMP_STYLES=<file>` lists display/position of every element below `ytd-app` that has no box.
    if let Some(f) = std::env::var_os("NEXUS_DUMP_STYLES") {
        let mut out = String::new();
        for n in page.doc.descendants(page.doc.root()) {
            if let (Some(name), Some(st)) = (page.doc.local_name(n), page.styles.get(n)) {
                let has_box = page.boxes.as_ref().is_some_and(|t| t.box_of(n).is_some());
                out.push_str(&format!("{name} display={:?} position={:?} box={has_box}\n", st.reset.display, st.reset.position));
            }
        }
        let _ = std::fs::write(f, out);
    }
    // Diagnostics: the box tree with geometry.
    if let (Some(f), Some(tree)) = (std::env::var_os("NEXUS_DUMP_BOXES"), page.boxes.as_ref()) {
        let _ = std::fs::write(f, { let html = page.doc.children(page.doc.root()).find(|&n| page.doc.local_name(n) == Some("html")).unwrap_or(page.doc.root()); tree.dump(&page.doc, html) });
    }
    page.paint(&fonts);

    let view = desktop();
    let (w, h) = ((view.width * args.scale).round() as u32, (view.height * args.scale).round() as u32);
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
    // The times of the first layout and paint; a layout for the images overwrites them.
    let t = page.timings;

    let source = source.unwrap_or_else(|| file_images(Path::new(&args.path)));
    let mut images = load_images(&mut page, &mut fonts, source.clone(), args.scroll, view.height, args.scale);
    // Pages reveal an image from its `load` event (YouTube keeps `visibility:hidden` until then): tell the scripts
    // about the images that arrived, let them react, and load what that brought.
    if let Some(js) = &mut realm
        && args.settle > 0.0
    {
        let imgs = page.take_loaded_images();
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("load events for {} images", imgs.len());
        }
        if !imgs.is_empty() {
            for (n, ok) in imgs {
                js.dispatch(&mut page.doc, Some(n), if ok { "load" } else { "error" }, false, "Event", &[]);
            }
            settle(&mut page, js, &mut fonts, &client, Duration::from_secs_f32(args.settle.min(5.0)));
            page.layout(&mut fonts);
            page.paint(&fonts);
            images = load_images(&mut page, &mut fonts, source, args.scroll, view.height, args.scale);
        }
    }
    let (new, relayout) = page.canvas_frames(&|_| false, true);
    if relayout {
        page.layout(&mut fonts);
        page.paint(&fonts);
    }
    for (key, bitmap) in new.into_iter().chain(frames::canvas_frames(&|_| false, true)) {
        images.decoded.insert(key, bitmap);
    }
    if let Some(png) = &args.png {
        // The frame with the images (and the layout they gave).
        if let Some(list) = &page.display {
            frame.invalidate();
            frame.render_with(list, args.scroll, &fonts, &mut glyphs, &images.decoded);
        }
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
    if args.images {
        // A `data:` URL needs no download (and can be very long).
        for url in images.urls.iter().filter(|u| !u.starts_with("data:")) {
            println!("image {url}");
        }
    }
    if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
        eprintln!("{}", nexus_js::code_cache_stats());
        let (n, us) = nexus_js::lazy_stats();
        eprintln!("lazy: {n} function bodies compiled on first call, {:.1} ms", us as f64 / 1000.0);
        let (c, r, us) = nexus_js::jit_totals();
        eprintln!("jit: {c} functions compiled, {r} not, {:.1} ms", us as f64 / 1000.0);
    }
    let stats = page.image_stats();
    let rules = ua_stylesheet().style_rule_count() + page.stylesheets.iter().map(|s| s.style_rule_count()).sum::<usize>();
    let (inherited, reset) = page.styles.distinct();
    let (boxes, lines) = page.boxes.as_ref().map_or((0, 0), |b| (b.boxes.len(), b.line_count()));
    // Fetching the HTML (stylesheet fetches count to css_ms); only for pages from the network.
    let net = if is_url(&args.path) { format!(" net_ms={:.1}", t.net_ms) } else { String::new() };
    println!(
        "nodes={}{net} parse_ms={:.1} js_ms={:.1} css_ms={:.1} style_ms={:.1} sheets={} rules={rules} styles={inherited}/{reset} boxes={boxes} lines={lines} fonts_ms={fonts_ms:.1} box_ms={:.1} layout_ms={:.1} items={items} glyphs={placed} paint_ms={:.1} raster_ms={raster_ms:.1} first_paint_ms={first_paint_ms:.1} glyph_kb={glyph_kb} faces={} ram_mb={ram_mb:.1} encoding={encoding} images={}/{}/{} image_ms={:.1} image_kb={}",
        page.doc.len(),
        t.parse_ms,
        t.js_ms,
        t.css_ms,
        t.style_ms,
        page.stylesheets.len() + 1,
        t.box_ms,
        t.layout_ms,
        t.paint_ms,
        fonts.loaded_faces(),
        stats.requested,
        stats.ready,
        stats.broken,
        images.ms,
        images.decoded.bytes() / 1024,
    );
    if args.bench_scroll {
        bench_scroll(&page, &mut frame, &fonts, &mut glyphs, &images.decoded);
    }
    Ok(())
}

#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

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

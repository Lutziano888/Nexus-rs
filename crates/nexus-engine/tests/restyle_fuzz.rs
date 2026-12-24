//! Random changes to a page, brought to the screen the way the window does it (the short ways: partial restyle,
//! patched boxes, only the changed rows painted again), and compared with the same document loaded anew.
//! `NEXUS_FUZZ_SEEDS=5000` for a long run.

use std::collections::HashMap;

use nexus_css::Device;
use nexus_engine::*;
use nexus_paint::{DisplayList, Frame};
use nexus_text::{GlyphCache, DEFAULT_GLYPH_BUDGET};

const CSS: &str = "
body { margin: 0; font: 10px Test; background: #fafafa }
div { margin: 2px }
.flex { display: flex; gap: 3px }
.card { width: 90px; border: 1px solid #333; padding: 2px; background: #ddd }
.clip { overflow: hidden; border-radius: 7px; height: 24px }
.abs { position: absolute; left: 30px; top: 5px; width: 14px; height: 14px; background: #00f }
.rel { position: relative }
.fix { position: fixed; top: 0; right: 0; width: 40px; height: 12px; background: rgba(255,0,0,.5) }
.stick { position: sticky; top: 0; background: #ff0 }
.float { float: left; width: 20px; height: 20px; background: #0a0 }
.ib { display: inline-block; width: 16px; height: 9px; background: #f0f }
.c0 { color: #c00 } .c1 { background: #0cc } .c2 { width: 130px } .c3 { height: 40px } .c4 { display: none }
.c5 { transform: translate(7px, 3px) } .c6 { transform: scale(1.3) } .c7 { transform: rotate(20deg) }
.c8 { opacity: .4 } .c9 { border-radius: 9px } .c10 { box-shadow: 0 3px 6px #000 } .c11 { margin-left: 11px }
.c12 { padding: 5px } .c13 { font-size: 14px } .c14 { position: relative; top: 4px; z-index: 3 }
.c15 { visibility: hidden } .c16 { overflow: hidden; height: 18px } .c17 { transform: translate(50%, -25%) }
.c18::after { content: 'x' } .c19 { border: 2px dashed #e0a } .c20 { text-decoration: underline }
[data-on] { outline: 1px solid #000; background: #fc9 } [aria-expanded=true] > span { color: #06c }
.card:hover { background: #bdf; transform: translate(0, -2px) }
.ib:hover { width: 30px } span:hover { color: #090 } .float:hover { opacity: .5 } .abs:hover { transform: scale(2) }
";

const BODY: &str = "<div class=fix id=n0>fix</div>
<div class=flex id=n1><div class='card' id=n2><span id=n3>eins</span> <span id=n4>zwei drei</span></div>
<div class='card rel' id=n5>vier<div class=abs id=n6></div></div><div class='card clip' id=n7><div id=n8 class=float></div>f\u{fc}nf sechs sieben acht</div></div>
<div class=stick id=n9>stick</div>
<div id=n10 class=rel><div class=float id=n11></div>Text um den Float herum <span class=ib id=n12></span> und weiter</div>
<div id=list><div id=n13>Zeile</div></div>
<div id=n14 aria-expanded=false><span id=n15>unten</span></div>
<div class='c6' id=n16><div class='card' id=n17>in Skala <span id=n18>x</span></div></div>
<div id=n19 style='height:700px'>lang</div><div id=n20 class=card>ganz unten</div>";

/// Counters on top of `CSS`: on classes that come and go, on pseudo-elements, nested, on list items.
const COUNTERS: &str = "
div { counter-increment: n } .card { counter-reset: n 4 m } .rel::before { content: counters(n, '.') ' ' } span::before { content: counter(n) }
.c0 { counter-increment: n 5 } .c1 { counter-reset: n } .c2::before { content: 'b'; counter-increment: n 2 } .c3 { counter-set: n 7 }
.c5::after { counter-increment: m; content: counter(m, upper-roman) } .c9 { counter-reset: m 3 } .c13::after { content: counters(m, '-') }
.c20::before { content: counter(list-item) '. ' } #list { counter-reset: n 1 } #list > div::before { content: counter(n, lower-alpha) ') ' }
li::before { content: '(' counters(list-item, '.') ')' } li { display: list-item }";

const LISTS: &str = "<ol id=n21 start=3><li id=n22>a</li><li id=n23>b<ul id=n24><li id=n25>c</li><li id=n26>d</li></ul></li><li id=n27>e</li></ol>
<div id=n28 class=rel>f</div>";

const IDS: usize = 21;
const WORDS: [&str; 9] = ["a", "0:07", "0:08", "1:11", "mehr Text hier", "0:07 / 3:32", "ein sehr langer Satz der \u{fc}ber die Zeile hinaus l\u{e4}uft", "x y", ""];

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

fn load(html: &str) -> Page {
    let base = Url::parse("https://ex.test/page.html").unwrap();
    let device = Device { width: 400.0, height: 500.0, scale: 1.0, dark: false };
    Page::load(html.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &device)
}

fn by_id(p: &Page, id: &str) -> Option<NodeId> {
    let d = &p.doc;
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id))
}

/// One random change of the document; says what it did.
fn mutate(p: &mut Page, rng: &mut Rng, fresh_id: &mut usize) -> String {
    let id = format!("n{}", rng.next(IDS));
    let Some(n) = by_id(p, &id) else { return String::new() };
    match rng.next(9) {
        0 | 1 => {
            let base = p.doc.attr(n, "class").unwrap_or("").split(' ').filter(|c| !c.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            let c = format!("c{}", rng.next(21));
            let mut next: Vec<String> = base.into_iter().filter(|x| *x != c).collect();
            if rng.next(3) > 0 {
                next.push(c);
            }
            let value = next.join(" ");
            p.doc.set_attr(n, "class", &value);
            format!("{id} class='{value}'")
        }
        2 => {
            let v = rng.next(60) as i32 - 20;
            let style = match rng.next(8) {
                0 => format!("transform: translate({v}px, {}px)", rng.next(20)),
                1 => format!("transform: scaleX({})", v.abs() as f32 / 40.0),
                2 => format!("background: #{:03x}", rng.next(4096)),
                3 => format!("opacity: {}", rng.next(11) as f32 / 10.0),
                4 => format!("width: {}px", 20 + v.abs() * 3),
                5 => format!("color: #{:03x}", rng.next(4096)),
                6 => format!("height: {}px; border-radius: {}px", 10 + v.abs(), rng.next(12)),
                _ => String::new(),
            };
            p.doc.set_attr(n, "style", &style);
            format!("{id} style='{style}'")
        }
        3 => {
            let (name, value) = [("data-on", ""), ("aria-expanded", "true"), ("aria-label", "z"), ("data-x", "1")][rng.next(4)];
            if rng.next(2) == 0 {
                p.doc.set_attr(n, name, value);
                format!("{id} set {name}={value}")
            } else {
                p.doc.remove_attr(n, name);
                format!("{id} remove {name}")
            }
        }
        4 => {
            // Only elements whose children are no elements, or the ids vanish.
            let d = &p.doc;
            if d.descendants(n).skip(1).any(|c| d.local_name(c).is_some()) {
                return String::new();
            }
            let text = WORDS[rng.next(WORDS.len())];
            p.doc.set_text_content(n, text);
            format!("{id} text '{text}'")
        }
        5 => {
            let list = by_id(p, "list").expect("list");
            let d = p.doc.create_element("div");
            *fresh_id += 1;
            p.doc.set_attr(d, "id", &format!("x{fresh_id}"));
            p.doc.set_text_content(d, WORDS[rng.next(WORDS.len())]);
            p.doc.append(list, d);
            "append".into()
        }
        6 => {
            let list = by_id(p, "list").expect("list");
            let Some(c) = p.doc.node(list).first_child else { return String::new() };
            p.doc.detach(c);
            "remove first".into()
        }
        _ => {
            p.doc.set_attr(n, "title", WORDS[rng.next(WORDS.len())]);
            format!("{id} title")
        }
    }
}

/// Like [`mutate`], for pages with counters: also moves and hides elements and changes counters in `style`.
fn mutate_counting(p: &mut Page, rng: &mut Rng, fresh_id: &mut usize) -> String {
    let (id, to) = (format!("n{}", rng.next(COUNTING_IDS)), format!("n{}", rng.next(COUNTING_IDS)));
    let (Some(n), Some(at)) = (by_id(p, &id), by_id(p, &to)) else { return mutate(p, rng, fresh_id) };
    match rng.next(8) {
        0 | 1 => {
            let (what, name) = (["reset", "increment", "set"][rng.next(3)], ["n", "n", "m", "list-item"][rng.next(4)]);
            let style = [format!("counter-{what}: {name} {}", rng.next(9) as i32 - 2), "display: none".into(), "display: contents".into(), String::new()];
            let style = &style[rng.next(6).saturating_sub(2)];
            p.doc.set_attr(n, "style", style);
            format!("{id} style='{style}'")
        }
        2 | 3 if !p.doc.descendants(n).any(|x| x == at) => {
            p.doc.detach(n);
            if rng.next(2) == 0 {
                p.doc.append(at, n);
            } else {
                p.doc.insert_before(at, n);
            }
            format!("{id} moved to {to}")
        }
        4 => {
            let class = format!("c{}", rng.next(21));
            p.doc.set_attr(n, "class", &class);
            format!("{id} class='{class}'")
        }
        _ => mutate(p, rng, fresh_id),
    }
}

const COUNTING_IDS: usize = 29;

fn pictures(list: &DisplayList) -> String {
    let overlays: Vec<_> = list.overlays.iter().map(|o| (&o.list.items, &o.list.bounds, &o.list.glyphs, o.at, o.until)).collect();
    format!("{:?}\n{:?}\n{:?}\n{:?}", list.items, list.bounds, list.glyphs, overlays)
}

/// The first place where two dumps differ, with what surrounds it.
fn difference(a: &str, b: &str) -> String {
    let at = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let cut = |s: &str| {
        let from = (at.saturating_sub(120)..=at).find(|&i| s.is_char_boundary(i)).unwrap_or(0);
        s[from..].chars().take(240).collect::<String>()
    };
    format!("short: …{}…\nanew:  …{}…", cut(a), cut(b))
}

fn repaint(p: &mut Page, fonts: &nexus_text::Fonts, frame: &mut Frame) {
    let before = p.take_painted();
    p.paint(fonts);
    if let (Some(before), Some(list)) = (before, &p.display) {
        frame.list_changed(list, &before);
    }
}

#[test]
fn the_short_ways_show_what_a_fresh_page_shows() {
    compare(&format!("<!doctype html><style>{CSS}</style>{BODY}"), IDS, mutate);
}

#[test]
fn the_short_ways_count_like_a_fresh_page() {
    compare(&format!("<!doctype html><style>{CSS}{COUNTERS}</style>{BODY}{LISTS}"), COUNTING_IDS, mutate_counting);
}

/// Answers what the page asks for until it asks for nothing more, and paints it.
fn fetch_pictures(p: &mut Page, fonts: &mut nexus_text::Fonts) {
    loop {
        let asked = p.image_requests(0.0);
        if asked.is_empty() {
            break;
        }
        for r in asked {
            // The size follows from the address; one is broken.
            let side = r.key.bytes().map(u32::from).sum::<u32>() % 37 + 4;
            let probe = if r.key.contains("broken") { Probe::Broken } else { Probe::Ready { width: side, height: side + 3 } };
            if p.image_probed(&r.key, probe) == Update::Relayout {
                p.layout(fonts);
            }
        }
    }
    p.paint(fonts);
}

/// Scripts that change inline `<svg>`s and the sources of `<picture>`s and measure in between: the page shows the
/// pictures it shows when loaded anew.
#[test]
fn changed_svgs_and_picture_sources_show_what_a_fresh_page_shows() {
    const HTML: &str = "<style>body { margin: 0; font: 10px Test } .red { color: #c00 } .fill path { fill: #0a0 } .gone path { display: none }
        .fix { width: 20px; height: 20px } i ~ svg path { stroke: #00f } .pale { opacity: .5 }</style>
        <div id=a><b id=b>x</b><svg id=s width=20 height=20><g id=g><path id=p d='M0 0h9v9z' fill=currentColor></path></g></svg></div>
        <div id=c><picture id=q><source id=o srcset=o.png><source id=u srcset='u.png 2x'><img id=m src=m.png alt=m></picture></div>
        <picture id=r><source id=v srcset=v.png media='(min-width: 9999px)'><img id=n class=fix src=n.png></picture><img id=f class=fix src=f.png><p id=w>end</p>";
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let (mut frames, mut compared) = (0, 0);
    for seed in 1..=seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut fonts = test_fonts();
        let mut p = load(HTML);
        p.restyle();
        p.layout(&mut fonts);
        fetch_pictures(&mut p, &mut fonts);
        let mut log = Vec::new();
        for _ in 0..20 {
            for _ in 0..1 + rng.next(4) {
                let mut one = |list: &[&'static str]| list[rng.next(list.len())];
                let kind = one(&["path", "class", "class", "srcset", "srcset", "media", "type", "src", "move", "add", "remove", "text"]);
                let (id, name, value) = match kind {
                    "path" => (one(&["p", "p", "s"]), one(&["d", "fill", "stroke"]), one(&["M0 0h5v5z", "M1 1h7v3z", "red", "currentColor"])),
                    "class" => (one(&["a", "b", "s", "g", "p", "m", "n", "f", "c"]), "class", one(&["red", "fill", "gone", "fix", "pale", ""])),
                    "srcset" => (one(&["o", "u", "v", "m"]), "srcset", one(&["1.png", "2.png 2x", "broken.png", "", "3.png 1x, 4.png 2x"])),
                    "media" => (one(&["o", "u", "v"]), "media", one(&["(min-width: 1px)", "(min-width: 9999px)", "print"])),
                    "type" => (one(&["o", "u", "v"]), "type", one(&["image/png", "image/none"])),
                    "src" => (one(&["m", "n", "f"]), "src", one(&["5.png", "6.png", "broken.png", "m.png"])),
                    _ => (one(&["o", "u", "v", "p", "b", "m"]), "", ""),
                };
                let Some(n) = by_id(&p, id) else { continue };
                match kind {
                    "move" => {
                        // Sources go to another picture, or behind its `<img>`, where they do not count.
                        let to = by_id(&p, if matches!(id, "p") { "s" } else if id == "b" { "a" } else { ["q", "r"][rng.next(2)] }).unwrap();
                        p.doc.detach(n);
                        match p.doc.node(to).first_child.filter(|_| rng.next(2) == 0) {
                            Some(first) => { p.doc.insert_before(first, n); }
                            None => { p.doc.append(to, n); }
                        }
                    }
                    "add" => {
                        let (what, to) = [("i", "a"), ("circle", "g"), ("source", "q"), ("source", "r")][rng.next(4)];
                        let new = p.doc.create_element(what);
                        if what == "source" {
                            p.doc.set_attr(new, "srcset", "new.png");
                        }
                        let to = by_id(&p, to).unwrap();
                        match p.doc.node(to).first_child {
                            Some(first) => { p.doc.insert_before(first, new); }
                            None => { p.doc.append(to, new); }
                        }
                    }
                    "remove" if id != "m" => {
                        p.doc.detach(n);
                    }
                    "remove" | "text" => {
                        let w = by_id(&p, "w").unwrap();
                        p.doc.set_text_content(w, WORDS[rng.next(WORDS.len())]);
                    }
                    _ => {
                        p.doc.set_attr(n, name, value);
                    }
                }
                log.push(format!("{kind} {id} {name}={value}"));
                // A script measures: laid out, not painted.
                if rng.next(3) == 0 {
                    log.push("measure".into());
                    if p.restyle_changes(&mut fonts) == Update::Relayout {
                        p.layout(&mut fonts);
                    }
                }
            }
            if p.restyle_changes(&mut fonts) == Update::Relayout {
                p.layout(&mut fonts);
            }
            log.push("frame".into());
            fetch_pictures(&mut p, &mut fonts);
            frames += 1;
            let written = p.doc.outer_html(p.doc.find_first("html").unwrap());
            let mut anew = load(&format!("<!doctype html>{written}"));
            if anew.doc.outer_html(anew.doc.find_first("html").unwrap()) != written {
                continue;
            }
            compared += 1;
            let mut anew_fonts = test_fonts();
            anew.restyle();
            anew.layout(&mut anew_fonts);
            fetch_pictures(&mut anew, &mut anew_fonts);
            let (ours, theirs) = (pictures(p.display.as_ref().unwrap()), pictures(anew.display.as_ref().unwrap()));
            assert!(ours == theirs, "seed {seed}\n{}\n{}\n{written}", difference(&ours, &theirs), log.join("\n"));
        }
    }
    println!("{compared} of {frames} frames compared");
    assert!(compared * 2 > frames, "only {compared} of {frames} frames could be compared");
}

/// A box that only took other paint and goes back to the old one when the next layout comes is not taken over as it is.
#[test]
fn paint_that_goes_back_with_a_layout_is_seen() {
    let html = format!("<!doctype html><style>{CSS}</style>{BODY}");
    let mut fonts = test_fonts();
    let mut p = load(&html);
    p.restyle();
    p.layout(&mut fonts);
    p.paint(&fonts);
    let before = pictures(p.display.as_ref().unwrap());
    let mut set = |p: &mut Page, changes: &[(&str, &str, &str)], want: Update| {
        for &(id, name, value) in changes {
            let n = by_id(p, id).unwrap();
            p.doc.set_attr(n, name, value);
        }
        assert_eq!(p.restyle_changes(&mut fonts), want, "{changes:?}");
        if want == Update::Relayout {
            p.layout(&mut fonts);
        }
        p.paint(&fonts);
        pictures(p.display.as_ref().unwrap())
    };
    for class in ["fix c1", "fix c8"] {
        assert_ne!(set(&mut p, &[("n0", "class", class)], Update::Repaint), before);
        set(&mut p, &[("n0", "class", "fix"), ("n20", "class", "card c3")], Update::Relayout);
        assert!(set(&mut p, &[("n20", "class", "card")], Update::Relayout) == before, "{class} stayed");
    }
}

/// Changes the page `html` (whose elements are `n0` to `n{ids}`) with `mutate`, for many seeds.
fn compare(html: &str, ids: usize, mutate: fn(&mut Page, &mut Rng, &mut usize) -> String) {
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let mut failures = Vec::new();
    let (mut frames, mut compared) = (0, 0);
    for seed in 1..=seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut fonts = test_fonts();
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        let mut p = load(html);
        p.restyle();
        p.layout(&mut fonts);
        p.paint(&fonts);
        let (w, h) = (400, 500);
        let mut frame = Frame::new(w, h, 1.0).unwrap();
        let mut scroll = 0.0f32;
        frame.render(p.display.as_ref().unwrap(), scroll, &fonts, &mut glyphs);
        let mut hovered: Option<String> = None;
        let mut log = Vec::new();
        let mut fresh_id = 0;
        for step in 0..25 {
            // What happens between two frames: some changes of scripts, perhaps the mouse, perhaps a scroll.
            for _ in 0..1 + rng.next(3) {
                if rng.next(6) == 0 {
                    let target = (rng.next(4) > 0).then(|| format!("n{}", rng.next(ids)));
                    let node = target.as_deref().and_then(|t| by_id(&p, t));
                    hovered = node.and(target);
                    let update = p.set_hover(node);
                    log.push(format!("{step}: hover {hovered:?} -> {update:?}"));
                    if update == Update::Relayout {
                        p.layout(&mut fonts);
                    }
                    if update != Update::None {
                        repaint(&mut p, &fonts, &mut frame);
                    }
                } else {
                    let did = mutate(&mut p, &mut rng, &mut fresh_id);
                    log.push(format!("{step}: {did}"));
                }
            }
            let update = p.restyle_changes(&mut fonts);
            log.push(format!("{step}: restyle -> {update:?}"));
            if update == Update::Relayout {
                p.layout(&mut fonts);
            }
            if update != Update::None {
                repaint(&mut p, &fonts, &mut frame);
            }
            if rng.next(5) == 0 {
                scroll = rng.next(600) as f32;
            }
            // Now and then two updates come before the next frame is drawn.
            if rng.next(4) == 0 && step < 24 {
                continue;
            }
            frame.render(p.display.as_ref().unwrap(), scroll, &fonts, &mut glyphs);

            let mut anew_fonts = test_fonts();
            let root = p.doc.find_first("html").expect("root");
            frames += 1;
            let written = p.doc.outer_html(root);
            let mut anew = load(&format!("<!doctype html>{written}"));
            // Some trees that moves make cannot be written as HTML (`<li>` in `<li>`).
            if anew.doc.find_first("html").map(|root| anew.doc.outer_html(root)).as_deref() != Some(&*written) {
                continue;
            }
            compared += 1;
            anew.restyle();
            anew.layout(&mut anew_fonts);
            // A removed or hidden element cannot stay under the mouse.
            if let Some(node) = hovered.as_deref().and_then(|t| by_id(&anew, t)) {
                if anew.set_hover(Some(node)) != Update::None {
                    anew.layout(&mut anew_fonts);
                }
            }
            anew.paint(&anew_fonts);
            let (ours, theirs) = (pictures(p.display.as_ref().unwrap()), pictures(anew.display.as_ref().unwrap()));
            let mut wrong = None;
            if ours != theirs {
                wrong = Some(format!("display list differs\n{}", difference(&ours, &theirs)));
            } else {
                let mut full = Frame::new(w, h, 1.0).unwrap();
                full.render(anew.display.as_ref().unwrap(), scroll, &anew_fonts, &mut GlyphCache::new(DEFAULT_GLYPH_BUDGET));
                let rows: Vec<usize> = (0..h as usize)
                    .filter(|&y| frame.rgba()[y * w as usize * 4..][..w as usize * 4] != full.rgba()[y * w as usize * 4..][..w as usize * 4])
                    .collect();
                if let (Some(a), Some(b)) = (rows.first(), rows.last()) {
                    wrong = Some(format!("pixels differ in {} rows ({a}..={b}), scroll {scroll}", rows.len()));
                }
            }
            if let Some(wrong) = wrong {
                let tail = log[log.len().saturating_sub(if std::env::var_os("NEXUS_FUZZ_LOG").is_some() { 1000 } else { 12 })..].join("\n");
                failures.push(format!("seed {seed} step {step}: {wrong}\n{tail}"));
                break;
            }
        }
        if failures.len() >= 4 {
            break;
        }
    }
    println!("{compared} of {frames} frames compared");
    assert!(compared * 2 > frames, "only {compared} of {frames} frames could be compared");
    assert!(failures.is_empty(), "{} failures\n\n{}", failures.len(), failures.join("\n\n"));
}

//! What the layout before found out is kept for the parts of the page that did not change: the result is what laying
//! everything out anew gives. `NEXUS_FUZZ_SEEDS=5000` for a long run.

mod common;

use common::{find, fonts, BASE};
use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin};
use nexus_dom::{parse_html, Document, NodeId};
use nexus_layout::{build_box_tree, build_box_tree_with, layout, layout_from, layout_with, rebuild_box_tree, BoxTree, ImageState, ImageStates, Stale};
use nexus_text::Fonts;

struct Page {
    doc: Document,
    fonts: Fonts,
    shown: Option<BoxTree>,
}

impl Page {
    fn new(html: &str) -> Page {
        Page { doc: parse_html(&format!("{BASE}{html}")), fonts: fonts(), shown: None }
    }

    fn build(&mut self) -> BoxTree {
        let doc = &self.doc;
        let css: String = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("style")).map(|n| doc.text_content(n)).collect();
        let author = parse_stylesheet(&css, Origin::Author);
        let styles = compute_styles(doc, &[ua_stylesheet(), &author], &Device::DESKTOP);
        build_box_tree(doc, &styles, &mut self.fonts)
    }

    /// Lays the page out after a change, with what the layout before knew, and compares it with a layout from
    /// nothing. The number of boxes laid out.
    fn step(&mut self, w: f32) -> Result<usize, String> {
        let mut tree = self.build();
        layout_from(&mut tree, w, 600.0, self.shown.take());
        let mut plain = self.build();
        layout_with(&mut plain, w, 600.0, false);
        let wrong = difference(&tree, &plain);
        let work = tree.layout_work();
        self.shown = Some(tree);
        wrong.map_or(Ok(work), Err)
    }
}

fn difference(a: &BoxTree, b: &BoxTree) -> Option<String> {
    assert_eq!(a.boxes.len(), b.boxes.len());
    for (i, (x, y)) in a.boxes.iter().zip(&b.boxes).enumerate() {
        let (p, q) = (format!("{:?} {:?}", x.geo, x.anchor), format!("{:?} {:?}", y.geo, y.anchor));
        if p != q {
            return Some(format!("box {i} {:?} {:?}\n  kept: {p}\n  anew: {q}", x.source, x.style.reset.display));
        }
    }
    for (i, (x, y)) in a.inlines.iter().zip(&b.inlines).enumerate() {
        let show = |c: &nexus_layout::InlineContent| format!("{:?}\n{:?}\n{} items {:?} {:?}", c.lines, c.frags, c.items.len(), c.runs, c.glyphs);
        if show(x) != show(y) {
            return Some(format!("text block {i} {:?}\n  kept: {}\n  anew: {}", x.text, show(x), show(y)));
        }
    }
    None
}

/// A page whose boxes are made from those before, as the engine does it.
struct Renewed {
    doc: Document,
    fonts: Fonts,
    images: ImageStates,
    shown: Option<BoxTree>,
    /// How many boxes the last step took over, and how many there were.
    taken: (usize, usize),
}

impl Renewed {
    fn new(html: &str) -> Renewed {
        let mut doc = parse_html(&format!("{BASE}{html}"));
        doc.track_changes();
        Renewed { doc, fonts: fonts(), images: ImageStates::new(), shown: None, taken: (0, 0) }
    }

    /// Builds and lays out the page after a change, and compares both with building and laying out from nothing. The
    /// number of boxes laid out.
    fn step(&mut self, w: f32) -> Result<usize, String> {
        let doc = &mut self.doc;
        let mut stale = Stale::default();
        let loose = doc.take_loose();
        match doc.take_changes() {
            Some(changes) => stale.note(doc, &changes, &loose),
            None => stale.everything(),
        }
        let css: String = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("style")).map(|n| doc.text_content(n)).collect();
        let author = parse_stylesheet(&css, Origin::Author);
        let styles = compute_styles(doc, &[ua_stylesheet(), &author], &Device::DESKTOP);
        let mut tree = rebuild_box_tree(doc, &styles, &mut self.fonts, &self.images, self.shown.take(), &stale);
        let mut plain = build_box_tree_with(doc, &styles, &mut self.fonts, &self.images);
        self.taken = (tree.taken_over(), tree.boxes.len());
        layout(&mut tree, w, 600.0);
        layout_with(&mut plain, w, 600.0, false);
        let wrong = unlike(&tree, &plain).or_else(|| difference(&tree, &plain));
        let work = tree.layout_work();
        self.shown = Some(tree);
        wrong.map_or(Ok(work), Err)
    }
}

/// How the boxes of two trees differ, their places aside.
fn unlike(a: &BoxTree, b: &BoxTree) -> Option<String> {
    let boxes = |t: &BoxTree| -> Vec<String> {
        t.boxes.iter().map(|b| format!("{:?}", (b.source, &b.kind, b.level, &b.children, b.marker, b.span, b.item, b.control))).collect()
    };
    let texts = |t: &BoxTree| -> Vec<String> { t.inlines.iter().map(|c| format!("{:?}", (c.carried, &c.text, &c.items, &c.runs, &c.glyphs, c.strut))).collect() };
    let inline = |t: &BoxTree| -> Vec<String> { t.inline_boxes.iter().map(|b| format!("{:?}", (b.source, b.metrics, b.parent, b.is_culled(), &b.style))).collect() };
    for (what, x, y) in [("box", boxes(a), boxes(b)), ("text", texts(a), texts(b)), ("inline box", inline(a), inline(b))] {
        if let Some(i) = (0..x.len().max(y.len())).find(|&i| x.get(i) != y.get(i)) {
            return Some(format!("{what} {i} of {} / {}\n  kept: {:?}\n  anew: {:?}", x.len(), y.len(), x.get(i), y.get(i)));
        }
    }
    let i = a.boxes.iter().zip(&b.boxes).position(|(a, b)| a.style != b.style)?;
    Some(format!("the style of box {i} {:?}", a.boxes[i].source))
}

#[test]
fn a_change_builds_its_surroundings_only() {
    let row = "<div class=row><div class=pic></div><ul><li>one<li>two</ul><p>some <b>words</b></p><table><tr><td>a<td>b</table></div>";
    let mut p = Renewed::new(&format!("<style>.on{{padding:3px}}.row{{display:flex}}</style><div>{}<div><p id=x>text</p></div>{}</div>", row.repeat(20), row.repeat(20)));
    p.step(800.0).unwrap();
    assert_eq!(p.taken.0, 0);
    let x = find(&p.doc, "x");
    let few = |p: &mut Renewed, what: &str| {
        let work = p.step(800.0).unwrap();
        let (taken, all) = p.taken;
        assert!(all > 400 && all - taken < 10 && work < 20, "{what}: {taken} of {all} boxes taken over, {work} laid out");
    };
    p.doc.set_text_content(x, "another text");
    few(&mut p, "text");
    p.doc.set_attr(x, "class", "on");
    few(&mut p, "a style");
    let new = p.doc.create_element("p");
    p.doc.insert_before(x, new);
    few(&mut p, "a new element");
    p.doc.detach(new);
    few(&mut p, "one less");
    p.doc.set_attr(x, "class", "on what");
    few(&mut p, "a class without rules");
    few(&mut p, "nothing");
}

#[test]
fn list_items_keep_their_numbers() {
    let mut p = Renewed::new(
        "<ol id=o><li id=a>a</li><li id=b>b</li><div><li id=c>c<ol><li>x</li><li id=y>y</li></ol></li></div><li id=d>d</li></ol><p id=p>text</p>",
    );
    p.step(400.0).unwrap();
    let [a, b, c, d, y, o] = ["a", "b", "c", "d", "y", "o"].map(|i| find(&p.doc, i));
    p.doc.detach(a);
    p.step(400.0).unwrap();
    p.doc.set_attr(b, "value", "7");
    p.step(400.0).unwrap();
    p.doc.set_attr(o, "start", "3");
    p.doc.remove_attr(b, "value");
    p.step(400.0).unwrap();
    p.doc.insert_before(b, d);
    p.step(400.0).unwrap();
    p.doc.set_attr(o, "reversed", "");
    p.step(400.0).unwrap();
    p.doc.detach(y);
    p.step(400.0).unwrap();
    p.doc.append(o, c);
    p.step(400.0).unwrap();
}

#[test]
fn a_change_outside_the_document_is_seen_when_it_comes_back() {
    let mut p = Renewed::new("<div id=a><p id=x>one</p></div><div id=b></div>");
    p.step(400.0).unwrap();
    let (a, b, x) = (find(&p.doc, "a"), find(&p.doc, "b"), find(&p.doc, "x"));
    p.doc.detach(a);
    p.doc.set_text_content(x, "two");
    p.doc.append(b, a);
    p.step(400.0).unwrap();
}

#[test]
fn a_field_shows_its_new_value() {
    let mut p = Renewed::new("<div><input id=i placeholder=name></div><div><select id=s><option id=o>one</option><option>two</option></select></div><details id=d><summary>s</summary><p>more</p></details>");
    p.step(400.0).unwrap();
    let [i, o, d] = ["i", "o", "d"].map(|i| find(&p.doc, i));
    for value in ["x", "", "yy"] {
        p.doc.set_attr(i, "value", value);
        p.step(400.0).unwrap();
    }
    p.doc.set_text_content(o, "another");
    p.step(400.0).unwrap();
    p.doc.set_attr(d, "open", "");
    p.step(400.0).unwrap();
    p.doc.remove_attr(d, "open");
    p.step(400.0).unwrap();
}

#[test]
fn the_borders_of_a_table_are_shared_anew() {
    let mut p = Renewed::new(
        "<style>table{border-collapse:collapse}td{border:1px solid}.w{border:5px solid red}.s{border-collapse:separate}</style>\
         <div id=o><table id=t><tr><td id=a>a</td><td id=b>b</td></tr><tr id=r><td id=c class=s>c</td><td><p id=p>d</p></td></tr></table></div><p id=q>q</p>",
    );
    p.step(400.0).unwrap();
    let ids = ["a", "b", "c", "p", "q", "t", "r", "o"].map(|i| find(&p.doc, i));
    for (n, class) in [(0, "w"), (3, "w"), (0, ""), (4, "w"), (2, "w"), (5, "s"), (0, "w"), (5, ""), (6, "s"), (7, "w"), (1, "w")] {
        p.doc.set_attr(ids[n], "class", class);
        p.step(400.0).unwrap();
    }
}

#[test]
fn a_change_lays_out_its_surroundings_only() {
    let row = "<div class=row><div class=pic></div><div class=col><p>some words that wrap in here</p><div class=row><b>one</b><i>two</i></div></div></div>";
    let mut p = Page::new(&format!(
        "<style>.row{{display:flex;position:relative}}.pic{{width:50px}}.col{{display:flex;flex-direction:column;flex:1}}</style>\
         <div class=row><div class=col>{}<div><p id=x>text</p></div></div><div class=pic>side</div></div>",
        row.repeat(100)
    ));
    let all = p.step(800.0).unwrap();
    let x = find(&p.doc, "x");
    p.doc.set_text_content(x, "another text");
    let some = p.step(800.0).unwrap();
    assert!(all > 700, "{all} boxes at first");
    assert!(some < 40, "{some} of {all} boxes laid out again");
    // Nothing changed.
    assert!(p.step(800.0).unwrap() < 10);
}

#[test]
fn a_float_reaches_the_blocks_beside_it() {
    let mut p = Page::new("<div id=f style='width:100px;height:30px'></div><div><p>some words that wrap around the float in here and more words</p></div>");
    p.step(300.0).unwrap();
    let f = find(&p.doc, "f");
    p.doc.set_attr(f, "style", "width:100px;height:30px;float:left");
    p.step(300.0).unwrap();
    p.doc.set_attr(f, "style", "width:100px;height:30px");
    p.step(300.0).unwrap();
}

#[test]
fn a_positioned_box_follows_its_containing_block() {
    let mut p = Page::new(
        "<div id=o style='position:relative;width:200px;height:90px'><div style='display:flex'><div><b style='position:absolute;width:50%;top:5px;bottom:5px'>abs</b></div></div></div>",
    );
    p.step(800.0).unwrap();
    let o = find(&p.doc, "o");
    p.doc.set_attr(o, "style", "position:relative;width:200px;height:50px");
    p.step(800.0).unwrap();
    p.doc.set_attr(o, "style", "width:200px;height:50px");
    p.step(800.0).unwrap();
}

#[test]
fn a_positioned_row_does_not_hold_what_is_placed_against_the_page() {
    // The wide box in the row is as wide as the page allows, though the table around it stays as it was.
    let mut p = Page::new(
        "<div style='width:60px;height:20px'><table><tr style='position:relative'><td><p style='position:absolute;left:3px'>some words that need more room than there is on a small page</p></td></tr></table></div>",
    );
    p.step(260.0).unwrap();
    p.step(400.0).unwrap();
}

#[test]
fn the_text_of_a_grid_does_not_depend_on_where_the_grid_is() {
    // 356 / 3 px: measured from another place, the last digit of the width of its lines was another.
    let mut p = Page::new(
        "<ul style='padding-left:40px;text-align:justify'><p style='display:grid;grid-template-columns:1fr 2fr;gap:4px'>some words that wrap in a narrow column</p></ul>",
    );
    for w in [400.0, 260.0, 400.0] {
        p.step(w).unwrap();
    }
}

const CSS: &str = "
div,p,ul,table,span{margin:0}
.flex{display:flex;gap:3px}.col{display:flex;flex-direction:column}.wrap{flex-wrap:wrap}.grid{display:grid;grid-template-columns:1fr 2fr;gap:4px}
.iflex{display:inline-flex}.ib{display:inline-block}.float{float:left;width:35px}.right{float:right}.clear{clear:both}
.rel{position:relative;left:3px;top:2px}.abs{position:absolute;right:4px;top:3px}.fill{position:absolute;top:2px;bottom:3px;left:10%}.fix{position:fixed;top:4px;width:50%}
.stick{position:sticky;top:0}.tr{transform:translate(10%,3px)}.scale{transform:scale(2)}
.m{margin:7px 5px}.neg{margin-top:-6px}.auto{margin:0 auto}.p{padding:4px 2px}.b{border:1px solid #000}
.w{width:90px}.w50{width:50%}.h{height:45px}.h100{height:100%}.minh{min-height:60px}.maxw{max-width:70px}.fitc{width:fit-content}
.f1{flex:1}.none{flex:none}.end{align-self:flex-end}.mid{align-items:center;justify-content:space-between}
.hide{overflow:hidden}.ell{overflow:hidden;white-space:nowrap;text-overflow:ellipsis;width:60px}.clamp{overflow:hidden;display:-webkit-box;-webkit-line-clamp:2}
.cols{column-count:2;column-gap:5px}.bal{text-wrap:balance}.center{text-align:-webkit-center}.just{text-align:justify}.indent{text-indent:8px}
.big{font-size:20px;line-height:1.5}.top{vertical-align:top}.pseudo::before{content:'>'}.pabs::after{content:'';position:absolute;width:5px;height:5px}
.list{display:list-item;margin-left:20px}.gone{display:none}.cont{display:contents}.ar{aspect-ratio:2}.collapse{border-collapse:collapse}.order{order:-1}
.table{display:table}.cell{display:table-cell}.bb{box-sizing:border-box}.red{color:red}
";

const CLASSES: &[&str] = &[
    "flex", "flex", "col", "wrap", "grid", "iflex", "ib", "float", "right", "clear", "rel", "abs", "fill", "fix", "stick", "tr", "scale", "m", "neg", "auto", "p",
    "b", "w", "w50", "h", "h100", "minh", "maxw", "fitc", "f1", "none", "end", "mid", "hide", "ell", "clamp", "cols", "bal", "center", "just", "indent", "big", "top",
    "pseudo", "pabs", "list", "gone", "cont", "ar", "collapse", "order", "table", "cell", "bb", "red",
];

const WORDS: &[&str] = &["", "a", "some words", "a long text that wraps into several lines when there is little room", "averyveryverylongword x", "soft\u{ad}hyphen\u{ad}ation in words", "1 2 3 4 5 6 7 8"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// A new element with a few classes and, down to `depth`, content.
fn grow(doc: &mut Document, rng: &mut Rng, depth: usize) -> NodeId {
    let name = ["div", "div", "div", "div", "span", "span", "p", "ul", "table", "button", "input", "img"][rng.below(12)];
    let el = doc.create_element(name);
    let class: Vec<&str> = (0..rng.below(4)).map(|_| CLASSES[rng.below(CLASSES.len())]).collect();
    doc.set_attr(el, "class", &class.join(" "));
    match name {
        "input" => {}
        "img" => {
            doc.set_attr(el, "width", "20");
            doc.set_attr(el, "height", "15");
        }
        "table" => {
            for _ in 0..1 + rng.below(3) {
                let tr = doc.create_element("tr");
                doc.append(el, tr);
                for _ in 0..1 + rng.below(3) {
                    let td = doc.create_element("td");
                    if rng.below(5) == 0 {
                        doc.set_attr(td, "colspan", "2");
                    }
                    doc.append(tr, td);
                    fill(doc, rng, td, depth);
                }
            }
        }
        _ => fill(doc, rng, el, depth),
    }
    el
}

fn fill(doc: &mut Document, rng: &mut Rng, el: NodeId, depth: usize) {
    if depth == 0 || rng.below(4) == 0 {
        doc.set_text_content(el, WORDS[rng.below(WORDS.len())]);
        return;
    }
    for _ in 0..rng.below(4) {
        let kid = grow(doc, rng, depth - 1);
        doc.append(el, kid);
        if rng.below(3) == 0 {
            // Loose text between the elements.
            let text = doc.create_element("span");
            doc.set_text_content(text, WORDS[rng.below(WORDS.len())]);
            doc.append(el, text);
        }
    }
}

fn mutate(doc: &mut Document, rng: &mut Rng) -> String {
    let body = doc.find_first("body").expect("body");
    let all: Vec<NodeId> = doc.descendants(body).filter(|&n| doc.element(n).is_some()).collect();
    let n = all[rng.below(all.len())];
    let what = format!("<{} class='{}'>", doc.local_name(n).unwrap_or(""), doc.attr(n, "class").unwrap_or(""));
    match rng.below(8) {
        0..=2 => {
            let c = CLASSES[rng.below(CLASSES.len())];
            let mut class: Vec<String> = doc.attr(n, "class").unwrap_or("").split_whitespace().map(str::to_owned).collect();
            let had = class.len();
            class.retain(|x| x != c);
            if class.len() == had {
                class.push(c.into());
            }
            doc.set_attr(n, "class", &class.join(" "));
            format!("{what} toggles {c}")
        }
        3 => {
            let style = format!("width:{}px;height:{}px", 20 + rng.below(200), 5 + rng.below(60));
            doc.set_attr(n, "style", &style);
            format!("{what} gets {style}")
        }
        4 if doc.element_children(n).next().is_none() && !matches!(doc.local_name(n), Some("input" | "img" | "table")) => {
            doc.set_text_content(n, WORDS[rng.below(WORDS.len())]);
            format!("{what} text")
        }
        5 if n != body => {
            doc.detach(n);
            format!("{what} goes")
        }
        6 if n != body => {
            let new = grow(doc, rng, 2);
            doc.insert_before(n, new);
            format!("before {what}")
        }
        _ => {
            let new = grow(doc, rng, 2);
            doc.append(body, new);
            "append".into()
        }
    }
}

#[test]
fn random_changes_give_the_layout_of_a_new_page() {
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let first: u64 = std::env::var("NEXUS_FUZZ_FIRST").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut failures = Vec::new();
    for seed in first..first + seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut p = Page::new(&format!("<!doctype html><style>{CSS}</style><body></body>"));
        let body = p.doc.find_first("body").expect("body");
        for _ in 0..4 {
            let kid = grow(&mut p.doc, &mut rng, 4);
            p.doc.append(body, kid);
        }
        let mut log = Vec::new();
        for step in 0..12 {
            let w = if rng.below(8) == 0 { 260.0 } else { 400.0 };
            if let Err(wrong) = p.step(w) {
                let root = p.doc.find_first("body").expect("body");
                failures.push(format!("seed {seed} step {step} width {w}: {wrong}\n{}\n{}", log.join("\n"), p.doc.outer_html(root)));
                break;
            }
            for _ in 0..1 + rng.below(2) {
                log.push(format!("{step}: {}", mutate(&mut p.doc, &mut rng)));
            }
        }
        if failures.len() >= 3 {
            break;
        }
    }
    assert!(failures.is_empty(), "{} failures\n\n{}", failures.len(), failures.join("\n\n"));
}

/// The boxes of the page before are taken over where nothing changed: whatever a script does, they come out as made anew.
#[test]
fn random_changes_give_the_boxes_of_a_new_page() {
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let first: u64 = std::env::var("NEXUS_FUZZ_FIRST").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut failures = Vec::new();
    for seed in first..first + seeds {
        let mut rng = Rng(seed.wrapping_mul(0xD134_2543_DE82_EF95) | 1);
        let mut p = Renewed::new(&format!("<!doctype html><style>{CSS}</style><body></body>"));
        let body = p.doc.find_first("body").expect("body");
        for _ in 0..4 {
            let kid = grow(&mut p.doc, &mut rng, 4);
            p.doc.append(body, kid);
            let list = p.doc.create_element("ol");
            p.doc.append(body, list);
        }
        let mut log = Vec::new();
        for step in 0..12 {
            if let Err(wrong) = p.step(if rng.below(8) == 0 { 260.0 } else { 400.0 }) {
                failures.push(format!("seed {seed} step {step}: {wrong}\n{}\n{}", log.join("\n"), p.doc.outer_html(body)));
                break;
            }
            for _ in 0..1 + rng.below(3) {
                let all: Vec<NodeId> = p.doc.descendants(body).filter(|&n| n != body && p.doc.element(n).is_some()).collect();
                if rng.below(2) == 0 || all.is_empty() {
                    log.push(format!("{step}: {}", mutate(&mut p.doc, &mut rng)));
                    continue;
                }
                let (n, at) = (all[rng.below(all.len())], all[rng.below(all.len())]);
                let doc = &mut p.doc;
                log.push(format!("{step}: {} {:?} at {} {:?}", doc.local_name(n).unwrap(), doc.attr(n, "class"), doc.local_name(at).unwrap(), doc.attr(at, "class")));
                match rng.below(8) {
                    // Elsewhere, changed on the way or not.
                    0 | 1 if !doc.is_inclusive_descendant(at, n) => {
                        doc.detach(n);
                        if rng.below(2) == 0 {
                            let inside: Vec<NodeId> = doc.descendants(n).filter(|&k| doc.element(k).is_some()).collect();
                            doc.set_attr(inside[rng.below(inside.len())], "class", CLASSES[rng.below(CLASSES.len())]);
                        }
                        if rng.below(2) == 0 { doc.append(at, n) } else { doc.insert_before(at, n) }
                    }
                    2 => {
                        let item = doc.create_element("li");
                        doc.set_text_content(item, WORDS[rng.below(WORDS.len())]);
                        let list = all.iter().copied().filter(|&n| doc.local_name(n) == Some("ol")).nth(rng.below(4)).unwrap_or(at);
                        doc.append(list, item);
                    }
                    3 => {
                        doc.set_attr(n, ["value", "start", "reversed", "colspan", "placeholder", "type"][rng.below(6)], ["3", "2", "9"][rng.below(3)]);
                    }
                    4 => {
                        p.images.insert(n, ImageState::Ready { key: "k".into(), width: 5 + rng.below(3) as u32, height: 7, density: 1.0 });
                    }
                    5 => {
                        p.images.remove(&n);
                    }
                    _ => {
                        let text = doc.create(nexus_dom::NodeData::Text(WORDS[rng.below(WORDS.len())].into()));
                        doc.insert_before(at, text);
                    }
                }
            }
        }
        if failures.len() >= 3 {
            break;
        }
    }
    assert!(failures.is_empty(), "{} failures\n\n{}", failures.len(), failures.join("\n\n"));
}

/// A host whose shadow tree came after it was in the page does not hold up what is beside it.
#[test]
fn a_new_shadow_tree_builds_its_host_only() {
    let mut p = Renewed::new("<body><section><p>a</p><p>b</p><p>c</p></section><ul id=list></ul></body>");
    p.step(400.0).unwrap();
    let list = find(&p.doc, "list");
    let host = p.doc.create_element("div");
    p.doc.append(list, host);
    let root = p.doc.create(nexus_dom::NodeData::Document);
    p.doc.attach_shadow(host, root);
    let inside = p.doc.create_element("b");
    p.doc.set_text_content(inside, "new");
    p.doc.append(root, inside);
    p.step(400.0).unwrap();
    assert!(p.taken.0 >= 4, "{:?}", p.taken);
    // What is taken out of a shadow tree is gone, and its host is another.
    p.doc.detach(inside);
    p.step(400.0).unwrap();
    assert!(p.taken.0 >= 4, "{:?}", p.taken);
}

/// Shadow trees with slots: what the children of a host show as comes out as made anew, wherever they, the slots and
/// the hosts go.
#[test]
fn random_changes_of_shadow_trees_give_the_boxes_of_a_new_page() {
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let first: u64 = std::env::var("NEXUS_FUZZ_FIRST").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let (mut failures, mut taken) = (Vec::new(), 0);
    for seed in first..first + seeds {
        let mut rng = Rng(seed.wrapping_mul(0xA076_1D64_78BD_642F) | 1);
        let mut p = Renewed::new(&format!("<!doctype html><style>{CSS}</style><body></body>"));
        let body = p.doc.find_first("body").expect("body");
        for _ in 0..4 {
            let kid = grow(&mut p.doc, &mut rng, 4);
            p.doc.append(body, kid);
        }
        // Whatever was ever made, in the page or not.
        let mut known: Vec<NodeId> = Vec::new();
        let mut log = Vec::new();
        for step in 0..12 {
            if let Err(wrong) = p.step(400.0) {
                failures.push(format!("seed {seed} step {step}: {wrong}\n{}\n{}", log.join("\n"), p.doc.outer_html(body)));
                break;
            }
            taken += usize::from(p.taken.0 > 0 && p.doc.has_shadows());
            for _ in 0..1 + rng.below(3) {
                let doc = &mut p.doc;
                known.extend(doc.descendants_deep(body).filter(|&n| n != body && doc.element(n).is_some()).collect::<Vec<_>>());
                known.sort_by_key(|n| n.index());
                known.dedup();
                if known.is_empty() {
                    break;
                }
                let (n, at) = (known[rng.below(known.len())], known[rng.below(known.len())]);
                // Inside the shadow tree of `at`, if it has one, or beside its own children.
                let at = doc.shadow_root(at).filter(|_| rng.below(2) == 0).unwrap_or(at);
                let what = rng.below(8);
                log.push(format!("{step}: {what} {n:?} {:?} at {at:?}", doc.local_name(n)));
                match what {
                    0 | 1 if doc.shadow_root(n).is_none() && doc.local_name(n) != Some("slot") => {
                        let root = doc.create(nexus_dom::NodeData::Document);
                        if rng.below(2) == 0 {
                            doc.attach_shadow(n, root);
                        }
                        for _ in 0..1 + rng.below(2) {
                            let slot = doc.create_element("slot");
                            if rng.below(2) == 0 {
                                doc.set_attr(slot, "name", "x");
                            }
                            if rng.below(2) == 0 {
                                let inside = grow(doc, &mut rng, 1);
                                doc.append(slot, inside);
                            }
                            doc.append(root, slot);
                        }
                        let inside = grow(doc, &mut rng, 2);
                        doc.append(root, inside);
                        if doc.shadow_root(n).is_none() {
                            doc.attach_shadow(n, root);
                        }
                    }
                    2 => {
                        let name = if doc.local_name(n) == Some("slot") { "name" } else { "slot" };
                        doc.set_attr(n, name, ["x", ""][rng.below(2)]);
                    }
                    3 => doc.detach(n),
                    4 | 5 if !std::iter::successors(Some(at), |&a| doc.node(a).parent.or_else(|| doc.shadow_host(a))).any(|a| a == n) => {
                        doc.detach(n);
                        if rng.below(2) == 0 || doc.node(at).parent.is_none() { doc.append(at, n) } else { doc.insert_before(at, n) }
                    }
                    6 => {
                        let text = doc.create(nexus_dom::NodeData::Text(WORDS[rng.below(WORDS.len())].into()));
                        doc.append(at, text);
                    }
                    _ => {
                        doc.set_attr(n, "class", CLASSES[rng.below(CLASSES.len())]);
                    }
                }
            }
        }
        if failures.len() >= 3 {
            break;
        }
    }
    assert!(failures.is_empty(), "{} failures\n\n{}", failures.len(), failures.join("\n\n"));
    assert!(taken > 0, "nothing was ever taken over");
}

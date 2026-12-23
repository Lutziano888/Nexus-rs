//! What the layout before found out is kept for the parts of the page that did not change: the result is what laying
//! everything out anew gives. `NEXUS_FUZZ_SEEDS=5000` for a long run.

mod common;

use common::{find, fonts, BASE};
use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin};
use nexus_dom::{parse_html, Document, NodeId};
use nexus_layout::{build_box_tree, layout_from, layout_with, BoxTree};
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

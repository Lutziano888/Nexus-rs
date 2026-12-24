//! Counters: what they say (the expected texts are Edge's), and that restyling a part gives what a full pass gives.

use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

/// `<b>` shows the item number, `<i>` all counters `x`.
const SHOW: &str = "b::before{content:'[' counter(list-item) ']'} i::before{content:'[' counters(x,'.') ']'}";

fn styles(d: &Document, css: &str) -> StyleMap {
    let sheet = parse_stylesheet(&format!("{SHOW}{css}"), Origin::Author);
    compute_styles(d, &[ua_stylesheet(), &sheet], &Device::DESKTOP)
}

/// The generated text of the page.
fn text(d: &Document, m: &StyleMap) -> String {
    fn put(s: Option<&ComputedStyle>, out: &mut String) {
        if let Some(ContentC::Items(parts)) = s.map(|s| &s.reset.content) {
            parts.iter().filter_map(ContentPart::text).for_each(|t| out.push_str(t));
        }
    }
    fn walk(d: &Document, m: &StyleMap, n: NodeId, out: &mut String) {
        if d.element(n).is_some() && m.get(n).is_none_or(|s| s.reset.display == Display::None) {
            return;
        }
        put(m.before(n), out);
        d.children(n).for_each(|c| walk(d, m, c, out));
        put(m.after(n), out);
    }
    let mut out = String::new();
    walk(d, m, d.root(), &mut out);
    out
}

#[track_caller]
fn says(css: &str, html: &str, expected: &str) {
    let d = parse_html(html);
    assert_eq!(text(&d, &styles(&d, css)), expected, "{css} {html}");
}

#[test]
fn a_counter_reaches_the_siblings_after_it() {
    says("h1{counter-reset:x} h2{counter-increment:x}", "<h1></h1><h2><i></i></h2><h2><i></i></h2><i></i>", "[1][2][2]");
    // Not if there is one of the name around both.
    says("", "<div style='counter-reset:x'><div style='counter-reset:x 5'></div><i></i><i></i></div>", "[0][0]");
    says(
        "",
        "<div style='counter-increment:x'><i></i><div style='counter-reset:x 4'><i></i></div><div style='counter-increment:x'><i></i></div></div><i></i>",
        "[1][1.4][2][2]",
    );
    says("", "<div style='counter-set:x 5'><i></i></div><i></i>", "[5][5]");
}

#[test]
fn counters_lists_all_in_scope() {
    says(
        "ol{counter-reset:x} li{counter-increment:x} li::before{content:'[' counters(x,'.') ']'}",
        "<ol><li></li><li><ol><li></li><li></li></ol></li><li></li></ol>",
        "[1][2][2.1][2.2][3]",
    );
}

#[test]
fn pseudo_elements_count() {
    says(
        "u::before{counter-increment:x;content:'-'}",
        "<u></u><i></i><div style='counter-reset:x'><u></u><u></u><i></i></div><i></i>",
        "-[0]--[2][2]",
    );
    says(
        "u::before{counter-reset:x 3;content:''}u::after{content:'<' counter(x) '>'}",
        "<u><i></i></u><i></i><div style='counter-reset:x'><u><i></i></u><i></i></div>",
        "[3]<3>[0][0]<0>[0]",
    );
    // Without a box they do not.
    says("u::before{counter-increment:x 3;content:none}", "<u><i></i></u>", "[0]");
    says("u::before{counter-increment:x 3;content:'';display:none}", "<u><i></i></u>", "[0]");
}

#[test]
fn what_has_no_box_does_not_count() {
    says(
        "",
        "<div style='display:none;counter-reset:x 9'></div><i></i><div style='display:contents;counter-increment:x 3'><i></i></div><i></i>",
        "[0][0][0]",
    );
    // What is in `display: contents` counts for the element around it.
    says("u::after{content:'c';counter-set:x 7}", "<u style='display:contents'><i></i></u><i></i>", "[0]c[7]");
}

#[test]
fn reset_increment_and_set_work_in_that_order() {
    says("", "<div style='counter-increment:x 2;counter-set:x 7;counter-reset:x 1'><i></i></div>", "[7]");
    says("", "<div style='counter-reset:x 1 x 2;counter-increment:x x 3'><i></i></div><div style='counter-reset:x 5'><i></i></div>", "[6][5]");
    says("", "<div style='counter-reset:x 2147483647;counter-increment:x'><i></i></div>", "[2147483647]");
}

#[test]
fn list_items_count_by_themselves() {
    says("", "<ul><li><b></b><li><b></b><li><ul><li><b></b></ul><li><b></b></ul><b></b>", "[1][2][1][4][4]");
    says("", "<ol start=5><li><b></b><li><b></b></ol><ol reversed start=4><li><b></b><li><b></b></ol>", "[5][6][4][3]");
    says("", "<ol><li><b></b><li></ol><ol style='counter-reset:x'><li><b></b><li><b></b></ol>", "[1][1][2]");
    says(
        "",
        "<ol style='counter-reset:list-item 7'><li><b></b><li style='counter-increment:x'><b></b><li style='counter-increment:list-item 3'><b></b>\
         <li style='display:block'><b></b><li style='counter-increment:none'><b></b></ol>",
        "[8][9][12][12][13]",
    );
    says("", "<ol><li><b></b><ol style='display:none'><li></ol><li style='display:none'><li style='visibility:hidden'><li><b></b></ol>", "[1][3]");
}

#[test]
fn the_number_of_an_item_is_the_one_its_marker_has() {
    // HTML §15.3.7: `value` sets the counter, `reversed` starts at the number of items (Edge does neither for `counter()`).
    says("", "<ol><li value=9><b></b><li><b></b></ol><ol reversed><li><b></b><li><b></b></ol>", "[9][10][2][1]");
}

#[test]
fn computed_content_names_the_counter() {
    let d = parse_html("<u></u><s></s><p></p>");
    let m = styles(&d, "u::before{content:counter(x) '. '} s::before{content:counters(x,'-',lower-roman)} p::before{content:counters(x,'.',decimal)}");
    let content = |tag: &str| m.before(d.find_first(tag).unwrap()).unwrap().property("content").unwrap();
    assert_eq!(content("u"), "counter(x) \". \"");
    assert_eq!(content("s"), "counters(x, \"-\", lower-roman)");
    assert_eq!(content("p"), "counters(x, \".\")");
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn of<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.next(from.len())]
    }

    fn tag(&mut self) -> &'static str {
        self.of(&["div", "div", "u", "ul", "ol", "li", "li", "section"])
    }

    fn class(&mut self) -> &'static str {
        self.of(&["", "", "a", "b", "c", "a c", "d", "e", "f"])
    }

    fn style(&mut self) -> String {
        let mut style = String::new();
        for (property, one_in) in [("counter-reset", 4), ("counter-increment", 3), ("counter-set", 8)] {
            if self.next(one_in) == 0 {
                style += property;
                style += ":";
                for _ in 0..1 + self.next(2) {
                    style += &format!(" {} {}", self.of(&["x", "x", "y", "list-item"]), self.next(9) as i32 - 2);
                }
                style += ";";
            }
        }
        style += self.of(&["", "", "", "", "", "display:none", "display:contents", "display:list-item", "color:red"]);
        style
    }

    fn page(&mut self, depth: usize, out: &mut String) {
        let (tag, class, style) = (self.tag(), self.class(), self.style());
        let list = if tag == "ol" { self.of(&["", "", "start=3", "reversed", "start=9 reversed"]) } else { "" };
        *out += &format!("<{tag} class='{class}' style='{style}' {list}><i></i>");
        for _ in 0..if depth > 0 { self.next(4) } else { 0 } {
            self.page(depth - 1, out);
        }
        *out += &format!("</{tag}><b></b>");
    }
}

const RULES: &str = "*{margin:0} .a::before{counter-increment:x;content:'a'} .b::after{counter-reset:y 3;counter-increment:x 2;content:counter(y) counter(x)}
.c::after{counter-set:x 7;content:'c' counter(x)} .d::before{counter-reset:x 5;content:'d'} .d::after{counter-increment:x;content:counters(x,'-')}
.e::before{counter-increment:x 5;content:none} .e::after{counter-reset:y;content:'e';display:none} .f{content:counter(x);counter-increment:y}
.a > .b{counter-increment:x 3} li:first-child{counter-reset:x 2} .c + *{counter-increment:list-item 4}";

/// Random pages with counters, changed again and again: every restyle of a part gives what a full pass gives.
/// `NEXUS_FUZZ_SEEDS=50000` for a long run.
#[test]
fn a_partial_restyle_counts_like_a_full_one() {
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let sheet = parse_stylesheet(&format!("{SHOW}{RULES}"), Origin::Author);
    let (device, ix, scopes) = (Device::DESKTOP, Interaction::default(), Scopes::default());
    let index = RuleIndex::new(&[ua_stylesheet(), &sheet], &device);
    let mut numbered = 0;
    for seed in 1..=seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut html = String::new();
        for _ in 0..1 + rng.next(3) {
            rng.page(3, &mut html);
        }
        let mut d = parse_html(&html);
        let mut m = compute_styles_indexed(&d, &index, &scopes, &device, ix);
        d.track_changes();
        for step in 0..12 {
            let mut log = String::new();
            for _ in 0..1 + rng.next(3) {
                let body = d.find_first("body").unwrap();
                let all: Vec<NodeId> = d.descendants(body).filter(|&n| d.element(n).is_some()).collect();
                let (n, at) = (all[rng.next(all.len())], all[rng.next(all.len())]);
                let inside = d.descendants(n).any(|x| x == at);
                let what = rng.next(8);
                log += &format!(" {what}:{}:{}", n.index(), at.index());
                match what {
                    0 if n != body && all.len() > 5 => d.detach(n),
                    1 if !inside => {
                        d.detach(n);
                        d.append(at, n);
                    }
                    2 if !inside && at != body => {
                        d.detach(n);
                        d.insert_before(at, n);
                    }
                    3 => {
                        let new = d.create_element(rng.tag());
                        d.set_attr(new, "style", &rng.style());
                        d.set_attr(new, "class", rng.class());
                        d.append(at, new);
                    }
                    4 | 5 => {
                        d.set_attr(n, "style", &rng.style());
                    }
                    6 => {
                        d.set_attr(n, "class", rng.class());
                    }
                    _ => {
                        d.set_attr(n, rng.of(&["start", "value", "reversed"]), &rng.next(9).to_string());
                    }
                }
            }
            let loose = d.take_loose();
            let changes = d.take_changes().expect("tracked");
            let dirty = dirty_for_changes(&d, &changes, index.reach());
            let gone = gone_nodes(&d, &changes, loose).expect("no slots");
            m = recompute_changed(&d, &index, &scopes, &device, ix, &m, &dirty, &gone);
            let full = compute_styles_indexed(&d, &index, &Scopes::default(), &device, ix);
            for n in (0..d.len()).map(NodeId::from_index) {
                let same = m.get(n) == full.get(n) && m.before(n) == full.before(n) && m.after(n) == full.after(n);
                assert!(same, "seed {seed} step {step}{log}: node {} <{}>\nnow  {}\nfull {}", n.index(), d.local_name(n).unwrap_or("-"), text(&d, &m), text(&d, &full));
            }
            numbered += usize::from(text(&d, &m).contains(|c: char| c.is_ascii_digit() && c != '0'));
        }
    }
    assert!(numbered as u64 > seeds * 6, "the pages count something: {numbered}");
}

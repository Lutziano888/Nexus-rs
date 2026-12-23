mod common;

use common::{boxes, find, fonts, styled};
use nexus_layout::{build_box_tree, Children, ItemKind};

#[test]
fn blocks_and_text() {
    assert_eq!(
        boxes("<div id=a><p>a  b <b> c</b> d</p><p>e</p></div>", "a"),
        "block div\n  block p \"a b [b]c[/b] d\"\n  block p \"e\""
    );
}

#[test]
fn anonymous_blocks_wrap_inline_runs() {
    assert_eq!(boxes("<div id=a>x<p>y</p>z</div>", "a"), "block div\n  anon \"x\"\n  block p \"y\"\n  anon \"z\"");
}

#[test]
fn whitespace_only_runs_are_dropped() {
    assert_eq!(boxes("<div id=a>\n  <p>y</p>\n  </div>", "a"), "block div\n  block p \"y\"");
    assert_eq!(boxes("<div id=a>   </div>", "a"), "block div");
}

#[test]
fn block_in_inline_splits() {
    assert_eq!(
        boxes("<div id=a><span>x<p>y</p>z</span></div>", "a"),
        "block div\n  anon \"[span]x[/span~]\"\n  block p \"y\"\n  anon \"[~span]z[/span]\""
    );
    // Between two blocks the span has neither its start nor its end: no box for it.
    assert_eq!(
        boxes("<div id=a><span>x <p>y</p> <p>z</p> w</span></div>", "a"),
        "block div\n  anon \"[span]x[/span~]\"\n  block p \"y\"\n  block p \"z\"\n  anon \"[~span]w[/span]\""
    );
}

#[test]
fn display_none_and_contents() {
    assert_eq!(
        boxes(
            "<div id=a><span style=\"display:none\">x</span><section style=\"display:contents\"><p>y</p></section></div>",
            "a"
        ),
        "block div\n  block p \"y\""
    );
}

#[test]
fn br_and_wbr() {
    assert_eq!(boxes("<div id=a>a<br> b<wbr>c</div>", "a"), "block div \"a⏎b\\u{200b}c\"");
}

#[test]
fn preserved_white_space() {
    assert_eq!(boxes("<pre id=a>a\tb  c\nd</pre>", "a"), "block pre \"a       b  c⏎d\"");
    assert_eq!(boxes("<div id=b style=\"white-space:pre-line\">a  b\n c</div>", "b"), "block div \"a b⏎c\"");
}

#[test]
fn mixed_white_space() {
    // CR before LF is dropped, a lone CR is a space.
    assert_eq!(boxes("<pre id=a>a&#13;\nb&#13;c</pre>", "a"), "block pre \"a⏎b c\"");
    // Collapsing works across element boundaries, also into a nowrap span.
    assert_eq!(
        boxes("<div id=b>a <span style=\"white-space:nowrap\"> b </span> c</div>", "b"),
        "block div \"a [span]b [/span]c\""
    );
    // pre-wrap keeps leading and trailing spaces.
    assert_eq!(boxes("<div id=c style=\"white-space:pre-wrap\">  a  </div>", "c"), "block div \"  a  \"");
    // A space after <br> starts a line and goes; the one before stays for line layout.
    assert_eq!(boxes("<div id=d>a <br> b</div>", "d"), "block div \"a ⏎b\"");
    // Tabs in pre count columns from the last line break.
    assert_eq!(boxes("<pre id=e>ab\n\tc</pre>", "e"), "block pre \"ab⏎        c\"");
    // Trailing collapsible space at the end goes, also inside an element.
    assert_eq!(boxes("<p id=f>a <b> </b></p>", "f"), "block p \"a[b][/b]\"");
}

#[test]
fn floats_and_out_of_flow_do_not_break_collapsing() {
    assert_eq!(
        boxes("<div id=a>x <span style=\"float:left\">f</span> y</div>", "a"),
        "block div \"x <span>y\"\n  float span \"f\""
    );
    assert_eq!(
        boxes("<div id=b>x <b style=\"position:absolute\">o</b> y</div>", "b"),
        "block div \"x <oof b>y\"\n  oof b \"o\""
    );
    assert_eq!(boxes("<div id=c>x <b style=\"position:absolute\">o</b></div>", "c"), "block div \"x<oof b>\"\n  oof b \"o\"");
}

#[test]
fn text_transform() {
    assert_eq!(
        boxes(
            "<p id=a style=\"text-transform:uppercase\">abc <span style=\"text-transform:capitalize\">hello world</span></p>",
            "a"
        ),
        "block p \"ABC [span]Hello World[/span]\""
    );
    assert_eq!(boxes("<p id=b style=\"text-transform:lowercase\">ÄBC</p>", "b"), "block p \"äbc\"");
}

#[test]
fn pseudo_elements() {
    assert_eq!(
        boxes("<style>#a::before{content:\"<\"}#a::after{content:\">\";display:block}</style><div id=a>x</div>", "a"),
        "block div\n  anon \"[div::before]<[/div::before]x\"\n  block div::after \">\""
    );
}

#[test]
fn list_markers() {
    assert_eq!(
        boxes("<ol id=a start=3><li>x</li><li value=7>y</li><li>z</li></ol>", "a"),
        "block ol\n  block li marker=\"3. \" \"x\"\n  block li marker=\"7. \" \"y\"\n  block li marker=\"8. \" \"z\""
    );
    assert_eq!(
        boxes("<ol id=a reversed><li>x</li><li>y</li><li>z</li></ol>", "a"),
        "block ol\n  block li marker=\"3. \" \"x\"\n  block li marker=\"2. \" \"y\"\n  block li marker=\"1. \" \"z\""
    );
    assert_eq!(boxes("<ol id=a type=i start=4><li>x</li></ol>", "a"), "block ol\n  block li marker=\"iv. \" \"x\"");
    assert_eq!(
        boxes("<ol id=a style=\"list-style-type:upper-alpha\" start=28><li>x</li></ol>", "a"),
        "block ol\n  block li marker=\"AB. \" \"x\""
    );
    assert_eq!(
        boxes("<ul id=a style=\"list-style-position:inside\"><li>x</li></ul>", "a"),
        "block ul\n  block li \"• x\""
    );
    assert_eq!(boxes("<ul id=a style=\"list-style-type:none\"><li>x</li></ul>", "a"), "block ul\n  block li \"x\"");
    assert_eq!(
        boxes("<ul id=a><li>x<ul><li>y</li></ul></li></ul>", "a"),
        "block ul\n  block li marker=\"• \"\n    anon \"x\"\n    block ul\n      block li marker=\"◦ \" \"y\""
    );
    // Roman numerals stop at 3999; alphabetic ones start at 1.
    assert_eq!(boxes("<ol id=a type=I start=4000><li>x</li></ol>", "a"), "block ol\n  block li marker=\"4000. \" \"x\"");
    assert_eq!(boxes("<ol id=a type=a start=0><li>x</li></ol>", "a"), "block ol\n  block li marker=\"0. \" \"x\"");
}

#[test]
fn replaced_and_atomic() {
    assert_eq!(
        boxes("<div id=a>x<img><span style=\"display:inline-block\">y</span><svg></svg></div>", "a"),
        "block div \"x<img><span><svg>\"\n  atomic replaced img\n  atomic span \"y\"\n  atomic replaced svg"
    );
    // Children of replaced elements are not boxes; a select shows its chosen option as text.
    assert_eq!(
        boxes("<div id=b><select><option>o</option></select></div>", "b"),
        "block div \"<select>\"\n  atomic replaced select \"o\""
    );
}

#[test]
fn floats_and_out_of_flow() {
    assert_eq!(
        boxes("<div id=a>x<div style=\"float:left\">f</div><div style=\"position:absolute\">o</div>y</div>", "a"),
        "block div \"x<div><oof div>y\"\n  float div \"f\"\n  oof div \"o\""
    );
    assert_eq!(
        boxes("<div id=b><div style=\"float:left\">a</div> <div style=\"float:left\">b</div></div>", "b"),
        "block div \"<div><div>\"\n  float div \"a\"\n  float div \"b\""
    );
    // Out-of-flow directly in a block without inline content is a block child.
    assert_eq!(
        boxes("<div id=c><div style=\"position:absolute\">o</div><p>y</p></div>", "c"),
        "block div\n  oof div \"o\"\n  block p \"y\""
    );
}

#[test]
fn tables_flex_grid_are_blocks() {
    assert_eq!(
        boxes("<table id=a><tr><td>x</td></tr></table>", "a"),
        "block table\n  block tbody\n    block tr\n      block td \"x\""
    );
    assert_eq!(
        boxes("<div id=b><span style=\"display:inline-flex\">x</span></div>", "b"),
        "block div \"<span>\"\n  atomic span\n    anon \"x\""
    );
    assert_eq!(
        boxes("<table id=c><colgroup><col></colgroup><tr><td>x</td></tr></table>", "c"),
        "block table\n  block tbody\n    block tr\n      block td \"x\""
    );
}

#[test]
fn deep_nesting_is_capped() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let (doc, styles) = styled(&format!("{}x{}", "<div>".repeat(5000), "</div>".repeat(5000)));
            let tree = build_box_tree(&doc, &styles, &mut fonts());
            let outer = doc.find_first("div").expect("outer div");
            let dump = tree.dump_boxes(&doc, outer);
            assert!(dump.lines().count() <= 512, "{} lines", dump.lines().count());
            assert!(dump.contains("\"x\""));

            let (doc, styles) = styled(&format!("<div id=a>{}x{}</div>", "<span>".repeat(5000), "</span>".repeat(5000)));
            let tree = build_box_tree(&doc, &styles, &mut fonts());
            let dump = tree.dump_boxes(&doc, find(&doc, "a"));
            assert_eq!(dump.lines().count(), 1);
            // html, body and the div are three levels; inline boxes fill the rest.
            assert_eq!(dump.matches("[span]").count(), 509);
            assert!(dump.contains('x'));

            // A block that deep is no box of its own either: the spans are not split.
            let (doc, styles) = styled(&format!("<div id=b>{}<p>y</p></div>", "<span>".repeat(600)));
            let tree = build_box_tree(&doc, &styles, &mut fonts());
            let dump = tree.dump_boxes(&doc, find(&doc, "b"));
            assert_eq!(dump.lines().count(), 1, "{dump}");
            assert!(dump.contains('y'));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn text_items_are_shaped_with_metrics() {
    let (doc, styles) = styled("<div id=a>ab <span style=\"font-size:20px\">c</span></div>");
    let tree = build_box_tree(&doc, &styles, &mut fonts());
    let div = tree.get(tree.box_of(find(&doc, "a")).unwrap());
    let Children::Inline(i) = div.children else { panic!("inline content expected") };
    let ifc = &tree.inlines[i as usize];
    assert_eq!((ifc.strut.ascent, ifc.strut.descent, ifc.strut.line_height, ifc.strut.font_size), (8.0, 2.0, 10.0, 10.0));
    let ItemKind::Text { runs, metrics, .. } = &ifc.items[0].kind else { panic!("text first") };
    assert_eq!(metrics.font_size, 10.0);
    let glyphs: f32 = ifc.runs[runs.start as usize..runs.end as usize]
        .iter()
        .flat_map(|r| &ifc.glyphs[r.glyphs.start as usize..r.glyphs.end as usize])
        .map(|g| g.advance)
        .sum();
    assert_eq!(glyphs, 30.0, "\"ab \" is three 10 px glyphs");
    let ItemKind::Open(b) = ifc.items[1].kind else { panic!("span opens") };
    let metrics = tree.inline_boxes[b as usize].metrics;
    assert_eq!((metrics.ascent, metrics.line_height), (16.0, 20.0));
}

#[test]
fn line_metrics_are_clamped() {
    let (doc, styles) = styled(
        "<div id=a style=\"font-size:1e38px;line-height:1e30\">x</div><div id=b style=\"font-size:0\">y</div>",
    );
    let tree = build_box_tree(&doc, &styles, &mut fonts());
    for (id, size) in [("a", 10_000.0), ("b", 0.0)] {
        let Children::Inline(i) = tree.get(tree.box_of(find(&doc, id)).unwrap()).children else { panic!() };
        let strut = tree.inlines[i as usize].strut;
        assert_eq!(strut.font_size, size);
        assert!(strut.line_height.is_finite() && strut.line_height <= 33_554_428.0, "{strut:?}");
    }
}

#[test]
fn closed_details_shows_only_its_summary() {
    let l = common::lay(
        "<style>.x{display:flex}</style><details id=d><summary id=s>Sum</summary><div id=c class=x>hidden</div>text</details>",
    );
    let rects = l.tree.element_rects();
    assert!(rects.contains_key(&common::el(&l, "s")));
    assert!(!rects.contains_key(&common::el(&l, "c")));
    let lines = common::line_texts(&l, "s").join("|") + &common::line_texts(&l, "d").join("|");
    assert!(lines.contains("Sum") && !lines.contains("hidden") && !lines.contains("text"), "{lines}");
}

#[test]
fn closed_details_hides_positioned_children() {
    let l = common::lay(
        "<details><summary>a</summary><div id=p style=\"position:absolute;display:block;right:0\">m</div></details>",
    );
    assert!(!l.tree.element_rects().contains_key(&common::el(&l, "p")));
}

#[test]
fn closed_details_shows_only_the_first_summary() {
    let l = common::lay("<details><summary id=s1>a</summary><summary id=s2>b</summary></details>");
    let rects = l.tree.element_rects();
    assert!(rects.contains_key(&common::el(&l, "s1")));
    assert!(!rects.contains_key(&common::el(&l, "s2")));
}

#[test]
fn open_details_shows_everything() {
    let l = common::lay("<details open><summary id=s>a</summary><div id=c>b</div></details>");
    let rects = l.tree.element_rects();
    assert!(rects.contains_key(&common::el(&l, "s")));
    assert!(rects.contains_key(&common::el(&l, "c")));
}

fn item_kinds(html: &str, id: &str) -> Vec<&'static str> {
    let (doc, map) = styled(html);
    let tree = build_box_tree(&doc, &map, &mut fonts());
    let b = tree.box_of(find(&doc, id)).expect("box");
    let Children::Inline(i) = &tree.get(b).children else { return Vec::new() };
    tree.inlines[*i as usize]
        .items
        .iter()
        .filter_map(|item| match item.kind {
            ItemKind::Float(_) => Some("float"),
            ItemKind::Atomic(_) => Some("atomic"),
            _ => None,
        })
        .collect()
}

#[test]
fn float_in_text_is_a_float_item() {
    assert_eq!(
        item_kinds("<p id=a>a<span style=\"float:left\">b</span>c<img width=3 height=3></p>", "a"),
        ["float", "atomic"]
    );
}

#[test]
fn float_between_blocks_sits_in_an_anonymous_anchor_block() {
    assert_eq!(
        boxes("<div id=a><p>x</p><div style=\"float:right\">f</div><p>y</p></div>", "a"),
        "block div\n  block p \"x\"\n  anon \"<div>\"\n    float div \"f\"\n  block p \"y\""
    );
}

#[test]
fn float_is_blockified() {
    assert_eq!(boxes("<div id=a><span style=\"float:left\">f</span></div>", "a"), "block div \"<span>\"\n  float span \"f\"");
}

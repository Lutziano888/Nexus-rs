mod common;

use common::*;

/// The dump lines of `BASE` + `html`.
fn lines(html: &str) -> Vec<String> {
    list(html).lines().map(str::to_owned).collect()
}

/// Index of the line equal to `line`.
fn at(lines: &[String], line: &str) -> usize {
    lines.iter().position(|l| l == line).unwrap_or_else(|| panic!("no {line:?} in {lines:#?}"))
}

/// Index of the first line containing `needle`.
fn pos(lines: &[String], needle: &str) -> usize {
    lines.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle:?} in {lines:#?}"))
}

fn has_line(lines: &[String], line: &str) -> bool {
    lines.iter().any(|l| l == line)
}

/// The lines starting with `prefix`.
fn starting<'a>(lines: &'a [String], prefix: &str) -> Vec<&'a String> {
    lines.iter().filter(|l| l.starts_with(prefix)).collect()
}

#[test]
fn text_items() {
    let d = lines("<div>abc</div>");
    assert!(has_line(&d, "text 0,8 Test-Regular 10 #000000ff [66@0 67@10 68@20]"), "{d:#?}");
    let d = lines("<div style=\"color:#f00\">a b</div>");
    assert!(has_line(&d, "text 0,8 Test-Regular 10 #ff0000ff [66@0 1@10 67@20]"), "{d:#?}");
    let d = lines("<div><b>a</b></div>");
    assert!(has_line(&d, "text 0,8 Test-Bold 10 #000000ff [66@0]"), "{d:#?}");
}

#[test]
fn fallback_runs_split_items() {
    let d = lines("<div>a\u{416}b</div>");
    let texts = starting(&d, "text ");
    let want = [
        "text 0,8 Test-Regular 10 #000000ff [66@0]",
        "text 10,8 Fallback-Regular 10 #000000ff [24@0]",
        "text 15,8 Test-Regular 10 #000000ff [67@0]",
    ];
    assert_eq!(texts, want, "{d:#?}");
}

#[test]
fn rtl_runs_in_visual_order() {
    let d = lines("<div>\u{5D0}\u{5D1}</div>");
    assert_eq!(starting(&d, "text "), ["text 0,8 Fallback-Regular 10 #000000ff [259@0 258@5]"], "{d:#?}");
}

#[test]
fn justified_spaces() {
    let d = lines("<div style=\"width:100px;text-align:justify\">aa bb cc dd ee</div>");
    let first = starting(&d, "text ")[0];
    let want = "text 0,8 Test-Regular 10 #000000ff [66@0 66@10 1@20 67@40 67@50 1@60 68@80 68@90";
    assert!(first.starts_with(want), "{d:#?}");
}

#[test]
fn aligned_and_atomic_text() {
    let d = lines("<div style=\"width:100px;text-align:center\">ab</div>");
    assert!(starting(&d, "text ")[0].starts_with("text 40,8 "), "{d:#?}");
    let d = lines("<div>a<span style=\"display:inline-block\">b</span></div>");
    assert!(has_line(&d, "text 10,8 Test-Regular 10 #000000ff [67@0]"), "{d:#?}");
}

#[test]
fn block_backgrounds_under_text() {
    let d = lines(
        "<div style=\"height:10px\">a</div><div style=\"margin-top:-10px;height:10px;background:#f00\"></div>",
    );
    let text = "text 0,8 Test-Regular 10 #000000ff [66@0]";
    assert!(at(&d, "rect 0,0 800x10 #ff0000ff") < at(&d, text), "{d:#?}");
    let d = lines(
        "<div style=\"position:relative;height:10px;background:#f00\"></div><div style=\"margin-top:-10px\">a</div>",
    );
    assert!(at(&d, text) < at(&d, "rect 0,0 800x10 #ff0000ff"), "{d:#?}");
}

#[test]
fn decorations_and_order() {
    let d = lines("<div style=\"text-decoration:underline\">ab</div>");
    let text = "text 0,8 Test-Regular 10 #000000ff [66@0 67@10]";
    assert!(at(&d, "underline 0,8 20 asc=8 fs=10 #000000ff") < at(&d, text), "{d:#?}");
    let d = lines("<div style=\"text-decoration:line-through\">ab</div>");
    assert!(at(&d, text) < at(&d, "line-through 0,8 20 asc=8 fs=10 #000000ff"), "{d:#?}");
    let d = lines("<div style=\"text-decoration:overline\">ab</div>");
    assert!(at(&d, "overline 0,8 20 asc=8 fs=10 #000000ff") < at(&d, text), "{d:#?}");
}

#[test]
fn decoration_style_thickness_and_offset() {
    let d = lines("<div style=\"text-decoration:underline;text-decoration-style:dotted;text-decoration-thickness:3px;text-underline-offset:2px\">ab</div>");
    assert!(has_line(&d, "underline 0,8 20 asc=8 fs=10 #000000ff style=dotted t=3 o=2"), "{d:#?}");
    // Defaults keep the old line format.
    let d = lines("<div style=\"text-decoration:underline\">ab</div>");
    assert!(has_line(&d, "underline 0,8 20 asc=8 fs=10 #000000ff"), "{d:#?}");
}

#[test]
fn text_decoration_color_sets_the_line_color() {
    let d = lines("<div style=\"text-decoration:underline;text-decoration-color:#00f\">ab</div>");
    assert!(has_line(&d, "underline 0,8 20 asc=8 fs=10 #0000ffff"), "{d:#?}");
    // `currentcolor` and the default follow the text color.
    let d = lines("<div style=\"text-decoration:underline;color:#f00\">ab</div>");
    assert!(has_line(&d, "underline 0,8 20 asc=8 fs=10 #ff0000ff"), "{d:#?}");
}

#[test]
fn decorations_propagate_with_their_color() {
    let d = lines("<div style=\"text-decoration:underline;color:#f00\">a<span style=\"color:#00f\">b</span></div>");
    let under = starting(&d, "underline");
    assert_eq!(under.len(), 2, "{d:#?}");
    assert!(under.iter().all(|l| l.ends_with(" #ff0000ff")), "{d:#?}");
    assert!(has_line(&d, "text 10,8 Test-Regular 10 #0000ffff [67@0]"), "{d:#?}");

    let d = lines("<u style=\"color:#f00\">a<s style=\"color:#00f\">b</s></u>");
    let text_b = at(&d, "text 10,8 Test-Regular 10 #0000ffff [67@0]");
    assert!(at(&d, "underline 10,8 10 asc=8 fs=10 #ff0000ff") < text_b, "{d:#?}");
    assert!(text_b < at(&d, "line-through 10,8 10 asc=8 fs=10 #0000ffff"), "{d:#?}");
    assert!(has_line(&d, "underline 0,8 10 asc=8 fs=10 #ff0000ff"), "{d:#?}");
    assert_eq!(starting(&d, "line-through").len(), 1, "{d:#?}");

    let d = lines("<div style=\"text-decoration:underline\"><p style=\"margin:0\">a</p></div>");
    assert_eq!(starting(&d, "underline"), ["underline 0,8 10 asc=8 fs=10 #000000ff"], "{d:#?}");
    // The same line in the same color from a block and an inline box: once.
    let d = lines("<div style=\"text-decoration:underline\"><u>a</u></div>");
    assert_eq!(starting(&d, "underline"), ["underline 0,8 10 asc=8 fs=10 #000000ff"], "{d:#?}");
}

#[test]
fn many_decoration_colors_are_capped() {
    // 300 nested underlines, each in a color of its own: at most 16 lines per fragment.
    let open: String = (0..300).map(|i| format!("<span style=\"text-decoration:underline;color:#{i:06x}\">")).collect();
    let d = lines(&format!("<div>{open}x{}</div>", "</span>".repeat(300)));
    assert_eq!(starting(&d, "underline").len(), 16, "{d:#?}");
    assert!(d.iter().any(|l| l.starts_with("text 0,8 ")), "{d:#?}");
}

#[test]
fn decorations_reach_positioned_and_translucent_blocks() {
    // In-flow blocks painted later (positioned or with opacity < 1) keep their ancestors' decorations;
    // absolutely positioned boxes do not get them.
    let d = lines(
        "<div style=\"text-decoration:underline\">\
         <div style=\"position:relative\">a</div>\
         <div style=\"position:relative;z-index:1\">b</div>\
         <div style=\"opacity:.5\">c</div>\
         <div style=\"position:relative\"><div style=\"position:relative\">d</div></div>\
         <div style=\"position:absolute;top:100px;left:0\">e</div></div>",
    );
    let under = starting(&d, "underline");
    // `z-index: 1` (b, at y = 18) is painted after the boxes with `auto`.
    let want = [
        "underline 0,8 10 asc=8 fs=10 #000000ff",
        "underline 0,28 10 asc=8 fs=10 #000000ff",
        "underline 0,38 10 asc=8 fs=10 #000000ff",
        "underline 0,18 10 asc=8 fs=10 #000000ff",
    ];
    assert_eq!(under, want, "{d:#?}");
    assert!(pos(&d, "[70@0]") > 0, "{d:#?}");
}

#[test]
fn decorations_skip_atomics_floats_and_markers() {
    let d = lines("<div style=\"text-decoration:underline\">a<span style=\"display:inline-block\">b</span></div>");
    assert_eq!(starting(&d, "underline").len(), 1, "{d:#?}");
    let d = lines("<div style=\"text-decoration:underline\"><span style=\"float:left\">a</span>b</div>");
    assert_eq!(starting(&d, "underline").len(), 1, "{d:#?}");
    let d = lines("<ul style=\"margin:0;padding-left:40px;text-decoration:underline\"><li>x</li></ul>");
    let marker = at(&d, "text 20,8 Test-Regular 10 #000000ff [192@0 1@10]");
    assert_eq!(starting(&d, "underline"), ["underline 40,8 10 asc=8 fs=10 #000000ff"], "{d:#?}");
    assert!(marker < at(&d, "text 40,8 Test-Regular 10 #000000ff [89@0]"), "{d:#?}");
}

#[test]
fn decorations_reach_blocks_inside_inline_boxes() {
    // A block inside a decorated inline box splits it; the box's lines, in its color, reach the block's text.
    // Not a block after the inline box ends.
    let d = lines(
        "<div><span style=\"text-decoration:underline;color:#f00\">a<p style=\"margin:0;color:#00f\">b</p>c</span>\
         <p style=\"margin:0\">d</p></div>",
    );
    let want = [
        "underline 0,8 10 asc=8 fs=10 #ff0000ff",
        "underline 0,18 10 asc=8 fs=10 #ff0000ff",
        "underline 0,28 10 asc=8 fs=10 #ff0000ff",
    ];
    assert_eq!(starting(&d, "underline"), want, "{d:#?}");
    assert!(has_line(&d, "text 0,18 Test-Regular 10 #0000ffff [67@0]"), "{d:#?}");
    assert!(has_line(&d, "text 0,38 Test-Regular 10 #000000ff [69@0]"), "{d:#?}");
}

#[test]
fn link_around_a_heading_underlines_it() {
    // Links are underlined (UA `:link`), so a heading in one is too: in the link's color, at the heading's size.
    let d = lines("<a href=x>t</a>");
    assert_eq!(starting(&d, "underline"), ["underline 0,8 10 asc=8 fs=10 #0000eeff"], "{d:#?}");
    let d = lines("<a href=x><h3>T</h3></a>");
    let under = starting(&d, "underline");
    assert_eq!(under.len(), 1, "{d:#?}");
    assert!(under[0].contains(" fs=11.7") && under[0].ends_with(" #0000eeff"), "{d:#?}");
}

#[test]
fn nested_inline_decorations_reach_blocks_outermost_first() {
    // Two decorated inline boxes around a block and the block's own line: outermost first, each in the color of
    // the element that declares it. The second block follows the first with nothing in between (no inline
    // content there) and gets the same lines; so does the paragraph in the div.
    let d = lines(
        "<u style=\"color:#f00\">a<s style=\"color:#00f\">\
         <div><p style=\"margin:0;text-decoration:overline;color:#080\">b</p></div><p style=\"margin:0\">c</p>\
         </s></u>",
    );
    let text_b = at(&d, "text 0,18 Test-Regular 10 #008800ff [67@0]");
    let under_b = at(&d, "underline 0,18 10 asc=8 fs=10 #ff0000ff");
    let over_b = at(&d, "overline 0,18 10 asc=8 fs=10 #008800ff");
    assert!(under_b < over_b && over_b < text_b, "{d:#?}");
    assert!(text_b < at(&d, "line-through 0,18 10 asc=8 fs=10 #0000ffff"), "{d:#?}");
    let text_c = at(&d, "text 0,28 Test-Regular 10 #0000ffff [68@0]");
    assert!(at(&d, "underline 0,28 10 asc=8 fs=10 #ff0000ff") < text_c, "{d:#?}");
    assert!(text_c < at(&d, "line-through 0,28 10 asc=8 fs=10 #0000ffff"), "{d:#?}");
    assert_eq!(starting(&d, "underline").len(), 3, "{d:#?}");
    assert_eq!(starting(&d, "line-through").len(), 2, "{d:#?}");
    assert_eq!(starting(&d, "overline").len(), 1, "{d:#?}");
}

#[test]
fn block_in_inline_decorations_skip_atomics_and_floats() {
    // The block's own text gets the inline box's underline, an inline-block and a float in it do not.
    let d = lines(
        "<span style=\"text-decoration:underline\">a<p style=\"margin:0\">b<span style=\"display:inline-block\">c\
         </span><span style=\"float:right\">d</span></p></span>",
    );
    let want = ["underline 0,8 10 asc=8 fs=10 #000000ff", "underline 0,18 10 asc=8 fs=10 #000000ff"];
    assert_eq!(starting(&d, "underline"), want, "{d:#?}");
    assert!(has_line(&d, "text 10,18 Test-Regular 10 #000000ff [68@0]"), "{d:#?}");
    assert!(pos(&d, " [69@0]") > 0, "{d:#?}");
}

#[test]
fn block_in_inline_decorations_reach_positioned_and_translucent_blocks() {
    // Painted later, but in flow: they keep the inline box's line. An absolutely positioned box does not get it.
    let d = lines(
        "<span style=\"text-decoration:underline\">a<p style=\"margin:0;position:relative\">b</p>\
         <p style=\"margin:0;opacity:.5\">c</p><div style=\"position:absolute;top:100px\">e</div></span>",
    );
    let want = [
        "underline 0,8 10 asc=8 fs=10 #000000ff",
        "underline 0,18 10 asc=8 fs=10 #000000ff",
        "underline 0,28 10 asc=8 fs=10 #000000ff",
    ];
    assert_eq!(starting(&d, "underline"), want, "{d:#?}");
    assert!(pos(&d, "[70@0]") > 0, "{d:#?}");
}

#[test]
fn hidden_and_transparent_text() {
    let d = lines("<div style=\"visibility:hidden\">a</div>");
    assert!(starting(&d, "text ").is_empty(), "{d:#?}");
    let d = lines("<div style=\"visibility:hidden;text-decoration:underline\">a</div>");
    assert!(starting(&d, "underline").is_empty(), "{d:#?}");
    let d = lines("<span style=\"opacity:.5\">a</span>");
    assert!(has_line(&d, "text 0,8 Test-Regular 10 #00000080 [66@0]"), "{d:#?}");
    let d = lines("<div style=\"font-size:0\">a</div>");
    assert!(starting(&d, "text ").is_empty(), "{d:#?}");
}

#[test]
fn opacity_of_an_inline_box_reaches_blocks_inside_it() {
    // Chrome fades all three lines of a split inline box. The block is painted as a group with the inline box's
    // opacity, at the end of its stacking context like other translucent blocks (in Chrome the inline box is a
    // stacking context painted after the flow content too; only the order against a and c may differ where they
    // overlap). a and c keep the alpha in their color.
    let d = lines("<span style=\"opacity:.5\">a<p style=\"margin:0\">b</p>c</span>");
    let (push, b, pop) = (at(&d, "push 0.5"), at(&d, "text 0,18 Test-Regular 10 #000000ff [67@0]"), at(&d, "pop"));
    assert!(push < b && b < pop, "{d:#?}");
    assert!(has_line(&d, "text 0,8 Test-Regular 10 #00000080 [66@0]"), "{d:#?}");
    assert!(has_line(&d, "text 0,28 Test-Regular 10 #00000080 [68@0]"), "{d:#?}");
}

#[test]
fn opacity_of_nested_inline_boxes_and_the_block_multiply() {
    let d = lines("<span style=\"opacity:.5\"><span style=\"opacity:.5\">a<p style=\"margin:0\">b</p></span></span>");
    assert!(at(&d, "push 0.25") < at(&d, "text 0,18 Test-Regular 10 #000000ff [67@0]"), "{d:#?}");
    let d = lines("<span style=\"opacity:.5\">a<p style=\"margin:0;opacity:.5\">b</p></span>");
    assert!(at(&d, "push 0.25") < at(&d, "text 0,18 Test-Regular 10 #000000ff [67@0]"), "{d:#?}");
    assert_eq!(starting(&d, "push").len(), 1, "{d:#?}");
}

#[test]
fn zero_opacity_of_an_inline_box_hides_blocks_inside_it() {
    let d = lines("<span style=\"opacity:0\">a<p style=\"margin:0\">b</p></span>");
    assert!(!d.iter().any(|l| l.ends_with(" [67@0]")), "{d:#?}");
}

#[test]
fn opacity_of_an_inline_box_ends_with_it() {
    let d = lines("<span style=\"opacity:.5\">a</span><p style=\"margin:0\">b</p>");
    assert!(starting(&d, "push").is_empty(), "{d:#?}");
    assert!(has_line(&d, "text 0,18 Test-Regular 10 #000000ff [67@0]"), "{d:#?}");
}

#[test]
fn deep_decorations_on_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let span = "<span style=\"text-decoration:underline\">";
            let d = lines(&format!("<div>{}x{}</div>", span.repeat(5000), "</span>".repeat(5000)));
            // All the same line in the same color: one entry.
            assert_eq!(starting(&d, "underline").len(), 1, "{d:#?}");
            assert!(has_line(&d, "text 0,8 Test-Regular 10 #000000ff [89@0]"), "{d:#?}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn extent_ends_at_the_last_line_box() {
    // Not at the padded bounds of the text (they reach a font size below the glyphs).
    let (l, _) = build("<div style=\"height:0\">a</div>", 800.0, 600.0);
    assert_eq!(l.extent.height, 10.0);
    let (l, _) = build("<div style=\"height:0;line-height:30px\">a</div>", 800.0, 600.0);
    assert_eq!(l.extent.height, 30.0);
    let (l, _) = build("<div>a</div><div>b</div>", 800.0, 600.0);
    assert_eq!(l.extent.height, 20.0);
}

#[test]
fn painted_text_pixels() {
    const BLUE_PX: [u8; 4] = [0, 0, 255, 255];
    let p = paint("<div style=\"background:#00f;color:#fff\">ab</div>", 40, 20, 1.0);
    assert_eq!([px(&p, 0, 0), px(&p, 1, 1), px(&p, 9, 4), px(&p, 11, 1)], [BLUE_PX, WHITE_PX, BLUE_PX, WHITE_PX]);
    assert_eq!(px(&p, 5, 9), BLUE_PX);
    let p = paint("<div style=\"background:#00f;color:#fff;text-decoration:underline\">ab</div>", 40, 20, 1.0);
    assert_eq!(px(&p, 5, 9), WHITE_PX);
}

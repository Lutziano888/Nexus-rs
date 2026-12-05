mod common;

use common::{fonts, lay, line_boxes, line_texts, rect, styled};
use nexus_layout::{build_box_tree, layout};

#[test]
fn single_line_height_is_font_line_height() {
    let l = lay("<div id=a>xyz</div><div><span id=s>xyz</span></div>");
    assert_eq!(rect(&l, "a").3, 10.0);
    assert_eq!(line_texts(&l, "a"), ["xyz"]);
    assert_eq!(rect(&l, "s"), (0.0, 10.0, 30.0, 10.0));
}

#[test]
fn greedy_wrapping() {
    let l = lay("<div id=a style=\"width:50px\">aaa bbb ccc ddd</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbb", "ccc", "ddd"]);
    assert_eq!(rect(&l, "a").3, 40.0);
    let l = lay("<div id=a style=\"width:75px\">aaa bbb ccc ddd</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa bbb", "ccc ddd"]);
}

#[test]
fn long_word_overflows() {
    let l = lay("<div id=a style=\"width:50px\">aaaaaaaaaa b</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaaaaaaa", "b"]);
    assert_eq!(line_boxes(&l, "a")[0].width, 100.0);
}

#[test]
fn nowrap_prevents_breaks() {
    let l = lay("<div id=a style=\"width:50px;white-space:nowrap\">aaa bbb ccc</div>");
    assert_eq!(line_texts(&l, "a").len(), 1);
    let l = lay("<div id=a style=\"width:50px\">aaa <span style=\"white-space:nowrap\">bbb ccc</span> ddd</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbb ccc", "ddd"]);
}

#[test]
fn pre_pre_wrap_pre_line() {
    let l = lay("<pre id=a style=\"font-size:10px\">a\nb\n\nc</pre>");
    assert_eq!(line_texts(&l, "a").len(), 4);
    assert_eq!(rect(&l, "a").3, 40.0);
    let l = lay("<div id=a style=\"white-space:pre-wrap;width:50px\">aaa   bbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbb"]);
    let l = lay("<div id=a style=\"white-space:pre-line\">a  b\n c</div>");
    assert_eq!(line_texts(&l, "a"), ["a b", "c"]);
}

#[test]
fn br_lines() {
    let l = lay("<div id=a>a<br><br>b</div><div id=b><br></div><div id=c>a<br> b</div><div id=d>a<br></div>");
    assert_eq!(line_texts(&l, "a").len(), 3);
    assert_eq!(rect(&l, "a").3, 30.0);
    assert_eq!(rect(&l, "b").3, 10.0);
    assert_eq!(line_texts(&l, "c")[1], "b");
    assert_eq!(rect(&l, "d").3, 10.0, "no empty line after a final <br>");
}

#[test]
fn text_align() {
    let l = lay("<div style=\"width:100px;text-align:center\"><span id=s>ab</span></div>");
    assert_eq!(rect(&l, "s").0, 40.0);
    let l = lay("<div style=\"width:100px;text-align:right\"><span id=s>ab</span></div>");
    assert_eq!(rect(&l, "s").0, 80.0);
    let l = lay("<div id=a style=\"width:20px;text-align:center\">aaaa</div>");
    assert_eq!(line_boxes(&l, "a")[0].x, 0.0);
    let l = lay("<div id=a style=\"width:100px;text-align:justify\">aa bb <span id=s>cc</span> dd ee</div>");
    assert_eq!(rect(&l, "s").0, 80.0);
    assert_eq!(line_boxes(&l, "a")[1].x, 0.0);
    let l = lay("<div style=\"width:30px;text-align:center\"><span id=s>a</span></div>");
    assert_eq!(rect(&l, "s").0, 10.0);
    let l = lay("<div style=\"width:25px;text-align:center\"><span id=s>a</span></div>");
    assert_eq!(rect(&l, "s").0, 7.5, "centring offsets are floored to 1/64 px");
}

#[test]
fn text_indent() {
    let l = lay("<div id=a style=\"width:100px;text-indent:20px\">aaa bbb ccc</div>");
    let lines = line_boxes(&l, "a");
    assert_eq!((lines[0].x, lines[1].x), (20.0, 0.0));
    assert_eq!(line_texts(&l, "a"), ["aaa bbb", "ccc"]);
    // Only the first formatted line of the element: not an anonymous block after a block.
    let l = lay("<div style=\"text-indent:20px\">a<p style=\"margin:0\">b</p><span id=s>c</span></div>");
    assert_eq!(rect(&l, "s").0, 0.0);
}

#[test]
fn line_height_and_half_leading() {
    for (lh, h, y) in [("20px", 20.0, 5.0), ("1.5", 15.0, 2.0), ("0", 0.0, -5.0)] {
        let l = lay(&format!("<div id=a style=\"line-height:{lh}\"><span id=s>x</span></div>"));
        assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (h, y), "line-height {lh}");
    }
}

#[test]
fn mixed_font_sizes() {
    let l = lay("<div id=a>x<span style=\"font-size:20px\">y</span></div>");
    assert_eq!(rect(&l, "a").3, 20.0);
}

#[test]
fn vertical_align_sub_super() {
    let l = lay("<div id=a>x<span id=s style=\"vertical-align:super\">2</span></div>");
    assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (14.328125, 0.0));
    let l = lay("<div id=a>x<span id=s style=\"vertical-align:sub\">2</span></div>");
    assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (13.0, 3.0));
}

#[test]
fn vertical_align_top_text_top_length() {
    for va in ["top", "text-top"] {
        let l = lay(&format!("<div id=a>x<span id=s style=\"font-size:20px;vertical-align:{va}\">y</span></div>"));
        assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (20.0, 0.0), "{va}");
    }
    let l = lay("<div id=a>x<span id=s style=\"vertical-align:5px\">y</span></div>");
    assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (15.0, 0.0));
    let l = lay("<div id=a>x<span id=s style=\"font-size:20px;vertical-align:bottom\">y</span></div>");
    assert_eq!((rect(&l, "a").3, rect(&l, "s").1), (20.0, 0.0));
}

#[test]
fn empty_inlines_make_no_line() {
    let l = lay("<div id=a><span></span></div><div id=b> </div><div id=c><span style=\"padding:0 5px\"></span></div>");
    assert_eq!(rect(&l, "a").3, 0.0);
    assert_eq!(rect(&l, "b").3, 0.0);
    assert_eq!(rect(&l, "c").3, 10.0);
}

#[test]
fn inline_box_edges_take_space() {
    let l = lay("<div id=a>a<span id=s style=\"padding:0 5px;border-left:2px solid;margin-left:3px\">b</span>c</div>");
    assert_eq!(rect(&l, "s"), (13.0, 0.0, 22.0, 10.0));
    assert_eq!(line_boxes(&l, "a")[0].width, 45.0);
    // Vertical padding and borders do not change the line, only the box.
    let l = lay("<div id=a><span id=s style=\"padding:4px 0;border:1px solid\">b</span></div>");
    assert_eq!(rect(&l, "a").3, 10.0);
    assert_eq!(rect(&l, "s"), (0.0, -5.0, 12.0, 20.0));
}

#[test]
fn inline_box_across_lines() {
    let l = lay("<div id=a style=\"width:50px\">aa <span id=s style=\"padding:0 5px\">bb cc</span></div>");
    assert_eq!(line_texts(&l, "a"), ["aa", "bb", "cc"], "the left padding does not fit after aa");
    let l = lay("<div id=a style=\"width:60px\">aa <span id=s style=\"padding:0 5px\">bb cc</span></div>");
    assert_eq!(line_texts(&l, "a"), ["aa bb", "cc"]);
    // On line 0 from 30 to 55 (the space at the end is removed), on line 1 from 0 to 25.
    assert_eq!(rect(&l, "s"), (0.0, 0.0, 55.0, 20.0));
}

#[test]
fn huge_unbreakable_text_is_linear() {
    let text = format!("{} {}", "a".repeat(100_000), "b ".repeat(20_000));
    let l = lay(&format!("<div id=a style=\"width:100px\">{text}</div>"));
    let lines = line_boxes(&l, "a");
    assert_eq!(lines.len(), 4001);
    assert_eq!(lines[0].width, 1_000_000.0);
}

#[test]
fn extreme_spacing_and_sizes_progress() {
    let finite = |l: &common::Laid| {
        l.tree.element_rects().values().all(|r| [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite()))
    };
    let l = lay("<div id=a style=\"width:50px;letter-spacing:-1000px\">aaa bbb</div>");
    assert!(!line_texts(&l, "a").is_empty());
    assert!(finite(&l));
    let l = lay("<div id=a style=\"font-size:0\">abc</div>");
    assert_eq!(rect(&l, "a").3, 0.0);
    let l = lay("<div id=a style=\"line-height:1e30px\">abc</div>");
    assert!(finite(&l));
    let l = lay("<div id=a style=\"font-size:1e38px\">abc <span id=s>d</span></div>");
    assert!(finite(&l));
    let l = common::lay_w("<div id=a>abc def</div>", 0.0);
    assert_eq!(line_texts(&l, "a"), ["abc", "def"]);
}

#[test]
fn deep_inline_nesting_on_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let (doc, styles) = styled(&format!("<div>{}x{}</div>", "<span>".repeat(5000), "</span>".repeat(5000)));
            let mut tree = build_box_tree(&doc, &styles, &mut fonts());
            layout(&mut tree, 800.0, 600.0);
            let outer = tree.element_rects()[&doc.find_first("span").expect("outer span")];
            assert_eq!((outer.x, outer.y, outer.width, outer.height), (0.0, 0.0, 10.0, 10.0));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn mixed_white_space_modes() {
    let l = lay("<div id=a style=\"width:60px\">aa <span style=\"white-space:pre\">b   b</span> cc</div>");
    assert_eq!(line_texts(&l, "a"), ["aa", "b   b", "cc"]);
    let l = lay("<pre id=a style=\"font-size:10px\">a&#13;&#10;b</pre>");
    assert_eq!(line_texts(&l, "a").len(), 2);
    assert_eq!(line_texts(&l, "a")[0], "a");
    let l = lay("<div id=a style=\"white-space:pre-wrap;width:200px\">a\tb</div>");
    assert_eq!(line_texts(&l, "a")[0], "a       b");
    let l = lay("<div id=a>a <br> b</div>");
    assert_eq!(line_texts(&l, "a"), ["a", "b"]);
}

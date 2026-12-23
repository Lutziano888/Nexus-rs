mod common;

use common::{el, fonts, lay, line_boxes, line_texts, rect, styled, Laid};
use nexus_layout::{build_box_tree, layout, FragKind, Source};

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
fn tab_size_sets_the_tab_stop() {
    let l = lay("<div id=a style=\"white-space:pre\">a\tb</div>");
    // 8 per default: 'a', 7 spaces, 'b' = 9 chars at 10 px.
    assert_eq!(line_boxes(&l, "a")[0].width, 90.0);
    let l = lay("<div id=a style=\"white-space:pre;tab-size:4\">a\tb</div>");
    assert_eq!(line_boxes(&l, "a")[0].width, 50.0);
    let l = lay("<div id=a style=\"white-space:pre;tab-size:0\">a\tb</div>");
    assert_eq!(line_boxes(&l, "a")[0].width, 20.0);
}

#[test]
fn word_break_break_all_breaks_inside_a_word() {
    let l = lay("<div id=a style=\"width:50px;word-break:break-all\">aaaaaaaaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaa", "aaaaa"]);
    // Without it the word overflows on one line.
    let l = lay("<div id=a style=\"width:50px\">aaaaaaaaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaaaaaaa"]);
    // Spaces keep their own break; `keep-all` behaves like normal here.
    let l = lay("<div id=a style=\"width:50px;word-break:break-all\">aaaa aaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaa", "aaaa"]);
    let l = lay("<div id=a style=\"width:50px;word-break:keep-all\">aaaaaaaaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaaaaaaa"]);
}

#[test]
fn overflow_wrap_break_word_only_breaks_words_that_do_not_fit() {
    let l = lay("<div id=a style=\"width:50px;overflow-wrap:break-word\">aaa bbbbbbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbbbb", "bb"]);
    // Without it the long word overflows on its own line.
    let l = lay("<div id=a style=\"width:50px\">aaa bbbbbbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbbbbbb"]);
    // A word that fits on the next line moves there whole.
    let l = lay("<div id=a style=\"width:50px;overflow-wrap:break-word\">aaa bbbbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbbbb"]);
    // `anywhere` breaks at once, as `word-break: break-all` does.
    let l = lay("<div id=a style=\"width:50px;overflow-wrap:anywhere\">aaaaaaaaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaa", "aaaaa"]);
    // ...but a word that fits on the next line moves there whole (GitHub sidebar text).
    let l = lay("<div id=a style=\"width:50px;overflow-wrap:anywhere\">aaa bbbbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa", "bbbbb"]);
}

#[test]
fn line_clamp_keeps_n_lines() {
    let l = lay("<div id=a style=\"width:50px;line-clamp:2\">aaaaaaaaaa bbb ccc</div>");
    assert_eq!(line_boxes(&l, "a").len(), 2);
    assert_eq!(rect(&l, "a").3, 20.0);
    // Without it the block keeps all three lines.
    let l = lay("<div id=a style=\"width:50px\">aaaaaaaaaa bbb ccc</div>");
    assert_eq!(line_boxes(&l, "a").len(), 3);
    // `-webkit-line-clamp` is the same property.
    let l = lay("<div id=a style=\"width:50px;-webkit-line-clamp:1\">aaaaaaaaaa bbb</div>");
    assert_eq!(line_boxes(&l, "a").len(), 1);
    assert_eq!(rect(&l, "a").3, 10.0);
}

#[test]
fn text_wrap_balance_evens_the_lines() {
    let greedy = lay("<div id=a style=\"width:120px\">aaa bbb ccc ddd eeeeeeeeeeee</div>");
    assert_eq!(line_boxes(&greedy, "a")[0].width, 110.0);
    let l = lay("<div id=a style=\"width:120px;text-wrap:balance\">aaa bbb ccc ddd eeeeeeeeeeee</div>");
    // Same three lines, but the first line is no longer the widest that fits.
    assert_eq!(line_boxes(&l, "a").len(), 3);
    assert!(line_boxes(&l, "a")[0].width < 100.0);
    // A single line stays as it is.
    let l = lay("<div id=a style=\"width:120px;text-wrap:balance\">aaa bbb</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa bbb"]);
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

#[test]
fn inline_box_rects_across_many_lines() {
    // Each span s continues through at least one whole line. Its rectangle is the union of
    // its parts on all lines, each as high as its own font.
    let l = lay("<div id=a style=\"width:50px;text-align:justify;text-indent:10px\">aa <span id=s>bb cc dd ee gg hh</span> ff</div>");
    assert_eq!(rect(&l, "s"), (0.0, 10.0, 50.0, 30.0));
    let l = lay("<div id=a style=\"width:30px\">x<sup>a <span id=s>bb cc dd</span></sup></div>");
    assert_eq!(rect(&l, "s"), (0.0, 13.328125, 16.671875, 35.65625));
    let l = lay("<div id=a style=\"width:40px\"><span id=o style=\"padding:0 2px\">a <span id=s>bb cc dd</span></span></div>");
    assert_eq!((rect(&l, "o"), rect(&l, "s")), ((0.0, 0.0, 22.0, 40.0), (0.0, 10.0, 20.0, 30.0)));
    let l = lay("<div id=a style=\"width:30px\">x<span id=o style=\"vertical-align:top;font-size:20px\">a <span id=s>bb cc</span></span></div>");
    assert_eq!((rect(&l, "o"), rect(&l, "s")), ((0.0, 0.0, 40.0, 60.0), (0.0, 20.0, 40.0, 40.0)));
    let l = lay("<div id=a style=\"width:30px\"><span id=s style=\"font-size:5px\">aa <span id=o style=\"font-size:20px\">b c d</span></span></div>");
    assert_eq!((rect(&l, "s"), rect(&l, "o")), ((0.0, 4.0, 20.0, 63.0), (0.0, 10.0, 20.0, 60.0)));
}

#[test]
fn inline_box_continues_after_block() {
    let l = lay("<div id=a style=\"width:30px\"><span id=s>aa<p>x</p>bb cc dd</span></div>");
    assert_eq!(rect(&l, "s"), (0.0, 0.0, 20.0, 70.0));
    // The span's `nowrap` still holds after the block: no break between the inline-blocks.
    let ib = "<span style=\"display:inline-block;width:10px;height:10px\"></span>";
    let l = lay(&format!("<div id=a style=\"width:15px\"><span style=\"white-space:nowrap\">x<p>y</p>{ib}{ib}</span></div>"));
    assert_eq!(rect(&l, "a").3, 52.0);
}

/// Items and fragments of all inline content of `html` after layout.
fn inline_parts(html: &str) -> usize {
    let l = lay(html);
    l.tree.inlines.iter().map(|i| i.items.len() + i.frags.len()).sum()
}

#[test]
fn inline_content_grows_linearly() {
    let pages: [fn(usize) -> String; 3] = [
        // n nested spans, each with a block: every span continues after every later block.
        |n| format!("<div>{}</div>", "<span><p>x</p>".repeat(n)),
        |n| format!("<div>{}</div>", "<span>t<p>x</p>".repeat(n)),
        // n nested spans around n lines.
        |n| format!("<div style=\"width:0\">{}{}</div>", "<span>".repeat(n), "a ".repeat(n)),
    ];
    for page in pages {
        let (n, two_n) = (inline_parts(&page(150)), inline_parts(&page(300)));
        assert!(two_n * 10 <= n * 22, "{n} parts for 150, {two_n} for 300: {}", page(1));
    }
}

/// (start, end) of the fragments of `#id`'s inline box, in order.
fn box_edges(l: &Laid, id: &str) -> Vec<(bool, bool)> {
    let n = el(l, id);
    let mut out = Vec::new();
    for f in l.tree.inlines.iter().flat_map(|i| &i.frags) {
        if let FragKind::Box { ib, start, end } = f.kind
            && l.tree.inline_boxes[ib as usize].source == Source::Element(n)
        {
            out.push((start, end));
        }
    }
    out
}

#[test]
fn box_fragments_know_their_edges() {
    let l = lay("<div style=\"width:60px\"><span id=s style=\"border:2px solid\">bbb ccc</span></div>");
    assert_eq!(box_edges(&l, "s"), [(true, false), (false, true)]);
    let l = lay("<div><span id=t>ab</span></div>");
    assert_eq!(box_edges(&l, "t"), [(true, true)]);
    // A culled box has no fragment on the line it continues through; it gets one where it ends.
    let l = lay("<div style=\"width:30px\"><span id=u>aa bb cc</span></div>");
    assert_eq!(box_edges(&l, "u"), [(true, false), (false, true)]);
    // Across a block: it ends before the block without its end edge and goes on after it.
    let l = lay("<div><span id=v style=\"border:1px solid\">aa<p>x</p>bb</span></div>");
    assert_eq!(box_edges(&l, "v"), [(true, false), (false, true)]);
}

fn frags_of(l: &Laid, id: &str) -> Vec<nexus_layout::Fragment> {
    let b = l.tree.box_of(el(l, id)).expect("box");
    let nexus_layout::Children::Inline(i) = l.tree.get(b).children else { panic!("inline content") };
    l.tree.inlines[i as usize].frags.clone()
}

#[test]
fn text_overflow_ellipsis_cuts_the_line() {
    let l = lay(
        "<div id=p style=\"width:100px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap\">aaaa bbbb cccc dddd</div>",
    );
    let n = el(&l, "p");
    let lines = l.tree.lines(n);
    assert_eq!(lines.len(), 1);
    // 9 characters (90 px) and the "…" (10 px in the test font's fallback face) fill the 100 px.
    assert_eq!(lines[0].width, 100.0);
    let frags = frags_of(&l, "p");
    let last = frags.last().expect("fragments");
    assert_eq!(last.x, 90.0);
    assert!(frags.len() >= 2);
}

#[test]
fn text_overflow_ellipsis_keeps_the_text_of_inline_boxes() {
    let l = lay(
        "<div id=p style=\"width:100px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap\">\
         <a href=#>aaaa bbbb cccc dddd</a></div>",
    );
    let frags = frags_of(&l, "p");
    let texts: Vec<usize> = frags
        .iter()
        .filter_map(|f| match &f.kind {
            FragKind::Text { glyphs, .. } => Some(glyphs.len()),
            _ => None,
        })
        .collect();
    // 9 characters of the link and the "…".
    assert_eq!(texts, [9, 1]);
    assert_eq!(frags.last().expect("fragments").x, 90.0);
}

#[test]
fn text_overflow_ellipsis_spares_a_box_as_wide_as_its_text() {
    // Fractional advances: line widths are rounded up to 1/64 px, the shrink-to-fit width is not.
    for content in ["aaa", "<span>aaa</span><span>aaa</span><span>aaa</span>"] {
        let l = lay(&format!(
            "<div><div id=p style=\"display:inline-block;overflow:hidden;text-overflow:ellipsis;\
             white-space:nowrap;font-size:10.1px\">{content}</div></div>"
        ));
        let texts = frags_of(&l, "p").iter().filter(|f| matches!(f.kind, FragKind::Text { .. })).count();
        assert_eq!(texts, content.matches("aaa").count(), "no ellipsis for {content}");
    }
}

#[test]
fn text_overflow_leaves_short_text_and_other_boxes_alone() {
    let l = lay(
        "<div id=p style=\"width:100px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap\">aaaa</div>\
         <div id=q style=\"width:100px;overflow:hidden;white-space:nowrap\">aaaa bbbb cccc dddd</div>\
         <div id=r style=\"width:100px;text-overflow:ellipsis;white-space:nowrap\">aaaa bbbb cccc dddd</div>",
    );
    assert_eq!(l.tree.lines(el(&l, "p"))[0].width, 40.0);
    assert_eq!(l.tree.lines(el(&l, "q"))[0].width, 190.0);
    // `overflow: visible` does not cut.
    assert_eq!(l.tree.lines(el(&l, "r"))[0].width, 190.0);
}

#[test]
fn columns_split_block_children() {
    let l = lay(
        "<div id=a style=\"width:210px;column-count:2;column-gap:10px\"><div id=p1>a</div><div id=p2>b</div><div id=p3>c</div></div>",
    );
    // 20 px target: two children in column one, the last one in column two.
    assert_eq!(rect(&l, "p1"), (0.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "p2"), (0.0, 10.0, 100.0, 10.0));
    assert_eq!(rect(&l, "p3"), (110.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "a").3, 20.0);
}

#[test]
fn columns_split_a_paragraph_between_lines() {
    let l = lay("<div id=a style=\"width:100px;column-count:2;column-gap:0\"><div id=p>aaa bbb ccc ddd</div></div>");
    let lines: Vec<_> = line_boxes(&l, "p").iter().map(|l| (l.x, l.y)).collect();
    assert_eq!(lines, [(0.0, 0.0), (0.0, 10.0), (50.0, 0.0), (50.0, 10.0)]);
    assert_eq!(rect(&l, "a").3, 20.0);
}

#[test]
fn columns_split_inline_lines() {
    let l = lay("<div id=a style=\"width:100px;column-count:2;column-gap:0\">aaa bbb ccc</div>");
    let lines: Vec<_> = line_boxes(&l, "a").iter().map(|l| (l.x, l.y)).collect();
    // The first column is filled first, as in a browser.
    assert_eq!(lines, [(0.0, 0.0), (0.0, 10.0), (50.0, 0.0)]);
    assert_eq!(rect(&l, "a").3, 20.0);
}

#[test]
fn columns_balance_blocks_with_bottom_margins() {
    let p = |id: &str| format!("<div id={id} style=\"margin-bottom:16px\">a<br>b<br>c<br>d</div>");
    let l = lay(&format!("<div id=a style=\"width:300px;column-count:3;column-gap:0\">{}{}{}</div>", p("p1"), p("p2"), p("p3")));
    assert_eq!(rect(&l, "p1"), (0.0, 0.0, 100.0, 40.0));
    assert_eq!(rect(&l, "p2"), (100.0, 0.0, 100.0, 40.0));
    assert_eq!(rect(&l, "p3"), (200.0, 0.0, 100.0, 40.0));
    assert_eq!(rect(&l, "a").3, 56.0);
}

#[test]
fn columns_balance_direct_text_like_a_browser() {
    let text = ["aaaa"; 10].join(" ");
    let l = lay(&format!("<div id=a style=\"width:150px;column-count:3;column-gap:0\">{text}</div>"));
    let per_column: Vec<usize> =
        [0.0, 50.0, 100.0].iter().map(|&x| line_boxes(&l, "a").iter().filter(|l| l.x == x).count()).collect();
    assert_eq!(per_column, [4, 4, 2]);
    assert_eq!(rect(&l, "a").3, 40.0);
}

#[test]
fn column_margins_collapse_and_end_at_the_break() {
    let p = |id: &str| format!("<div id={id} style=\"margin:10px 0\">a<br>b</div>");
    let l = lay(&format!(
        "<div id=a style=\"width:200px;column-count:2;column-gap:0\">{}{}{}{}</div>",
        p("p1"),
        p("p2"),
        p("p3"),
        p("p4")
    ));
    // Between siblings the margins collapse; at the start of the second column the margin is dropped.
    assert_eq!(rect(&l, "p1"), (0.0, 10.0, 100.0, 20.0));
    assert_eq!(rect(&l, "p2"), (0.0, 40.0, 100.0, 20.0));
    assert_eq!(rect(&l, "p3"), (100.0, 0.0, 100.0, 20.0));
    assert_eq!(rect(&l, "p4"), (100.0, 30.0, 100.0, 20.0));
    assert_eq!(rect(&l, "a").3, 65.0);
}

#[test]
fn column_children_keep_the_margins_of_their_own_children() {
    let w = |id: &str| format!("<div id={id}><div style=\"margin:10px 0\">a</div></div>");
    let l = lay(&format!("<div id=a style=\"width:200px;column-count:2;column-gap:0\">{}{}</div>", w("w1"), w("w2")));
    assert_eq!(rect(&l, "w1"), (0.0, 10.0, 100.0, 10.0));
    assert_eq!(rect(&l, "w2"), (100.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "a").3, 25.0);
}

#[test]
fn columns_split_a_paragraph_between_blocks_with_margins() {
    let l = lay(
        "<div id=a style=\"width:200px;column-count:2;column-gap:0\"><div style=\"margin:10px 0\">a<br>b<br>c</div>\
         <div id=p style=\"margin:10px 0\">a<br>b<br>c</div><div id=q style=\"margin:10px 0\">a<br>b</div></div>",
    );
    let lines: Vec<_> = line_boxes(&l, "p").iter().map(|l| (l.x, l.y)).collect();
    assert_eq!(lines.iter().map(|l| l.0).collect::<Vec<_>>(), [0.0, 100.0, 100.0]);
    assert_eq!(rect(&l, "q"), (100.0, 30.0, 100.0, 20.0));
    assert_eq!(rect(&l, "a").3, 60.0);
}

#[test]
fn column_width_selects_the_count() {
    let l = lay(
        "<div id=a style=\"width:320px;column-width:100px;column-gap:10px\"><div id=q1>a</div><div id=q2>b</div><div id=q3>c</div><div id=q4>d</div><div id=q5>e</div><div id=q6>f</div></div>",
    );
    assert_eq!(rect(&l, "q1"), (0.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "q2"), (0.0, 10.0, 100.0, 10.0));
    assert_eq!(rect(&l, "q3"), (110.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "q4"), (110.0, 10.0, 100.0, 10.0));
    assert_eq!(rect(&l, "q5"), (220.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "q6"), (220.0, 10.0, 100.0, 10.0));
}

#[test]
fn hyphens_manual_breaks_at_a_soft_hyphen_with_a_hyphen() {
    let l = lay("<div id=a style=\"width:60px;hyphens:manual\">Silben\u{ad}trennung</div>");
    assert_eq!(line_texts(&l, "a"), ["Silben\u{ad}", "trennung"]);
    // 6 characters and the hyphen at 10 px each.
    assert_eq!(line_boxes(&l, "a")[0].width, 70.0);
}

#[test]
fn hyphens_none_ignores_soft_hyphens() {
    let l = lay("<div id=a style=\"width:60px;hyphens:none\">Silben\u{ad}trennung</div>");
    assert_eq!(line_texts(&l, "a"), ["Silben\u{ad}trennung"]);
    assert_eq!(line_boxes(&l, "a")[0].width, 140.0);
}

#[test]
fn text_wrap_nowrap_prevents_breaks() {
    let l = lay("<div id=a style=\"width:50px;text-wrap:nowrap\">aaa bbb ccc</div>");
    assert_eq!(line_texts(&l, "a"), ["aaa bbb ccc"]);
    assert_eq!(line_boxes(&l, "a")[0].width, 110.0);
}

#[test]
fn word_wrap_alias_breaks_a_long_word() {
    let l = lay("<div id=a style=\"width:50px;word-wrap:break-word\">aaaaaaaaaa</div>");
    assert_eq!(line_texts(&l, "a"), ["aaaaa", "aaaaa"]);
}

#[test]
fn text_overflow_ellipsis_survives_a_second_layout() {
    let (doc, styles) = common::styled(
        "<div id=p style=\"width:100px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap\">aaaa bbbb cccc dddd</div>",
    );
    let mut tree = nexus_layout::build_box_tree(&doc, &styles, &mut common::fonts());
    nexus_layout::layout(&mut tree, 800.0, 600.0);
    nexus_layout::layout(&mut tree, 800.0, 600.0);
    let n = common::find(&doc, "p");
    assert_eq!(tree.lines(n)[0].width, 100.0);
    nexus_layout::layout(&mut tree, 300.0, 600.0);
    assert_eq!(tree.lines(n)[0].width, 100.0);
}

#[test]
fn nowrap_keeps_a_long_word_whole() {
    // CSS Text 3 §5.5: `overflow-wrap` breaks only where `white-space` allows wrapping (GitHub's commit messages).
    for wrap in ["overflow-wrap:break-word", "overflow-wrap:anywhere", "word-break:break-word"] {
        let l = lay(&format!("<div id=a style=\"width:50px;white-space:nowrap;{wrap}\">aaa bbbbbbb</div>"));
        assert_eq!(line_texts(&l, "a"), ["aaa bbbbbbb"], "{wrap}");
        let l = lay(&format!("<div id=a style=\"width:50px;white-space:pre;{wrap}\">aaaaaaaaaa</div>"));
        assert_eq!(line_texts(&l, "a"), ["aaaaaaaaaa"], "{wrap}");
        let l = lay(&format!("<div id=a style=\"width:50px;{wrap}\"><b style=\"white-space:nowrap\">aa</b> bbbbbbb</div>"));
        assert_eq!(line_texts(&l, "a"), ["aa", "bbbbb", "bb"], "{wrap}");
    }
}

#[test]
fn only_anywhere_makes_the_narrowest_width_smaller() {
    // CSS Text 3 §5.5: the breaks of `overflow-wrap: break-word` do not count for the min-content width, the ones
    // of `anywhere` do (and `word-break: break-word` is the same as `anywhere`).
    for (wrap, want) in [
        ("", 70.0),
        ("overflow-wrap:break-word", 70.0),
        ("overflow-wrap:anywhere", 10.0),
        ("word-break:break-word", 10.0),
        ("word-break:break-all", 10.0),
    ] {
        let l = lay(&format!("<div id=a style=\"width:min-content;{wrap}\">aa bbbbbbb</div>"));
        assert_eq!(rect(&l, "a").2, want, "{wrap}");
    }
}

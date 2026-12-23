mod common;

use common::{line_box, el, fonts, lay, lay_images, line_texts, marker, rect, styled};
use nexus_layout::{build_box_tree, layout, ImageState};

fn size(l: &common::Laid, id: &str) -> (f32, f32) {
    let r = rect(l, id);
    (r.2, r.3)
}

#[test]
fn inline_block_shrinks_to_fit() {
    let l = lay("<div><span id=a style=\"display:inline-block\">ab cd</span></div>");
    assert_eq!(size(&l, "a"), (50.0, 10.0));
    let l = lay("<div style=\"width:30px\"><span id=b style=\"display:inline-block\">ab cd</span></div>");
    assert_eq!(size(&l, "b"), (30.0, 20.0));
}

#[test]
fn inline_block_baseline_is_last_line() {
    let l = lay("<div id=a>x<span id=b style=\"display:inline-block\">y<br>z</span></div>");
    assert_eq!(rect(&l, "a").3, 20.0);
    assert_eq!(rect(&l, "b"), (10.0, 0.0, 10.0, 20.0));
}

#[test]
fn empty_inline_block_sits_on_baseline() {
    let l = lay("<div id=a>x<span style=\"display:inline-block;width:10px;height:50px\"></span></div>");
    assert_eq!(rect(&l, "a").3, 52.0);
}

#[test]
fn vertical_align_middle_atomic() {
    let l = lay(
        "<div id=a>x<span id=b style=\"display:inline-block;width:10px;height:30px;vertical-align:middle\"></span></div>",
    );
    assert_eq!(rect(&l, "a").3, 30.0);
    assert_eq!(rect(&l, "b").1, 0.0);
}

#[test]
fn replaced_sizes() {
    let l = lay("<div id=a>x<img width=20 height=40></div>");
    assert_eq!(rect(&l, "a").3, 42.0);
    let l = lay("<div><img id=b></div>");
    assert_eq!(rect(&l, "b"), (0.0, 8.0, 0.0, 0.0));
    let l = lay("<div><svg id=c></svg><iframe id=d></iframe><img id=e style=\"width:50px\"></div>");
    assert_eq!(size(&l, "c"), (300.0, 150.0));
    assert_eq!(size(&l, "d"), (304.0, 154.0));
    assert_eq!(size(&l, "e"), (50.0, 0.0));
    // One side given, no natural aspect ratio: the other side is the default (Chrome).
    let l = lay("<div><svg id=f style=\"width:150px\"></svg></div>");
    assert_eq!(size(&l, "f"), (150.0, 150.0));
}

#[test]
fn replaced_without_natural_ratio() {
    // svg without viewBox, iframe, object and video: a missing side is 300 or 150 (Chrome).
    let l = lay(
        "<div><svg id=a style=\"width:150px\"></svg><svg id=b style=\"height:40px\"></svg>\
         <iframe id=c style=\"width:150px\"></iframe><object id=d style=\"width:150px\"></object>\
         <video id=e style=\"width:150px\"></video><embed id=f type=x style=\"width:150px\"></div>",
    );
    assert_eq!(size(&l, "a"), (150.0, 150.0));
    assert_eq!(size(&l, "b"), (300.0, 40.0));
    assert_eq!(size(&l, "c"), (154.0, 154.0));
    assert_eq!(size(&l, "d"), (150.0, 150.0));
    assert_eq!(size(&l, "e"), (150.0, 150.0));
    assert_eq!(size(&l, "f"), (150.0, 150.0));
    // Form controls have natural sizes but no ratio.
    let wide = rect(&lay("<div><input id=a></div>"), "a").2;
    let l = lay("<div><input id=a style=\"height:40px\"></div>");
    assert_eq!(rect(&l, "a").2, wide);
}

#[test]
fn svg_ratio_from_view_box() {
    let l = lay(
        "<div><svg id=a viewBox=\"0 0 100 20\" style=\"width:120px\"></svg>\
         <svg id=b viewBox=\"0 0 24 24\" style=\"width:24px\"></svg>\
         <svg id=c viewBox=\"0,0,100,20\" style=\"width:120px\"></svg>\
         <svg id=d viewBox=\"0 0 100 20\" style=\"height:10px\"></svg>\
         <svg id=e viewBox=\"0 0 0 20\" style=\"width:120px\"></svg>\
         <svg id=f viewBox=\"0 0 100\" style=\"width:120px\"></svg></div>",
    );
    assert_eq!(size(&l, "a"), (120.0, 24.0));
    assert_eq!(size(&l, "b"), (24.0, 24.0));
    assert_eq!(size(&l, "c"), (120.0, 24.0));
    assert_eq!(size(&l, "d"), (50.0, 10.0));
    // An invalid viewBox gives no ratio.
    assert_eq!(size(&l, "e"), (120.0, 150.0));
    assert_eq!(size(&l, "f"), (120.0, 150.0));
}

#[test]
fn percentage_sized_replaced_elements_are_compressible() {
    // Min-content resolves the percentage against 0, max-content keeps the natural width.
    let l = lay(
        "<div style=\"width:100px\"><span id=a style=\"display:inline-block\"><svg style=\"width:50%\"></svg></span></div>\
         <div style=\"width:100px\"><span id=b style=\"display:inline-block\"><svg style=\"max-width:50%\"></svg></span></div>\
         <div style=\"width:100px\"><span id=c style=\"display:inline-block\"><iframe style=\"width:50%\"></iframe></span></div>\
         <div style=\"width:100px\"><div id=d style=\"float:left\"><svg style=\"width:50%\"></svg></div></div>\
         <div style=\"width:1000px;clear:both\"><span id=e style=\"display:inline-block\"><svg style=\"width:50%\"></svg></span></div>",
    );
    for id in ["a", "b", "c", "d"] {
        assert_eq!(rect(&l, id).2, 100.0, "{id}");
    }
    assert_eq!(rect(&l, "e").2, 300.0);
}

#[test]
fn svg_size_attributes_are_css_lengths() {
    let l = lay(
        "<div style=\"font-size:16px\"><svg id=a width=\"1em\" height=\"1em\"></svg></div>\
         <div><svg id=b width=\"-5\" height=\"10\"></svg></div>",
    );
    assert_eq!(size(&l, "a"), (16.0, 16.0));
    // A negative length is valid in the attribute and used as 0 (Chrome).
    assert_eq!(size(&l, "b"), (0.0, 10.0));
}

#[test]
fn canvas_size_comes_from_its_attributes() {
    let l = lay(
        "<div><canvas id=a style=\"width:150px\"></canvas>\
         <canvas id=b width=100 height=50 style=\"height:20px\"></canvas>\
         <canvas id=c width=0 height=300 style=\"width:100px\"></canvas>\
         <canvas id=d width=abc height=50></canvas></div>\
         <div style=\"width:400px\"><canvas id=e width=600 height=300 style=\"width:100%\"></canvas></div>",
    );
    assert_eq!(size(&l, "a"), (150.0, 75.0));
    assert_eq!(size(&l, "b"), (40.0, 20.0));
    // A side of 0 gives no ratio.
    assert_eq!(size(&l, "c"), (100.0, 300.0));
    assert_eq!(size(&l, "d"), (300.0, 50.0));
    assert_eq!(size(&l, "e"), (400.0, 200.0));
}

#[test]
fn embed_without_src_or_type_has_no_box() {
    let l = lay("<div id=p><embed id=a></div><div id=q>x<embed id=b style=\"display:block;width:150px\">y</div>");
    assert_eq!(rect(&l, "p").3, 0.0);
    assert_eq!(rect(&l, "q").3, 10.0);
    let rects = l.tree.element_rects();
    assert!(!rects.contains_key(&el(&l, "a")) && !rects.contains_key(&el(&l, "b")));
    let l = lay("<div><embed id=a src=x.swf></div>");
    assert_eq!(size(&l, "a"), (300.0, 150.0));
}

#[test]
fn form_controls() {
    let l = lay("<div><input id=a></div>");
    let a = rect(&l, "a");
    // Chrome: 185 (its mean character width comes from the font), 2 px of border and 1 px of padding around a line.
    assert!((a.2 - 185.0).abs() < 4.0, "{a:?}");
    assert_eq!(a.3, 20.0);
    let l = lay("<div id=d><input id=b type=checkbox></div>");
    let (b, d) = (rect(&l, "b"), rect(&l, "d"));
    assert_eq!((b.0 - d.0, b.2, b.3), (4.0, 13.0, 13.0));
    let l = lay("<div><select id=s><option>abc</option><option>abcdef</option></select></div>");
    let s = rect(&l, "s");
    // Six letters of 13.3333 px, 4 px before them, 16.5 px for the arrow, the border.
    assert!((s.2 - 102.5).abs() < 0.01, "{s:?}");
    assert_eq!(s.3, 18.0);
    let l = lay("<div><meter id=m></meter><progress id=p></progress></div>");
    assert_eq!(size(&l, "m"), (50.0, 10.0));
    assert_eq!(size(&l, "p"), (100.0, 10.0));
}

#[test]
fn floats_do_not_stretch_their_parent() {
    let l = lay("<div id=p><div id=f style=\"float:left;width:20px;height:30px\"></div>text</div>");
    assert_eq!(rect(&l, "f"), (0.0, 0.0, 20.0, 30.0));
    assert_eq!(rect(&l, "p").3, 10.0);
}

#[test]
fn float_columns_sit_side_by_side() {
    let l = lay(
        "<div style=\"width:200px\"><div id=a style=\"float:left;width:50%\">a</div> \
         <div id=b style=\"float:left;width:50%\">b</div></div>",
    );
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 100.0, 10.0));
    assert_eq!(rect(&l, "b"), (100.0, 0.0, 100.0, 10.0));
}

#[test]
fn out_of_flow_static_position_in_line() {
    let l = lay("<div>abc<span id=o style=\"position:absolute\">xy</span><span id=d>d</span></div>");
    assert_eq!(rect(&l, "o"), (30.0, 0.0, 20.0, 10.0));
    assert_eq!(rect(&l, "d").0, 30.0);
}

#[test]
fn tables_shrink_to_fit() {
    let l = lay("<table id=t><tr><td>ab</td></tr></table>");
    // The cell (20 px of text and 1 px padding) and the 2 px `border-spacing` around it.
    assert_eq!(size(&l, "t"), (26.0, 16.0));
    let l = lay("<table id=t style=\"margin:0 auto\"><tr><td>ab</td></tr></table>");
    assert_eq!(rect(&l, "t").0, 387.0);
}

#[test]
fn outside_marker_placement() {
    let l = lay("<ul style=\"margin:0;padding-left:40px\"><li id=a>one</li></ul>");
    assert_eq!(rect(&l, "a"), (40.0, 0.0, 760.0, 10.0));
    assert_eq!(marker(&l, "a"), (20.0, 0.0, 20.0, 10.0));
}

#[test]
fn marker_follows_first_descendant_line() {
    let l = lay("<ul style=\"margin:0\"><li id=a><div style=\"padding-top:5px\">x</div></li></ul>");
    assert_eq!(marker(&l, "a").1, 5.0);
}

#[test]
fn deep_inline_blocks_on_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let open = "<span style=\"display:inline-block\">".repeat(600);
            let (doc, styles) = styled(&format!("<div>{open}x{}</div>", "</span>".repeat(600)));
            let mut tree = build_box_tree(&doc, &styles, &mut fonts());
            layout(&mut tree, 800.0, 600.0);
            let outer = tree.element_rects()[&doc.find_first("span").expect("outer span")];
            assert_eq!((outer.width, outer.height), (10.0, 10.0));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn shrink_to_fit_content_fits_its_width() {
    // A shrink-to-fit width comes from the line breaking that then lays the content out in
    // it; rounding must not move the last word to a line of its own.
    let cases = [
        ("<span id=s style=\"display:inline-block;text-indent:3.6087px;font-size:13.37px\">ab cd ef</span>", 1),
        ("<span style=\"display:inline-block;font-size:13.37px\"><span id=s style=\"display:block;padding:0 1.0063px\">ab cd ef</span></span>", 1),
        ("<span id=s style=\"display:inline-block;font-size:12.8718px\">ab cd <br>ef</span>", 2),
        ("<span id=s style=\"display:inline-block;font-size:18.00062px\">aaa bbb</span>", 1),
    ];
    for (html, lines) in cases {
        let texts = line_texts(&lay(&format!("<div>{html}</div>")), "s");
        assert_eq!(texts.len(), lines, "{html}: {texts:?}");
    }
    // The same shapes over many font sizes, indents and paddings.
    let mut wrapped = Vec::new();
    for k in 0..300 {
        let (size, indent, pad) = (9.0 + k as f32 * 0.0731, (k % 7) as f32 * 0.5317, (k % 5) as f32 * 0.3301);
        let ib = format!("display:inline-block;font-size:{size}px");
        let shapes = [
            (format!("<span id=s style=\"{ib};text-indent:{indent}px;padding:0 {pad}px\">ab cd ef</span>"), 1),
            (format!("<span style=\"{ib}\"><span id=s style=\"display:block;padding:0 {pad}px\">ab cd ef</span></span>"), 1),
            (format!("<span id=s style=\"{ib};text-indent:{indent}px\">ab cd <br>ef</span>"), 2),
        ];
        for (html, lines) in shapes {
            if line_texts(&lay(&format!("<div>{html}</div>")), "s").len() != lines {
                wrapped.push(html);
            }
        }
    }
    assert!(wrapped.is_empty(), "{} of 900 wrap, e.g. {:?}", wrapped.len(), wrapped.first());
}

#[test]
fn percentage_heights_in_inline_content() {
    // The containing block of an atomic inline or a float is the block container of its
    // line; an anonymous block (beside the p) is skipped (CSS 2.1 §9.2.1.1).
    let ib = "<span id=i style=\"display:inline-block;width:10px;height:50%\"></span>";
    let fl = "<span id=f style=\"float:left;width:10px;height:25%\"></span>";
    let cv = "<canvas id=c style=\"height:50%\"></canvas>";
    for sibling in ["", "<p>x</p>"] {
        let l = lay(&format!("<div style=\"height:200px\">{ib}{fl}{cv}{sibling}</div>"));
        assert_eq!((rect(&l, "i").3, rect(&l, "f").3), (100.0, 50.0), "{sibling}");
        assert_eq!((rect(&l, "c").2, rect(&l, "c").3), (200.0, 100.0), "{sibling}");
    }
    let l = lay(&format!("<div style=\"height:200px\"><div style=\"height:50%\">{ib}</div></div>"));
    assert_eq!(rect(&l, "i").3, 50.0);
    // In a container of indefinite height they stay `auto`.
    let l = lay(&format!("<div>{ib}</div>"));
    assert_eq!(rect(&l, "i").3, 0.0);
}

fn ready(w: u32, h: u32, density: f32) -> ImageState {
    ImageState::Ready { key: "k".into(), width: w, height: h, density }
}

#[test]
fn ready_image_has_its_natural_size() {
    let l = lay_images("<img id=i>", &[("i", ready(200, 100, 2.0))]);
    assert_eq!(size(&l, "i"), (100.0, 50.0));
}

#[test]
fn width_attribute_keeps_the_ratio() {
    let l = lay_images("<img id=i width=50>", &[("i", ready(200, 100, 1.0))]);
    assert_eq!(size(&l, "i"), (50.0, 25.0));
}

#[test]
fn pending_image_takes_the_ratio_from_attributes() {
    let l = lay_images("<img id=i width=400 height=200 style=\"width:100px;height:auto\">", &[("i", ImageState::Pending)]);
    assert_eq!(size(&l, "i"), (100.0, 50.0));
    let l = lay_images("<img id=i width=400 height=200 style=\"width:100px\">", &[("i", ImageState::Pending)]);
    assert_eq!(size(&l, "i"), (100.0, 200.0));
    let l = lay_images("<img id=i width=400 style=\"width:100px\">", &[("i", ImageState::Pending)]);
    assert_eq!(size(&l, "i"), (100.0, 0.0));
}

#[test]
fn css_size_wins() {
    let l = lay_images("<img id=i style=\"width:10px;height:10px\">", &[("i", ready(200, 100, 1.0))]);
    assert_eq!(size(&l, "i"), (10.0, 10.0));
}

#[test]
fn broken_with_alt_flows_as_text() {
    let l = lay_images("<p id=p>a<img id=i alt=\"Bild\">b", &[("i", ImageState::Broken)]);
    assert_eq!(line_texts(&l, "p"), ["aBildb"]);
}

#[test]
fn broken_with_alt_and_size_is_a_box() {
    let l = lay_images("<img id=i alt=\"Bild\" width=80 height=40>", &[("i", ImageState::Broken)]);
    assert_eq!(size(&l, "i"), (80.0, 40.0));
    assert_eq!(line_texts(&l, "i"), ["Bild"]);
}

#[test]
fn broken_without_alt_stays_empty() {
    let l = lay_images("<img id=i alt=\"\" width=80 height=40>", &[("i", ImageState::Broken)]);
    assert_eq!(size(&l, "i"), (80.0, 40.0));
    assert!(line_texts(&l, "i").is_empty());
}

#[test]
fn form_control_text() {
    let l = lay("<div><input id=a value=\"Hallo\"></div>");
    assert_eq!(line_texts(&l, "a"), ["Hallo"]);
    let l = lay("<div><input id=a placeholder=\"Suche\"></div>");
    assert_eq!(line_texts(&l, "a"), ["Suche"]);
    let l = lay("<div><input id=a type=submit></div>");
    assert_eq!(line_texts(&l, "a"), ["Submit"]);
    let l = lay("<div><input id=a type=checkbox value=x></div>");
    assert!(line_texts(&l, "a").is_empty());
    let l = lay("<div><textarea id=a>Zeile1\nZeile2</textarea></div>");
    assert_eq!(line_texts(&l, "a"), ["Zeile1", "Zeile2"]);
    let l = lay("<div><select id=a><option>x</option><option selected>y</option></select></div>");
    assert_eq!(line_texts(&l, "a"), ["y"]);
}

#[test]
fn form_control_value_keeps_natural_size() {
    let a = lay("<div><input id=a></div>");
    let b = lay("<div><input id=a value=\"Ein langer Wert\"></div>");
    assert_eq!(rect(&a, "a"), rect(&b, "a"));
}

#[test]
fn svg_size_attributes_give_the_natural_size() {
    let l = lay(
        "<div><svg id=a width=\"30\" height=\"44\" viewBox=\"0 0 30 44\"></svg><svg id=b width=\"20px\" height=\"10\"></svg>\
         <svg id=c height=\"40\" viewBox=\"0 0 10 20\"></svg></div>",
    );
    assert_eq!(size(&l, "a"), (30.0, 44.0));
    assert_eq!(size(&l, "b"), (20.0, 10.0));
    assert_eq!(size(&l, "c"), (20.0, 40.0));
}

#[test]
fn video_without_a_picture_is_300_by_150() {
    let l = lay("<video id=v></video>");
    assert_eq!(size(&l, "v"), (300.0, 150.0));
}

#[test]
fn video_takes_the_size_of_its_picture_and_keeps_the_ratio() {
    let l = lay_images("<video id=v></video>", &[("v", ready(320, 180, 1.0))]);
    assert_eq!(size(&l, "v"), (320.0, 180.0));
    let l = lay_images("<video id=v width=160></video>", &[("v", ready(320, 180, 1.0))]);
    assert_eq!(size(&l, "v"), (160.0, 90.0));
    let l = lay_images("<video id=v style=\"width:64px\"></video>", &[("v", ready(320, 180, 1.0))]);
    assert_eq!(size(&l, "v"), (64.0, 36.0));
}

#[test]
fn audio_shows_a_bar_only_with_controls() {
    let l = lay("<audio id=a controls></audio>");
    assert_eq!(size(&l, "a"), (300.0, 54.0));
}

#[test]
fn controls_hold_their_text_in_the_middle() {
    let style = "<style>input,button,select{font:10px/10px a;border:0;padding:0;height:40px}</style>";
    for (html, x) in [("<input id=c value=ab>", 0.0), ("<input id=c placeholder=ab>", 0.0), ("<select id=c><option>ab</select>", 4.0), ("<button id=c style=\"width:60px\">ab</button>", 20.0)] {
        let l = lay(&format!("{style}<div>{html}</div>"));
        let (c, t) = (rect(&l, "c"), line_box(&l, "c"));
        assert_eq!((c.3, t.0 - c.0, t.1 - c.1), (40.0, x, 15.0), "{html}");
    }
    // Text taller than a button starts at its top; in a field it stays in the middle.
    let l = lay(&format!("{style}<div><button id=c style=\"height:4px\">ab</button><input id=d style=\"height:4px\" value=ab></div>"));
    assert_eq!(line_box(&l, "c").1 - rect(&l, "c").1, 0.0);
    assert_eq!(line_box(&l, "d").1 - rect(&l, "d").1, -3.0);
}

#[test]
fn a_block_button_is_as_wide_as_its_text() {
    let l = lay("<style>button{font:10px/10px a;border:0;padding:0}</style><div style=\"width:200px\"><button id=a style=\"display:block\">abc</button><button id=b style=\"display:block;margin:0 auto\">abc</button></div><div style=\"display:flex;flex-direction:column;width:200px\"><button id=c>abc</button></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").2), (0.0, 30.0));
    assert_eq!((rect(&l, "b").0, rect(&l, "b").2), (85.0, 30.0));
    assert_eq!(rect(&l, "c").2, 200.0);
}

mod common;

use common::{line_boxes, lay, rect};

/// Paragraphs without margins, one float of 50 × 30 px (`#f`) on the left or right.
const P: &str = "<style>p{margin:0}</style>";

fn f(side: &str) -> String {
    format!("<div id=f style=\"float:{side};width:50px;height:30px\"></div>")
}

#[test]
fn left_float_between_blocks() {
    let l = lay(&format!("{P}<div style=\"width:200px\"><p id=a>aa</p>{}<p id=b>bb</p></div>", f("left")));
    assert_eq!(rect(&l, "f"), (0.0, 10.0, 50.0, 30.0));
    // The block runs underneath the float, its text does not.
    assert_eq!(rect(&l, "b"), (0.0, 10.0, 200.0, 10.0));
    assert_eq!(line_boxes(&l, "b")[0].x, 50.0);
}

#[test]
fn right_float_between_blocks() {
    let l = lay(&format!("{P}<div style=\"width:200px\"><p id=a>aa</p>{}<p id=b>bb</p></div>", f("right")));
    assert_eq!(rect(&l, "f"), (150.0, 10.0, 50.0, 30.0));
    assert_eq!(line_boxes(&l, "b")[0].x, 0.0);
}

#[test]
fn two_left_floats_side_by_side() {
    let l = lay("<div style=\"width:200px\"><div id=a style=\"float:left;width:50px;height:20px\"></div>\
                  <div id=b style=\"float:left;width:60px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 50.0, 20.0));
    assert_eq!(rect(&l, "b"), (50.0, 0.0, 60.0, 10.0));
}

#[test]
fn float_that_does_not_fit_goes_below() {
    let l = lay("<div style=\"width:200px\"><div id=a style=\"float:left;width:120px;height:20px\"></div>\
                  <div id=b style=\"float:left;width:100px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "b"), (0.0, 20.0, 100.0, 10.0));
}

#[test]
fn float_margins_count() {
    let l = lay("<div style=\"width:200px\"><div id=a style=\"float:left;width:50px;height:20px;margin:5px\"></div>\
                  <div id=b style=\"float:left;width:50px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (5.0, 5.0, 50.0, 20.0));
    assert_eq!(rect(&l, "b"), (60.0, 0.0, 50.0, 10.0));
}

#[test]
fn clear_moves_below_the_float() {
    for (clear, y) in [("left", 30.0), ("both", 30.0), ("right", 0.0), ("none", 0.0)] {
        let l = lay(&format!(
            "<div style=\"width:200px\">{}<div id=c style=\"clear:{clear};height:5px\"></div></div>",
            f("left")
        ));
        assert_eq!(rect(&l, "c"), (0.0, y, 200.0, 5.0), "clear:{clear}");
    }
}

#[test]
fn clearance_replaces_the_margin() {
    // The padding keeps the margins from collapsing through the container.
    let l = lay(&format!(
        "<div style=\"width:200px;padding-top:1px\">{}<div id=c style=\"clear:both;margin-top:20px;height:5px\"></div></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "c").1, 31.0);
    // A margin larger than the float is not cleared: it is already below.
    let l = lay(&format!(
        "<div style=\"width:200px;padding-top:1px\">{}<div id=c style=\"clear:both;margin-top:50px;height:5px\"></div></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "c").1, 51.0);
}

#[test]
fn overflow_hidden_contains_its_floats() {
    for style in ["overflow:hidden", "display:flow-root", "display:inline-block", "float:left"] {
        let l = lay(&format!("<div id=o style=\"{style};width:200px\">{}</div>", f("left")));
        assert_eq!(rect(&l, "o").3, 30.0, "{style}");
    }
    let l = lay(&format!("<div id=o style=\"width:200px\">{}</div>", f("left")));
    assert_eq!(rect(&l, "o").3, 0.0);
}

#[test]
fn nested_bfc_isolates_floats() {
    let l = lay(&format!(
        "{P}<div style=\"width:200px\"><div style=\"overflow:hidden;height:5px\">{}</div><p id=b>bb</p></div>",
        f("left")
    ));
    // The float stays in its formatting context; the next paragraph is not narrowed.
    assert_eq!(line_boxes(&l, "b")[0].x, 0.0);
}

#[test]
fn float_inside_float() {
    let l = lay("<div id=o style=\"float:left\"><div id=i style=\"float:left;width:50px;height:20px\"></div></div>");
    assert_eq!(rect(&l, "o").3, 20.0);
    assert_eq!(rect(&l, "i"), (0.0, 0.0, 50.0, 20.0));
}

#[test]
fn paragraph_margin_after_float() {
    let l = lay(&format!(
        "<style>p{{margin:10px 0}}</style><div style=\"width:200px;overflow:hidden\">{}<p id=b>bb</p></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "f").1, 0.0);
    assert_eq!(rect(&l, "b").1, 10.0);
    assert_eq!(line_boxes(&l, "b")[0].x, 50.0);
}

#[test]
fn text_beside_left_float() {
    let l = lay(&format!(
        "<div id=p style=\"width:200px\">{}aaaa bbbb cccc dddd eeee</div>",
        f("left")
    ));
    let lines = line_boxes(&l, "p");
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].x, lines[1].x, lines[1].y), (50.0, 50.0, 10.0));
}

#[test]
fn text_beside_right_float_ends_before_it() {
    let l = lay(&format!(
        "<div id=p style=\"width:200px\">{}aaaa bbbb cccc dddd eeee</div>",
        f("right")
    ));
    let lines = line_boxes(&l, "p");
    assert_eq!(lines.len(), 2);
    assert!(lines[0].x + lines[0].width <= 150.0);
    assert_eq!(lines[0].x, 0.0);
}

#[test]
fn text_resumes_full_width_below_float() {
    let l = lay(
        "<div id=p style=\"width:200px\"><div style=\"float:left;width:50px;height:10px\"></div>\
         aaaa bbbb cccc dddd eeee ffff gggg hhhh</div>",
    );
    let lines = line_boxes(&l, "p");
    assert_eq!(lines[0].x, 50.0);
    assert_eq!(lines[1].x, 0.0);
    assert_eq!(lines[1].y, 10.0);
}

#[test]
fn line_too_narrow_moves_below_float() {
    let l = lay(
        "<div id=p style=\"width:200px\"><div style=\"float:left;width:195px;height:20px\"></div>abc</div>",
    );
    let lines = line_boxes(&l, "p");
    assert_eq!((lines[0].x, lines[0].y), (0.0, 20.0));
}

#[test]
fn float_anchored_mid_paragraph() {
    let l = lay(&format!(
        "<div id=p style=\"width:200px\">aaa {}bbb ccc ddd eee fff ggg hhh iii</div>",
        f("right")
    ));
    // There is room for it on the line it is met on (checked with Edge); that line gets narrower too.
    assert_eq!(rect(&l, "f"), (150.0, 0.0, 50.0, 30.0));
    let lines = line_boxes(&l, "p");
    assert_eq!((lines[0].y, lines[1].y), (0.0, 10.0));
    assert!(lines[0].x + lines[0].width <= 150.0);
    assert!(lines[1].x + lines[1].width <= 150.0);
}

#[test]
fn float_at_the_start_of_a_paragraph() {
    let l = lay(&format!("{P}<div id=p style=\"width:200px\">{}aaaa bbbb cccc dddd eeee</div>", f("left")));
    assert_eq!(rect(&l, "f"), (0.0, 0.0, 50.0, 30.0));
    assert_eq!(line_boxes(&l, "p")[0].x, 50.0);
}

#[test]
fn text_align_center_beside_float() {
    let l = lay(&format!("<div id=p style=\"width:200px;text-align:center\">{}ab</div>", f("left")));
    assert_eq!(line_boxes(&l, "p")[0].x, 115.0);
}

#[test]
fn a_block_of_floats_has_no_height() {
    let l = lay(&format!("{P}<div style=\"width:200px\"><p id=a>x</p>{}<p id=b>y</p></div>", f("left")));
    assert_eq!(rect(&l, "b").1, 10.0);
}

#[test]
fn bfc_root_beside_float_narrows() {
    let l = lay(&format!(
        "{P}<div style=\"width:200px\">{}<div id=h style=\"overflow:hidden\">head</div><p id=b>aaaa bbbb cccc dddd eeee</p></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "h"), (50.0, 0.0, 150.0, 10.0));
    // The next paragraph is not a formatting context root: its box is full width, its lines are narrower.
    assert_eq!(rect(&l, "b").0, 0.0);
    assert_eq!(line_boxes(&l, "b")[0].x, 50.0);
}

#[test]
fn bfc_root_beside_right_float() {
    let l = lay(&format!("<div style=\"width:200px\">{}<div id=h style=\"overflow:hidden\">head</div></div>", f("right")));
    assert_eq!(rect(&l, "h"), (0.0, 0.0, 150.0, 10.0));
}

#[test]
fn bfc_root_with_fixed_width_moves_below() {
    let l = lay(&format!(
        "<div style=\"width:200px\">{}<div id=h style=\"overflow:hidden;width:180px;height:5px\"></div></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "h"), (0.0, 30.0, 180.0, 5.0));
    // Beside the float when it fits.
    let l = lay(&format!(
        "<div style=\"width:200px\">{}<div id=h style=\"overflow:hidden;width:100px;height:5px\"></div></div>",
        f("left")
    ));
    assert_eq!(rect(&l, "h"), (50.0, 0.0, 100.0, 5.0));
}

#[test]
fn bfc_root_too_narrow_for_its_content_moves_below() {
    let l = lay(&format!(
        "<div style=\"width:200px\">{}<div id=h style=\"overflow:hidden\">abcdefghijklmnop</div></div>",
        f("left")
    ));
    // 160 px of content do not fit beside the float (150 px left).
    assert_eq!(rect(&l, "h").1, 30.0);
}

#[test]
fn many_floats_stay_bounded() {
    let start = std::time::Instant::now();
    let floats = "<div style=\"float:left;width:1px;height:10px\"></div>".repeat(2000);
    let l = lay(&format!("<div id=o style=\"width:300px\">{floats}text text text</div>"));
    assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
    assert!(rect(&l, "o").3.is_finite());
}

#[test]
fn huge_and_negative_float_sizes() {
    for style in [
        "float:left;width:1e30px;height:1e30px",
        "float:right;margin-left:-1e30px;width:50px;height:10px",
        "float:left;width:calc(0px / 0);height:10px",
        "float:left;width:50px;height:10px;margin:-1e30px",
        "float:left;width:-5px;height:-5px",
    ] {
        let l = lay(&format!("<div id=o style=\"width:200px;overflow:hidden\"><div id=f style=\"{style}\"></div>aaa bbb</div>"));
        let (x, y, w, h) = rect(&l, "f");
        assert!([x, y, w, h].iter().all(|v| v.is_finite()), "{style}: {:?}", (x, y, w, h));
        assert!(rect(&l, "o").3.is_finite(), "{style}");
    }
}

#[test]
fn wikipedia_infobox_and_thumbs() {
    let l = lay(&format!(
        "{P}<style>h2{{overflow:hidden;margin:0;border-bottom:1px solid}}</style>\
         <div style=\"width:400px\"><div id=i style=\"float:right;clear:right;width:100px;height:60px;margin:0 0 10px 20px\"></div>\
         <p id=a>aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii</p>\
         <div id=t style=\"float:right;clear:right;width:100px;height:40px\"></div>\
         <h2 id=h>head</h2><p id=b>aaaa bbbb cccc dddd eeee ffff</p></div>"
    ));
    assert_eq!(rect(&l, "i"), (300.0, 0.0, 100.0, 60.0));
    // The paragraph beside the infobox has lines 280 px wide, then full width below it (y >= 70).
    for line in line_boxes(&l, "a") {
        let right = line.x + line.width;
        assert!(if line.y < 70.0 { right <= 280.0 } else { right <= 400.0 }, "{line:?}");
    }
    // The thumbnail clears the infobox and sits below it.
    assert_eq!(rect(&l, "t").1, 70.0);
    // The heading is a formatting context root: narrowed beside the thumbnail, underline and all.
    let h = rect(&l, "h");
    assert!(h.1 < 110.0 && h.0 + h.2 <= 300.0, "{h:?}");
}

#[test]
fn floats_in_a_shrink_to_fit_box_stay_in_one_row() {
    // Steam's menu: an absolutely positioned box of floated text links is exactly as wide as the links together.
    let l = lay(
        "<div id=m style=\"position:absolute;left:0;top:0;font-size:14.3px\"><a id=a style=\"float:left\">SHOP</a><a id=b style=\"float:left\">COMMUNITY</a><a id=c style=\"float:left\">INFO</a><a id=d style=\"float:left\">SUPPORT</a></div>",
    );
    let (ya, yd) = (rect(&l, "a").1, rect(&l, "d").1);
    assert_eq!(ya, yd, "all four links share a row");
}

#[test]
fn a_float_after_text_stays_on_the_line_if_it_fits() {
    // CSS 2.1 §9.5: a float met in the middle of a line goes on that line when there is room for it.
    let at = |side: &str, width: f32, text: &str| {
        let l = lay(&format!(
            "<div style=\"width:200px\" id=o>{text}<i id=f style=\"float:{side};width:{width}px;height:10px\"></i></div>"
        ));
        let (o, f) = (rect(&l, "o"), rect(&l, "f"));
        (f.0 - o.0, f.1 - o.1)
    };
    let line = {
        let l = lay("<div id=o>aaaa</div>");
        rect(&l, "o").3
    };
    // Letters are 10 px wide.
    assert_eq!(at("right", 50.0, "aaaa"), (150.0, 0.0));
    assert_eq!(at("left", 50.0, "aaaa"), (0.0, 0.0));
    assert_eq!(at("right", 160.0, "aaaa"), (40.0, 0.0), "just fits");
    assert_eq!(at("right", 160.0, "aaaa "), (40.0, 0.0), "the space at the end does not count");
    assert_eq!(at("right", 161.0, "aaaa"), (39.0, line), "does not fit");
}

#[test]
fn text_moves_beside_a_left_float_met_after_it() {
    let l = lay("<div style=\"width:200px\">aaaa<i style=\"float:left;width:50px;height:10px\"></i><b id=t style=\"display:inline-block;width:20px;height:5px\"></b></div>");
    assert_eq!(rect(&l, "t").0, 90.0);
}

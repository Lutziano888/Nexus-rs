mod common;
use common::*;

#[test]
fn width_fills_between_left_and_right() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:30px;padding:0 5px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a").2, 360.0);
}

#[test]
fn percent_width_and_padding_against_cb() {
    let l = lay("<div style=\"position:relative;width:400px;padding:0 50px\"><div style=\"width:100px\">\
                 <div id=a style=\"position:absolute;width:50%;padding-left:10%\"></div></div></div>");
    assert_eq!(rect(&l, "a").2, 300.0, "50 % and 10 % of the CB's padding box (500), not of the parent (100)");
}

#[test]
fn shrinks_against_cb_minus_left() {
    let l = lay("<div style=\"position:relative;width:300px\"><div style=\"width:50px\">\
                 <div id=a style=\"position:absolute;left:100px\">aaa bbb ccc ddd eee fff</div></div></div>");
    assert_eq!(rect(&l, "a").2, 200.0);
}

#[test]
fn without_offsets_shrinks_against_parent() {
    let l = lay("<div style=\"position:relative;width:300px\"><div style=\"width:50px\">\
                 <div id=a style=\"position:absolute\">aaa bbb ccc ddd eee fff</div></div></div>");
    assert_eq!(rect(&l, "a").2, 50.0);
}

#[test]
fn fixed_and_no_positioned_ancestor_use_viewport() {
    let l = lay("<div style=\"position:relative;width:100px\"><div id=f style=\"position:fixed;width:50%\"></div></div>\
                 <div style=\"width:100px\"><div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "f").2, 400.0);
    assert_eq!(rect(&l, "a").2, 400.0);
}

#[test]
fn inline_ancestor_is_skipped() {
    let l = lay("<div style=\"position:relative;width:300px\"><span style=\"position:relative\">x\
                 <span id=a style=\"position:absolute;width:50%\"></span></span></div>");
    assert_eq!(rect(&l, "a").2, 150.0);
}

#[test]
fn shrink_to_fit_cb() {
    let l = lay("<div style=\"position:absolute;padding:0 10px\"><div style=\"width:80px\"></div>\
                 <div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "a").2, 50.0, "CB is the shrunk padding box 100; the absolute child adds nothing");
}

#[test]
fn sticky_is_a_cb() {
    let l = lay("<div style=\"position:sticky;width:200px\"><div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "a").2, 100.0);
}

#[test]
fn percent_height_against_definite_cb() {
    let l = lay("<div style=\"position:relative;height:200px;padding:10px 0\">\
                 <div id=a style=\"position:absolute;height:50%\"></div></div>");
    assert_eq!(rect(&l, "a").3, 110.0, "50 % of the padding box height 220");
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn offsets_against_cb_padding_box() {
    let l = lay("<div style=\"height:20px\"></div>\
                 <div style=\"position:relative;margin-left:50px;width:300px;height:200px;padding:10px;border:5px solid\">\
                 <div id=a style=\"position:absolute;left:10px;top:20px;width:40px;height:30px;margin:3px\"></div>\
                 <div id=b style=\"position:absolute;right:0;bottom:0;width:40px;height:30px\"></div></div>");
    assert_eq!(rect(&l, "a"), (68.0, 48.0, 40.0, 30.0));
    assert_eq!(rect(&l, "b"), (335.0, 215.0, 40.0, 30.0));
}

#[test]
fn percent_offsets() {
    let l = lay("<div style=\"position:relative;width:400px;height:200px\">\
                 <div id=a style=\"position:absolute;left:25%;top:10%;width:10px;height:10px\"></div>\
                 <div id=b style=\"position:absolute;right:50%;bottom:50%;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (100.0, 20.0));
    assert_eq!((rect(&l, "b").0, rect(&l, "b").1), (190.0, 90.0));
}

#[test]
fn left_and_right_fill() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:30px;padding:0 5px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (10.0, 0.0, 360.0, 10.0));
}

#[test]
fn top_and_bottom_stretch() {
    let l = lay("<div style=\"position:relative;height:200px\">\
                 <div id=a style=\"position:absolute;top:20px;bottom:30px;padding:5px;width:10px\">\
                 <div id=c style=\"height:1px\"></div></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 20.0, 20.0, 150.0));
    assert_eq!(rect(&l, "c").1, 25.0, "children keep their place in the box");
}

#[test]
fn percent_height_resolves_after_layout() {
    let l = lay("<div style=\"position:relative\"><div style=\"height:120px\"></div>\
                 <div id=a style=\"position:absolute;top:0;left:0;width:100%;height:100%\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 800.0, 120.0));
}

#[test]
fn fixed_and_no_ancestor_use_initial_cb() {
    let l = lay("<div style=\"position:relative;margin-top:100px;height:50px\">\
                 <div id=f style=\"position:fixed;bottom:0;right:0;width:10px;height:10px\"></div></div>\
                 <div id=a style=\"position:absolute;bottom:10px;left:0;width:10px;height:10px\"></div>");
    assert_eq!((rect(&l, "f").0, rect(&l, "f").1), (790.0, 590.0));
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (0.0, 580.0));
}

#[test]
fn nested_absolute_uses_moved_cb() {
    let l = lay("<div style=\"position:absolute;left:100px;top:50px;width:200px;height:100px\">\
                 <div id=i style=\"position:absolute;right:10px;bottom:10px;width:20px;height:20px\"></div></div>");
    assert_eq!((rect(&l, "i").0, rect(&l, "i").1), (270.0, 120.0));
}

#[test]
fn relative_cb_moves_its_absolute_children() {
    let l = lay("<div style=\"position:relative;left:40px;top:10px;width:200px;height:100px\">\
                 <div id=a style=\"position:absolute;left:5px;bottom:5px;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (45.0, 95.0));
}

#[test]
fn content_moves_along() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\">\
                 <div id=a style=\"position:absolute;left:50px;top:20px\"><span id=s>ab</span><div id=c>c</div></div></div>");
    assert_eq!((rect(&l, "s").0, rect(&l, "s").1), (50.0, 20.0));
    assert_eq!((rect(&l, "c").0, rect(&l, "c").1), (50.0, 30.0));
}

#[test]
fn static_axis_is_kept() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\"><div style=\"height:30px\"></div>\
                 <div id=a style=\"position:absolute;left:50px;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (50.0, 30.0));
}

#[test]
fn inline_static_position_with_right() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\"><p style=\"margin:0\">ab\
                 <span id=a style=\"position:absolute;right:0;width:30px;height:10px\"></span></p></div>");
    assert_eq!(rect(&l, "a"), (270.0, 0.0, 30.0, 10.0));
}

#[test]
fn centered_with_auto_margins() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:0;right:0;width:100px;margin:0 auto;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 150.0);
}

#[test]
fn over_constrained_ignores_right_and_bottom() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:10px;width:50px;top:10px;bottom:10px;height:20px\">\
                 </div></div>");
    assert_eq!(rect(&l, "a"), (10.0, 10.0, 50.0, 20.0));
}

#[test]
fn extreme_offsets_stay_finite() {
    let l = lay("<div id=a style=\"position:absolute;left:-9999px;top:-1e30px;width:10px;height:10px\"></div>\
                 <div id=b style=\"position:absolute;left:calc(1e38px + 1e38px);top:calc(100% * 1e30);\
                 bottom:-1e38px;width:1e30px\"></div>");
    assert_eq!(rect(&l, "a").0, -9999.0);
    for id in ["a", "b"] {
        let (x, y, w, h) = rect(&l, id);
        assert!(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite(), "{id}: {:?}", rect(&l, id));
    }
}

#[test]
fn portal_languages_stand_in_a_circle() {
    // The centre of www.wikipedia.org (CSS from 2026-12-08); rem = 16 px.
    let css = "<style>.cf{position:relative;height:32.5rem;width:54.6rem;max-width:100%;margin:0 auto}\
               .lang{position:absolute;width:15.6rem}\
               #l1{top:0;right:60%}#l2{top:0;left:60%}#l3{top:20%;right:70%}#l4{top:20%;left:70%}\
               #l5{top:40%;right:72%}#l6{top:40%;left:72%}#l7{top:60%;right:70%}#l8{top:60%;left:70%}\
               #l9{top:80%;right:60%}#l10{top:80%;left:60%}</style>";
    let langs: String = (1..=10).map(|i| format!("<div id=l{i} class=lang>Sprache</div>")).collect();
    let l = lay_w(&format!("{css}<div id=cf class=cf>{langs}</div>"), 1000.0);
    let (cx, cy, cw, ch) = rect(&l, "cf");
    assert!(approx(cw, 873.6) && approx(ch, 520.0), "rem is 16 px: {cw} × {ch}");
    // (id, top %, Some(left %) or None for right %, right % else)
    let want = [(1, 0.0, None, 0.60), (2, 0.0, Some(0.60), 0.0), (3, 0.2, None, 0.70), (4, 0.2, Some(0.70), 0.0),
                (5, 0.4, None, 0.72), (6, 0.4, Some(0.72), 0.0), (7, 0.6, None, 0.70), (8, 0.6, Some(0.70), 0.0),
                (9, 0.8, None, 0.60), (10, 0.8, Some(0.60), 0.0)];
    for (i, top, left, right) in want {
        let (x, y, w, _) = rect(&l, &format!("l{i}"));
        let wx = match left { Some(p) => cx + cw * p, None => cx + cw * (1.0 - right) - 249.6 };
        assert!(approx(w, 249.6) && approx(x, wx) && approx(y, cy + ch * top), "l{i}: {x},{y} want {wx},{}", cy + ch * top);
    }
}

#[test]
fn translate_centers_a_fixed_header() {
    let l = lay("<div id=h style=\"position:fixed;left:50%;width:200px;height:10px;transform:translate(-50%)\">\
                 <span id=s>ab</span></div>");
    assert_eq!(rect(&l, "h"), (300.0, 0.0, 200.0, 10.0));
    assert_eq!(rect(&l, "s").0, 300.0, "content moves along");
}

#[test]
fn translate_moves_a_block_but_not_the_flow() {
    let l = lay("<div style=\"height:10px\"></div>\
                 <div id=b style=\"width:100px;height:20px;transform:translateY(-50%)\"></div>\
                 <div id=n style=\"height:1px\"></div>");
    assert_eq!(rect(&l, "b").1, 0.0);
    assert_eq!(rect(&l, "n").1, 30.0);
}

#[test]
fn other_transforms_are_ignored() {
    let l = lay("<div id=r style=\"width:10px;height:10px;transform:translate(10px) rotate(45deg)\"></div>");
    assert_eq!(rect(&l, "r").0, 0.0);
}

#[test]
fn transformed_ancestor_is_a_cb() {
    let l = lay("<div style=\"height:100px\"></div><div style=\"margin-left:50px;width:200px;height:100px;\
                 transform:translateZ(0)\"><div id=a style=\"position:absolute;top:0;left:0;width:10px;height:10px\">\
                 </div><div id=f style=\"position:fixed;right:0;bottom:0;width:10px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (50.0, 100.0, 10.0, 10.0));
    assert_eq!(rect(&l, "f"), (240.0, 190.0, 10.0, 10.0));
}

#[test]
fn ignored_transform_still_makes_a_cb() {
    let l = lay("<div style=\"height:100px\"></div><div style=\"margin-left:50px;width:200px;height:100px;\
                 transform:rotate(45deg)\"><div id=a style=\"position:absolute;top:0;left:0;width:10px;height:10px\">\
                 </div></div>");
    assert_eq!(rect(&l, "a"), (50.0, 100.0, 10.0, 10.0));
}

#[test]
fn transformed_cb_is_the_moved_padding_box() {
    let l = lay("<div style=\"margin-left:50px;width:200px;height:100px;transform:translate(10px,20px)\">\
                 <div id=a style=\"position:absolute;top:0;left:0;width:10px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (60.0, 20.0, 10.0, 10.0));
}

#[test]
fn fixed_without_transformed_ancestor_uses_viewport() {
    let l = lay("<div style=\"position:relative;margin:30px;width:100px;height:100px\">\
                 <div id=f style=\"position:fixed;left:0;top:0;width:10px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "f"), (0.0, 0.0, 10.0, 10.0));
}

#[test]
fn untransformed_box_is_no_cb() {
    let l = lay("<div style=\"margin:30px;transform:none\"><div id=a style=\"position:absolute;left:0;top:0\"></div></div>");
    assert_eq!(rect(&l, "a").0, 0.0);
    assert_eq!(rect(&l, "a").1, 0.0);
}

#[test]
fn huge_translate_saturates_instead_of_vanishing() {
    let l = lay("<div id=a style=\"width:10px;height:10px;transform:translateX(-3e38px) translateX(-3e38px)\"></div>");
    let x = rect(&l, "a").0;
    assert!(x.is_finite() && x < -1e6, "x = {x}");
}

fn cb200(inner: &str) -> String {
    format!("<div style=\"position:relative;width:400px;height:200px\">{inner}</div>")
}

#[test]
fn trailing_border_box_height() {
    let l = lay(&cb200("<div id=a style=\"position:absolute;top:0;height:100px;padding:10px;border:5px solid;\
                        box-sizing:border-box\"></div>"));
    assert_eq!(rect(&l, "a").3, 100.0, "border box 100: content 100 - 30 of padding and border");
}

#[test]
fn trailing_percent_min_height() {
    let l = lay(&cb200("<div id=a style=\"position:absolute;top:0;height:10px;min-height:50%\"></div>"));
    assert_eq!(rect(&l, "a").3, 100.0);
}

#[test]
fn trailing_max_height() {
    let l = lay(&cb200("<div id=a style=\"position:absolute;top:0;bottom:0;max-height:60px\"></div>"));
    assert_eq!(rect(&l, "a").3, 60.0);
}

#[test]
fn trailing_vertical_margins_with_top_and_bottom() {
    let l = lay(&cb200("<div id=a style=\"position:absolute;top:10px;bottom:20px;margin:5px 0\"></div>"));
    assert_eq!(rect(&l, "a").1, 15.0);
    assert_eq!(rect(&l, "a").3, 160.0, "200 - 10 - 20 - 10 of margins");
}

#[test]
fn trailing_bottom_alone_with_margin() {
    let l = lay(&cb200("<div id=a style=\"position:absolute;bottom:10px;margin-bottom:5px;height:20px\"></div>"));
    assert_eq!(rect(&l, "a").1, 165.0);
}

#[test]
fn relative_child_percent_top_in_stretched_absolute() {
    let l = lay(&cb200("<div style=\"position:absolute;top:0;bottom:0\">\
                        <div id=c style=\"position:relative;top:50%;height:1px\"></div></div>"));
    assert_eq!(rect(&l, "c").1, 100.0);
}

#[test]
fn absolute_child_of_translated_relative_box() {
    let l = lay("<div style=\"position:relative;width:100px;height:50px;transform:translateX(100%)\">\
                 <div id=c style=\"position:absolute;right:0;width:10px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "c").0, 190.0);
}

/// `(x, y)` of the fragments with text of the first inline content, in order.
fn text_frags(l: &Laid) -> Vec<(f32, f32)> {
    l.tree
        .inlines
        .iter()
        .flat_map(|c| &c.frags)
        .filter(|f| matches!(f.kind, nexus_layout::FragKind::Text { .. }))
        .map(|f| (f.x, f.y))
        .collect()
}

#[test]
fn relative_inline_moves_its_fragments() {
    let l = lay("<div style=\"margin:0\">a<span style=\"position:relative;top:5px;left:3px\">b</span>c</div>");
    let f = text_frags(&l);
    assert_eq!(f.len(), 3);
    assert_eq!((f[1].0 - f[0].0, f[1].1 - f[0].1), (10.0 + 3.0, 5.0));
    // The text after it does not move, the line neither.
    assert_eq!((f[2].0 - f[0].0, f[2].1 - f[0].1), (20.0, 0.0));
}

#[test]
fn relative_inline_nests_and_takes_right_and_bottom() {
    let l = lay(
        "<div>a<span style=\"position:relative;left:2px\"><b style=\"position:relative;right:5px;bottom:4px\">b</b></span></div>",
    );
    let f = text_frags(&l);
    assert_eq!((f[1].0 - f[0].0, f[1].1 - f[0].1), (10.0 + 2.0 - 5.0, -4.0));
}

#[test]
fn relative_inline_moves_atomic_child() {
    let moved = lay("<div>a<span style=\"position:relative;left:7px;top:2px\"><i id=i style=\"display:inline-block;width:5px;height:5px\"></i></span></div>");
    let plain = lay("<div>a<span><i id=i style=\"display:inline-block;width:5px;height:5px\"></i></span></div>");
    let (m, p) = (rect(&moved, "i"), rect(&plain, "i"));
    assert_eq!((m.0 - p.0, m.1 - p.1), (7.0, 2.0));
}

fn anchor_of(l: &Laid, id: &str) -> Option<nexus_layout::Anchor> {
    l.tree.box_of(el(l, id)).and_then(|b| l.tree.get(b).anchor)
}

#[test]
fn fixed_gets_an_anchor() {
    let l = lay("<div style=\"height:100px\"></div><div id=f style=\"position:fixed;top:0;left:0;height:10px\"></div><div id=s></div>");
    assert_eq!(anchor_of(&l, "f"), Some(nexus_layout::Anchor::Fixed));
    assert_eq!(anchor_of(&l, "s"), None);
}

#[test]
fn fixed_in_transformed_has_none() {
    let l = lay("<div style=\"transform:translateZ(0);height:50px\"><div id=f style=\"position:fixed;top:0;height:10px\"></div></div>");
    assert_eq!(anchor_of(&l, "f"), None);
}

#[test]
fn sticky_anchor_has_flow_and_limit() {
    let l = lay("<div style=\"height:20px\"></div><div id=p style=\"height:200px;padding:5px\"><div id=s style=\"position:sticky;top:10px;height:30px\"></div></div>");
    let Some(nexus_layout::Anchor::Sticky { top, bottom, flow, limit }) = anchor_of(&l, "s") else { panic!("no sticky anchor") };
    assert_eq!((top, bottom), (Some(10.0), None));
    assert_eq!((flow.y, flow.height), (25.0, 30.0));
    assert_eq!((limit.y, limit.height), (25.0, 200.0));
    // Without `top` or `bottom` it sticks nowhere.
    let l = lay("<div style=\"height:20px\"><div id=s style=\"position:sticky;height:5px\"></div></div>");
    assert_eq!(anchor_of(&l, "s"), None);
}

#[test]
fn nested_anchor_belongs_to_the_outer() {
    let l = lay("<div id=o style=\"position:fixed;top:0;height:50px\"><div id=i style=\"position:fixed;top:5px;height:10px\"></div></div>");
    assert_eq!(anchor_of(&l, "o"), Some(nexus_layout::Anchor::Fixed));
    assert_eq!(anchor_of(&l, "i"), None);
}

#[test]
fn percent_height_child_of_stretched_absolute_fills_it() {
    let l = lay(&cb200("<div style=\"position:absolute;top:0;bottom:0;left:0;right:0\">\
                        <div id=c style=\"height:100%\"></div></div>"));
    assert_eq!(rect(&l, "c").3, 200.0, "the stretched box's height is definite");
}

#[test]
fn percent_height_child_of_stretched_absolute_in_auto_height_box() {
    // The aspect-ratio hack: a positioned box with only padding-top, an absolute box filling it.
    let l = lay("<div style=\"width:400px\"><div style=\"position:relative;padding-top:50%\">\
                 <div style=\"position:absolute;top:0;bottom:0;left:0;right:0\">\
                 <div id=c style=\"height:100%\"></div></div></div></div>");
    assert_eq!(rect(&l, "c").3, 200.0, "50% of the 400px container");
}

/// A percentage of `top` needs a height that is known: also one given by a stretching flex container, a percentage of
/// it, or `aspect-ratio`; not one that `min-height` or the content makes. The numbers are Edge's.
#[test]
fn relative_percent_top_against_heights_from_elsewhere() {
    let top = |around: [&str; 2]| rect(&lay(&format!("{}<div id=a style=\"position:relative;top:50%;height:18px;width:30px\"></div>{}", around[0], around[1])), "a").1;
    assert_eq!(top(["<div style=\"height:40px\">", "</div>"]), 20.0);
    assert_eq!(top(["<div><span style=\"height:40px;display:inline-block\">", "</span></div>"]), 20.0);
    assert_eq!(top(["<div style=\"display:flex;height:40px\"><div style=\"width:48px\">", "</div></div>"]), 20.0);
    // The autoplay switch of a YouTube player.
    let button = "<button style=\"width:48px;border:0;padding:0;line-height:56px\"><div style=\"display:inline-block;width:100%;height:100%\">";
    assert_eq!(top([&format!("<div style=\"display:flex;height:40px\">{button}"), "</div></button></div>"]), 20.0);
    assert_eq!(top(["<div style=\"width:80px;aspect-ratio:2\">", "</div>"]), 20.0);
    assert_eq!(top(["<div><div>", "</div></div>"]), 0.0);
    assert_eq!(top(["<div style=\"min-height:40px\">", "</div>"]), 0.0);
}

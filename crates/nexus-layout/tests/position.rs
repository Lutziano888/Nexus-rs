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

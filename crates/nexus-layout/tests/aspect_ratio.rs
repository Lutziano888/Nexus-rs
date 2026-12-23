//! `aspect-ratio` (CSS Sizing 4 §4.1): an `auto` block size follows the used width divided by the ratio.

mod common;

use common::{lay, rect};

#[test]
fn block_height_follows_definite_width() {
    let l = lay("<div id=a style=\"width:200px;aspect-ratio:2/1\"></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 200.0, 100.0));
}

#[test]
fn block_height_follows_filled_width() {
    // `width: auto` in an 800 px viewport, so the content is 800 px wide.
    let l = lay("<div id=a style=\"aspect-ratio:2\"></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 800.0, 400.0));
}

#[test]
fn ratio_uses_the_content_box() {
    let l = lay("<div id=a style=\"width:100px;padding:10px;aspect-ratio:2\"></div>");
    assert_eq!(rect(&l, "a").2, 120.0, "border box width: 100 + 2 × 10");
    assert_eq!(rect(&l, "a").3, 70.0, "content height 50 + 2 × 10");
}

#[test]
fn ratio_uses_the_border_box_when_border_box_sizing() {
    let l = lay(
        "<div id=a style=\"width:100px;padding:10px;border:5px solid;box-sizing:border-box;aspect-ratio:2\"></div>",
    );
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 100.0, 50.0));
}

#[test]
fn given_height_wins() {
    let l = lay("<div id=a style=\"width:100px;height:40px;aspect-ratio:2\"></div>");
    assert_eq!(rect(&l, "a").3, 40.0);
}

#[test]
fn min_height_limits_the_ratio() {
    let l = lay("<div id=a style=\"width:100px;aspect-ratio:2;min-height:80px\"></div>");
    assert_eq!(rect(&l, "a").3, 80.0);
    let l = lay("<div id=a style=\"width:100px;aspect-ratio:2;max-height:30px\"></div>");
    assert_eq!(rect(&l, "a").3, 30.0);
}

#[test]
fn inline_block_ratio() {
    let l = lay("<div><span id=a style=\"display:inline-block;aspect-ratio:2\">ab</span></div>");
    assert_eq!((rect(&l, "a").2, rect(&l, "a").3), (20.0, 10.0));
}

#[test]
fn auto_ratio_is_auto() {
    // `auto`: the ratio is taken from the content (or the natural size), not from this property. (A ratio after
    // `auto` is dropped by the CSS parser for now, see the M11 report.)
    let l = lay("<div id=a style=\"width:100px;aspect-ratio:auto\"></div>");
    assert_eq!(rect(&l, "a").3, 0.0);
}

#[test]
fn replaced_element_ratio() {
    // No natural size: the given side and the ratio decide.
    let l = lay("<div><img id=a style=\"width:40px;aspect-ratio:2\"></div>");
    assert_eq!((rect(&l, "a").2, rect(&l, "a").3), (40.0, 20.0));
    // A natural ratio (here from an SVG `viewBox`) is used when `aspect-ratio` is absent …
    let l = lay("<div><svg id=b viewBox=\"0 0 10 20\" style=\"width:40px\"></svg></div>");
    assert_eq!((rect(&l, "b").2, rect(&l, "b").3), (40.0, 80.0));
    // … and replaced when `aspect-ratio` is given.
    let l = lay("<div><svg id=c viewBox=\"0 0 10 20\" style=\"width:40px;aspect-ratio:4\"></svg></div>");
    assert_eq!((rect(&l, "c").2, rect(&l, "c").3), (40.0, 10.0));
}

#[test]
fn replaced_element_height_given() {
    let l = lay("<div><img id=a style=\"height:40px;aspect-ratio:2\"></div>");
    assert_eq!((rect(&l, "a").2, rect(&l, "a").3), (80.0, 40.0));
}

/// The other way round: an `auto` width follows a definite height. All numbers from Edge.
#[test]
fn width_follows_a_definite_height() {
    let block = |style: &str| rect(&lay(&format!("<div id=a style=\"height:50px;aspect-ratio:2;{style}\"></div>")), "a");
    assert_eq!(block(""), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(block("margin:0 auto"), (350.0, 0.0, 100.0, 50.0));
    assert_eq!(block("float:left"), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(block("box-sizing:border-box;padding:10px 20px"), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(block("padding:10px 20px"), (0.0, 0.0, 140.0, 70.0));
    assert_eq!(block("max-width:70px"), (0.0, 0.0, 70.0, 50.0));
    assert_eq!(block("max-height:30px"), (0.0, 0.0, 60.0, 30.0));
    assert_eq!(block("min-height:80px"), (0.0, 0.0, 160.0, 80.0));
    let l = lay("<div><span id=a style=\"display:inline-block;height:50px;aspect-ratio:2\">ab</span></div>");
    assert_eq!((rect(&l, "a").2, rect(&l, "a").3), (100.0, 50.0));
    // A percentage of an `auto` height is `auto`: the height follows the width.
    let l = lay("<div><div id=a style=\"height:50%;aspect-ratio:2\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 800.0, 400.0));
}

#[test]
fn width_of_an_absolute_box_follows_its_height() {
    let abs = |style: &str| rect(&lay(&format!("<div style=\"position:relative;width:300px;height:100px\"><div id=a style=\"position:absolute;{style}\"></div></div>")), "a");
    assert_eq!(abs("height:50px;aspect-ratio:2"), (0.0, 0.0, 100.0, 50.0));
    // The preview that plays on a YouTube thumbnail.
    assert_eq!(abs("height:calc(100% + 2px);width:auto;aspect-ratio:1.5;top:-1px;left:calc(-1px*1.5)"), (-1.5, -1.0, 153.0, 102.0));
    assert_eq!(abs("top:10px;bottom:10px;aspect-ratio:2"), (0.0, 10.0, 160.0, 80.0));
    assert_eq!(abs("left:0;right:0;height:50px;aspect-ratio:2"), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(abs("right:0;height:50px;aspect-ratio:2"), (200.0, 0.0, 100.0, 50.0));
}

#[test]
fn the_width_from_the_ratio_holds_the_content() {
    let with = |style: &str| rect(&lay(&format!("<div id=a style=\"height:50px;aspect-ratio:2;{style}\"><div style=\"width:180px;height:5px\"></div></div>")), "a");
    assert_eq!(with(""), (0.0, 0.0, 180.0, 50.0));
    assert_eq!(with("overflow:hidden"), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(with("min-width:0"), (0.0, 0.0, 100.0, 50.0));
}

#[test]
fn a_flex_item_with_a_height_and_a_ratio() {
    let l = lay("<div style=\"display:flex;width:400px\"><div id=a style=\"height:50px;aspect-ratio:2\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 100.0, 50.0));
    let l = lay("<div style=\"display:flex;flex-direction:column;width:400px\"><div id=a style=\"height:50px;aspect-ratio:2\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 400.0, 50.0));
}

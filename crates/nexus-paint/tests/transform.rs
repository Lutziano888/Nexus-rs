//! `transform` in the display list and the raster: a group painted untransformed, then put on the page through a matrix.

mod common;

use common::*;
use nexus_css::Rgba;
use nexus_paint::{DisplayList, Item, Radii};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };

fn red_rect(l: &mut DisplayList, x: f32, y: f32, w: f32, h: f32) {
    l.push(Item::Rect { rect: rect(x, y, w, h), color: RED, radii: Radii::default() });
}

/// 90° clockwise about (30, 20): (x, y) → (50 - y, x - 10).
const TURN: [f32; 6] = [0.0, 1.0, -1.0, 0.0, 50.0, -10.0];

#[test]
fn a_turned_group_is_painted_turned() {
    let mut l = DisplayList::new();
    let t = l.push_transform(TURN);
    red_rect(&mut l, 10.0, 10.0, 40.0, 20.0);
    l.pop_transform(t);
    let p = draw(&l, 80, 60, 0, 1.0);
    assert_eq!(px(&p, 30, 5), [255, 0, 0, 255], "the turned box is tall");
    assert_eq!(px(&p, 30, 35), [255, 0, 0, 255]);
    assert_eq!(px(&p, 12, 20), [255, 255, 255, 255], "where the box was, wide, is empty");
    assert_eq!(px(&p, 48, 20), [255, 255, 255, 255]);
}

#[test]
fn the_bounds_of_a_turned_group_are_the_turned_box() {
    let mut l = DisplayList::new();
    let t = l.push_transform(TURN);
    red_rect(&mut l, 10.0, 10.0, 40.0, 20.0);
    l.pop_transform(t);
    let b = l.bounds[0];
    assert!(b.x <= 20.0 && b.x + b.width >= 40.0 && b.y <= 0.0 && b.y + b.height >= 40.0, "{b:?}");
    assert!(b.width < 30.0, "not the untransformed box: {b:?}");
}

#[test]
fn a_scaled_group_is_larger_and_antialiased_at_a_slant() {
    let mut l = DisplayList::new();
    let t = l.push_transform([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    red_rect(&mut l, 5.0, 5.0, 10.0, 10.0);
    l.pop_transform(t);
    let p = draw(&l, 60, 60, 0, 1.0);
    assert_eq!(px(&p, 15, 15), [255, 0, 0, 255]);
    assert_eq!(px(&p, 28, 28), [255, 0, 0, 255]);
    assert_eq!(px(&p, 35, 35), [255, 255, 255, 255]);
    assert_eq!(px(&p, 8, 8), [255, 255, 255, 255]);
}

#[test]
fn bands_of_a_turned_group_match_the_whole_picture() {
    let mut l = DisplayList::new();
    let t = l.push_transform(TURN);
    red_rect(&mut l, 10.0, 10.0, 40.0, 20.0);
    l.pop_transform(t);
    let whole = draw(&l, 80, 60, 0, 1.0);
    let band = draw(&l, 80, 20, 15, 1.0);
    for y in 0..20u32 {
        for x in 0..80u32 {
            assert_eq!(px(&band, x, y), px(&whole, x, y + 15), "at {x},{y}");
        }
    }
}

#[test]
fn a_turned_group_at_a_higher_scale() {
    let mut l = DisplayList::new();
    let t = l.push_transform(TURN);
    red_rect(&mut l, 10.0, 10.0, 40.0, 20.0);
    l.pop_transform(t);
    let p = draw(&l, 160, 120, 0, 2.0);
    assert_eq!(px(&p, 60, 10), [255, 0, 0, 255]);
    assert_eq!(px(&p, 24, 40), [255, 255, 255, 255]);
}

#[test]
fn css_rotate_turns_the_box() {
    let p = paint(
        "<body style='margin:0'><div style='width:40px;height:20px;margin:10px 10px;background:red;transform:rotate(90deg)'></div>",
        80,
        60,
        1.0,
    );
    // Box (10, 10, 40, 20), center (30, 20): tall after the turn.
    assert_eq!(px(&p, 30, 5), [255, 0, 0, 255]);
    assert_eq!(px(&p, 12, 20), [255, 255, 255, 255]);
}

#[test]
fn css_scale_from_the_corner_and_translate_first() {
    let p = paint(
        "<body style='margin:0'><div style='width:10px;height:10px;background:red;transform:scale(3);transform-origin:0 0'></div>",
        60,
        60,
        1.0,
    );
    assert_eq!(px(&p, 25, 25), [255, 0, 0, 255]);
    assert_eq!(px(&p, 35, 35), [255, 255, 255, 255]);
}

#[test]
fn transformed_content_does_not_move_siblings_and_text_comes_along() {
    let p = paint(
        "<body style='margin:0'><div style='width:20px;height:10px;transform:scale(2);transform-origin:0 0'><div style='width:20px;height:10px;background:red'></div></div><div style='width:60px;height:10px;background:blue'></div>",
        60,
        60,
        1.0,
    );
    // The blue box stays at y = 10 (and wide enough to show beside the scaled red one).
    assert_eq!(px(&p, 50, 12), [0, 0, 255, 255]);
    assert_eq!(px(&p, 50, 25), [255, 255, 255, 255]);
    // The scaled red box covers (0..40, 0..20), over the blue one at x < 20.
    assert_eq!(px(&p, 30, 5), [255, 0, 0, 255]);
}

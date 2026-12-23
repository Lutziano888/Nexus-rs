//! `filter`, `backdrop-filter`, `mix-blend-mode` and `clip-path` of a group in the raster.

mod common;

use common::*;
use nexus_css::{BlendMode, Color, FilterOpC, Rgba, F32};
use nexus_paint::{Clip, DisplayList, Effects, Item, Radii};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };
const IDENT: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn fill(l: &mut DisplayList, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
    l.push(Item::Rect { rect: rect(x, y, w, h), color, radii: Radii::default() });
}

/// A red 20 × 20 box at (10, 10) in a group with `fx`.
fn red_box(fx: Effects) -> DisplayList {
    let mut l = DisplayList::new();
    let g = l.push_group(IDENT, Some(fx));
    fill(&mut l, 10.0, 10.0, 20.0, 20.0, RED);
    l.pop_transform(g);
    l
}

fn fx() -> Effects {
    Effects::new(rect(10.0, 10.0, 20.0, 20.0))
}

fn f(v: f32) -> F32 {
    F32(v)
}

#[test]
fn color_filters() {
    let mut e = fx();
    e.filter = vec![FilterOpC::Invert(f(1.0))];
    assert_eq!(px(&draw(&red_box(e), 40, 40, 0, 1.0), 20, 20), [0, 255, 255, 255]);
    let mut e = fx();
    e.filter = vec![FilterOpC::Grayscale(f(1.0))];
    let p = px(&draw(&red_box(e), 40, 40, 0, 1.0), 20, 20);
    assert!(p[0] == p[1] && p[1] == p[2] && (50..=58).contains(&p[0]), "{p:?}");
    let mut e = fx();
    e.filter = vec![FilterOpC::Opacity(f(0.5))];
    let p = px(&draw(&red_box(e), 40, 40, 0, 1.0), 20, 20);
    assert!(p[0] == 255 && (126..=129).contains(&p[1]), "{p:?}");
    let mut e = fx();
    e.filter = vec![FilterOpC::Brightness(f(0.5))];
    let p = px(&draw(&red_box(e), 40, 40, 0, 1.0), 20, 20);
    assert!((126..=129).contains(&p[0]) && p[1] == 0, "{p:?}");
}

#[test]
fn blur_spreads_the_edge() {
    let mut e = fx();
    e.filter = vec![FilterOpC::Blur(f(3.0))];
    let p = draw(&red_box(e), 40, 40, 0, 1.0);
    assert_eq!(px(&p, 0, 0), [255, 255, 255, 255], "far outside stays white");
    let outside = px(&p, 8, 20);
    assert!(outside[0] == 255 && outside[1] < 250 && outside[1] > 100, "just outside is tinted: {outside:?}");
    let inside = px(&p, 20, 20);
    assert!(inside[1] < 40, "the middle stays red: {inside:?}");
    let edge = px(&p, 10, 20);
    assert!(edge[1] > 60 && edge[1] < 200, "the edge is half: {edge:?}");
}

#[test]
fn drop_shadow_goes_behind_the_box() {
    let mut e = fx();
    e.filter = vec![FilterOpC::DropShadow { dx: f(8.0), dy: f(0.0), blur: f(0.0), color: Color::Rgba(Rgba { r: 0, g: 0, b: 0, a: 255 }) }];
    let p = draw(&red_box(e), 50, 40, 0, 1.0);
    assert_eq!(px(&p, 20, 20), [255, 0, 0, 255], "the box over its shadow");
    assert_eq!(px(&p, 34, 20), [0, 0, 0, 255], "the shadow sticks out on the right");
    assert_eq!(px(&p, 6, 20), [255, 255, 255, 255]);
}

#[test]
fn multiply_blends_with_what_is_behind() {
    let mut l = DisplayList::new();
    fill(&mut l, 0.0, 0.0, 20.0, 40.0, BLUE);
    let mut e = fx();
    e.blend = BlendMode::Multiply;
    let g = l.push_group(IDENT, Some(e));
    fill(&mut l, 10.0, 10.0, 20.0, 20.0, RED);
    l.pop_transform(g);
    let p = draw(&l, 40, 40, 0, 1.0);
    assert_eq!(px(&p, 15, 20), [0, 0, 0, 255], "red × blue is black");
    assert_eq!(px(&p, 25, 20), [255, 0, 0, 255], "red × white is red");
    assert_eq!(px(&p, 5, 20), [0, 0, 255, 255]);
}

#[test]
fn screen_and_difference() {
    for (mode, want) in [(BlendMode::Screen, [255, 0, 255, 255]), (BlendMode::Difference, [255, 0, 255, 255])] {
        let mut l = DisplayList::new();
        fill(&mut l, 0.0, 0.0, 40.0, 40.0, BLUE);
        let mut e = fx();
        e.blend = mode;
        let g = l.push_group(IDENT, Some(e));
        fill(&mut l, 10.0, 10.0, 20.0, 20.0, RED);
        l.pop_transform(g);
        assert_eq!(px(&draw(&l, 40, 40, 0, 1.0), 20, 20), want, "{mode:?}");
    }
}

#[test]
fn clip_path_circle_and_inset_and_polygon() {
    let mut e = fx();
    e.clip = Some(Clip::Ellipse { cx: 20.0, cy: 20.0, rx: 10.0, ry: 10.0 });
    let p = draw(&red_box(e), 40, 40, 0, 1.0);
    assert_eq!(px(&p, 20, 20), [255, 0, 0, 255]);
    assert_eq!(px(&p, 11, 11), [255, 255, 255, 255], "the corner is cut away");
    let mut e = fx();
    e.clip = Some(Clip::Inset { rect: rect(15.0, 10.0, 10.0, 20.0), radius: 0.0 });
    let p = draw(&red_box(e), 40, 40, 0, 1.0);
    assert_eq!(px(&p, 20, 20), [255, 0, 0, 255]);
    assert_eq!(px(&p, 12, 20), [255, 255, 255, 255]);
    let mut e = fx();
    e.clip = Some(Clip::Polygon(vec![(10.0, 10.0), (30.0, 10.0), (10.0, 30.0)]));
    let p = draw(&red_box(e), 40, 40, 0, 1.0);
    assert_eq!(px(&p, 13, 13), [255, 0, 0, 255]);
    assert_eq!(px(&p, 27, 27), [255, 255, 255, 255], "the other half of the square is cut away");
}

#[test]
fn backdrop_blur_softens_what_is_behind() {
    let mut l = DisplayList::new();
    fill(&mut l, 0.0, 0.0, 20.0, 40.0, BLUE);
    let mut e = Effects::new(rect(5.0, 5.0, 30.0, 30.0));
    e.backdrop = vec![FilterOpC::Blur(f(4.0))];
    let g = l.push_group(IDENT, Some(e));
    l.pop_transform(g);
    let p = draw(&l, 40, 40, 0, 1.0);
    let edge = px(&p, 19, 20);
    assert!(edge[0] > 30 && edge[2] > 100 && edge[0] < 220, "the sharp edge got soft: {edge:?}");
    assert_eq!(px(&p, 2, 20), [0, 0, 255, 255], "outside the box nothing changes");
}

/// A group that is only there for its `backdrop-filter`, or whose `clip-path` cuts nothing off, needs no picture of its
/// own: it looks like its items on what is behind.
#[test]
fn a_group_that_changes_nothing_looks_like_its_items() {
    let glass = Rgba { r: 200, g: 40, b: 90, a: 130 };
    let list = |fx: Option<Effects>| {
        let mut l = DisplayList::new();
        fill(&mut l, 0.0, 0.0, 40.0, 40.0, BLUE);
        let g = fx.map(|fx| l.push_group(IDENT, Some(fx)));
        fill(&mut l, 5.0, 5.0, 20.0, 20.0, glass);
        fill(&mut l, 12.0, 12.0, 20.0, 20.0, glass);
        if let Some(g) = g {
            l.pop_transform(g);
        }
        draw(&l, 40, 40, 0, 1.0)
    };
    let expected = list(None);
    let mut backdrop = Effects::new(rect(5.0, 5.0, 30.0, 30.0));
    backdrop.backdrop = vec![FilterOpC::Blur(f(4.0))];
    let mut clip = Effects::new(rect(0.0, 0.0, 40.0, 40.0));
    clip.clip = Some(Clip::Inset { rect: rect(1.0, 5.0, 38.0, 30.0), radius: 3.0 });
    for fx in [backdrop, clip] {
        assert!(list(Some(fx.clone())).data() == expected.data(), "{fx:?}");
    }
    // One pixel less and it does cut.
    let mut clip = Effects::new(rect(0.0, 0.0, 40.0, 40.0));
    clip.clip = Some(Clip::Inset { rect: rect(6.0, 5.0, 33.0, 30.0), radius: 0.0 });
    let p = list(Some(clip));
    assert_eq!(px(&p, 5, 10), [0, 0, 255, 255]);
    assert_eq!(px(&p, 6, 10), px(&expected, 6, 10));
}

/// What is mixed with its backdrop inside such a group sees only the group.
#[test]
fn a_group_with_a_backdrop_filter_keeps_blending_inside() {
    let mut l = DisplayList::new();
    fill(&mut l, 0.0, 0.0, 40.0, 40.0, BLUE);
    let mut e = Effects::new(rect(5.0, 5.0, 30.0, 30.0));
    e.backdrop = vec![FilterOpC::Blur(f(4.0))];
    let g = l.push_group(IDENT, Some(e));
    let mut multiply = Effects::new(rect(10.0, 10.0, 10.0, 10.0));
    multiply.blend = nexus_css::BlendMode::Multiply;
    let inner = l.push_group(IDENT, Some(multiply));
    fill(&mut l, 10.0, 10.0, 10.0, 10.0, RED);
    l.pop_transform(inner);
    l.pop_transform(g);
    assert_eq!(px(&draw(&l, 40, 40, 0, 1.0), 15, 15), [255, 0, 0, 255]);
}

#[test]
fn bounds_grow_for_blur() {
    let mut e = fx();
    e.filter = vec![FilterOpC::Blur(f(4.0))];
    let l = red_box(e);
    let b = l.bounds[0];
    assert!(b.x <= 10.0 - 10.0 && b.x + b.width >= 30.0 + 10.0, "{b:?}");
}

fn page(style: &str) -> tiny_skia::Pixmap {
    paint(
        &format!("<body style='margin:0'><div style='width:40px;height:40px;background:red;margin:10px;{style}'></div>"),
        60,
        60,
        1.0,
    )
}

#[test]
fn css_filter_invert_and_grayscale() {
    assert_eq!(px(&page("filter:invert(1)"), 30, 30), [0, 255, 255, 255]);
    let p = px(&page("filter:grayscale(100%)"), 30, 30);
    assert!(p[0] == p[1] && p[1] == p[2] && p[0] > 40 && p[0] < 70, "{p:?}");
    assert_eq!(px(&page("filter:none"), 30, 30), [255, 0, 0, 255]);
}

#[test]
fn css_clip_path_circle() {
    let p = page("clip-path:circle(50%)");
    assert_eq!(px(&p, 30, 30), [255, 0, 0, 255]);
    assert_eq!(px(&p, 11, 11), [255, 255, 255, 255], "corner cut off");
    let p = page("clip-path:inset(10px)");
    assert_eq!(px(&p, 30, 30), [255, 0, 0, 255]);
    assert_eq!(px(&p, 12, 30), [255, 255, 255, 255]);
}

#[test]
fn css_mix_blend_mode_multiply_over_blue() {
    let p = paint(
        "<body style='margin:0'><div style='position:absolute;left:0;top:0;width:30px;height:60px;background:blue'></div><div style='position:absolute;left:10px;top:10px;width:40px;height:40px;background:red;mix-blend-mode:multiply'></div>",
        60,
        60,
        1.0,
    );
    assert_eq!(px(&p, 20, 30), [0, 0, 0, 255]);
    assert_eq!(px(&p, 40, 30), [255, 0, 0, 255]);
}

#[test]
fn css_backdrop_filter_blur_is_painted_behind_the_box_content() {
    let p = paint(
        "<body style='margin:0'><div style='position:absolute;left:0;top:0;width:30px;height:60px;background:blue'></div><div style='position:absolute;left:10px;top:10px;width:40px;height:40px;backdrop-filter:blur(4px)'></div>",
        60,
        60,
        1.0,
    );
    let edge = px(&p, 29, 30);
    assert!(edge[0] > 20 && edge[2] > 60, "{edge:?}");
}

#[test]
fn a_backdrop_blur_reads_only_what_is_behind_the_box() {
    // As in Chrome, nothing beside the box bleeds into it.
    let mut l = DisplayList::new();
    fill(&mut l, 0.0, 0.0, 40.0, 40.0, BLUE);
    fill(&mut l, 10.0, 10.0, 20.0, 20.0, RED);
    let mut e = Effects::new(rect(10.0, 10.0, 20.0, 20.0));
    e.backdrop = vec![FilterOpC::Blur(f(6.0))];
    let g = l.push_group(IDENT, Some(e));
    l.pop_transform(g);
    let p = draw(&l, 40, 40, 0, 1.0);
    for (x, y) in [(10, 10), (29, 20), (20, 29), (20, 20)] {
        assert_eq!(px(&p, x, y), [255, 0, 0, 255], "{x} {y}");
    }
}

#[test]
fn clip_cuts_positioned_boxes() {
    // 40 x 40 px at 10, 10; the four lengths are measured from the top left corner.
    let red = |p: &tiny_skia::Pixmap, x: u32, y: u32| px(p, x, y) == [255, 0, 0, 255];
    let p = page("position:absolute;left:0;top:0;clip:rect(5px, 30px, auto, 10px)");
    assert!(red(&p, 21, 16) && red(&p, 39, 48), "inside");
    assert!(!red(&p, 19, 30) && !red(&p, 41, 30) && !red(&p, 30, 14), "outside");
    let p = page("position:absolute;left:0;top:0;clip:rect(1px 1px 1px 1px)");
    assert!((0..60).all(|v| !red(&p, v, v)), "cut to nothing");
    let p = page("clip:rect(1px,1px,1px,1px)");
    assert!(red(&p, 30, 30), "only positioned boxes");
}

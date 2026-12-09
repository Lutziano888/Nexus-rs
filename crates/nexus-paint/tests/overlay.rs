mod common;

use common::*;
use nexus_paint::{Frame, Item};
use nexus_text::{GlyphCache, DEFAULT_GLYPH_BUDGET};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn has_color(list: &nexus_paint::DisplayList, c: [u8; 4]) -> bool {
    list.items.iter().any(|i| matches!(i, Item::Rect { color, .. } if [color.r, color.g, color.b, color.a] == c))
}

const FIXED_PAGE: &str = "<div style=\"height:2000px;background:#00f\"></div>\
     <div style=\"position:fixed;top:0;left:0;width:30px;height:10px;background:#f00\"></div>";

#[test]
fn fixed_subtree_goes_to_an_overlay() {
    let (list, _) = build(FIXED_PAGE, 100.0, 100.0);
    assert_eq!(list.overlays.len(), 1);
    assert!(has_color(&list.overlays[0].list, RED));
    assert!(!has_color(&list, RED), "the page list does not paint it");
    assert!(has_color(&list, BLUE));
}

#[test]
fn no_overlays_without_anchors() {
    let (list, _) = build("<div style=\"height:50px;background:#00f;position:relative\"></div>", 100.0, 100.0);
    assert!(list.overlays.is_empty());
}

#[test]
fn overlays_keep_their_order() {
    let (list, _) = build(
        "<div style=\"position:fixed;top:0;height:5px;width:5px;background:#f00\"></div>\
         <div style=\"position:fixed;top:10px;height:5px;width:5px;background:#00f\"></div>",
        100.0,
        100.0,
    );
    assert_eq!(list.overlays.len(), 2);
    assert!(has_color(&list.overlays[0].list, RED) && has_color(&list.overlays[1].list, BLUE));
}

#[test]
fn extent_ignores_fixed_boxes() {
    let (list, _) = build(
        "<div style=\"height:300px\"></div><div style=\"position:fixed;top:5000px;height:50px;width:50px;background:#f00\"></div>",
        100.0,
        100.0,
    );
    assert_eq!(list.extent.height, 300.0);
}

fn frame_px(f: &Frame, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * f.width() + x) * 4) as usize;
    f.rgba()[i..i + 4].try_into().unwrap()
}

fn render(html: &str, scrolls: &[f32]) -> Vec<Frame> {
    let (list, fonts) = build(html, 100.0, 100.0);
    let mut frame = Frame::new(100, 100, 1.0).unwrap();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    scrolls
        .iter()
        .map(|&s| {
            frame.render(&list, s, &fonts, &mut glyphs);
            // A copy of the state after this render.
            let mut copy = Frame::new(100, 100, 1.0).unwrap();
            copy.render(&list, s, &fonts, &mut glyphs);
            copy
        })
        .collect()
}

#[test]
fn fixed_overlay_stays_at_the_top() {
    for f in render(FIXED_PAGE, &[0.0, 300.0, 1234.5]) {
        assert_eq!(frame_px(&f, 5, 5), RED);
        assert_eq!(frame_px(&f, 5, 50), BLUE);
        assert_eq!(frame_px(&f, 50, 5), BLUE);
    }
}

#[test]
fn fixed_overlay_leaves_no_trail() {
    // The same frame scrolled down and back: its shifted rows hold only page pixels.
    let (list, fonts) = build(FIXED_PAGE, 100.0, 100.0);
    let mut frame = Frame::new(100, 100, 1.0).unwrap();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    for s in [0.0, 5.0, 40.0, 3.0, 0.0] {
        let stats = frame.render(&list, s, &fonts, &mut glyphs);
        assert_eq!(frame_px(&frame, 5, 5), RED, "scroll {s}");
        assert_eq!(frame_px(&frame, 5, 12), BLUE, "scroll {s}");
        assert_eq!(frame_px(&frame, 5, 60), BLUE, "scroll {s}");
        // After the first one only an exposed band of the page is painted, not the whole frame.
        if s == 5.0 {
            assert!(!stats.full);
        }
    }
}

#[test]
fn sticky_overlay_moves_with_its_parent() {
    let html = "<div style=\"height:50px\"></div><div style=\"height:500px;background:#00f\">\
                <div style=\"position:sticky;top:0;height:10px;width:30px;background:#f00\"></div></div>";
    let frames = render(html, &[0.0, 20.0, 100.0, 600.0]);
    // In place, then scrolling up, then stuck at the top, then gone with the bottom of its parent (at 540..550).
    assert_eq!(frame_px(&frames[0], 5, 55), RED);
    assert_eq!(frame_px(&frames[1], 5, 35), RED);
    assert_eq!(frame_px(&frames[2], 5, 5), RED);
    assert_ne!(frame_px(&frames[3], 5, 5), RED);
}

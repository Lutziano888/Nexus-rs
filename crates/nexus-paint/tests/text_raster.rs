mod common;

use common::*;
use nexus_css::Rgba;
use nexus_paint::{render, snap, Deco, DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::{FaceId, GlyphCache, DEFAULT_GLYPH_BUDGET};
use tiny_skia::{Color, Pixmap};

fn face() -> FaceId {
    loaded_fonts().1
}

fn glyph(id: u16, x: f32) -> PlacedGlyph {
    PlacedGlyph { id, x, y: 0.0 }
}

fn fill(r: nexus_layout::Rect, color: Rgba) -> Item {
    Item::Rect { rect: r, color, radii: Radii::default() }
}

fn text_list(x: f32, color: Rgba) -> DisplayList {
    let mut l = DisplayList::new();
    l.push_text(x, 20.0, face(), 10.0, color, &[glyph(66, 0.0), glyph(67, 10.0)]);
    l
}

fn v(p: &Pixmap, x: u32, y: u32) -> u8 {
    px(p, x, y)[0]
}

#[test]
fn dotted_decoration_has_gaps() {
    use nexus_paint::DecoStyle;
    let list = |style| {
        let mut l = DisplayList::new();
        l.push(Item::Decoration {
            kind: Deco::Underline,
            style,
            thickness: 4.0,
            offset: 0.0,
            x: 0.0,
            width: 40.0,
            baseline: 20.0,
            ascent: 8.0,
            font_size: 10.0,
            color: BLACK,
        });
        l
    };
    let covered = |p: &Pixmap| (0..40).filter(|&x| px(p, x, 23) != WHITE_PX).count();
    let p = draw(&list(DecoStyle::Dotted), 60, 40, 0, 1.0);
    let dotted = covered(&p);
    let p = draw(&list(DecoStyle::Solid), 60, 40, 0, 1.0);
    let solid = covered(&p);
    assert!(dotted > 0 && dotted < solid, "dotted {dotted}, solid {solid}");
}

#[test]
fn glyphs_land_on_their_boxes() {
    let p = draw(&text_list(10.0, BLACK), 60, 30, 0, 1.0);
    for (x, y) in [(11, 13), (18, 19), (21, 15)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x}, {y})");
    }
    for (x, y) in [(10, 15), (19, 15), (11, 12), (11, 20)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x}, {y})");
    }
}

#[test]
fn subpixel_text_position() {
    let p = draw(&text_list(10.25, BLACK), 60, 30, 0, 1.0);
    let (a, b) = (v(&p, 11, 15), v(&p, 19, 15));
    assert!((40..=90).contains(&a), "{a}");
    assert!((170..=215).contains(&b), "{b}");
}

#[test]
fn text_scales_with_hidpi() {
    let p = draw(&text_list(10.0, BLACK), 120, 60, 0, 2.0);
    for (x, y) in [(22, 26), (37, 39)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x}, {y})");
    }
    for (x, y) in [(21, 30), (38, 30), (22, 25)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x}, {y})");
    }
}

#[test]
fn text_color_alpha_blends() {
    let p = draw(&text_list(10.0, Rgba { r: 0, g: 0, b: 0, a: 128 }), 60, 30, 0, 1.0);
    let a = v(&p, 11, 15);
    assert!((126..=128).contains(&a), "{a}");
}

fn deco(kind: Deco, baseline: f32, ascent: f32, font_size: f32) -> DisplayList {
    let mut l = DisplayList::new();
    let d = Item::Decoration {
        kind,
        style: nexus_paint::DecoStyle::Solid,
        thickness: (font_size / 10.0).max(1.0),
        offset: 0.0,
        x: 0.0,
        width: 30.0,
        baseline,
        ascent,
        font_size,
        color: BLACK,
    };
    l.push(d);
    l
}

/// The rows of column 5 that are black, as (first, last).
fn rows(l: &DisplayList, h: u32, scale: f32) -> (u32, u32) {
    let p = draw(l, 40, h, 0, scale);
    let black: Vec<u32> = (0..h).filter(|&y| px(&p, 5, y) == BLACK_PX).collect();
    assert!(!black.is_empty(), "no line");
    let (a, b) = (black[0], *black.last().unwrap());
    assert_eq!(black.len() as u32, b - a + 1, "{black:?}");
    (a, b)
}

#[test]
fn underline_geometry() {
    let p = draw(&deco(Deco::Underline, 8.0, 8.0, 10.0), 40, 20, 0, 1.0);
    for x in 0..30 {
        assert_eq!(px(&p, x, 9), BLACK_PX, "x {x}");
    }
    assert_eq!(px(&p, 30, 9), WHITE_PX);
    assert_eq!(px(&p, 5, 8), WHITE_PX);
    assert_eq!(px(&p, 5, 10), WHITE_PX);
    assert_eq!(rows(&deco(Deco::Underline, 16.0, 16.0, 20.0), 40, 1.0), (17, 18));
    assert_eq!(rows(&deco(Deco::Underline, 26.0, 26.0, 32.0), 40, 1.0), (28, 30));
    assert_eq!(rows(&deco(Deco::Underline, 14.0, 14.0, 16.0), 50, 2.0), (30, 32));
}

#[test]
fn overline_and_line_through_geometry() {
    assert_eq!(rows(&deco(Deco::Overline, 28.0, 8.0, 10.0), 40, 1.0), (19, 19));
    assert_eq!(rows(&deco(Deco::Overline, 46.0, 26.0, 32.0), 60, 1.0), (17, 19));
    assert_eq!(rows(&deco(Deco::LineThrough, 8.0, 8.0, 10.0), 40, 1.0), (5, 5));
    assert_eq!(rows(&deco(Deco::LineThrough, 26.0, 26.0, 32.0), 40, 1.0), (16, 18));
}

#[test]
fn opacity_groups_composite_once() {
    let mut l = DisplayList::new();
    let g = l.push_opacity(0.5);
    l.push(fill(rect(0.0, 0.0, 20.0, 10.0), BLACK));
    l.push(fill(rect(10.0, 0.0, 20.0, 10.0), BLACK));
    l.pop_opacity(g);
    let (p, stats) = draw_stats(&l, 40, 10, 0, 1.0);
    for x in [5, 15, 25] {
        let a = v(&p, x, 5);
        assert!((126..=128).contains(&a), "x {x}: {a}");
    }
    assert_eq!(v(&p, 35, 5), 255);
    assert_eq!(stats.max_layers, 1);
}

#[test]
fn nested_opacity_is_capped() {
    let mut l = DisplayList::new();
    let pushes: Vec<usize> = (0..5000).map(|_| l.push_opacity(0.99)).collect();
    l.push(fill(rect(0.0, 0.0, 10.0, 10.0), BLACK));
    for &g in pushes.iter().rev() {
        l.pop_opacity(g);
    }
    let (p, stats) = draw_stats(&l, 20, 20, 0, 1.0);
    assert!(stats.max_layers <= 8, "{}", stats.max_layers);
    assert!(stats.max_layers >= 1);
    // 0.99^5000 is nothing: the rect is invisible. Without the alpha multiplier the 8 layers alone
    // would leave 0.99^8 = 92% black here.
    assert!(px(&p, 5, 5)[0] >= 250, "{:?}", px(&p, 5, 5));
    assert_eq!(px(&p, 15, 15), WHITE_PX);
}

#[test]
fn huge_glyphs_use_paths() {
    let mut l = DisplayList::new();
    l.push_text(0.0, 500.0, face(), 600.0, BLACK, &[glyph(66, 0.0)]);
    let (fonts, _) = loaded_fonts();
    let mut cache = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut p = Pixmap::new(1000, 1000).unwrap();
    p.fill(Color::WHITE);
    render(&l, &mut p.as_mut(), 0, 1.0, &fonts, &mut cache);
    assert_eq!(cache.bytes(), 0);
    for (x, y) in [(60, 80), (539, 499)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x}, {y})");
    }
    for (x, y) in [(59, 300), (300, 500)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x}, {y})");
    }

    let mut l = DisplayList::new();
    l.push_text(0.0, 9000.0, face(), 10000.0, BLACK, &[glyph(66, 0.0)]);
    let mut cache = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut p = Pixmap::new(100, 100).unwrap();
    p.fill(Color::WHITE);
    render(&l, &mut p.as_mut(), 8900, 1.0, &fonts, &mut cache);
    assert_eq!(cache.bytes(), 0);
    // The box covers x 1000.. at this size: nothing of it in the window, and nothing broke.
    assert_eq!(px(&p, 50, 50), WHITE_PX);

    let mut l = DisplayList::new();
    l.push_text(-2000.0, 9000.0, face(), 10000.0, BLACK, &[glyph(66, 0.0)]);
    let mut p = Pixmap::new(100, 100).unwrap();
    p.fill(Color::WHITE);
    render(&l, &mut p.as_mut(), 8900, 1.0, &fonts, &mut cache);
    assert_eq!(cache.bytes(), 0);
    assert_eq!(px(&p, 50, 50), BLACK_PX);
}

#[test]
fn missing_glyphs_are_skipped() {
    let mut l = DisplayList::new();
    l.push_text(10.0, 20.0, face(), 10.0, BLACK, &[glyph(60000, 0.0), glyph(1, 10.0)]);
    let p = draw(&l, 60, 30, 0, 1.0);
    assert!(all_px(&p, WHITE_PX));
}

fn sample() -> DisplayList {
    let mut l = DisplayList::new();
    let f = face();
    l.push(fill(rect(2.0, 3.0, 100.0, 40.0), Rgba { r: 200, g: 220, b: 255, a: 255 }));
    l.push_text(5.25, 20.0, f, 10.0, BLACK, &[glyph(66, 0.0), glyph(67, 10.0), glyph(66, 20.5)]);
    l.push_text(5.0, 40.5, f, 13.3, RED, &[glyph(66, 0.0), glyph(67, 14.0)]);
    l.push_text(8.0, 90.0, f, 600.0, Rgba { r: 0, g: 0, b: 255, a: 128 }, &[glyph(66, 0.0)]);
    for (i, kind) in [Deco::Underline, Deco::Overline, Deco::LineThrough].into_iter().enumerate() {
        let y = 60.0 + i as f32 * 12.3;
        let d = Item::Decoration {
            kind,
            style: nexus_paint::DecoStyle::Solid,
            thickness: 1.1,
            offset: 0.0,
            x: 3.3,
            width: 40.4,
            baseline: y,
            ascent: 8.0,
            font_size: 11.0,
            color: GREEN,
        };
        l.push(d);
    }
    let g = l.push_opacity(0.4);
    l.push(fill(rect(20.0, 30.0, 60.0, 50.0), BLACK));
    l.push_text(25.0, 70.0, f, 10.0, WHITE, &[glyph(66, 0.0), glyph(67, 10.0)]);
    let g2 = l.push_opacity(0.5);
    l.push(fill(rect(50.5, 40.0, 40.0, 60.0), RED));
    l.push(Item::Decoration {
        kind: Deco::Underline,
        style: nexus_paint::DecoStyle::Solid,
        thickness: 1.0,
        offset: 0.0,
        x: 30.0,
        width: 50.0,
        baseline: 95.0,
        ascent: 8.0,
        font_size: 10.0,
        color: BLACK,
    });
    l.pop_opacity(g2);
    l.pop_opacity(g);
    l
}

#[test]
fn bands_match_full_render() {
    let l = sample();
    for scale in [1.0, 1.5, 2.0] {
        let h = snap(110.0, scale) as u32;
        let full = draw(&l, 120, h, 0, scale);
        assert!(!all_px(&full, WHITE_PX));
        for band in [1, 7, 50] {
            let mut top = 0;
            while top < h {
                let rows = band.min(h - top);
                let p = draw(&l, 120, rows, top as i32, scale);
                let at = (top * 120 * 4) as usize;
                let expected = &full.data()[at..at + p.data().len()];
                assert!(p.data() == expected, "scale {scale}, band {band}, top {top}");
                top += rows;
            }
        }
    }
}

#[test]
fn deep_groups_beyond_the_layer_cap_multiply_alpha() {
    // 10 nested groups of 0.8 around a black rect: 8 layers, the last two multiplied into the
    // color (alpha 0.64). Composited through the 8 layers: 0.8^10 = 0.107 black over white =
    // 255 · (1 − 0.107) = 227.6. Without the multiplier it would be 0.8^8 = 0.168 -> 212.
    let mut l = DisplayList::new();
    let g: Vec<usize> = (0..10).map(|_| l.push_opacity(0.8)).collect();
    l.push(fill(rect(0.0, 0.0, 10.0, 10.0), BLACK));
    for &x in g.iter().rev() {
        l.pop_opacity(x);
    }
    let (p, stats) = draw_stats(&l, 20, 20, 0, 1.0);
    assert_eq!(stats.max_layers, 8);
    let a = v(&p, 5, 5);
    assert!((224..=231).contains(&a), "{a}");
    assert_eq!(v(&p, 15, 15), 255);
}

#[test]
fn bad_group_alpha_skips_or_clamps() {
    for alpha in [f32::NAN, f32::NEG_INFINITY, -1.0, 0.0] {
        let mut l = DisplayList::new();
        l.push(fill(rect(0.0, 0.0, 5.0, 5.0), BLACK));
        // Built by hand: `push_opacity` would clean the alpha already.
        l.items.push(Item::PushOpacity { alpha, end: 3 });
        l.bounds.push(rect(0.0, 0.0, 10.0, 10.0));
        l.push(fill(rect(0.0, 0.0, 10.0, 10.0), RED));
        l.items.push(Item::PopOpacity);
        l.bounds.push(rect(0.0, 0.0, 10.0, 10.0));
        let (p, stats) = draw_stats(&l, 20, 20, 0, 1.0);
        assert_eq!(px(&p, 7, 7), WHITE_PX, "alpha {alpha}");
        assert_eq!(px(&p, 2, 2), BLACK_PX);
        assert_eq!(stats.max_layers, 0);
    }
    for alpha in [f32::INFINITY, 7.0] {
        let mut l = DisplayList::new();
        l.items.push(Item::PushOpacity { alpha, end: 2 });
        l.bounds.push(rect(0.0, 0.0, 10.0, 10.0));
        l.push(fill(rect(0.0, 0.0, 10.0, 10.0), RED));
        l.items.push(Item::PopOpacity);
        l.bounds.push(rect(0.0, 0.0, 10.0, 10.0));
        let p = draw(&l, 20, 20, 0, 1.0);
        // +inf is not finite: skipped; 7 is 1: painted.
        assert_eq!(px(&p, 5, 5), if alpha.is_finite() { [255, 0, 0, 255] } else { WHITE_PX }, "alpha {alpha}");
    }
}

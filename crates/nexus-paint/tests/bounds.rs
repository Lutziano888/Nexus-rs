//! `DisplayList::bounds` contract: every pixel an item paints lies inside its bounds (snapped to device
//! px, plus the 2 px margin of a group's layer). Band culling and opacity groups rely on it.

mod common;

use common::*;
use nexus_css::BorderStyle;
use nexus_paint::{snap, Deco, DisplayList, Item, PlacedGlyph, Radii};
use tiny_skia::Pixmap;

fn glyph(id: u16, x: f32, y: f32) -> PlacedGlyph {
    PlacedGlyph { id, x, y }
}

/// The box (x0, y0, x1, y1) of the pixels that are not white, `None` if there are none.
fn painted(p: &Pixmap) -> Option<[i64; 4]> {
    let w = p.width() as usize;
    let mut b: Option<[i64; 4]> = None;
    for (i, c) in p.data().chunks_exact(4).enumerate() {
        if c != WHITE_PX {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            b = Some(b.map_or([x, y, x + 1, y + 1], |b| [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]));
        }
    }
    b
}

/// The union of the bounds of the items of `list`, in device px, with a margin of 2 px.
fn bounds_px(list: &DisplayList, scale: f32) -> [i64; 4] {
    let mut u = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
    for (item, b) in list.items.iter().zip(&list.bounds) {
        if matches!(item, Item::PushOpacity { .. } | Item::PopOpacity) {
            continue;
        }
        let e = [snap(b.x, scale), snap(b.y, scale), snap(b.x + b.width, scale), snap(b.y + b.height, scale)];
        u = [u[0].min(e[0] as i64 - 2), u[1].min(e[1] as i64 - 2), u[2].max(e[2] as i64 + 2), u[3].max(e[3] as i64 + 2)];
    }
    u
}

fn max_diff(a: &Pixmap, b: &Pixmap) -> u8 {
    a.data().iter().zip(b.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

/// Paints `list` alone into a `w` × `h` pixmap and checks that no painted pixel is outside the bounds; then paints
/// it inside an opacity group (alpha 0.999, which rounds to 1 when compositing) and checks that the image is the same.
fn contained(name: &str, list: &DisplayList, w: u32, h: u32, scale: f32) {
    let p = draw(list, w, h, 0, scale);
    let b = painted(&p).unwrap_or_else(|| panic!("{name}: paints nothing"));
    let u = bounds_px(list, scale);
    assert!(
        b[0] >= u[0] && b[1] >= u[1] && b[2] <= u[2] && b[3] <= u[3],
        "{name} (scale {scale}): painted {b:?} is outside the bounds {u:?}"
    );
    let mut g = DisplayList::new();
    let push = g.push_opacity(0.999);
    for item in &list.items {
        match item {
            Item::Text { x, y, face, size, color, glyphs } => {
                let placed = list.glyphs[glyphs.start as usize..glyphs.end as usize].to_vec();
                g.push_text(*x, *y, *face, *size, *color, &placed);
            }
            other => g.push(other.clone()),
        }
    }
    g.pop_opacity(push);
    let q = draw(&g, w, h, 0, scale);
    assert!(max_diff(&p, &q) <= 3, "{name} (scale {scale}): the group image differs from the plain one");
}

const STYLES: [BorderStyle; 8] = [
    BorderStyle::Solid,
    BorderStyle::Dashed,
    BorderStyle::Dotted,
    BorderStyle::Double,
    BorderStyle::Groove,
    BorderStyle::Ridge,
    BorderStyle::Inset,
    BorderStyle::Outset,
];

#[test]
fn rects_stay_in_bounds() {
    for scale in [1.0f32, 1.5, 2.0] {
        for r in [Radii::default(), Radii([[9.0, 6.0]; 4]), Radii([[30.0, 30.0]; 4])] {
            let mut l = DisplayList::new();
            l.push(Item::Rect { rect: rect(40.3, 30.6, 50.4, 41.2), color: BLACK, radii: r });
            contained("rect", &l, 200, 160, scale);
        }
    }
}

#[test]
fn borders_stay_in_bounds() {
    for scale in [0.5f32, 1.0, 1.5, 2.0] {
        for style in STYLES {
            for radii in [Radii::default(), Radii([[12.0, 9.0]; 4])] {
                for width in [1.0f32, 3.0, 6.0] {
                    let mut l = DisplayList::new();
                    let colors = [BLACK, RED, GRAY, BLUE];
                    l.push(Item::Border {
                        rect: rect(30.4, 20.7, 70.3, 50.6),
                        widths: [width; 4],
                        styles: [style; 4],
                        colors,
                        radii,
                    });
                    contained(&format!("border {style:?} w{width}"), &l, 160, 120, scale);
                    // Different widths and styles per side.
                    let mut l = DisplayList::new();
                    l.push(Item::Border {
                        rect: rect(30.4, 20.7, 70.3, 50.6),
                        widths: [width, width + 2.0, 0.0, 1.0],
                        styles: [style, BorderStyle::Solid, BorderStyle::None, style],
                        colors,
                        radii,
                    });
                    contained(&format!("mixed border {style:?} w{width}"), &l, 160, 120, scale);
                }
            }
        }
    }
}

#[test]
fn text_stays_in_bounds() {
    let (_, face) = loaded_fonts();
    for scale in [1.0f32, 2.0] {
        for size in [7.0f32, 10.0, 13.3, 40.0, 150.0] {
            let mut l = DisplayList::new();
            let y = 250.0;
            l.push_text(60.3, y, face, size, BLACK, &[glyph(66, 0.0, 0.0), glyph(67, size * 1.1 + 0.4, -3.0), glyph(68, size * 2.3, 2.0)]);
            let w = ((60.3 + size * 4.0) * scale) as u32 + 80;
            contained(&format!("text {size}"), &l, w.max(200), (300.0 * scale) as u32, scale);
        }
    }
}

#[test]
fn huge_text_stays_in_bounds() {
    let (_, face) = loaded_fonts();
    // Above 512 device px: filled from the outline.
    for (size, scale) in [(600.0f32, 1.0f32), (300.0, 2.0)] {
        let mut l = DisplayList::new();
        l.push_text(100.0, 700.0, face, size, BLACK, &[glyph(66, 0.0, 0.0), glyph(67, size * 0.9, 0.0)]);
        let w = ((100.0 + size * 2.5) * scale) as u32;
        contained(&format!("huge text {size}"), &l, w, (800.0 * scale) as u32, scale);
    }
}

#[test]
fn decorations_stay_in_bounds() {
    let kinds = [Deco::Underline, Deco::Overline, Deco::LineThrough];
    // (ascent, font size): the ascent above and below the font size, as of Segoe UI or CJK UI fonts.
    for (ascent, size) in [(8.0f32, 10.0f32), (17.0, 16.0), (35.0, 32.0), (60.0, 20.0), (3.0, 40.0), (0.0, 12.0), (-5.0, 12.0)] {
        for scale in [0.5f32, 1.0, 1.5, 2.0, 4.0] {
            for kind in kinds {
                let mut l = DisplayList::new();
                let deco = Item::Decoration {
                    kind,
                    style: nexus_paint::DecoStyle::Solid,
                    thickness: (size / 10.0).max(1.0),
                    offset: 0.0,
                    x: 20.3,
                    width: 40.0,
                    baseline: 100.4,
                    ascent,
                    font_size: size,
                    color: BLACK,
                };
                l.push(deco);
                let (w, h) = (90.0 * scale, 160.0 * scale);
                // The line may lie above the pixmap for a negative ascent; the check needs something painted.
                if ascent < 0.0 && kind == Deco::Overline {
                    continue;
                }
                contained(&format!("{kind:?} asc {ascent} size {size}"), &l, w as u32, h as u32, scale);
            }
        }
    }
}

// The three probe scenarios of the review: an overline above `baseline - font_size`.

fn overline(baseline: f32, ascent: f32, size: f32) -> Item {
    Item::Decoration {
        kind: Deco::Overline,
        style: nexus_paint::DecoStyle::Solid,
        thickness: (size / 10.0).max(1.0),
        offset: 0.0,
        x: 0.0,
        width: 30.0,
        baseline,
        ascent,
        font_size: size,
        color: BLACK,
    }
}

fn rows_of(p: &Pixmap, x: u32) -> Vec<u32> {
    (0..p.height()).filter(|&y| px(p, x, y) != WHITE_PX).collect()
}

/// Band culling must not drop an item whose pixels are in the band.
#[test]
fn band_keeps_overline_above_the_font_size() {
    let mut l = DisplayList::new();
    l.push(overline(50.0, 17.0, 16.0));
    let full = draw(&l, 40, 100, 0, 1.0);
    assert_eq!(rows_of(&full, 5), vec![32]);
    for top in 0..100 {
        let band = draw(&l, 40, 1, top, 1.0);
        let want = if top == 32 { BLACK_PX } else { WHITE_PX };
        assert_eq!(px(&band, 5, 0), want, "band at row {top}");
    }
}

/// An opacity group must not cut off an item whose pixels are above its bounds.
#[test]
fn group_keeps_overline_above_the_font_size() {
    let mut plain = DisplayList::new();
    plain.push(overline(60.0, 35.0, 32.0));
    let rows = rows_of(&draw(&plain, 40, 100, 0, 1.0), 5);
    assert_eq!(rows, vec![22, 23, 24]);
    let mut g = DisplayList::new();
    let push = g.push_opacity(0.5);
    g.push(overline(60.0, 35.0, 32.0));
    g.pop_opacity(push);
    let p = draw(&g, 40, 100, 0, 1.0);
    assert_eq!(rows_of(&p, 5), rows, "rows painted inside the group");
    assert!((120..=135).contains(&px(&p, 5, 23)[0]), "{:?}", px(&p, 5, 23));
}

/// A later group must not show what an earlier group left in the pooled layer.
#[test]
fn no_ghost_of_an_earlier_group() {
    let mut l = DisplayList::new();
    let a = l.push_opacity(0.5);
    l.push(overline(60.0, 35.0, 32.0));
    l.pop_opacity(a);
    // Covers the first group's pixels (rows 22 to 24).
    l.push(Item::Rect { rect: rect(0.0, 18.0, 40.0, 12.0), color: WHITE, radii: Radii::default() });
    // A second group whose rect spans rows 22 to 24 but paints nothing there.
    let b = l.push_opacity(0.5);
    l.push(Item::Rect { rect: rect(0.0, 10.0, 30.0, 2.0), color: RED, radii: Radii::default() });
    l.push(Item::Rect { rect: rect(0.0, 40.0, 30.0, 2.0), color: RED, radii: Radii::default() });
    l.pop_opacity(b);
    let p = draw(&l, 40, 100, 0, 1.0);
    assert_eq!(rows_of(&p, 5), vec![10, 11, 40, 41]);
}

/// The rasterizer paints a glyph up to 2 em beside its origin (its `near` test): the bounds say the same.
#[test]
fn text_bounds_match_the_glyph_margins() {
    let (_, face) = loaded_fonts();
    let mut l = DisplayList::new();
    l.push_text(100.0, 50.0, face, 10.0, BLACK, &[glyph(66, 0.0, 0.0), glyph(67, 10.0, 0.0)]);
    let b = l.bounds[0];
    assert_eq!((b.x, b.x + b.width), (80.0, 130.0));
    assert_eq!((b.y, b.y + b.height), (30.0, 60.0));
}

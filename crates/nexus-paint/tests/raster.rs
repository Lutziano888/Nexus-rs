mod common;

use common::*;
use nexus_css::{BorderStyle, Rgba};
use nexus_layout::Rect;
use nexus_paint::{snap, Deco, DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::Family;

fn fill(r: Rect, color: Rgba) -> Item {
    Item::Rect { rect: r, color, radii: Radii::default() }
}

fn rounded(r: Rect, color: Rgba, rx: f32, ry: f32) -> Item {
    Item::Rect { rect: r, color, radii: Radii([[rx, ry]; 4]) }
}

fn border(r: Rect, w: f32, style: BorderStyle, color: Rgba) -> Item {
    Item::Border { rect: r, widths: [w; 4], styles: [style; 4], colors: [color; 4], radii: Radii::default() }
}

fn list(items: Vec<Item>) -> DisplayList {
    let mut l = DisplayList::new();
    for item in items {
        l.push(item);
    }
    l
}

/// The runs of pixels in row `y` whose red channel is below 128, as (start, length).
fn dark_runs(p: &tiny_skia::Pixmap, y: u32) -> Vec<(u32, u32)> {
    let mut runs = Vec::new();
    let mut start = None;
    for x in 0..=p.width() {
        let dark = x < p.width() && px(p, x, y)[0] < 128;
        match (dark, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                runs.push((s, x - s));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

#[test]
fn rect_edges_snap_to_device_pixels() {
    let l = list(vec![fill(rect(10.0, 280.0, 30.4, 10.6), BLACK), fill(rect(60.5, 280.5, 20.0, 10.0), BLACK)]);
    let p = draw(&l, 100, 300, 0, 1.0);
    assert_eq!(px(&p, 10, 280), BLACK_PX);
    assert_eq!(px(&p, 39, 290), BLACK_PX);
    assert_eq!(px(&p, 40, 284), WHITE_PX);
    assert_eq!(px(&p, 20, 291), WHITE_PX);
    assert_eq!(px(&p, 9, 284), WHITE_PX);
    assert_eq!(px(&p, 20, 279), WHITE_PX);
    assert_eq!(px(&p, 60, 285), WHITE_PX);
    assert_eq!(px(&p, 61, 285), BLACK_PX);
    assert_eq!(px(&p, 80, 285), BLACK_PX);
    assert_eq!(px(&p, 81, 285), WHITE_PX);
    assert_eq!(px(&p, 70, 280), WHITE_PX);
    assert_eq!(px(&p, 70, 281), BLACK_PX);
    assert_eq!(px(&p, 70, 290), BLACK_PX);
    assert_eq!(px(&p, 70, 291), WHITE_PX);

    let p = draw(&l, 200, 600, 0, 2.0);
    for (x, y) in [(20, 560), (80, 560), (20, 580), (80, 580), (50, 570)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x},{y})");
    }
    for (x, y) in [(81, 570), (50, 581), (19, 570), (50, 559)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x},{y})");
    }
    assert_eq!(px(&p, 121, 570), BLACK_PX);
    assert_eq!(px(&p, 160, 570), BLACK_PX);
    assert_eq!(px(&p, 120, 570), WHITE_PX);
    assert_eq!(px(&p, 161, 570), WHITE_PX);
}

#[test]
fn polygon_fills_its_area() {
    let tri = Item::Polygon { points: [[10.0, 10.0], [30.0, 10.0], [20.0, 30.0]].into(), color: BLACK };
    let l = list(vec![tri]);
    let p = draw(&l, 40, 40, 0, 1.0);
    for (x, y) in [(20, 15), (12, 12), (27, 12), (20, 26)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x},{y})");
    }
    for (x, y) in [(11, 20), (29, 20), (20, 9), (20, 31)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x},{y})");
    }
    // The same shape at scale 2 covers twice the device pixels.
    let p = draw(&l, 80, 80, 0, 2.0);
    assert_eq!(px(&p, 40, 30), BLACK_PX);
    assert_eq!(px(&p, 22, 40), WHITE_PX);
}

#[test]
fn snap_rounds_half_up_and_saturates() {
    assert_eq!(snap(10.3, 1.25), 13);
    assert_eq!(snap(60.5, 1.0), 61);
    assert_eq!(snap(-0.5, 1.0), 0);
    assert_eq!(snap(-0.6, 1.0), -1);
    assert_eq!(snap(f32::NAN, 1.0), 0);
    assert_eq!(snap(1.0, f32::INFINITY), 0);
    assert_eq!(snap(3.0e7, 1.0e30), 1 << 30);
    assert_eq!(snap(-3.0e7, 1.0e30), -(1 << 30));
}

#[test]
fn adjacent_rects_have_no_seam() {
    let half = Rgba { r: 0, g: 0, b: 0, a: 128 };
    let l = list(vec![fill(rect(0.0, 0.0, 10.3, 10.0), half), fill(rect(10.3, 0.0, 20.0 - 10.3, 10.0), half)]);
    for scale in [1.25, 1.5] {
        let p = draw(&l, 40, 20, 0, scale);
        let end = snap(20.0, scale) as u32;
        let first = px(&p, 0, 2)[0];
        assert!(first == 127 || first == 128, "scale {scale}: {first}");
        for x in 0..end {
            assert_eq!(px(&p, x, 2)[0], first, "scale {scale}, column {x}");
        }
        assert_eq!(px(&p, end, 2), WHITE_PX, "scale {scale}");
    }
}

#[test]
fn rounded_rect_corners() {
    let p = draw(&list(vec![rounded(rect(0.0, 0.0, 40.0, 40.0), BLACK, 10.0, 10.0)]), 50, 50, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 1, 1), WHITE_PX);
    assert!(px(&p, 3, 3)[0] < 55, "{:?}", px(&p, 3, 3));
    assert_eq!(px(&p, 20, 20), BLACK_PX);
    assert_eq!(px(&p, 0, 20), BLACK_PX);
    assert_eq!(px(&p, 39, 20), BLACK_PX);
    assert_eq!(px(&p, 40, 20), WHITE_PX);
    assert_eq!(px(&p, 39, 39), WHITE_PX);

    let p = draw(&list(vec![rounded(rect(0.0, 0.0, 60.0, 40.0), BLACK, 30.0, 20.0)]), 70, 50, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 5, 3), WHITE_PX);
    assert_eq!(px(&p, 30, 20), BLACK_PX);
    assert!(px(&p, 30, 0)[0] < 10, "{:?}", px(&p, 30, 0));
    assert!(px(&p, 0, 20)[0] < 10, "{:?}", px(&p, 0, 20));
}

#[test]
fn solid_border_ring() {
    let p = draw(&list(vec![border(rect(0.0, 0.0, 22.0, 22.0), 1.0, BorderStyle::Solid, BLACK)]), 30, 30, 0, 1.0);
    for (x, y) in [(0, 0), (21, 21), (10, 0), (0, 10), (21, 10), (10, 21)] {
        assert_eq!(px(&p, x, y), BLACK_PX, "({x},{y})");
    }
    for (x, y) in [(1, 1), (10, 10), (20, 20), (22, 10)] {
        assert_eq!(px(&p, x, y), WHITE_PX, "({x},{y})");
    }
    // A half pixel border is one device pixel wide at any scale.
    let p = draw(&list(vec![border(rect(0.0, 0.0, 22.0, 22.0), 0.5, BorderStyle::Solid, BLACK)]), 50, 50, 0, 2.0);
    assert_eq!(px(&p, 20, 0), BLACK_PX);
    assert_eq!(px(&p, 20, 1), WHITE_PX);
}

#[test]
fn double_border_bands() {
    let p = draw(&list(vec![border(rect(0.0, 0.0, 48.0, 28.0), 4.0, BorderStyle::Double, BLACK)]), 60, 40, 0, 1.0);
    let col: Vec<[u8; 4]> = (0..5).map(|y| px(&p, 20, y)).collect();
    assert_eq!(col, [BLACK_PX, WHITE_PX, WHITE_PX, BLACK_PX, WHITE_PX]);
    let row: Vec<[u8; 4]> = (0..5).map(|x| px(&p, x, 14)).collect();
    assert_eq!(row, [BLACK_PX, WHITE_PX, WHITE_PX, BLACK_PX, WHITE_PX]);
    let bottom: Vec<[u8; 4]> = (23..28).map(|y| px(&p, 20, y)).collect();
    assert_eq!(bottom, [WHITE_PX, BLACK_PX, WHITE_PX, WHITE_PX, BLACK_PX]);
}

#[test]
fn dashed_and_dotted_sides() {
    let p = draw(&list(vec![border(rect(0.0, 0.0, 42.0, 20.0), 1.0, BorderStyle::Dashed, BLACK)]), 50, 30, 0, 1.0);
    let runs = dark_runs(&p, 0);
    assert_eq!(runs.len(), 9, "{runs:?}");
    assert_eq!(runs[0], (0, 3));
    assert_eq!(runs[8], (39, 3));

    let p = draw(&list(vec![border(rect(0.0, 0.0, 44.0, 20.0), 2.0, BorderStyle::Dotted, BLACK)]), 50, 30, 0, 1.0);
    let runs = dark_runs(&p, 0);
    assert_eq!(runs.len(), 12, "{runs:?}");
    assert!(runs.iter().all(|r| r.1 == 2), "{runs:?}");
    assert_eq!(runs[0].0, 0);
    assert_eq!(runs[11].0, 42);

    // Square dots sit on whole pixels (Chrome: starts 0, 3, 7, 11, ...): no partly covered pixels.
    for x in 0..44 {
        let v = px(&p, x, 0);
        assert!(v == BLACK_PX || v == WHITE_PX, "x {x}: {v:?}");
    }
    let starts: Vec<u32> = runs.iter().map(|r| r.0).collect();
    assert_eq!(&starts[..4], &[0, 3, 7, 11], "{starts:?}");

    // Round dots from 3 px on: the middle of each dot is dark, the corners of its square are light.
    let p = draw(&list(vec![border(rect(0.0, 0.0, 60.0, 30.0), 6.0, BorderStyle::Dotted, BLACK)]), 70, 40, 0, 1.0);
    assert_eq!(px(&p, 13, 3), BLACK_PX);
    assert!(px(&p, 11, 0)[0] > 128, "{:?}", px(&p, 11, 0));
    assert_eq!(px(&p, 8, 3), WHITE_PX);
}

#[test]
fn three_d_border_colors() {
    let r = rect(0.0, 0.0, 40.0, 30.0);
    let sides = |style, color| {
        let p = draw(&list(vec![border(r, 4.0, style, color)]), 50, 40, 0, 1.0);
        // top, right, bottom, left (middle of the side, inner and outer row)
        [px(&p, 20, 0)[0], px(&p, 39, 15)[0], px(&p, 20, 29)[0], px(&p, 0, 15)[0], px(&p, 20, 3)[0], px(&p, 3, 15)[0]]
    };
    assert_eq!(sides(BorderStyle::Inset, GRAY), [44, 212, 212, 44, 44, 44]);
    assert_eq!(sides(BorderStyle::Outset, GRAY), [212, 44, 44, 212, 212, 212]);
    assert_eq!(sides(BorderStyle::Groove, GRAY), [44, 212, 212, 44, 212, 212]);
    assert_eq!(sides(BorderStyle::Ridge, GRAY), [212, 44, 44, 212, 44, 44]);
    let black = sides(BorderStyle::Inset, BLACK);
    assert!((black[0] as i32 - 84).abs() <= 1, "{black:?}");
    assert!((black[2] as i32 - 168).abs() <= 1, "{black:?}");
    // The other channels and alpha follow: gray stays gray.
    let p = draw(&list(vec![border(r, 4.0, BorderStyle::Inset, GRAY)]), 50, 40, 0, 1.0);
    assert_eq!(px(&p, 20, 1), [44, 44, 44, 255]);
}

#[test]
fn side_colors_meet_diagonally() {
    let item = Item::Border {
        rect: rect(0.0, 0.0, 50.0, 26.0),
        widths: [3.0; 4],
        styles: [BorderStyle::Solid; 4],
        colors: [RED, GREEN, BLUE, ORANGE],
        radii: Radii::default(),
    };
    let p = draw(&list(vec![item]), 60, 30, 0, 1.0);
    assert_eq!(px(&p, 2, 0), [255, 0, 0, 255]);
    assert_eq!(px(&p, 0, 2), [255, 165, 0, 255]);
    let mixed = px(&p, 1, 1);
    assert_eq!(mixed[0], 255, "{mixed:?}");
    assert!(mixed[1] > 30 && mixed[1] < 140, "{mixed:?}");
    // the other corners are split as well
    assert_eq!(px(&p, 47, 0), [255, 0, 0, 255]);
    assert_eq!(px(&p, 49, 2), [0, 128, 0, 255]);
    assert_eq!(px(&p, 49, 23), [0, 128, 0, 255]);
    assert_eq!(px(&p, 47, 25), [0, 0, 255, 255]);
    assert_eq!(px(&p, 2, 25), [0, 0, 255, 255]);
    assert_eq!(px(&p, 0, 23), [255, 165, 0, 255]);
    assert_eq!(px(&p, 25, 13), WHITE_PX);
}

#[test]
fn rounded_border_ring() {
    let mut item = border(rect(0.0, 0.0, 48.0, 48.0), 4.0, BorderStyle::Solid, BLACK);
    if let Item::Border { radii, .. } = &mut item {
        *radii = Radii([[12.0, 12.0]; 4]);
    }
    let p = draw(&list(vec![item]), 60, 60, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 24, 1), BLACK_PX);
    assert_eq!(px(&p, 24, 10), WHITE_PX);
    assert_eq!(px(&p, 1, 24), BLACK_PX);
    assert_eq!(px(&p, 24, 24), WHITE_PX);

    // Different sides with a radius: each side is cut by the ring.
    let item = Item::Border {
        rect: rect(0.0, 0.0, 48.0, 48.0),
        widths: [4.0; 4],
        styles: [BorderStyle::Solid, BorderStyle::Dashed, BorderStyle::Double, BorderStyle::Dotted],
        colors: [RED, GREEN, BLUE, ORANGE],
        radii: Radii([[12.0, 12.0]; 4]),
    };
    let p = draw(&list(vec![item]), 60, 60, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 24, 1), [255, 0, 0, 255]);
    assert_eq!(px(&p, 24, 10), WHITE_PX);
    assert_eq!(px(&p, 24, 47), [0, 0, 255, 255]);
    assert_eq!(px(&p, 24, 45), WHITE_PX);
    assert_eq!(px(&p, 24, 24), WHITE_PX);
}

#[test]
fn items_outside_band_are_culled() {
    let mut l = DisplayList::new();
    for i in 0..1000 {
        l.push(fill(rect(0.0, i as f32 * 20.0, 50.0, 10.0), BLACK));
    }
    let (p, stats) = draw_stats(&l, 100, 50, 10000, 1.0);
    assert!(stats.items >= 3 && stats.items <= 4, "{stats:?}");
    // document rows 10000..10010 are black, 10010..10020 white
    assert_eq!(px(&p, 5, 0), BLACK_PX);
    assert_eq!(px(&p, 5, 9), BLACK_PX);
    assert_eq!(px(&p, 5, 10), WHITE_PX);
    assert_eq!(px(&p, 5, 20), BLACK_PX);

    // A group outside the band is skipped up to its end.
    let mut l = DisplayList::new();
    let g = l.push_opacity(0.5);
    for i in 0..100 {
        l.push(fill(rect(0.0, i as f32 * 20.0, 50.0, 10.0), BLACK));
    }
    l.pop_opacity(g);
    l.push(fill(rect(0.0, 10000.0, 50.0, 10.0), BLACK));
    let (_, stats) = draw_stats(&l, 100, 50, 10000, 1.0);
    assert_eq!(stats.items, 1, "{stats:?}");
}

#[test]
fn invalid_items_draw_nothing() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    let l = list(vec![
        fill(rect(nan, nan, nan, nan), BLACK),
        fill(rect(0.0, 0.0, nan, 10.0), BLACK),
        fill(rect(0.0, 0.0, inf, 10.0), BLACK),
        fill(rect(0.0, 0.0, 10.0, -5.0), BLACK),
        fill(rect(0.0, 0.0, 10.0, 10.0), Rgba::TRANSPARENT),
        // The brief's case: in f32, -1e30 + 1e30 == 0, so the clamped rect ends at x = 0 and y = 0.
        fill(rect(-1e30, -1e30, 1e30, 1e30), BLACK),
    ]);
    assert!(l.items.len() <= 1, "{:?}", l.items);
    for (top, scale) in [(0, 1.0), (500, 1.0), (0, 2.0)] {
        assert!(all_px(&draw(&l, 50, 50, top, scale), WHITE_PX));
    }

    // A rect far bigger than the band fills all of it.
    let l = list(vec![fill(rect(-1e7, -1e7, 1e30, 1e30), BLACK)]);
    for (top, scale) in [(0, 1.0), (5000, 1.0), (0, 2.0), (-300, 1.5)] {
        assert!(all_px(&draw(&l, 50, 50, top, scale), BLACK_PX), "top {top}, scale {scale}");
    }
    // Bands at the ends of the device range lie outside the document: no panic, nothing painted.
    for top in [i32::MAX, i32::MAX - 10, i32::MIN] {
        assert!(all_px(&draw(&l, 50, 50, top, 1.0), WHITE_PX), "top {top}");
        assert!(all_px(&draw(&l, 50, 50, top, 1e6), WHITE_PX), "top {top}");
    }

    // Radius 1e30: the radii shrink to fit, a square becomes a circle.
    let p = draw(&list(vec![rounded(rect(0.0, 0.0, 40.0, 40.0), BLACK, 1e30, 1e30)]), 50, 50, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 3, 3), WHITE_PX);
    assert_eq!(px(&p, 20, 20), BLACK_PX);
    let p = draw(&list(vec![rounded(rect(0.0, 0.0, 60.0, 40.0), BLACK, 1e30, 1e30)]), 70, 50, 0, 1.0);
    assert_eq!(px(&p, 0, 0), WHITE_PX);
    assert_eq!(px(&p, 30, 20), BLACK_PX);
    // Huge rounded shapes reaching far outside the band.
    let huge = list(vec![
        rounded(rect(-1e7, -1e7, 3e7, 3e7), BLACK, 1e30, 1e30),
        rounded(rect(-1e7, 5.0, 3e7, 3e7), BLACK, 100.0, 100.0),
    ]);
    for scale in [1.0, 7.5, 1e6] {
        draw(&huge, 50, 50, 0, scale);
        draw(&huge, 50, 50, 1 << 29, scale);
    }

    // Border width 1e6 in every style: the box is all border, no panic.
    let styles = [
        BorderStyle::Solid,
        BorderStyle::Dashed,
        BorderStyle::Dotted,
        BorderStyle::Double,
        BorderStyle::Groove,
        BorderStyle::Ridge,
        BorderStyle::Inset,
        BorderStyle::Outset,
    ];
    for style in styles {
        let p = draw(&list(vec![border(rect(0.0, 0.0, 50.0, 50.0), 1e6, style, BLACK)]), 60, 60, 0, 1.0);
        // (double keeps its gap in the middle of the box)
        assert_ne!(px(&p, 2, 2), WHITE_PX, "{style:?}");
        let mut item = border(rect(-1e7, -1e7, 3e7, 3e7), 1e6, style, BLACK);
        if let Item::Border { radii, .. } = &mut item {
            *radii = Radii([[1e30, 1e30]; 4]);
        }
        let mut mixed = item.clone();
        if let Item::Border { colors, .. } = &mut mixed {
            colors[1] = RED;
        }
        let l = list(vec![item, mixed]);
        for scale in [1.0, 3.0] {
            draw(&l, 50, 50, 0, scale);
        }
    }
    // Long dashed sides only draw the dashes in the band.
    let l = list(vec![border(rect(-3e7, 10.0, 6e7, 20.0), 1.0, BorderStyle::Dashed, BLACK)]);
    let p = draw(&l, 50, 50, 10, 1.0);
    assert!(!dark_runs(&p, 0).is_empty() && px(&p, 0, 1) == WHITE_PX);
    for scale in [7.5, 30.0, 1e6] {
        draw(&l, 50, 50, snap(10.0, scale), scale);
    }

    // A 1 × 1 pixmap with everything in it.
    let mut item = border(rect(0.0, 0.0, 22.0, 22.0), 3.0, BorderStyle::Dotted, BLACK);
    if let Item::Border { radii, .. } = &mut item {
        *radii = Radii([[5.0, 5.0]; 4]);
    }
    let l = list(vec![
        fill(rect(0.0, 0.0, 10.0, 10.0), BLACK),
        rounded(rect(0.0, 0.0, 10.0, 10.0), BLACK, 3.0, 3.0),
        border(rect(0.0, 0.0, 22.0, 22.0), 3.0, BorderStyle::Dashed, BLACK),
        item,
    ]);
    let p = draw(&l, 1, 1, 0, 1.0);
    assert_eq!(px(&p, 0, 0), BLACK_PX);

    // Scale 0, NaN and ∞ paint nothing.
    let l = list(vec![fill(rect(0.0, 0.0, 10.0, 10.0), BLACK)]);
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let (p, stats) = draw_stats(&l, 20, 20, 0, scale);
        assert!(all_px(&p, WHITE_PX), "scale {scale}");
        assert_eq!(stats.items, 0);
    }
}

#[test]
fn list_discards_and_bounds() {
    let mut f = fonts();
    let g = f.group(&[Family::Name("Test")], 400, false);
    let face = f.primary(g);
    let mut l = DisplayList::new();
    l.push(fill(rect(0.0, 0.0, 0.0, 10.0), BLACK));
    l.push(border(rect(0.0, 0.0, 10.0, 10.0), 1.0, BorderStyle::Solid, Rgba::TRANSPARENT));
    l.push(border(rect(0.0, 0.0, 10.0, 10.0), 1.0, BorderStyle::None, BLACK));
    l.push_text(0.0, 8.0, face, 10.0, BLACK, &[]);
    l.push_text(0.0, 8.0, face, 10.0, Rgba::TRANSPARENT, &[PlacedGlyph { id: 66, x: 0.0, y: 0.0 }]);
    assert!(l.items.is_empty() && l.bounds.is_empty() && l.glyphs.is_empty(), "{:?}", l.items);

    l.push(fill(rect(5.0, 1e9, 10.0, 1e9), BLACK));
    assert_eq!(l.bounds[0], rect(5.0, 33_554_428.0, 10.0, 33_554_428.0));
    let glyphs = [PlacedGlyph { id: 66, x: 0.0, y: 0.0 }, PlacedGlyph { id: 67, x: 10.0, y: -2.0 }];
    l.push_text(20.0, 100.0, face, 10.0, BLACK, &glyphs);
    assert_eq!(l.bounds[1], rect(0.0, 78.0, 50.0, 32.0));
    assert_eq!(l.glyphs.len(), 2);
    let deco = Item::Decoration {
        kind: Deco::Underline,
        style: nexus_paint::DecoStyle::Solid,
        thickness: 1.0,
        offset: 0.0,
        x: 3.0,
        width: 20.0,
        baseline: 50.0,
        ascent: 8.0,
        font_size: 10.0,
        color: BLACK,
    };
    l.push(deco);
    assert_eq!(l.bounds[2], rect(3.0, 33.0, 20.0, 33.0));

    let outer = l.push_opacity(0.5);
    l.push(fill(rect(0.0, 200.0, 10.0, 10.0), BLACK));
    let inner = l.push_opacity(0.25);
    l.push(fill(rect(-5.0, 300.0, 10.0, 10.0), BLACK));
    l.pop_opacity(inner);
    l.pop_opacity(outer);
    assert_eq!(l.bounds[inner], rect(-5.0, 300.0, 10.0, 10.0));
    assert_eq!(l.bounds[outer], rect(-5.0, 200.0, 15.0, 110.0));
    assert!(matches!(l.items[outer], Item::PushOpacity { end, .. } if end as usize == l.items.len() - 1));
    assert!(matches!(l.items[inner], Item::PushOpacity { end, .. } if end as usize == l.items.len() - 2));
    assert_eq!(l.items.len(), l.bounds.len());
    // A pop for something that is not a push changes nothing.
    let n = l.items.len();
    l.pop_opacity(0);
    l.pop_opacity(10_000);
    assert_eq!(l.items.len(), n);
}

#[test]
fn dump_format() {
    let mut f = fonts();
    let g = f.group(&[Family::Name("Test")], 400, false);
    let face = f.primary(g);

    let mut l = DisplayList::new();
    l.push(fill(rect(0.0, 0.0, 10.0, 5.0), RED));
    assert_eq!(l.dump(&f), "canvas #00000000\nrect 0,0 10x5 #ff0000ff");

    let mut l = DisplayList::new();
    l.canvas = BLUE;
    l.push(rounded(rect(-0.0, 0.5, 40.0, 40.0), BLACK, 10.0, 10.0));
    l.push(rounded(rect(0.0, 0.0, 60.0, 40.0), BLACK, 30.0, 20.0));
    l.push(border(rect(0.0, 0.0, 22.0, 22.0), 1.0, BorderStyle::Solid, BLACK));
    l.push(Item::Border {
        rect: rect(0.0, 0.0, 6.0, 7.0),
        widths: [2.0, 0.0, 0.0, 1.0],
        styles: [BorderStyle::Dashed, BorderStyle::None, BorderStyle::None, BorderStyle::Solid],
        colors: [RED, BLACK, BLACK, BLACK],
        radii: Radii([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0]]),
    });
    let push = l.push_opacity(0.5);
    let glyphs = [PlacedGlyph { id: 66, x: 0.0, y: 0.0 }, PlacedGlyph { id: 67, x: 10.0, y: -1.5 }];
    l.push_text(0.0, 8.0, face, 10.0, BLACK, &glyphs);
    l.push(Item::Decoration {
        kind: Deco::Underline,
        style: nexus_paint::DecoStyle::Solid,
        thickness: 1.0,
        offset: 0.0,
        x: 0.0,
        width: 20.0,
        baseline: 8.0,
        ascent: 8.0,
        font_size: 10.0,
        color: BLACK,
    });
    l.push(Item::Decoration {
        kind: Deco::LineThrough,
        style: nexus_paint::DecoStyle::Solid,
        thickness: 1.0,
        offset: 0.0,
        x: 0.0,
        width: 20.0,
        baseline: 8.0,
        ascent: 8.0,
        font_size: 10.0,
        color: RED,
    });
    l.push(Item::Decoration {
        kind: Deco::Overline,
        style: nexus_paint::DecoStyle::Solid,
        thickness: 1.0,
        offset: 0.0,
        x: 1.5,
        width: 20.0,
        baseline: 8.0,
        ascent: 8.0,
        font_size: 10.0,
        color: RED,
    });
    l.pop_opacity(push);
    let expected = [
        "canvas #0000ffff",
        "rect 0,0.5 40x40 #000000ff r=10",
        "rect 0,0 60x40 #000000ff r=30:20,30:20,30:20,30:20",
        "border 0,0 22x22 1 solid #000000ff",
        "border 0,0 6x7 2,0,0,1 dashed,none,none,solid #ff0000ff,#000000ff,#000000ff,#000000ff r=1:2,3:4,5:6,7:8",
        "push 0.5",
        "text 0,8 Test-Regular 10 #000000ff [66@0 67@10:-1.5]",
        "underline 0,8 20 asc=8 fs=10 #000000ff",
        "line-through 0,8 20 asc=8 fs=10 #ff0000ff",
        "overline 1.5,8 20 asc=8 fs=10 #ff0000ff",
        "pop",
    ];
    assert_eq!(l.dump(&f), expected.join("\n"));
}

/// Rects, rounded rects and borders of every style, solid and mixed, with and without radii.
fn sample() -> DisplayList {
    let styles = [
        BorderStyle::Solid,
        BorderStyle::Dashed,
        BorderStyle::Dotted,
        BorderStyle::Double,
        BorderStyle::Groove,
        BorderStyle::Ridge,
        BorderStyle::Inset,
        BorderStyle::Outset,
    ];
    let half = Rgba { r: 0, g: 0, b: 255, a: 128 };
    let mut l = DisplayList::new();
    l.push(fill(rect(3.3, 2.6, 50.0, 30.0), half));
    l.push(rounded(rect(60.0, 5.5, 40.0, 25.0), RED, 12.0, 8.0));
    for (i, style) in styles.into_iter().enumerate() {
        let y = 40.0 + i as f32 * 33.0;
        l.push(border(rect(2.0, y, 45.0, 28.0), 5.0, style, GRAY));
        let mut item = border(rect(52.0, y + 0.5, 45.0, 28.0), 6.0, style, GREEN);
        if let Item::Border { radii, colors, .. } = &mut item {
            *radii = Radii([[10.0, 10.0], [4.0, 14.0], [0.0, 0.0], [20.0, 20.0]]);
            colors[1] = ORANGE;
        }
        l.push(item);
    }
    l
}

#[test]
fn bands_match_full_render() {
    let l = sample();
    for scale in [1.0, 1.5, 2.0] {
        let h = snap(310.0, scale) as u32;
        let full = draw(&l, 210, h, 0, scale);
        for band in [1, 7, 50] {
            let mut top = 0;
            while top < h {
                let rows = band.min(h - top);
                let p = draw(&l, 210, rows, top as i32, scale);
                let at = (top * 210 * 4) as usize;
                let expected = &full.data()[at..at + p.data().len()];
                assert!(p.data() == expected, "scale {scale}, band {band}, top {top}");
                top += rows;
            }
        }
    }
}

#[test]
fn extreme_values_never_panic() {
    let vals = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0, 0.5, 3.0, 10.3, -7.7, 1e6, 3e7, -3e7, 1e30, -1e30];
    let styles = [
        BorderStyle::Hidden,
        BorderStyle::Solid,
        BorderStyle::Dashed,
        BorderStyle::Dotted,
        BorderStyle::Double,
        BorderStyle::Groove,
        BorderStyle::Ridge,
        BorderStyle::Inset,
    ];
    let half = Rgba { r: 10, g: 200, b: 30, a: 128 };
    let n = vals.len();
    let mut l = DisplayList::new();
    for i in 0..n {
        for j in 0..n {
            let (x, y, w, h) = (vals[i], vals[j], vals[(i * 7 + j * 3) % n], vals[(i * 5 + j * 11 + 1) % n]);
            let (r, bw) = (vals[(i + j * 2) % n], vals[(i * 3 + j + 2) % n]);
            let (s1, s2) = (styles[(i + j) % styles.len()], styles[(i * 3 + j * 7) % styles.len()]);
            let radii = Radii([[r, r], [r, 0.0], [bw, r], [1.0, 2.0]]);
            l.push(Item::Rect { rect: rect(x, y, w, h), color: half, radii });
            let (widths, styles) = ([bw, w, 1.0, 3.0], [s1, s2, s1, BorderStyle::Dotted]);
            let colors = [BLACK, RED, half, BLACK];
            l.push(Item::Border { rect: rect(x, y, w, h), widths, styles, colors, radii: Radii([[r, r]; 4]) });
            let (widths, colors) = ([bw; 4], [BLACK; 4]);
            let radii = Radii([[r, h]; 4]);
            l.push(Item::Border { rect: rect(x, y, 100.0, 60.0), widths, styles: [s1; 4], colors, radii });
        }
    }
    // Items set directly, without push: nothing is clamped, bounds and ends don't fit.
    let radii = Radii([[1e38; 2]; 4]);
    l.items.push(Item::Rect { rect: rect(f32::NAN, 1e38, f32::INFINITY, 3e38), color: BLACK, radii });
    l.items.push(Item::Border {
        rect: rect(-3e38, -3e38, 3e38, 3e38),
        widths: [f32::INFINITY; 4],
        styles: [BorderStyle::Dashed; 4],
        colors: [BLACK; 4],
        radii: Radii([[3e38, 3e38]; 4]),
    });
    l.items.push(Item::PushOpacity { alpha: 0.5, end: 3 });
    l.items.push(Item::PushOpacity { alpha: 0.5, end: u32::MAX });
    for (w, h) in [(1, 1), (7, 3), (120, 80)] {
        for scale in [1e-30, 0.5, 1.0, 1.25, 30.0, 1e6, 3e38] {
            for top in [i32::MIN, -100, 0, 1000, 1 << 29, i32::MAX] {
                draw(&l, w, h, top, scale);
            }
        }
    }
    l.dump(&fonts());
}

// ---- images ----

const R: [u8; 4] = [255, 0, 0, 255];
const G: [u8; 4] = [0, 255, 0, 255];
const B: [u8; 4] = [0, 0, 255, 255];
const W: [u8; 4] = [255; 4];

fn image(tile: nexus_layout::Rect, repeat: [bool; 2], clip: nexus_layout::Rect, r: f32) -> Item {
    Item::Image { key: "a".into(), tile, repeat, clip, radii: Radii([[r, r]; 4]), alpha: 1.0, mask: None }
}

fn bitmaps(w: u32, h: u32, pixels: &[[u8; 4]]) -> TestBitmaps {
    let mut b = TestBitmaps::default();
    b.0.insert("a".to_owned(), bitmap(w, h, pixels));
    b
}

fn near4(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tol)
}

#[test]
fn image_is_painted_1_to_1() {
    let r = rect(1.0, 1.0, 2.0, 2.0);
    let l = list(vec![image(r, [false; 2], r, 0.0)]);
    let p = draw_with(&l, 4, 4, 0, 1.0, &bitmaps(2, 2, &[R, G, B, W]));
    assert_eq!(px(&p, 1, 1), R);
    assert_eq!(px(&p, 2, 1), G);
    assert_eq!(px(&p, 1, 2), B);
    assert_eq!(px(&p, 2, 2), W);
    for (x, y) in [(0, 0), (3, 0), (0, 3), (3, 3), (0, 1), (3, 2), (1, 0), (2, 3)] {
        assert_eq!(px(&p, x, y), W, "({x},{y})");
    }
}

#[test]
fn image_scales_with_the_device() {
    let r = rect(1.0, 1.0, 2.0, 2.0);
    let l = list(vec![image(r, [false; 2], r, 0.0)]);
    let p = draw_with(&l, 8, 8, 0, 2.0, &bitmaps(2, 2, &[R, G, B, W]));
    assert_eq!(px(&p, 2, 2), R);
    assert!(near4(px(&p, 5, 5), W, 2), "{:?}", px(&p, 5, 5));
    assert_eq!(px(&p, 1, 1), W);
    assert_eq!(px(&p, 6, 6), W);
    // Between red and green: bilinear.
    let mid = px(&p, 3, 2);
    assert!(mid[0] > 128 && mid[1] > 0 && mid[1] < 128, "{mid:?}");
}

#[test]
fn image_repeats_and_clips() {
    let l = list(vec![image(rect(0.0, 0.0, 2.0, 2.0), [true, false], rect(0.0, 0.0, 7.0, 4.0), 0.0)]);
    let p = draw_with(&l, 8, 4, 0, 1.0, &bitmaps(2, 2, &[R, G, R, G]));
    for x in 0..7 {
        let want = if x % 2 == 0 { R } else { G };
        assert_eq!(px(&p, x, 0), want, "x = {x}");
        assert_eq!(px(&p, x, 1), want, "x = {x}");
    }
    for y in 0..4 {
        assert_eq!(px(&p, 7, y), W, "y = {y}");
    }
    for x in 0..8 {
        assert_eq!(px(&p, x, 2), W);
        assert_eq!(px(&p, x, 3), W);
    }
}

#[test]
fn missing_bitmap_paints_nothing() {
    let r = rect(0.0, 0.0, 4.0, 4.0);
    let l = list(vec![image(r, [true; 2], r, 0.0)]);
    let p = draw_with(&l, 4, 4, 0, 1.0, &TestBitmaps::default());
    assert!(all_px(&p, W));
    let p = draw(&l, 4, 4, 0, 1.0);
    assert!(all_px(&p, W));
}

#[test]
fn transparent_pixels_blend() {
    let r = rect(0.0, 0.0, 2.0, 2.0);
    let l = list(vec![image(r, [false; 2], r, 0.0)]);
    let p = draw_with(&l, 2, 2, 0, 1.0, &bitmaps(1, 1, &[[0, 0, 0, 128]]));
    let v = px(&p, 1, 1);
    assert!((127..=128).contains(&v[0]) && v[0] == v[1] && v[1] == v[2] && v[3] == 255, "{v:?}");
}

#[test]
fn rounded_clip_masks_the_corner() {
    let r = rect(0.0, 0.0, 20.0, 20.0);
    let l = list(vec![image(r, [false; 2], r, 10.0)]);
    let p = draw_with(&l, 20, 20, 0, 1.0, &bitmaps(20, 20, &[R; 400]));
    assert_eq!(px(&p, 0, 0), W);
    assert_eq!(px(&p, 10, 10), R);
    // Pixel (2, 2) straddles the arc around (10, 10); (3, 3) lies inside it (its far corner is 7·√2 ≈ 9.9 away).
    let edge = px(&p, 2, 2);
    assert!(edge[0] == 255 && edge[1] > 0 && edge[1] < 255, "{edge:?}");
    // Bands give the pixels of the full frame.
    let band = draw_with(&l, 20, 7, 3, 1.0, &bitmaps(20, 20, &[R; 400]));
    for y in 0..7 {
        for x in 0..20 {
            assert_eq!(px(&band, x, y), px(&p, x, y + 3), "({x},{y})");
        }
    }
}

#[test]
fn opacity_group_fades_images() {
    let r = rect(0.0, 0.0, 4.0, 4.0);
    let mut l = DisplayList::new();
    let g = l.push_opacity(0.5);
    l.push(image(r, [false; 2], r, 0.0));
    l.pop_opacity(g);
    let p = draw_with(&l, 4, 4, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert!(near4(px(&p, 2, 2), [255, 128, 128, 255], 1), "{:?}", px(&p, 2, 2));
}

#[test]
fn image_alpha_fades_the_image() {
    let r = rect(0.0, 0.0, 4.0, 4.0);
    let mut l = DisplayList::new();
    l.push(Item::Image { key: "a".into(), tile: r, repeat: [false; 2], clip: r, radii: Radii::default(), alpha: 0.5, mask: None });
    let p = draw_with(&l, 4, 4, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert!(near4(px(&p, 2, 2), [255, 128, 128, 255], 1), "{:?}", px(&p, 2, 2));
}

#[test]
fn hostile_images_do_not_panic() {
    let mut b = bitmaps(2, 2, &[R, G, B, W]);
    b.0.insert("big".to_owned(), bitmap(1, 1, &[R]));
    let mut l = DisplayList::new();
    let vals = [f32::NAN, f32::INFINITY, -3e38, -1.0, 0.0, 0.3, 1.0, 7.5, 1e9, 3e38];
    for &x in &vals {
        for &w in &vals {
            for rep in [[false; 2], [true; 2]] {
                l.push(image(rect(x, x, w, w), rep, rect(-1.0, -1.0, 40.0, 30.0), 3.0));
                l.push(image(rect(1.0, 2.0, w, 3.0), rep, rect(x, 0.0, w, 30.0), 0.0));
            }
        }
    }
    l.items.push(Item::Image {
        key: "big".into(),
        tile: rect(f32::NAN, 0.0, 1e-30, f32::INFINITY),
        repeat: [true; 2],
        clip: rect(-3e38, -3e38, 3e38, 3e38),
        radii: Radii([[1e38; 2]; 4]),
        alpha: f32::NAN,
        mask: None,
    });
    for scale in [1e-30, 0.5, 1.0, 3.0, 1e6] {
        for top in [i32::MIN, -10, 0, 1 << 29, i32::MAX] {
            draw_with(&l, 40, 30, top, scale, &b);
        }
    }
}

mod clip {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];

    fn red_in_clip(clip: Rect, radii: Radii, inner: Rect) -> DisplayList {
        let mut l = DisplayList::new();
        let g = l.push_clip(clip, radii);
        l.push(Item::Rect { rect: inner, color: Rgba { r: 255, g: 0, b: 0, a: 255 }, radii: Radii::default() });
        l.pop_clip(g);
        l
    }

    #[test]
    fn content_is_cut_at_the_clip() {
        let l = red_in_clip(rect(10.0, 10.0, 20.0, 20.0), Radii::default(), rect(0.0, 0.0, 100.0, 100.0));
        let p = draw(&l, 50, 50, 0, 1.0);
        assert_eq!(px(&p, 15, 15), RED);
        assert_eq!(px(&p, 29, 29), RED);
        assert_eq!(px(&p, 5, 15), WHITE);
        assert_eq!(px(&p, 30, 15), WHITE);
        assert_eq!(px(&p, 15, 30), WHITE);
        assert_eq!(px(&p, 40, 40), WHITE);
    }

    #[test]
    fn content_inside_is_untouched() {
        let l = red_in_clip(rect(0.0, 0.0, 50.0, 50.0), Radii::default(), rect(10.0, 10.0, 5.0, 5.0));
        let p = draw(&l, 50, 50, 0, 1.0);
        assert_eq!(px(&p, 12, 12), RED);
        assert_eq!(px(&p, 20, 20), WHITE);
    }

    #[test]
    fn rounded_corners_cut_the_content() {
        let l = red_in_clip(rect(0.0, 0.0, 40.0, 40.0), Radii([[20.0, 20.0]; 4]), rect(0.0, 0.0, 40.0, 40.0));
        let p = draw(&l, 40, 40, 0, 1.0);
        assert_eq!(px(&p, 20, 20), RED);
        assert_eq!(px(&p, 0, 0), WHITE, "the corner is outside the circle");
        assert_eq!(px(&p, 20, 0), RED, "the top middle is inside");
    }

    #[test]
    fn nested_clips_intersect() {
        let mut l = DisplayList::new();
        let a = l.push_clip(rect(0.0, 0.0, 30.0, 30.0), Radii::default());
        let b = l.push_clip(rect(20.0, 20.0, 30.0, 30.0), Radii::default());
        l.push(Item::Rect { rect: rect(0.0, 0.0, 100.0, 100.0), color: Rgba { r: 255, g: 0, b: 0, a: 255 }, radii: Radii::default() });
        l.pop_clip(b);
        l.pop_clip(a);
        let p = draw(&l, 60, 60, 0, 1.0);
        assert_eq!(px(&p, 25, 25), RED);
        assert_eq!(px(&p, 10, 10), WHITE);
        assert_eq!(px(&p, 40, 40), WHITE);
    }

    #[test]
    fn bands_and_scale_match_a_full_render() {
        let l = red_in_clip(rect(10.0, 10.5, 20.0, 20.0), Radii([[6.0, 6.0]; 4]), rect(0.0, 0.0, 100.0, 100.0));
        for scale in [1.0, 1.5] {
            let full = draw(&l, 60, 60, 0, scale);
            let band = draw(&l, 60, 20, 15, scale);
            for y in 0..20 {
                for x in 0..60 {
                    assert_eq!(px(&band, x, y), px(&full, x, y + 15), "scale {scale} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn clip_outside_the_band_is_skipped() {
        let l = red_in_clip(rect(0.0, 500.0, 20.0, 20.0), Radii::default(), rect(0.0, 0.0, 100.0, 1000.0));
        let p = draw(&l, 50, 50, 0, 1.0);
        assert!(all_px(&p, WHITE));
    }
}

#[test]
fn mask_image_paints_its_color_where_the_mask_is_opaque() {
    let r = rect(0.0, 0.0, 2.0, 1.0);
    let mut l = DisplayList::new();
    let blue = nexus_css::Rgba { r: 0, g: 0, b: 255, a: 255 };
    // The mask is opaque in its first pixel (the pixels' own colors do not matter) and transparent in the second.
    l.push(Item::Image { key: "a".into(), tile: r, repeat: [false; 2], clip: r, radii: Radii::default(), alpha: 1.0, mask: Some(blue) });
    let p = draw_with(&l, 2, 1, 0, 1.0, &bitmaps(2, 1, &[R, [0, 0, 0, 0]]));
    assert!(near4(px(&p, 0, 0), [0, 0, 255, 255], 1), "{:?}", px(&p, 0, 0));
    assert!(near4(px(&p, 1, 0), [255, 255, 255, 255], 1), "{:?}", px(&p, 1, 0));
}

#[test]
fn shadow_is_blurred_outside_the_box_and_absent_under_it() {
    let mut l = DisplayList::new();
    let r = rect(20.0, 20.0, 20.0, 20.0);
    l.push(Item::Shadow { rect: r, radii: Radii::default(), dx: 0.0, dy: 0.0, blur: 10.0, spread: 0.0, color: nexus_css::Rgba { r: 0, g: 0, b: 0, a: 255 } });
    let p = draw_with(&l, 60, 60, 0, 1.0, &bitmaps(1, 1, &[R]));
    // Under the box nothing, at its edge about half, far away nothing.
    assert_eq!(px(&p, 30, 30), [255, 255, 255, 255]);
    let edge = px(&p, 41, 30)[0];
    assert!((90..200).contains(&edge), "edge {edge}");
    assert!(px(&p, 41, 30)[0] < px(&p, 50, 30)[0] && px(&p, 50, 30)[0] < px(&p, 59, 30)[0] || px(&p, 59, 30)[0] == 255, "falls off");
    // Spread without blur is a sharp ring.
    let mut l = DisplayList::new();
    l.push(Item::Shadow { rect: r, radii: Radii::default(), dx: 0.0, dy: 0.0, blur: 0.0, spread: 5.0, color: nexus_css::Rgba { r: 255, g: 0, b: 0, a: 255 } });
    let p = draw_with(&l, 60, 60, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert_eq!(px(&p, 17, 30), [255, 0, 0, 255]);
    assert_eq!(px(&p, 14, 30), [255, 255, 255, 255]);
    assert_eq!(px(&p, 30, 30), [255, 255, 255, 255]);
}

/// A wide soft shadow around a box with slightly round corners (the shadow of a dialog). The values are what the
/// full blur of the area gives.
#[test]
fn a_wide_soft_shadow_keeps_its_falloff_on_all_sides() {
    let mut l = DisplayList::new();
    let black = nexus_css::Rgba { r: 0, g: 0, b: 0, a: 128 };
    l.push(Item::Shadow { rect: rect(40.0, 40.0, 40.0, 40.0), radii: Radii([[2.0, 2.0]; 4]), dx: 0.0, dy: 6.0, blur: 30.0, spread: 5.0, color: black });
    let p = draw_with(&l, 120, 140, 0, 1.0, &bitmaps(1, 1, &[R]));
    // Right of, left of, above, below, two corners, far away, under the box.
    let at = [(81, 60), (30, 60), (60, 35), (60, 90), (85, 85), (32, 32), (2, 2), (60, 60)];
    let got: Vec<u8> = at.iter().map(|&(x, y)| px(&p, x, y)[0]).collect();
    let want: [u8; 8] = [189, 212, 213, 196, 216, 239, 255, 255];
    assert!(got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 3), "{got:?}");
}

#[test]
fn inset_shadow_paints_a_band_inside_the_box() {
    let r = rect(20.0, 20.0, 20.0, 20.0);
    let black = nexus_css::Rgba { r: 0, g: 0, b: 0, a: 255 };
    let mut l = DisplayList::new();
    l.push(Item::InsetShadow { rect: r, radii: Radii::default(), dx: 0.0, dy: 0.0, blur: 0.0, spread: 5.0, color: black });
    let p = draw_with(&l, 60, 60, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert_eq!(px(&p, 20, 30), BLACK_PX, "the band starts at the box edge");
    assert_eq!(px(&p, 24, 30), BLACK_PX);
    assert_eq!(px(&p, 26, 30), WHITE_PX, "the hole");
    assert_eq!(px(&p, 19, 30), WHITE_PX, "outside the box nothing");
    assert_eq!(px(&p, 30, 39), BLACK_PX, "and at the bottom edge");
    assert_eq!(px(&p, 30, 40), WHITE_PX);
    // Moved by (6, 0): the band is wider on the left and thinner on the right.
    let mut l = DisplayList::new();
    l.push(Item::InsetShadow { rect: r, radii: Radii::default(), dx: 6.0, dy: 0.0, blur: 0.0, spread: 5.0, color: black });
    let p = draw_with(&l, 60, 60, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert_eq!(px(&p, 26, 30), BLACK_PX);
    assert_eq!(px(&p, 32, 30), WHITE_PX);
    // Without spread the band is only the blur.
    let mut l = DisplayList::new();
    l.push(Item::InsetShadow { rect: r, radii: Radii::default(), dx: 0.0, dy: 0.0, blur: 10.0, spread: 0.0, color: black });
    let p = draw_with(&l, 60, 60, 0, 1.0, &bitmaps(1, 1, &[R]));
    let edge = px(&p, 21, 30)[0];
    assert!((90..200).contains(&edge), "soft edge {edge}");
    assert!(px(&p, 30, 30)[0] > 220, "almost nothing in the middle: {}", px(&p, 30, 30)[0]);
    assert_eq!(px(&p, 19, 30), [255, 255, 255, 255]);
}

#[test]
fn linear_gradient_runs_from_one_color_to_the_other() {
    let g = nexus_css::parse_gradient_text(
        "linear-gradient(to right, #f00, #00f)",
        &nexus_css::Context { font_size: 16.0, root_font_size: 16.0, viewport_w: 100.0, viewport_h: 100.0, ch: 0.5, ex: 0.5 },
        nexus_css::Rgba { r: 0, g: 0, b: 0, a: 255 },
    )
    .expect("gradient");
    let r = rect(0.0, 0.0, 100.0, 10.0);
    let mut l = DisplayList::new();
    l.push(Item::Gradient { gradient: std::sync::Arc::new(g), tile: r, repeat: [true; 2], clip: r, radii: Radii::default(), alpha: 1.0 });
    let p = draw_with(&l, 100, 10, 0, 1.0, &bitmaps(1, 1, &[R]));
    assert!(px(&p, 1, 5)[0] > 240 && px(&p, 1, 5)[2] < 15, "{:?}", px(&p, 1, 5));
    assert!(near4(px(&p, 50, 5), [128, 0, 128, 255], 4), "{:?}", px(&p, 50, 5));
    assert!(px(&p, 98, 5)[2] > 240 && px(&p, 98, 5)[0] < 15, "{:?}", px(&p, 98, 5));
}

/// Lines of a grid: `color 1px, transparent 1px` has both stops at one place, before which is the first color.
#[test]
fn a_gradient_with_all_stops_at_one_place_has_a_hard_edge() {
    let ctx = nexus_css::Context { font_size: 16.0, root_font_size: 16.0, viewport_w: 100.0, viewport_h: 100.0, ch: 0.5, ex: 0.5 };
    let black = nexus_css::Rgba { r: 0, g: 0, b: 0, a: 255 };
    let g = nexus_css::parse_gradient_text("linear-gradient(90deg, #f00 1px, #00f 1px)", &ctx, black).expect("gradient");
    let r = rect(0.0, 0.0, 20.0, 4.0);
    let tile = rect(0.0, 0.0, 8.0, 4.0);
    let mut l = DisplayList::new();
    l.push(Item::Gradient { gradient: std::sync::Arc::new(g), tile, repeat: [true; 2], clip: r, radii: Radii::default(), alpha: 1.0 });
    let p = draw_with(&l, 20, 4, 0, 1.0, &bitmaps(1, 1, &[R]));
    for x in 0..20 {
        assert_eq!(px(&p, x, 1), if x % 8 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }, "{x}");
    }
}

/// The quick ways through rounded clips and moved groups give the pixels the plain ones gave. (The first pair of
/// hashes is from painting rounded clips straight onto the target; the layer used before differed by at most 1.)
#[test]
fn rounded_clips_and_moved_groups_keep_their_pixels() {
    let c = |r: u8, g: u8, b: u8, a: u8| Rgba { r, g, b, a };
    let scene = |l: &mut DisplayList| {
        l.push(fill(rect(0.0, 0.0, 30.0, 20.0), c(200, 40, 90, 180)));
        l.push(rounded(rect(8.0, 6.0, 20.0, 18.0), c(20, 160, 60, 255), 5.0, 5.0));
    };
    let mut l = DisplayList::new();
    let clip = l.push_clip(rect(3.5, 2.0, 60.0, 40.0), Radii([[12.0, 9.0], [6.0, 6.0], [20.0, 15.0], [0.0, 0.0]]));
    l.push(fill(rect(0.0, 0.0, 80.0, 60.0), c(40, 80, 200, 150)));
    l.push(fill(rect(20.0, 10.0, 30.0, 40.0), c(250, 200, 0, 255)));
    l.pop_clip(clip);
    for (dx, dy) in [(9.0, 44.0), (41.0, 45.0), (-6.0, 20.0), (50.5, 3.25)] {
        let t = l.push_transform([1.0, 0.0, 0.0, 1.0, dx, dy]);
        scene(&mut l);
        l.pop_transform(t);
    }
    let fnv = |d: &[u8]| d.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let hashes: Vec<u64> = [1.0, 2.0].map(|s| fnv(draw(&l, (90.0 * s) as u32, (80.0 * s) as u32, 0, s).data())).to_vec();
    assert_eq!(hashes, [7687062870114671469, 14618708945139760952]);
    // A group that is not moved at all looks like its items without one (within rounding).
    let mut grouped = DisplayList::new();
    let t = grouped.push_transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    scene(&mut grouped);
    grouped.pop_transform(t);
    let mut plain = DisplayList::new();
    scene(&mut plain);
    let (a, b) = (draw(&grouped, 40, 30, 0, 1.0), draw(&plain, 40, 30, 0, 1.0));
    assert!(a.data().iter().zip(b.data()).all(|(x, y)| x.abs_diff(*y) <= 2));
}

/// Inside a rounded clip the pixels are those of the unclipped content, outside those of the background, however
/// far the content reaches; nested clips with large (overlapping) corner squares keep that.
#[test]
fn a_rounded_clip_keeps_inside_and_outside_apart() {
    let c = |r: u8, g: u8, b: u8, a: u8| Rgba { r, g, b, a };
    let content = |l: &mut DisplayList| {
        l.push(fill(rect(0.0, 0.0, 100.0, 80.0), c(200, 40, 90, 180)));
        l.push(fill(rect(5.0, 5.0, 40.0, 30.0), c(20, 160, 60, 255)));
    };
    let back = fill(rect(0.0, 0.0, 100.0, 80.0), c(10, 20, 30, 255));
    let area = rect(10.0, 8.0, 60.0, 50.0);
    let mut bare = DisplayList::new();
    bare.push(back.clone());
    let background = draw(&bare, 100, 80, 0, 1.0);
    content(&mut bare);
    let free = draw(&bare, 100, 80, 0, 1.0);
    for (radius, nested) in [(12.0, false), (25.0, false), (25.0, true)] {
        let mut l = DisplayList::new();
        l.push(back.clone());
        let outer = l.push_clip(area, Radii([[radius, radius]; 4]));
        let inner = nested.then(|| l.push_clip(area, Radii([[40.0, 25.0]; 4])));
        content(&mut l);
        if let Some(i) = inner {
            l.pop_clip(i);
        }
        l.pop_clip(outer);
        let p = draw(&l, 100, 80, 0, 1.0);
        for y in 0..80u32 {
            for x in 0..100u32 {
                let (dx, dy) = (x as f32 + 0.5 - 40.0, y as f32 + 0.5 - 33.0);
                if !(10..70).contains(&x) || !(8..58).contains(&y) {
                    assert_eq!(px(&p, x, y), px(&background, x, y), "outside {x},{y} r{radius}");
                } else if dx.abs() < 4.0 && (10..56).contains(&y) || dy.abs() < 4.0 && !nested && (14..66).contains(&x) {
                    assert_eq!(px(&p, x, y), px(&free, x, y), "inside {x},{y} r{radius}");
                }
            }
        }
        // The very corner of the box is cut away.
        for (x, y) in [(10, 8), (69, 8), (69, 57), (10, 57)] {
            assert_eq!(px(&p, x, y), px(&background, x, y), "corner {x},{y} r{radius}");
        }
    }
}

/// A filtered or clipped group far from the left edge keeps its pixels when its layer is cut to what it covers.
#[test]
fn a_group_with_effects_far_to_the_right_keeps_its_pixels() {
    use nexus_css::FilterOpC;
    let mut l = DisplayList::new();
    for (x, ops) in [(150.0, vec![FilterOpC::Blur(nexus_css::F32(3.0))]), (230.0, vec![FilterOpC::Invert(nexus_css::F32(1.0))])] {
        let mut fx = nexus_paint::Effects::new(rect(x, 10.0, 30.0, 20.0));
        fx.filter = ops;
        let g = l.push_group([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], Some(fx));
        l.push(fill(rect(x, 10.0, 30.0, 20.0), Rgba { r: 200, g: 40, b: 90, a: 180 }));
        l.pop_transform(g);
    }
    let fnv = |d: &[u8]| d.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let hashes: Vec<u64> = [1.0, 1.5].map(|s| fnv(draw(&l, (300.0 * s) as u32, (40.0 * s) as u32, 0, s).data())).to_vec();
    assert_eq!(hashes, [18293501361374178829, 9525557249397856945]);
}

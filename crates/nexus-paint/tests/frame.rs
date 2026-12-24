mod common;

use common::*;
use nexus_css::{BorderStyle, FilterOpC, Rgba, F32};
use nexus_paint::{device_scroll, snap, DisplayList, Effects, Frame, Item, PlacedGlyph, Radii};
use nexus_text::{GlyphCache, DEFAULT_GLYPH_BUDGET};

fn glyph(id: u16, x: f32) -> PlacedGlyph {
    PlacedGlyph { id, x, y: 0.0 }
}

/// Rects, a rounded rect, borders, text and underlines spread over y = 0 … 2000, light gray canvas.
fn sample_list() -> DisplayList {
    let (_, face) = loaded_fonts();
    let mut l = DisplayList::new();
    l.canvas = Rgba { r: 235, g: 235, b: 235, a: 255 };
    let mut y = 3.3;
    let mut n = 0u32;
    while y < 2000.0 {
        let c = Rgba { r: (n * 37 % 256) as u8, g: (n * 91 % 256) as u8, b: (n * 13 % 256) as u8, a: 255 };
        l.push(Item::Rect { rect: rect(5.5 + (n % 7) as f32, y, 60.3, 17.7), color: c, radii: Radii::default() });
        let r = Radii([[8.0, 6.0]; 4]);
        l.push(Item::Rect { rect: rect(80.2, y + 2.0, 50.5, 20.5), color: GREEN, radii: r });
        l.push(Item::Border {
            rect: rect(140.0, y, 40.7, 22.3),
            widths: [1.0, 2.0, 3.0, 1.5],
            styles: [BorderStyle::Solid; 4],
            colors: [RED, BLUE, BLACK, ORANGE],
            radii: Radii::default(),
        });
        l.push_text(10.0, y + 12.0, face, 13.3, BLACK, &[glyph(66, 0.0), glyph(67, 14.0)]);
        l.push(Item::Decoration {
            kind: nexus_paint::Deco::Underline,
            style: nexus_paint::DecoStyle::Solid,
            x: 10.0,
            width: 30.0,
            baseline: y + 12.0,
            ascent: 10.0,
            font_size: 13.3,
            thickness: 1.0,
            offset: 0.0,
            color: BLACK,
        });
        // An opacity group with a rounded rect and a decoration whose ascent is above the font size.
        let g = l.push_opacity(0.6);
        l.push(Item::Rect { rect: rect(150.0, y + 1.0, 30.5, 14.0), color: BLUE, radii: Radii([[5.0, 5.0]; 4]) });
        l.push(Item::Decoration {
            kind: nexus_paint::Deco::Overline,
            style: nexus_paint::DecoStyle::Solid,
            x: 150.0,
            width: 30.0,
            baseline: y + 30.0,
            ascent: 35.0,
            font_size: 32.0,
            thickness: 3.0,
            offset: 0.0,
            color: RED,
        });
        l.pop_opacity(g);
        // Dashed and dotted borders.
        let style = if n.is_multiple_of(2) { BorderStyle::Dashed } else { BorderStyle::Dotted };
        l.push(Item::Border {
            rect: rect(5.0, y + 4.0, 70.5, 12.4),
            widths: [1.0; 4],
            styles: [style; 4],
            colors: [BLACK; 4],
            radii: Radii::default(),
        });
        // A glyph filled from its outline (above 512 device px), now and then.
        if n.is_multiple_of(9) {
            let size = if n.is_multiple_of(18) { 300.0 } else { 600.0 };
            l.push_text(20.0, y + 10.0, face, size, ORANGE, &[glyph(66, 0.0)]);
        }
        y += 31.7;
        n += 1;
    }
    l.extent = rect(0.0, 0.0, 200.0, 2000.0);
    l
}

fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

#[test]
fn shifted_frames_match_full_frames() {
    let list = sample_list();
    let (fonts, _) = loaded_fonts();
    for scale in [1.0f32, 1.5, 2.0] {
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        let mut f = Frame::new(200, 100, scale).unwrap();
        let s0 = f.render(&list, 0.0, &fonts, &mut glyphs);
        assert!(s0.full && s0.rows == 100);
        for (to, from) in [(37.0f32, 0.0f32), (12.0, 37.0)] {
            let s = f.render(&list, to, &fonts, &mut glyphs);
            let d = (snap(to, scale) - snap(from, scale)).unsigned_abs();
            assert!(!s.full, "scale {scale} to {to}");
            assert_eq!(s.rows, d, "scale {scale} to {to}");
            let mut fresh = Frame::new(200, 100, scale).unwrap();
            let sf = fresh.render(&list, to, &fonts, &mut glyphs);
            assert!(sf.full);
            assert_eq!(f.top(), fresh.top());
            assert_eq!(max_diff(f.rgba(), fresh.rgba()), 0, "scale {scale} to {to}");
        }
    }
}

#[test]
fn big_jumps_render_full() {
    let list = sample_list();
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut f = Frame::new(200, 100, 1.0).unwrap();
    f.render(&list, 0.0, &fonts, &mut glyphs);
    assert!(f.render(&list, 5000.0, &fonts, &mut glyphs).full);
    assert!(f.render(&list, 4950.0, &fonts, &mut glyphs).rows == 50);
    // The same position again paints nothing; invalidate forces a full image.
    let s = f.render(&list, 4950.0, &fonts, &mut glyphs);
    assert!(!s.full && s.rows == 0);
    f.invalidate();
    assert_eq!(f.top(), None);
    assert!(f.render(&list, 4950.0, &fonts, &mut glyphs).full);
    // Extreme scroll values stay finite.
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1e30, 1e30] {
        f.render(&list, v, &fonts, &mut glyphs);
    }
}

#[test]
fn scroll_is_quantized() {
    assert_eq!(device_scroll(10.3, 1.5), 15);
    assert_eq!(device_scroll(-4.0, 1.0), 0);
    assert_eq!(device_scroll(f32::NAN, 1.0), 0);
}

#[test]
fn canvas_and_white_base() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut l = DisplayList::new();
    l.canvas = Rgba { r: 0, g: 0, b: 255, a: 128 };
    let mut f = Frame::new(10, 10, 1.0).unwrap();
    f.render(&l, 0.0, &fonts, &mut glyphs);
    for p in f.rgba().chunks_exact(4) {
        assert!(p[0].abs_diff(127) <= 1 && p[1].abs_diff(127) <= 1 && p[2] == 255 && p[3] == 255, "{p:?}");
    }
    l.canvas = Rgba::TRANSPARENT;
    f.invalidate();
    f.render(&l, 0.0, &fonts, &mut glyphs);
    assert!(f.rgba().iter().all(|&b| b == 255));
}

#[test]
fn xrgb_and_png() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut l = DisplayList::new();
    l.push(Item::Rect { rect: rect(0.0, 0.0, 1000.0, 1000.0), color: RED, radii: Radii::default() });
    let mut f = Frame::new(30, 20, 1.0).unwrap();
    f.render(&l, 0.0, &fonts, &mut glyphs);
    let mut out = vec![0xFFFF_FFFFu32; 30 * 20];
    f.copy_xrgb(&mut out);
    assert!(out.iter().all(|&v| v == 0x00FF_0000));
    let mut short = [0u32; 5];
    f.copy_xrgb(&mut short);
    let path = std::env::temp_dir().join(format!("nexus-frame-{}.png", std::process::id()));
    f.save_png(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 30);
    assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 20);
}

#[test]
fn rejects_bad_sizes() {
    assert!(Frame::new(0, 10, 1.0).is_none());
    assert!(Frame::new(10, 0, 1.0).is_none());
    assert!(Frame::new(20000, 10, 1.0).is_none());
    assert!(Frame::new(10, 10, 0.0).is_none());
    assert!(Frame::new(10, 10, f32::NAN).is_none());
    let mut f = Frame::new(10, 10, 1.0).unwrap();
    assert!(!f.resize(0, 5, 1.0));
    assert!(!f.resize(5, 5, f32::NAN));
    assert_eq!((f.width(), f.height(), f.scale()), (10, 10, 1.0));
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    f.render(&DisplayList::new(), 0.0, &fonts, &mut glyphs);
    assert!(f.resize(8, 6, 2.0));
    assert_eq!((f.width(), f.height(), f.scale(), f.top()), (8, 6, 2.0, None));
    assert!(f.render(&DisplayList::new(), 0.0, &fonts, &mut glyphs).full);
}

fn bar(color: Rgba) -> DisplayList {
    let mut l = DisplayList::new();
    l.push(Item::Rect { rect: rect(0.0, 0.0, 10.0, 10.0), color, radii: Radii::default() });
    l
}

/// A frame shown a different display list at the same scroll position paints it, without `invalidate`.
#[test]
fn a_new_display_list_is_painted_at_the_same_scroll_position() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut f = Frame::new(20, 20, 1.0).unwrap();
    let (a, b) = (bar(RED), bar(BLUE));
    f.render(&a, 0.0, &fonts, &mut glyphs);
    assert_eq!(&f.rgba()[..4], &[255, 0, 0, 255]);
    // The same list again paints nothing.
    let s = f.render(&a, 0.0, &fonts, &mut glyphs);
    assert!(!s.full && s.rows == 0);
    let s = f.render(&b, 0.0, &fonts, &mut glyphs);
    assert!(s.full, "{s:?}");
    assert_eq!(&f.rgba()[..4], &[0, 0, 255, 255]);
    // A list changed after it was painted counts as new.
    let mut c = bar(RED);
    f.render(&c, 0.0, &fonts, &mut glyphs);
    c.push(Item::Rect { rect: rect(0.0, 0.0, 10.0, 10.0), color: GREEN, radii: Radii::default() });
    f.render(&c, 0.0, &fonts, &mut glyphs);
    assert_eq!(&f.rgba()[..4], &[0, 128, 0, 255]);
}

#[test]
fn render_with_images_after_invalidate_repaints() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let r = rect(0.0, 0.0, 10.0, 10.0);
    let mut l = DisplayList::new();
    l.push(Item::Image { key: "a".into(), tile: r, repeat: [true; 2], clip: r, radii: Radii::default(), alpha: 1.0, mask: None });
    let mut f = Frame::new(20, 20, 1.0).unwrap();
    let mut images = TestBitmaps::default();
    f.render_with(&l, 0.0, &fonts, &mut glyphs, &images);
    let at = |f: &Frame, x: usize, y: usize| -> [u8; 4] { f.rgba()[(y * 20 + x) * 4..][..4].try_into().unwrap() };
    assert_eq!(at(&f, 5, 5), WHITE_PX);
    images.0.insert("a".to_owned(), bitmap(1, 1, &[[255, 0, 0, 255]]));
    // The same list at the same position paints nothing until the frame is invalidated.
    f.render_with(&l, 0.0, &fonts, &mut glyphs, &images);
    assert_eq!(at(&f, 5, 5), WHITE_PX);
    f.invalidate();
    let s = f.render_with(&l, 0.0, &fonts, &mut glyphs, &images);
    assert!(s.full && s.items == 1, "{s:?}");
    assert_eq!(at(&f, 5, 5), [255, 0, 0, 255]);
    assert_eq!(at(&f, 15, 15), WHITE_PX);
}

/// An image that arrives paints only the rows it covers again, not the whole window.
#[test]
fn an_arriving_image_repaints_only_its_rows() {
    let image = |l: &mut DisplayList, key: &str, y: f32| {
        let r = rect(10.0, y, 20.0, 10.0);
        l.push(Item::Image { key: key.into(), tile: r, repeat: [false; 2], clip: r, radii: Radii::default(), alpha: 1.0, mask: None });
    };
    let mut list = sample_list();
    image(&mut list, "near", 40.0);
    image(&mut list, "far", 1500.0);
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut images = TestBitmaps::default();
    for scale in [1.0f32, 1.5] {
        images.0.clear();
        let mut f = Frame::new(200, 150, scale).unwrap();
        f.render_with(&list, 0.0, &fonts, &mut glyphs, &images);
        images.0.insert("near".into(), bitmap(1, 1, &[[255, 0, 255, 255]]));
        images.0.insert("far".into(), bitmap(1, 1, &[[255, 0, 255, 255]]));
        f.image_arrived(&list, "far");
        assert_eq!(f.render_with(&list, 0.0, &fonts, &mut glyphs, &images).rows, 0, "not on the screen");
        f.image_arrived(&list, "near");
        let s = f.render_with(&list, 0.0, &fonts, &mut glyphs, &images);
        assert!(!s.full && s.rows > 0 && s.rows < 40, "scale {scale}: {s:?}");
        let mut fresh = Frame::new(200, 150, scale).unwrap();
        fresh.render_with(&list, 0.0, &fonts, &mut glyphs, &images);
        assert_eq!(max_diff(f.rgba(), fresh.rgba()), 0, "scale {scale}");
        // Arriving and scrolling in the same frame.
        images.0.insert("near".into(), bitmap(1, 1, &[[0, 255, 0, 255]]));
        f.image_arrived(&list, "near");
        let s = f.render_with(&list, 20.0, &fonts, &mut glyphs, &images);
        assert!(!s.full, "scale {scale}: {s:?}");
        fresh.invalidate();
        fresh.render_with(&list, 20.0, &fonts, &mut glyphs, &images);
        assert_eq!(max_diff(f.rgba(), fresh.rgba()), 0, "scale {scale}, scrolled");
    }
}

#[test]
fn a_changed_list_paints_only_its_rows_and_looks_like_a_full_frame() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    // A progress bar in a moved group at y = 40, a rect at y = 100, text at y = 150; canvas white.
    let scene = |scale: f32, color: Rgba, text_x: f32| {
        let (_, face) = loaded_fonts();
        let mut l = DisplayList::new();
        l.push(Item::Rect { rect: rect(0.0, 0.0, 200.0, 20.0), color: GREEN, radii: Radii::default() });
        let t = l.push_transform([scale, 0.0, 0.0, 1.0, 0.0, 30.0]);
        l.push(Item::Rect { rect: rect(0.0, 10.0, 100.0, 6.0), color: RED, radii: Radii::default() });
        l.pop_transform(t);
        l.push(Item::Rect { rect: rect(10.0, 100.0, 30.0, 10.0), color, radii: Radii::default() });
        l.push_text(text_x, 150.0, face, 13.0, BLACK, &[glyph(66, 0.0), glyph(67, 14.0)]);
        l
    };
    let first = scene(0.2, BLUE, 10.0);
    for (next, rows) in [
        (scene(0.7, BLUE, 10.0), 1..60),
        (scene(0.2, ORANGE, 10.0), 1..20),
        (scene(0.2, BLUE, 40.0), 1..60),
        (scene(0.7, ORANGE, 40.0), 60..80),
        (scene(0.2, BLUE, 10.0), 0..1),
    ] {
        let mut frame = Frame::new(200, 200, 1.0).unwrap();
        frame.render(&first, 0.0, &fonts, &mut glyphs);
        frame.list_changed(&next, &first);
        let stats = frame.render(&next, 0.0, &fonts, &mut glyphs);
        assert!(!stats.full && rows.contains(&stats.rows), "{} rows, full {}", stats.rows, stats.full);
        let mut fresh = Frame::new(200, 200, 1.0).unwrap();
        fresh.render(&next, 0.0, &fonts, &mut glyphs);
        assert!(frame.rgba() == fresh.rgba());
    }
    // A list the frame does not show: everything again.
    let mut frame = Frame::new(200, 200, 1.0).unwrap();
    frame.render(&scene(0.7, ORANGE, 40.0), 0.0, &fonts, &mut glyphs);
    frame.list_changed(&scene(0.2, ORANGE, 10.0), &first);
    assert!(frame.render(&scene(0.2, ORANGE, 10.0), 0.0, &fonts, &mut glyphs).full);
}

#[test]
fn what_was_painted_ahead_is_not_painted_again() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let list = sample_list();
    let mut frame = Frame::with_spare(200, 100, 1.0, 100).unwrap();
    assert_eq!(frame.height(), 100);
    assert_eq!(frame.paint_ahead(&list, false, 30, &fonts, &mut glyphs, &nexus_paint::NoImages), 0, "nothing is shown yet");
    let mut to = |frame: &mut Frame, y: f32| frame.render(&list, y, &fonts, &mut glyphs).rows;
    assert_eq!(to(&mut frame, 500.0), 100);
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut ahead = |frame: &mut Frame, up: bool, rows: u32| frame.paint_ahead(&list, up, rows, &fonts, &mut glyphs, &nexus_paint::NoImages);
    assert_eq!(ahead(&mut frame, false, 30), 30);
    // Down: 30 rows are there, 10 are not. Back up: they still are.
    assert_eq!(to(&mut frame, 540.0), 10);
    assert_eq!(to(&mut frame, 500.0), 0);
    // There is room for 60 more, so 40 above go too.
    assert_eq!((ahead(&mut frame, false, 500), ahead(&mut frame, false, 500)), (60, 0));
    assert_eq!(to(&mut frame, 590.0), 0);
    assert_eq!((ahead(&mut frame, true, 20), ahead(&mut frame, true, 20)), (10, 0), "above there was room for 10 more");
    // Not above the page and not below it.
    assert_eq!(to(&mut frame, 0.0), 100);
    assert_eq!(ahead(&mut frame, true, 20), 0);
    let end = (list.extent.y + list.extent.height).round();
    to(&mut frame, end - 110.0);
    assert_eq!(ahead(&mut frame, false, 50), 10);
    // A frame without room has nothing to do.
    let mut plain = Frame::new(200, 100, 1.0).unwrap();
    to(&mut plain, 500.0);
    assert_eq!((ahead(&mut plain, false, 30), ahead(&mut plain, true, 30)), (0, 0));
}

/// Cards of a page, 50 px apart: each a rounded clip with a picture if it has one, and a text.
fn cards(pictures: &[bool], extra: &[usize], turned: f32) -> DisplayList {
    let (_, face) = loaded_fonts();
    let mut l = DisplayList::new();
    let outer = l.push_clip(rect(0.0, 0.0, 190.0, 5000.0), Radii::default());
    for (i, &there) in pictures.iter().enumerate() {
        let y = 50.0 * i as f32;
        l.push(Item::Rect { rect: rect(5.0, y + 2.0, 60.0, 30.0), color: Rgba { r: 200, g: 200, b: 200, a: 255 }, radii: Radii::default() });
        if there {
            let c = l.push_clip(rect(5.0, y + 2.0, 60.0, 30.0), Radii([[8.0, 8.0]; 4]));
            l.push(Item::Rect { rect: rect(0.0, y, 70.0, 40.0), color: if i % 2 == 0 { RED } else { BLUE }, radii: Radii::default() });
            l.pop_clip(c);
        }
        l.push_text(5.0, y + 45.0, face, 13.0, BLACK, &[glyph(66, 0.0), glyph(67, 14.0 + i as f32)]);
        if extra.contains(&i) {
            let t = l.push_transform([turned, 0.0, 0.0, 1.0, 0.0, 0.0]);
            l.push(Item::Rect { rect: rect(80.0, y + 4.0, 40.0, 10.0), color: GREEN, radii: Radii::default() });
            l.pop_transform(t);
        }
    }
    l.pop_clip(outer);
    l
}

/// What comes and goes (a picture that arrived) is painted alone, wherever it is, and it looks like a full frame.
#[test]
fn items_that_come_and_go_paint_only_their_rows() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let with = |on: &[usize]| (0..40).map(|i| on.contains(&i)).collect::<Vec<_>>();
    let none = cards(&with(&[]), &[], 1.0);
    let some = cards(&with(&[1, 9, 30]), &[4], 1.0);
    // From one list to the other, scrolled to `at`; at most so many rows of 200.
    for (n, (from, to, at, most)) in [
        (&none, &cards(&with(&[2]), &[], 1.0), 0.0, 50),
        (&cards(&with(&[2]), &[], 1.0), &none, 0.0, 50),
        // Above and below what is on screen: nothing.
        (&none, &cards(&with(&[0, 39]), &[], 1.0), 900.0, 0),
        // Three, one of them on screen.
        (&none, &some, 400.0, 50),
        (&some, &none, 400.0, 50),
        (&none, &some, 0.0, 100),
        // One goes, others come.
        (&some, &cards(&with(&[9, 10, 11, 31]), &[4, 5], 1.0), 400.0, 150),
        (&some, &cards(&with(&[1, 9, 30]), &[4], 2.0), 150.0, 60),
        // The cards end earlier.
        (&some, &cards(&with(&[1, 9])[..20], &[4], 1.0), 0.0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut frame = Frame::new(200, 200, 1.0).unwrap();
        frame.render(from, at, &fonts, &mut glyphs);
        frame.list_changed(to, from);
        let stats = frame.render(to, at, &fonts, &mut glyphs);
        assert!(!stats.full && stats.rows <= most, "{n}: {} rows, full {}", stats.rows, stats.full);
        let mut fresh = Frame::new(200, 200, 1.0).unwrap();
        fresh.render(to, at, &fonts, &mut glyphs);
        assert!(frame.rgba() == fresh.rgba(), "{n}");
    }
}

/// A title in a clip gets one line instead of two, and what is under it moves up: only its card is painted.
#[test]
fn a_shorter_text_in_a_clip_paints_only_its_card() {
    let (fonts, face) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let page = |short: usize| {
        let mut l = DisplayList::new();
        for i in 0..20 {
            let y = 100.0 * i as f32;
            let c = l.push_clip(rect(5.0, y, 100.0, 44.0), Radii::default());
            l.push_text(5.0, y + 15.0, face, 13.0, BLACK, &[glyph(if i == short { 68 } else { 66 }, 0.0)]);
            if i != short {
                l.push_text(5.0, y + 35.0, face, 13.0, BLACK, &[glyph(67, 0.0)]);
            }
            l.pop_clip(c);
            l.push_text(5.0, y + if i == short { 38.0 } else { 58.0 }, face, 13.0, BLUE, &[glyph(66, 0.0)]);
        }
        l
    };
    let (before, now) = (page(99), page(1));
    let mut frame = Frame::new(200, 400, 1.0).unwrap();
    frame.render(&before, 0.0, &fonts, &mut glyphs);
    frame.list_changed(&now, &before);
    let stats = frame.render(&now, 0.0, &fonts, &mut glyphs);
    assert!(!stats.full && stats.rows <= 120, "{} rows, full {}", stats.rows, stats.full);
    let mut fresh = Frame::new(200, 400, 1.0).unwrap();
    fresh.render(&now, 0.0, &fonts, &mut glyphs);
    assert!(frame.rgba() == fresh.rgba());
}

/// The same for lists of all kinds, from one to the next, scrolled in between.
#[test]
fn any_list_after_any_other_looks_like_a_full_frame() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    /// Something with groups in groups.
    fn grow(l: &mut DisplayList, next: &mut impl FnMut(usize) -> usize, depth: usize) {
        for _ in 0..1 + next(5) {
            let r = rect(next(4) as f32 * 40.0, next(8) as f32 * 50.0, 40.0 + next(2) as f32 * 30.0, 20.0);
            match next(if depth < 3 { 7 } else { 4 }) {
                0..=3 => l.push(Item::Rect { rect: r, color: [RED, BLUE, GREEN, ORANGE][next(4)], radii: Radii::default() }),
                4 => {
                    let g = l.push_transform([1.0, 0.0, 0.0, 1.0, 0.0, next(3) as f32 * 25.0]);
                    grow(l, next, depth + 1);
                    l.pop_transform(g);
                }
                5 => {
                    let g = l.push_clip(rect(r.x, r.y, 90.0, 120.0), Radii::default());
                    grow(l, next, depth + 1);
                    l.pop_clip(g);
                }
                _ => {
                    let g = l.push_opacity(0.5);
                    grow(l, next, depth + 1);
                    l.pop_opacity(g);
                }
            }
        }
    }
    let mut partial = 0;
    for round in 0..300 {
        // Two lists that share a beginning, an end and something between.
        let seeds = [next(9), next(9), next(9)];
        let mut build = |change: usize| {
            let mut l = DisplayList::new();
            for (part, &s) in seeds.iter().enumerate() {
                let mut own = s as u32 * 31 + part as u32 + 1;
                let mut of_part = |n: usize| {
                    own = own.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (own >> 16) as usize % n
                };
                grow(&mut l, &mut of_part, 0);
                if part < 2 && change > part {
                    grow(&mut l, &mut next, 0);
                }
            }
            l
        };
        let (a, b) = (build(round % 3), build(round / 3 % 3));
        let mut frame = Frame::new(200, 200, 1.0).unwrap();
        frame.render(&a, 60.0, &fonts, &mut glyphs);
        frame.list_changed(&b, &a);
        let at = if round % 2 == 0 { 60.0 } else { 95.0 };
        partial += u32::from(!frame.render(&b, at, &fonts, &mut glyphs).full);
        let mut fresh = Frame::new(200, 200, 1.0).unwrap();
        fresh.render(&b, at, &fonts, &mut glyphs);
        assert!(frame.rgba() == fresh.rgba(), "round {round}");
    }
    assert_eq!(partial, 300, "painted in part");
}

#[test]
fn a_list_with_backdrop_filter_is_painted_again_in_full() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let scene = |color: Rgba| {
        let mut l = DisplayList::new();
        l.push(Item::Rect { rect: rect(0.0, 0.0, 200.0, 40.0), color, radii: Radii::default() });
        let mut fx = Effects::new(rect(0.0, 30.0, 200.0, 40.0));
        fx.backdrop = vec![FilterOpC::Blur(F32(8.0))];
        let g = l.push_group([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], Some(fx));
        l.push(Item::Rect { rect: rect(0.0, 30.0, 200.0, 40.0), color: Rgba { r: 255, g: 255, b: 255, a: 60 }, radii: Radii::default() });
        l.pop_transform(g);
        l
    };
    let (first, next) = (scene(BLUE), scene(ORANGE));
    assert_eq!(next.changed_rows(&first), None);
    let mut frame = Frame::new(200, 100, 1.0).unwrap();
    frame.render(&first, 0.0, &fonts, &mut glyphs);
    frame.list_changed(&next, &first);
    assert!(frame.render(&next, 0.0, &fonts, &mut glyphs).full);
}

#[test]
fn an_empty_group_inside_a_group_does_not_stretch_it_to_the_page_corner() {
    // A small button far down the page, with a blur behind it and empty groups inside (an icon that draws nothing).
    let mut l = DisplayList::new();
    let mut fx = Effects::new(rect(900.0, 5000.0, 40.0, 40.0));
    fx.backdrop = vec![FilterOpC::Blur(F32(8.0))];
    let button = l.push_group([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], Some(fx));
    boxed_at(&mut l, 900.0, 5000.0);
    let t = l.push_transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    l.pop_transform(t);
    let c = l.push_clip(rect(900.0, 5000.0, 40.0, 40.0), Radii::default());
    l.pop_clip(c);
    let o = l.push_opacity(0.5);
    l.pop_opacity(o);
    l.pop_transform(button);
    let b = l.bounds[button];
    assert!(b.x > 800.0 && b.y > 4900.0 && b.width < 100.0 && b.height < 100.0, "{b:?}");
}

fn boxed_at(l: &mut DisplayList, x: f32, y: f32) {
    l.push(Item::Rect { rect: rect(x, y, 40.0, 40.0), color: RED, radii: Radii::default() });
}

#[test]
fn what_floats_lets_the_window_shine_through_and_stays_in_its_region() {
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    // 20 × 10 px at scale 2: 10 × 5 CSS px, all of it green.
    let mut window = vec![0x0000_8000u32; 200];
    let mut list = DisplayList::new();
    let half = Rgba { r: 255, g: 255, b: 255, a: 128 };
    list.push(Item::Rect { rect: rect(0.0, 0.0, 10.0, 5.0), color: half, radii: Radii::default() });
    nexus_paint::paint_over(&mut window, 20, rect(2.0, 1.0, 3.0, 2.0), &list, 2.0, &fonts, &mut glyphs, &nexus_paint::NoImages);
    for (i, &p) in window.iter().enumerate() {
        let (x, y) = (i % 20, i / 20);
        let inside = (4..10).contains(&x) && (2..6).contains(&y);
        let [r, g, b] = [p >> 16 & 255, p >> 8 & 255, p & 255];
        if inside {
            assert!(r.abs_diff(128) <= 1 && g.abs_diff(192) <= 1 && b.abs_diff(128) <= 1, "{x},{y}: {p:06x}");
        } else {
            assert_eq!(p, 0x8000, "{x},{y}");
        }
    }
    // Beyond the window or without any room nothing happens.
    let before = window.clone();
    nexus_paint::paint_over(&mut window, 20, rect(50.0, 50.0, 3.0, 2.0), &list, 2.0, &fonts, &mut glyphs, &nexus_paint::NoImages);
    nexus_paint::paint_over(&mut [], 0, rect(0.0, 0.0, 3.0, 2.0), &list, 2.0, &fonts, &mut glyphs, &nexus_paint::NoImages);
    assert_eq!(window, before);
}

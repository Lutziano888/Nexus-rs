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

#[test]
fn something_painted_after_a_fixed_box_goes_over_it() {
    // The fixed bar (z-index auto) is painted in tree order with the other positioned boxes; the later one is over it.
    let html = "<div style=\"height:2000px\"></div>\
                <div style=\"position:fixed;top:0;left:0;width:30px;height:30px;background:#f00\"></div>\
                <div style=\"position:absolute;top:10px;left:10px;width:30px;height:30px;background:#00f\"></div>";
    let (list, _) = build(html, 100.0, 100.0);
    assert_eq!(list.overlays.len(), 1);
    assert!(list.overlays[0].at < list.overlays[0].until);
    for f in render(html, &[0.0, 50.0]) {
        assert_eq!(frame_px(&f, 5, 5), RED);
        // The overlap: the blue box is over the red bar at scroll 0; at scroll 50 it has left (y 10..40 → -40..-10).
    }
    let frames = render(html, &[0.0]);
    assert_eq!(frame_px(&frames[0], 15, 15), BLUE);
}

#[test]
fn a_fixed_box_with_nothing_after_it_has_no_rest() {
    let (list, _) = build(FIXED_PAGE, 100.0, 100.0);
    assert_eq!(list.overlays[0].at, list.overlays[0].until);
}

#[test]
fn a_higher_z_index_goes_over_the_fixed_box_and_a_lower_one_does_not() {
    let html = "<div style=\"height:2000px\"></div>\
                <div style=\"position:fixed;z-index:5;top:0;left:0;width:30px;height:30px;background:#f00\"></div>\
                <div style=\"position:absolute;z-index:9;top:10px;left:10px;width:30px;height:30px;background:#00f\"></div>\
                <div style=\"position:absolute;z-index:1;top:10px;left:50px;width:30px;height:30px;background:#0f0\"></div>";
    let frames = render(html, &[0.0]);
    assert_eq!(frame_px(&frames[0], 15, 15), BLUE, "z-index 9 over 5");
    // z-index 1 is below the bar: the page paints it, the overlay does not cover it there (no overlap) — in place.
    assert_eq!(frame_px(&frames[0], 55, 15), [0, 255, 0, 255]);
    let overlap = "<div style=\"height:2000px\"></div>\
                   <div style=\"position:fixed;z-index:5;top:0;left:0;width:30px;height:30px;background:#f00\"></div>\
                   <div style=\"position:absolute;z-index:1;top:10px;left:10px;width:30px;height:30px;background:#0f0\"></div>";
    let frames = render(overlap, &[0.0]);
    assert_eq!(frame_px(&frames[0], 15, 15), RED, "z-index 1 under 5");
}

/// What a window keeps between renders: only the rows the frame names are copied into it again, and it must come out
/// as a whole copy would.
#[test]
fn copying_only_the_changed_rows_gives_the_same_window() {
    let page = |bar: &str, top: &str, height: &str| {
        format!(
            "<div style=\"height:40px\"></div><div style=\"height:10px;width:{bar};background:#0f0\"></div>\
             <div style=\"position:sticky;top:0;height:8px;background:#00f\"></div><div style=\"height:2000px\"></div>\
             <div style=\"position:fixed;top:{top};left:0;width:30px;height:{height};background:#f00\"></div>"
        )
    };
    let pages = [
        page("10px", "60px", "10px"),
        page("50px", "60px", "10px"),
        page("50px", "20px", "10px"),
        page("50px", "20px", "30px"),
        // No overlay at all, then one again.
        "<div style=\"height:40px\"></div><div style=\"height:10px;width:50px;background:#0f0\"></div><div style=\"height:2000px\"></div>".to_owned(),
        page("20px", "80px", "5px"),
    ];
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut frame = Frame::new(100, 100, 1.0).unwrap();
    let mut window = vec![0u32; 100 * 100];
    let mut partial = 0;
    let mut before: Option<nexus_paint::DisplayList> = None;
    for (step, html) in pages.iter().enumerate() {
        let (list, fonts) = build(html, 100.0, 100.0);
        // The new list at the same position, then twice unmoved, then scrolled and back.
        if let Some(before) = &before {
            frame.list_changed(&list, before);
        }
        for (i, scroll) in [0.0, 0.0, 0.0, 30.0, 30.0, 0.0].into_iter().enumerate() {
            frame.render(&list, scroll, &fonts, &mut glyphs);
            match frame.changed_rows() {
                Some(rows) => {
                    partial += 1;
                    for &(first, end) in rows {
                        frame.copy_xrgb_rows(&mut window, first, end);
                    }
                }
                None => frame.copy_xrgb(&mut window),
            }
            let mut whole = vec![0u32; 100 * 100];
            frame.copy_xrgb(&mut whole);
            assert!(window == whole, "page {step}, render {i}");
        }
        before = Some(list);
    }
    assert!(partial >= 18, "{partial}");
}

/// Scrolling moves the rows of the window and copies only what is new: it must come out as a whole copy would, with bars,
/// a drawer, one that sticks and one that comes and goes.
#[test]
fn moving_the_rows_of_the_window_gives_the_same_window() {
    let stripes: String = (0..150).map(|i| format!("<div style=\"height:7px;background:rgb({},{},{})\"></div>", i * 37 % 256, i * 91 % 256, i * 13 % 256)).collect();
    let bars = "<div style=\"position:fixed;top:0;left:0;width:100%;height:12px;background:rgba(255,0,0,.5);backdrop-filter:blur(6px)\"></div>\
                <div style=\"position:fixed;top:20px;left:0;width:20px;height:60px;background:rgba(0,0,255,.5)\"></div>";
    let sticky = "<div style=\"position:sticky;top:30px;margin-left:50px;width:30px;height:9px;background:#0f0\"></div>";
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut frame = Frame::new(100, 100, 1.0).unwrap();
    let mut window = vec![0u32; 100 * 100];
    let mut moved = 0;
    for html in [format!("{stripes}{bars}"), format!("<div style=\"height:80px\"></div>{sticky}{stripes}{bars}"), stripes.clone()] {
        let (list, fonts) = build(&html, 100.0, 100.0);
        for (i, scroll) in [0.0, 3.0, 40.0, 139.0, 138.0, 90.0, 90.0, 95.0, 400.0, 420.0, 0.0].into_iter().enumerate() {
            if frame.render_scrolling(&list, scroll, &fonts, &mut glyphs, &nexus_paint::NoImages, &mut window).1 {
                moved += 1;
            } else {
                frame.copy_xrgb(&mut window);
            }
            let mut whole = vec![0u32; 100 * 100];
            frame.copy_xrgb(&mut whole);
            assert!(window == whole, "render {i} at {scroll}");
        }
    }
    assert_eq!(moved, 3 * 7, "every scroll by less than the window");
}

/// Seven bars over the whole page are copied into the window once, not seven times.
#[test]
fn the_changed_rows_do_not_overlap() {
    let bar = "<div style=\"position:fixed;top:0;left:0;width:5px;height:90px;background:#f00\"></div>";
    let html = format!("<div style=\"height:2000px\"></div>{}<div style=\"position:fixed;top:95px;width:5px;height:3px;background:#00f\"></div>", bar.repeat(7));
    let (list, fonts) = build(&html, 100.0, 100.0);
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut frame = Frame::new(100, 100, 1.0).unwrap();
    frame.render(&list, 0.0, &fonts, &mut glyphs);
    frame.render(&list, 0.0, &fonts, &mut glyphs);
    let rows = frame.changed_rows().expect("only the overlays were painted").to_vec();
    assert!(rows.windows(2).all(|w| w[0].1 < w[1].0), "{rows:?}");
    assert_eq!(rows.first().map(|r| r.0), Some(0));
    assert!(rows.iter().map(|r| r.1 - r.0).sum::<u32>() <= 100, "{rows:?}");
}

/// A frame with room to paint ahead, scrolled up and down, changed and painted ahead in any order, shows what a new
/// frame shows, and so does the window it is copied to.
#[test]
fn painting_ahead_shows_what_a_new_frame_shows() {
    let page = |red: usize, bar: &str, inside: &str| {
        let stripes: String = (0..90)
            .map(|i| format!("<div style=\"height:{}px;background:rgb({},{},{})\">Zeile {i}</div>", 9 + i % 5, if i == red { 255 } else { i * 37 % 256 }, i * 91 % 256, i * 13 % 256))
            .collect();
        format!(
            "{stripes}<div style=\"position:absolute;top:300px;left:20px;width:50px;height:60px;border-radius:9px;background:rgba(0,0,0,.4);{inside}\"></div>\
             <div style=\"position:fixed;top:0;left:0;width:100%;height:12px;background:rgba(255,0,0,.5);{bar}\"></div>\
             <div style=\"position:fixed;top:20px;left:0;width:20px;height:60px;background:rgba(0,0,255,.5)\"></div>"
        )
    };
    for (n, inside) in ["", "opacity:.5"].into_iter().enumerate() {
        let blur = "backdrop-filter:blur(5px)";
        let lists: Vec<_> = [(3, blur), (40, blur), (41, ""), (88, blur)].iter().map(|&(red, bar)| build(&page(red, bar, inside), 100.0, 100.0)).collect();
        let mut seed = 11u32 + n as u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        let mut glyphs: Vec<_> = lists.iter().map(|_| GlyphCache::new(DEFAULT_GLYPH_BUDGET)).collect();
        let (mut frame, mut window) = (Frame::with_spare(100, 100, 1.0, 130).unwrap(), vec![0u32; 100 * 100]);
        let (mut at, mut y, mut ahead) = (0usize, 0.0f32, 0);
        frame.render(&lists[0].0, 0.0, &lists[0].1, &mut glyphs[0]);
        frame.copy_xrgb(&mut window);
        for round in 0..1500 {
            match next(8) {
                0 => {
                    let to = next(lists.len());
                    if to != at {
                        frame.list_changed(&lists[to].0, &lists[at].0);
                        at = to;
                    }
                }
                1..=3 => {
                    let up = next(2) == 0;
                    ahead += frame.paint_ahead(&lists[at].0, up, 1 + next(50) as u32, &lists[at].1, &mut glyphs[at], &nexus_paint::NoImages);
                    continue;
                }
                4 => y = (y + next(500) as f32 - 250.0).clamp(0.0, 880.0),
                5 => y = (y - next(40) as f32).max(0.0),
                _ => y = (y + next(40) as f32).min(880.0),
            }
            let (list, fonts) = &lists[at];
            let (_, moved) = frame.render_scrolling(list, y, fonts, &mut glyphs[at], &nexus_paint::NoImages, &mut window);
            if !moved {
                match frame.changed_rows() {
                    Some(rows) => rows.to_vec().iter().for_each(|&(first, end)| frame.copy_xrgb_rows(&mut window, first, end)),
                    None => frame.copy_xrgb(&mut window),
                }
            }
            let mut fresh = Frame::new(100, 100, 1.0).unwrap();
            fresh.render(list, y, fonts, &mut glyphs[at]);
            let mut whole = vec![0u32; 100 * 100];
            fresh.copy_xrgb(&mut whole);
            assert!(frame.rgba() == fresh.rgba(), "{inside:?} round {round}: the frame at {y}");
            assert!(window == whole, "{inside:?} round {round}: the window at {y}");
        }
        assert!(ahead > 1000, "{ahead} rows painted ahead");
    }
}

/// What a `backdrop-filter` in the page reads lies partly outside of a few rows: such a page is not painted ahead.
#[test]
fn a_page_with_backdrop_filter_is_not_painted_ahead() {
    for (inside, rows) in [("backdrop-filter:blur(4px)", 0), ("", 20)] {
        let (list, fonts) = build(&format!("<div style=\"height:900px\"></div><div style=\"height:40px;background:rgba(0,0,0,.2);{inside}\"></div>"), 100.0, 100.0);
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        let mut frame = Frame::with_spare(100, 100, 1.0, 100).unwrap();
        frame.render(&list, 0.0, &fonts, &mut glyphs);
        assert_eq!(frame.paint_ahead(&list, false, 20, &fonts, &mut glyphs, &nexus_paint::NoImages), rows);
    }
}

/// The picture a page gets of a frame leaves out what is out of sight; what is in sight must be all there.
#[test]
fn a_flattened_list_shows_what_the_page_shows() {
    let item = |i: u32| {
        let more = ["", "opacity:.5", "transform:translateY(150px) rotate(20deg)", "overflow:hidden", "box-shadow:0 0 9px 4px #00f", "position:relative;left:9px"][i as usize % 6];
        format!("<div style=\"height:17px;margin:3px;background:#0a{}0;border:1px solid #f00;{more}\"><p style=\"margin:0;background:#ff0;width:30px;height:40px\">x{i}</p></div>", i % 10)
    };
    let html: String = (0..40).map(item).chain([FIXED_PAGE.to_owned()]).collect();
    let (list, fonts) = build(&html, 100.0, 100.0);
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    for scroll in [0.0, 7.0, 230.0, 655.0, 2000.0] {
        let flat = list.flattened(100.0, 100.0, scroll);
        assert!(flat.items.len() < list.items.len() / 2, "{} of {}", flat.items.len(), list.items.len());
        let mut shown = Frame::new(100, 100, 1.0).unwrap();
        shown.render(&list, scroll, &fonts, &mut glyphs);
        let mut in_page = Frame::new(100, 100, 1.0).unwrap();
        in_page.render(&flat, 0.0, &fonts, &mut glyphs);
        let off = shown.rgba().iter().zip(in_page.rgba()).filter(|(a, b)| a.abs_diff(**b) > 2).count();
        assert_eq!(off, 0, "scrolled by {scroll}");
    }
}

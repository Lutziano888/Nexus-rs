//! A frame large enough to be painted in bands on several threads shows the pixels of painting it in one go.

mod common;

use common::*;
use nexus_paint::{render_with, Frame, Item};
use nexus_text::{GlyphCache, DEFAULT_GLYPH_BUDGET};
use tiny_skia::{Color, Pixmap};

/// Rows of cards with shadows, rounded clips, gradients, pictures, rotations, opacity and filters, so that every
/// kind of item crosses a band edge somewhere.
fn page() -> String {
    let mut html = String::from(
        "<style>
         .c { width: 280px; height: 63px; margin: 9px; border-radius: 13px; overflow: hidden; position: relative;
              background: linear-gradient(to bottom right, #e00, #00e 60%, #0c0); box-shadow: 0 6px 18px rgba(0,0,0,.6) }
         .t { font-size: 20px; color: #fff; text-shadow: 2px 3px 5px #000 }
         .r { width: 120px; height: 40px; background: #fa0; transform: rotate(17deg); border: 3px dashed #000 }
         .o { opacity: .5; width: 200px; height: 30px; background: #333; box-shadow: inset 0 0 12px #fff }
         .f { filter: blur(3px); width: 150px; height: 25px; background: #0aa; margin: 7px }
         .b { width: 250px; height: 46px; margin-top: -30px; position: relative; backdrop-filter: blur(6px); background: rgba(255,255,255,.3) }
         .m { width: 260px; height: 35px; margin-top: -20px; position: relative; mix-blend-mode: multiply; background: #cc8 }
         img { width: 90px; height: 57px; border-radius: 9px }
         </style>",
    );
    for i in 0..14 {
        html += &format!("<div class=c><span class=t>card {i}</span><img src=p.png></div><div class=r></div><div class=o>half</div><div class=f></div><div class=b></div><div class=m></div>");
    }
    html
}

#[test]
fn bands_look_like_one_piece() {
    let (mut list, fonts) = build(&page(), 320.0, 1100.0);
    // The pictures of the `<img>`s have no bitmap source in this layout: paint one over some of them.
    for i in 0..12 {
        let y = 40.0 + 190.0 * i as f32;
        list.push(Item::Image {
            key: "p".into(),
            tile: rect(200.0, y, 77.0, 49.0),
            repeat: [false, false],
            clip: rect(200.0, y, 77.0, 49.0),
            radii: Default::default(),
            alpha: 1.0,
            mask: None,
        });
    }
    let mut images = TestBitmaps::default();
    let pixels: Vec<[u8; 4]> = (0..32 * 32).map(|i| [(i * 7 % 256) as u8, (i / 32 * 8) as u8, 90, 255]).collect();
    images.0.insert("p".into(), bitmap(32, 32, &pixels));
    // Bands are cut around what `backdrop-filter` reads; without any they are cut anywhere.
    let mut plain = list.clone();
    for item in &mut plain.items {
        if let Item::PushTransform { fx, .. } = item
            && fx.as_ref().is_some_and(|f| !f.backdrop.is_empty())
        {
            *fx = None;
        }
    }
    for (list, scale) in [(&list, 1.0f32), (&list, 1.25), (&list, 0.8), (&plain, 1.0), (&plain, 1.25)] {
        let (w, h) = (400, 1000);
        let mut frame = Frame::new(w, h, scale).unwrap();
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        for scroll in [0.0f32, 77.0, 333.0, 420.0, 1600.0] {
            frame.invalidate();
            frame.render_with(list, scroll, &fonts, &mut glyphs, &images);
            let mut whole = Pixmap::new(w, h).unwrap();
            whole.fill(Color::WHITE);
            let top = nexus_paint::device_scroll(scroll, scale);
            render_with(list, &mut whole.as_mut(), top, scale, &fonts, &mut GlyphCache::new(DEFAULT_GLYPH_BUDGET), &images);
            let differing = frame.rgba().chunks_exact(4).zip(whole.data().chunks_exact(4)).filter(|(a, b)| a != b).count();
            let worst = frame.rgba().iter().zip(whole.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert_eq!((differing, worst), (0, 0), "scale {scale} scroll {scroll}");
        }
    }
}

/// What is held against the window (a frosted header, a veil, a tall dialog) is painted in bands too.
#[test]
fn overlays_in_bands_look_like_one_piece() {
    let html = page()
        + "<style>
           .veil { position: fixed; top: 0; left: 0; width: 100%; height: 100%; background: #000; opacity: .4 }
           .head { position: fixed; top: 0; left: 0; width: 100%; height: 56px; background: rgba(255,255,255,.5); backdrop-filter: blur(20px) }
           .dialog { position: fixed; top: 30px; left: 40px; width: 230px; height: 900px; background: #fff; border-radius: 28px; box-shadow: 0 9px 30px #000 }
           .dialog i { display: block; margin: 31px; height: 60px; border-radius: 30px; background: rgba(0,90,200,.7) }
           .glass { position: fixed; top: 380px; left: 10px; width: 280px; height: 90px; backdrop-filter: blur(9px); border: 2px solid #f00 }
           </style><div class=veil></div><div class=head>head</div><div class=dialog>"
        + &"<i></i>text".repeat(8)
        + "</div><div class=glass></div>";
    for scale in [1.0f32, 1.25] {
        let (w, h) = (400, 1000);
        let (list, fonts) = build(&html, 400.0 / scale, 1000.0 / scale);
        assert!(list.overlays.len() >= 4, "{}", list.overlays.len());
        let images = TestBitmaps::default();
        let mut frame = Frame::new(w, h, scale).unwrap();
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        for scroll in [0.0f32, 210.0, 700.0] {
            frame.render_with(&list, scroll, &fonts, &mut glyphs, &images);
            let mut whole = Pixmap::new(w, h).unwrap();
            whole.fill(Color::WHITE);
            let top = nexus_paint::device_scroll(scroll, scale);
            let mut fresh = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
            render_with(&list, &mut whole.as_mut(), top, scale, &fonts, &mut fresh, &images);
            for ov in &list.overlays {
                assert_eq!(ov.at, ov.until, "nothing of the page lies over these");
                // The header reads only the rows it covers: like the frame, it gets those alone.
                let rows = ov.list.bounds.iter().filter(|b| b.height < 1.0e6).fold((f32::MAX, f32::MIN), |(a, z), b| (a.min(b.y), z.max(b.y + b.height)));
                let row = |y: f32, more: i32| (nexus_paint::device_scroll(y, scale) + more).clamp(0, h as i32);
                let (first, last) = (row(rows.0, -4), row(rows.1, 4));
                let stride = w as usize * 4;
                let part = &mut whole.data_mut()[first as usize * stride..last as usize * stride];
                let mut part = tiny_skia::PixmapMut::from_bytes(part, w, (last - first) as u32).unwrap();
                render_with(&ov.list, &mut part, first, scale, &fonts, &mut fresh, &images);
            }
            let differing = frame.rgba().chunks_exact(4).zip(whole.data().chunks_exact(4)).filter(|(a, b)| a != b).count();
            assert_eq!(differing, 0, "scale {scale} scroll {scroll}");
        }
    }
}

/// Pictures that arrive while overlays are up change the window like painting it anew, wherever they are.
#[test]
fn partial_renders_under_overlays_look_like_whole_ones() {
    let html = "<style>.head { position: fixed; top: 0; left: 0; width: 100%; height: 56px; background: rgba(255,255,255,.5); backdrop-filter: blur(20px) }
                .menu { position: fixed; top: 300px; left: 20px; width: 90px; height: 80px; background: rgba(0,90,0,.5) }</style>
                <div style='height:3000px;background:linear-gradient(#e00,#00e)'></div><div class=head>head</div><div class=menu></div>";
    let (mut list, fonts) = build(html, 400.0, 600.0);
    for (key, y) in [("a", 20.0), ("b", 200.0), ("c", 330.0), ("d", 560.0)] {
        let r = rect(10.0, y, 150.0, 70.0);
        list.push(Item::Image { key: key.into(), tile: r, repeat: [false, false], clip: r, radii: Default::default(), alpha: 1.0, mask: None });
    }
    let mut images = TestBitmaps::default();
    let mut frame = Frame::new(400, 600, 1.0).unwrap();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    for (step, (key, scroll)) in [("b", 0.0f32), ("a", 0.0), ("d", 0.0), ("c", 90.0), ("a", 90.0), ("c", 0.0)].into_iter().enumerate() {
        images.0.insert(key.into(), bitmap(1, 1, &[[40 * step as u8, 200, 90, 255]]));
        frame.image_arrived(&list, key);
        frame.render_with(&list, scroll, &fonts, &mut glyphs, &images);
        let mut fresh = Frame::new(400, 600, 1.0).unwrap();
        fresh.render_with(&list, scroll, &fonts, &mut glyphs, &images);
        assert!(frame.rgba() == fresh.rgba(), "step {step}");
    }
}

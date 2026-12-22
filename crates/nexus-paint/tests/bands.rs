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
    // `backdrop-filter` keeps a list in one piece; without it the rest is checked in bands.
    let mut plain = list.clone();
    for item in &mut plain.items {
        if let Item::PushTransform { fx, .. } = item
            && fx.as_ref().is_some_and(|f| !f.backdrop.is_empty())
        {
            *fx = None;
        }
    }
    for (list, scale) in [(&list, 1.0f32), (&plain, 1.0), (&plain, 1.25)] {
        let (w, h) = (400, 1000);
        let mut frame = Frame::new(w, h, scale).unwrap();
        let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
        for scroll in [0.0f32, 333.0, 1600.0] {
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

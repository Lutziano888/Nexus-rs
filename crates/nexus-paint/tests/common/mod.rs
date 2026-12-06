#![allow(dead_code)]

use nexus_css::Rgba;
use nexus_layout::Rect;
use nexus_paint::{render, DisplayList, RenderStats};
use nexus_text::{testfont, FaceId, Family, Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use tiny_skia::{Color, Pixmap};

pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 255 };
pub const WHITE: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };
pub const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
pub const GREEN: Rgba = Rgba { r: 0, g: 128, b: 0, a: 255 };
pub const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };
pub const ORANGE: Rgba = Rgba { r: 255, g: 165, b: 0, a: 255 };
pub const GRAY: Rgba = Rgba { r: 128, g: 128, b: 128, a: 255 };

/// The pixel values of opaque black and white.
pub const BLACK_PX: [u8; 4] = [0, 0, 0, 255];
pub const WHITE_PX: [u8; 4] = [255, 255, 255, 255];

/// The test fonts of M3: every character of "Test" is a 10 × 10 em box.
pub fn fonts() -> Fonts {
    Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test")
}

/// The test fonts with the face "Test" loaded, and that face. Every call gives the same face id.
pub fn loaded_fonts() -> (Fonts, FaceId) {
    let mut f = fonts();
    let g = f.group(&[Family::Name("Test")], 400, false);
    let face = f.primary(g);
    (f, face)
}

pub fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect { x, y, width, height }
}

/// `list` rendered from device row `top` into a white `w` × `h` pixmap.
pub fn draw(list: &DisplayList, w: u32, h: u32, top: i32, scale: f32) -> Pixmap {
    draw_stats(list, w, h, top, scale).0
}

/// Like [`draw`], with the render statistics.
pub fn draw_stats(list: &DisplayList, w: u32, h: u32, top: i32, scale: f32) -> (Pixmap, RenderStats) {
    let mut p = Pixmap::new(w, h).expect("pixmap");
    p.fill(Color::WHITE);
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let stats = render(list, &mut p.as_mut(), top, scale, &fonts, &mut glyphs);
    (p, stats)
}

/// RGBA of pixel (x, y); the pixmaps here are opaque, so premultiplied = straight.
pub fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * p.width() as usize + x as usize) * 4;
    let d = p.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

/// True if every pixel of `p` is `v`.
pub fn all_px(p: &Pixmap, v: [u8; 4]) -> bool {
    p.data().chunks_exact(4).all(|c| c == v)
}

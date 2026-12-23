#![allow(dead_code)]

use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin, Rgba};
use nexus_dom::{parse_html, Document};
use nexus_layout::{build_box_tree, layout, BoxTree, Rect};
use nexus_paint::{build_display_list, render, render_with, Bitmaps, DisplayList, Frame, RenderStats};
use nexus_text::{testfont, FaceId, Family, Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use tiny_skia::{Color, IntSize, Pixmap};

use std::collections::HashMap;
use std::sync::Arc;

use nexus_image::Bitmap;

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

/// Decoded bitmaps by key, for the tests.
#[derive(Default)]
pub struct TestBitmaps(pub HashMap<String, Bitmap>);

impl Bitmaps for TestBitmaps {
    fn bitmap(&self, key: &str) -> Option<&Bitmap> {
        self.0.get(key)
    }
}

/// A `w` × `h` bitmap from premultiplied RGBA pixels, row by row.
pub fn bitmap(w: u32, h: u32, pixels: &[[u8; 4]]) -> Bitmap {
    let data: Vec<u8> = pixels.iter().flatten().copied().collect();
    Bitmap::new(w, h, Arc::from(data)).expect("bitmap")
}

/// Like [`draw`], with the bitmaps `images`.
pub fn draw_with(list: &DisplayList, w: u32, h: u32, top: i32, scale: f32, images: &dyn Bitmaps) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("pixmap");
    p.fill(Color::WHITE);
    let (fonts, _) = loaded_fonts();
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    render_with(list, &mut p.as_mut(), top, scale, &fonts, &mut glyphs, images);
    p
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

/// Prepended to every page of [`build`], as in the M3 layout tests: with the test font every character is 10 px
/// wide and a line is 10 px high (ascent 8, descent 2).
pub const BASE: &str = "<style>body{margin:0;font-size:10px}</style>";

/// `BASE` + `html` styled with the UA sheet and the page's `<style>` elements, laid out in a `w` × `h` viewport;
/// with the fonts its box tree was built with.
pub fn lay(html: &str, w: f32, h: f32) -> (Document, BoxTree, Fonts) {
    let doc = parse_html(&format!("{BASE}{html}"));
    let css: String = doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("style"))
        .map(|n| doc.text_content(n))
        .collect();
    let author = parse_stylesheet(&css, Origin::Author);
    let styles = compute_styles(&doc, &[ua_stylesheet(), &author], &Device { width: w, height: h, scale: 1.0, dark: false });
    let mut fonts = fonts();
    let mut tree = build_box_tree(&doc, &styles, &mut fonts);
    layout(&mut tree, w, h);
    (doc, tree, fonts)
}

/// The display list of [`lay`]`(html, w, h)` and the fonts it was built with.
pub fn build(html: &str, w: f32, h: f32) -> (DisplayList, Fonts) {
    let (doc, tree, fonts) = lay(html, w, h);
    (build_display_list(&doc, &tree, &fonts), fonts)
}

/// The display list dump of `BASE` + `html` in an 800 × 600 viewport.
pub fn list(html: &str) -> String {
    let (list, fonts) = build(html, 800.0, 600.0);
    list.dump(&fonts)
}

/// `BASE` + `html` painted into a `w` × `h` device px frame at `scale`, not scrolled.
pub fn paint(html: &str, w: u32, h: u32, scale: f32) -> Pixmap {
    let (list, fonts) = build(html, w as f32 / scale, h as f32 / scale);
    let mut frame = Frame::new(w, h, scale).expect("frame");
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    frame.render(&list, 0.0, &fonts, &mut glyphs);
    Pixmap::from_vec(frame.rgba().to_vec(), IntSize::from_wh(w, h).expect("size")).expect("pixmap")
}

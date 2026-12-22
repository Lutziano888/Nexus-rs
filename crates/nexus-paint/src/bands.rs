//! A large area of a frame painted on several threads: its rows are split into bands, each thread paints one with a
//! glyph cache of its own. The pixels are those of painting the area in one go.

use std::collections::HashMap;
use std::sync::OnceLock;

use nexus_image::Bitmap;
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use tiny_skia::{Color, PixmapMut};

use crate::image::Bitmaps;
use crate::list::{DisplayList, Item};
use crate::raster::render_with;

/// Rows a band has at least: below this a thread costs more than it saves.
const MIN_BAND: u32 = 200;
/// Threads at most: beyond this the memory bandwidth decides.
const MAX_THREADS: usize = 4;

/// Threads to paint with, the caller's included: one per core, at most four (`NEXUS_PAINT_THREADS` overrides; 1 is off).
fn threads() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        let asked = std::env::var("NEXUS_PAINT_THREADS").ok().and_then(|v| v.parse::<usize>().ok());
        asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_THREADS)).clamp(1, 16)
    })
}

/// The bitmaps of the images of a list, looked up before painting so that the threads can share them.
struct Looked<'a>(HashMap<&'a str, &'a Bitmap>);

impl Bitmaps for Looked<'_> {
    fn bitmap(&self, key: &str) -> Option<&Bitmap> {
        self.0.get(key).copied()
    }
}

/// What the threads of a frame keep between paints.
#[derive(Default)]
pub(crate) struct Painter {
    /// The glyph caches of the other threads.
    caches: Vec<GlyphCache>,
}

impl Painter {
    /// Fills `data` (`width` pixels per row) with `base` and, over it, `canvas`, and paints the items of `list` from
    /// document device row `top` on. Returns the number of items painted (one reaching into two bands counts twice).
    #[allow(clippy::too_many_arguments)]
    pub fn paint<'a>(
        &mut self,
        list: &'a DisplayList,
        data: &mut [u8],
        width: u32,
        top: i32,
        scale: f32,
        fonts: &Fonts,
        glyphs: &mut GlyphCache,
        images: &'a dyn Bitmaps,
        base: Color,
        canvas: Option<Color>,
    ) -> u32 {
        let stride = width as usize * 4;
        let rows = (data.len() / stride) as u32;
        let paint = |slice: &mut [u8], top: i32, glyphs: &mut GlyphCache, images: &dyn Bitmaps| -> u32 {
            let Some(mut target) = PixmapMut::from_bytes(slice, width, (slice.len() / stride) as u32) else { return 0 };
            target.fill(base);
            if let Some(c) = canvas {
                target.fill(c);
            }
            render_with(list, &mut target, top, scale, fonts, glyphs, images).items
        };
        // What `backdrop-filter` blurs reaches over the edge of a band: such a page is painted in one go.
        let n = if list.reads_back() { 1 } else { threads().min((rows / MIN_BAND) as usize) };
        if n < 2 {
            return paint(data, top, glyphs, images);
        }
        let mut looked = HashMap::new();
        for item in &list.items {
            if let Item::Image { key, .. } = item
                && let Some(bitmap) = images.bitmap(key)
            {
                looked.insert(&**key, bitmap);
            }
        }
        let looked = Looked(looked);
        while self.caches.len() < n - 1 {
            self.caches.push(GlyphCache::new(DEFAULT_GLYPH_BUDGET / 2));
        }
        let height = rows.div_ceil(n as u32);
        std::thread::scope(|s| {
            let (paint, looked) = (&paint, &looked);
            let mut bands = data.chunks_mut(height as usize * stride).enumerate();
            let first = bands.next();
            let others: Vec<_> = bands
                .zip(&mut self.caches)
                .map(|((i, slice), cache)| s.spawn(move || paint(slice, top.saturating_add((i as u32 * height) as i32), cache, looked)))
                .collect();
            let mine = first.map_or(0, |(_, slice)| paint(slice, top, glyphs, looked));
            mine + others.into_iter().map(|t| t.join().unwrap_or(0)).sum::<u32>()
        })
    }
}

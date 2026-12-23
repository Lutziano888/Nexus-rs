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
pub(crate) fn threads() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        let asked = std::env::var("NEXUS_PAINT_THREADS").ok().and_then(|v| v.parse::<usize>().ok());
        asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_THREADS)).clamp(1, 16)
    })
}

/// Pixels a thread copies at least: below this it costs more than it saves.
const MIN_COPY: usize = 400_000;

/// Has `copy` fill `to` from `from`, which holds `each` values for every one of `to`, on several threads if there is much.
pub(crate) fn copy_in_parts<T: Send>(to: &mut [T], from: &[u8], each: usize, copy: impl Fn(&mut [T], &[u8]) + Copy + Send) {
    let pixels = to.len() * each / 4;
    let part = to.len().div_ceil(threads().min(pixels / MIN_COPY).max(1)).max(1).next_multiple_of(4);
    std::thread::scope(|s| {
        let mut parts = to.chunks_mut(part).zip(from.chunks(part * each));
        let mine = parts.next();
        for (to, from) in parts {
            s.spawn(move || copy(to, from));
        }
        if let Some((to, from)) = mine {
            copy(to, from);
        }
    });
}

/// Where to cut `rows` rows into at most `n` bands of about the same height, without cutting through one of the
/// stretches `whole` (from, end): the first rows of the second band and those after it, ascending. A cut that would
/// lie in a stretch moves to its nearer end.
fn cuts(rows: u32, n: usize, whole: &[(i64, i64)]) -> Vec<u32> {
    // Stretches that overlap count as one.
    let mut sorted = whole.to_vec();
    sorted.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (a, z) in sorted {
        match merged.last_mut() {
            Some(last) if a < last.1 => last.1 = last.1.max(z),
            _ => merged.push((a, z)),
        }
    }
    let mut out: Vec<u32> = Vec::new();
    for i in 1..n as i64 {
        let at = rows as i64 * i / n as i64;
        let at = match merged.iter().find(|&&(a, z)| a < at && at < z) {
            Some(&(a, z)) if (at - a <= z - at && a > 0) || z >= rows as i64 => a,
            Some(&(_, z)) => z,
            None => at,
        };
        if at > out.last().map_or(0, |&l| l as i64) && at < rows as i64 {
            out.push(at as u32);
        }
    }
    out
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
        let paint = |target: &mut PixmapMut<'_>, first: u32, glyphs: &mut GlyphCache, images: &dyn Bitmaps| -> u32 {
            target.fill(base);
            if let Some(c) = canvas {
                target.fill(c);
            }
            render_with(list, target, top.saturating_add(first as i32), scale, fonts, glyphs, images).items
        };
        // Looking for what must stay whole walks the list: only when there is something to split.
        let whole = if rows < 2 * MIN_BAND { Vec::new() } else { list.whole_rows(top, scale) };
        self.split(data, width, &whole, &list.items, glyphs, images, &paint)
    }

    /// Paints `data` (`width` pixels per row) with `paint`, on several threads if it is large: `paint` gets some of the
    /// rows, the first of them, and what to paint with, and returns the number of items painted. No cut goes through
    /// the stretches of rows `whole`. `items` are those with the images that `paint` may ask for.
    #[allow(clippy::too_many_arguments)]
    pub fn split<'a>(
        &mut self,
        data: &mut [u8],
        width: u32,
        whole: &[(i64, i64)],
        items: impl IntoIterator<Item = &'a Item>,
        glyphs: &mut GlyphCache,
        images: &'a dyn Bitmaps,
        paint: &(dyn Fn(&mut PixmapMut<'_>, u32, &mut GlyphCache, &dyn Bitmaps) -> u32 + Sync),
    ) -> u32 {
        let stride = width as usize * 4;
        let rows = (data.len() / stride) as u32;
        let paint = |slice: &mut [u8], first: u32, glyphs: &mut GlyphCache, images: &dyn Bitmaps| -> u32 {
            let rows = (slice.len() / stride) as u32;
            PixmapMut::from_bytes(slice, width, rows).map_or(0, |mut target| paint(&mut target, first, glyphs, images))
        };
        let n = threads().min((rows / MIN_BAND) as usize);
        let cuts = if n < 2 { Vec::new() } else { cuts(rows, n, whole) };
        if cuts.is_empty() {
            return paint(data, 0, glyphs, images);
        }
        let mut looked = HashMap::new();
        for item in items {
            if let Item::Image { key, .. } = item
                && let Some(bitmap) = images.bitmap(key)
            {
                looked.insert(&**key, bitmap);
            }
        }
        let looked = Looked(looked);
        while self.caches.len() < cuts.len() {
            self.caches.push(GlyphCache::new(DEFAULT_GLYPH_BUDGET / 2));
        }
        std::thread::scope(|s| {
            let (paint, looked) = (&paint, &looked);
            let (first, mut rest) = data.split_at_mut(cuts[0] as usize * stride);
            let mut others = Vec::with_capacity(cuts.len());
            for (i, (&from, cache)) in cuts.iter().zip(&mut self.caches).enumerate() {
                let until = cuts.get(i + 1).copied().unwrap_or(rows);
                let (slice, after) = rest.split_at_mut((until - from) as usize * stride);
                rest = after;
                others.push(s.spawn(move || paint(slice, from, cache, looked)));
            }
            let mine = paint(first, 0, glyphs, looked);
            mine + others.into_iter().map(|t| t.join().unwrap_or(0)).sum::<u32>()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::cuts;

    #[test]
    fn cuts_go_around_what_must_stay_whole() {
        assert_eq!(cuts(900, 3, &[]), [300, 600]);
        // To the nearer end; stretches that overlap are one.
        assert_eq!(cuts(900, 3, &[(290, 400)]), [290, 600]);
        assert_eq!(cuts(900, 3, &[(200, 310), (305, 320)]), [320, 600]);
        // One that reaches out of the picture moves the cut to the end that lies in it.
        assert_eq!(cuts(900, 3, &[(-50, 500)]), [500, 600]);
        assert_eq!(cuts(900, 3, &[(310, 2000)]), [300, 310]);
        // Two cuts at one place are one; nothing to cut is no cut.
        assert_eq!(cuts(900, 3, &[(250, 700)]), [250, 700]);
        assert_eq!(cuts(900, 3, &[(-5, 700)]), [700]);
        assert!(cuts(900, 3, &[(-5, 905)]).is_empty());
    }
}

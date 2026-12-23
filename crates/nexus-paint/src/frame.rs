//! The frame: one window-sized pixmap that scrolls by shifting rows and painting only the exposed band.

use std::path::Path;
use std::time::Instant;

use nexus_css::Rgba;
use nexus_text::{Fonts, GlyphCache};
use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::bands::Painter;
use crate::image::{Bitmaps, NoImages};
use crate::list::{DisplayList, Item};
use crate::raster::{render_range, render_with, snap};

/// The most pixels per side of a frame.
const MAX_SIDE: u32 = 16_384;

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    /// The whole image was painted (not only an exposed band).
    pub full: bool,
    /// Device rows painted.
    pub rows: u32,
    /// Display list items painted (not culled).
    pub items: u32,
    /// Time spent in [`Frame::render`] or [`Frame::render_with`].
    pub ms: f64,
}

/// The top and bottom edge in px of what `list` paints, ignoring the markers whose bounds are everywhere.
fn vertical_extent(list: &DisplayList) -> Option<(f32, f32)> {
    let mut e: Option<(f32, f32)> = None;
    for b in &list.bounds {
        if !(b.height.is_finite() && b.height < 1.0e6) {
            continue;
        }
        let (a, z) = (b.y, b.y + b.height);
        e = Some(e.map_or((a, z), |(y0, y1)| (y0.min(a), y1.max(z))));
    }
    e
}

/// The device row at the top of the window for `scroll` px: negative and NaN count as 0.
pub fn device_scroll(scroll: f32, scale: f32) -> i32 {
    snap(scroll.max(0.0), scale)
}

fn valid(width: u32, height: u32, scale: f32) -> bool {
    (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height) && scale.is_finite() && scale > 0.0
}

pub struct Frame {
    pixmap: Pixmap,
    /// The page with the overlays of the list painted over it; only while the list has overlays.
    out: Option<Pixmap>,
    scale: f32,
    /// The document device row shown in row 0; `None` when the content is not valid.
    top: Option<i32>,
    /// The generation and canvas of the list the content shows.
    shown: Option<(u64, Rgba)>,
    /// Document device rows (first, end) to paint again: an image arrived there.
    damage: Option<(i32, i32)>,
    /// Paints large areas on several threads.
    painter: Painter,
    /// Rows (first, end) the last render changed in the pixels shown; `None`: all of them.
    changed: Option<Vec<(u32, u32)>>,
    /// Rows the overlays of the last render covered.
    covered: Vec<(u32, u32)>,
}

/// Sorts `rows` and joins those that overlap or touch.
fn merge(rows: &mut Vec<(u32, u32)>) {
    rows.sort_unstable();
    rows.dedup_by(|next, last| {
        let joined = next.0 <= last.1;
        if joined {
            last.1 = last.1.max(next.1);
        }
        joined
    });
}

impl Frame {
    /// A frame of `width` × `height` device px; `None` for a side of 0 or above 16 384 or a bad scale.
    pub fn new(width: u32, height: u32, scale: f32) -> Option<Frame> {
        if !valid(width, height, scale) {
            return None;
        }
        Some(Frame { pixmap: Pixmap::new(width, height)?, out: None, scale, top: None, shown: None, damage: None, painter: Painter::default(), changed: None, covered: Vec::new() })
    }

    /// Changes size and scale; the content becomes invalid. False (and nothing changed) for a bad
    /// size or scale or if the pixmap cannot be allocated.
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> bool {
        if !valid(width, height, scale) {
            return false;
        }
        if (width, height) != (self.pixmap.width(), self.pixmap.height()) {
            let Some(p) = Pixmap::new(width, height) else { return false };
            self.pixmap = p;
            self.out = None;
        }
        self.scale = scale;
        self.top = None;
        true
    }

    /// The next [`Frame::render`] paints everything.
    pub fn invalidate(&mut self) {
        self.top = None;
    }

    /// The bitmap of `key` arrived: the next render paints the rows again that its images in `list` cover.
    pub fn image_arrived(&mut self, list: &DisplayList, key: &str) {
        for (item, b) in list.items.iter().zip(&list.bounds) {
            let Item::Image { key: k, .. } = item else { continue };
            if &**k != key {
                continue;
            }
            // A pixel more on each side for soft edges; the casts saturate.
            let (y0, y1) = (snap(b.y, self.scale).saturating_sub(1), snap(b.y + b.height, self.scale).saturating_add(1));
            self.damage = Some(self.damage.map_or((y0, y1), |(a, z)| (a.min(y0), z.max(y1))));
        }
    }

    /// `list` replaces `before`, which the content shows: the next render paints only the rows that changed. Where
    /// that cannot be told, nothing happens and the render paints everything, as for any other list.
    pub fn list_changed(&mut self, list: &DisplayList, before: &DisplayList) {
        if self.shown != Some((before.generation(), before.canvas)) {
            return;
        }
        let Some(rows) = list.changed_rows(before) else { return };
        if let Some((y0, y1)) = rows {
            // Two pixels more on each side for soft edges; the casts saturate.
            let (y0, y1) = (snap(y0, self.scale).saturating_sub(2), snap(y1, self.scale).saturating_add(2));
            self.damage = Some(self.damage.map_or((y0, y1), |(a, z)| (a.min(y0), z.max(y1))));
        }
        self.shown = Some((list.generation(), list.canvas));
    }

    /// Paints `list` scrolled by `scroll` px. `fonts` and `glyphs` must be the [`Fonts`] the list was built with and
    /// a [`GlyphCache`] used with only those (a `FaceId` indexes one `Fonts`). A list that is not the one the
    /// content shows (another list, or changed by its methods since: see [`DisplayList::generation`]) is painted
    /// in full; the same list at the same position paints nothing. Scrolling by less than the frame height moves the rows
    /// that stay visible and paints only the exposed band; anything else paints the whole image. Images paint nothing
    /// (see [`Frame::render_with`]).
    pub fn render(&mut self, list: &DisplayList, scroll: f32, fonts: &Fonts, glyphs: &mut GlyphCache) -> FrameStats {
        self.render_with(list, scroll, fonts, glyphs, &NoImages)
    }

    /// Like [`Frame::render`], with images painted from the bitmaps of `images`. A bitmap that arrives later does not
    /// show by itself: [`Frame::invalidate`] (or a new list) repaints.
    pub fn render_with(
        &mut self,
        list: &DisplayList,
        scroll: f32,
        fonts: &Fonts,
        glyphs: &mut GlyphCache,
        images: &dyn Bitmaps,
    ) -> FrameStats {
        let start = Instant::now();
        let (w, h) = (self.pixmap.width(), self.pixmap.height());
        let t = device_scroll(scroll, self.scale);
        let base = Color::WHITE;
        let canvas = list.canvas;
        let scale = self.scale;
        let mut stats = FrameStats::default();
        // (first row, row count, document row of the band's first row)
        let key = (list.generation(), canvas);
        let band = match self.top {
            Some(_) if self.shown != Some(key) => {
                stats.full = true;
                Some((0, h, t))
            }
            Some(old) if old == t => None,
            Some(old) if ((t as i64 - old as i64).unsigned_abs()) < h as u64 => {
                let d = (t as i64 - old as i64) as i32;
                let n = d.unsigned_abs();
                let stride = w as usize * 4;
                let data = self.pixmap.data_mut();
                if d > 0 {
                    data.copy_within(n as usize * stride.., 0);
                    Some((h - n, n, t + (h - n) as i32))
                } else {
                    data.copy_within(..(h - n) as usize * stride, n as usize * stride);
                    Some((0, n, t))
                }
            }
            _ => {
                stats.full = true;
                Some((0, h, t))
            }
        };
        // Rows with an image that arrived, unless the band covers them anyway.
        let damaged = self.damage.take().and_then(|(y0, y1)| {
            let at = |y: i32| (y as i64 - t as i64).clamp(0, h as i64) as u32;
            let (first, end) = (at(y0), at(y1));
            let covered = band.is_some_and(|(b, rows, _)| b <= first && end <= b + rows);
            (first < end && !covered).then(|| (first, end - first, t + first as i32))
        });
        // A band that is painted here moved the rows or covers them all.
        self.changed = band.is_none().then(|| damaged.iter().map(|&(first, rows, _)| (first, first + rows)).collect());
        let mut painted = 0;
        for (first, rows, doc_top) in band.into_iter().chain(damaged) {
            let stride = w as usize * 4;
            let data = self.pixmap.data_mut();
            let slice = &mut data[first as usize * stride..(first + rows) as usize * stride];
            let canvas = (canvas.a > 0).then(|| {
                let a = canvas.a as u32;
                let mix = |v: u8| ((v as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
                Color::from_rgba8(mix(canvas.r), mix(canvas.g), mix(canvas.b), 255)
            });
            stats.items += self.painter.paint(list, slice, w, doc_top, scale, fonts, glyphs, images, base, canvas);
            painted += rows;
            stats.rows = painted;
        }
        self.top = Some(t);
        self.shown = Some(key);
        self.overlays(list, scroll, t, fonts, glyphs, images, &mut stats);
        stats.ms = start.elapsed().as_secs_f64() * 1000.0;
        stats
    }

    /// Paints the overlays of `list` over a copy of the page (`out`), each moved by its anchor for `scroll`; the page
    /// itself stays as it is, so that scrolling can shift its rows. Without overlays `out` is dropped.
    #[allow(clippy::too_many_arguments)]
    fn overlays(
        &mut self,
        list: &DisplayList,
        scroll: f32,
        top: i32,
        fonts: &Fonts,
        glyphs: &mut GlyphCache,
        images: &dyn Bitmaps,
        stats: &mut FrameStats,
    ) {
        // Where overlays were, the pixels may be others now, whether there are overlays still or not.
        let before = std::mem::take(&mut self.covered);
        if let Some(changed) = &mut self.changed {
            changed.extend(before);
            merge(changed);
        }
        // What `out` still shows of the render before; a new one shows nothing yet.
        let mut stale = self.changed.clone();
        if list.overlays.is_empty() {
            self.out = None;
            return;
        }
        let (w, h) = (self.pixmap.width(), self.pixmap.height());
        let out = match &mut self.out {
            Some(out) if (out.width(), out.height()) == (w, h) => out,
            slot => match Pixmap::new(w, h) {
                Some(p) => {
                    stale = None;
                    slot.insert(p)
                }
                None => return,
            },
        };
        let view_h = h as f32 / self.scale;
        let stride = w as usize * 4;
        // Only the rows where the page or an overlay changed: the whole window is several megabytes.
        for (first, last) in stale.unwrap_or_else(|| vec![(0, h)]) {
            let rows = first.min(h) as usize * stride..last.min(h) as usize * stride;
            out.data_mut()[rows.clone()].copy_from_slice(&self.pixmap.data()[rows]);
        }
        for ov in &list.overlays {
            let moved = snap(ov.anchor.offset(scroll, view_h), self.scale);
            // Only the rows the overlay can touch are painted (over the page again, too): most overlays are bars
            // or drawers, and painting the whole window for each one costs more than the page itself.
            let Some((y0, y1)) = vertical_extent(&ov.list) else { continue };
            let first = (snap(y0, self.scale) as i64 - 4 - (top as i64 - moved as i64)).clamp(0, h as i64) as u32;
            let last = (snap(y1, self.scale) as i64 + 4 - (top as i64 - moved as i64)).clamp(0, h as i64) as u32;
            if last <= first {
                continue;
            }
            self.covered.push((first, last));
            if let Some(changed) = &mut self.changed {
                changed.push((first, last));
            }
            let data = out.data_mut();
            let slice = &mut data[first as usize * stride..last as usize * stride];
            let (first, scale) = (first as i32, self.scale);
            // What the page painted after it in its stacking context goes over it.
            let over = ov.at.min(list.items.len())..ov.until.min(list.items.len());
            let mut whole = ov.list.whole_rows(top - moved + first, scale);
            if !over.is_empty() {
                whole.extend(list.whole_rows(top + first, scale));
            }
            let paint = |target: &mut PixmapMut<'_>, row: u32, glyphs: &mut GlyphCache, images: &dyn Bitmaps| {
                let first = first + row as i32;
                let mut items = render_with(&ov.list, target, top - moved + first, scale, fonts, glyphs, images).items;
                if !over.is_empty() {
                    items += render_range(list, over.clone(), target, top + first, scale, fonts, glyphs, images).items;
                }
                items
            };
            let items = ov.list.items.iter().chain(list.items.get(over.clone()).unwrap_or_default());
            stats.items += self.painter.split(slice, w, &whole, items, glyphs, images, &paint);
        }
        if let Some(changed) = &mut self.changed {
            merge(changed);
        }
        stats.rows = h;
    }

    /// The pixmap to show: the page, with the overlays if there are any.
    fn shown_pixmap(&self) -> &Pixmap {
        self.out.as_ref().unwrap_or(&self.pixmap)
    }

    /// The document device row shown in the first row; `None` before the first render.
    pub fn top(&self) -> Option<i32> {
        self.top
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The pixels as RGBA, row by row (opaque after a render, so premultiplied = straight).
    pub fn rgba(&self) -> &[u8] {
        self.shown_pixmap().data()
    }

    /// The rows (first, end) whose pixels the last render changed, from top to bottom and apart from each other; `None`
    /// if it may have been all of them. Whoever copied the pixels after the render before needs to copy only these.
    pub fn changed_rows(&self) -> Option<&[(u32, u32)]> {
        self.changed.as_deref()
    }

    /// The pixels as 0RGB words, row by row; copies `min(out.len(), width × height)` of them.
    pub fn copy_xrgb(&self, out: &mut [u32]) {
        self.copy_xrgb_rows(out, 0, self.pixmap.height());
    }

    /// Like [`Frame::copy_xrgb`], only the rows from `first` to before `end`, each at its place in `out`.
    pub fn copy_xrgb_rows(&self, out: &mut [u32], first: u32, end: u32) {
        let width = self.pixmap.width() as usize;
        let at = |row: u32| row.min(self.pixmap.height()) as usize * width;
        let (from, to) = (at(first), at(end.max(first)).min(out.len()));
        if from >= to {
            return;
        }
        for (o, p) in out[from..to].iter_mut().zip(self.shown_pixmap().data()[from * 4..to * 4].chunks_exact(4)) {
            *o = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
        }
    }

    /// Writes the pixels as a PNG file; the error is the encoder's or the file system's message.
    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        self.shown_pixmap().save_png(path).map_err(|e| e.to_string())
    }
}

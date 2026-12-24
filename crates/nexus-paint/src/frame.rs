//! The frame: one pixmap at least as high as the window that scrolls by painting only the exposed band. Its rows are a
//! ring, so nothing moves, and what it has more than the window can be painted ahead.

use std::cell::OnceCell;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use nexus_css::Rgba;
use nexus_text::{Fonts, GlyphCache};
use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::bands::{Painter, copy_in_parts};
use crate::image::{Bitmaps, NoImages};
use crate::list::{DisplayList, Item, Overlay};
use crate::raster::{render_range, render_with, snap};

/// The most pixels per side of a frame.
const MAX_SIDE: u32 = 16_384;
/// The most stretches of rows a frame remembers to paint again.
const MAX_DAMAGE: usize = 256;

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

/// A render that moved the rows.
struct Moved {
    /// Up by this many rows (down if negative).
    by: i32,
    /// The rows (first, end) of the window that are new: what came into sight and what changed.
    painted: Vec<(u32, u32)>,
    /// What the overlays covered before it.
    overlays: Vec<[u32; 4]>,
}

/// RGBA pixels as 0RGB words.
pub(crate) fn xrgb(out: &mut [u32], data: &[u8]) {
    for (o, p) in out.iter_mut().zip(data.chunks_exact(4)) {
        // Read as one word: byte by byte the compiler makes no vector code of it.
        let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        *o = (v & 0xff) << 16 | v & 0xff00 | v >> 16 & 0xff;
    }
}

/// Paints `list`, whose coordinates are those of the window, over the pixels of `window` (0RGB words, `width` per row):
/// what floats above the page and lets it shine through. Nothing is painted outside `region`, CSS px like the list.
#[allow(clippy::too_many_arguments)]
pub fn paint_over(window: &mut [u32], width: u32, region: nexus_layout::Rect, list: &DisplayList, scale: f32, fonts: &Fonts, glyphs: &mut GlyphCache, images: &dyn Bitmaps) {
    let w = width as usize;
    let rows = window.len().checked_div(w).unwrap_or(0) as u32;
    let at = |v: f32, end: u32| (v * scale).round().clamp(0.0, end as f32) as u32;
    let (x0, x1) = (at(region.x, width) as usize, at(region.x + region.width, width) as usize);
    let (y0, y1) = (at(region.y, rows), at(region.y + region.height, rows));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let Some(mut part) = Pixmap::new(width, y1 - y0) else { return };
    let window = &mut window[y0 as usize * w..y1 as usize * w];
    for (to, from) in part.data_mut().chunks_exact_mut(w * 4).zip(window.chunks_exact(w)) {
        for (p, &v) in to[x0 * 4..x1 * 4].chunks_exact_mut(4).zip(&from[x0..x1]) {
            p.copy_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]);
        }
    }
    render_with(list, &mut part.as_mut(), y0 as i32, scale, fonts, glyphs, images);
    for (to, from) in window.chunks_exact_mut(w).zip(part.data().chunks_exact(w * 4)) {
        xrgb(&mut to[x0..x1], &from[x0 * 4..x1 * 4]);
    }
}

/// Diagnostics: the pixels of a window (0RGB words, `width` per row) as a PNG file.
pub fn save_window(window: &[u32], width: u32, path: &Path) -> Result<(), String> {
    let mut p = Pixmap::new(width, (window.len() as u32).checked_div(width).unwrap_or(0)).ok_or("empty")?;
    for (p, &v) in p.data_mut().chunks_exact_mut(4).zip(window) {
        p.copy_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]);
    }
    p.save_png(path).map_err(|e| e.to_string())
}

/// The edges in px (x0, y0, x1, y1) of what `list` paints and of what its `backdrop-filter`s read, ignoring the markers
/// whose bounds are everywhere.
fn extent(list: &DisplayList) -> Option<[f32; 4]> {
    let mut e: Option<[f32; 4]> = None;
    for (item, b) in list.items.iter().zip(&list.bounds) {
        if b.height.is_finite() && b.height < 1.0e6 {
            let [x0, y0, x1, y1] = e.unwrap_or([b.x, b.y, b.x, b.y]);
            e = Some([x0.min(b.x), y0.min(b.y), x1.max(b.x + b.width), y1.max(b.y + b.height)]);
        }
        if let (Item::PushTransform { fx: Some(fx), .. }, Some([x0, _, x1, _])) = (item, &mut e)
            && !fx.backdrop.is_empty()
        {
            (*x0, *x1) = (x0.min(fx.border_box.x), x1.max(fx.border_box.x + fx.border_box.width));
        }
    }
    e
}

/// The canvas color of a page over white.
pub(crate) fn canvas_color(canvas: Rgba) -> Color {
    let a = canvas.a as u32;
    let mix = |v: u8| ((v as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
    Color::from_rgba8(mix(canvas.r), mix(canvas.g), mix(canvas.b), 255)
}

/// The device row at the top of the window for `scroll` px: negative and NaN count as 0.
pub fn device_scroll(scroll: f32, scale: f32) -> i32 {
    snap(scroll.max(0.0), scale)
}

fn valid(width: u32, height: u32, scale: f32) -> bool {
    (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height) && scale.is_finite() && scale > 0.0
}

pub struct Frame {
    /// The page: row `y` of the document (device px) is in row `(y - origin) mod height` of it.
    pixmap: Pixmap,
    origin: i32,
    /// The document rows (first, end) that are painted, more than those shown perhaps.
    valid: (i32, i32),
    /// The rows of the window.
    height: u32,
    /// The page with the overlays of the list painted over it, right only in `covered`; only while the list has overlays.
    out: Option<Pixmap>,
    /// The whole picture, put together when someone asks for it.
    whole: OnceCell<Pixmap>,
    scale: f32,
    /// The document device row shown in row 0; `None` when the content is not valid.
    top: Option<i32>,
    /// The generation and canvas of the list the content shows.
    shown: Option<(u64, Rgba)>,
    /// Document device rows (first, end) to paint again: something changed there. In no order; they may overlap.
    damage: Vec<(i32, i32)>,
    /// Paints large areas on several threads.
    painter: Painter,
    /// Rows (first, end) the last render changed in the pixels shown; `None`: all of them.
    changed: Option<Vec<(u32, u32)>>,
    /// What the last render did if it moved the rows; `None` if it did not, or painted everything.
    moved: Option<Moved>,
    /// The pixels (x0, y0, x1, y1) the overlays of the last render covered.
    covered: Vec<[u32; 4]>,
}

/// Sorts `rows` and joins those that overlap or touch.
pub(crate) fn merge(rows: &mut Vec<(u32, u32)>) {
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
        Frame::with_spare(width, height, scale, 0)
    }

    /// Like [`Frame::new`], with room for `spare` rows more than are shown, see [`Frame::paint_ahead`].
    pub fn with_spare(width: u32, height: u32, scale: f32, spare: u32) -> Option<Frame> {
        if !valid(width, height, scale) {
            return None;
        }
        let pixmap = Pixmap::new(width, height + spare.min(MAX_SIDE))?;
        Some(Frame { pixmap, origin: 0, valid: (0, 0), height, out: None, whole: OnceCell::new(), scale, top: None, shown: None, damage: Vec::new(), painter: Painter::default(), changed: None, moved: None, covered: Vec::new() })
    }

    /// Changes size and scale; the content becomes invalid. False (and nothing changed) for a bad
    /// size or scale or if the pixmap cannot be allocated.
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> bool {
        if !valid(width, height, scale) {
            return false;
        }
        if (width, height) != (self.pixmap.width(), self.height) {
            // As much room as before, in windows.
            let spare = (self.pixmap.height() - self.height) as u64 * height as u64 / self.height as u64;
            let Some(p) = Pixmap::new(width, height + spare.min(MAX_SIDE as u64) as u32) else { return false };
            self.pixmap = p;
            self.height = height;
            self.out = None;
        }
        self.scale = scale;
        self.top = None;
        self.whole.take();
        self.covered.clear();
        self.moved = None;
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
            let rows = (snap(b.y, self.scale).saturating_sub(1), snap(b.y + b.height, self.scale).saturating_add(1));
            self.damaged(rows);
        }
    }

    /// `list` replaces `before`, which the content shows: the next render paints only the rows that changed. Where
    /// that cannot be told, nothing happens and the render paints everything, as for any other list.
    pub fn list_changed(&mut self, list: &DisplayList, before: &DisplayList) {
        if self.shown == Some((before.generation(), before.canvas)) {
            self.list_replaced(list, before, list.changed_rows(before));
        }
    }

    /// Like [`Frame::list_changed`], with the answer of [`DisplayList::changed_rows`] at hand.
    pub fn list_replaced(&mut self, list: &DisplayList, before: &DisplayList, rows: Option<Vec<(f32, f32)>>) {
        if self.shown != Some((before.generation(), before.canvas)) {
            return;
        }
        let Some(rows) = rows else { return };
        for (y0, y1) in rows {
            // Two pixels more on each side for soft edges; the casts saturate.
            self.damaged((snap(y0, self.scale).saturating_sub(2), snap(y1, self.scale).saturating_add(2)));
        }
        self.shown = Some((list.generation(), list.canvas));
    }

    /// The next render paints the document rows `rows` again.
    fn damaged(&mut self, rows: (i32, i32)) {
        self.damage.push(rows);
        // Nobody rendered for long: it is not worth telling them apart.
        if self.damage.len() > MAX_DAMAGE {
            let all = self.damage.iter().fold(rows, |(a, z), &(y0, y1)| (a.min(y0), z.max(y1)));
            self.damage = vec![all];
        }
    }

    /// The rows of the document (first, end; in device px) between which the next render paints what changed, at the place
    /// scrolled to for `list` (its overlays aside). The outer `None`: that may be anything.
    pub fn pending(&self, list: &DisplayList) -> Option<Option<(i32, i32)>> {
        (self.top.is_some() && self.shown == Some((list.generation(), list.canvas))).then(|| self.damage.iter().copied().reduce(|(a, z), (y0, y1)| (a.min(y0), z.max(y1))))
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
        self.whole.take();
        let h = self.height;
        let t = device_scroll(scroll, self.scale);
        let canvas = list.canvas;
        let mut stats = FrameStats::default();
        let key = (list.generation(), canvas);
        // So far up the rows move, where any stay.
        let by = self.top.filter(|_| self.shown == Some(key)).map(|old| t as i64 - old as i64).filter(|by| by.unsigned_abs() < h as u64);
        let end = t.saturating_add(h as i32);
        // The document rows to paint: what comes into sight and is not painted yet.
        let band = match by {
            Some(0) => None,
            Some(_) => {
                let (from, until) = self.valid;
                self.valid = (from.min(t), until.max(end));
                // The painted rows are at least as many as the window has and reach into it: one end is missing at most.
                if t < from {
                    self.valid.1 = self.valid.1.min(t.saturating_add(self.pixmap.height() as i32));
                    Some((t, from))
                } else {
                    self.valid.0 = self.valid.0.max(end - self.pixmap.height() as i32);
                    Some((until, end)).filter(|_| until < end)
                }
            }
            None => {
                stats.full = true;
                (self.origin, self.valid) = (t, (t, end));
                Some((t, end))
            }
        };
        // The rows on screen where something changed, but for those the band covers anyway.
        let at = |y: i32| (y as i64 - t as i64).clamp(0, h as i64) as u32;
        let mut damaged: Vec<(u32, u32)> = Vec::new();
        for (y0, y1) in std::mem::take(&mut self.damage) {
            // What was painted ahead ends where it is not right any more.
            if y0 < t {
                self.valid.0 = self.valid.0.max(y1.min(t));
            }
            if y1 > end {
                self.valid.1 = self.valid.1.min(y0.max(end));
            }
            let (mut first, mut last) = (at(y0), at(y1));
            if let Some((from, until)) = band {
                // The band is at an end of the window or all of it.
                if from == t {
                    first = first.max(at(until));
                } else {
                    last = last.min(at(from));
                }
            }
            if first < last {
                damaged.push((first, last));
            }
        }
        merge(&mut damaged);
        self.moved = by.filter(|&by| by != 0).map(|by| Moved {
            by: by as i32,
            painted: std::iter::once(if by > 0 { (h - by as u32, h) } else { (0, by.unsigned_abs() as u32) }).chain(damaged.iter().copied()).collect(),
            overlays: self.covered.clone(),
        });
        self.changed = (by == Some(0)).then(|| damaged.clone());
        for (from, until) in band.into_iter().chain(damaged.iter().map(|&(first, last)| (t + first as i32, t + last as i32))) {
            stats.items += self.paint_rows(list, from, until, fonts, glyphs, images);
            stats.rows += (until - from) as u32;
        }
        self.top = Some(t);
        self.shown = Some(key);
        self.overlays(list, scroll, t, fonts, glyphs, images, &mut stats);
        stats.ms = start.elapsed().as_secs_f64() * 1000.0;
        stats
    }

    /// Paints the rows of the document from `from` to before `until`, no more than the pixmap has.
    fn paint_rows(&mut self, list: &DisplayList, from: i32, until: i32, fonts: &Fonts, glyphs: &mut GlyphCache, images: &dyn Bitmaps) -> u32 {
        let (w, stride) = (self.pixmap.width(), self.pixmap.width() as usize * 4);
        let canvas = (list.canvas.a > 0).then(|| canvas_color(list.canvas));
        let mut items = 0;
        for (y, rows) in self.pieces(from, until) {
            let slice = &mut self.pixmap.data_mut()[rows.start * stride..rows.end * stride];
            items += self.painter.paint(list, slice, w, y, self.scale, fonts, glyphs, images, Color::WHITE, canvas);
        }
        items
    }

    /// Where the rows of the document from `from` to before `until` are in the pixmap (no more than it has): the first row
    /// and the rows there.
    fn pieces(&self, from: i32, until: i32) -> impl Iterator<Item = (i32, Range<usize>)> + use<> {
        let height = self.pixmap.height() as i64;
        let first = (from as i64 - self.origin as i64).rem_euclid(height);
        let rows = (until as i64 - from as i64).clamp(0, height);
        let before = rows.min(height - first);
        let both = [(from, first as usize..(first + before) as usize), (from.saturating_add(before as i32), 0..(rows - before) as usize)];
        both.into_iter().filter(|(_, rows)| !rows.is_empty())
    }

    /// The same for rows of the window: the first one, and the rows in the pixmap.
    fn window_pieces(&self, first: u32, end: u32) -> impl Iterator<Item = (usize, Range<usize>)> + use<> {
        let top = self.top.unwrap_or(self.origin);
        self.pieces(top + first as i32, top + end as i32).map(move |(y, rows)| ((y - top) as usize, rows))
    }

    /// Paints up to `rows` rows of `list` beyond those that are painted, below them or (`up`) above, if there is room and
    /// the page goes on there: a render that scrolls that way finds them ready. Returns how many it painted. Does nothing
    /// before the changes since the last render are painted, nor for a page with a `backdrop-filter`: what that reads may
    /// lie outside of the rows.
    pub fn paint_ahead(&mut self, list: &DisplayList, up: bool, rows: u32, fonts: &Fonts, glyphs: &mut GlyphCache, images: &dyn Bitmaps) -> u32 {
        let Some(top) = self.top.filter(|_| self.shown == Some((list.generation(), list.canvas)) && self.damage.is_empty()) else { return 0 };
        let (from, until) = self.valid;
        let rows = rows.min(self.pixmap.height() - self.height) as i32;
        let end = top + self.height as i32;
        // It takes the room of what is farthest away on the other side, never of what is shown.
        let (from, until) = if up {
            (from.saturating_sub(rows).max(end - self.pixmap.height() as i32).max(0), from)
        } else {
            let page = snap(list.extent.y + list.extent.height, self.scale);
            (until, until.saturating_add(rows).min(top.saturating_add(self.pixmap.height() as i32)).min(page))
        };
        if from >= until || list.reads_back() {
            return 0;
        }
        self.paint_rows(list, from, until, fonts, glyphs, images);
        let height = self.pixmap.height() as i32;
        if up {
            self.valid = (from, self.valid.1.min(from.saturating_add(height)));
        } else {
            self.valid = (self.valid.0.max(until - height), until);
        }
        (until - from) as u32
    }

    /// Like [`Frame::render_with`] for a `window` that holds the pixels of the render before: a render that scrolls moves
    /// its rows meanwhile and copies what is new after it. The second value is whether it did: if not, `window` is as it
    /// was (see [`Frame::changed_rows`]).
    pub fn render_scrolling(
        &mut self,
        list: &DisplayList,
        scroll: f32,
        fonts: &Fonts,
        glyphs: &mut GlyphCache,
        images: &dyn Bitmaps,
        window: &mut [u32],
    ) -> (FrameStats, bool) {
        let (w, h) = (self.pixmap.width() as usize, self.height as usize);
        let by = self.top.filter(|_| self.shown == Some((list.generation(), list.canvas)) && window.len() == w * h);
        let by = by.map(|old| device_scroll(scroll, self.scale) as i64 - old as i64).filter(|&by| by != 0 && by.unsigned_abs() < h as u64);
        let Some(by) = by else { return (self.render_with(list, scroll, fonts, glyphs, images), false) };
        let rows = by.unsigned_abs() as usize * w;
        // Moving that much memory takes as long as painting the bars over it.
        let stats = std::thread::scope(|s| {
            let window = &mut *window;
            s.spawn(move || match by > 0 {
                true => window.copy_within(rows.., 0),
                false => window.copy_within(..window.len() - rows, rows),
            });
            self.render_with(list, scroll, fonts, glyphs, images)
        });
        self.copy_new(window);
        (stats, true)
    }

    /// Paints the overlays of `list` over a copy of the page (`out`; only the part they cover), each moved by its anchor
    /// for `scroll`; the page itself stays as it is, so that scrolling can shift its rows. Without overlays `out` is dropped.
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
            changed.extend(before.iter().map(|&[_, y0, _, y1]| (y0, y1)));
            merge(changed);
        }
        if list.overlays.is_empty() {
            self.out = None;
            return;
        }
        let (w, h) = (self.pixmap.width(), self.height);
        let mut out = match self.out.take() {
            Some(out) if (out.width(), out.height()) == (w, h) => out,
            _ => match Pixmap::new(w, h) {
                Some(p) => p,
                None => return,
            },
        };
        let view_h = h as f32 / self.scale;
        let stride = w as usize * 4;
        // Only the part an overlay can touch is copied and painted: most overlays are bars or drawers, and the whole
        // window is several megabytes.
        let part = |ov: &Overlay| -> Option<[u32; 4]> {
            let moved = snap(ov.anchor.offset(scroll, view_h), self.scale);
            let [x0, y0, x1, y1] = extent(&ov.list)?;
            let row = |y: f32, more: i64| (snap(y, self.scale) as i64 + more - (top as i64 - moved as i64)).clamp(0, h as i64) as u32;
            let column = |x: f32, more: i64| (snap(x, self.scale) as i64 + more).clamp(0, w as i64) as u32;
            // What the page paints over it may read what is beside it.
            let reads = list.items.get(ov.at.min(list.items.len())..ov.until.min(list.items.len())).unwrap_or_default();
            let reads = reads.iter().any(|i| matches!(i, Item::PushTransform { fx: Some(fx), .. } if !fx.backdrop.is_empty()));
            let (x0, x1) = if reads { (0, w) } else { (column(x0, -4), column(x1, 4)) };
            let part = [x0, row(y0, -4), x1, row(y1, 4)];
            (part[0] < part[2] && part[1] < part[3]).then_some(part)
        };
        let parts: Vec<_> = list.overlays.iter().map(part).collect();
        for &[x0, y0, x1, y1] in parts.iter().flatten() {
            for (y, rows) in self.window_pieces(y0, y1) {
                let to = &mut out.data_mut()[y * stride..(y + rows.len()) * stride];
                let from = &self.pixmap.data()[rows.start * stride..rows.end * stride];
                if (x0, x1) == (0, w) {
                    copy_in_parts(to, from, 1, |to, from| to.copy_from_slice(from));
                    continue;
                }
                let columns = x0 as usize * 4..x1 as usize * 4;
                for (to, from) in to.chunks_exact_mut(stride).zip(from.chunks_exact(stride)) {
                    to[columns.clone()].copy_from_slice(&from[columns.clone()]);
                }
            }
        }
        self.covered.extend(parts.iter().flatten());
        if let Some(changed) = &mut self.changed {
            changed.extend(self.covered.iter().map(|&[_, y0, _, y1]| (y0, y1)));
        }
        let rows = self.covered.iter().fold((h, 0), |(a, z), &[_, y0, _, y1]| (a.min(y0), z.max(y1)));
        if rows.0 < rows.1 {
            let (base, scale) = (rows.0, self.scale);
            // What the page painted after an overlay in its stacking context goes over it.
            let over = |ov: &Overlay| ov.at.min(list.items.len())..ov.until.min(list.items.len());
            let shown: Vec<_> = list.overlays.iter().zip(&parts).filter_map(|(ov, part)| Some((ov, (*part)?, snap(ov.anchor.offset(scroll, view_h), scale)))).collect();
            let mut whole: Vec<_> = shown.iter().flat_map(|(ov, _, moved)| ov.list.whole_rows(top - moved + base as i32, scale)).collect();
            if shown.iter().any(|(ov, ..)| !over(ov).is_empty()) {
                whole.extend(list.whole_rows(top + base as i32, scale));
            }
            // All of them in some of the rows, one after the other: so the threads share the tall ones, and each finds
            // below it what it is painted on.
            let paint = |target: &mut PixmapMut<'_>, row: u32, glyphs: &mut GlyphCache, images: &dyn Bitmaps| {
                let (from, until) = (base + row, base + row + target.height());
                let mut items = 0;
                for &(ov, [_, y0, _, y1], moved) in &shown {
                    let (first, last) = (y0.max(from), y1.min(until));
                    if first >= last {
                        continue;
                    }
                    let part = (first - from) as usize * stride..(last - from) as usize * stride;
                    let Some(mut target) = PixmapMut::from_bytes(&mut target.data_mut()[part], w, last - first) else { continue };
                    items += render_with(&ov.list, &mut target, top - moved + first as i32, scale, fonts, glyphs, images).items;
                    if !over(ov).is_empty() {
                        items += render_range(list, over(ov), &mut target, top + first as i32, scale, fonts, glyphs, images).items;
                    }
                }
                items
            };
            let items = shown.iter().flat_map(|(ov, ..)| ov.list.items.iter().chain(list.items.get(over(ov)).unwrap_or_default()));
            let slice = &mut out.data_mut()[base as usize * stride..rows.1 as usize * stride];
            stats.items += self.painter.split(slice, w, &whole, items, glyphs, images, &paint);
        }
        self.out = Some(out);
        if let Some(changed) = &mut self.changed {
            merge(changed);
        }
        stats.rows = h;
    }

    /// The pixmap to show: the page, with the overlays if there are any.
    fn shown_pixmap(&self) -> &Pixmap {
        let out = self.out.as_ref().filter(|_| !self.covered.is_empty());
        // As it is, the pixmap is the picture only if its rows are in order.
        let in_order = self.pixmap.height() == self.height && self.top.is_none_or(|top| top == self.origin);
        if out.is_none() && in_order {
            return &self.pixmap;
        }
        self.whole.get_or_init(|| {
            let stride = self.pixmap.width() as usize * 4;
            let Some(mut whole) = Pixmap::new(self.pixmap.width(), self.height) else { return self.pixmap.clone() };
            for (y, rows) in self.window_pieces(0, self.height) {
                whole.data_mut()[y * stride..(y + rows.len()) * stride].copy_from_slice(&self.pixmap.data()[rows.start * stride..rows.end * stride]);
            }
            let Some(out) = out else { return whole };
            for &[x0, y0, x1, y1] in &self.covered {
                for y in y0 as usize..y1 as usize {
                    let part = y * stride + x0 as usize * 4..y * stride + x1 as usize * 4;
                    whole.data_mut()[part.clone()].copy_from_slice(&out.data()[part]);
                }
            }
            whole
        })
    }

    /// The document device row shown in the first row; `None` before the first render.
    pub fn top(&self) -> Option<i32> {
        self.top
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.height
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
        self.copy_xrgb_rows(out, 0, self.height);
    }

    /// Like [`Frame::copy_xrgb`], only the rows from `first` to before `end`, each at its place in `out`.
    pub fn copy_xrgb_rows(&self, out: &mut [u32], first: u32, end: u32) {
        let width = self.pixmap.width() as usize;
        let (first, end) = (first.min(self.height), end.min(self.height));
        for (y, rows) in self.window_pieces(first, end) {
            let (from, to) = (y * width, ((y + rows.len()) * width).min(out.len()));
            if from < to {
                let at = rows.start * width * 4;
                copy_in_parts(&mut out[from..to], &self.pixmap.data()[at..at + (to - from) * 4], 4, xrgb);
            }
        }
        self.copy_overlays(out, first, end);
    }

    /// The parts of the rows from `first` to before `end` that have overlays over them.
    fn copy_overlays(&self, out: &mut [u32], first: u32, end: u32) {
        let Some(over) = &self.out else { return };
        let width = self.pixmap.width() as usize;
        for &[x0, y0, x1, y1] in &self.covered {
            for y in y0.max(first)..y1.min(end) {
                let row = y as usize * width;
                let (from, to) = (row + x0 as usize, (row + x1 as usize).min(out.len()));
                if from < to {
                    xrgb(&mut out[from..to], &over.data()[from * 4..to * 4]);
                }
            }
        }
    }

    /// After a render that scrolled: copies what is new into `out`, whose rows were moved already.
    fn copy_new(&self, out: &mut [u32]) {
        let (w, h) = (self.pixmap.width() as usize, self.height);
        let Some(moved) = &self.moved else { return self.copy_xrgb(out) };
        // The page where the overlays were (their pixels moved along), unless one is there again.
        let row = |y: u32| (y as i64 - moved.by as i64).clamp(0, h as i64) as u32;
        for &[x0, y0, x1, y1] in &moved.overlays {
            let again = |y: u32| self.covered.iter().any(|&[a, from, z, until]| a <= x0 && x1 <= z && from <= y && y < until);
            for (first, rows) in self.window_pieces(row(y0), row(y1)) {
                for (y, at) in rows.enumerate().map(|(i, at)| (first + i, at * w)).filter(|&(y, _)| !again(y as u32)) {
                    let (x0, x1) = (x0 as usize, x1 as usize);
                    xrgb(&mut out[y * w + x0..y * w + x1], &self.pixmap.data()[(at + x0) * 4..(at + x1) * 4]);
                }
            }
        }
        for &(first, end) in &moved.painted {
            for (y, rows) in self.window_pieces(first, end) {
                copy_in_parts(&mut out[y * w..(y + rows.len()) * w], &self.pixmap.data()[rows.start * w * 4..rows.end * w * 4], 4, xrgb);
            }
        }
        // Where the overlays are now.
        self.copy_overlays(out, 0, h);
    }

    /// Writes the pixels as a PNG file; the error is the encoder's or the file system's message.
    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        self.shown_pixmap().save_png(path).map_err(|e| e.to_string())
    }
}

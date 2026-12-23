//! A video picture that is put into the window without painting the page: where it goes, and what lies over it.
//!
//! The page is painted once. What it paints over the video (rounded corners, controls, a bar that stays in place) is
//! kept as a [`Veil`]: the colour it gives and how much of the picture shows through, for every pixel of the rows it
//! touches. Any number of pictures can then be shown, by any thread, with the pixels that painting the page would give
//! (to within one step of rounding under something translucent).

use nexus_css::BlendMode;
use nexus_image::Bitmap;
use nexus_text::{Fonts, GlyphCache};
use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::bands::threads;
use crate::image::Bitmaps;
use crate::list::{clamp_len, DisplayList, Item};
use crate::path::{device_radii, is_square};
use crate::raster::{needs_no_layer, render_range, render_with, snap, tap, Tap, IDENTITY};

/// More pixels under veils than this: painting them costs as much as painting the page for a picture.
const MAX_VEIL: usize = 1_000_000;
/// Pixels a thread scales at least: below this it costs more than it saves.
const MIN_SCALE: usize = 700_000;

/// Which part of the picture at which size, in device px.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoCut {
    /// The size of the whole picture.
    tile: (i64, i64),
    /// The part of it that shows: its left top corner in the picture, its size.
    from: (i64, i64),
    size: (usize, usize),
}

/// Rows with something over the picture.
struct Veil {
    /// Rows of the page area: first, end.
    rows: (u32, u32),
    /// For every pixel of the columns that show: its colour over black, and how much of each channel of the picture
    /// shows through, both 0RGB.
    pixels: Vec<(u32, u32)>,
}

/// Where the picture of a video shows in the page area of a window.
pub struct VideoPlace {
    pub cut: VideoCut,
    /// The device px of the page area of the left top corner of the part of the picture that shows.
    at: (i64, i64),
    /// What of it lies in the window: x0, y0, x1, y1.
    shown: [u32; 4],
    veils: Vec<Veil>,
    /// The device row of the document in the first row of the page area.
    page_top: i64,
    /// The rows that something may lie over which does not scroll with the picture.
    apart: Vec<(u32, u32)>,
}

/// What of the place found before still holds.
#[derive(Clone, Copy)]
pub struct Before<'a> {
    pub place: &'a VideoPlace,
    /// The rows of the page area (first, end) that changed since then, for the place the page is scrolled to now.
    pub changed: Option<(u32, u32)>,
}

/// A picture scaled to its place.
#[derive(Default)]
pub struct VideoPicture {
    cut: Option<VideoCut>,
    /// 0RGB, row by row.
    pixels: Vec<u32>,
}

/// The bitmaps of the page with one of them exchanged.
struct Instead<'a> {
    images: &'a dyn Bitmaps,
    key: &'a str,
    bitmap: Bitmap,
}

impl Bitmaps for Instead<'_> {
    fn bitmap(&self, key: &str) -> Option<&Bitmap> {
        if key == self.key { Some(&self.bitmap) } else { self.images.bitmap(key) }
    }
}

fn word(p: &[u8]) -> u32 {
    (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32
}

/// `picture` under a veil that gives `over` on black and lets `through` pass.
fn under(picture: u32, (over, through): (u32, u32)) -> u32 {
    if through == 0x00ff_ffff {
        return picture;
    }
    [0, 8, 16].into_iter().fold(0, |out, at| {
        let c = |v: u32| v >> at & 0xff;
        out | (c(over) + (c(picture) * c(through) + 127) / 255).min(255) << at
    })
}

/// The search for what lies over the picture.
struct Search {
    /// The picture's pixels in the window: x0, y0, x1, y1.
    shown: [i64; 4],
    scale: f32,
    rows: Vec<(u32, u32)>,
}

impl Search {
    /// The window rows of `shown` that the document px `b` of a list whose first row is `top` touch, widened by `more`.
    fn touched(&self, b: &nexus_layout::Rect, top: i64, more: f32) -> Option<(u32, u32)> {
        let (x, y) = (clamp_len(b.x) - more, clamp_len(b.y) - more);
        let (x1, y1) = (clamp_len(x + clamp_len(b.width) + 2.0 * more), clamp_len(y + clamp_len(b.height) + 2.0 * more));
        let at = |v: f32| snap(v, self.scale) as i64;
        let [sx0, sy0, sx1, sy1] = self.shown;
        let (y0, y1) = ((at(y) - top - 2).max(sy0), (at(y1) - top + 2).min(sy1));
        (at(x) - 2 < sx1 && at(x1) + 2 > sx0 && y0 < y1).then_some((y0 as u32, y1 as u32))
    }

    /// Notes the rows where the items `range` of `list` paint over the picture. False if one of them needs the pixels
    /// of the picture for more than being mixed over them.
    fn items(&mut self, list: &DisplayList, range: std::ops::Range<usize>, top: i64) -> bool {
        let mut i = range.start;
        let until = range.end.min(list.items.len());
        while i < until {
            let bounds = list.bounds.get(i);
            match &list.items[i] {
                // Invisible, as the rasterizer sees it.
                Item::PushOpacity { alpha, end } if !(*alpha > 0.0 && alpha.is_finite()) && (*end as usize) > i => i = *end as usize,
                Item::PushTransform { m, fx, end, .. } => {
                    let reach = fx.as_deref().map_or(0.0, |f| f.reach());
                    let touched = bounds.and_then(|b| self.touched(b, top, reach));
                    if let Some(fx) = fx.as_deref() {
                        let reads = !fx.backdrop.is_empty() && self.touched(&fx.border_box, top, fx.backdrop_reach() as f32).is_some();
                        if reads || fx.blend != BlendMode::Normal && touched.is_some() {
                            return false;
                        }
                    }
                    if *m != IDENTITY || fx.is_some() {
                        // What is in it is not where its own bounds say.
                        self.rows.extend(touched);
                        i = (*end as usize).max(i);
                    }
                }
                Item::PushOpacity { .. } | Item::PushClip { .. } | Item::PopOpacity | Item::PopClip | Item::PopTransform => {}
                _ => match bounds {
                    Some(b) => self.rows.extend(self.touched(b, top, 0.0)),
                    None => return false,
                },
            }
            i += 1;
        }
        true
    }

    /// The rows of the round corners of `rect`, whose device box starts at `y0` and ends at `y1` in the window. False:
    /// the box leaves nothing between them.
    fn corners(&mut self, radii: &crate::Radii, (w, h): (i64, i64), (y0, y1): (i64, i64)) {
        let c = device_radii(&radii.0, self.scale as f64, w as f64, h as f64);
        if is_square(&c) {
            return;
        }
        let (above, below) = (c[0][1].max(c[1][1]).ceil() as i64 + 1, c[2][1].max(c[3][1]).ceil() as i64 + 1);
        for (a, z) in [(y0 - 1, y0 + above), (y1 - below, y1 + 1)] {
            let (a, z) = (a.max(self.shown[1]), z.min(self.shown[3]));
            if a < z {
                self.rows.push((a as u32, z as u32));
            }
        }
    }
}

impl VideoPlace {
    /// Where `list`, scrolled by `scroll` px in a page area of `size` device px, shows the picture `key`. `None` if it
    /// shows nowhere, more than once, or in a way that takes painting the page for every picture (turned, translucent,
    /// blurred by a `backdrop-filter`, …). `images` are those the page is painted with. What lay over the picture
    /// `before` is taken over where it is the same.
    #[allow(clippy::too_many_arguments)]
    pub fn find(list: &DisplayList, key: &str, scroll: f32, size: (u32, u32), scale: f32, fonts: &Fonts, glyphs: &mut GlyphCache, images: &dyn Bitmaps, before: Option<Before<'_>>) -> Option<VideoPlace> {
        let is = |item: &Item| matches!(item, Item::Image { key: k, .. } if &**k == key);
        // The list it is in (0: the page, k + 1: its k-th overlay) and its number there.
        let lists = || std::iter::once(list).chain(list.overlays.iter().map(|o| &o.list));
        let mut found = lists().enumerate().flat_map(|(l, list)| list.items.iter().enumerate().filter(|(_, i)| is(i)).map(move |(i, _)| (l, i)));
        let (Some((in_list, at)), None) = (found.next(), found.next()) else { return None };
        let page_top = crate::device_scroll(scroll, scale) as i64;
        let view_h = size.1 as f32 / scale;
        let tops: Vec<i64> = std::iter::once(page_top).chain(list.overlays.iter().map(|o| page_top - snap(o.anchor.offset(scroll, view_h), scale) as i64)).collect();
        let own = lists().nth(in_list)?;
        let top = tops[in_list];
        let Item::Image { tile, clip, radii, alpha, mask: None, repeat: [false, false], .. } = &own.items[at] else { return None };
        if *alpha < 1.0 {
            return None;
        }
        // The edges as the rasterizer places them, from the document's top left corner.
        let edges = |r: &nexus_layout::Rect| {
            let (x, y) = (clamp_len(r.x), clamp_len(r.y));
            let (x1, y1) = (clamp_len(x + clamp_len(r.width)), clamp_len(y + clamp_len(r.height)));
            [x, y, x1, y1].map(|v| snap(v, scale) as i64)
        };
        let (t, c) = (edges(tile), edges(clip));
        let cut = [t[0].max(c[0]), t[1].max(c[1]), t[2].min(c[2]), t[3].min(c[3])];
        if cut[0] >= cut[2] || cut[1] >= cut[3] {
            return None;
        }
        let (w, h) = (size.0 as i64, size.1 as i64);
        // Far larger than the window: most of what would be scaled is never seen.
        if (cut[2] - cut[0]) * (cut[3] - cut[1]) > 2 * w * h {
            return None;
        }
        let mut shown = [cut[0].max(0), (cut[1] - top).max(0), cut[2].min(w), (cut[3] - top).min(h)];
        // The groups it is in.
        let mut round = vec![(*radii, (c[2] - c[0], c[3] - c[1]), (c[1] - top, c[3] - top))];
        for (i, item) in own.items[..at].iter().enumerate() {
            match item {
                Item::PushOpacity { alpha, end } if *end as usize > at && !(*alpha >= 1.0) => return None,
                Item::PushTransform { m, fx, end, .. } if *end as usize > at => {
                    let plain = fx.as_deref().is_none_or(|fx| needs_no_layer(own, i + 1..*end as usize, fx));
                    if *m != IDENTITY || !plain {
                        return None;
                    }
                }
                Item::PushClip { rect, radii, end } if *end as usize > at => {
                    let e = edges(rect);
                    shown = [shown[0].max(e[0]), shown[1].max(e[1] - top), shown[2].min(e[2]), shown[3].min(e[3] - top)];
                    round.push((*radii, (e[2] - e[0], e[3] - e[1]), (e[1] - top, e[3] - top)));
                }
                _ => {}
            }
        }
        if shown[0] >= shown[2] || shown[1] >= shown[3] {
            return None;
        }
        let mut search = Search { shown, scale, rows: Vec::new() };
        for (radii, size, rows) in round {
            search.corners(&radii, size, rows);
        }
        // What is painted after it: the rest of its list, the overlays that come later, and what the page paints over
        // those again.
        let mut mixes = search.items(own, at + 1..own.items.len(), top);
        let along = std::mem::take(&mut search.rows);
        for (k, ov) in list.overlays.iter().enumerate() {
            mixes &= k + 1 <= in_list || search.items(&ov.list, 0..ov.list.items.len(), tops[k + 1]);
            mixes &= k + 1 < in_list || search.items(list, ov.at..ov.until, page_top);
        }
        if !mixes {
            return None;
        }
        let mut apart = search.rows;
        crate::frame::merge(&mut apart);
        let mut rows = [along, apart.clone()].concat();
        crate::frame::merge(&mut rows);
        if rows.iter().map(|r| (r.1 - r.0) as usize).sum::<usize>() * shown[2] as usize > MAX_VEIL {
            return None;
        }
        let shown = shown.map(|v| v as u32);
        let cut = VideoCut { tile: (t[2] - t[0], t[3] - t[1]), from: (cut[0] - t[0], cut[1] - t[1]), size: ((cut[2] - cut[0]) as usize, (cut[3] - cut[1]) as usize) };
        let at = (t[0] + cut.from.0, t[1] + cut.from.1 - top);
        // What scrolls with the picture lies over the same pixels of it as before.
        let same = before.filter(|b| in_list == 0 && b.place.cut == cut && (b.place.at.0, b.place.at.1 + b.place.page_top) == (at.0, at.1 + page_top));
        let same = same.filter(|b| (b.place.shown[0], b.place.shown[2]) == (shown[0], shown[2]));
        let within = |rows: &[(u32, u32)], y: u32| rows.iter().any(|&(a, z)| (a..z).contains(&y));
        let old = |y: u32| {
            let b = same.filter(|b| !within(b.changed.as_slice(), y) && !within(&apart, y))?;
            let then = u32::try_from(y as i64 + page_top - b.place.page_top).ok().filter(|&y| !within(&b.place.apart, y))?;
            b.place.veil_row(then)
        };
        // Painted over black and over white: the difference is what the picture gives. (What is to the right of it does
        // not matter.)
        let width = shown[2];
        let mut over = |rows: (u32, u32), grey: u8| -> Option<Pixmap> {
            let mut part = Pixmap::new(width, rows.1 - rows.0)?;
            part.fill(if list.canvas.a > 0 { crate::frame::canvas_color(list.canvas) } else { Color::WHITE });
            let bitmap = Bitmap::new_opaque(1, 1, [grey, grey, grey, 255].into())?;
            let images = Instead { images, key, bitmap };
            let row = |top: i64| (top + rows.0 as i64) as i32;
            let target: &mut PixmapMut<'_> = &mut part.as_mut();
            render_with(list, target, row(page_top), scale, fonts, glyphs, &images);
            for (ov, &top) in list.overlays.iter().zip(&tops[1..]) {
                render_with(&ov.list, target, row(top), scale, fonts, glyphs, &images);
                render_range(list, ov.at..ov.until, target, row(page_top), scale, fonts, glyphs, &images);
            }
            Some(part)
        };
        let mut veils = Vec::with_capacity(rows.len());
        for rows in rows {
            let mut pixels = Vec::with_capacity((rows.1 - rows.0) as usize * (shown[2] - shown[0]) as usize);
            let mut y = rows.0;
            while y < rows.1 {
                if let Some(row) = old(y) {
                    pixels.extend_from_slice(row);
                    y += 1;
                    continue;
                }
                let end = (y..rows.1).find(|&y| old(y).is_some()).unwrap_or(rows.1);
                let (black, white) = (over((y, end), 0)?, over((y, end), 255)?);
                let columns = shown[0] as usize * 4..shown[2] as usize * 4;
                let stride = width as usize * 4;
                for (b, w) in black.data().chunks_exact(stride).zip(white.data().chunks_exact(stride)) {
                    pixels.extend(b[columns.clone()].chunks_exact(4).zip(w[columns.clone()].chunks_exact(4)).map(|(b, w)| {
                        let through = [w[0].saturating_sub(b[0]), w[1].saturating_sub(b[1]), w[2].saturating_sub(b[2])];
                        (word(b), word(&through))
                    }));
                }
                y = end;
            }
            veils.push(Veil { rows, pixels });
        }
        Some(VideoPlace { cut, at, shown, veils, page_top, apart })
    }

    /// Diagnostics: what of the page area the picture covers (x0, y0, x1, y1 in device px), and the rows of it with
    /// something over them.
    pub fn summary(&self) -> ([u32; 4], Vec<(u32, u32)>) {
        (self.shown, self.veils.iter().map(|v| v.rows).collect())
    }

    /// The columns and the first row of the part of the picture that shows, in the picture.
    fn inside(&self) -> (std::ops::Range<usize>, usize) {
        let [x0, y0, x1, _] = self.shown.map(|v| v as i64);
        ((x0 - self.at.0) as usize..(x1 - self.at.0) as usize, (y0 - self.at.1) as usize)
    }

    /// Writes the rows from `first` to before `end` of `picture`, with what lies over it, into the page area `out`
    /// (0RGB, `width` per row). A picture of another size writes nothing.
    pub fn put(&self, picture: &VideoPicture, out: &mut [u32], width: u32, (first, end): (u32, u32)) {
        if picture.cut != Some(self.cut) {
            return;
        }
        let (columns, top) = self.inside();
        let [x0, y0, x1, y1] = self.shown;
        for y in y0.max(first)..y1.min(end) {
            let row = (top + (y - y0) as usize) * self.cut.size.0;
            let to = y as usize * width as usize;
            let Some(to) = out.get_mut(to + x0 as usize..to + x1 as usize) else { return };
            let from = &picture.pixels[row + columns.start..row + columns.end];
            match self.veil_row(y) {
                Some(veil) => to.iter_mut().zip(from).zip(veil).for_each(|((to, &p), &v)| *to = under(p, v)),
                None => to.copy_from_slice(from),
            }
        }
    }

    fn veil_row(&self, y: u32) -> Option<&[(u32, u32)]> {
        let veil = self.veils.iter().find(|v| (v.rows.0..v.rows.1).contains(&y))?;
        let w = (self.shown[2] - self.shown[0]) as usize;
        veil.pixels.get((y - veil.rows.0) as usize * w..)?.get(..w)
    }

    /// Has `show` put `picture` with what lies over it into the window: it gets the pixels (0RGB) from the first one on,
    /// the pixels from row to row, and where they go in the page area. Afterwards `picture` is as before.
    pub fn show<R>(&self, picture: &mut VideoPicture, show: impl FnOnce(&[u32], usize, [u32; 4]) -> R) -> Option<R> {
        if picture.cut != Some(self.cut) {
            return None;
        }
        let (columns, top) = self.inside();
        let stride = self.cut.size.0;
        let mut kept: Vec<u32> = Vec::new();
        let rows = |v: &Veil| v.rows.0..v.rows.1;
        let place = |y: u32| (top + (y - self.shown[1]) as usize) * stride + columns.start..(top + (y - self.shown[1]) as usize) * stride + columns.end;
        for veil in &self.veils {
            for (y, veil) in rows(veil).zip(veil.pixels.chunks_exact(columns.len())) {
                let row = &mut picture.pixels[place(y)];
                kept.extend_from_slice(row);
                row.iter_mut().zip(veil).for_each(|(p, &v)| *p = under(*p, v));
            }
        }
        let r = show(&picture.pixels[top * stride + columns.start..], stride, self.shown);
        for (y, kept) in self.veils.iter().flat_map(rows).zip(kept.chunks_exact(columns.len())) {
            picture.pixels[place(y)].copy_from_slice(kept);
        }
        Some(r)
    }
}

impl VideoPicture {
    /// Whether it is as large as `cut` asks for.
    pub fn fits(&self, cut: &VideoCut) -> bool {
        self.cut.as_ref() == Some(cut)
    }

    /// Takes over `bitmap`, scaled as `cut` says: the pixels the rasterizer gives an opaque image.
    pub fn take(&mut self, bitmap: &Bitmap, cut: &VideoCut) {
        let (w, h) = cut.size;
        self.pixels.resize(w * h, 0);
        self.cut = Some(*cut);
        let (bw, bh) = (bitmap.width(), bitmap.height());
        let cols: Vec<Tap> = (0..w as i64).map(|x| tap(x + cut.from.0, cut.tile.0, bw, false).unwrap_or_default()).collect();
        let (data, one) = (bitmap.data(), cut.tile == (bw as i64, bh as i64));
        let part = |first: usize, out: &mut [u32]| {
            let mut rows = crate::scale::Rows::default();
            let mut line = vec![0u8; if one { 0 } else { w * 4 }];
            for (y, out) in out.chunks_exact_mut(w).enumerate() {
                let Some(r) = tap((first + y) as i64 + cut.from.1, cut.tile.1, bh, false) else { continue };
                if one {
                    let from = (r[0] as usize * bw as usize + cols[0][0] as usize) * 4;
                    crate::frame::xrgb(out, &data[from..from + w * 4]);
                } else {
                    rows.blit(&mut line, data, bw as usize, &cols, r);
                    crate::frame::xrgb(out, &line);
                }
            }
        };
        let per = h.div_ceil(threads().min(w * h / MIN_SCALE).max(1)).max(1);
        std::thread::scope(|s| {
            let mut parts = self.pixels.chunks_mut(per * w).enumerate();
            let mine = parts.next();
            for (i, out) in parts {
                let part = &part;
                s.spawn(move || part(i * per, out));
            }
            if let Some((_, out)) = mine {
                part(0, out);
            }
        });
    }
}

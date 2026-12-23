//! The rasterizer: paints a display list into a band of device rows of the document.

use nexus_css::{BlendMode, Rgba};
use nexus_image::Bitmap;
use nexus_layout::Rect;
use nexus_text::{FaceId, Fonts, GlyphCache, GlyphImage, PathCmd, MAX_MASK_SIZE};
use tiny_skia::{Pixmap, PixmapMut};

use crate::border;
use crate::effects;
use crate::image::{Bitmaps, NoImages};
use crate::list::{clamp_len, Deco, DisplayList, Effects, Item, PlacedGlyph, Radii};
use crate::path::{blend, device_radii, fill_irect, is_square, over, over_row, window, DRect, Scratch};

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    /// Items painted (not culled).
    pub items: u32,
    /// The most layers in use at once.
    pub max_layers: u32,
}

/// The most layers in use at once; groups nested deeper multiply their alpha into the colors.
const MAX_LAYERS: usize = 8;

/// Device coordinates stay within ±2³⁰.
const SNAP_MAX: f64 = (1u32 << 30) as f64;

/// `v` px at `scale` as a device pixel edge: floor(v·scale + 0.5), within ±2³⁰; not finite → 0.
pub fn snap(v: f32, scale: f32) -> i32 {
    let t = (v as f64 * scale as f64 + 0.5).floor();
    if t.is_finite() { t.clamp(-SNAP_MAX, SNAP_MAX) as i32 } else { 0 }
}

/// Paints `list` from device row `top` on: row 0 of `target` is document row `top` at `scale`.
/// The canvas color is not painted (the caller does that). Groups get a transparent layer the size
/// of `target` (at most 8 at a time), composited with the group's alpha at the end. Images paint nothing (see
/// [`render_with`]).
pub fn render(
    list: &DisplayList,
    target: &mut PixmapMut<'_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
) -> RenderStats {
    render_with(list, target, top, scale, fonts, glyphs, &NoImages)
}

/// Like [`render`]; [`Item::Image`]s are painted from the bitmaps of `images` (an image without a bitmap paints
/// nothing).
pub fn render_with(
    list: &DisplayList,
    target: &mut PixmapMut<'_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
    images: &dyn Bitmaps,
) -> RenderStats {
    render_range(list, 0..list.items.len(), target, top, scale, fonts, glyphs, images)
}

pub(crate) const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Whether the items `range` of a group with the effects `fx` look the same painted straight onto the target: it is mixed
/// with it as usual, nothing is cut off, and nothing in it looks at what is behind (that ends at the group).
pub(crate) fn needs_no_layer(list: &DisplayList, range: std::ops::Range<usize>, fx: &Effects) -> bool {
    let holds = |b: &Rect| match &fx.clip {
        None => true,
        Some(crate::list::Clip::Inset { rect, radius }) => {
            // Within the box without the strips its round corners are in.
            let r = radius.max(0.0);
            let inside = |dx: f32, dy: f32| b.x >= rect.x + dx && b.y >= rect.y + dy && b.x + b.width <= rect.x + rect.width - dx && b.y + b.height <= rect.y + rect.height - dy;
            inside(r, 0.0) || inside(0.0, r)
        }
        Some(_) => false,
    };
    fx.blend == BlendMode::Normal
        && fx.filter.is_empty()
        && range.into_iter().all(|k| match &list.items[k] {
            Item::PopTransform | Item::PopOpacity | Item::PopClip => true,
            Item::PushTransform { fx: Some(inner), .. } if inner.blend != BlendMode::Normal || !inner.backdrop.is_empty() => false,
            _ => list.bounds.get(k).is_some_and(holds),
        })
}

/// Like [`render_with`] for the items `range` of the list only. The range should hold whole groups.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_range(
    list: &DisplayList,
    range: std::ops::Range<usize>,
    target: &mut PixmapMut<'_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
    images: &dyn Bitmaps,
) -> RenderStats {
    let mut stats = RenderStats::default();
    if !(scale.is_finite() && scale > 0.0) {
        return stats;
    }
    let s = scale as f64;
    // The band in px, one px wider each way than the device rows.
    let band = (top as f64 / s - 1.0, (top as f64 + target.height() as f64) / s + 1.0);
    let mut sf = Surfaces { base: target, layers: Vec::new(), pool: Vec::new(), groups: Vec::new(), clips: Vec::new(), mul: 1.0 };
    let mut r = Raster { top, scale, scratch: Scratch::default(), cmds: Vec::new(), cols: Vec::new(), rows: Default::default() };
    let n = range.end.min(list.items.len());
    let mut i = range.start;
    while i < n {
        let visible = list.bounds.get(i).is_none_or(|b| {
            let y = b.y as f64;
            y < band.1 && y + b.height as f64 > band.0
        });
        match &list.items[i] {
            Item::PushOpacity { alpha, end } => {
                // A group that is invisible or transparent is skipped to its end (a bad end only
                // skips nothing: its items are painted into the group).
                let e = *end as usize;
                // Not finite or not above 0: invisible. Above 1 counts as 1.
                let shown = *alpha > 0.0 && alpha.is_finite();
                let rect = group_rect(list.bounds.get(i), top, s, sf.base.width(), sf.base.height());
                if e > i && e < n && (!visible || !shown || rect[2] <= rect[0] || rect[3] <= rect[1]) {
                    i = e;
                } else if e == i + 2 && matches!(list.items[i + 1], Item::Rect { .. } | Item::Gradient { .. } | Item::Image { .. }) {
                    // One item has nothing to overlap in its group: it is painted with the alpha, without a layer.
                    sf.groups.push(Group::Mul(sf.mul));
                    sf.mul *= if shown { alpha.min(1.0) } else { 0.0 };
                } else {
                    sf.push(if shown { alpha.min(1.0) } else { 0.0 }, rect);
                    stats.max_layers = stats.max_layers.max(sf.layers.len() as u32);
                }
            }
            Item::PopOpacity | Item::PopClip => sf.pop(),
            Item::PushTransform { m, src, fx, end } => {
                let e = *end as usize;
                // A bad end: the items are painted as they are.
                // Without effects, a matrix that moves nothing (`translateZ(0)`) needs no layer: the items are painted
                // as they are. The same goes for effects that do not need the group as one picture.
                if e > i && e < n && (fx.is_some() || *m != IDENTITY) {
                    if visible && sf.mul >= 1.0 && *m == IDENTITY && let Some(fx) = fx.as_deref().filter(|fx| needs_no_layer(list, i + 1..e, fx)) {
                        if !fx.backdrop.is_empty() {
                            let mut target = sf.target();
                            let (tw, th) = (target.width() as usize, target.height() as usize);
                            backdrop_filter(target.data_mut(), tw, th, fx, s, top);
                        }
                        i += 1;
                        continue;
                    }
                    if visible {
                        let sub = transformed(list, i + 1..e, m, src, fx.as_deref(), &mut sf, top, scale, fonts, glyphs, images);
                        stats.items += sub.items;
                        stats.max_layers = stats.max_layers.max(sub.max_layers + sf.layers.len() as u32);
                    }
                    i = e;
                }
            }
            Item::PopTransform => {}
            Item::PushClip { rect: clip, radii, end } => {
                let e = *end as usize;
                let group = group_rect(list.bounds.get(i), top, s, sf.base.width(), sf.base.height());
                if e > i && e < n && (!visible || group[2] <= group[0] || group[3] <= group[1]) {
                    i = e;
                } else {
                    let edge = |v: f32| (v as f64 * s + 0.5).floor() as i64;
                    let (x0, y0) = (clamp_len(clip.x), clamp_len(clip.y));
                    let (x1, y1) = (clamp_len(x0 + clamp_len(clip.width)), clamp_len(y0 + clamp_len(clip.height)));
                    let dev = [edge(x0), edge(y0) - top as i64, edge(x1), edge(y1) - top as i64];
                    let corners = device_radii(&radii.0, s, (dev[2] - dev[0]) as f64, (dev[3] - dev[1]) as f64);
                    // The device edges of what the group can paint (its bounds), without the margin of `group`.
                    let inner = list.bounds.get(i).map(|b| {
                        let (bx, by) = (clamp_len(b.x), clamp_len(b.y));
                        let (bx1, by1) = (clamp_len(bx + clamp_len(b.width)), clamp_len(by + clamp_len(b.height)));
                        [edge(bx), edge(by) - top as i64, edge(bx1), edge(by1) - top as i64]
                    });
                    let fits = inner.is_some_and(|b| dev[0] <= b[0] && dev[1] <= b[1] && dev[2] >= b[2] && dev[3] >= b[3]);
                    // Inside a clip that is already cut to less: nothing more to cut.
                    let covered = sf.clips.last().is_some_and(|c| dev[0] <= c[0] && dev[1] <= c[1] && dev[2] >= c[2] && dev[3] >= c[3]);
                    if is_square(&corners) && (fits || covered) {
                        // Nothing sticks out: no clip needed.
                        sf.groups.push(Group::Mul(sf.mul));
                    } else if is_square(&corners) {
                        sf.push_strips(group, dev);
                    } else {
                        sf.push_round(group, dev, corners);
                    }
                }
            }
            Item::Rect { rect, color, radii } if visible => {
                let color = tint(sf.mul, *color);
                r.rect(&mut sf.target(), rect, color, radii);
                stats.items += 1;
            }
            Item::Shadow { rect, radii, dx, dy, blur, spread, color } if visible => {
                let color = tint(sf.mul, *color);
                r.shadow(&mut sf.target(), rect, radii, (*dx, *dy), *blur, *spread, color);
                stats.items += 1;
            }
            Item::InsetShadow { rect, radii, dx, dy, blur, spread, color } if visible => {
                let color = tint(sf.mul, *color);
                r.inset_shadow(&mut sf.target(), rect, radii, (*dx, *dy), *blur, *spread, color);
                stats.items += 1;
            }
            Item::Border { rect, widths, styles, colors, radii } if visible => {
                let e = r.local(rect);
                let colors = colors.map(|c| tint(sf.mul, c));
                border::draw(&mut sf.target(), &mut r.scratch, e, widths, styles, &colors, &radii.0, s);
                stats.items += 1;
            }
            Item::Polygon { points, color } if visible => {
                let color = tint(sf.mul, *color);
                r.polygon(&mut sf.target(), points, color);
                stats.items += 1;
            }
            Item::Text { x, y, face, size, color, glyphs: range } if visible => {
                let placed = list.glyphs.get(range.start as usize..range.end as usize).unwrap_or_default();
                let mul = sf.mul;
                r.text(&mut sf.target(), (*x, *y), *face, *size, tint(mul, *color), placed, fonts, glyphs, mul);
                stats.items += 1;
            }
            Item::TextShadow { x, y, face, size, color, glyphs: range, blur } if visible => {
                let placed = list.glyphs.get(range.start as usize..range.end as usize).unwrap_or_default();
                let color = tint(sf.mul, *color);
                r.text_shadow(&mut sf.target(), (*x, *y), *face, *size, color, placed, *blur, fonts, glyphs);
                stats.items += 1;
            }
            Item::Decoration { kind, style, x, width, baseline, ascent, font_size, thickness, offset, color } if visible => {
                let color = tint(sf.mul, *color);
                let m = (*baseline, *ascent, *font_size, *thickness, *offset);
                r.decoration(&mut sf.target(), *kind, *style, (*x, *width), m, color);
                stats.items += 1;
            }
            Item::Gradient { gradient, tile, repeat, clip, radii, alpha } if visible => {
                let alpha = alpha * sf.mul;
                r.gradient(&mut sf.target(), gradient, tile, *repeat, clip, radii, alpha);
                stats.items += 1;
            }
            Item::Image { key, tile, repeat, clip, radii, alpha, mask } if visible => {
                if let Some(bm) = images.bitmap(key) {
                    let alpha = alpha * sf.mul;
                    match mask {
                        Some(color) => {
                            if let Some(tinted) = tint_mask(bm, *color) {
                                r.image(&mut sf.target(), &tinted, tile, *repeat, clip, radii, alpha);
                            }
                        }
                        None => r.image(&mut sf.target(), bm, tile, *repeat, clip, radii, alpha),
                    }
                }
                stats.items += 1;
            }
            _ => {}
        }
        i += 1;
    }
    // Groups the list left open still count.
    while !sf.groups.is_empty() {
        sf.pop();
    }
    stats
}

/// The group of items `range` painted as it is and then put on `sf`'s target through the matrix `m` (document px →
/// document px), smoothed bilinearly. Only the part that lands in the rows of the target is painted.
#[allow(clippy::too_many_arguments)]
fn transformed(
    list: &DisplayList,
    range: std::ops::Range<usize>,
    m: &[f32; 6],
    src: &Rect,
    fx: Option<&Effects>,
    sf: &mut Surfaces<'_, '_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
    images: &dyn Bitmaps,
) -> RenderStats {
    let none = RenderStats::default();
    let s = scale as f64;
    let m = m.map(|v| v as f64);
    let det = m[0] * m[3] - m[1] * m[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return none;
    }
    let (tw, th) = (sf.base.width() as i64, sf.base.height() as i64);
    // The inverse: target document px → group document px.
    let inv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, (m[2] * m[5] - m[3] * m[4]) / det, (m[1] * m[4] - m[0] * m[5]) / det];
    let back = |x: f64, y: f64| (inv[0] * x + inv[2] * y + inv[4], inv[1] * x + inv[3] * y + inv[5]);
    // What of the target the group lands on: its device box, cut to the rows of the target.
    let corners = [(src.x, src.y), (src.x + src.width, src.y), (src.x, src.y + src.height), (src.x + src.width, src.y + src.height)];
    let (mut dx0, mut dy0, mut dx1, mut dy1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in corners {
        let (x, y) = (x as f64, y as f64);
        let (px, py) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        (dx0, dy0, dx1, dy1) = (dx0.min(px), dy0.min(py), dx1.max(px), dy1.max(py));
    }
    let dev = |v: f64, off: i64| ((v * s).floor() as i64 - off).clamp(-1, 1 << 30);
    let (x0, x1) = (dev(dx0, 0).max(0) - 1, (dev(dx1, 0) + 2).min(tw));
    let (y0, y1) = ((dev(dy0, top as i64) - 1).max(0), (dev(dy1, top as i64) + 2).min(th));
    if !(dx0.is_finite() && dx1.is_finite() && dy0.is_finite() && dy1.is_finite()) || x1 <= x0.max(0) || y1 <= y0 {
        return none;
    }
    let x0 = x0.max(0);
    // The part of the group that those target pixels come from.
    let mut need = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (px, py) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let (gx, gy) = back(px as f64 / s, (py + top as i64) as f64 / s);
        need = (need.0.min(gx), need.1.min(gy), need.2.max(gx), need.3.max(gy));
    }
    // Blurs read around the pixels they make.
    let reach = fx.map_or(0.0, |f| f.reach() as f64);
    let gx1 = ((need.2 + reach).min((src.x + src.width) as f64) * s).ceil() as i64 + 2;
    let gy0 = ((need.1 - reach).max(src.y as f64) * s).floor() as i64 - 2;
    let gy1 = ((need.3 + reach).min((src.y + src.height) as f64) * s).ceil() as i64 + 2;
    let (gw, gh) = (gx1.max(0), gy1 - gy0);
    // Too large to paint (a huge scale of a huge box): nothing is painted.
    if gw <= 0 || gh <= 0 || gw > 16384 || gh > 16384 || gw * gh > 16_000_000 {
        return none;
    }
    let Some(mut layer) = Pixmap::new(gw as u32, gh as u32) else { return none };
    let stats = render_range(list, range, &mut layer.as_mut(), gy0 as i32, scale, fonts, glyphs, images);
    // The layer starts at the left edge of the document (items are placed there); what lies left of the part needed
    // is cut off now, so that effects and sampling do not walk over it.
    let lh = layer.height() as i64;
    let gx0 = (((need.0 - reach).max(src.x as f64) * s).floor() as i64 - 2).clamp(0, gw - 1);
    let lw = gw - gx0;
    let mut pixels = layer.take();
    if gx0 > 0 {
        for y in 0..lh as usize {
            let from = (y * gw as usize + gx0 as usize) * 4;
            pixels.copy_within(from..from + lw as usize * 4, y * lw as usize * 4);
        }
        pixels.truncate((lw * lh) as usize * 4);
    }
    if let Some(fx) = fx {
        effects::apply_filters(&mut pixels, lw as usize, lh as usize, &fx.filter, scale);
        if let Some(clip) = &fx.clip {
            effects::clip_to(&mut pixels, lw as usize, lh as usize, clip, scale, gx0 as f32, gy0 as f32);
        }
    }
    let mode = fx.map_or(BlendMode::Normal, |f| f.blend);
    let ld = &pixels[..];
    let mul = sf.mul.clamp(0.0, 1.0);
    let mut target = sf.target();
    let td = target.data_mut();
    if let Some(fx) = fx.filter(|f| !f.backdrop.is_empty()) {
        backdrop_filter(td, tw as usize, th as usize, fx, s, top);
    }
    // A shift by whole device pixels: every target pixel is one group pixel.
    let whole = |v: f64| ((v * s - (v * s).round()).abs() < 1e-6).then(|| (v * s).round() as i64);
    let straight = m[..4].iter().zip([1.0, 0.0, 0.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-9);
    if let Some((ox, oy)) = straight.then(|| whole(m[4]).zip(whole(m[5]))).flatten() {
        let ox = ox + gx0;
        let (from, to) = (x0.max(ox), x1.min(lw + ox));
        for py in y0..y1 {
            let sy = py + top as i64 - oy - gy0;
            if sy < 0 || sy >= lh || from >= to {
                continue;
            }
            let group = &ld[(sy * lw + from - ox) as usize * 4..(sy * lw + to - ox) as usize * 4];
            let row = &mut td[(py * tw + from) as usize * 4..(py * tw + to) as usize * 4];
            if mode == BlendMode::Normal && mul >= 1.0 {
                over_row(row, group);
                continue;
            }
            for (d, l) in row.chunks_exact_mut(4).zip(group.chunks_exact(4)) {
                if l[3] != 0 {
                    effects::composite(mode, [l[0], l[1], l[2], l[3]].map(|v| v as f32 * mul), d);
                }
            }
        }
        return stats;
    }
    for py in y0..y1 {
        for px in x0..x1 {
            // The pixel center of the target in the group's device px, minus the half pixel of the sampling grid.
            let (gx, gy) = back((px as f64 + 0.5) / s, (py + top as i64) as f64 / s + 0.5 / s);
            let (u, v) = (gx * s - gx0 as f64 - 0.5, gy * s - gy0 as f64 - 0.5);
            let (iu, iv) = (u.floor(), v.floor());
            let (fu, fv) = ((u - iu) as f32, (v - iv) as f32);
            let (iu, iv) = (iu as i64, iv as i64);
            let covered = |x: i64, y: i64| x >= 0 && y >= 0 && x < lw && y < lh && ld[(y * lw + x) as usize * 4 + 3] != 0;
            if !(covered(iu, iv) || covered(iu + 1, iv) || covered(iu, iv + 1) || covered(iu + 1, iv + 1)) {
                continue;
            }
            let mut acc = [0f32; 4];
            for (dy, wy) in [(0, 1.0 - fv), (1, fv)] {
                for (dx, wx) in [(0, 1.0 - fu), (1, fu)] {
                    let (sx, sy) = (iu + dx, iv + dy);
                    if sx < 0 || sy < 0 || sx >= lw || sy >= lh {
                        continue;
                    }
                    let k = (sy * lw + sx) as usize * 4;
                    let w = wx * wy;
                    for c in 0..4 {
                        acc[c] += ld[k + c] as f32 * w;
                    }
                }
            }
            if acc[3] <= 0.0 {
                continue;
            }
            let k = (py * tw + px) as usize * 4;
            effects::composite(mode, [acc[0] * mul, acc[1] * mul, acc[2] * mul, acc[3] * mul], &mut td[k..k + 4]);
        }
    }
    stats
}

/// Applies the `backdrop-filter` of `fx` to what is on the target (`tw` × `th` premultiplied pixels, the first row
/// is device row `top`) behind the border box of the element. Nothing beside the box is read: at its edges the picture goes
/// on mirrored, as in Chrome.
fn backdrop_filter(td: &mut [u8], tw: usize, th: usize, fx: &Effects, s: f64, top: i32) {
    let b = fx.border_box;
    let (ix0, iy0) = ((b.x as f64 * s).floor() as i64, (b.y as f64 * s).floor() as i64 - top as i64);
    let (ix1, iy1) = (((b.x + b.width) as f64 * s).ceil() as i64, ((b.y + b.height) as f64 * s).ceil() as i64 - top as i64);
    let (ix0, iy0, ix1, iy1) = (ix0.clamp(0, tw as i64), iy0.clamp(0, th as i64), ix1.clamp(0, tw as i64), iy1.clamp(0, th as i64));
    if ix1 <= ix0 || iy1 <= iy0 {
        return;
    }
    let (w, h) = ((ix1 - ix0) as usize, (iy1 - iy0) as usize);
    let row = |y: usize| {
        let from = ((iy0 as usize + y) * tw + ix0 as usize) * 4;
        from..from + w * 4
    };
    let mut behind = Vec::with_capacity(w * h * 4);
    (0..h).for_each(|y| behind.extend_from_slice(&td[row(y)]));
    effects::apply_backdrop(&mut behind, w, h, &fx.backdrop, s as f32);
    for (y, line) in behind.chunks_exact(w * 4).enumerate() {
        td[row(y)].copy_from_slice(line);
    }
}

/// The target pixels x0, y0, x1, y1 a group with `bounds` (px) can paint on, with a margin of
/// 2 px, clipped to a `w` × `h` target; everything if there are no bounds.
fn group_rect(bounds: Option<&Rect>, top: i32, scale: f64, w: u32, h: u32) -> [i64; 4] {
    let full = [0, 0, w as i64, h as i64];
    let Some(b) = bounds else { return full };
    let (x0, y0) = (clamp_len(b.x), clamp_len(b.y));
    let (x1, y1) = (clamp_len(x0 + clamp_len(b.width)), clamp_len(y0 + clamp_len(b.height)));
    let edge = |v: f32| (v as f64 * scale + 0.5).floor();
    let r = [edge(x0) - 2.0, edge(y0) - top as f64 - 2.0, edge(x1) + 2.0, edge(y1) - top as f64 + 2.0];
    let r = r.map(|v| if v.is_finite() { v.clamp(0.0, 1e9) as i64 } else { 0 });
    [r[0].min(full[2]), r[1].min(full[3]), r[2].min(full[2]), r[3].min(full[3])]
}

/// A copy of `bm` that is `color` wherever `bm` is opaque (premultiplied), for `mask-image`.
fn tint_mask(bm: &Bitmap, color: Rgba) -> Option<Bitmap> {
    let mut data = Vec::with_capacity(bm.data().len());
    for px in bm.data().chunks_exact(4) {
        let a = (px[3] as u32 * color.a as u32 + 127) / 255;
        data.extend([color.r, color.g, color.b].map(|c| ((c as u32 * a + 127) / 255) as u8));
        data.push(a as u8);
    }
    Bitmap::new(bm.width(), bm.height(), data.into())
}

/// A gradient for a tile of `w` × `h` device px: where each pixel center falls on the gradient line, and the stops.
struct GradientEval {
    kind: nexus_css::GradientKind,
    w: f64,
    h: f64,
    /// Linear: the unit direction and the length of the gradient line. Radial: the two radii. Conic: unused.
    a: f64,
    b: f64,
    len: f64,
    center: (f64, f64),
    from: f64,
    repeating: bool,
    /// Position along the line (0..1 of its length) and the premultiplied color (0..255) of each stop.
    stops: Vec<(f64, [f32; 4])>,
}

impl GradientEval {
    fn new(g: &nexus_css::Gradient, w: f64, h: f64, s: f64) -> GradientEval {
        use nexus_css::{GradientKind, LinearDir, RadialSize};
        let lp = |v: nexus_css::LP, basis: f64| v.px.0 as f64 * s + v.pct.0 as f64 * basis / 100.0;
        let (mut a, mut b, mut len, mut center, mut from) = (0.0, 0.0, 1.0, (w / 2.0, h / 2.0), 0.0);
        match &g.kind {
            GradientKind::Linear(dir) => {
                (a, b) = match *dir {
                    LinearDir::Angle(deg) => {
                        let t = (deg.0 as f64).to_radians();
                        (t.sin(), -t.cos())
                    }
                    LinearDir::Corner(sx, sy) => {
                        let (dx, dy) = (h * sx as f64, w * sy as f64);
                        let n = (dx * dx + dy * dy).sqrt().max(1e-9);
                        (dx / n, dy / n)
                    }
                };
                len = ((w * a).abs() + (h * b).abs()).max(1e-9);
            }
            GradientKind::Radial { circle, size, at } => {
                center = (lp(at[0], w), lp(at[1], h));
                let (cx, cy) = center;
                let (l, r, t, bt) = (cx, w - cx, cy, h - cy);
                let (near_x, near_y, far_x, far_y) = (l.min(r).abs(), t.min(bt).abs(), l.max(r).abs(), t.max(bt).abs());
                let corner = |fx: f64, fy: f64| (fx * fx + fy * fy).sqrt();
                let (rx, ry) = match *size {
                    RadialSize::Explicit(x, y) => {
                        let rx = lp(x, w).abs();
                        (rx, y.map_or(rx, |y| lp(y, h).abs()))
                    }
                    RadialSize::ClosestSide if *circle => (near_x.min(near_y), near_x.min(near_y)),
                    RadialSize::FarthestSide if *circle => (far_x.max(far_y), far_x.max(far_y)),
                    RadialSize::ClosestCorner if *circle => {
                        let d = corner(near_x, near_y);
                        (d, d)
                    }
                    RadialSize::FarthestCorner if *circle => {
                        let d = corner(far_x, far_y);
                        (d, d)
                    }
                    RadialSize::ClosestSide => (near_x, near_y),
                    RadialSize::FarthestSide => (far_x, far_y),
                    RadialSize::ClosestCorner => (near_x * std::f64::consts::SQRT_2, near_y * std::f64::consts::SQRT_2),
                    RadialSize::FarthestCorner => (far_x * std::f64::consts::SQRT_2, far_y * std::f64::consts::SQRT_2),
                };
                (a, b) = (rx.max(1e-9), ry.max(1e-9));
                len = a;
            }
            GradientKind::Conic { from: f, at } => {
                center = (lp(at[0], w), lp(at[1], h));
                from = f.0 as f64;
            }
        }
        // Stop positions as fractions; missing ones spread evenly (first 0, last 1), never going backwards.
        let n = g.stops.len();
        let basis = |v: nexus_css::LP| match g.kind {
            GradientKind::Conic { .. } => v.pct.0 as f64 / 100.0,
            _ => lp(v, len) / len,
        };
        let mut pos: Vec<Option<f64>> = g.stops.iter().map(|st| st.pos.map(basis)).collect();
        if pos[0].is_none() {
            pos[0] = Some(0.0);
        }
        if pos[n - 1].is_none() {
            pos[n - 1] = Some(1.0);
        }
        let mut hi = f64::MIN;
        for p in pos.iter_mut().flatten() {
            hi = hi.max(*p);
            *p = hi;
        }
        let mut i = 0;
        while i < n {
            if pos[i].is_some() {
                i += 1;
                continue;
            }
            let start = i - 1;
            let mut end = i;
            while pos[end].is_none() {
                end += 1;
            }
            let (p0, p1) = (pos[start].unwrap_or(0.0), pos[end].unwrap_or(1.0));
            for k in start + 1..end {
                pos[k] = Some(p0 + (p1 - p0) * (k - start) as f64 / (end - start) as f64);
            }
            i = end;
        }
        let stops = g
            .stops
            .iter()
            .zip(pos)
            .map(|(st, p)| {
                let a = st.color.a as f32 / 255.0;
                (p.unwrap_or(0.0), [st.color.r as f32 * a, st.color.g as f32 * a, st.color.b as f32 * a, st.color.a as f32])
            })
            .collect();
        GradientEval { kind: g.kind.clone(), w, h, a, b, len, center, from, repeating: g.repeating, stops }
    }

    /// The premultiplied color of the pixel whose center is (`u`, `v`) in the tile.
    fn color(&self, u: f64, v: f64) -> [u8; 4] {
        use nexus_css::GradientKind;
        let mut t = match self.kind {
            GradientKind::Linear(_) => ((u - self.w / 2.0) * self.a + (v - self.h / 2.0) * self.b) / self.len + 0.5,
            GradientKind::Radial { .. } => {
                let (dx, dy) = ((u - self.center.0) / self.a, (v - self.center.1) / self.b);
                (dx * dx + dy * dy).sqrt()
            }
            GradientKind::Conic { .. } => {
                let ang = (u - self.center.0).atan2(-(v - self.center.1)).to_degrees();
                ((ang - self.from).rem_euclid(360.0)) / 360.0
            }
        };
        let (first, last) = (self.stops[0].0, self.stops[self.stops.len() - 1].0);
        if self.repeating && last > first {
            t = first + (t - first).rem_euclid(last - first);
        }
        let t = t.min(last);
        let k = self.stops.partition_point(|s| s.0 <= t).clamp(1, self.stops.len() - 1);
        let ((p0, c0), (p1, c1)) = (self.stops[k - 1], self.stops[k]);
        // Before the first stop there is its color, also where all stops lie at one place (`red 1px, blue 1px`).
        let f = if t < p0 { 0.0 } else if p1 > p0 { ((t - p0) / (p1 - p0)).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let mix = |i: usize| (c0[i] + (c1[i] - c0[i]) * f).round().clamp(0.0, 255.0) as u8;
        let a = mix(3);
        // Premultiplied channels never exceed the alpha.
        [mix(0).min(a), mix(1).min(a), mix(2).min(a), a]
    }
}

/// Widths of the three box blurs that approximate a Gaussian of deviation `sigma`.
fn boxes_for_gauss(sigma: f64, n: usize) -> Vec<i64> {
    let ideal = (12.0 * sigma * sigma / n as f64 + 1.0).sqrt();
    let mut lo = ideal.floor() as i64;
    if lo % 2 == 0 {
        lo -= 1;
    }
    let lo = lo.max(1);
    let m = ((12.0 * sigma * sigma - (n as i64 * lo * lo) as f64 - 4.0 * (n as i64 * lo) as f64 - 3.0 * n as f64) / (-4.0 * lo as f64 - 4.0)).round().max(0.0) as usize;
    (0..n).map(|i| if i < m { lo } else { lo + 2 }).collect()
}

/// A long box is blurred with most of its middle left out: there every column (or row) is like the next, before the
/// blur and after it. The buffer has one of them, which stands for all.
#[derive(Clone, Copy)]
struct Fold {
    /// The column of the buffer that stands for those left out as well.
    middle: i64,
    /// How many were left out.
    left_out: i64,
}

impl Default for Fold {
    /// Nothing is left out.
    fn default() -> Fold {
        Fold { middle: i64::MAX, left_out: 0 }
    }
}

impl Fold {
    /// For a box `len` long whose corners take `corner` at each end, blurred over `reach`, in a buffer with a margin of
    /// `reach` around it.
    fn of(len: i64, corner: i64, reach: i64) -> Fold {
        let end = corner + reach;
        if len > 2 * end + 1 { Fold { middle: reach + end, left_out: len - 2 * end - 1 } } else { Fold::default() }
    }

    /// The column of a buffer `len` wide with the pixel `i` of the whole picture; `None` past its edges.
    fn at(&self, i: i64, len: usize) -> Option<usize> {
        let i = if i <= self.middle { i } else { (i - self.left_out).max(self.middle) };
        usize::try_from(i).ok().filter(|&i| i < len)
    }
}

/// A line of `len` pixels, opaque in `from..to`, blurred as the shadows are.
fn blurred_span(len: usize, from: i64, to: i64, blur: f64) -> Vec<u8> {
    let mut a: Vec<u8> = (0..len as i64).map(|i| if i >= from && i < to { 255 } else { 0 }).collect();
    let mut tmp = vec![0u8; len];
    for size in boxes_for_gauss(blur / 2.0, 3) {
        box_pass(&a, &mut tmp, len, 1, ((size - 1) / 2).max(0) as usize, true);
        std::mem::swap(&mut a, &mut tmp);
    }
    a
}

/// One box blur pass with radius `r` over `w` × `h` single-channel pixels, along rows or columns; outside is 0.
fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, rows: bool) {
    let (lines, len, stride, step) = if rows { (h, w, w, 1) } else { (w, h, 1, w) };
    let div = (2 * r + 1) as u32;
    for line in 0..lines {
        let base = line * stride;
        let at = |i: usize| src[base + i * step] as u32;
        let mut sum: u32 = (0..=r.min(len.saturating_sub(1))).map(at).sum();
        for i in 0..len {
            dst[base + i * step] = ((sum + div / 2) / div) as u8;
            if i + r + 1 < len {
                sum += at(i + r + 1);
            }
            if i >= r {
                sum -= at(i - r);
            }
        }
    }
}

/// `c` with its alpha times `mul` (the alpha of the groups without a layer).
fn tint(mul: f32, c: Rgba) -> Rgba {
    if mul >= 1.0 { c } else { Rgba { a: (c.a as f32 * mul).round() as u8, ..c } }
}

/// What a group took when it started.
enum Group {
    /// A layer: composite its pixels in `rect` (x0, y0, x1, y1) with this alpha at the end.
    Layer { alpha: f32, rect: [i64; 4] },
    /// A clip rounded by `corners` (top left, top right, bottom right, bottom left, device px): painted straight
    /// onto the target; `outside` is put back and the pixels `under` the corners are mixed in again at the end.
    Round { outside: Vec<([i64; 4], Vec<u8>)>, under: Vec<([i64; 4], Vec<u8>)>, clip: [i64; 4], corners: [[f64; 2]; 4] },
    /// A square clip: the content was painted straight onto the target; these pixels outside the clip (rectangle x0, y0,
    /// x1, y1 and its rows of RGBA bytes) are put back at the end.
    Strips(Vec<([i64; 4], Vec<u8>)>),
    /// No layer: the multiplier of the colors before the group.
    Mul(f32),
}

/// The target and the layers above it.
struct Surfaces<'a, 'b> {
    base: &'a mut PixmapMut<'b>,
    layers: Vec<Pixmap>,
    /// Layers not in use, to be reused.
    pool: Vec<Pixmap>,
    groups: Vec<Group>,
    /// The device rectangles the clip layers in use cut to, each inside the one before (outermost first).
    clips: Vec<[i64; 4]>,
    /// Product of the alphas of the active groups that have no layer.
    mul: f32,
}

impl Surfaces<'_, '_> {
    /// What items are painted into: the innermost layer or the target.
    fn target(&mut self) -> PixmapMut<'_> {
        match self.layers.last_mut() {
            Some(l) => l.as_mut(),
            None => {
                let (w, h) = (self.base.width(), self.base.height());
                // The slice is exactly w × h × 4 bytes.
                PixmapMut::from_bytes(self.base.data_mut(), w, h).expect("pixmap size")
            }
        }
    }

    /// Starts a group; `rect` is where it can paint (only that part of a layer is composited).
    fn push(&mut self, alpha: f32, rect: [i64; 4]) {
        if alpha >= 1.0 {
            self.groups.push(Group::Mul(self.mul));
            return;
        }
        // Pooled layers are transparent: `pop` clears what the group painted.
        let layer = if self.layers.len() < MAX_LAYERS {
            self.pool.pop().or_else(|| Pixmap::new(self.base.width(), self.base.height()))
        } else {
            None
        };
        match layer {
            Some(l) => {
                self.layers.push(l);
                self.groups.push(Group::Layer { alpha, rect });
            }
            None => {
                self.groups.push(Group::Mul(self.mul));
                self.mul *= alpha;
            }
        }
    }

    /// The pixels of the target in `p` (x0, y0, x1, y1), row by row.
    fn save(&mut self, p: [i64; 4]) -> Vec<u8> {
        let mut data = self.target();
        let stride = data.width() as usize * 4;
        let mut bytes = Vec::with_capacity(((p[2] - p[0]) * (p[3] - p[1])) as usize * 4);
        for y in p[1]..p[3] {
            let row = y as usize * stride;
            bytes.extend_from_slice(&data.data_mut()[row + p[0] as usize * 4..row + p[2] as usize * 4]);
        }
        bytes
    }

    /// `rect` and `clip` cut to the target, and what of `rect` is outside `clip`, saved.
    fn save_outside(&mut self, rect: [i64; 4], clip: [i64; 4]) -> ([i64; 4], [i64; 4], Vec<([i64; 4], Vec<u8>)>) {
        let (w, h) = (self.base.width() as i64, self.base.height() as i64);
        let r = [rect[0].clamp(0, w), rect[1].clamp(0, h), rect[2].clamp(0, w), rect[3].clamp(0, h)];
        let c = [clip[0].clamp(r[0], r[2]), clip[1].clamp(r[1], r[3]), clip[2].clamp(r[0], r[2]), clip[3].clamp(r[1], r[3])];
        let mut parts: Vec<[i64; 4]> = Vec::new();
        if c[2] <= c[0] || c[3] <= c[1] {
            parts.push(r);
        } else {
            parts.extend([[r[0], r[1], r[2], c[1]], [r[0], c[3], r[2], r[3]], [r[0], c[1], c[0], c[3]], [c[2], c[1], r[2], c[3]]]);
        }
        let saved = parts.into_iter().filter(|p| p[2] > p[0] && p[3] > p[1]).map(|p| (p, self.save(p))).collect();
        (r, c, saved)
    }

    fn enter_clip(&mut self, clip: [i64; 4]) {
        let inner = self.clips.last().map_or(clip, |c| [c[0].max(clip[0]), c[1].max(clip[1]), c[2].min(clip[2]), c[3].min(clip[3])]);
        self.clips.push(inner);
    }

    /// Starts a square clip group without a layer: saves what is outside `clip` in `rect` so that `pop` can put it back
    /// after the content has been painted onto the target.
    fn push_strips(&mut self, rect: [i64; 4], clip: [i64; 4]) {
        let (_, _, saved) = self.save_outside(rect, clip);
        self.groups.push(Group::Strips(saved));
        self.enter_clip(clip);
    }

    /// Starts a rounded clip group, without a layer either: saves what is outside `clip` and what lies under its
    /// corners. `pop` puts the first back and mixes the second in where the corners cut: painting P over D and then
    /// taking m·P + (1 − m)·D is the same as painting a layer and laying m times of it over D.
    fn push_round(&mut self, rect: [i64; 4], clip: [i64; 4], corners: [[f64; 2]; 4]) {
        let (r, _, outside) = self.save_outside(rect, clip);
        let mut under: Vec<([i64; 4], Vec<u8>)> = Vec::new();
        for (k, c) in corners.iter().enumerate() {
            if !(c[0] > 0.0 && c[1] > 0.0) {
                continue;
            }
            let (rx, ry) = (c[0].ceil() as i64 + 1, c[1].ceil() as i64 + 1);
            let x = if k == 0 || k == 3 { [clip[0], clip[0].saturating_add(rx)] } else { [clip[2].saturating_sub(rx), clip[2]] };
            let y = if k < 2 { [clip[1], clip[1].saturating_add(ry)] } else { [clip[3].saturating_sub(ry), clip[3]] };
            let p = [x[0].max(r[0]).max(clip[0]), y[0].max(r[1]).max(clip[1]), x[1].min(r[2]).min(clip[2]), y[1].min(r[3]).min(clip[3])];
            if p[2] > p[0] && p[3] > p[1] {
                under.push((p, self.save(p)));
            }
        }
        self.groups.push(Group::Round { outside, under, clip, corners });
        self.enter_clip(clip);
    }

    /// Puts saved pixels back.
    fn restore(&mut self, saved: Vec<([i64; 4], Vec<u8>)>) {
        let mut target = self.target();
        let stride = target.width() as usize * 4;
        let data = target.data_mut();
        for (p, bytes) in saved {
            let row_len = (p[2] - p[0]) as usize * 4;
            for (k, y) in (p[1]..p[3]).enumerate() {
                let at = y as usize * stride + p[0] as usize * 4;
                data[at..at + row_len].copy_from_slice(&bytes[k * row_len..(k + 1) * row_len]);
            }
        }
    }

    /// Ends the innermost group; a pop without a group does nothing.
    fn pop(&mut self) {
        match self.groups.pop() {
            Some(Group::Mul(m)) => self.mul = m,
            Some(Group::Strips(saved)) => {
                self.clips.pop();
                self.restore(saved);
            }
            Some(Group::Round { outside, under, clip, corners }) => {
                self.clips.pop();
                let mut target = self.target();
                round_corners(&mut target, &under, clip, &corners);
                self.restore(outside);
            }
            Some(Group::Layer { alpha, rect }) => {
                let Some(mut layer) = self.layers.pop() else { return };
                composite(&mut self.target(), &mut layer, rect, alpha);
                self.pool.push(layer);
            }
            None => {}
        }
    }
}

/// How much of device pixel (`x`, `y`) lies inside the rectangle `clip` rounded by `corners`, 0 ..= 255.
fn corner_cover(x: i64, y: i64, clip: [i64; 4], corners: &[[f64; 2]; 4]) -> u32 {
    let (x0, y0, x1, y1) = (clip[0] as f64, clip[1] as f64, clip[2] as f64, clip[3] as f64);
    let (fx, fy) = (x as f64, y as f64);
    let [tl, tr, br, bl] = *corners;
    // The corner the pixel is in (its square of the radii), with the center of the corner's ellipse.
    let corner = if fx < x0 + tl[0] && fy < y0 + tl[1] {
        Some((x0 + tl[0], y0 + tl[1], tl, 1.0, 1.0))
    } else if fx + 1.0 > x1 - tr[0] && fy < y0 + tr[1] {
        Some((x1 - tr[0], y0 + tr[1], tr, -1.0, 1.0))
    } else if fx + 1.0 > x1 - br[0] && fy + 1.0 > y1 - br[1] {
        Some((x1 - br[0], y1 - br[1], br, -1.0, -1.0))
    } else if fx < x0 + bl[0] && fy + 1.0 > y1 - bl[1] {
        Some((x0 + bl[0], y1 - bl[1], bl, 1.0, -1.0))
    } else {
        None
    };
    let Some((cx, cy, r, toward_x, toward_y)) = corner.filter(|c| c.2[0] > 0.0 && c.2[1] > 0.0) else { return 255 };
    let mut inside = 0;
    for j in 0..4 {
        for i in 0..4 {
            let (sx, sy) = (fx + (i as f64 + 0.5) / 4.0, fy + (j as f64 + 0.5) / 4.0);
            let (dx, dy) = ((sx - cx) / r[0], (sy - cy) / r[1]);
            // Inside the ellipse, or past its center towards the middle of the box on either axis.
            let straight = (sx - cx) * toward_x >= 0.0 || (sy - cy) * toward_y >= 0.0;
            if straight || dx * dx + dy * dy <= 1.0 {
                inside += 1;
            }
        }
    }
    inside * 255 / 16
}

/// Mixes the pixels saved under the corner squares `under` back into `dst` where the rounded `clip` does not
/// cover: dst·m + saved·(1 − m).
fn round_corners(dst: &mut PixmapMut<'_>, under: &[([i64; 4], Vec<u8>)], clip: [i64; 4], corners: &[[f64; 2]; 4]) {
    let w = dst.width() as usize;
    let data = dst.data_mut();
    for (k, (p, bytes)) in under.iter().enumerate() {
        let row_len = (p[2] - p[0]) as usize * 4;
        for (j, y) in (p[1]..p[3]).enumerate() {
            let saved = &bytes[j * row_len..(j + 1) * row_len];
            for (i, x) in (p[0]..p[2]).enumerate() {
                // Corner squares of large radii overlap: each pixel is mixed once.
                if under[..k].iter().any(|(q, _)| x >= q[0] && x < q[2] && y >= q[1] && y < q[3]) {
                    continue;
                }
                let m = corner_cover(x, y, clip, corners);
                if m >= 255 {
                    continue;
                }
                let at = (y as usize * w + x as usize) * 4;
                for (d, s) in data[at..at + 4].iter_mut().zip(&saved[i * 4..i * 4 + 4]) {
                    *d = ((*d as u32 * m + *s as u32 * (255 - m) + 127) / 255) as u8;
                }
            }
        }
    }
}

/// Source-over of `layer` (premultiplied) times `alpha` onto `dst` in `rect`, which is cleared in
/// `layer` afterwards. Pixel by pixel, so a band gives the pixels of a full render.
fn composite(dst: &mut PixmapMut<'_>, layer: &mut Pixmap, rect: [i64; 4], alpha: f32) {
    let w = dst.width() as usize;
    let (x0, x1) = (rect[0].max(0) as usize, (rect[2].max(0) as usize).min(w));
    let y1 = (rect[3].max(0) as usize).min(dst.height() as usize);
    if x1 <= x0 {
        return;
    }
    let m = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    let (d, l) = (dst.data_mut(), layer.data_mut());
    for y in (rect[1].max(0) as usize)..y1 {
        let row = (y * w + x0) * 4..(y * w + x1) * 4;
        for (d, l) in d[row.clone()].chunks_exact_mut(4).zip(l[row].chunks_exact_mut(4)) {
            if l[3] != 0 {
                let ia = 255 - (l[3] as u32 * m + 127) / 255;
                for k in 0..4 {
                    d[k] = ((l[k] as u32 * m + 127) / 255 + (d[k] as u32 * ia + 127) / 255).min(255) as u8;
                }
            }
            l.fill(0);
        }
    }
}

struct Raster {
    top: i32,
    scale: f32,
    scratch: Scratch,
    /// Outline of the glyph being painted.
    cmds: Vec<PathCmd>,
    /// The bitmap columns of the target columns an image is painted on.
    cols: Vec<Tap>,
    /// Source rows of opaque images mixed along x.
    rows: crate::scale::Rows,
}

/// A coordinate in device px as an integer, within ±10¹²; not finite → 0.
fn int(v: f64) -> i64 {
    if v.is_finite() { v.clamp(-1e12, 1e12) as i64 } else { 0 }
}

impl Raster {
    /// The snapped device edges x0, y0, x1, y1 of `r` relative to its own top edge, which becomes
    /// the scratch origin: geometry built from them is the same in every band.
    fn local(&mut self, r: &Rect) -> [i64; 4] {
        let s = self.scale;
        let (x, y) = (clamp_len(r.x), clamp_len(r.y));
        let (x1, y1) = (clamp_len(x + clamp_len(r.width)), clamp_len(y + clamp_len(r.height)));
        let y0 = snap(y, s) as i64;
        self.scratch.oy = y0 - self.top as i64;
        [snap(x, s) as i64, 0, snap(x1, s) as i64, snap(y1, s) as i64 - y0]
    }

    fn rect(&mut self, pm: &mut PixmapMut<'_>, rect: &Rect, color: Rgba, radii: &Radii) {
        let e = self.local(rect);
        if e[2] <= e[0] || e[3] <= e[1] || color.a == 0 {
            return;
        }
        let c = device_radii(&radii.0, self.scale as f64, (e[2] - e[0]) as f64, (e[3] - e[1]) as f64);
        if is_square(&c) {
            self.scratch.irect(pm, e, color);
            return;
        }
        let r = DRect::from_edges(e);
        if !r.intersects(&window(pm, self.scratch.oy)) {
            return;
        }
        self.scratch.shape.clear();
        self.scratch.shape.rounded_rect(r, &c, false);
        self.fill_rounded(pm, e, &c, color);
    }

    /// Fills the shape of the scratch, the box `e` (as [`Raster::local`] gives it) rounded by `c`. The rows between the
    /// corners are whole pixels from edge to edge and need no coverage.
    fn fill_rounded(&mut self, pm: &mut PixmapMut<'_>, e: [i64; 4], c: &[[f64; 2]; 4], color: Rgba) {
        let above = e[1] + c[0][1].max(c[1][1]).ceil() as i64;
        let below = e[3] - c[2][1].max(c[3][1]).ceil() as i64;
        if below - above < 8 {
            return self.scratch.fill_shape(pm, color, false);
        }
        self.scratch.irect(pm, [e[0], above, e[2], below], color);
        let (w, h, oy) = (pm.width(), pm.height() as i64, self.scratch.oy);
        let stride = w as usize * 4;
        for (y0, y1) in [(e[1], above), (below, e[3])] {
            let (from, to) = (y0.saturating_add(oy).clamp(0, h), y1.saturating_add(oy).clamp(0, h));
            if from >= to {
                continue;
            }
            let rows = &mut pm.data_mut()[from as usize * stride..to as usize * stride];
            let Some(mut part) = PixmapMut::from_bytes(rows, w, (to - from) as u32) else { continue };
            self.scratch.oy = oy - from;
            self.scratch.fill_shape(&mut part, color, false);
        }
        self.scratch.oy = oy;
    }

    /// Fills polygon `points` (document px).
    fn polygon(&mut self, pm: &mut PixmapMut<'_>, points: &[[f32; 2]], color: Rgba) {
        let s = self.scale as f64;
        let y0 = snap(points[0][1], self.scale) as i64;
        self.scratch.oy = y0 - self.top as i64;
        self.scratch.poly.clear();
        for p in points {
            self.scratch.poly.push((p[0] as f64 * s, p[1] as f64 * s - y0 as f64));
        }
        self.scratch.fill_poly(pm, color, false);
    }

    /// The outer shadow of `rect`: its shape moved by `off`, grown by `spread`, blurred (Gaussian of deviation
    /// `blur / 2`, as three box blurs), painted in `color` and only where the box itself is not.
    #[allow(clippy::too_many_arguments)]
    fn shadow(&mut self, pm: &mut PixmapMut<'_>, rect: &Rect, radii: &Radii, off: (f32, f32), blur: f32, spread: f32, color: Rgba) {
        let e = self.local(rect);
        let oy = self.scratch.oy;
        let s = self.scale as f64;
        let (w, h) = (e[2] - e[0], e[3] - e[1]);
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        let (dx, dy) = ((off.0 as f64 * s).round() as i64, (off.1 as f64 * s).round() as i64);
        let (sp, bl) = ((spread as f64 * s).round() as i64, (blur as f64 * s).clamp(0.0, 600.0));
        let sh = [e[0] + dx - sp, e[1] + dy - sp, e[2] + dx + sp, e[3] + dy + sp];
        if sh[2] <= sh[0] || sh[3] <= sh[1] {
            return;
        }
        let pad = (bl * 1.5).ceil() as i64;
        let (pw, ph) = (pm.width() as i64, pm.height() as i64);
        // The part of the shadow that is on the target (rows relative to the box top), and the buffer around it.
        let vis = [(sh[0] - pad).max(0), (sh[1] - pad).max(-oy), (sh[2] + pad).min(pw), (sh[3] + pad).min(ph - oy)];
        if vis[2] <= vis[0] || vis[3] <= vis[1] {
            return;
        }
        let (mut bx, mut by) = (vis[0] - pad, vis[1] - pad);
        let (mut bw, mut bh) = ((vis[2] - vis[0] + 2 * pad) as usize, (vis[3] - vis[1] + 2 * pad) as usize);
        if bw.saturating_mul(bh) > 16_000_000 {
            return;
        }
        let corners = device_radii(&radii.0, s, w as f64, h as f64);
        let grown = corners.map(|[rx, ry]| if rx > 0.0 && ry > 0.0 { [(rx + sp as f64).max(0.0), (ry + sp as f64).max(0.0)] } else { [0.0; 2] });
        // The columns (rows) left out of the middle of the buffer, where all are the same: see `Fold`.
        let (mut fold_x, mut fold_y) = (Fold::default(), Fold::default());
        // A shadow blurred much wider than its corners are round is, to the eye, the product of its blurred
        // horizontal and vertical extent: two lines to blur instead of the whole area, on every frame.
        let separable = bl > 0.0 && grown.iter().all(|c| c[0].max(c[1]) <= bl / 2.0);
        let (mut a, mut across, mut down) = (Vec::new(), Vec::new(), Vec::new());
        if separable {
            across = blurred_span(bw, sh[0] - bx, sh[2] - bx, bl);
            down = blurred_span(bh, sh[1] - by, sh[3] - by, bl);
        } else {
            let rr = grown.iter().fold([0.0f64; 2], |m, c| [m[0].max(c[0]), m[1].max(c[1])]);
            let (rrx, rry) = (rr[0].ceil() as i64 + 1, rr[1].ceil() as i64 + 1);
            let radii: Vec<i64> = if bl > 0.0 { boxes_for_gauss(bl / 2.0, 3).into_iter().map(|size| ((size - 1) / 2).max(0)).collect() } else { Vec::new() };
            let reach: i64 = radii.iter().sum();
            let mut sh = sh;
            let (fx, fy) = (Fold::of(sh[2] - sh[0], rrx, reach), Fold::of(sh[3] - sh[1], rry, reach));
            let small = ((sh[2] - sh[0] - fx.left_out + 2 * reach) as usize, (sh[3] - sh[1] - fy.left_out + 2 * reach) as usize);
            if small.0.saturating_mul(small.1) < bw * bh {
                (fold_x, fold_y) = (fx, fy);
                (bx, by, bw, bh) = (sh[0] - reach, sh[1] - reach, small.0, small.1);
                (sh[2], sh[3]) = (sh[2] - fx.left_out, sh[3] - fy.left_out);
            }
            a = vec![0u8; bw * bh];
            for y in sh[1].max(by)..sh[3].min(by + bh as i64) {
                let row = (y - by) as usize * bw;
                let (x0, x1) = (sh[0].max(bx), sh[2].min(bx + bw as i64));
                let corner_row = y < sh[1] + rry || y >= sh[3] - rry;
                for x in x0..x1 {
                    let c = if corner_row && (x < sh[0] + rrx || x >= sh[2] - rrx) { corner_cover(x, y, sh, &grown) } else { 255 };
                    a[row + (x - bx) as usize] = c as u8;
                }
            }
            if bl > 0.0 {
                let mut tmp = vec![0u8; a.len()];
                for r in radii {
                    box_pass(&a, &mut tmp, bw, bh, r as usize, true);
                    box_pass(&tmp, &mut a, bw, bh, r as usize, false);
                }
            }
        }
        let round = corners.iter().fold(0.0f64, |m, c| m.max(c[1])).ceil() as i64 + 1;
        for y in vis[1]..vis[3] {
            // Past the buffer there is no shadow.
            let Some(j) = fold_y.at(y - by, bh) else { continue };
            let prow = (oy + y) as usize * pm.width() as usize;
            // Beside the box only what is left and right of it is visited: nothing is painted under it.
            let spans = if y >= e[1] + round && y < e[3] - round {
                [(vis[0], e[0].min(vis[2])), (e[2].max(vis[0]), vis[2])]
            } else {
                [(vis[0], vis[2]), (0, 0)]
            };
            for x in spans.into_iter().flat_map(|(from, to)| from..to) {
                let Some(i) = fold_x.at(x - bx, bw) else { continue };
                let mut cover = if separable { (across[i] as u32 * down[j] as u32 + 127) / 255 } else { a[j * bw + i] as u32 };
                if cover == 0 {
                    continue;
                }
                // Not under the box itself.
                if x >= e[0] && x < e[2] && y >= e[1] && y < e[3] {
                    cover = cover * (255 - corner_cover(x, y, e, &corners)) / 255;
                }
                if cover == 0 {
                    continue;
                }
                let i = (prow + x as usize) * 4;
                if let Some(px) = pm.data_mut().get_mut(i..i + 4) {
                    blend(px, color, (cover * color.a as u32 + 127) / 255);
                }
            }
        }
    }

    /// The inset shadow of `rect` (a padding box): inside `rect`, where the box shape moved by `off`, shrunk by
    /// `spread` and blurred (as in [`Raster::shadow`]) does not cover it.
    #[allow(clippy::too_many_arguments)]
    fn inset_shadow(&mut self, pm: &mut PixmapMut<'_>, rect: &Rect, radii: &Radii, off: (f32, f32), blur: f32, spread: f32, color: Rgba) {
        let e = self.local(rect);
        let oy = self.scratch.oy;
        let s = self.scale as f64;
        let (w, h) = (e[2] - e[0], e[3] - e[1]);
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        let (dx, dy) = ((off.0 as f64 * s).round() as i64, (off.1 as f64 * s).round() as i64);
        let (sp, bl) = ((spread as f64 * s).round() as i64, (blur as f64 * s).clamp(0.0, 600.0));
        // The hole: the box moved by the offset and shrunk by `spread` (a positive spread makes the shadow wider).
        let sh = [e[0] + dx + sp, e[1] + dy + sp, e[2] + dx - sp, e[3] + dy - sp];
        let pad = (bl * 1.5).ceil() as i64;
        let (pw, ph) = (pm.width() as i64, pm.height() as i64);
        // Only what is inside the box and on the target can be painted.
        let vis = [e[0].max(0), e[1].max(-oy), e[2].min(pw), e[3].min(ph - oy)];
        if vis[2] <= vis[0] || vis[3] <= vis[1] {
            return;
        }
        let (mut bx, mut by) = (vis[0] - pad, vis[1] - pad);
        let (mut bw, mut bh) = ((vis[2] - vis[0] + 2 * pad) as usize, (vis[3] - vis[1] + 2 * pad) as usize);
        if bw == 0 || bh == 0 || bw.saturating_mul(bh) > 16_000_000 {
            return;
        }
        let corners = device_radii(&radii.0, s, w as f64, h as f64);
        let grown = corners.map(|[rx, ry]| if rx > 0.0 && ry > 0.0 { [(rx - sp as f64).max(0.0), (ry - sp as f64).max(0.0)] } else { [0.0; 2] });
        // The columns (rows) left out of the middle of the buffer, where all are the same: see `Fold`.
        let (mut fold_x, mut fold_y) = (Fold::default(), Fold::default());
        let rr = grown.iter().fold([0.0f64; 2], |m, c| [m[0].max(c[0]), m[1].max(c[1])]);
        let (rrx, rry) = (rr[0].ceil() as i64 + 1, rr[1].ceil() as i64 + 1);
        let boxes: Vec<i64> = if bl > 0.0 { boxes_for_gauss(bl / 2.0, 3).into_iter().map(|size| ((size - 1) / 2).max(0)).collect() } else { Vec::new() };
        let reach: i64 = boxes.iter().sum();
        let mut sh = sh;
        if sh[2] > sh[0] && sh[3] > sh[1] {
            let (fx, fy) = (Fold::of(sh[2] - sh[0], rrx, reach), Fold::of(sh[3] - sh[1], rry, reach));
            let small = ((sh[2] - sh[0] - fx.left_out + 2 * reach) as usize, (sh[3] - sh[1] - fy.left_out + 2 * reach) as usize);
            if small.0.saturating_mul(small.1) < bw * bh {
                (fold_x, fold_y) = (fx, fy);
                (bx, by, bw, bh) = (sh[0] - reach, sh[1] - reach, small.0, small.1);
                (sh[2], sh[3]) = (sh[2] - fx.left_out, sh[3] - fy.left_out);
            }
        }
        // The coverage of the shape, blurred afterwards.
        let mut a = vec![0u8; bw * bh];
        for y in sh[1].max(by)..sh[3].min(by + bh as i64) {
            let row = (y - by) as usize * bw;
            let (x0, x1) = (sh[0].max(bx), sh[2].min(bx + bw as i64));
            let corner_row = y < sh[1] + rry || y >= sh[3] - rry;
            for x in x0..x1 {
                let c = if corner_row && (x < sh[0] + rrx || x >= sh[2] - rrx) { corner_cover(x, y, sh, &grown) } else { 255 };
                a[row + (x - bx) as usize] = c as u8;
            }
        }
        if bl > 0.0 {
            let mut tmp = vec![0u8; a.len()];
            for r in boxes {
                box_pass(&a, &mut tmp, bw, bh, r as usize, true);
                box_pass(&tmp, &mut a, bw, bh, r as usize, false);
            }
        }
        let rr = corners.iter().fold([0.0f64; 2], |m, c| [m[0].max(c[0]), m[1].max(c[1])]);
        let (rrx, rry) = (rr[0].ceil() as i64 + 1, rr[1].ceil() as i64 + 1);
        for y in vis[1]..vis[3] {
            let prow = (oy + y) as usize * pm.width() as usize;
            let corner_row = y < e[1] + rry || y >= e[3] - rry;
            // Past the buffer the hole does not reach.
            let row = fold_y.at(y - by, bh).map(|j| &a[j * bw..(j + 1) * bw]);
            for x in vis[0]..vis[2] {
                let cover = 255 - row.zip(fold_x.at(x - bx, bw)).map_or(0, |(row, i)| row[i] as u32);
                if cover == 0 {
                    continue;
                }
                // Only inside the box, cut by its rounded corners.
                let inside = if corner_row && (x < e[0] + rrx || x >= e[2] - rrx) { corner_cover(x, y, e, &corners) } else { 255 };
                let cover = cover * inside / 255;
                if cover == 0 {
                    continue;
                }
                let i = (prow + x as usize) * 4;
                if let Some(px) = pm.data_mut().get_mut(i..i + 4) {
                    blend(px, color, (cover * color.a as u32 + 127) / 255);
                }
            }
        }
    }

    /// The blurred shadow of a text run: the glyphs are drawn into a buffer, blurred (see [`Raster::shadow`]) and
    /// laid onto the target in `color`.
    #[allow(clippy::too_many_arguments)]
    fn text_shadow(
        &mut self,
        pm: &mut PixmapMut<'_>,
        (x, y): (f32, f32),
        face: FaceId,
        size: f32,
        color: Rgba,
        placed: &[PlacedGlyph],
        blur: f32,
        fonts: &Fonts,
        cache: &mut GlyphCache,
    ) {
        let s = self.scale as f64;
        let size_px = size as f64 * s;
        let bl = (blur as f64 * s).clamp(0.0, 600.0);
        if color.a == 0 || placed.is_empty() || !(size_px > 0.0 && size_px.is_finite()) {
            return;
        }
        let pad = (bl * 1.5).ceil() as i64;
        let (pw, ph) = (pm.width() as i64, pm.height() as i64);
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for g in placed {
            let gx = (x as f64 + g.x as f64) * s;
            let base = ((y as f64 + g.y as f64) * s + 0.5).floor() - self.top as f64;
            (x0, x1) = (x0.min(gx), x1.max(gx));
            (y0, y1) = (y0.min(base), y1.max(base));
        }
        // The region of the target the shadow can reach, and the buffer around it for the blur.
        let reg = [
            int(x0 - size_px).max(-pad).max(0),
            int(y0 - size_px).max(0),
            int(x1 + 2.0 * size_px + pad as f64).min(pw),
            int(y1 + size_px * 0.6 + pad as f64).min(ph),
        ];
        let reg = [reg[0], reg[1].max(-pad), reg[2], reg[3]];
        if reg[2] <= reg[0] || reg[3] <= reg[1] {
            return;
        }
        let (bx, by) = (reg[0] - pad, reg[1] - pad);
        let (bw, bh) = ((reg[2] - reg[0] + 2 * pad) as usize, (reg[3] - reg[1] + 2 * pad) as usize);
        if bw.saturating_mul(bh) > 16_000_000 {
            return;
        }
        let Some(mut buf) = Pixmap::new(bw as u32, bh as u32) else { return };
        let saved_top = self.top;
        self.top += by as i32;
        let black = Rgba { r: 0, g: 0, b: 0, a: 255 };
        self.text(&mut buf.as_mut(), (x - (bx as f64 / s) as f32, y), face, size, black, placed, fonts, cache, 1.0);
        self.top = saved_top;
        let mut a: Vec<u8> = buf.data().chunks_exact(4).map(|p| p[3]).collect();
        if bl > 0.0 {
            let mut tmp = vec![0u8; a.len()];
            for size in boxes_for_gauss(bl / 2.0, 3) {
                let r = ((size - 1) / 2).max(0) as usize;
                box_pass(&a, &mut tmp, bw, bh, r, true);
                box_pass(&tmp, &mut a, bw, bh, r, false);
            }
        }
        for ty in reg[1]..reg[3] {
            let row = (ty - by) as usize * bw;
            for tx in reg[0]..reg[2] {
                let cover = a[row + (tx - bx) as usize] as u32;
                if cover == 0 {
                    continue;
                }
                let i = (ty as usize * pm.width() as usize + tx as usize) * 4;
                if let Some(px) = pm.data_mut().get_mut(i..i + 4) {
                    blend(px, color, (cover * color.a as u32 + 127) / 255);
                }
            }
        }
    }

    /// Image `bm` in tile `tile`, repeated per `repeat`, in `clip` rounded by `radii`, times `alpha`. Tile and
    /// clip edges are snapped to device pixels; each target pixel in the clip samples the bitmap bilinearly at
    /// its center (1:1 when tile and bitmap have the same device size). Only pixels in clip ∩ target (∩ tile on
    /// an axis that does not repeat) are touched.
    #[allow(clippy::too_many_arguments)]
    fn image(
        &mut self,
        pm: &mut PixmapMut<'_>,
        bm: &Bitmap,
        tile: &Rect,
        repeat: [bool; 2],
        clip: &Rect,
        radii: &Radii,
        alpha: f32,
    ) {
        // Not above 0 (or NaN): nothing.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(alpha > 0.0) {
            return;
        }
        let m = (alpha.min(1.0) * 255.0).round() as u32;
        let e = self.local(clip);
        let (s, top, oy) = (self.scale, self.top as i64, self.scratch.oy);
        if e[2] <= e[0] || e[3] <= e[1] || m == 0 {
            return;
        }
        // The tile in target pixels.
        let (x, y) = (clamp_len(tile.x), clamp_len(tile.y));
        let (x1, y1) = (clamp_len(x + clamp_len(tile.width)), clamp_len(y + clamp_len(tile.height)));
        let (tx0, ty0) = (snap(x, s) as i64, snap(y, s) as i64 - top);
        let (tw, th) = (snap(x1, s) as i64 - tx0, snap(y1, s) as i64 - top - ty0);
        if tw <= 0 || th <= 0 {
            return;
        }
        // The pixels to paint: clip ∩ target, ∩ tile on an axis without repeat.
        let (w, h) = (pm.width() as i64, pm.height() as i64);
        let (mut x0, mut y0, mut x1, mut y1) = (e[0].max(0), oy.max(0), e[2].min(w), oy.saturating_add(e[3]).min(h));
        if !repeat[0] {
            (x0, x1) = (x0.max(tx0), x1.min(tx0 + tw));
        }
        if !repeat[1] {
            (y0, y1) = (y0.max(ty0), y1.min(ty0 + th));
        }
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (bw, bh) = (bm.width(), bm.height());
        let data = bm.data();
        let mut cols = std::mem::take(&mut self.cols);
        cols.clear();
        cols.extend((x0..x1).map(|x| tap(x - tx0, tw, bw, repeat[0]).unwrap_or_default()));
        let c = device_radii(&radii.0, s as f64, (e[2] - e[0]) as f64, (e[3] - e[1]) as f64);
        if is_square(&c) {
            let stride = w as usize * 4;
            let one = tw == bw as i64 && th == bh as i64;
            let dst = pm.data_mut();
            // Nothing shows through (video frames, photos): the rows are written, not blended.
            let opaque = m == 255 && bm.is_opaque();
            self.rows.clear();
            for y in y0..y1 {
                let Some(r) = tap(y - ty0, th, bh, repeat[1]) else { continue };
                let start = y as usize * stride;
                let row = &mut dst[start + x0 as usize * 4..start + x1 as usize * 4];
                if opaque && one && !repeat[0] {
                    let from = (r[0] as usize * bw as usize + cols[0][0] as usize) * 4;
                    row.copy_from_slice(&data[from..from + row.len()]);
                } else if opaque && !one {
                    self.rows.blit(row, data, bw as usize, &cols, r);
                } else if one {
                    // 1:1: every target pixel is one bitmap pixel.
                    let src = &data[r[0] as usize * bw as usize * 4..][..bw as usize * 4];
                    for (d, c) in row.chunks_exact_mut(4).zip(&cols) {
                        let i = c[0] as usize * 4;
                        over(d, fade([src[i], src[i + 1], src[i + 2], src[i + 3]], m));
                    }
                } else {
                    for (d, &c) in row.chunks_exact_mut(4).zip(&cols) {
                        over(d, fade(sample(data, bw as usize, c, r), m));
                    }
                }
            }
        } else {
            let r = DRect::from_edges(e);
            if r.intersects(&window(pm, oy)) {
                self.scratch.shape.clear();
                self.scratch.shape.rounded_rect(r, &c, false);
                let mut row: (i64, Option<Tap>) = (i64::MIN, None);
                self.scratch.fill_shape_by(pm, &mut |x, y| {
                    if x < x0 || x >= x1 || y < y0 || y >= y1 {
                        return [0; 4];
                    }
                    if row.0 != y {
                        row = (y, tap(y - ty0, th, bh, repeat[1]));
                    }
                    let Some(r) = row.1 else { return [0; 4] };
                    fade(sample(data, bw as usize, cols[(x - x0) as usize], r), m)
                });
            }
        }
        self.cols = cols;
    }

    /// Gradient `g` in tile `tile`, repeated per `repeat` over `clip` rounded by `radii`, times `alpha`; every pixel
    /// is computed from its center (colors are interpolated premultiplied, like browsers do).
    #[allow(clippy::too_many_arguments)]
    fn gradient(&mut self, pm: &mut PixmapMut<'_>, g: &nexus_css::Gradient, tile: &Rect, repeat: [bool; 2], clip: &Rect, radii: &Radii, alpha: f32) {
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(alpha > 0.0) {
            return;
        }
        let m = (alpha.min(1.0) * 255.0).round() as u32;
        let e = self.local(clip);
        let (s, top, oy) = (self.scale, self.top as i64, self.scratch.oy);
        if e[2] <= e[0] || e[3] <= e[1] || m == 0 {
            return;
        }
        let (x, y) = (clamp_len(tile.x), clamp_len(tile.y));
        let (x1, y1) = (clamp_len(x + clamp_len(tile.width)), clamp_len(y + clamp_len(tile.height)));
        let (tx0, ty0) = (snap(x, s) as i64, snap(y, s) as i64 - top);
        let (tw, th) = (snap(x1, s) as i64 - tx0, snap(y1, s) as i64 - top - ty0);
        if tw <= 0 || th <= 0 {
            return;
        }
        let (w, h) = (pm.width() as i64, pm.height() as i64);
        let (mut x0, mut y0, mut x1, mut y1) = (e[0].max(0), oy.max(0), e[2].min(w), oy.saturating_add(e[3]).min(h));
        if !repeat[0] {
            (x0, x1) = (x0.max(tx0), x1.min(tx0 + tw));
        }
        if !repeat[1] {
            (y0, y1) = (y0.max(ty0), y1.min(ty0 + th));
        }
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let eval = GradientEval::new(g, tw as f64, th as f64, s as f64);
        let at = |px: i64, py: i64| -> [u8; 4] {
            let (u, v) = ((px - tx0).rem_euclid(tw), (py - ty0).rem_euclid(th));
            fade(eval.color(u as f64 + 0.5, v as f64 + 0.5), m)
        };
        let c = device_radii(&radii.0, s as f64, (e[2] - e[0]) as f64, (e[3] - e[1]) as f64);
        if is_square(&c) {
            let stride = w as usize * 4;
            let dst = pm.data_mut();
            for yy in y0..y1 {
                let start = yy as usize * stride;
                let row = &mut dst[start + x0 as usize * 4..start + x1 as usize * 4];
                for (i, d) in row.chunks_exact_mut(4).enumerate() {
                    over(d, at(x0 + i as i64, yy));
                }
            }
        } else {
            let r = DRect::from_edges(e);
            if r.intersects(&window(pm, oy)) {
                self.scratch.shape.clear();
                self.scratch.shape.rounded_rect(r, &c, false);
                self.scratch.fill_shape_by(pm, &mut |x, y| if x < x0 || x >= x1 || y < y0 || y >= y1 { [0; 4] } else { at(x, y) });
            }
        }
    }

    /// A decoration line from x to x + width: rows in device px from the formulas of Blink, with
    /// fs = font size · scale, B = the snapped baseline, C = B − ascent · scale: thickness
    /// T = max(1, fs/10) painted floor(T) rows (at least 1) thick; an underline starts at
    /// B + max(1, ceil(T/2)), an overline at C − thickness, a line-through at round(C + 2A/3 − T/2).
    fn decoration(
        &mut self,
        pm: &mut PixmapMut<'_>,
        kind: Deco,
        style: crate::list::DecoStyle,
        (x, width): (f32, f32),
        m: (f32, f32, f32, f32, f32),
        c: Rgba,
    ) {
        use crate::list::DecoStyle;
        let (baseline, ascent, _font_size, thickness, offset) = m;
        let s = self.scale as f64;
        let a = ascent as f64 * s;
        let b = snap(baseline, self.scale) as f64;
        let t = (thickness.max(1.0) as f64 * s).max(1.0);
        let o = offset as f64 * s;
        let cc = b - a;
        let thick = t.floor().max(1.0);
        let start = match kind {
            Deco::Underline => b + (t / 2.0).ceil().max(1.0) + o.round(),
            Deco::Overline => (cc - thick + 0.5).floor() - o.round(),
            Deco::LineThrough => (cc + 2.0 * a / 3.0 - t / 2.0 + 0.5).floor(),
        };
        let (x0, x1) = (snap(x, self.scale) as i64, snap(clamp_len(x + clamp_len(width)), self.scale) as i64);
        let top = self.top as i64;
        let bar = |pm: &mut PixmapMut<'_>, y0: f64, h: f64, xa: i64, xb: i64| {
            if xb <= xa {
                return;
            }
            let y = int(y0) - top;
            let y1 = y.saturating_add(int(h.max(1.0)));
            fill_irect(pm, [xa, y, xb, y1], c);
        };
        match style {
            DecoStyle::Solid => bar(pm, start, thick, x0, x1),
            DecoStyle::Double => {
                let h = (t / 3.0).floor().max(1.0);
                bar(pm, start, h, x0, x1);
                bar(pm, start + 2.0 * h, h, x0, x1);
            }
            DecoStyle::Dotted => {
                let step = (2.0 * t).max(2.0);
                let mut xx = x0 as f64;
                while xx < x1 as f64 {
                    bar(pm, start, thick, xx as i64, (xx + t) as i64);
                    xx += step;
                }
            }
            DecoStyle::Dashed => {
                let dash = (3.0 * t).max(1.0);
                let step = dash + (2.0 * t).max(1.0);
                let mut xx = x0 as f64;
                while xx < x1 as f64 {
                    bar(pm, start, thick, xx as i64, (xx + dash) as i64);
                    xx += step;
                }
            }
            DecoStyle::Wavy => {
                let mut xx = x0;
                while xx < x1 {
                    let phase = (xx - x0) as f64 / (2.0 * t).max(1.0);
                    let y = start + (phase * std::f64::consts::TAU).sin() * t;
                    bar(pm, y, thick, xx, xx + 1);
                    xx += 1;
                }
            }
        }
    }

    /// The glyphs `placed` of a text item at (x, y) on the baseline. Masks are blended pixel by
    /// pixel; glyphs above `MAX_MASK_SIZE` device px are filled from their outline.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        pm: &mut PixmapMut<'_>,
        (x, y): (f32, f32),
        face: FaceId,
        size: f32,
        color: Rgba,
        placed: &[PlacedGlyph],
        fonts: &Fonts,
        cache: &mut GlyphCache,
        mul: f32,
    ) {
        let s = self.scale as f64;
        let size_px = size as f64 * s;
        if color.a == 0 || !(size_px > 0.0 && size_px.is_finite()) {
            return;
        }
        let (w, h) = (pm.width() as f64, pm.height() as f64);
        for g in placed {
            let gx = (x as f64 + g.x as f64) * s;
            // The baseline row is rounded in document rows, so it does not depend on the band.
            let base = ((y as f64 + g.y as f64) * s + 0.5).floor() - self.top as f64;
            // Glyphs far from the target paint nothing (the item bounds use the same margins).
            let near = gx + 2.0 * size_px > 0.0
                && gx - 2.0 * size_px < w
                && base + size_px > 0.0
                && base - 2.0 * size_px < h;
            if !near {
                continue;
            }
            if size_px <= MAX_MASK_SIZE as f64 {
                let mut x0 = gx.floor();
                let mut sub = ((gx - x0) * 4.0).round() as u8;
                if sub >= 4 {
                    (x0, sub) = (x0 + 1.0, 0);
                }
                let Some(img) = cache.get(fonts, face, g.id, size_px as f32, sub) else { continue };
                if img.width == 0 || img.height == 0 {
                    continue;
                }
                let (ix, iy) = (int(x0) + img.left as i64, int(base) - img.top as i64);
                blit(pm, img, ix, iy, color, mul);
            } else {
                if !cache.outline(fonts, face, g.id, size_px as f32, &mut self.cmds) || self.cmds.is_empty() {
                    continue;
                }
                // Item coordinates: x as in the target, y = 0 at the baseline.
                self.scratch.oy = int(base);
                self.scratch.shape.clear();
                self.scratch.shape.outline(&self.cmds, gx, 0.0);
                self.scratch.fill_shape(pm, color, false);
            }
        }
    }
}

/// Where a target pixel samples a bitmap on one axis: bitmap indices i0 and i1 and the weight of i1 in 256ths.
pub(crate) type Tap = [u32; 3];

/// The [`Tap`] of device pixel `d` (counted from the tile's first pixel) on an axis where the tile is `t` > 0
/// device px and the bitmap `n` > 0 px: the pixel center, modulo `t` if `repeat`, scaled to the bitmap and
/// clamped to its edge pixels. None outside a tile that does not repeat.
pub(crate) fn tap(d: i64, t: i64, n: u32, repeat: bool) -> Option<Tap> {
    let d = if repeat {
        d.rem_euclid(t)
    } else if (0..t).contains(&d) {
        d
    } else {
        return None;
    };
    if t == n as i64 {
        return Some([d as u32, d as u32, 0]);
    }
    let last = n.saturating_sub(1);
    let b = ((d as f64 + 0.5) * n as f64 / t as f64 - 0.5).clamp(0.0, last as f64);
    let i = b.floor();
    let f = ((b - i) * 256.0).round() as u32;
    let i0 = (i as u32).min(last);
    let i1 = (i0 + 1).min(last);
    Some(match f {
        0 => [i0, i0, 0],
        256.. => [i1, i1, 0],
        _ => [i0, i1, f],
    })
}

/// Bitmap `data` (premultiplied, `bw` px per row) sampled bilinearly at columns `c` and rows `r`.
pub(crate) fn sample(data: &[u8], bw: usize, c: Tap, r: Tap) -> [u8; 4] {
    let at = |x: u32, y: u32| {
        let i = (y as usize * bw + x as usize) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let p00 = at(c[0], r[0]);
    if c[2] == 0 && r[2] == 0 {
        return p00;
    }
    let (p01, p10, p11) = (at(c[1], r[0]), at(c[0], r[1]), at(c[1], r[1]));
    let (fx, fy) = (c[2], r[2]);
    std::array::from_fn(|k| {
        let upper = p00[k] as u32 * (256 - fx) + p01[k] as u32 * fx;
        let lower = p10[k] as u32 * (256 - fx) + p11[k] as u32 * fx;
        ((upper * (256 - fy) + lower * fy + 32768) >> 16) as u8
    })
}

/// Premultiplied `p` times `m` / 255.
fn fade(p: [u8; 4], m: u32) -> [u8; 4] {
    if m >= 255 { p } else { p.map(|v| ((v as u32 * m + 127) / 255) as u8) }
}

/// Blends glyph image `img` with its top left corner on target pixel (x0, y0), clipped to the
/// target: a mask in `color`, a color image as it is (times `mul`, the alpha of the layerless groups).
fn blit(pm: &mut PixmapMut<'_>, img: &GlyphImage, x0: i64, y0: i64, color: Rgba, mul: f32) {
    let (w, h) = (pm.width() as i64, pm.height() as i64);
    let (iw, ih) = (img.width as i64, img.height as i64);
    let (cx0, cx1) = (x0.max(0), x0.saturating_add(iw).min(w));
    let (cy0, cy1) = (y0.max(0), y0.saturating_add(ih).min(h));
    let bpp = if img.color { 4 } else { 1 };
    if cx1 <= cx0 || cy1 <= cy0 || img.data.len() < (iw * ih) as usize * bpp {
        return;
    }
    let data = pm.data_mut();
    let m = (mul.clamp(0.0, 1.0) * 255.0).round() as u32;
    for y in cy0..cy1 {
        for x in cx0..cx1 {
            let src = ((y - y0) * iw + (x - x0)) as usize * bpp;
            let dst = (y * w + x) as usize * 4;
            let d = &mut data[dst..dst + 4];
            if img.color {
                let px = &img.data[src..src + 4];
                // Premultiplied source-over: dst = src + dst · (255 − src alpha) / 255.
                let (sa, f) = ((px[3] as u32 * m + 127) / 255, |c: u8| (c as u32 * m + 127) / 255);
                if sa == 0 {
                    continue;
                }
                let ia = 255 - sa;
                for k in 0..3 {
                    d[k] = (f(px[k]) + (d[k] as u32 * ia + 127) / 255).min(255) as u8;
                }
                d[3] = (sa + (d[3] as u32 * ia + 127) / 255).min(255) as u8;
            } else {
                let cov = img.data[src] as u32;
                if cov != 0 {
                    blend(d, color, (cov * color.a as u32 + 127) / 255);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    /// A long box blurred without its middle is the long box blurred: compared with the whole buffer, blurred plainly.
    #[test]
    fn shadows_of_large_boxes_leave_out_only_what_is_alike() {
        let (w, h) = (190i64, 150i64);
        for (blur, radius, spread) in [(10.0f64, 14.0f64, 0i64), (24.0, 13.0, 3), (0.0, 9.0, 0), (6.0, 30.0, -4)] {
            let mut pm = Pixmap::new(300, 260).unwrap();
            let mut r = Raster { top: 0, scale: 1.0, scratch: Scratch::default(), cmds: Vec::new(), cols: Vec::new(), rows: Default::default() };
            let black = Rgba { r: 0, g: 0, b: 0, a: 255 };
            let rect = Rect { x: 50.0, y: 55.0, width: w as f32, height: h as f32 };
            r.shadow(&mut pm.as_mut(), &rect, &Radii([[radius as f32; 2]; 4]), (0.0, 0.0), blur as f32, spread as f32, black);
            let grown = [[radius + spread as f64; 2]; 4];
            let sh = [50 - spread, 55 - spread, 50 + w + spread, 55 + h + spread];
            let inside = |x: i64, y: i64| x >= sh[0] && x < sh[2] && y >= sh[1] && y < sh[3];
            let mut a: Vec<u8> = (0..300 * 260i64).map(|i| (i % 300, i / 300)).map(|(x, y)| if inside(x, y) { corner_cover(x, y, sh, &grown) as u8 } else { 0 }).collect();
            if blur > 0.0 {
                let mut tmp = a.clone();
                for size in boxes_for_gauss(blur / 2.0, 3) {
                    box_pass(&a, &mut tmp, 300, 260, (size as usize - 1) / 2, true);
                    box_pass(&tmp, &mut a, 300, 260, (size as usize - 1) / 2, false);
                }
            }
            for y in 0..260i64 {
                for x in 0..300i64 {
                    // Under the box itself nothing is painted.
                    if x >= 50 && x < 50 + w && y >= 55 && y < 55 + h {
                        continue;
                    }
                    let i = (y * 300 + x) as usize;
                    assert_eq!(pm.data()[i * 4 + 3], a[i], "blur {blur} radius {radius} spread {spread} at {x},{y}");
                }
            }
        }
    }

    /// The same for the shadow inside a box: a search field, a wide one, one with a spread, one without a blur.
    #[test]
    fn inset_shadows_of_large_boxes_leave_out_only_what_is_alike() {
        let (w, h) = (210i64, 140i64);
        for (blur, radius, spread, off) in [(2.0f64, 19.0f64, 0i64, (0i64, 1i64)), (10.0, 14.0, 0, (0, 0)), (24.0, 13.0, 3, (-4, 5)), (0.0, 9.0, 2, (1, 1)), (6.0, 30.0, -4, (0, 0)), (4.0, 0.0, 100, (0, 0))] {
            let mut pm = Pixmap::new(300, 260).unwrap();
            let mut r = Raster { top: 0, scale: 1.0, scratch: Scratch::default(), cmds: Vec::new(), cols: Vec::new(), rows: Default::default() };
            let black = Rgba { r: 0, g: 0, b: 0, a: 255 };
            let rect = Rect { x: 50.0, y: 55.0, width: w as f32, height: h as f32 };
            r.inset_shadow(&mut pm.as_mut(), &rect, &Radii([[radius as f32; 2]; 4]), (off.0 as f32, off.1 as f32), blur as f32, spread as f32, black);
            let e = [50, 55, 50 + w, 55 + h];
            let corners = [[radius; 2]; 4];
            let grown = [[if radius > 0.0 { (radius - spread as f64).max(0.0) } else { 0.0 }; 2]; 4];
            let sh = [e[0] + off.0 + spread, e[1] + off.1 + spread, e[2] + off.0 - spread, e[3] + off.1 - spread];
            let inside = |x: i64, y: i64| x >= sh[0] && x < sh[2] && y >= sh[1] && y < sh[3];
            let mut a: Vec<u8> = (0..300 * 260i64).map(|i| (i % 300, i / 300)).map(|(x, y)| if inside(x, y) { corner_cover(x, y, sh, &grown) as u8 } else { 0 }).collect();
            if blur > 0.0 {
                let mut tmp = a.clone();
                for size in boxes_for_gauss(blur / 2.0, 3) {
                    box_pass(&a, &mut tmp, 300, 260, (size as usize - 1) / 2, true);
                    box_pass(&tmp, &mut a, 300, 260, (size as usize - 1) / 2, false);
                }
            }
            for y in 0..260i64 {
                for x in 0..300i64 {
                    let i = (y * 300 + x) as usize;
                    let within = x >= e[0] && x < e[2] && y >= e[1] && y < e[3];
                    let expected = if within { (255 - a[i] as u32) * corner_cover(x, y, e, &corners) / 255 } else { 0 };
                    assert_eq!(pm.data()[i * 4 + 3] as u32, expected, "blur {blur} radius {radius} spread {spread} at {x},{y}");
                }
            }
        }
    }

    /// The quick way for tall rounded boxes gives the pixels of the exact coverage, wherever the target cuts the box.
    #[test]
    fn tall_rounded_boxes_are_filled_exactly() {
        let corners = [[9.0, 7.5], [3.0, 12.0], [0.0, 0.0], [20.0, 16.4]];
        for (a, y) in [(255u8, 5i64), (120, 5), (255, -6), (255, -40), (90, 60), (255, -70)] {
            let (e, color) = ([4i64, 0, 53, 71], Rgba { r: 30, g: 160, b: 250, a });
            let paint = |quick: bool| {
                let mut pm = Pixmap::new(60, 80).unwrap();
                pm.fill(Color::from_rgba8(200, 90, 10, 255));
                let mut r = Raster { top: 0, scale: 1.0, scratch: Scratch::default(), cmds: Vec::new(), cols: Vec::new(), rows: Default::default() };
                r.scratch.oy = y;
                r.scratch.shape.rounded_rect(DRect::from_edges(e), &corners, false);
                if quick { r.fill_rounded(&mut pm.as_mut(), e, &corners, color) } else { r.scratch.fill_shape(&mut pm.as_mut(), color, false) }
                assert_eq!(r.scratch.oy, y);
                pm.take()
            };
            assert!(paint(true) == paint(false), "alpha {a} at {y}");
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];

    /// A 2 × 2 color glyph, premultiplied: opaque red, half-transparent green, nothing, opaque blue.
    fn color_glyph() -> GlyphImage {
        let data = vec![255, 0, 0, 255, 0, 64, 0, 128, 0, 0, 0, 0, 0, 0, 255, 255];
        GlyphImage { left: 0, top: 0, width: 2, height: 2, color: true, data }
    }

    fn white(w: u32, h: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(Color::WHITE);
        p
    }

    fn px(p: &Pixmap, x: usize, y: usize) -> [u8; 4] {
        let i = (y * p.width() as usize + x) * 4;
        p.data()[i..i + 4].try_into().unwrap()
    }

    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
    }

    /// The text color is ignored: a color glyph shows its own colors.
    #[test]
    fn color_glyph_keeps_its_colors() {
        let mut p = white(4, 4);
        let black = Rgba { r: 0, g: 0, b: 0, a: 255 };
        blit(&mut p.as_mut(), &color_glyph(), 1, 1, black, 1.0);
        assert_eq!(px(&p, 1, 1), RED);
        assert_eq!(px(&p, 2, 2), [0, 0, 255, 255]);
        // Half-transparent green over white: 64 + 255 · 127 / 255, the alpha stays opaque.
        assert!(near(px(&p, 2, 1), [127, 191, 127, 255]), "{:?}", px(&p, 2, 1));
        // Nothing for the empty pixel, nothing outside the glyph.
        assert_eq!(px(&p, 1, 2), [255; 4]);
        assert_eq!(px(&p, 0, 0), [255; 4]);
        assert_eq!(px(&p, 3, 3), [255; 4]);
    }

    /// A glyph partly outside the target is clipped.
    #[test]
    fn color_glyph_is_clipped() {
        let mut p = white(2, 2);
        blit(&mut p.as_mut(), &color_glyph(), -1, -1, Rgba::default(), 1.0);
        assert_eq!(px(&p, 0, 0), [0, 0, 255, 255]);
        assert_eq!(px(&p, 1, 1), [255; 4]);
        blit(&mut p.as_mut(), &color_glyph(), 5, 5, Rgba::default(), 1.0);
        blit(&mut p.as_mut(), &color_glyph(), i64::MAX, i64::MIN, Rgba::default(), 1.0);
    }

    /// In a group without a layer the alpha of the group is multiplied in.
    #[test]
    fn color_glyph_in_a_layerless_group() {
        let mut p = white(4, 4);
        blit(&mut p.as_mut(), &color_glyph(), 1, 1, Rgba::default(), 0.5);
        assert!(near(px(&p, 1, 1), [255, 127, 127, 255]), "{:?}", px(&p, 1, 1));
        assert!(near(px(&p, 2, 2), [127, 127, 255, 255]), "{:?}", px(&p, 2, 2));
    }

    /// In a group with a layer the glyph goes premultiplied into the transparent layer, and the composite with the
    /// group's alpha gives what the layerless group gives.
    #[test]
    fn color_glyph_in_a_layer() {
        let mut base = white(4, 4);
        let mut layer = Pixmap::new(4, 4).unwrap();
        blit(&mut layer.as_mut(), &color_glyph(), 1, 1, Rgba::default(), 1.0);
        assert_eq!(px(&layer, 1, 1), RED);
        assert_eq!(px(&layer, 2, 1), [0, 64, 0, 128]);
        composite(&mut base.as_mut(), &mut layer, [0, 0, 4, 4], 0.5);
        assert!(near(px(&base, 1, 1), [255, 127, 127, 255]), "{:?}", px(&base, 1, 1));
        assert!(near(px(&base, 2, 2), [127, 127, 255, 255]), "{:?}", px(&base, 2, 2));
        assert_eq!(px(&base, 0, 0), [255; 4]);
        assert!(layer.data().iter().all(|&b| b == 0), "the layer is cleared for reuse");
    }
}

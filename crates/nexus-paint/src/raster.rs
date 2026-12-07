//! The rasterizer: paints a display list into a band of device rows of the document.

use nexus_css::Rgba;
use nexus_layout::Rect;
use nexus_text::{FaceId, Fonts, GlyphCache, GlyphImage, PathCmd, MAX_MASK_SIZE};
use tiny_skia::{Pixmap, PixmapMut};

use crate::border;
use crate::list::{clamp_len, Deco, DisplayList, Item, PlacedGlyph, Radii};
use crate::path::{blend, device_radii, fill_irect, is_square, window, DRect, Scratch};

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
/// of `target` (at most [`MAX_LAYERS`] at a time), composited with the group's alpha at the end.
pub fn render(
    list: &DisplayList,
    target: &mut PixmapMut<'_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
) -> RenderStats {
    let mut stats = RenderStats::default();
    if !(scale.is_finite() && scale > 0.0) {
        return stats;
    }
    let s = scale as f64;
    // The band in px, one px wider each way than the device rows.
    let band = (top as f64 / s - 1.0, (top as f64 + target.height() as f64) / s + 1.0);
    let mut sf = Surfaces { base: target, layers: Vec::new(), pool: Vec::new(), groups: Vec::new(), mul: 1.0 };
    let mut r = Raster { top, scale, scratch: Scratch::default(), cmds: Vec::new() };
    let n = list.items.len();
    let mut i = 0;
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
                } else {
                    sf.push(if shown { alpha.min(1.0) } else { 0.0 }, rect);
                    stats.max_layers = stats.max_layers.max(sf.layers.len() as u32);
                }
            }
            Item::PopOpacity => sf.pop(),
            Item::Rect { rect, color, radii } if visible => {
                let color = tint(sf.mul, *color);
                r.rect(&mut sf.target(), rect, color, radii);
                stats.items += 1;
            }
            Item::Border { rect, widths, styles, colors, radii } if visible => {
                let e = r.local(rect);
                let colors = colors.map(|c| tint(sf.mul, c));
                border::draw(&mut sf.target(), &mut r.scratch, e, widths, styles, &colors, &radii.0, s);
                stats.items += 1;
            }
            Item::Text { x, y, face, size, color, glyphs: range } if visible => {
                let placed = list.glyphs.get(range.start as usize..range.end as usize).unwrap_or_default();
                let mul = sf.mul;
                r.text(&mut sf.target(), (*x, *y), *face, *size, tint(mul, *color), placed, fonts, glyphs, mul);
                stats.items += 1;
            }
            Item::Decoration { kind, x, width, baseline, ascent, font_size, color } if visible => {
                let color = tint(sf.mul, *color);
                r.decoration(&mut sf.target(), *kind, (*x, *width), (*baseline, *ascent, *font_size), color);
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

/// `c` with its alpha times `mul` (the alpha of the groups without a layer).
fn tint(mul: f32, c: Rgba) -> Rgba {
    if mul >= 1.0 { c } else { Rgba { a: (c.a as f32 * mul).round() as u8, ..c } }
}

/// What a group took when it started.
enum Group {
    /// A layer: composite its pixels in `rect` (x0, y0, x1, y1) with this alpha at the end.
    Layer { alpha: f32, rect: [i64; 4] },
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

    /// Ends the innermost group; a pop without a group does nothing.
    fn pop(&mut self) {
        match self.groups.pop() {
            Some(Group::Mul(m)) => self.mul = m,
            Some(Group::Layer { alpha, rect }) => {
                let Some(mut layer) = self.layers.pop() else { return };
                composite(&mut self.target(), &mut layer, rect, alpha);
                self.pool.push(layer);
            }
            None => {}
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
        self.scratch.fill_shape(pm, color, false);
    }

    /// A decoration line from x to x + width: rows in device px from the formulas of Blink, with
    /// fs = font size · scale, B = the snapped baseline, C = B − ascent · scale: thickness
    /// T = max(1, fs/10) painted floor(T) rows (at least 1) thick; an underline starts at
    /// B + max(1, ceil(T/2)), an overline at C − thickness, a line-through at round(C + 2A/3 − T/2).
    fn decoration(&mut self, pm: &mut PixmapMut<'_>, kind: Deco, (x, width): (f32, f32), m: (f32, f32, f32), c: Rgba) {
        let (baseline, ascent, font_size) = m;
        let s = self.scale as f64;
        let fs = font_size as f64 * s;
        let a = ascent as f64 * s;
        let b = snap(baseline, self.scale) as f64;
        let t = (fs / 10.0).max(1.0);
        let thick = t.floor().max(1.0);
        let cc = b - a;
        let start = match kind {
            Deco::Underline => b + (t / 2.0).ceil().max(1.0),
            Deco::Overline => (cc - thick + 0.5).floor(),
            Deco::LineThrough => (cc + 2.0 * a / 3.0 - t / 2.0 + 0.5).floor(),
        };
        let (x0, x1) = (snap(x, self.scale) as i64, snap(clamp_len(x + clamp_len(width)), self.scale) as i64);
        let y0 = int(start) - self.top as i64;
        let y1 = y0.saturating_add(int(thick));
        fill_irect(pm, [x0, y0, x1, y1], c);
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

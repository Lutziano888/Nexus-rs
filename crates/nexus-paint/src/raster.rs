//! The rasterizer: paints a display list into a band of device rows of the document.

use nexus_css::Rgba;
use nexus_layout::Rect;
use nexus_text::{Fonts, GlyphCache};
use tiny_skia::PixmapMut;

use crate::border;
use crate::list::{clamp_len, DisplayList, Item, Radii};
use crate::path::{device_radii, is_square, window, DRect, Scratch};

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    /// Items painted (not culled).
    pub items: u32,
    /// The most layers in use at once.
    pub max_layers: u32,
}

/// Device coordinates stay within ±2³⁰.
const SNAP_MAX: f64 = (1u32 << 30) as f64;

/// `v` px at `scale` as a device pixel edge: floor(v·scale + 0.5), within ±2³⁰; not finite → 0.
pub fn snap(v: f32, scale: f32) -> i32 {
    let t = (v as f64 * scale as f64 + 0.5).floor();
    if t.is_finite() { t.clamp(-SNAP_MAX, SNAP_MAX) as i32 } else { 0 }
}

/// Paints `list` from device row `top` on: row 0 of `target` is document row `top` at `scale`.
/// The canvas color is not painted (the caller does that). Text, decorations and groups come
/// with task 4: here text and decorations are skipped and groups paint their items directly.
pub fn render(
    list: &DisplayList,
    target: &mut PixmapMut<'_>,
    top: i32,
    scale: f32,
    fonts: &Fonts,
    glyphs: &mut GlyphCache,
) -> RenderStats {
    let _ = (fonts, glyphs);
    let mut stats = RenderStats::default();
    if !(scale.is_finite() && scale > 0.0) {
        return stats;
    }
    let s = scale as f64;
    // The band in px, one px wider each way than the device rows.
    let band = (top as f64 / s - 1.0, (top as f64 + target.height() as f64) / s + 1.0);
    let mut r = Raster { pm: target, top, scale, scratch: Scratch::default() };
    let n = list.items.len();
    let mut i = 0;
    while i < n {
        let visible = list.bounds.get(i).is_none_or(|b| {
            let y = b.y as f64;
            y < band.1 && y + b.height as f64 > band.0
        });
        match &list.items[i] {
            Item::PushOpacity { end, .. } if !visible => {
                // Skip the group to its end; a bad end only skips the marker.
                let e = *end as usize;
                if e > i && e < n {
                    i = e;
                }
            }
            Item::Rect { rect, color, radii } if visible => {
                r.rect(rect, *color, radii);
                stats.items += 1;
            }
            Item::Border { rect, widths, styles, colors, radii } if visible => {
                let e = r.local(rect);
                border::draw(r.pm, &mut r.scratch, e, widths, styles, colors, &radii.0, s);
                stats.items += 1;
            }
            _ => {}
        }
        i += 1;
    }
    stats
}

struct Raster<'a, 'b> {
    pm: &'a mut PixmapMut<'b>,
    top: i32,
    scale: f32,
    scratch: Scratch,
}

impl Raster<'_, '_> {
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

    fn rect(&mut self, rect: &Rect, color: Rgba, radii: &Radii) {
        let e = self.local(rect);
        if e[2] <= e[0] || e[3] <= e[1] || color.a == 0 {
            return;
        }
        let c = device_radii(&radii.0, self.scale as f64, (e[2] - e[0]) as f64, (e[3] - e[1]) as f64);
        if is_square(&c) {
            self.scratch.irect(self.pm, e, color);
            return;
        }
        let r = DRect::from_edges(e);
        if !r.intersects(&window(self.pm, self.scratch.oy)) {
            return;
        }
        self.scratch.shape.clear();
        self.scratch.shape.rounded_rect(r, &c, false);
        self.scratch.fill_shape(self.pm, color, false);
    }
}

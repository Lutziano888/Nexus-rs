//! Borders in device px. Widths snap to whole device px; `double`, `groove` and `ridge` become two
//! borders (outer and inner part of each side), `inset`/`outset` become per-side colors, so what
//! is painted is a [`Single`]: per side one color, solid, dashed or dotted.
//!
//! A single border with one solid color is a ring. Otherwise each side is painted on its own:
//! without radii the side band is filled with exact pixel coverage and adjacent sides meet on the
//! corner diagonal; with radii each side's quad (corner diagonals extended inward, as in Blink) is
//! filled times the coverage of the ring.

use nexus_css::{BorderStyle, Rgba};
use tiny_skia::PixmapMut;

use crate::path::{
    circle, clip, device_radii, inset_radii, intersect, is_square, window, Corners, DRect, Half, Pt, Scratch,
    Shape,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Solid,
    Dashed,
    Dotted,
}

/// A border with one color per side.
struct Single {
    /// Outer edges x0, y0, x1, y1.
    o: [i64; 4],
    /// Side widths: top, right, bottom, left.
    w: [i64; 4],
    kind: [Kind; 4],
    color: [Rgba; 4],
    /// Outer corner radii.
    radii: Corners,
}

impl Single {
    /// Inner edges x0, y0, x1, y1.
    fn inner(&self) -> [i64; 4] {
        [self.o[0] + self.w[3], self.o[1] + self.w[0], self.o[2] - self.w[1], self.o[3] - self.w[2]]
    }
}

/// Paints a border with outer device edges `o` (item coordinates, see [`Scratch::oy`]); widths and
/// radii in px.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    pm: &mut PixmapMut<'_>,
    sc: &mut Scratch,
    o: [i64; 4],
    widths: &[f32; 4],
    styles: &[BorderStyle; 4],
    colors: &[Rgba; 4],
    radii: &[[f32; 2]; 4],
    scale: f64,
) {
    let (bw, bh) = (o[2] - o[0], o[3] - o[1]);
    if bw <= 0 || bh <= 0 || !DRect::from_edges(o).intersects(&window(pm, sc.oy)) {
        return;
    }
    let mut w = [0i64; 4];
    for s in 0..4 {
        let css = widths[s] as f64;
        if css > 0.0 && !matches!(styles[s], BorderStyle::None | BorderStyle::Hidden) {
            w[s] = ((css * scale).round().min(1e15) as i64).max(1);
        }
    }
    // The inner edge never crosses the opposite one.
    w[0] = w[0].min(bh);
    w[2] = w[2].min(bh - w[0]);
    w[3] = w[3].min(bw);
    w[1] = w[1].min(bw - w[3]);
    let radii = device_radii(radii, scale, bw as f64, bh as f64);

    let mut outer = Single { o, w, kind: [Kind::Solid; 4], color: *colors, radii };
    let mut inner_w = [0i64; 4];
    let mut inner_style = [BorderStyle::Solid; 4];
    for s in 0..4 {
        let band = (w[s] + 1) / 3;
        let (style, inner) = match styles[s] {
            BorderStyle::Double if band >= 1 => (BorderStyle::Solid, (BorderStyle::Solid, band, band)),
            BorderStyle::Groove => (BorderStyle::Inset, (BorderStyle::Outset, w[s] / 2, w[s] - w[s] / 2)),
            BorderStyle::Ridge => (BorderStyle::Outset, (BorderStyle::Inset, w[s] / 2, w[s] - w[s] / 2)),
            style => (style, (BorderStyle::Solid, w[s], 0)),
        };
        (outer.kind[s], outer.color[s]) = resolve(style, s, colors[s]);
        outer.w[s] = inner.1;
        (inner_style[s], inner_w[s]) = (inner.0, inner.2);
    }
    paint_single(pm, sc, &outer);
    if inner_w.iter().any(|&v| v > 0) {
        // The inner part's outer edge: inset by the side width minus the inner part.
        let off: [i64; 4] = std::array::from_fn(|s| w[s] - inner_w[s]);
        let o = [o[0] + off[3], o[1] + off[0], o[2] - off[1], o[3] - off[2]];
        let radii = inset_radii(&radii, off);
        let mut inner = Single { o, w: inner_w, kind: [Kind::Solid; 4], color: *colors, radii };
        for s in 0..4 {
            (inner.kind[s], inner.color[s]) = resolve(inner_style[s], s, colors[s]);
        }
        paint_single(pm, sc, &inner);
    }
}

/// The kind and color of side `side` in a style without parts.
fn resolve(style: BorderStyle, side: usize, c: Rgba) -> (Kind, Rgba) {
    let top_left = side == 0 || side == 3;
    match style {
        BorderStyle::Dashed => (Kind::Dashed, c),
        BorderStyle::Dotted => (Kind::Dotted, c),
        BorderStyle::Inset => (Kind::Solid, if top_left { dark(c) } else { light(c) }),
        BorderStyle::Outset => (Kind::Solid, if top_left { light(c) } else { dark(c) }),
        _ => (Kind::Solid, c),
    }
}

/// Blink's `Color::Dark`: round(c · max(0, (v − 0.33)/v)) with v = max(r, g, b)/255; black → 84.
fn dark(c: Rgba) -> Rgba {
    let v = c.r.max(c.g).max(c.b) as f64 / 255.0;
    if v == 0.0 {
        return Rgba { r: 84, g: 84, b: 84, a: c.a };
    }
    scale_rgb(c, ((v - 0.33) / v).max(0.0))
}

/// Blink's `Color::Light`: round(c · min(1, v + 0.33)/v); black → 168.
fn light(c: Rgba) -> Rgba {
    let v = c.r.max(c.g).max(c.b) as f64 / 255.0;
    if v == 0.0 {
        return Rgba { r: 168, g: 168, b: 168, a: c.a };
    }
    scale_rgb(c, (v + 0.33).min(1.0) / v)
}

fn scale_rgb(c: Rgba, f: f64) -> Rgba {
    let m = |v: u8| (v as f64 * f).round().clamp(0.0, 255.0) as u8;
    Rgba { r: m(c.r), g: m(c.g), b: m(c.b), a: c.a }
}

fn paint_single(pm: &mut PixmapMut<'_>, sc: &mut Scratch, b: &Single) {
    let Some(first) = (0..4).find(|&s| b.w[s] > 0) else { return };
    if (0..4).all(|s| b.w[s] <= 0 || b.color[s].a == 0) {
        return;
    }
    let i = b.inner();
    let rounded = !is_square(&b.radii);
    let uniform = (0..4).all(|s| b.w[s] <= 0 || (b.kind[s] == Kind::Solid && b.color[s] == b.color[first]));
    if uniform {
        let (o, c) = (b.o, b.color[first]);
        if !rounded {
            sc.irect(pm, [o[0], o[1], o[2], i[1]], c);
            sc.irect(pm, [o[0], i[3], o[2], o[3]], c);
            sc.irect(pm, [o[0], i[1], i[0], i[3]], c);
            sc.irect(pm, [i[2], i[1], o[2], i[3]], c);
        } else {
            sc.shape.clear();
            ring(&mut sc.shape, b, i);
            sc.fill_shape(pm, c, false);
        }
    } else if rounded {
        sides_rounded(pm, sc, b, i);
    } else {
        sides_square(pm, sc, b, i);
    }
}

/// Adds the ring between the outer and the inner rounded rect (a hole) to `shape`.
fn ring(shape: &mut Shape, b: &Single, i: [i64; 4]) {
    shape.rounded_rect(DRect::from_edges(b.o), &b.radii, false);
    if i[2] > i[0] && i[3] > i[1] {
        shape.rounded_rect(DRect::from_edges(i), &inset_radii(&b.radii, b.w), true);
    }
}

/// One side in its own coordinates: `along` the side (outer edge o0 … o1, inner edge i0 … i1) and
/// `across` it (outer edge at `out`, inner edge at `inn`).
struct Side {
    horiz: bool,
    o0: f64,
    o1: f64,
    i0: f64,
    i1: f64,
    out: f64,
    inn: f64,
}

/// The sides at the low and at the high end of each side: top → left, right; right → top, bottom; …
const NEIGHBORS: [(usize, usize); 4] = [(3, 1), (0, 2), (3, 1), (0, 2)];

impl Side {
    fn new(s: usize, o: [i64; 4], i: [i64; 4]) -> Side {
        let (o, i) = (o.map(|v| v as f64), i.map(|v| v as f64));
        let (horiz, out, inn) = match s {
            0 => (true, o[1], i[1]),
            1 => (false, o[2], i[2]),
            2 => (true, o[3], i[3]),
            _ => (false, o[0], i[0]),
        };
        if horiz {
            Side { horiz, o0: o[0], o1: o[2], i0: i[0], i1: i[2], out, inn }
        } else {
            Side { horiz, o0: o[1], o1: o[3], i0: i[1], i1: i[3], out, inn }
        }
    }

    fn pt(&self, along: f64, across: f64) -> Pt {
        if self.horiz { (along, across) } else { (across, along) }
    }

    /// The rect along a0 … a1, across c0 … c1 as polygon `poly`.
    fn rect(&self, poly: &mut Vec<Pt>, a0: f64, a1: f64, c0: f64, c1: f64) {
        poly.clear();
        poly.extend([self.pt(a0, c0), self.pt(a1, c0), self.pt(a1, c1), self.pt(a0, c1)]);
    }

    /// The side's extent across, low to high.
    fn across(&self) -> (f64, f64) {
        (self.out.min(self.inn), self.out.max(self.inn))
    }

    fn width(&self) -> f64 {
        (self.inn - self.out).abs()
    }

    /// The dashes k0 ..= k1 of pattern (step, d) that reach into `win`.
    fn visible(&self, win: &DRect, step: f64, d: f64, n: f64) -> (f64, f64) {
        let (lo, hi) = if self.horiz { (win.x0, win.x1) } else { (win.y0, win.y1) };
        (((lo - self.o0 - d) / step).floor().max(0.0), ((hi - self.o0) / step).ceil().min(n - 1.0))
    }
}

/// The dash pattern of a side `w` wide with an outer edge `len` long: (step, dash length, count),
/// dash k from k·step, the first and the last at the corners. None: the side is solid.
fn dashes(kind: Kind, w: f64, len: f64) -> Option<(f64, f64, f64)> {
    let (d, g) = match kind {
        Kind::Solid => return None,
        Kind::Dashed if w >= 3.0 => (2.0 * w, w),
        Kind::Dashed => (3.0 * w, 2.0 * w),
        Kind::Dotted => (w, w),
    };
    let n = ((len + g) / (d + g)).round();
    let gap = (len - n * d) / (n - 1.0);
    (n >= 2.0 && gap > 0.0).then_some((d + gap, d, n))
}

/// Start of dash `k` (of `n`) along a side. Square dots (dotted, under 3 px) sit on whole pixels
/// like Chrome's, so they stay crisp: whole gaps, and the leftover pixels go one each to the gaps
/// in the middle, so the gaps at both ends stay the narrowest. Everything else keeps its
/// fractional position.
fn dot_start(kind: Kind, w: f64, o0: f64, k: f64, step: f64, n: f64, d: f64) -> f64 {
    let plain = o0 + k * step;
    if kind != Kind::Dotted || round_dots(kind, w) || n < 2.0 {
        return plain;
    }
    let (gaps, gap) = (n - 1.0, step - d);
    let total = (gap * gaps).round();
    if (gap * gaps - total).abs() > 1e-3 || total < 0.0 {
        return o0 + (k * step + 1e-6).floor();
    }
    let whole = (gap + 1e-9).floor();
    let extra = (total - whole * gaps).clamp(0.0, gaps);
    let first = ((gaps - extra) / 2.0).floor();
    o0 + k * (d + whole) + (k - first).clamp(0.0, extra)
}

fn round_dots(kind: Kind, w: f64) -> bool {
    kind == Kind::Dotted && w >= 3.0
}

/// The dash pattern of side `s` of `b`.
fn side_dashes(b: &Single, s: usize) -> Option<(f64, f64, f64)> {
    let len = if s.is_multiple_of(2) { b.o[2] - b.o[0] } else { b.o[3] - b.o[1] };
    dashes(b.kind[s], b.w[s] as f64, len as f64)
}

/// True if side `t` paints all of what side `s` leaves to it in their corner: its half of the
/// corner square, or with round dots on both sides of the same width, its half of the shared dot.
fn covers_corner(b: &Single, s: usize, t: usize) -> bool {
    let round = |s: usize| round_dots(b.kind[s], b.w[s] as f64) && side_dashes(b, s).is_some();
    match side_dashes(b, t) {
        None => true,
        Some(_) if round(t) => round(s) && b.w[s] == b.w[t],
        Some((_, d, _)) => d >= b.w[s] as f64,
    }
}

/// Side `s` paints its whole corner square (or corner dot) shared with `t`, not just its half up to
/// the diagonal, if `t` is painted later, covers its half and both are opaque: `t` then paints its
/// half with an anti-aliased edge over `s`, without a seam on the diagonal.
fn extends(b: &Single, s: usize, t: usize) -> bool {
    t > s && b.w[t] > 0 && b.color[s].a == 255 && b.color[t].a == 255 && covers_corner(b, s, t)
}

/// Sides without radii, in the order top, right, bottom, left.
fn sides_square(pm: &mut PixmapMut<'_>, sc: &mut Scratch, b: &Single, i: [i64; 4]) {
    let win = window(pm, sc.oy);
    // `s` names the side everywhere (colors, widths, kinds, neighbors), not just an index.
    #[allow(clippy::needless_range_loop)]
    for s in 0..4 {
        let c = b.color[s];
        if b.w[s] <= 0 || c.a == 0 {
            continue;
        }
        let side = Side::new(s, b.o, i);
        let (c0, c1) = side.across();
        let (v0, v1) = if side.horiz { (win.y0, win.y1) } else { (win.x0, win.x1) };
        if c1 <= v0 || c0 >= v1 {
            continue;
        }
        let (lo, hi) = NEIGHBORS[s];
        // The corner diagonal from the outer to the inner corner; this side keeps the part at its edge.
        let mitre = |ext: bool, o: f64, i: f64| match ext || o == i {
            true => None,
            false => Half::through(side.pt(o, side.out), side.pt(i, side.inn), side.pt(i, side.out)),
        };
        let h = [mitre(extends(b, s, lo), side.o0, side.i0), mitre(extends(b, s, hi), side.o1, side.i1)];
        let w = side.width();
        let Some((step, d, n)) = dashes(b.kind[s], w, side.o1 - side.o0) else {
            piece(pm, sc, &side, side.o0, side.o1, h, c);
            continue;
        };
        // A corner dot the neighbor painted whole in the same color is not painted again.
        let shared = |t: usize| extends(b, t, s) && b.color[t] == c;
        let (skip0, skip1) = (shared(lo), shared(hi));
        let (mut k, k1) = side.visible(&win, step, d, n);
        while k <= k1 {
            let a = dot_start(b.kind[s], w, side.o0, k, step, n, d);
            if round_dots(b.kind[s], w) {
                if (k == 0.0 && skip0) || (k == n - 1.0 && skip1) {
                    k += 1.0;
                    continue;
                }
                let (x, y) = side.pt(a + d / 2.0, (side.out + side.inn) / 2.0);
                sc.poly.clear();
                circle(&mut sc.poly, x, y, d / 2.0);
                for h in h.iter().flatten() {
                    clip(&mut sc.poly, &mut sc.tmp, *h);
                }
                sc.fill_poly(pm, c, false);
            } else {
                piece(pm, sc, &side, a, a + d, h, c);
            }
            k += 1.0;
        }
    }
}

/// Paints the side along a0 … a1, across all of its width. In a corner square with a mitre `h`
/// only the part up to the diagonal is painted (anti-aliased); elsewhere coverage is exact.
fn piece(pm: &mut PixmapMut<'_>, sc: &mut Scratch, side: &Side, a0: f64, a1: f64, h: [Option<Half>; 2], c: Rgba) {
    let (c0, c1) = side.across();
    let corner = |pm: &mut PixmapMut<'_>, sc: &mut Scratch, a0: f64, a1: f64, h: Option<Half>| match h {
        Some(h) => {
            side.rect(&mut sc.poly, a0, a1, c0, c1);
            clip(&mut sc.poly, &mut sc.tmp, h);
            sc.fill_poly(pm, c, false);
        }
        None => span(pm, sc, side, a0, a1, c),
    };
    if a0 < side.i0 {
        corner(pm, sc, a0, a1.min(side.i0), h[0]);
    }
    let (m0, m1) = (a0.max(side.i0), a1.min(side.i1));
    if m1 > m0 {
        span(pm, sc, side, m0, m1, c);
    }
    if a1 > side.i1 {
        corner(pm, sc, a0.max(side.i1), a1, h[1]);
    }
}

/// Fills along a0 … a1 (fractional) across the side's width (whole px): pixels cut by an end get
/// the color with alpha × covered fraction.
fn span(pm: &mut PixmapMut<'_>, sc: &Scratch, side: &Side, a0: f64, a1: f64, c: Rgba) {
    // Beyond the window everything is cut off at whole pixels, which changes nothing visible.
    let win = window(pm, sc.oy);
    let (a0, a1) = if side.horiz { (a0.max(win.x0), a1.min(win.x1)) } else { (a0.max(win.y0), a1.min(win.y1)) };
    // Written so that NaN returns, too.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(a1 > a0) {
        return;
    }
    let (c0, c1) = side.across();
    let (c0, c1) = (c0 as i64, c1 as i64);
    let mut cells = |p0: f64, p1: f64, cover: f64| {
        let a = (c.a as f64 * cover).round().clamp(0.0, 255.0) as u8;
        let (p0, p1) = (p0 as i64, p1 as i64);
        let e = if side.horiz { [p0, c0, p1, c1] } else { [c0, p0, c1, p1] };
        sc.irect(pm, e, Rgba { a, ..c });
    };
    let (f0, f1) = (a0.ceil(), a1.floor());
    if f0 > f1 {
        cells(f1, f0, a1 - a0);
        return;
    }
    if f0 > a0 {
        cells(f0 - 1.0, f0, f0 - a0);
    }
    if f1 > f0 {
        cells(f0, f1, 1.0);
    }
    if a1 > f1 {
        cells(f1, f1 + 1.0, a1 - f1);
    }
}

/// Sides with radii: each side's quad, times the coverage of the ring. Rare, so it may be slow.
fn sides_rounded(pm: &mut PixmapMut<'_>, sc: &mut Scratch, b: &Single, i: [i64; 4]) {
    sc.clip.clear();
    ring(&mut sc.clip, b, i);
    let win = window(pm, sc.oy);
    let (o, ir) = (b.o.map(|v| v as f64), i.map(|v| v as f64));
    // Corners: top left, top right, bottom right, bottom left.
    let outer = [(o[0], o[1]), (o[2], o[1]), (o[2], o[3]), (o[0], o[3])];
    let mut inner = [(ir[0], ir[1]), (ir[2], ir[1]), (ir[2], ir[3]), (ir[0], ir[3])];
    // A rounded inner corner moves along the diagonal to the chord of its arc, so that the quads
    // reach the parts of the ring inside the inner rect.
    let r = inset_radii(&b.radii, b.w);
    let chords = [
        ((ir[0] + r[0][0], ir[1]), (ir[0], ir[1] + r[0][1])),
        ((ir[2] - r[1][0], ir[1]), (ir[2], ir[1] + r[1][1])),
        ((ir[2] - r[2][0], ir[3]), (ir[2], ir[3] - r[2][1])),
        ((ir[0] + r[3][0], ir[3]), (ir[0], ir[3] - r[3][1])),
    ];
    for k in 0..4 {
        if r[k][0] > 0.0
            && r[k][1] > 0.0
            && let Some(p) = intersect(outer[k], inner[k], chords[k].0, chords[k].1)
        {
            inner[k] = p;
        }
    }
    for s in 0..4 {
        let c = b.color[s];
        if b.w[s] <= 0 || c.a == 0 {
            continue;
        }
        let (k0, k1) = (s, (s + 1) % 4);
        let quad = [outer[k0], inner[k0], inner[k1], outer[k1]];
        let center = (quad.iter().map(|p| p.0).sum::<f64>() / 4.0, quad.iter().map(|p| p.1).sum::<f64>() / 4.0);
        let halves: [Option<Half>; 4] = std::array::from_fn(|j| Half::through(quad[j], quad[(j + 1) % 4], center));
        let side = Side::new(s, b.o, i);
        let w = side.width();
        let Some((step, d, n)) = dashes(b.kind[s], w, side.o1 - side.o0) else {
            sc.poly.clear();
            sc.poly.extend(quad);
            sc.fill_poly(pm, c, true);
            continue;
        };
        let across = |p: &Pt| if side.horiz { p.1 } else { p.0 };
        let q0 = quad.iter().map(across).fold(f64::MAX, f64::min);
        let q1 = quad.iter().map(across).fold(f64::MIN, f64::max);
        // All visible dashes go into one shape (they do not overlap): one clipped fill per side.
        sc.shape.clear();
        let (mut k, k1) = side.visible(&win, step, d, n);
        while k <= k1 {
            let a = dot_start(b.kind[s], w, side.o0, k, step, n, d);
            if round_dots(b.kind[s], w) {
                let (x, y) = side.pt(a + d / 2.0, (side.out + side.inn) / 2.0);
                sc.poly.clear();
                circle(&mut sc.poly, x, y, d / 2.0);
            } else {
                side.rect(&mut sc.poly, a, a + d, q0, q1);
            }
            for h in halves.iter().flatten() {
                clip(&mut sc.poly, &mut sc.tmp, *h);
            }
            sc.shape.polygon(&sc.poly);
            k += 1.0;
        }
        sc.poly.clear();
        sc.fill_shape(pm, c, true);
    }
}

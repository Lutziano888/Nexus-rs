//! Device-space geometry and the anti-aliased fill.
//!
//! Coordinates are device px in f64, relative to the item being painted: x as in the document, y
//! from the item's snapped top edge, which lies on target row [`Scratch::oy`]. Geometry thus never
//! depends on the band. Anti-aliased shapes are line segments of closed contours, filled with
//! exact area coverage one row at a time, so a band paints exactly the pixels of a full frame
//! (tiny-skia's anti-aliased path fill clips curves to the target, which changes its result).
//! Whole-pixel rects go through tiny-skia.

use nexus_css::Rgba;
use nexus_text::PathCmd;
use tiny_skia::PixmapMut;

/// κ: control point distance of a quarter ellipse as a cubic, relative to the radius.
const KAPPA: f64 = 0.5523;

/// The error allowed when a glyph outline is cut into lines, in device px.
const FLATNESS: f64 = 0.05;

/// How far beyond the target edges an item still counts as visible.
const MARGIN: f64 = 2.0;

pub(crate) type Pt = (f64, f64);

/// Corner radii (rx, ry) in device px: top left, top right, bottom right, bottom left.
pub(crate) type Corners = [[f64; 2]; 4];

/// A rect from (x0, y0) to (x1, y1).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DRect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl DRect {
    pub fn from_edges(e: [i64; 4]) -> DRect {
        DRect { x0: e[0] as f64, y0: e[1] as f64, x1: e[2] as f64, y1: e[3] as f64 }
    }

    pub fn intersects(&self, o: &DRect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
}

/// The target with a small margin, for an item whose y = 0 is target row `oy`: what lies outside
/// of it never shows.
pub(crate) fn window(pm: &PixmapMut<'_>, oy: i64) -> DRect {
    let (w, h, oy) = (pm.width() as f64, pm.height() as f64, oy as f64);
    DRect { x0: -MARGIN, y0: -MARGIN - oy, x1: w + MARGIN, y1: h + MARGIN - oy }
}

/// True if no corner is rounded.
pub(crate) fn is_square(c: &Corners) -> bool {
    c.iter().all(|r| !(r[0] > 0.0 && r[1] > 0.0))
}

/// CSS radii in device px for a box `w` × `h` device px. A corner with an axis ≤ 0 (or not finite)
/// is square; then all radii shrink by the same factor until adjacent radii fit their side
/// (CSS Backgrounds 3 §5.5).
pub(crate) fn device_radii(r: &[[f32; 2]; 4], scale: f64, w: f64, h: f64) -> Corners {
    let mut c = [[0.0; 2]; 4];
    for (out, r) in c.iter_mut().zip(r) {
        let (rx, ry) = (r[0] as f64 * scale, r[1] as f64 * scale);
        if rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite() {
            *out = [rx, ry];
        }
    }
    let mut f: f64 = 1.0;
    for (sum, len) in [(c[0][0] + c[1][0], w), (c[3][0] + c[2][0], w), (c[0][1] + c[3][1], h), (c[1][1] + c[2][1], h)] {
        if sum > len {
            f = f.min(len / sum);
        }
    }
    if f < 1.0 {
        for r in &mut c {
            *r = [r[0] * f, r[1] * f];
        }
    }
    c
}

/// The radii of a rect inset by `d` (top, right, bottom, left): each axis shrinks by the inset of
/// its side, at least to 0.
pub(crate) fn inset_radii(c: &Corners, d: [i64; 4]) -> Corners {
    let [t, r, b, l] = d.map(|v| v as f64);
    let sides = [(l, t), (r, t), (r, b), (l, b)];
    std::array::from_fn(|i| [(c[i][0] - sides[i].0).max(0.0), (c[i][1] - sides[i].1).max(0.0)])
}

/// The half-plane a·x + b·y + c ≥ 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Half {
    a: f64,
    b: f64,
    c: f64,
}

impl Half {
    /// The side of the line through `p` and `q` that holds `inside`; None if p = q.
    pub fn through(p: Pt, q: Pt, inside: Pt) -> Option<Half> {
        let (a, b) = (p.1 - q.1, q.0 - p.0);
        if a == 0.0 && b == 0.0 {
            return None;
        }
        let h = Half { a, b, c: -(a * p.0 + b * p.1) };
        Some(if h.eval(inside) < 0.0 { Half { a: -a, b: -b, c: -h.c } } else { h })
    }

    fn eval(&self, p: Pt) -> f64 {
        self.a * p.0 + self.b * p.1 + self.c
    }
}

/// Sutherland–Hodgman: keeps the part of polygon `poly` in `h`; `tmp` is scratch space.
pub(crate) fn clip(poly: &mut Vec<Pt>, tmp: &mut Vec<Pt>, h: Half) {
    tmp.clear();
    let n = poly.len();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (dp, dq) = (h.eval(p), h.eval(q));
        if dp >= 0.0 {
            tmp.push(p);
        }
        if (dp >= 0.0) != (dq >= 0.0) {
            let t = dp / (dp - dq);
            tmp.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
        }
    }
    std::mem::swap(poly, tmp);
}

/// Appends a polygon approximating the circle at (cx, cy) with radius `r` (error about 0.0125 px
/// up to radius 10, at most 128 corners).
pub(crate) fn circle(poly: &mut Vec<Pt>, cx: f64, cy: f64, r: f64) {
    let n = (std::f64::consts::PI * (40.0 * r).sqrt()).ceil().clamp(12.0, 128.0) as usize;
    for i in 0..n {
        let t = i as f64 * std::f64::consts::TAU / n as f64;
        poly.push((cx + r * t.cos(), cy + r * t.sin()));
    }
}

/// The intersection of the lines p1–p2 and p3–p4; None if they are (nearly) parallel.
pub(crate) fn intersect(p1: Pt, p2: Pt, p3: Pt, p4: Pt) -> Option<Pt> {
    let d = (p1.0 - p2.0) * (p3.1 - p4.1) - (p1.1 - p2.1) * (p3.0 - p4.0);
    if d.abs() < 1e-9 {
        return None;
    }
    let (a, b) = (p1.0 * p2.1 - p1.1 * p2.0, p3.0 * p4.1 - p3.1 * p4.0);
    let p = ((a * (p3.0 - p4.0) - (p1.0 - p2.0) * b) / d, (a * (p3.1 - p4.1) - (p1.1 - p2.1) * b) / d);
    (p.0.is_finite() && p.1.is_finite()).then_some(p)
}

/// Fills the target pixels x0..x1 × y0..y1 (clipped to the target) without anti-aliasing.
pub(crate) fn fill_irect(pm: &mut PixmapMut<'_>, e: [i64; 4], c: Rgba) {
    let (w, h) = (pm.width() as i64, pm.height() as i64);
    let (x0, y0, x1, y1) = (e[0].max(0), e[1].max(0), e[2].min(w), e[3].min(h));
    if x1 <= x0 || y1 <= y0 || c.a == 0 {
        return;
    }
    let (w, x0, x1) = (w as usize * 4, x0 as usize * 4, x1 as usize * 4);
    let color = [c.r, c.g, c.b, 255];
    let (a, ia) = (c.a as u16, 255 - c.a as u16);
    let rows = &mut pm.data_mut()[y0 as usize * w..y1 as usize * w];
    if a == 255 {
        // The first row, and copies of it.
        let (first, others) = rows.split_at_mut(w);
        first[x0..x1].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&color));
        others.chunks_exact_mut(w).for_each(|row| row[x0..x1].copy_from_slice(&first[x0..x1]));
        return;
    }
    for row in rows.chunks_exact_mut(w) {
        for p in row[x0..x1].chunks_exact_mut(4) {
            // Like [`blend`], in 16 bits, which the compiler turns into vector code.
            for (p, s) in p.iter_mut().zip(color) {
                *p = div255(s as u16 * a + *p as u16 * ia + 127);
            }
        }
    }
}

/// `v / 255` for v up to 65 279.
fn div255(v: u16) -> u8 {
    ((v + 1 + (v >> 8)) >> 8) as u8
}

/// Closed contours as line segments. Coverage is the absolute winding sum, at most 1: a contour
/// added as a hole (reversed) inside another one cuts it out.
#[derive(Default)]
pub(crate) struct Shape {
    segs: Vec<(Pt, Pt)>,
    pts: Vec<Pt>,
}

impl Shape {
    pub fn clear(&mut self) {
        self.segs.clear();
    }

    fn edge(&mut self, p: Pt, q: Pt, hole: bool) {
        // Horizontal edges add no coverage.
        if p.1 != q.1 && p.0.is_finite() && p.1.is_finite() && q.0.is_finite() && q.1.is_finite() {
            self.segs.push(if hole { (q, p) } else { (p, q) });
        }
    }

    /// Adds the closed polygon `pts`.
    pub fn polygon(&mut self, pts: &[Pt]) {
        for (i, &p) in pts.iter().enumerate() {
            self.edge(p, pts[(i + 1) % pts.len()], false);
        }
    }

    /// Adds rect `r` with corner radii `c`, corners as cubics (κ) cut into lines; reversed if `hole`.
    pub fn rounded_rect(&mut self, r: DRect, c: &Corners, hole: bool) {
        let mut pts = std::mem::take(&mut self.pts);
        pts.clear();
        let k = 1.0 - KAPPA;
        let [tl, tr, br, bl] = *c;
        let (x0, y0, x1, y1) = (r.x0, r.y0, r.x1, r.y1);
        corner(&mut pts, tr, [(x1 - tr[0], y0), (x1 - tr[0] * k, y0), (x1, y0 + tr[1] * k), (x1, y0 + tr[1])]);
        corner(&mut pts, br, [(x1, y1 - br[1]), (x1, y1 - br[1] * k), (x1 - br[0] * k, y1), (x1 - br[0], y1)]);
        corner(&mut pts, bl, [(x0 + bl[0], y1), (x0 + bl[0] * k, y1), (x0, y1 - bl[1] * k), (x0, y1 - bl[1])]);
        corner(&mut pts, tl, [(x0, y0 + tl[1]), (x0, y0 + tl[1] * k), (x0 + tl[0] * k, y0), (x0 + tl[0], y0)]);
        for i in 0..pts.len() {
            self.edge(pts[i], pts[(i + 1) % pts.len()], hole);
        }
        self.pts = pts;
    }

    /// Adds the contours of glyph outline `cmds`, shifted by (dx, dy); every contour is closed. Curves
    /// become lines (error below about 0.05 px, at most 256 lines per curve). Coverage is the
    /// absolute winding sum, at most 1, which is what non-zero filling gives for the contours of
    /// a font.
    pub fn outline(&mut self, cmds: &[PathCmd], dx: f64, dy: f64) {
        let at = |x: f32, y: f32| (x as f64 + dx, y as f64 + dy);
        let (mut start, mut cur) = ((0.0, 0.0), (0.0, 0.0));
        let mut open = false;
        for cmd in cmds {
            match *cmd {
                PathCmd::Move(x, y) => {
                    if open {
                        self.edge(cur, start, false);
                    }
                    (start, cur, open) = (at(x, y), at(x, y), true);
                }
                PathCmd::Line(x, y) => {
                    let p = at(x, y);
                    self.edge(cur, p, false);
                    (cur, open) = (p, true);
                }
                PathCmd::Quad(cx, cy, x, y) => {
                    let (c, p) = (at(cx, cy), at(x, y));
                    let n = curve_lines(0.25 * second_difference(cur, c, p));
                    let mut last = cur;
                    for i in 1..=n {
                        let t = i as f64 / n as f64;
                        let u = 1.0 - t;
                        let q = (
                            u * u * cur.0 + 2.0 * u * t * c.0 + t * t * p.0,
                            u * u * cur.1 + 2.0 * u * t * c.1 + t * t * p.1,
                        );
                        self.edge(last, q, false);
                        last = q;
                    }
                    (cur, open) = (p, true);
                }
                PathCmd::Cubic(c1x, c1y, c2x, c2y, x, y) => {
                    let (c1, c2, p) = (at(c1x, c1y), at(c2x, c2y), at(x, y));
                    let d = second_difference(cur, c1, c2).max(second_difference(c1, c2, p));
                    let n = curve_lines(0.75 * d);
                    let mut last = cur;
                    for i in 1..=n {
                        let t = i as f64 / n as f64;
                        let u = 1.0 - t;
                        let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        let q = (
                            a * cur.0 + b * c1.0 + c * c2.0 + e * p.0,
                            a * cur.1 + b * c1.1 + c * c2.1 + e * p.1,
                        );
                        self.edge(last, q, false);
                        last = q;
                    }
                    (cur, open) = (p, true);
                }
                PathCmd::Close => {
                    if open {
                        self.edge(cur, start, false);
                    }
                    (cur, open) = (start, false);
                }
            }
        }
        if open {
            self.edge(cur, start, false);
        }
    }

    /// x0, y0, x1, y1 of all segments.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(p, q) in &self.segs {
            b = (b.0.min(p.0).min(q.0), b.1.min(p.1).min(q.1), b.2.max(p.0).max(q.0), b.3.max(p.1).max(q.1));
        }
        b
    }
}

/// |a − 2b + c|: how much a curve through a, b, c bends.
fn second_difference(a: Pt, b: Pt, c: Pt) -> f64 {
    ((a.0 - 2.0 * b.0 + c.0).powi(2) + (a.1 - 2.0 * b.1 + c.1).powi(2)).sqrt()
}

/// The number of lines for a curve that deviates `m`/n² px from n lines (not finite → 1).
fn curve_lines(m: f64) -> usize {
    let n = (m / FLATNESS).sqrt().ceil();
    if n.is_finite() { n.clamp(1.0, 256.0) as usize } else { 1 }
}

/// Appends a corner from p[0] to p[3]: one point if square, else the cubic in lines; the number
/// of lines only depends on the radius (error about 0.0125 px up to radius 650, at most 128 lines).
fn corner(pts: &mut Vec<Pt>, r: [f64; 2], p: [Pt; 4]) {
    pts.push(p[0]);
    if !(r[0] > 0.0 && r[1] > 0.0) {
        return;
    }
    let n = (5.0 * r[0].max(r[1]).sqrt()).ceil().clamp(1.0, 128.0) as usize;
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let f = |v: [f64; 4]| a * v[0] + b * v[1] + c * v[2] + d * v[3];
        pts.push((f([p[0].0, p[1].0, p[2].0, p[3].0]), f([p[0].1, p[1].1, p[2].1, p[3].1])));
    }
}

/// Polygons, shapes and coverage rows reused across items.
#[derive(Default)]
pub(crate) struct Scratch {
    /// The target row of y = 0 of the item being painted.
    pub oy: i64,
    pub poly: Vec<Pt>,
    pub tmp: Vec<Pt>,
    pub shape: Shape,
    /// What [`Scratch::fill_shape`] multiplies coverage with if asked to.
    pub clip: Shape,
    acc: Vec<f64>,
    clip_acc: Vec<f64>,
}

impl Scratch {
    /// Fills the item pixels x0..x1 × y0..y1 without anti-aliasing.
    pub fn irect(&self, pm: &mut PixmapMut<'_>, e: [i64; 4], c: Rgba) {
        fill_irect(pm, [e[0], e[1].saturating_add(self.oy), e[2], e[3].saturating_add(self.oy)], c);
    }

    /// Fills polygon `poly` (used up) with `c`; with `clipped` times the coverage of `clip`.
    pub fn fill_poly(&mut self, pm: &mut PixmapMut<'_>, c: Rgba, clipped: bool) {
        self.shape.clear();
        self.shape.polygon(&self.poly);
        self.poly.clear();
        self.fill_shape(pm, c, clipped);
    }

    /// Fills `shape` with `c` and exact area coverage; with `clipped` times the coverage of `clip`.
    pub fn fill_shape(&mut self, pm: &mut PixmapMut<'_>, c: Rgba, clipped: bool) {
        if c.a == 0 {
            return;
        }
        self.cover(pm, clipped, |p, _, _, cover| {
            let a = (c.a as f64 * cover).round() as u32;
            if a > 0 {
                blend(p, c, a);
            }
        });
    }

    /// Fills `shape` with exact area coverage like [`Scratch::fill_shape`]; the color of target pixel (x, y) is
    /// `shade(x, y)` (premultiplied), times the coverage (a mask), source-over.
    pub fn fill_shape_by(&mut self, pm: &mut PixmapMut<'_>, shade: &mut dyn FnMut(i64, i64) -> [u8; 4]) {
        self.cover(pm, false, |p, x, y, cover| {
            let s = shade(x as i64, y as i64);
            if s == [0; 4] {
                return;
            }
            let s = if cover >= 1.0 { s } else { s.map(|v| (v as f64 * cover).round() as u8) };
            over(p, s);
        });
    }

    /// Calls `put` with each target pixel `shape` covers, its x, y and coverage (at least 0.5/255, at most 1); with
    /// `clipped` times the coverage of `clip`.
    fn cover(&mut self, pm: &mut PixmapMut<'_>, clipped: bool, mut put: impl FnMut(&mut [u8], usize, usize, f64)) {
        if self.shape.segs.is_empty() || (clipped && self.clip.segs.is_empty()) {
            return;
        }
        let (w, h, oy) = (pm.width() as usize, pm.height() as f64, self.oy as f64);
        let wf = w as f64;
        let (mut lo, mut r0, mut hi, mut r1) = self.shape.bounds();
        if clipped {
            let b = self.clip.bounds();
            (lo, r0, hi, r1) = (lo.min(b.0), r0.max(b.1), hi.max(b.2), r1.min(b.3));
        }
        // Columns lo..hi hold every write: from one before the leftmost x (an interpolated x may fall
        // a hair below the minimum) or 0 to one past the rightmost x.
        let lo = (lo.floor() - 1.0).clamp(0.0, wf) as usize;
        let hi = (hi.ceil() + 2.0).clamp(0.0, wf + 2.0) as usize;
        let (r0, r1) = ((r0.floor() + oy).clamp(0.0, h) as usize, (r1.ceil() + oy).clamp(0.0, h) as usize);
        if lo >= hi || r0 >= r1 {
            return;
        }
        self.acc.resize(w + 2, 0.0);
        self.clip_acc.resize(w + 2, 0.0);
        let data = pm.data_mut();
        for y in r0..r1 {
            let row = y as f64 - oy;
            for &(p, q) in &self.shape.segs {
                accumulate(&mut self.acc, wf, p, q, row);
            }
            if clipped {
                for &(p, q) in &self.clip.segs {
                    accumulate(&mut self.clip_acc, wf, p, q, row);
                }
            }
            // Prefix sums give the coverage; reading clears the row for the next one.
            let (mut sum, mut clip_sum) = (0.0, 0.0);
            for x in lo..hi {
                sum += std::mem::take(&mut self.acc[x]);
                let mut cover = sum.abs().min(1.0);
                if clipped {
                    clip_sum += std::mem::take(&mut self.clip_acc[x]);
                    cover *= clip_sum.abs().min(1.0);
                }
                // Below half a step of 255 nothing changes (prefix sums leave such residues past edges).
                if x < w && cover >= 0.5 / 255.0 {
                    let i = (y * w + x) * 4;
                    put(&mut data[i..i + 4], x, y, cover);
                }
            }
        }
    }
}

/// Source-over of premultiplied `s` on premultiplied RGBA `p`: dst = s + dst·(255 − s alpha) / 255.
pub(crate) fn over(p: &mut [u8], s: [u8; 4]) {
    if s[3] == 255 {
        p.copy_from_slice(&s);
        return;
    }
    let ia = 255 - s[3] as u32;
    for k in 0..4 {
        p[k] = (s[k] as u32 + (p[k] as u32 * ia + 127) / 255).min(255) as u8;
    }
}

/// [`over`] for all pixels of a row, in 16 bits, which the compiler turns into vector code.
pub(crate) fn over_row(row: &mut [u8], from: &[u8]) {
    for (p, s) in row.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
        let ia = 255 - s[3] as u16;
        for k in 0..4 {
            p[k] = s[k].saturating_add(div255(p[k] as u16 * ia + 127));
        }
    }
}

/// Source-over of color `c` with alpha `a` (coverage included) on premultiplied RGBA `p`:
/// dst = (c·a + dst·(255 − a)) / 255.
pub(crate) fn blend(p: &mut [u8], c: Rgba, a: u32) {
    if a >= 255 {
        p.copy_from_slice(&[c.r, c.g, c.b, 255]);
        return;
    }
    let ia = 255 - a;
    let mix = |s: u32, d: u8| ((s * a + d as u32 * ia + 127) / 255) as u8;
    let (r, g, b, alpha) = (mix(c.r as u32, p[0]), mix(c.g as u32, p[1]), mix(c.b as u32, p[2]), mix(255, p[3]));
    p.copy_from_slice(&[r, g, b, alpha]);
}

/// Adds the signed area that segment p → q covers in row `row` (y from row to row + 1) to `acc`,
/// which is `w` + 2 long: the prefix sum of `acc` is then the winding coverage of each pixel.
/// x is computed from the segment's own equation for every row.
fn accumulate(acc: &mut [f64], w: f64, p: Pt, q: Pt, row: f64) {
    let (dir, a, b) = if p.1 < q.1 { (1.0, p, q) } else { (-1.0, q, p) };
    let (ya, yb) = (a.1.max(row), b.1.min(row + 1.0));
    // Written so that NaN returns, too.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(yb > ya) {
        return;
    }
    let k = (b.0 - a.0) / (b.1 - a.1);
    let xa = if ya == a.1 { a.0 } else { a.0 + (ya - a.1) * k };
    let xb = if yb == b.1 { b.0 } else { a.0 + (yb - a.1) * k };
    let d = (yb - ya) * dir;
    if xa.min(xb) >= 0.0 && xa.max(xb) <= w {
        line(acc, xa, xb, d);
        return;
    }
    // Split at x = 0 and x = w; each part's height is in proportion to its width. A part left of
    // the target covers everything right of it, a part right of the target nothing in it.
    let mut cuts = [0.0, 1.0, 1.0, 1.0];
    let mut n = 1;
    for x in [0.0, w] {
        let t = (x - xa) / (xb - xa);
        if t > 0.0 && t < 1.0 {
            cuts[n] = t;
            n += 1;
        }
    }
    if n == 3 && cuts[1] > cuts[2] {
        cuts.swap(1, 2);
    }
    for i in 0..n {
        let (t0, t1) = (cuts[i], cuts[i + 1]);
        let (u, v) = (xa + (xb - xa) * t0, xa + (xb - xa) * t1);
        let part = d * (t1 - t0);
        if u.max(v) <= 0.0 {
            acc[0] += part;
        } else if u.min(v) < w {
            line(acc, u.clamp(0.0, w), v.clamp(0.0, w), part);
        }
    }
}

/// Adds a line within one row from x = xa to xb (both in 0 ..= w) of signed height `d` to `acc`:
/// each pixel gets the area right of the line within it, the rest goes to the next pixel.
fn line(acc: &mut [f64], xa: f64, xb: f64, d: f64) {
    let (x0, x1) = (xa.min(xb), xa.max(xb));
    let x0f = x0.floor();
    let i0 = x0f as usize;
    let x1c = x1.ceil();
    let i1 = x1c as usize;
    if i1 <= i0 + 1 {
        let xm = 0.5 * (x0 + x1) - x0f;
        acc[i0] += d - d * xm;
        acc[i0 + 1] += d * xm;
        return;
    }
    let s = 1.0 / (x1 - x0);
    let f0 = x0 - x0f;
    let a0 = 0.5 * s * (1.0 - f0) * (1.0 - f0);
    let f1 = x1 - x1c + 1.0;
    let am = 0.5 * s * f1 * f1;
    acc[i0] += d * a0;
    if i1 == i0 + 2 {
        acc[i0 + 1] += d * (1.0 - a0 - am);
    } else {
        let a1 = s * (1.5 - f0);
        acc[i0 + 1] += d * (a1 - a0);
        for v in &mut acc[i0 + 2..i1 - 1] {
            *v += d * s;
        }
        let a2 = a1 + (i1 - i0 - 3) as f64 * s;
        acc[i1 - 1] += d * (1.0 - a2 - am);
    }
    acc[i1] += d * am;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Pixmap;

    #[test]
    fn a_row_is_mixed_like_its_pixels() {
        // Every alpha over every value, with colors from 0 to the alpha and beyond.
        for a in 0..=255u8 {
            let from: Vec<u8> = (0..256u32).flat_map(|i| [(i * a as u32 / 255) as u8, a, (i % 7) as u8, a]).collect();
            let mut row: Vec<u8> = (0..256u32).flat_map(|i| [i as u8, 255 - i as u8, (i * 31) as u8, 255]).collect();
            let mut expected = row.clone();
            for (p, s) in expected.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                over(p, [s[0], s[1], s[2], s[3]]);
            }
            over_row(&mut row, &from);
            assert!(row == expected, "alpha {a}");
        }
    }

    #[test]
    fn an_opaque_box_is_filled_to_its_edges() {
        let mut pm = Pixmap::new(9, 7).unwrap();
        fill_irect(&mut pm.as_mut(), [-3, 2, 5, 40], Rgba { r: 1, g: 2, b: 3, a: 255 });
        fill_irect(&mut pm.as_mut(), [7, -2, 8, 1], Rgba { r: 4, g: 5, b: 6, a: 255 });
        for (i, p) in pm.data().chunks_exact(4).enumerate() {
            let (x, y) = (i % 9, i / 9);
            let expected = if x < 5 && y >= 2 { [1, 2, 3, 255] } else if x == 7 && y == 0 { [4, 5, 6, 255] } else { [0; 4] };
            assert_eq!(p, expected, "{x}, {y}");
        }
    }

    /// A circle of radius 10 from four cubics and one from eight quads fills about π·100 px.
    #[test]
    fn curved_outlines_fill_their_area() {
        let k = 10.0 * KAPPA as f32;
        let cubic = [
            PathCmd::Move(30.0, 20.0),
            PathCmd::Cubic(30.0, 20.0 + k, 20.0 + k, 30.0, 20.0, 30.0),
            PathCmd::Cubic(20.0 - k, 30.0, 10.0, 20.0 + k, 10.0, 20.0),
            PathCmd::Cubic(10.0, 20.0 - k, 20.0 - k, 10.0, 20.0, 10.0),
            PathCmd::Cubic(20.0 + k, 10.0, 30.0, 20.0 - k, 30.0, 20.0),
            PathCmd::Close,
        ];
        let mut quads = vec![PathCmd::Move(30.0, 20.0)];
        for i in 1..=8 {
            let (a, b) = ((i as f32 - 0.5) * std::f32::consts::FRAC_PI_4, i as f32 * std::f32::consts::FRAC_PI_4);
            let r = 10.0 / (std::f32::consts::FRAC_PI_8).cos();
            let (cx, cy) = (20.0 + r * a.cos(), 20.0 + r * a.sin());
            quads.push(PathCmd::Quad(cx, cy, 20.0 + 10.0 * b.cos(), 20.0 + 10.0 * b.sin()));
        }
        for cmds in [&cubic[..], &quads[..]] {
            let mut sc = Scratch::default();
            sc.shape.outline(cmds, 0.0, 0.0);
            let mut pm = Pixmap::new(40, 40).unwrap();
            sc.fill_shape(&mut pm.as_mut(), Rgba { r: 0, g: 0, b: 0, a: 255 }, false);
            let area: f64 = pm.data().chunks_exact(4).map(|p| p[3] as f64 / 255.0).sum();
            assert!((area - 314.16).abs() < 3.0, "{area}");
        }
    }

    /// An opaque constant shade gives the pixels of `fill_shape`, and `shade` sees target coordinates.
    #[test]
    fn fill_shape_by_masks_like_fill_shape() {
        let c = Rgba { r: 200, g: 40, b: 0, a: 255 };
        let mut pms = [Pixmap::new(30, 30).unwrap(), Pixmap::new(30, 30).unwrap()];
        let mut seen = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for (k, pm) in pms.iter_mut().enumerate() {
            let mut sc = Scratch { oy: 3, ..Scratch::default() };
            sc.shape.rounded_rect(DRect { x0: 2.0, y0: 0.0, x1: 25.5, y1: 20.0 }, &[[7.0, 5.0]; 4], false);
            if k == 0 {
                sc.fill_shape(&mut pm.as_mut(), c, false);
            } else {
                sc.fill_shape_by(&mut pm.as_mut(), &mut |x, y| {
                    seen = (seen.0.min(x), seen.1.min(y), seen.2.max(x), seen.3.max(y));
                    [c.r, c.g, c.b, c.a]
                });
            }
        }
        assert_eq!(seen, (2, 3, 25, 22));
        let diff = pms[0].data().iter().zip(pms[1].data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(diff <= 1, "{diff}");
    }

    #[test]
    fn filled_boxes_blend_like_single_pixels() {
        assert!((0..=65_279u16).all(|v| div255(v) as u16 == v / 255));
        for a in [1u8, 60, 127, 200, 254, 255] {
            let c = Rgba { r: 3, g: 128, b: 255, a };
            let mut pm = Pixmap::new(16, 17).unwrap();
            for (i, v) in pm.data_mut().iter_mut().enumerate() {
                *v = if i % 4 == 3 { 255 } else { (i / 4) as u8 };
            }
            let before = pm.clone();
            fill_irect(&mut pm.as_mut(), [2, -5, 90, 16], c);
            for (i, (p, old)) in pm.data().chunks_exact(4).zip(before.data().chunks_exact(4)).enumerate() {
                let mut expected = old.to_vec();
                if i % 16 >= 2 && i / 16 < 16 {
                    blend(&mut expected, c, a as u32);
                }
                assert_eq!(p, expected, "alpha {a} pixel {i}");
            }
        }
    }

    #[test]
    fn degenerate_outlines_do_not_blow_up() {
        let mut shape = Shape::default();
        let cmds = [
            PathCmd::Cubic(1e30, 0.0, 0.0, 1e30, 5.0, 5.0),
            PathCmd::Quad(f32::MAX, f32::MAX, 0.0, 0.0),
            PathCmd::Move(1.0, 1.0),
            PathCmd::Close,
            PathCmd::Close,
        ];
        shape.outline(&cmds, 1e300, -1e300);
        assert!(shape.segs.len() < 1000);
    }
}

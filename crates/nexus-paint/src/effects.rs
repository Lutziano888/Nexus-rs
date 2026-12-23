//! The effects of a group: `filter` functions, `clip-path` masks and `mix-blend-mode` on premultiplied RGBA8 pixels.

use nexus_css::{BlendMode, Color, FilterOpC, Rgba};

use crate::list::Clip;

fn unpremul(p: &[u8]) -> [f32; 4] {
    let a = p[3] as f32 / 255.0;
    if a <= 0.0 {
        return [0.0; 4];
    }
    [p[0] as f32 / 255.0 / a, p[1] as f32 / 255.0 / a, p[2] as f32 / 255.0 / a, a]
}

fn store(p: &mut [u8], c: [f32; 4]) {
    let a = c[3].clamp(0.0, 1.0);
    for k in 0..3 {
        p[k] = (c[k].clamp(0.0, 1.0) * a * 255.0 + 0.5) as u8;
    }
    p[3] = (a * 255.0 + 0.5) as u8;
}

/// One color function on an unpremultiplied pixel; `None` for the functions that are not per pixel.
fn color_fn(op: &FilterOpC, c: [f32; 4]) -> Option<[f32; 4]> {
    let [r, g, b, a] = c;
    let mix = |m: [f32; 9]| [m[0] * r + m[1] * g + m[2] * b, m[3] * r + m[4] * g + m[5] * b, m[6] * r + m[7] * g + m[8] * b, a];
    Some(match *op {
        FilterOpC::Brightness(v) => [r * v.0, g * v.0, b * v.0, a],
        FilterOpC::Contrast(v) => [(r - 0.5) * v.0 + 0.5, (g - 0.5) * v.0 + 0.5, (b - 0.5) * v.0 + 0.5, a],
        FilterOpC::Invert(v) => {
            let v = v.0.clamp(0.0, 1.0);
            [r * (1.0 - v) + (1.0 - r) * v, g * (1.0 - v) + (1.0 - g) * v, b * (1.0 - v) + (1.0 - b) * v, a]
        }
        FilterOpC::Opacity(v) => [r, g, b, a * v.0.clamp(0.0, 1.0)],
        FilterOpC::Grayscale(v) => {
            let k = 1.0 - v.0.clamp(0.0, 1.0);
            mix([
                0.2126 + 0.7874 * k, 0.7152 - 0.7152 * k, 0.0722 - 0.0722 * k,
                0.2126 - 0.2126 * k, 0.7152 + 0.2848 * k, 0.0722 - 0.0722 * k,
                0.2126 - 0.2126 * k, 0.7152 - 0.7152 * k, 0.0722 + 0.9278 * k,
            ])
        }
        FilterOpC::Sepia(v) => {
            let k = 1.0 - v.0.clamp(0.0, 1.0);
            mix([
                0.393 + 0.607 * k, 0.769 - 0.769 * k, 0.189 - 0.189 * k,
                0.349 - 0.349 * k, 0.686 + 0.314 * k, 0.168 - 0.168 * k,
                0.272 - 0.272 * k, 0.534 - 0.534 * k, 0.131 + 0.869 * k,
            ])
        }
        FilterOpC::Saturate(v) => {
            let s = v.0;
            mix([
                0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s,
                0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s,
                0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s,
            ])
        }
        FilterOpC::HueRotate(deg) => {
            let (s, c) = deg.0.to_radians().sin_cos();
            mix([
                0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928,
                0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283,
                0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072,
            ])
        }
        FilterOpC::Blur(_) | FilterOpC::DropShadow { .. } => return None,
    })
}

/// Box sizes whose three passes approximate a Gaussian of standard deviation `sigma` (px).
fn box_sizes(sigma: f32) -> [usize; 3] {
    let w = ((12.0 * sigma * sigma / 3.0 + 1.0).sqrt()).floor();
    let wl = if (w as i64) % 2 == 0 { w - 1.0 } else { w }.max(1.0);
    let wu = wl + 2.0;
    let m = ((12.0 * sigma * sigma - 3.0 * wl * wl - 4.0 * 3.0 * wl - 3.0 * 3.0) / (-4.0 * wl - 4.0)).round();
    let mut out = [0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = if (i as f32) < m { wl } else { wu } as usize;
    }
    out
}

/// One vertical box blur of radius `r` of `h` rows of `stride` bytes (outside is 0): every byte becomes the mean of the
/// `2 * r + 1` bytes above and below it, rounded. A whole row at a time, which the compiler turns into vector code.
fn box_v(src: &[u8], dst: &mut [u8], stride: usize, h: usize, r: usize, acc: &mut Vec<i32>) {
    // Adding 2^23 leaves the rounded value in the low bits. The divisor is odd, so no mean lies halfway between two
    // values, and up to a radius of 1000 the nearest one is further from halfway than `f32` is inexact.
    const ROUND: f32 = 8_388_608.0;
    let inv = 1.0 / (2 * r + 1) as f32;
    let row = |y: usize| &src[y * stride..(y + 1) * stride];
    acc.clear();
    acc.resize(stride, 0);
    for y in 0..=r.min(h.saturating_sub(1)) {
        for (a, v) in acc.iter_mut().zip(row(y)) {
            *a += *v as i32;
        }
    }
    for y in 0..h {
        for (o, a) in dst[y * stride..(y + 1) * stride].iter_mut().zip(acc.iter()) {
            *o = (*a as f32 * inv + ROUND).to_bits() as u8;
        }
        if y + r + 1 < h {
            for (a, v) in acc.iter_mut().zip(row(y + r + 1)) {
                *a += *v as i32;
            }
        }
        if y >= r {
            for (a, v) in acc.iter_mut().zip(row(y - r)) {
                *a -= *v as i32;
            }
        }
    }
}

fn transpose(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    // In blocks: walking down a column of a large picture misses the cache at every pixel.
    const BLOCK: usize = 16;
    for y0 in (0..h).step_by(BLOCK) {
        for x0 in (0..w).step_by(BLOCK) {
            for y in y0..(y0 + BLOCK).min(h) {
                for x in x0..(x0 + BLOCK).min(w) {
                    let (a, b) = ((y * w + x) * 4, (x * h + y) * 4);
                    dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
                }
            }
        }
    }
}

/// Blurs premultiplied RGBA8 `data` (`w` × `h`) with a Gaussian of standard deviation `sigma` device px: three box
/// blurs along x, then three along y.
pub(crate) fn blur(data: &mut [u8], w: usize, h: usize, sigma: f32) {
    if !(sigma.is_finite() && sigma > 0.05) || w == 0 || h == 0 || data.len() != w * h * 4 {
        return;
    }
    let sizes = box_sizes(sigma.min(500.0));
    let mut tmp = vec![0u8; data.len()];
    let mut acc = Vec::new();
    // Three passes take the picture from one buffer to the other.
    let mut three = |from: &mut [u8], to: &mut [u8], w: usize, h: usize| {
        box_v(from, to, w * 4, h, (sizes[0] - 1) / 2, &mut acc);
        box_v(to, from, w * 4, h, (sizes[1] - 1) / 2, &mut acc);
        box_v(from, to, w * 4, h, (sizes[2] - 1) / 2, &mut acc);
    };
    // Along x: the picture lies on its side.
    transpose(data, &mut tmp, w, h);
    three(&mut tmp, data, h, w);
    transpose(data, &mut tmp, h, w);
    three(&mut tmp, data, w, h);
}

/// Like [`box_v`], but beyond its first and last row the picture goes on mirrored. The result does so as well, so no
/// rows around the picture are needed.
fn box_mirrored(src: &[u8], dst: &mut [u8], stride: usize, h: usize, r: usize, acc: &mut Vec<i32>) {
    const ROUND: f32 = 8_388_608.0;
    let inv = 1.0 / (2 * r + 1) as f32;
    let row = |y: i64| {
        let at = y.rem_euclid(2 * h as i64) as usize;
        let at = if at < h { at } else { 2 * h - 1 - at };
        &src[at * stride..(at + 1) * stride]
    };
    let r = r as i64;
    acc.clear();
    acc.resize(stride, 0);
    for y in -r..=r {
        for (a, v) in acc.iter_mut().zip(row(y)) {
            *a += *v as i32;
        }
    }
    for (y, out) in dst.chunks_exact_mut(stride).enumerate() {
        for (o, a) in out.iter_mut().zip(acc.iter()) {
            *o = (*a as f32 * inv + ROUND).to_bits() as u8;
        }
        let y = y as i64;
        for ((a, add), sub) in acc.iter_mut().zip(row(y + r + 1)).zip(row(y - r)) {
            *a += *add as i32 - *sub as i32;
        }
    }
}

/// Like [`blur`], but beyond its edges the picture goes on mirrored instead of being transparent.
pub(crate) fn blur_mirrored(data: &mut [u8], w: usize, h: usize, sigma: f32) {
    blur_mirrored_by(data, w, h, sigma, sigma);
}

/// [`blur_mirrored`] with a standard deviation of its own for each direction.
fn blur_mirrored_by(data: &mut [u8], w: usize, h: usize, sigma_x: f32, sigma_y: f32) {
    let some = |sigma: f32| sigma.is_finite() && sigma > 0.05;
    if !(some(sigma_x) && some(sigma_y)) || w == 0 || h == 0 || data.len() != w * h * 4 {
        return;
    }
    let mut tmp = vec![0u8; data.len()];
    let mut acc = Vec::new();
    let mut three = |from: &mut [u8], to: &mut [u8], w: usize, h: usize, sigma: f32| {
        let [a, b, c] = box_sizes(sigma.min(500.0)).map(|d| (d - 1) / 2);
        box_mirrored(from, to, w * 4, h, a, &mut acc);
        box_mirrored(to, from, w * 4, h, b, &mut acc);
        box_mirrored(from, to, w * 4, h, c, &mut acc);
    };
    transpose(data, &mut tmp, w, h);
    three(&mut tmp, data, h, w, sigma_x);
    transpose(data, &mut tmp, h, w);
    three(&mut tmp, data, w, h, sigma_y);
}

/// From this standard deviation (px) on a blur is worked out on a smaller picture; there it still has at least half of it.
const WIDE: f32 = 24.0;

/// Nearly [`blur_mirrored`], at a small part of the cost for a wide blur: nothing finer than the blur is left in its
/// result, so a picture made smaller, blurred and made larger again is the same to a level or two of 255.
fn blur_wide(data: &mut [u8], w: usize, h: usize, sigma: f32) {
    let by = (sigma / (WIDE / 2.0)).floor().min(16.0);
    if !sigma.is_finite() || sigma < WIDE || w == 0 || h == 0 || data.len() != w * h * 4 {
        return blur_mirrored(data, w, h, sigma);
    }
    let less = |n: usize| ((n as f32 / by).round() as usize).max(1);
    let (sw, sh) = (less(w), less(h));
    let (fx, fy) = (w as f32 / sw as f32, h as f32 / sh as f32);
    // The pixels that the pixel `i` of the small picture stands for, `by` each: from the first to before the last, and how
    // much of those two counts.
    let part = |i: usize, by: f32, n: usize| {
        let (from, to) = (i as f32 * by, ((i + 1) as f32 * by).min(n as f32));
        let (first, end) = (from as usize, (to.ceil() as usize).min(n));
        (first, end, 1.0 - (from - first as f32), 1.0 - (end as f32 - to))
    };
    let columns: Vec<_> = (0..sw).map(|x| part(x, fx, w)).collect();
    let mut small = vec![0u8; sw * sh * 4];
    let mut sums = vec![0f32; w * 4];
    let mean = 1.0 / (fx * fy);
    for (y, out) in small.chunks_exact_mut(sw * 4).enumerate() {
        let (y0, y1, head, tail) = part(y, fy, h);
        sums.fill(0.0);
        for (i, line) in data[y0 * w * 4..y1 * w * 4].chunks_exact(w * 4).enumerate() {
            let much = if i == 0 { head } else if y0 + i + 1 == y1 { tail } else { 1.0 };
            for (s, v) in sums.iter_mut().zip(line) {
                *s += *v as f32 * much;
            }
        }
        for (o, &(x0, x1, head, tail)) in out.chunks_exact_mut(4).zip(&columns) {
            let mut sum = [0f32; 4];
            for (i, p) in sums[x0 * 4..x1 * 4].chunks_exact(4).enumerate() {
                let much = if i == 0 { head } else if x0 + i + 1 == x1 { tail } else { 1.0 };
                sum = [sum[0] + p[0] * much, sum[1] + p[1] * much, sum[2] + p[2] * much, sum[3] + p[3] * much];
            }
            for (o, s) in o.iter_mut().zip(sum) {
                *o = (s * mean + 0.5) as u8;
            }
        }
    }
    blur_mirrored_by(&mut small, sw, sh, sigma / fx, sigma / fy);
    // Each pixel lies between two of the small picture, along x and along y: their numbers and how far it is.
    let between = |n: usize, sn: usize| {
        (0..n).map(move |i| {
            let at = ((i as f32 + 0.5) * sn as f32 / n as f32 - 0.5).clamp(0.0, (sn - 1) as f32);
            let first = at as usize;
            (first, (first + 1).min(sn - 1), at - first as f32)
        })
    };
    // A row of the small picture as wide as the picture.
    let across: Vec<_> = between(w, sw).collect();
    let stretch = |y: usize, out: &mut Vec<f32>| {
        let line = &small[y * sw * 4..][..sw * 4];
        out.clear();
        out.extend(across.iter().flat_map(|&(x0, x1, right)| {
            let (l, r): ([u8; 4], [u8; 4]) = (std::array::from_fn(|c| line[x0 * 4 + c]), std::array::from_fn(|c| line[x1 * 4 + c]));
            std::array::from_fn::<f32, 4, _>(|c| l[c] as f32 + (r[c] as f32 - l[c] as f32) * right)
        }));
    };
    // The two rows around the one to fill; whole rows at a time, which the compiler turns into vector code.
    let (mut above, mut below) = (Vec::with_capacity(w * 4), Vec::with_capacity(w * 4));
    let mut have = None;
    // As in `box_v`: the rounded value is in the low bits.
    const ROUND: f32 = 8_388_608.0;
    for (line, (y0, y1, down)) in data.chunks_exact_mut(w * 4).zip(between(h, sh)) {
        if have != Some((y0, y1)) {
            if have.is_some_and(|(_, last)| last == y0) {
                std::mem::swap(&mut above, &mut below);
            } else {
                stretch(y0, &mut above);
            }
            stretch(y1, &mut below);
            have = Some((y0, y1));
        }
        for ((p, a), b) in line.iter_mut().zip(&above).zip(&below) {
            *p = (a + (b - a) * down + ROUND).to_bits() as u8;
        }
    }
}

/// Applies the `backdrop-filter` operations `ops` like [`apply_filters`]; the picture goes on mirrored at its edges.
pub(crate) fn apply_backdrop(data: &mut [u8], w: usize, h: usize, ops: &[FilterOpC], scale: f32) {
    for op in ops {
        match op {
            FilterOpC::Blur(s) => blur_wide(data, w, h, s.0 * scale),
            // Every other one looks at one pixel at a time, or (a shadow) falls on what is opaque anyway.
            _ => apply_filters(data, w, h, std::slice::from_ref(op), scale),
        }
    }
}

/// Applies `ops` in order to the premultiplied RGBA8 pixels `data` (`w` × `h`); lengths are scaled by `scale`
/// (device px per CSS px).
pub(crate) fn apply_filters(data: &mut [u8], w: usize, h: usize, ops: &[FilterOpC], scale: f32) {
    for op in ops {
        match *op {
            FilterOpC::Blur(s) => blur(data, w, h, s.0 * scale),
            FilterOpC::DropShadow { dx, dy, blur: b, color } => {
                let c = match color {
                    Color::Rgba(c) => c,
                    _ => Rgba { r: 0, g: 0, b: 0, a: 255 },
                };
                let (ox, oy) = ((dx.0 * scale).round() as i64, (dy.0 * scale).round() as i64);
                let mut shadow = vec![0u8; data.len()];
                for y in 0..h as i64 {
                    for x in 0..w as i64 {
                        let (sx, sy) = (x - ox, y - oy);
                        if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                            continue;
                        }
                        let a = data[(sy as usize * w + sx as usize) * 4 + 3] as f32 / 255.0 * (c.a as f32 / 255.0);
                        let k = (y as usize * w + x as usize) * 4;
                        store(&mut shadow[k..k + 4], [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, a]);
                    }
                }
                blur(&mut shadow, w, h, b.0 * scale);
                // The element over its shadow.
                for k in (0..data.len()).step_by(4) {
                    let inv = 1.0 - data[k + 3] as f32 / 255.0;
                    for c in 0..4 {
                        data[k + c] = (data[k + c] as f32 + shadow[k + c] as f32 * inv + 0.5).min(255.0) as u8;
                    }
                }
            }
            _ => {
                for p in data.chunks_exact_mut(4).filter(|p| p[3] != 0) {
                    if let Some(c) = color_fn(op, unpremul(p)) {
                        store(p, c);
                    }
                }
            }
        }
    }
}

fn in_clip(clip: &Clip, x: f32, y: f32) -> bool {
    match clip {
        Clip::Inset { rect, radius } => {
            if x < rect.x || y < rect.y || x > rect.x + rect.width || y > rect.y + rect.height {
                return false;
            }
            let r = radius.max(0.0).min(rect.width / 2.0).min(rect.height / 2.0);
            if r <= 0.0 {
                return true;
            }
            let (cx, cy) = (x.clamp(rect.x + r, rect.x + rect.width - r), y.clamp(rect.y + r, rect.y + rect.height - r));
            (x - cx).powi(2) + (y - cy).powi(2) <= r * r
        }
        Clip::Ellipse { cx, cy, rx, ry } => {
            if *rx <= 0.0 || *ry <= 0.0 {
                return false;
            }
            ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0
        }
        Clip::Polygon(p) => {
            let mut inside = false;
            let n = p.len();
            for i in 0..n {
                let (a, b) = (p[i], p[(i + 1) % n]);
                if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
                    inside = !inside;
                }
            }
            inside
        }
    }
}

/// Keeps of the pixels `data` (`w` × `h`; pixel (0, 0) is device (`x0`, `y0`)) only what lies inside `clip`
/// (document px; `scale` device px per px), smoothed by sampling 2 × 2 points per pixel.
pub(crate) fn clip_to(data: &mut [u8], w: usize, h: usize, clip: &Clip, scale: f32, x0: f32, y0: f32) {
    if data.len() != w * h * 4 || !(scale > 0.0) {
        return;
    }
    for y in 0..h {
        for x in 0..w {
            let k = (y * w + x) * 4;
            if data[k + 3] == 0 {
                continue;
            }
            let mut hits = 0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                if in_clip(clip, (x0 + x as f32 + sx) / scale, (y0 + y as f32 + sy) / scale) {
                    hits += 1;
                }
            }
            match hits {
                4 => {}
                0 => data[k..k + 4].fill(0),
                n => {
                    for c in 0..4 {
                        data[k + c] = (data[k + c] as u32 * n / 4) as u8;
                    }
                }
            }
        }
    }
}

fn channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    let hard = |cb: f32, cs: f32| if cs <= 0.5 { cb * 2.0 * cs } else { cb + (2.0 * cs - 1.0) - cb * (2.0 * cs - 1.0) };
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => hard(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb <= 0.0 { 0.0 } else if cs >= 1.0 { 1.0 } else { (cb / (1.0 - cs)).min(1.0) }
        }
        BlendMode::ColorBurn => {
            if cb >= 1.0 { 1.0 } else if cs <= 0.0 { 0.0 } else { 1.0 - ((1.0 - cb) / cs).min(1.0) }
        }
        BlendMode::HardLight => hard(cb, cs),
        BlendMode::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 { ((16.0 * cb - 12.0) * cb + 4.0) * cb } else { cb.sqrt() };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
    }
}

/// Puts the premultiplied source pixel `src` (0 ..= 255 per channel, already times the group's opacity) on the
/// premultiplied backdrop pixel `dst` with `mode` (W3C Compositing and Blending, source-over with a blend).
pub(crate) fn composite(mode: BlendMode, src: [f32; 4], dst: &mut [u8]) {
    let a_s = src[3] / 255.0;
    if a_s <= 0.0 {
        return;
    }
    if mode == BlendMode::Normal {
        let inv = 1.0 - a_s;
        for c in 0..4 {
            dst[c] = (src[c] + dst[c] as f32 * inv + 0.5).clamp(0.0, 255.0) as u8;
        }
        return;
    }
    let b = unpremul(dst);
    let a_b = b[3];
    let cs = [src[0] / 255.0 / a_s, src[1] / 255.0 / a_s, src[2] / 255.0 / a_s];
    let a_r = a_s + a_b * (1.0 - a_s);
    let mut out = [0.0; 4];
    for c in 0..3 {
        let mixed = (1.0 - a_b) * cs[c] + a_b * channel(mode, b[c], cs[c]);
        // Premultiplied result: αs·mixed + (1 − αs)·αb·Cb.
        out[c] = a_s * mixed + (1.0 - a_s) * a_b * b[c];
    }
    out[3] = a_r;
    for c in 0..4 {
        dst[c] = (out[c] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box blur along x written down plainly, in whole numbers.
    fn plain_h(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
        let div = (2 * r + 1) as u32;
        let mut out = vec![0; src.len()];
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let sum: u32 = (x.saturating_sub(r)..(x + r + 1).min(w)).map(|i| src[(y * w + i) * 4 + c] as u32).sum();
                    out[(y * w + x) * 4 + c] = ((sum + div / 2) / div) as u8;
                }
            }
        }
        out
    }

    fn plain_turn(src: &[u8], w: usize, h: usize) -> Vec<u8> {
        (0..w * h * 4).map(|i| src[((i / 4 % h) * w + i / 4 / h) * 4 + i % 4]).collect()
    }

    /// The mirrored picture built around it and blurred as a whole: the slow way to the same pixels.
    #[test]
    fn a_mirrored_blur_is_that_of_the_picture_mirrored_around_itself() {
        let mut seed = 7u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n
        };
        for sigma in [0.3, 0.7, 1.0, 1.5, 2.0, 4.0, 9.0, 13.3, 48.0] {
            for _ in 0..6 {
                let (w, h) = (1 + next(70), 1 + next(60));
                let data: Vec<u8> = (0..w * h * 4).map(|_| next(256) as u8).collect();
                let pad = (3.0 * sigma as f64).ceil() as usize;
                let (ew, eh) = (w + 2 * pad, h + 2 * pad);
                let at = |v: usize, n: usize| {
                    let k = (v as i64 - pad as i64).rem_euclid(2 * n as i64) as usize;
                    if k < n { k } else { 2 * n - 1 - k }
                };
                let mut around: Vec<u8> = (0..eh).flat_map(|y| (0..ew).map(move |x| (at(x, w), at(y, h)))).flat_map(|(x, y)| data[(y * w + x) * 4..][..4].to_vec()).collect();
                blur(&mut around, ew, eh, sigma);
                let expected: Vec<u8> = (0..h).flat_map(|y| around[((y + pad) * ew + pad) * 4..][..w * 4].to_vec()).collect();
                let mut got = data.clone();
                blur_mirrored(&mut got, w, h, sigma);
                assert!(got == expected, "{w} x {h}, sigma {sigma}");
            }
        }
    }

    /// The header of a page: pictures and text go by behind it, small and large, with hard edges.
    #[test]
    fn a_wide_blur_looks_like_the_exact_one() {
        let mut seed = 3u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n
        };
        for (w, h, sigma) in [(1920usize, 56usize, 48.0f32), (700, 56, 48.0), (311, 97, 12.0), (333, 41, 20.0), (640, 300, 30.0), (90, 7, 60.0), (5, 3, 48.0), (1, 1, 48.0), (400, 200, 150.0)] {
            let mut data = vec![255u8; w * h * 4];
            for _ in 0..40 {
                let (x0, y0, bw, bh) = (next(w), next(h), 1 + next(w), 1 + next(h));
                let color = [next(256) as u8, next(256) as u8, next(256) as u8, 255];
                for y in y0..(y0 + bh).min(h) {
                    for x in x0..(x0 + bw).min(w) {
                        data[(y * w + x) * 4..][..4].copy_from_slice(&color);
                    }
                }
            }
            let (mut exact, mut wide) = (data.clone(), data);
            blur_mirrored(&mut exact, w, h, sigma);
            blur_wide(&mut wide, w, h, sigma);
            let off = exact.iter().zip(&wide).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            let mean = exact.iter().zip(&wide).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / exact.len() as f64;
            println!("{w} x {h}, sigma {sigma}: at most {off}, {mean:.2} on average");
            assert!(off <= 3, "{w} x {h}, sigma {sigma}: {off} of 255");
        }
        // One color stays that color, see-through or not.
        for color in [[255, 255, 255, 255], [15, 15, 15, 255], [40, 0, 7, 90]] {
            let mut data = color.repeat(300 * 56);
            blur_wide(&mut data, 300, 56, 48.0);
            assert!(data.chunks_exact(4).all(|p| p == color));
        }
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_blur_takes() {
        let data: Vec<u8> = (0..1920 * 56 * 4).map(|i| (i * 7919 % 251) as u8).collect();
        for (name, f) in [("exact", blur_mirrored as fn(&mut [u8], usize, usize, f32)), ("wide", blur_wide)] {
            let mut times: Vec<f64> = (0..200)
                .map(|_| {
                    let mut d = data.clone();
                    let t = std::time::Instant::now();
                    f(&mut d, 1920, 56, 48.0);
                    std::hint::black_box(&d);
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{name}: {:.2} ms", times[100]);
        }
    }

    #[test]
    fn blur_gives_the_pixels_of_the_plain_one() {
        let mut seed = 7u32;
        for (w, h, sigma) in [(1usize, 1usize, 3.0f32), (40, 23, 0.6), (37, 61, 2.0), (90, 17, 24.0), (3, 200, 9.5), (260, 5, 333.0)] {
            let picture: Vec<u8> = (0..w * h * 4)
                .map(|i| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    // Runs of full white too: the largest sums.
                    if i / 4 % w > w / 2 { 255 } else { (seed >> 16) as u8 }
                })
                .collect();
            let sizes = box_sizes(sigma);
            let along = |p: Vec<u8>, w: usize, h: usize| sizes.iter().fold(p, |p, s| plain_h(&p, w, h, (s - 1) / 2));
            let turned = plain_turn(&along(picture.clone(), w, h), w, h);
            let expected = plain_turn(&along(turned, h, w), h, w);
            let mut got = picture;
            blur(&mut got, w, h, sigma);
            assert!(got == expected, "{w}x{h} sigma {sigma}");
        }
    }

    #[test]
    fn every_mean_is_rounded_like_whole_numbers() {
        for r in [1usize, 2, 7, 71, 143, 333, 500, 501] {
            let div = 2 * r as i32 + 1;
            let inv = 1.0 / div as f32;
            for sum in 0..=255 * div {
                assert_eq!((sum as f32 * inv + 8_388_608.0).to_bits() as u8 as i32, (sum + div / 2) / div, "{sum} / {div}");
            }
        }
    }
}

//! YUV 4:2:0 to RGBA.

use std::sync::Arc;

use crate::Frame;

/// Converts planar I420 (`y`: `w`×`h`, `u` and `v`: `(w+1)/2`×`(h+1)/2`, tightly packed) to an opaque RGBA frame.
/// Limited range; BT.709 for pictures from 720 lines up, else BT.601.
pub(crate) fn i420_to_frame(w: usize, h: usize, y: &[u8], u: &[u8], v: &[u8]) -> Option<Frame> {
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    if w == 0 || h == 0 || y.len() < w * h || u.len() < cw * ch || v.len() < cw * ch {
        return None;
    }
    // Fixed point (16 bits): R = 1.164 (Y - 16) + rv V', G = ... , B = ...
    let k = if h >= 720 { [117_489, 13_975, 34_925, 138_438] } else { [104_597, 25_675, 53_279, 132_201] };
    // Zeroed where it stays (collected straight into the shared allocation, not copied there afterwards).
    let mut rgba: Arc<[u8]> = std::iter::repeat_n(0, w * h * 4).collect();
    let out = Arc::get_mut(&mut rgba)?;
    #[cfg(target_arch = "x86_64")]
    let wide = std::arch::is_x86_feature_detected!("avx2");
    let rows = |first: usize, chunk: &mut [u8]| {
        for (r, line) in chunk.chunks_exact_mut(w * 4).enumerate() {
            let row = first + r;
            let yr = &y[row * w..row * w + w];
            let ur = &u[(row / 2) * cw..(row / 2) * cw + cw];
            let vr = &v[(row / 2) * cw..(row / 2) * cw + cw];
            #[cfg(target_arch = "x86_64")]
            if wide {
                // SAFETY: the processor has AVX2 (checked above).
                unsafe { line_avx2(line, yr, ur, vr, k) };
                continue;
            }
            convert_line(line, yr, ur, vr, k);
        }
    };
    // Big pictures are split over a few threads (a 1080p picture is 2 million pixels).
    let threads = if w * h >= 640 * 360 { std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4) } else { 1 };
    if threads <= 1 {
        rows(0, out);
    } else {
        let per = h.div_ceil(threads);
        std::thread::scope(|s| {
            for (i, chunk) in out.chunks_mut(per * w * 4).enumerate() {
                let rows = &rows;
                s.spawn(move || rows(i * per, chunk));
            }
        });
    }
    Some(Frame { width: w as u32, height: h as u32, rgba })
}

/// One row of RGBA from a row of `y` and the rows of `u` and `v` it shares with its neighbour; `k` as above (rv, gu,
/// gv, bu). Two pixels share their colour terms, so those are worked out once for both.
#[inline(always)]
fn convert_line(line: &mut [u8], y: &[u8], u: &[u8], v: &[u8], [rv, gu, gv, bu]: [i32; 4]) {
    let pixel = |px: &mut [u8], y: u8, [r, g, b]: [i32; 3]| {
        let yy = (y as i32 - 16).max(0) * 76_309 + 32_768;
        px[0] = ((yy + r) >> 16).clamp(0, 255) as u8;
        px[1] = ((yy + g) >> 16).clamp(0, 255) as u8;
        px[2] = ((yy + b) >> 16).clamp(0, 255) as u8;
        px[3] = 255;
    };
    let colour = |u: u8, v: u8| {
        let (uu, vv) = (u as i32 - 128, v as i32 - 128);
        [rv * vv, -gu * uu - gv * vv, bu * uu]
    };
    let mut pairs = line.chunks_exact_mut(8);
    let mut luma = y.chunks_exact(2);
    for (((px, y2), &u), &v) in (&mut pairs).zip(&mut luma).zip(u).zip(v) {
        let c = colour(u, v);
        pixel(&mut px[..4], y2[0], c);
        pixel(&mut px[4..], y2[1], c);
    }
    // An odd width ends on a pixel of its own.
    let px = pairs.into_remainder();
    if px.len() >= 4 && let (Some(&y), Some(&u), Some(&v)) = (luma.remainder().first(), u.last(), v.last()) {
        pixel(px, y, colour(u, v));
    }
}

/// [`convert_line`] compiled for AVX2: the same numbers, several pixels at once.
///
/// # Safety
/// The processor must have AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn line_avx2(line: &mut [u8], y: &[u8], u: &[u8], v: &[u8], k: [i32; 4]) {
    convert_line(line, y, u, v, k);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_and_primaries() {
        // Y=16 is black, Y=235 white (limited range).
        let f = i420_to_frame(2, 2, &[16, 235, 16, 235], &[128], &[128]).unwrap();
        assert_eq!(&f.rgba[0..4], &[0, 0, 0, 255]);
        assert_eq!(&f.rgba[4..8], &[255, 255, 255, 255]);
        // Pure red in BT.601: Y=81, U=90, V=240.
        let f = i420_to_frame(2, 2, &[81; 4], &[90], &[240]).unwrap();
        let p = &f.rgba[0..4];
        assert!(p[0] > 245 && p[1] < 12 && p[2] < 12, "{p:?}");
    }

    /// Every width (odd ones too) and every pair of colour values gives the plain formula, pixel by pixel.
    #[test]
    fn the_rows_match_the_formula_pixel_by_pixel() {
        let mut seed = 11u32;
        let mut byte = move || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 16) as u8
        };
        for (w, h) in [(1, 1), (7, 4), (33, 5), (64, 720), (641, 362)] {
            let (cw, ch) = (usize::div_ceil(w, 2), usize::div_ceil(h, 2));
            let y: Vec<u8> = (0..w * h).map(|_| byte()).collect();
            let u: Vec<u8> = (0..cw * ch).map(|_| byte()).collect();
            let v: Vec<u8> = (0..cw * ch).map(|_| byte()).collect();
            let f = i420_to_frame(w, h, &y, &u, &v).unwrap();
            let [rv, gu, gv, bu]: [i64; 4] = if h >= 720 { [117_489, 13_975, 34_925, 138_438] } else { [104_597, 25_675, 53_279, 132_201] };
            for row in 0..h {
                for x in 0..w {
                    let yy = (y[row * w + x] as i64 - 16).max(0) * 76_309 + 32_768;
                    let at = (row / 2) * cw + x / 2;
                    let (uu, vv) = (u[at] as i64 - 128, v[at] as i64 - 128);
                    let want = [yy + rv * vv, yy - gu * uu - gv * vv, yy + bu * uu].map(|c| (c >> 16).clamp(0, 255) as u8);
                    let got = &f.rgba[(row * w + x) * 4..][..4];
                    assert_eq!(got, [want[0], want[1], want[2], 255], "{w}x{h} at {x},{row}");
                }
            }
        }
    }

    #[test]
    fn odd_sizes_and_short_planes() {
        assert!(i420_to_frame(3, 3, &[0; 9], &[128; 4], &[128; 4]).is_some());
        assert!(i420_to_frame(3, 3, &[0; 9], &[128; 3], &[128; 4]).is_none());
        assert!(i420_to_frame(0, 3, &[], &[], &[]).is_none());
    }
}

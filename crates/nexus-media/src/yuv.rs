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
    let (rv, gu, gv, bu) = if h >= 720 { (117_489, 13_975, 34_925, 138_438) } else { (104_597, 25_675, 53_279, 132_201) };
    let mut out = vec![0u8; w * h * 4];
    let rows = |first: usize, chunk: &mut [u8]| {
        for (r, line) in chunk.chunks_exact_mut(w * 4).enumerate() {
            let row = first + r;
            let yr = &y[row * w..row * w + w];
            let ur = &u[(row / 2) * cw..(row / 2) * cw + cw];
            let vr = &v[(row / 2) * cw..(row / 2) * cw + cw];
            for x in 0..w {
                let yy = (yr[x] as i32 - 16).max(0) * 76_309;
                let uu = ur[x / 2] as i32 - 128;
                let vv = vr[x / 2] as i32 - 128;
                let px = &mut line[x * 4..x * 4 + 4];
                px[0] = ((yy + rv * vv + 32_768) >> 16).clamp(0, 255) as u8;
                px[1] = ((yy - gu * uu - gv * vv + 32_768) >> 16).clamp(0, 255) as u8;
                px[2] = ((yy + bu * uu + 32_768) >> 16).clamp(0, 255) as u8;
                px[3] = 255;
            }
        }
    };
    // Big pictures are split over a few threads (a 1080p picture is 2 million pixels).
    let threads = if w * h >= 640 * 360 { std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4) } else { 1 };
    if threads <= 1 {
        rows(0, &mut out);
    } else {
        let per = h.div_ceil(threads);
        std::thread::scope(|s| {
            for (i, chunk) in out.chunks_mut(per * w * 4).enumerate() {
                let rows = &rows;
                s.spawn(move || rows(i * per, chunk));
            }
        });
    }
    Some(Frame { width: w as u32, height: h as u32, rgba: Arc::from(out) })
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

    #[test]
    fn odd_sizes_and_short_planes() {
        assert!(i420_to_frame(3, 3, &[0; 9], &[128; 4], &[128; 4]).is_some());
        assert!(i420_to_frame(3, 3, &[0; 9], &[128; 3], &[128; 4]).is_none());
        assert!(i420_to_frame(0, 3, &[], &[], &[]).is_none());
    }
}

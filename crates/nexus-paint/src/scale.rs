//! Opaque bitmaps without alpha (video frames, photos): the same pixels as [`crate::raster`]'s general loop, but
//! sampled in two passes. Each source row is mixed along x once, then the two rows are mixed along y.

use crate::raster::Tap;

/// Buffers kept between images: two source rows mixed along x, in 256ths (`4` values per target pixel).
#[derive(Default)]
pub(crate) struct Rows {
    buf: [Vec<u16>; 2],
    /// The source row each buffer holds.
    row: [Option<u32>; 2],
}

impl Rows {
    /// Forgets the rows (a new image).
    pub fn clear(&mut self) {
        self.row = [None; 2];
    }

    /// The buffer holding source row `y` of `data` (`bw` px per row) mixed at `cols`, not the one holding `keep`.
    fn get(&mut self, data: &[u8], bw: usize, cols: &[Tap], y: u32, keep: u32) -> usize {
        if let Some(i) = self.row.iter().position(|&r| r == Some(y)) {
            return i;
        }
        let i = if self.row[0] == Some(keep) { 1 } else { 0 };
        let buf = &mut self.buf[i];
        buf.resize(cols.len() * 4, 0);
        let start = y as usize * bw * 4;
        horizontal(buf, &data[start..start + bw * 4], cols);
        self.row[i] = Some(y);
        i
    }

    /// Target pixels `out` of the row that samples source rows `r`.
    pub fn blit(&mut self, out: &mut [u8], data: &[u8], bw: usize, cols: &[Tap], r: Tap) {
        let [y0, y1, fy] = r;
        let a = self.get(data, bw, cols, y0, y1);
        let b = if fy == 0 { a } else { self.get(data, bw, cols, y1, y0) };
        vertical(out, &self.buf[a], &self.buf[b], fy);
    }
}

/// `out[4k..]` = `src[c0]·(256 − f) + src[c1]·f` for the k-th tap `[c0, c1, f]` (at most 255·256).
fn horizontal(out: &mut [u16], src: &[u8], cols: &[Tap]) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SSE2 is part of x86_64; every load and store goes through a checked slice.
    unsafe {
        use std::arch::x86_64::*;
        let zero = _mm_setzero_si128();
        let pixel = |i: u32| {
            let i = i as usize * 4;
            let p: [u8; 4] = src[i..i + 4].try_into().unwrap();
            _mm_unpacklo_epi8(_mm_cvtsi32_si128(i32::from_le_bytes(p)), zero)
        };
        for (o, &[c0, c1, f]) in out.chunks_exact_mut(4).zip(cols) {
            let near = _mm_mullo_epi16(pixel(c0), _mm_set1_epi16((256 - f) as i16));
            let far = _mm_mullo_epi16(pixel(c1), _mm_set1_epi16(f as i16));
            _mm_storel_epi64(o.as_mut_ptr().cast(), _mm_add_epi16(near, far));
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    for (o, &[c0, c1, f]) in out.chunks_exact_mut(4).zip(cols) {
        let (p, q) = (c0 as usize * 4, c1 as usize * 4);
        for k in 0..4 {
            o[k] = (src[p + k] as u32 * (256 - f) + src[q + k] as u32 * f) as u16;
        }
    }
}

/// `out` = `(upper·(256 − fy) + lower·fy + 32768) >> 16`, byte by byte.
fn vertical(out: &mut [u8], upper: &[u16], lower: &[u16], fy: u32) {
    let n = out.len().min(upper.len()).min(lower.len());
    let (out, upper, lower) = (&mut out[..n], &upper[..n], &lower[..n]);
    #[allow(unused_mut)]
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SSE2 is part of x86_64; `done + 16 <= n` keeps every load and store inside the slices.
    unsafe {
        use std::arch::x86_64::*;
        let (wu, wl) = (_mm_set1_epi16((256 - fy) as i16), _mm_set1_epi16(fy as i16));
        let half = _mm_set1_epi32(32768);
        let mix = |u: __m128i, l: __m128i| {
            let (ulo, uhi) = (_mm_mullo_epi16(u, wu), _mm_mulhi_epu16(u, wu));
            let (llo, lhi) = (_mm_mullo_epi16(l, wl), _mm_mulhi_epu16(l, wl));
            let a = _mm_add_epi32(_mm_add_epi32(_mm_unpacklo_epi16(ulo, uhi), _mm_unpacklo_epi16(llo, lhi)), half);
            let b = _mm_add_epi32(_mm_add_epi32(_mm_unpackhi_epi16(ulo, uhi), _mm_unpackhi_epi16(llo, lhi)), half);
            _mm_packs_epi32(_mm_srli_epi32(a, 16), _mm_srli_epi32(b, 16))
        };
        while done + 16 <= n {
            let load = |s: &[u16], at: usize| _mm_loadu_si128(s.as_ptr().add(at).cast());
            let first = mix(load(upper, done), load(lower, done));
            let second = mix(load(upper, done + 8), load(lower, done + 8));
            _mm_storeu_si128(out.as_mut_ptr().add(done).cast(), _mm_packus_epi16(first, second));
            done += 16;
        }
    }
    for ((o, &u), &l) in out[done..].iter_mut().zip(&upper[done..]).zip(&lower[done..]) {
        *o = ((u as u32 * (256 - fy) + l as u32 * fy + 32768) >> 16) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::{sample, tap};

    /// Every size relation (smaller, larger, the same, repeated) gives what the pixel-by-pixel sampling gives.
    #[test]
    fn two_passes_match_the_pixel_by_pixel_sampling() {
        let mut seed = 7u32;
        let mut byte = move || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 16) as u8
        };
        for (bw, bh, tw, th, repeat) in [(7, 5, 23, 17, false), (40, 30, 13, 9, false), (5, 5, 5, 5, false), (3, 4, 11, 6, true), (1, 1, 9, 9, false), (64, 36, 61, 33, false)] {
            let data: Vec<u8> = (0..bw * bh * 4).map(|_| byte()).collect();
            let shown = if repeat { tw * 3 } else { tw };
            let cols: Vec<Tap> = (0..shown).map(|x| tap(x as i64, tw as i64, bw as u32, repeat).unwrap()).collect();
            let mut rows = Rows::default();
            for y in 0..th {
                let r = tap(y as i64, th as i64, bh as u32, repeat).unwrap();
                let mut out = vec![0u8; cols.len() * 4];
                rows.blit(&mut out, &data, bw, &cols, r);
                for (x, &c) in cols.iter().enumerate() {
                    assert_eq!(out[x * 4..x * 4 + 4], sample(&data, bw, c, r), "{bw}x{bh}→{tw}x{th} at {x},{y}");
                }
            }
        }
    }
}

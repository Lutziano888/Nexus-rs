//! Video decoders (H.264, VP8) behind one type.

use crate::demux::VideoKind;
use crate::yuv::i420_to_frame;
use crate::Frame;

/// How many decoded H.264 pictures wait for their turn in display order. Larger than the deepest reordering real
/// encoders use (x264: 3 with B-pyramid).
const REORDER: usize = 5;

pub(crate) enum VideoDecoder {
    H264(Box<H264>),
    /// H.264 with the decoder of Windows, `avcC` and whether it has given a picture yet.
    #[cfg(windows)]
    Mf { dec: Box<crate::mf::MfH264>, avcc: Vec<u8>, gave: bool },
    Vp8 { dec: Box<vp8_decoder::Decoder> },
}

pub(crate) struct H264 {
    dec: rusty_h264_decoder::Decoder,
    /// Annex-B parameter sets from `avcC`, and the size of the length prefix of the samples.
    header: Vec<u8>,
    nal_len: usize,
    /// Decoded, not yet in display order: (picture order count, picture).
    gop: Vec<(i32, rusty_h264_common::YuvFrame)>,
    /// Presentation times of the access units fed whose pictures are not out yet, ascending.
    pts: Vec<f64>,
}

/// Annex-B parameter sets and the NAL length size of an `avcC` record.
pub(crate) fn parse_avcc(avcc: &[u8]) -> Option<(Vec<u8>, usize)> {
    if avcc.len() < 7 || avcc[0] != 1 {
        return None;
    }
    let nal_len = (avcc[4] & 3) as usize + 1;
    let mut out = Vec::new();
    let mut i = 5;
    let sets = |count: usize, i: &mut usize, out: &mut Vec<u8>| -> Option<()> {
        for _ in 0..count {
            let len = u16::from_be_bytes([*avcc.get(*i)?, *avcc.get(*i + 1)?]) as usize;
            let nal = avcc.get(*i + 2..*i + 2 + len)?;
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(nal);
            *i += 2 + len;
        }
        Some(())
    };
    let n_sps = (*avcc.get(i)? & 0x1f) as usize;
    i += 1;
    sets(n_sps, &mut i, &mut out)?;
    let n_pps = *avcc.get(i)? as usize;
    i += 1;
    sets(n_pps, &mut i, &mut out)?;
    Some((out, nal_len))
}

/// A length-prefixed sample as an Annex-B access unit.
pub(crate) fn to_annex_b(sample: &[u8], nal_len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(sample.len() + 16);
    let mut i = 0;
    while i + nal_len <= sample.len() {
        let len = sample[i..i + nal_len].iter().fold(0usize, |a, &b| a << 8 | b as usize);
        i += nal_len;
        let nal = sample.get(i..i.checked_add(len)?)?;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
        i += len;
    }
    (!out.is_empty()).then_some(out)
}

fn is_idr(sample: &[u8], nal_len: usize) -> bool {
    to_annex_b(sample, nal_len).is_some_and(|au| rusty_h264_decoder::au_is_idr(&au))
}

/// Whether `sample` of a track of `kind` is a keyframe.
pub(crate) fn is_key_sample(kind: &VideoKind, sample: &[u8]) -> bool {
    match kind {
        VideoKind::H264 { avcc } => parse_avcc(avcc).is_some_and(|(_, n)| is_idr(sample, n)),
        VideoKind::Vp8 => sample.first().is_some_and(|b| b & 1 == 0),
    }
}

impl H264 {
    fn new(avcc: &[u8]) -> Result<H264, String> {
        let (header, nal_len) = parse_avcc(avcc).ok_or("avcC unlesbar")?;
        let mut h = H264 { dec: rusty_h264_decoder::Decoder::new(), header, nal_len, gop: Vec::new(), pts: Vec::new() };
        h.dec.decode(&h.header).map_err(|e| format!("H.264: {e:?}"))?;
        Ok(h)
    }

    fn emit(&mut self, out: &mut Vec<(f64, Frame)>, mut keep: usize) {
        self.gop.sort_by_key(|(poc, _)| *poc);
        while self.gop.len() > keep {
            let (_, yuv) = self.gop.remove(0);
            let pts = if self.pts.is_empty() { 0.0 } else { self.pts.remove(0) };
            if let Some(f) = i420_to_frame(yuv.width, yuv.height, &yuv.y, &yuv.u, &yuv.v) {
                out.push((pts, f));
            }
            self.dec.recycle_frame(yuv);
        }
        keep = 0;
        let _ = keep;
    }

    fn decode(&mut self, pts: f64, sample: &[u8], out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        let Some(au) = to_annex_b(sample, self.nal_len) else { return Ok(()) };
        // A new IDR ends the group of pictures: everything before it comes out first.
        if rusty_h264_decoder::au_is_idr(&au) {
            self.emit(out, 0);
        }
        let at = self.pts.partition_point(|&p| p < pts);
        self.pts.insert(at, pts);
        match self.dec.decode(&au) {
            Ok(Some(f)) => {
                let poc = self.dec.last_poc();
                self.gop.push((poc, f));
                self.emit(out, REORDER);
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(e) => {
                // The access unit gave no picture: its time is not waited for.
                if let Some(i) = self.pts.iter().position(|&p| p == pts) {
                    self.pts.remove(i);
                }
                Err(format!("H.264: {e:?}"))
            }
        }
    }
}

impl VideoDecoder {
    pub fn new(kind: &VideoKind) -> Result<VideoDecoder, String> {
        Ok(match kind {
            VideoKind::H264 { avcc } => {
                // `NEXUS_WINDOWS_VIDEO=1`: the decoder of Windows, off until its pictures come out on time.
                #[cfg(windows)]
                if std::env::var_os("NEXUS_WINDOWS_VIDEO").is_some()
                    && let Ok(dec) = crate::mf::MfH264::new(avcc)
                {
                    return Ok(VideoDecoder::Mf { dec: Box::new(dec), avcc: avcc.clone(), gave: false });
                }
                VideoDecoder::software(avcc)?
            }
            VideoKind::Vp8 => VideoDecoder::Vp8 { dec: Box::new(vp8_decoder::Decoder::new()) },
        })
    }

    /// The H.264 decoder of our own.
    pub fn software(avcc: &[u8]) -> Result<VideoDecoder, String> {
        Ok(VideoDecoder::H264(Box::new(H264::new(avcc)?)))
    }

    /// Feeds one sample; pictures that are ready (in display order) are appended to `out`.
    pub fn decode(&mut self, pts: f64, sample: &[u8], out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        match self {
            VideoDecoder::H264(h) => h.decode(pts, sample, out),
            #[cfg(windows)]
            VideoDecoder::Mf { dec, avcc, gave } => {
                let before = out.len();
                let result = dec.decode(pts, sample, out);
                *gave |= out.len() > before;
                // It never worked for this stream: our own takes over, from this keyframe.
                if result.is_err() && !*gave && is_idr(sample, dec.nal_len) {
                    *self = VideoDecoder::software(avcc)?;
                    return self.decode(pts, sample, out);
                }
                result
            }
            VideoDecoder::Vp8 { dec } => match dec.decode(sample) {
                Ok(Some(p)) => {
                    let i420 = p.to_i420();
                    let (w, h) = (p.width as usize, p.height as usize);
                    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
                    let (y, rest) = i420.split_at(w * h);
                    let (u, v) = rest.split_at(cw * ch);
                    if let Some(f) = i420_to_frame(w, h, y, u, v) {
                        out.push((pts, f));
                    }
                    Ok(())
                }
                Ok(None) => Ok(()),
                Err(e) => Err(format!("VP8: {e:?}")),
            },
        }
    }

    /// Whether `sample` can be decoded without earlier pictures (a keyframe).
    pub fn is_key(&self, sample: &[u8]) -> bool {
        match self {
            VideoDecoder::H264(h) => is_idr(sample, h.nal_len),
            #[cfg(windows)]
            VideoDecoder::Mf { dec, .. } => is_idr(sample, dec.nal_len),
            VideoDecoder::Vp8 { .. } => sample.first().is_some_and(|b| b & 1 == 0),
        }
    }

    /// The pictures still held back at the end of the stream.
    pub fn finish(&mut self, out: &mut Vec<(f64, Frame)>) {
        match self {
            VideoDecoder::H264(h) => h.emit(out, 0),
            #[cfg(windows)]
            VideoDecoder::Mf { dec, .. } => dec.finish(out),
            VideoDecoder::Vp8 { .. } => {}
        }
    }

    /// Forgets every earlier picture; the next sample must be a keyframe.
    pub fn reset(&mut self, kind: &VideoKind) {
        if let Ok(d) = VideoDecoder::new(kind) {
            *self = d;
        }
    }
}

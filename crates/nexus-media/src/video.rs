//! Video decoders (H.264, VP8) behind one type.

use std::sync::mpsc::{channel, Receiver, Sender};

use rusty_h264_common::YuvFrame;

use crate::demux::VideoKind;
use crate::yuv::i420_to_frame;
use crate::Frame;

/// How many decoded H.264 pictures wait for their turn in display order. Larger than the deepest reordering real
/// encoders use (x264: 3 with B-pyramid).
const REORDER: usize = 5;

pub(crate) enum VideoDecoder {
    H264(Box<H264>),
    Vp8 { dec: Box<vp8_decoder::Decoder> },
}

pub(crate) struct H264 {
    dec: rusty_h264_decoder::Decoder,
    /// Annex-B parameter sets from `avcC`, and the size of the length prefix of the samples.
    header: Vec<u8>,
    nal_len: usize,
    /// Decoded, not yet in display order: (picture order count, picture).
    gop: Vec<(i32, YuvFrame)>,
    /// Presentation times of the access units fed whose pictures are not out yet, ascending.
    pts: Vec<f64>,
    colours: Colours,
}

/// Turns pictures to RGBA on a thread of its own, in the order given, while the next one is decoded: both together
/// take longer than a picture of 1080p at 60 per second lasts.
struct Colours {
    /// `None` if there is no thread: done at once.
    worker: Option<(Sender<(f64, YuvFrame)>, Receiver<(f64, Option<Frame>, YuvFrame)>)>,
    /// Pictures given to the thread and not back yet.
    out: usize,
}

/// More pictures than this do not wait for their colours (each is 3 MB at 1080p).
const COLOURS_AHEAD: usize = 2;

fn colour(yuv: &YuvFrame) -> Option<Frame> {
    i420_to_frame(yuv.width, yuv.height, &yuv.y, &yuv.u, &yuv.v)
}

impl Colours {
    fn new() -> Colours {
        let (jobs, todo) = channel::<(f64, YuvFrame)>();
        let (done, results) = channel();
        let work = move || {
            for (pts, yuv) in todo {
                if done.send((pts, colour(&yuv), yuv)).is_err() {
                    break;
                }
            }
        };
        let worker = std::thread::Builder::new().name("video-colours".into()).spawn(work).ok().map(|_| (jobs, results));
        Colours { worker, out: 0 }
    }

    fn give(&mut self, pts: f64, yuv: YuvFrame, dec: &mut rusty_h264_decoder::Decoder, out: &mut Vec<(f64, Frame)>) {
        match &self.worker {
            Some((jobs, _)) => self.out += usize::from(jobs.send((pts, yuv)).is_ok()),
            None => {
                out.extend(colour(&yuv).map(|f| (pts, f)));
                dec.recycle_frame(yuv);
            }
        }
    }

    /// Appends what is done to `out`, and waits until at most `keep` pictures are left.
    fn collect(&mut self, keep: usize, dec: &mut rusty_h264_decoder::Decoder, out: &mut Vec<(f64, Frame)>) {
        let Some((_, results)) = &self.worker else { return };
        while self.out > 0 {
            let next = if self.out > keep { results.recv().ok() } else { results.try_recv().ok() };
            let Some((pts, frame, yuv)) = next else { break };
            self.out -= 1;
            out.extend(frame.map(|f| (pts, f)));
            dec.recycle_frame(yuv);
        }
    }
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
        let mut h = H264 { dec: rusty_h264_decoder::Decoder::new(), header, nal_len, gop: Vec::new(), pts: Vec::new(), colours: Colours::new() };
        h.dec.decode(&h.header).map_err(|e| format!("H.264: {e:?}"))?;
        Ok(h)
    }

    fn emit(&mut self, keep: usize, out: &mut Vec<(f64, Frame)>) {
        self.gop.sort_by_key(|(poc, _)| *poc);
        while self.gop.len() > keep {
            let (_, yuv) = self.gop.remove(0);
            let pts = if self.pts.is_empty() { 0.0 } else { self.pts.remove(0) };
            self.colours.give(pts, yuv, &mut self.dec, out);
            self.colours.collect(COLOURS_AHEAD, &mut self.dec, out);
        }
    }

    fn decode(&mut self, pts: f64, sample: &[u8], out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        let Some(au) = to_annex_b(sample, self.nal_len) else { return Ok(()) };
        // A new IDR ends the group of pictures: everything before it comes out first.
        if rusty_h264_decoder::au_is_idr(&au) {
            self.emit(0, out);
        }
        let at = self.pts.partition_point(|&p| p < pts);
        self.pts.insert(at, pts);
        match self.dec.decode(&au) {
            Ok(Some(f)) => {
                let poc = self.dec.last_poc();
                self.gop.push((poc, f));
                self.emit(REORDER, out);
                self.colours.collect(COLOURS_AHEAD, &mut self.dec, out);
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
            VideoKind::H264 { avcc } => VideoDecoder::H264(Box::new(H264::new(avcc)?)),
            VideoKind::Vp8 => VideoDecoder::Vp8 { dec: Box::new(vp8_decoder::Decoder::new()) },
        })
    }

    /// Feeds one sample; pictures that are ready (in display order) are appended to `out`.
    pub fn decode(&mut self, pts: f64, sample: &[u8], out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        match self {
            VideoDecoder::H264(h) => h.decode(pts, sample, out),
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
            VideoDecoder::Vp8 { .. } => sample.first().is_some_and(|b| b & 1 == 0),
        }
    }

    /// The pictures still held back at the end of the stream.
    pub fn finish(&mut self, out: &mut Vec<(f64, Frame)>) {
        if let VideoDecoder::H264(h) = self {
            h.emit(0, out);
            h.colours.collect(0, &mut h.dec, out);
        }
    }

    /// Forgets every earlier picture; the next sample must be a keyframe.
    pub fn reset(&mut self, kind: &VideoKind) {
        if let Ok(d) = VideoDecoder::new(kind) {
            *self = d;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::demux::{Demux, Packet};

    /// Every picture comes out once, in display order, with the colours it has when they are worked out in place, and
    /// none is left behind at the end.
    #[test]
    fn the_colours_worked_out_meanwhile_are_the_same() {
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/test_h264_aac.mp4")).unwrap());
        let mut demux = Demux::open(bytes, Some("mp4"), None).unwrap();
        let kind = demux.video.as_ref().unwrap().kind.clone();
        let mut samples = Vec::new();
        while let Some(p) = demux.next().unwrap() {
            if let Packet::Video { pts, data } = p {
                samples.push((pts, data));
            }
        }
        let run = |here: bool| {
            let mut dec = VideoDecoder::new(&kind).unwrap();
            if here && let VideoDecoder::H264(h) = &mut dec {
                h.colours.worker = None;
            }
            let mut out = Vec::new();
            for (pts, data) in &samples {
                dec.decode(*pts, data, &mut out).unwrap();
            }
            dec.finish(&mut out);
            out
        };
        let (a, b) = (run(true), run(false));
        assert_eq!(a.len(), samples.len());
        assert!(b.windows(2).all(|w| w[1].0 > w[0].0));
        assert!(a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.0 == b.0 && a.1.rgba == b.1.rgba));
    }
}

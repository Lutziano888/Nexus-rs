//! Timing of the video path (ignored; run on purpose):
//! `NEXUS_BENCH_VIDEO=file.mp4 cargo test --release -p nexus-media --lib bench -- --ignored --nocapture`

use std::sync::Arc;
use std::time::Instant;

use crate::demux::{Demux, Packet, VideoKind};
use crate::video::{parse_avcc, to_annex_b, VideoDecoder};
use crate::yuv::i420_to_frame;

#[test]
#[ignore]
fn video_path() {
    let Ok(path) = std::env::var("NEXUS_BENCH_VIDEO") else { return };
    let bytes: Arc<[u8]> = Arc::from(std::fs::read(&path).unwrap());
    let mut d = Demux::open(bytes, Some("mp4"), None).unwrap();
    let VideoKind::H264 { avcc } = d.video.as_ref().unwrap().kind.clone() else { panic!("not H.264") };
    let t = Instant::now();
    let mut samples = Vec::new();
    while let Some(p) = d.next().unwrap() {
        if let Packet::Video { data, .. } = p {
            samples.push(data);
        }
    }
    let demux = t.elapsed().as_secs_f64() * 1000.0;
    let (header, nal_len) = parse_avcc(&avcc).unwrap();
    let mut dec = rusty_h264_decoder::Decoder::new();
    dec.decode(&header).unwrap();
    let mut pictures = Vec::new();
    let mut decoded = 0usize;
    let mut decode = 0.0;
    for s in &samples {
        let au = to_annex_b(s, nal_len).unwrap();
        let t = Instant::now();
        let out = dec.decode(&au).unwrap();
        decode += t.elapsed().as_secs_f64() * 1000.0;
        if let Some(f) = out {
            decoded += 1;
            if pictures.len() < 60 {
                pictures.push((f.width, f.height, f.y.clone(), f.u.clone(), f.v.clone()));
            }
            dec.recycle_frame(f);
        }
    }
    let t = Instant::now();
    let rounds = 3;
    for _ in 0..rounds {
        for (w, h, y, u, v) in &pictures {
            std::hint::black_box(i420_to_frame(*w, *h, y, u, v));
        }
    }
    let convert = t.elapsed().as_secs_f64() * 1000.0 / (rounds * pictures.len()) as f64;
    let (w, h) = pictures.first().map_or((0, 0), |p| (p.0, p.1));
    eprintln!("BENCH {path}: {w}x{h}, {decoded} pictures; demux {:.2} ms/picture, decode {:.2} ms/picture, to RGBA {:.2} ms/picture", demux / decoded as f64, decode / decoded as f64, convert);
}

/// The whole way from a sample to RGBA, with the decoder the player takes (on Windows: the system's) and with our own.
#[test]
#[ignore]
fn decoders() {
    let Ok(path) = std::env::var("NEXUS_BENCH_VIDEO") else { return };
    let bytes: Arc<[u8]> = Arc::from(std::fs::read(&path).unwrap());
    let mut d = Demux::open(bytes, Some("mp4"), None).unwrap();
    let kind = d.video.as_ref().unwrap().kind.clone();
    let VideoKind::H264 { avcc } = kind.clone() else { panic!("not H.264") };
    let mut samples = Vec::new();
    while let Some(p) = d.next().unwrap() {
        if let Packet::Video { pts, data, .. } = p {
            samples.push((pts, data));
        }
    }
    for (name, mut dec) in [("player", VideoDecoder::new(&kind).unwrap()), ("own", VideoDecoder::software(&avcc).unwrap())] {
        let (mut out, mut n) = (Vec::new(), 0usize);
        let t = Instant::now();
        for (pts, data) in &samples {
            dec.decode(*pts, data, &mut out).unwrap();
            n += out.len();
            out.clear();
        }
        dec.finish(&mut out);
        n += out.len();
        eprintln!("BENCH decoder {name}: {n} pictures, {:.2} ms/picture", t.elapsed().as_secs_f64() * 1000.0 / n.max(1) as f64);
    }
}

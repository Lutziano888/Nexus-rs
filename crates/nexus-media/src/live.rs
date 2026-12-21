//! A stream that grows while it plays (a `SourceBuffer`): fragmented mp4 is cut into its fragments as the bytes come
//! in, so the player reads on from one to the next instead of starting over. Anything that is not mp4 (webm) is kept
//! whole and only opened once the stream has ended.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::MAX_FILE;

/// Fragments kept per stream; older ones are let go (some ten minutes of 480p).
const KEEP: usize = 96 << 20;

/// One fragment as a file of its own: the initialisation segment, then `moof` and `mdat`.
#[derive(Clone)]
pub(crate) struct Fragment {
    pub file: Arc<[u8]>,
    /// Which initialisation segment it belongs to (it changes with the quality).
    pub init: u32,
    /// Decode time of the first picture and the first sound, in seconds.
    pub video_start: f64,
    pub audio_start: f64,
    pub end: f64,
}

#[derive(Clone, Copy, Default)]
struct Track {
    id: u32,
    timescale: u32,
    default_duration: u32,
    video: bool,
}

#[derive(Default)]
struct Data {
    /// Bytes that do not yet make a whole box (all bytes, when the stream is not mp4).
    pending: Vec<u8>,
    raw: bool,
    init: Vec<u8>,
    init_serial: u32,
    /// `init` has its `moov`.
    has_moov: bool,
    tracks: Vec<Track>,
    moof: Option<Vec<u8>>,
    frags: VecDeque<Fragment>,
    /// How many fragments before `frags` were let go.
    dropped: usize,
    total: usize,
    ended: bool,
    closed: bool,
    duration: Option<f64>,
}

#[derive(Default)]
pub struct Live {
    m: Mutex<Data>,
    cv: Condvar,
}

/// What [`Live::fragment`] found at a position.
pub(crate) enum Next {
    Fragment(Fragment),
    /// Not there yet.
    Wait,
    End,
}

/// The boxes directly in `d`: type and content.
fn boxes(d: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut i = 0;
    std::iter::from_fn(move || {
        let (kind, header, len) = box_at(d.get(i..)?)?;
        let body = d.get(i + header..i + len)?;
        i += len;
        Some((kind, body))
    })
}

/// Type, header length and whole length of the box at the start of `d`.
fn box_at(d: &[u8]) -> Option<([u8; 4], usize, usize)> {
    let kind: [u8; 4] = d.get(4..8)?.try_into().ok()?;
    let (header, len) = match u32::from_be_bytes(d.get(..4)?.try_into().ok()?) {
        1 => (16, usize::try_from(u64::from_be_bytes(d.get(8..16)?.try_into().ok()?)).ok()?),
        n => (8, n as usize),
    };
    (len >= header).then_some((kind, header, len))
}

fn child<'a>(d: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(d).find(|(k, _)| k == kind).map(|(_, b)| b)
}

fn u32_at(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?))
}

fn tracks(moov: &[u8]) -> Vec<Track> {
    let mut out = Vec::new();
    for (_, trak) in boxes(moov).filter(|(k, _)| k == b"trak") {
        let read = || {
            let tkhd = child(trak, b"tkhd")?;
            let id = u32_at(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 })?;
            let mdia = child(trak, b"mdia")?;
            let mdhd = child(mdia, b"mdhd")?;
            let timescale = u32_at(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 })?;
            let video = child(mdia, b"hdlr")?.get(8..12)? == b"vide";
            Some(Track { id, timescale, default_duration: 0, video })
        };
        out.extend(read());
    }
    if let Some(mvex) = child(moov, b"mvex") {
        for (_, trex) in boxes(mvex).filter(|(k, _)| k == b"trex") {
            if let (Some(id), Some(d)) = (u32_at(trex, 4), u32_at(trex, 12))
                && let Some(t) = out.iter_mut().find(|t| t.id == id)
            {
                t.default_duration = d;
            }
        }
    }
    out
}

/// (start of the pictures, start of the sound, end) in seconds.
fn times(moof: &[u8], tracks: &[Track]) -> (Option<f64>, Option<f64>, f64) {
    let (mut video, mut audio, mut end) = (None, None, 0.0f64);
    for (_, traf) in boxes(moof).filter(|(k, _)| k == b"traf") {
        let Some(tfhd) = child(traf, b"tfhd") else { continue };
        let (Some(flags), Some(id)) = (u32_at(tfhd, 0), u32_at(tfhd, 4)) else { continue };
        let Some(t) = tracks.iter().find(|t| t.id == id && t.timescale > 0) else { continue };
        let Some(tfdt) = child(traf, b"tfdt") else { continue };
        let start = if tfdt.first() == Some(&1) {
            u32_at(tfdt, 4).zip(u32_at(tfdt, 8)).map(|(h, l)| (u64::from(h) << 32) | u64::from(l))
        } else {
            u32_at(tfdt, 4).map(u64::from)
        };
        let Some(start) = start else { continue };
        // Optional fields of `tfhd` before the default duration: base offset (8), sample description (4).
        let at = 8 + if flags & 1 != 0 { 8 } else { 0 } + if flags & 2 != 0 { 4 } else { 0 };
        let default = if flags & 8 != 0 { u32_at(tfhd, at).unwrap_or(0) } else { t.default_duration };
        let mut length = 0u64;
        for (_, trun) in boxes(traf).filter(|(k, _)| k == b"trun") {
            let (Some(f), Some(count)) = (u32_at(trun, 0), u32_at(trun, 4)) else { continue };
            if f & 0x100 == 0 {
                length += u64::from(default) * u64::from(count);
                continue;
            }
            let first = 8 + if f & 1 != 0 { 4 } else { 0 } + if f & 4 != 0 { 4 } else { 0 };
            let step = 4 * (f & 0xf00).count_ones() as usize;
            for i in 0..count as usize {
                let Some(d) = u32_at(trun, first + i * step) else { break };
                length += u64::from(d);
            }
        }
        let secs = start as f64 / f64::from(t.timescale);
        end = end.max(secs + length as f64 / f64::from(t.timescale));
        if t.video {
            video = Some(secs);
        } else {
            audio = Some(secs);
        }
    }
    (video, audio, end)
}

impl Data {
    fn cut(&mut self) {
        while let Some((kind, header, len)) = box_at(&self.pending) {
            if self.pending.len() < len {
                break;
            }
            let whole: Vec<u8> = self.pending.drain(..len).collect();
            self.total = self.total.saturating_sub(len);
            if self.pending.capacity() > 1 << 20 && self.pending.len() < 1 << 16 {
                self.pending.shrink_to_fit();
            }
            match &kind {
                b"ftyp" => {
                    self.init = whole;
                    self.has_moov = false;
                }
                b"moov" => {
                    if self.has_moov {
                        // A new initialisation segment without `ftyp`: keep what came before the old `moov`.
                        let keep = box_at(&self.init).filter(|b| &b.0 == b"ftyp").map_or(0, |b| b.2);
                        self.init.truncate(keep);
                    }
                    self.tracks = tracks(&whole[header..]);
                    self.init.extend_from_slice(&whole);
                    self.init_serial += 1;
                    self.has_moov = true;
                }
                b"moof" => self.moof = Some(whole),
                b"mdat" => {
                    let Some(moof) = self.moof.take() else { continue };
                    if !self.has_moov {
                        continue;
                    }
                    let (video, audio, end) = times(&moof[8..], &self.tracks);
                    // Without decode times a fragment follows the one before.
                    let after = self.frags.back().map_or(0.0, |f| f.end);
                    let video_start = video.unwrap_or(after);
                    let audio_start = audio.unwrap_or(after);
                    let mut file = self.init.clone();
                    file.extend_from_slice(&moof);
                    file.extend_from_slice(&whole);
                    let f = Fragment { file: file.into(), init: self.init_serial, video_start, audio_start, end: end.max(video_start) };
                    // The same stretch appended again (after a seek) takes the place of the old one.
                    let timed = video.is_some() || audio.is_some();
                    match self.frags.iter_mut().find(|o| timed && (o.video_start - video_start).abs() < 0.001 && (o.audio_start - audio_start).abs() < 0.001) {
                        Some(old) => {
                            self.total = self.total - old.file.len() + f.file.len();
                            *old = f;
                        }
                        None => {
                            self.total += f.file.len();
                            self.frags.push_back(f);
                        }
                    }
                    while self.total > KEEP && self.frags.len() > 1 {
                        if let Some(old) = self.frags.pop_front() {
                            self.total -= old.file.len();
                            self.dropped += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Live {
    fn lock(&self) -> MutexGuard<'_, Data> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, bytes: impl ExactSizeIterator<Item = u8>) {
        let mut g = self.lock();
        if g.total + bytes.len() > MAX_FILE {
            return;
        }
        g.total += bytes.len();
        g.pending.extend(bytes);
        // EBML: webm.
        if g.pending.len() >= 4 && g.frags.is_empty() && g.init.is_empty() && g.pending.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            g.raw = true;
        }
        if !g.raw {
            g.cut();
        }
        self.cv.notify_all();
    }

    /// No more bytes come.
    pub fn end(&self) {
        self.lock().ended = true;
        self.cv.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.cv.notify_all();
    }

    pub fn set_duration(&self, d: f64) {
        if d.is_finite() && d > 0.0 {
            self.lock().duration = Some(d);
        }
    }

    /// How far the appended data reaches, in seconds.
    pub fn buffered(&self) -> f64 {
        self.lock().frags.iter().fold(0.0, |m, f| m.max(f.end))
    }

    /// The duration the page set, else as far as the data reaches.
    pub(crate) fn duration(&self) -> f64 {
        let set = self.lock().duration;
        let d = set.unwrap_or_else(|| self.buffered());
        if d > 0.0 { d } else { f64::NAN }
    }

    /// Whether there is enough to open: the initialisation and a first fragment, or the end.
    pub fn ready(&self) -> bool {
        let g = self.lock();
        g.ended || g.closed || !g.frags.is_empty()
    }

    /// Waits until [`Live::ready`] holds, at most `limit`.
    pub fn wait_ready(&self, limit: Duration) -> bool {
        let g = self.lock();
        let (g, _) = self.cv.wait_timeout_while(g, limit, |g| !(g.ended || g.closed || !g.frags.is_empty())).unwrap_or_else(|e| e.into_inner());
        g.ended || g.closed || !g.frags.is_empty()
    }

    pub(crate) fn fragment(&self, i: usize) -> Next {
        let g = self.lock();
        // One that was let go: the oldest that is left takes its place.
        match g.frags.get(i.saturating_sub(g.dropped)) {
            _ if g.closed => Next::End,
            Some(f) => Next::Fragment(f.clone()),
            None if g.ended => Next::End,
            None => Next::Wait,
        }
    }

    /// The position of the fragment that starts last at or before `t`, and that start.
    pub(crate) fn find(&self, t: f64, video: bool) -> (usize, f64) {
        let g = self.lock();
        let start = |f: &Fragment| if video { f.video_start } else { f.audio_start };
        let before = g.frags.iter().enumerate().filter(|(_, f)| start(f) <= t + 0.0005).max_by(|a, b| start(a.1).total_cmp(&start(b.1)));
        before.or_else(|| g.frags.front().map(|f| (0, f))).map_or((0, 0.0), |(i, f)| (i + g.dropped, start(f)))
    }

    /// All bytes of a stream that is not mp4, once it has ended.
    pub(crate) fn whole(&self) -> Option<Arc<[u8]>> {
        let g = self.lock();
        g.raw.then(|| Arc::from(g.pending.as_slice()))
    }
}

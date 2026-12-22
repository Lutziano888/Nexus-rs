//! A stream that grows while it plays (a `SourceBuffer`): fragmented mp4 is cut into its fragments as the bytes come
//! in, so the player reads on from one to the next instead of starting over. Anything that is not mp4 (webm) is kept
//! whole and only opened once the stream has ended.
//!
//! The fragments are kept in time order (a page appends out of order after a seek); one that covers the same stretch
//! as older ones takes their place (another quality, the same data again).

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::MAX_FILE;

/// Fragments kept per stream; older ones are let go (some ten minutes of 480p).
const KEEP: usize = 96 << 20;
/// A hole in the data up to this many seconds is played over (rounding of the times of two segments).
const GAP: f64 = 0.5;

/// One fragment as a file of its own: the initialisation segment, then `moof` and `mdat`.
#[derive(Clone)]
pub(crate) struct Fragment {
    pub file: Arc<[u8]>,
    /// Which initialisation segment it belongs to (it changes with the quality).
    pub init: u32,
    /// Decode time of the first picture and the first sound, in seconds.
    pub video_start: f64,
    pub audio_start: f64,
    /// The stretch it covers.
    pub start: f64,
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
    /// The `ftyp` waiting for its `moov`.
    ftyp: Vec<u8>,
    /// The initialisation segment in use (`ftyp` + `moov`).
    init: Vec<u8>,
    init_serial: u32,
    tracks: Vec<Track>,
    moof: Option<Vec<u8>>,
    /// In the order of their start times.
    frags: VecDeque<Fragment>,
    total: usize,
    /// Bytes kept at most (0: [`KEEP`]).
    limit: usize,
    /// Added to the times of what is appended (`SourceBuffer.timestampOffset`).
    offset: f64,
    /// Where the appended data last ended (for fragments without decode times).
    last_end: f64,
    /// Where the player reads: data behind it is let go first when the buffer is full.
    reading: f64,
    ended: bool,
    pushes: u64,
    closed: bool,
    duration: Option<f64>,
}

#[derive(Default)]
pub struct Live {
    m: Mutex<Data>,
    cv: Condvar,
}

/// What [`Live::at`] found at a position.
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

/// The times of a `moof`, in seconds: decode time of the pictures and of the sound (if it says), the end (if it says
/// decode times) and how long it lasts.
struct Times {
    video: Option<f64>,
    audio: Option<f64>,
    end: f64,
    length: f64,
}

fn times(moof: &[u8], tracks: &[Track]) -> Times {
    let mut out = Times { video: None, audio: None, end: 0.0, length: 0.0 };
    for (_, traf) in boxes(moof).filter(|(k, _)| k == b"traf") {
        let Some(tfhd) = child(traf, b"tfhd") else { continue };
        let (Some(flags), Some(id)) = (u32_at(tfhd, 0), u32_at(tfhd, 4)) else { continue };
        let Some(t) = tracks.iter().find(|t| t.id == id && t.timescale > 0) else { continue };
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
        let length = length as f64 / f64::from(t.timescale);
        out.length = out.length.max(length);
        let Some(tfdt) = child(traf, b"tfdt") else { continue };
        let start = if tfdt.first() == Some(&1) {
            u32_at(tfdt, 4).zip(u32_at(tfdt, 8)).map(|(h, l)| (u64::from(h) << 32) | u64::from(l))
        } else {
            u32_at(tfdt, 4).map(u64::from)
        };
        let Some(start) = start else { continue };
        let secs = start as f64 / f64::from(t.timescale);
        out.end = out.end.max(secs + length);
        if t.video {
            out.video = Some(secs);
        } else {
            out.audio = Some(secs);
        }
    }
    out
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
                b"ftyp" => self.ftyp = whole,
                b"moov" => {
                    // A new initialisation segment without `ftyp`: keep the one before.
                    let ftyp = if self.ftyp.is_empty() {
                        let keep = box_at(&self.init).filter(|b| &b.0 == b"ftyp").map_or(0, |b| b.2);
                        self.init[..keep].to_vec()
                    } else {
                        std::mem::take(&mut self.ftyp)
                    };
                    self.tracks = tracks(&whole[header..]);
                    self.init = ftyp;
                    self.init.extend_from_slice(&whole);
                    self.init_serial += 1;
                }
                b"moof" => self.moof = Some(whole),
                b"mdat" => {
                    let Some(moof) = self.moof.take() else { continue };
                    if self.tracks.is_empty() {
                        continue;
                    }
                    self.add(&moof, whole);
                }
                _ => {}
            }
        }
    }

    fn add(&mut self, moof: &[u8], mdat: Vec<u8>) {
        let t = times(&moof[8..], &self.tracks);
        let o = self.offset;
        let timed = t.video.is_some() || t.audio.is_some();
        // Without decode times a fragment follows the one appended before.
        let after = self.last_end;
        let video_start = t.video.map_or(after, |v| v + o);
        let audio_start = t.audio.map_or(after, |a| a + o);
        let start = match (t.video, t.audio) {
            (Some(_), Some(_)) => video_start.min(audio_start),
            (Some(_), None) => video_start,
            (None, Some(_)) => audio_start,
            (None, None) => after,
        };
        let end = if timed { t.end + o } else { after + t.length };
        let end = end.max(start);
        self.last_end = end;
        let mut file = Vec::with_capacity(self.init.len() + moof.len() + mdat.len());
        file.extend_from_slice(&self.init);
        file.extend_from_slice(moof);
        file.extend_from_slice(&mdat);
        let f = Fragment { file: file.into(), init: self.init_serial, video_start, audio_start, start, end };
        // What starts inside the new one is replaced (a little overlap at its end is normal).
        let mut removed = 0;
        self.frags.retain(|old| {
            let gone = (old.start - f.start).abs() < 0.001 || (old.start >= f.start - 0.001 && old.start < f.end - 0.05);
            if gone {
                removed += old.file.len();
            }
            !gone
        });
        self.total = self.total.saturating_sub(removed) + f.file.len();
        let at = self.frags.partition_point(|old| old.start < f.start);
        self.frags.insert(at, f);
        let limit = if self.limit > 0 { self.limit } else { KEEP };
        while self.total > limit && self.frags.len() > 1 {
            // What was played goes first, else what lies furthest ahead.
            let old = if self.frags.front().is_some_and(|f| f.end <= self.reading) { self.frags.pop_front() } else { self.frags.pop_back() };
            if let Some(old) = old {
                self.total = self.total.saturating_sub(old.file.len());
            }
        }
    }
}

impl Live {
    /// Like [`Live::default`], with a smaller buffer (tests).
    #[cfg(test)]
    fn with_limit(limit: usize) -> Live {
        let l = Live::default();
        l.lock().limit = limit;
        l
    }

    fn lock(&self) -> MutexGuard<'_, Data> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, bytes: impl ExactSizeIterator<Item = u8>) {
        let mut g = self.lock();
        if g.total + bytes.len() > MAX_FILE {
            return;
        }
        g.pushes += 1;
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

    /// `SourceBuffer.abort()`: a segment that is only partly there is dropped.
    pub fn abort(&self) {
        let mut g = self.lock();
        if g.raw {
            return;
        }
        let dropped = g.pending.len();
        g.total = g.total.saturating_sub(dropped);
        g.pending.clear();
        g.ftyp.clear();
        g.moof = None;
    }

    /// `SourceBuffer.timestampOffset`, for what is appended from now on.
    pub fn set_offset(&self, o: f64) {
        if o.is_finite() {
            self.lock().offset = o;
        }
    }

    /// `SourceBuffer.remove(start, end)`: the fragments that lie inside go.
    pub fn remove(&self, start: f64, end: f64) {
        let mut g = self.lock();
        let mut gone = 0;
        g.frags.retain(|f| {
            let inside = f.start >= start - 0.01 && f.end <= end + 0.01;
            if inside {
                gone += f.file.len();
            }
            !inside
        });
        g.total = g.total.saturating_sub(gone);
    }

    /// How often bytes were appended: tells a reader at the end that there is more, however soon the end was said
    /// again.
    pub(crate) fn pushes(&self) -> u64 {
        self.lock().pushes
    }

    /// No more bytes come.
    pub fn end(&self) {
        self.lock().ended = true;
        self.cv.notify_all();
    }

    /// Bytes come after all (appending to an ended `MediaSource` opens it again).
    pub fn reopen(&self) {
        self.lock().ended = false;
        self.cv.notify_all();
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.lock().ended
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

    /// The stretches of time the data covers (`SourceBuffer.buffered`).
    pub fn ranges(&self) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for f in &self.lock().frags {
            match out.last_mut() {
                Some(r) if f.start <= r.1 + 0.15 => r.1 = r.1.max(f.end),
                _ => out.push((f.start, f.end)),
            }
        }
        out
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

    /// The earliest fragment there is.
    pub(crate) fn first(&self) -> Option<Fragment> {
        self.lock().frags.front().cloned()
    }

    /// The fragment playback goes on with at `t`: the first that reaches past `t`, if it starts at about `t` or
    /// before (else there is a hole: wait for the data, unless none comes).
    pub(crate) fn at(&self, t: f64) -> Next {
        let mut g = self.lock();
        g.reading = t;
        if g.closed {
            return Next::End;
        }
        match g.frags.iter().find(|f| f.end > t + 0.01) {
            Some(f) if f.start <= t + GAP || g.ended => Next::Fragment(f.clone()),
            None if g.ended => Next::End,
            _ => Next::Wait,
        }
    }

    /// All bytes of a stream that is not mp4, once it has ended.
    pub(crate) fn whole(&self) -> Option<Arc<[u8]>> {
        let g = self.lock();
        g.raw.then(|| Arc::from(g.pending.as_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segments() -> Vec<Vec<u8>> {
        let d = std::fs::read(format!("{}/tests/data/test_long_v.mp4", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (mut init, mut frags, mut i) = (Vec::new(), Vec::<Vec<u8>>::new(), 0);
        while let Some((kind, _, n)) = box_at(&d[i..]) {
            match &kind {
                b"ftyp" | b"moov" => init.extend_from_slice(&d[i..i + n]),
                b"moof" => frags.push(d[i..i + n].to_vec()),
                b"mdat" => frags.last_mut().unwrap().extend_from_slice(&d[i..i + n]),
                _ => {}
            }
            i += n;
        }
        frags.insert(0, init);
        frags
    }

    fn append(l: &Live, b: &[u8]) {
        l.push(b.iter().copied());
    }

    fn rounded(l: &Live) -> Vec<(i64, i64)> {
        l.ranges().iter().map(|r| ((r.0 * 10.0).round() as i64, (r.1 * 10.0).round() as i64)).collect()
    }

    #[test]
    fn ranges_follow_time_whatever_the_order() {
        let s = segments();
        let l = Live::default();
        append(&l, &s[0]);
        append(&l, &s[5]);
        append(&l, &s[1]);
        append(&l, &s[2]);
        assert_eq!(rounded(&l), [(0, 20), (40, 50)]);
        // Appended again: it takes the place of the old one.
        append(&l, &s[1]);
        assert_eq!(rounded(&l), [(0, 20), (40, 50)]);
        assert_eq!(l.lock().frags.len(), 3);
        assert_eq!(l.buffered(), 5.0);
    }

    #[test]
    fn the_offset_moves_what_comes_after_it() {
        let s = segments();
        let l = Live::default();
        append(&l, &s[0]);
        l.set_offset(10.0);
        append(&l, &s[1]);
        assert_eq!(rounded(&l), [(100, 110)]);
    }

    #[test]
    fn remove_takes_the_fragments_inside() {
        let s = segments();
        let l = Live::default();
        for part in &s {
            append(&l, part);
        }
        l.remove(1.0, 3.0);
        assert_eq!(rounded(&l), [(0, 10), (30, 60)]);
        l.remove(0.0, f64::INFINITY);
        assert!(l.ranges().is_empty());
        assert_eq!(l.lock().total, 0);
    }

    #[test]
    fn a_full_buffer_lets_go_of_what_was_played_first() {
        let s = segments();
        let size = s[1].len() + s[0].len();
        let l = Live::with_limit(size * 3 + size / 2);
        append(&l, &s[0]);
        for k in 1..4 {
            append(&l, &s[k]);
        }
        // Reading at 1 s: the fragment behind it goes when the next one comes.
        let _ = l.at(1.0);
        append(&l, &s[4]);
        assert_eq!(rounded(&l), [(10, 40)]);
        assert!(l.lock().total <= size * 3 + size / 2);
    }

    #[test]
    fn abort_drops_only_the_part_that_is_not_whole() {
        let s = segments();
        let l = Live::default();
        append(&l, &s[0]);
        append(&l, &s[1]);
        append(&l, &s[2][..s[2].len() - 10]);
        l.abort();
        append(&l, &s[3]);
        assert_eq!(rounded(&l), [(0, 10), (20, 30)]);
    }
}

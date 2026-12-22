//! Container reading with symphonia: tracks, packets, seeking.

use std::io::Cursor;
use std::sync::Arc;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::video::well_known::{CODEC_ID_H264, CODEC_ID_VP8};
use symphonia::core::codecs::video::well_known::extra_data::VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG;
use symphonia::core::codecs::video::VideoCodecId;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use crate::live::{Fragment, Live, Next};

fn probe(bytes: Arc<[u8]>, ext: Option<&str>, mime: Option<&str>) -> Result<Box<dyn FormatReader>, String> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    if let Some(m) = mime {
        hint.mime_type(m);
    }
    symphonia::default::get_probe().probe(&hint, mss, FormatOptions::default().prebuild_seek_index(true), MetadataOptions::default()).map_err(|e| format!("unbekanntes Format: {e}"))
}

/// Which video codec a track has, with what its decoder needs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum VideoKind {
    /// `avcc`: the AVCDecoderConfigurationRecord.
    H264 { avcc: Vec<u8> },
    Vp8,
}

pub(crate) struct VideoTrack {
    pub id: u32,
    pub kind: VideoKind,
    pub width: u32,
    pub height: u32,
    pub time_base: TimeBase,
}

pub(crate) struct AudioTrack {
    pub id: u32,
    pub time_base: Option<TimeBase>,
}

/// A packet of one of the two tracks, with its presentation time in seconds.
pub(crate) enum Packet {
    Video { pts: f64, data: Box<[u8]> },
    Audio { pts: f64, packet: symphonia::core::packet::Packet },
    /// The pictures that follow need a decoder set up anew (another quality).
    Config(VideoKind),
    /// The same for the sound (read [`Demux::audio_params`] again).
    AudioConfig,
    /// A growing stream has nothing more yet.
    Wait,
}

/// Where a growing stream is read.
struct Feed {
    live: Arc<Live>,
    /// The time the reading has got to, and the initialisation segment of the fragment before.
    until: f64,
    init: u32,
    /// What the times in the current fragment count from (the reader starts every fragment at 0).
    video_at: f64,
    audio_at: f64,
    /// The current fragment was read to its end.
    spent: bool,
}

pub struct Demux {
    format: Box<dyn FormatReader>,
    /// What `format` reads: seeking starts from a new reader (the one of mp4 stops working after it hit the end).
    source: (Arc<[u8]>, Option<String>, Option<String>),
    /// A packet read ahead by a seek that scanned for its place.
    stash: Option<Packet>,
    /// Times of the video keyframes, once a seek needed them.
    keys: Option<Vec<f64>>,
    pub video: Option<VideoTrack>,
    pub audio: Option<AudioTrack>,
    /// Seconds; `NaN` when the container does not say.
    pub duration: f64,
    /// The sound comes from a second file (`MediaSource` with a buffer for each track): its reader, and the packet of
    /// each of the two read ahead so that they come out in time order.
    companion: Option<Box<Demux>>,
    ahead: [Option<Packet>; 2],
    done: [bool; 2],
    live: Option<Feed>,
}

fn secs(tb: Option<TimeBase>, ts: symphonia::core::units::Timestamp) -> f64 {
    tb.and_then(|tb| tb.calc_time(ts)).map_or(0.0, |t| t.as_secs_f64())
}

impl Demux {
    /// Reads the headers of `bytes`. `ext` is the file name extension, `mime` the type from the server: both only
    /// help to find the container.
    pub fn open(bytes: Arc<[u8]>, ext: Option<&str>, mime: Option<&str>) -> Result<Demux, String> {
        let format = probe(bytes.clone(), ext, mime)?;
        let mut video = None;
        let mut audio = None;
        let mut duration = f64::NAN;
        for t in format.tracks() {
            let Some(params) = &t.codec_params else { continue };
            let d = t.duration.and_then(|d| t.time_base.and_then(|tb| tb.calc_duration(d))).map(|t| t.as_secs_f64()).filter(|d| *d > 0.0);
            match params {
                CodecParameters::Video(v) if video.is_none() => {
                    let kind = match v.codec {
                        c if c == CODEC_ID_H264 => {
                            let avcc = v.extra_data.iter().find(|e| e.id == VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG).map(|e| e.data.to_vec());
                            match avcc {
                                Some(avcc) => VideoKind::H264 { avcc },
                                None => continue,
                            }
                        }
                        c if c == CODEC_ID_VP8 => VideoKind::Vp8,
                        _ => continue,
                    };
                    let Some(time_base) = t.time_base else { continue };
                    video = Some(VideoTrack { id: t.id, kind, width: v.width.unwrap_or(0) as u32, height: v.height.unwrap_or(0) as u32, time_base });
                    if let Some(d) = d {
                        duration = if duration.is_nan() { d } else { duration.max(d) };
                    }
                }
                CodecParameters::Audio(a) if audio.is_none() => {
                    if symphonia::default::get_codecs().make_audio_decoder(a, &Default::default()).is_err() {
                        continue;
                    }
                    audio = Some(AudioTrack { id: t.id, time_base: t.time_base });
                    if let Some(d) = d {
                        duration = if duration.is_nan() { d } else { duration.max(d) };
                    }
                }
                _ => {}
            }
        }
        if video.is_none() && audio.is_none() {
            return Err("kein unterstuetzter Video- oder Audio-Codec".into());
        }
        let mut d = Demux { format, source: (bytes.clone(), ext.map(str::to_owned), mime.map(str::to_owned)), stash: None, keys: None, video, audio, duration, companion: None, ahead: [None, None], done: [false; 2], live: None };
        if d.duration.is_nan() {
            // The container does not say how long it is: a second reader goes through the file once.
            if let Ok(format) = probe(bytes.clone(), ext, mime) {
                let mut scan = Demux { format, source: (bytes.clone(), None, None), stash: None, keys: None, video: d.video.as_ref().map(|v| VideoTrack { id: v.id, kind: v.kind.clone(), width: 0, height: 0, time_base: v.time_base }), audio: d.audio.as_ref().map(|a| AudioTrack { id: a.id, time_base: a.time_base }), duration: f64::NAN, companion: None, ahead: [None, None], done: [false; 2], live: None };
                d.duration = scan.scan_duration();
            }
        }
        Ok(d)
    }

    /// Reads a growing stream fragment by fragment; waits for the first.
    pub fn open_live(live: Arc<Live>) -> Result<Demux, String> {
        if !live.wait_ready(std::time::Duration::from_secs(120)) {
            return Err("no data appended".into());
        }
        if let Some(bytes) = live.whole() {
            return Demux::open(bytes, None, None);
        }
        let Some(f) = live.first() else { return Err("nothing appended".into()) };
        let mut d = Demux::open(f.file.clone(), Some("mp4"), None)?;
        d.duration = live.duration();
        d.live = Some(Feed { live, until: f.end, init: f.init, video_at: f.video_start, audio_at: f.audio_start, spent: false });
        Ok(d)
    }

    /// For a growing stream: how long it is by now.
    pub fn live_duration(&self) -> Option<f64> {
        let one = |d: &Demux| d.live.as_ref().map(|f| f.live.duration()).filter(|d| d.is_finite());
        let own = one(self);
        let other = self.companion.as_deref().and_then(one);
        match (own, other) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// For a growing stream: the fragment of the pictures has been read to its end, so no later picture can come
    /// before the ones the decoder still holds.
    pub fn pictures_spent(&self) -> bool {
        self.live.as_ref().is_some_and(|f| f.spent)
    }

    /// Data came after an end: both files are read on.
    pub fn resume(&mut self) {
        self.done = [false; 2];
    }

    /// For a growing stream: how often data was appended so far.
    pub fn live_pushes(&self) -> u64 {
        let one = |d: &Demux| d.live.as_ref().map_or(0, |f| f.live.pushes());
        one(self) + self.companion.as_deref().map_or(0, one)
    }

    /// For a growing stream: data may still come (again) after an end.
    pub fn live_open(&self) -> bool {
        let open = |d: &Demux| d.live.as_ref().is_some_and(|f| !f.live.is_ended());
        open(self) || self.companion.as_deref().is_some_and(open)
    }

    /// Goes on in fragment `f`. The new picture setup, and whether the sound's changed, if another initialisation
    /// segment came with another one.
    fn enter(&mut self, f: &Fragment) -> Result<(Option<VideoKind>, bool), String> {
        let (mut video, mut sound) = (None, false);
        let init = self.live.as_ref().map_or(0, |l| l.init);
        if f.init != init {
            let before = self.sound_setup();
            let new = Demux::open(f.file.clone(), Some("mp4"), None)?;
            if let (Some(a), Some(b)) = (&self.video, &new.video)
                && a.kind != b.kind
            {
                video = Some(b.kind.clone());
            }
            self.format = new.format;
            self.video = self.video.take().and(new.video);
            self.audio = self.audio.take().and(new.audio);
            sound = self.audio.is_some() && self.sound_setup() != before;
        } else {
            self.format = probe(f.file.clone(), Some("mp4"), None)?;
        }
        if let Some(l) = self.live.as_mut() {
            (l.init, l.until, l.video_at, l.audio_at, l.spent) = (f.init, l.until.max(f.end), f.video_start, f.audio_start, false);
        }
        Ok((video, sound))
    }

    /// What the sound decoder depends on.
    fn sound_setup(&self) -> Option<(Option<u32>, usize, Option<Box<[u8]>>)> {
        self.own_audio_params().map(|a| (a.sample_rate, a.channels.map_or(0, |c| c.count()), a.extra_data))
    }

    /// The picture of `video` and the sound of `audio`, two files (the buffers of a `MediaSource`). Whatever sound
    /// `video` has itself is ignored.
    pub fn open_pair(video: Arc<[u8]>, audio: Arc<[u8]>) -> Result<Demux, String> {
        Demux::join(Demux::open(video, None, None)?, Demux::open(audio, None, None)?)
    }

    pub fn join(mut d: Demux, a: Demux) -> Result<Demux, String> {
        if a.audio.is_none() {
            return Err("keine Tonspur im zweiten Puffer".into());
        }
        d.audio = None;
        if a.duration.is_finite() && (d.duration.is_nan() || a.duration > d.duration) {
            d.duration = a.duration;
        }
        d.companion = Some(Box::new(a));
        Ok(d)
    }

    /// The end of the last packet, found by reading the file through.
    fn scan_duration(&mut self) -> f64 {
        let mut last = 0.0f64;
        while let Ok(Some(p)) = self.format.next_packet() {
            let t = if Some(p.track_id) == self.video.as_ref().map(|v| v.id) {
                self.video.as_ref().map(|v| secs(Some(v.time_base), p.pts))
            } else if Some(p.track_id) == self.audio.as_ref().map(|a| a.id) {
                self.audio.as_ref().map(|a| secs(a.time_base, p.pts))
            } else {
                None
            };
            if let Some(t) = t {
                let d = secs(self.time_base_of(p.track_id), symphonia::core::units::Timestamp::new(p.dur.get() as i64));
                last = last.max(t + d);
            }
        }
        if last > 0.0 { last } else { f64::NAN }
    }

    fn time_base_of(&self, id: u32) -> Option<TimeBase> {
        self.video.as_ref().filter(|v| v.id == id).map(|v| v.time_base).or_else(|| self.audio.as_ref().filter(|a| a.id == id).and_then(|a| a.time_base))
    }

    pub fn audio_params(&self) -> Option<symphonia::core::codecs::audio::AudioCodecParameters> {
        if let Some(c) = &self.companion {
            return c.audio_params();
        }
        self.own_audio_params()
    }

    fn own_audio_params(&self) -> Option<symphonia::core::codecs::audio::AudioCodecParameters> {
        let id = self.audio.as_ref()?.id;
        match self.format.tracks().iter().find(|t| t.id == id)?.codec_params.as_ref()? {
            CodecParameters::Audio(a) => Some(a.clone()),
            _ => None,
        }
    }

    /// The next packet of the video or audio track; `Ok(None)` at the end.
    pub fn next(&mut self) -> Result<Option<Packet>, String> {
        if self.companion.is_some() {
            return self.next_pair();
        }
        self.next_single()
    }

    fn next_single(&mut self) -> Result<Option<Packet>, String> {
        if let Some(p) = self.stash.take() {
            return Ok(Some(p));
        }
        self.next_raw()
    }

    /// With two files: whichever of the next picture and the next sound is earlier.
    fn next_pair(&mut self) -> Result<Option<Packet>, String> {
        if self.ahead[0].is_none() && !self.done[0] {
            match self.next_single()? {
                Some(p @ (Packet::Wait | Packet::Config(_) | Packet::AudioConfig)) => return Ok(Some(p)),
                Some(p) => self.ahead[0] = Some(p),
                None => self.done[0] = true,
            }
        }
        if self.ahead[1].is_none() && !self.done[1] {
            match self.companion.as_mut().map_or(Ok(None), |c| c.next_single())? {
                Some(p @ (Packet::Wait | Packet::AudioConfig)) => return Ok(Some(p)),
                // The second file is the sound: a picture setup in it does not matter.
                Some(Packet::Config(_)) => return Ok(Some(Packet::Wait)),
                Some(p) => self.ahead[1] = Some(p),
                None => self.done[1] = true,
            }
        }
        let time = |p: &Option<Packet>| match p {
            Some(Packet::Video { pts, .. }) | Some(Packet::Audio { pts, .. }) => Some(*pts),
            _ => None,
        };
        let pick = match (time(&self.ahead[0]), time(&self.ahead[1])) {
            (Some(v), Some(a)) => if a < v { 1 } else { 0 },
            (Some(_), None) => 0,
            (None, Some(_)) => 1,
            (None, None) => return Ok(None),
        };
        Ok(self.ahead[pick].take())
    }

    fn next_raw(&mut self) -> Result<Option<Packet>, String> {
        loop {
            if self.live.as_ref().is_some_and(|f| f.spent) {
                let Some(feed) = self.live.as_mut() else { return Ok(None) };
                match feed.live.at(feed.until) {
                    Next::Fragment(f) => {
                        let (video, sound) = self.enter(&f)?;
                        if sound {
                            self.stash = Some(Packet::AudioConfig);
                        }
                        if let Some(kind) = video {
                            return Ok(Some(Packet::Config(kind)));
                        }
                        if let Some(p) = self.stash.take() {
                            return Ok(Some(p));
                        }
                    }
                    Next::Wait => return Ok(Some(Packet::Wait)),
                    Next::End => return Ok(None),
                }
            }
            let read = match self.format.next_packet() {
                Ok(p) => p,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => None,
                Err(Error::ResetRequired) => None,
                Err(e) => return Err(e.to_string()),
            };
            let Some(p) = read else {
                match self.live.as_mut() {
                    Some(f) => f.spent = true,
                    None => return Ok(None),
                }
                continue;
            };
            let (video_at, audio_at) = self.live.as_ref().map_or((0.0, 0.0), |f| (f.video_at, f.audio_at));
            if let Some(v) = self.video.as_ref().filter(|v| v.id == p.track_id) {
                return Ok(Some(Packet::Video { pts: video_at + secs(Some(v.time_base), p.pts), data: p.data }));
            }
            if let Some(a) = self.audio.as_ref().filter(|a| a.id == p.track_id) {
                return Ok(Some(Packet::Audio { pts: audio_at + secs(a.time_base, p.pts), packet: p }));
            }
        }
    }

    /// Moves the read position to (just before) `t` seconds; the time reading starts from is returned. Containers
    /// whose own seeking fails (the Matroska reader does not get past the first cluster of a file without cue
    /// points) are read through from the start: the keyframes are found once, and what comes before the last one
    /// before `t` is skipped without decoding.
    pub fn seek(&mut self, t: f64) -> Result<f64, String> {
        if let Some(c) = self.companion.as_mut() {
            c.seek(t)?;
            self.ahead = [None, None];
            self.done = [false; 2];
        }
        if self.live.is_some() {
            return self.seek_live(t);
        }
        self.format = probe(self.source.0.clone(), self.source.1.as_deref(), self.source.2.as_deref())?;
        self.stash = None;
        if t <= 0.0 {
            return Ok(0.0);
        }
        let time = Time::try_from_secs_f64(t).ok_or("bad time")?;
        let id = self.video.as_ref().map(|v| v.id).or_else(|| self.audio.as_ref().map(|a| a.id));
        if self.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: id }).is_ok() {
            return Ok(t);
        }
        self.format = probe(self.source.0.clone(), self.source.1.as_deref(), self.source.2.as_deref())?;
        if self.keys.is_none() {
            let mut keys = Vec::new();
            while let Some(p) = self.next_raw()? {
                if let (Packet::Video { pts, data }, Some(v)) = (&p, &self.video) {
                    if is_key(&v.kind, data) {
                        keys.push(*pts);
                    }
                }
            }
            self.keys = Some(keys);
            self.format = probe(self.source.0.clone(), self.source.1.as_deref(), self.source.2.as_deref())?;
        }
        let keys = self.keys.as_deref().unwrap_or(&[]);
        let from = if self.video.is_some() { keys.iter().rev().find(|&&k| k <= t + 0.0005).copied().or(keys.first().copied()).unwrap_or(0.0) } else { (t - 0.1).max(0.0) };
        while let Some(p) = self.next_raw()? {
            let (pts, video) = match &p {
                Packet::Video { pts, .. } => (*pts, true),
                Packet::Audio { pts, .. } => (*pts, false),
                _ => continue,
            };
            if pts >= from - 0.0005 && (video || self.video.is_none()) {
                self.stash = Some(p);
                break;
            }
        }
        Ok(from)
    }

    /// Fragments start with a keyframe: reading goes on with the one that holds `t`, once it is there. The time
    /// reading starts from is 0 so that the player never looks further back.
    fn seek_live(&mut self, t: f64) -> Result<f64, String> {
        self.stash = None;
        let Some(feed) = self.live.as_mut() else { return Ok(0.0) };
        let end = feed.live.buffered();
        // Past the end of an ended stream: the last fragment.
        feed.until = if feed.live.is_ended() && t >= end - 0.05 { (end - 0.05).max(0.0) } else { t.max(0.0) };
        feed.spent = true;
        Ok(0.0)
    }
}

fn is_key(kind: &VideoKind, sample: &[u8]) -> bool {
    crate::video::is_key_sample(kind, sample)
}

/// Whether `id` is a codec this crate decodes as video.
#[allow(dead_code)]
pub(crate) fn video_supported(id: VideoCodecId) -> bool {
    id == CODEC_ID_H264 || id == CODEC_ID_VP8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> Demux {
        let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).unwrap());
        Demux::open(bytes, name.rsplit('.').next(), None).unwrap()
    }

    /// (first video time, first audio time, video count, audio count) until the end.
    fn drain(d: &mut Demux) -> (Option<f64>, Option<f64>, usize, usize) {
        let (mut fv, mut fa, mut nv, mut na) = (None, None, 0, 0);
        loop {
            let p = match d.next() {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(e) => {
                    eprintln!("drain error after {nv} video, {na} audio packets: {e}");
                    break;
                }
            };
            match p {
                Packet::Video { pts, .. } => {
                    fv.get_or_insert(pts);
                    nv += 1;
                }
                Packet::Audio { pts, .. } => {
                    fa.get_or_insert(pts);
                    na += 1;
                }
                _ => {}
            }
        }
        (fv, fa, nv, na)
    }

    #[test]
    fn seeking_moves_both_tracks_and_works_after_the_end() {
        for name in ["test_h264_aac.mp4", "test_vp8_vorbis.webm"] {
            let mut d = open(name);
            assert!((d.duration - 2.0).abs() < 0.1, "{name}: {}", d.duration);
            let all = drain(&mut d);
            assert!(all.2 >= 49 && all.3 > 10, "{name}: {all:?}");
            d.seek(1.2).unwrap_or_else(|e| panic!("{name}: {e}"));
            let part = drain(&mut d);
            assert!(part.0.unwrap() > 0.5 && part.0.unwrap() < 1.3, "{name}: video after seek {part:?}");
            assert!(part.1.unwrap() > 0.5 && part.1.unwrap() < 1.3, "{name}: audio after seek {part:?}");
            // Back to the start after the end was read.
            d.seek(0.0).unwrap();
            let again = drain(&mut d);
            assert_eq!(again.2, all.2, "{name}: {again:?} vs {all:?}");
        }
    }
}


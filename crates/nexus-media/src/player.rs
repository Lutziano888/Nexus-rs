//! The player: a decoding thread and the clock the window thread reads.
//!
//! The thread fetches the file, reads it packet by packet, decodes video into [`Frame`]s (a short queue) and sound
//! into the audio queue of the output device. The window thread calls [`Player::poll`] about once per frame: it gets
//! the picture that is due and the events (`timeupdate`, `ended`, …) since the last call. With sound the clock is
//! what the device has played; without it the clock of the system.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::audio::{open_device, AudioDecoder, AudioMode, AudioShared, Converter};
use crate::demux::{Demux, Packet};
use crate::video::VideoDecoder;
use crate::{Frame, MAX_FILE, MAX_SIDE};

/// Gives the bytes of the file (and its MIME type, if known); runs on the thread of the player.
pub type Fetch = Box<dyn FnOnce() -> Result<(Arc<[u8]>, Option<String>), String> + Send>;

/// Opens the file or stream; runs on the thread of the player.
pub type Open = Box<dyn FnOnce() -> Result<Demux, String> + Send>;

/// Pictures decoded ahead of the clock.
const VIDEO_AHEAD: usize = 8;
/// Seconds of sound decoded ahead of the clock.
const AUDIO_AHEAD: f64 = 0.8;
/// `timeupdate` while playing.
const TIMEUPDATE_EVERY: Duration = Duration::from_millis(250);

/// What is known of the media once its headers are read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    /// Seconds; `NaN` while unknown.
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub has_video: bool,
    pub has_audio: bool,
}

/// The state the scripts see (`HTMLMediaElement` attributes).
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// 0 empty, 1 idle (loaded), 2 loading, 3 no source (failed).
    pub network_state: u8,
    /// 0 nothing, 1 metadata, 4 enough data.
    pub ready_state: u8,
    pub paused: bool,
    pub ended: bool,
    pub seeking: bool,
    pub current_time: f64,
    pub info: Info,
    pub volume: f64,
    pub muted: bool,
    pub looping: bool,
    pub rate: f64,
    /// `MediaError` code (2 network, 3 decode, 4 source not supported) and message.
    pub error: Option<(u8, String)>,
    /// A picture was handed out.
    pub has_frame: bool,
}

/// What [`Player::poll`] found.
#[derive(Default)]
pub struct Poll {
    /// The picture that is due, if it differs from the last one handed out.
    pub frame: Option<Frame>,
    /// The media time of `frame`, in seconds.
    pub frame_time: f64,
    /// How far behind the clock `frame` is, in seconds, and how many pictures were passed over for it.
    pub late: f64,
    pub skipped: u32,
    /// Seconds until the next decoded picture is due, while playing.
    pub next: Option<f64>,
    /// Event names (`"loadedmetadata"`, …) in order.
    pub events: Vec<&'static str>,
}

/// A picture taken out of the queue (see [`Viewer::take`]).
pub struct Due {
    /// Its media time, in seconds.
    pub time: f64,
    pub frame: Frame,
    /// How far behind the clock it is, in seconds, and how many pictures were passed over for it.
    pub late: f64,
    pub skipped: u32,
}

/// What a [`Viewer`] has to show next.
pub enum Next {
    /// The player is gone.
    Gone,
    /// Nothing changes by itself (paused, waiting for data, not loaded).
    Rest,
    /// It plays, but the next picture is not decoded yet.
    Behind,
    /// The picture at `time` (media time, in seconds), `wait` from now.
    Picture { time: f64, frame: Frame, wait: Duration },
}

/// Takes the pictures of a player on another thread, whatever the thread that has the [`Player`] is busy with; see
/// [`Player::view`].
#[derive(Clone)]
pub struct Viewer {
    s: Arc<Shared>,
}

impl Viewer {
    /// Whether the player is gone (the element plays something else by now).
    pub fn gone(&self) -> bool {
        lock(&self.s).quit
    }

    /// The pictures come from [`Player::poll`] again.
    pub fn leave(&self) {
        lock(&self.s).viewed = false;
    }

    /// The picture to show next, without taking it.
    pub fn next(&self) -> Next {
        let g = lock(&self.s);
        if g.quit {
            return Next::Gone;
        }
        let pos = g.pos();
        let first = g.vq.iter().take_while(|(t, _)| g.is_due(*t, pos)).last().or_else(|| g.vq.front());
        match first {
            Some((t, f)) if g.is_due(*t, pos) => Next::Picture { time: *t, frame: f.clone(), wait: Duration::ZERO },
            _ if !g.running() => Next::Rest,
            None => Next::Behind,
            Some((t, f)) => Next::Picture { time: *t, frame: f.clone(), wait: Duration::from_secs_f64(((t - EARLY - pos) / g.rate).clamp(0.0, 1.0)) },
        }
    }

    /// Takes the picture at `time`, which [`Viewer::next`] gave, and those before it out of the queue. `None` if it is
    /// not there any more (the player was sent somewhere else).
    pub fn take(&self, time: f64) -> Option<Due> {
        let mut g = lock(&self.s);
        let at = g.vq.iter().position(|(t, _)| *t == time)?;
        let late = (g.pos() - time).max(0.0);
        let (time, frame) = g.vq.drain(..=at).last()?;
        g.shown = true;
        Some(Due { time, frame, late, skipped: at as u32 })
    }
}

/// A picture is shown this much before its time (in seconds) rather than a turn later.
const EARLY: f64 = 0.002;

#[derive(PartialEq)]
enum Load {
    Loading,
    Ready,
    Failed,
}

struct Inner {
    load: Load,
    info: Info,
    ready_state: u8,
    paused: bool,
    ended: bool,
    seeking: bool,
    /// The position when nothing runs, and the base of the system clock.
    paused_pos: f64,
    wall_since: Option<Instant>,
    volume: f64,
    muted: bool,
    looping: bool,
    rate: f64,
    vq: VecDeque<(f64, Frame)>,
    /// A picture was handed out (the first one is shown at once, whatever its time).
    shown: bool,
    /// A [`Viewer`] takes the pictures, [`Player::poll`] leaves them.
    viewed: bool,
    /// The decoder is at the end of the file with nothing left to decode.
    eof: bool,
    seek_to: Option<f64>,
    /// Counts the requests to seek; the thread finishes only the latest one.
    seek_ser: u64,
    events: Vec<&'static str>,
    error: Option<(u8, String)>,
    audio: Option<Arc<AudioShared>>,
    audio_done: bool,
    last_tu: Instant,
    playing_sent: bool,
    /// A growing stream ran dry: the clock stands until data comes.
    starved: bool,
    quit: bool,
}

struct Shared {
    m: Mutex<Inner>,
    cv: Condvar,
}

pub struct Player {
    s: Arc<Shared>,
}

fn lock(s: &Shared) -> MutexGuard<'_, Inner> {
    s.m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    /// The time the clock gives now.
    fn pos(&self) -> f64 {
        let dur = self.info.duration;
        let clamp = |t: f64| if dur.is_finite() { t.min(dur).max(0.0) } else { t.max(0.0) };
        if self.seeking {
            return self.paused_pos;
        }
        if !self.running() {
            return self.paused_pos;
        }
        if let Some(a) = self.audio.as_ref().filter(|_| !self.audio_done) {
            return a.clock().map_or(self.paused_pos, clamp);
        }
        match self.wall_since {
            Some(t) => clamp(self.paused_pos + t.elapsed().as_secs_f64() * self.rate),
            None => self.paused_pos,
        }
    }

    fn running(&self) -> bool {
        !self.paused && !self.ended && self.load == Load::Ready && self.ready_state >= 3 && !self.seeking && !self.starved
    }

    /// Freezes the position and starts or stops the clocks as the state says.
    fn rebase(&mut self) {
        let p = self.pos();
        self.paused_pos = p;
        self.wall_since = self.running().then(Instant::now);
        if let Some(a) = &self.audio {
            a.playing.store(self.running() && !self.audio_done, Ordering::Relaxed);
        }
    }

    fn is_due(&self, t: f64, pos: f64) -> bool {
        t <= pos + EARLY || !self.shown
    }

    /// Takes the picture due at `pos` out of the queue: the latest whose time has come.
    fn take_due(&mut self, pos: f64) -> Option<Due> {
        let mut due = None;
        let mut skipped = 0;
        while let Some(&(t, _)) = self.vq.front() {
            if !self.is_due(t, pos) {
                break;
            }
            skipped += u32::from(due.is_some());
            due = self.vq.pop_front();
            self.shown = true;
        }
        due.map(|(time, frame)| Due { time, frame, late: (pos - time).max(0.0), skipped })
    }

    fn emit(&mut self, e: &'static str) {
        self.events.push(e);
    }

    /// Asks the thread to move to `t` (already clamped).
    fn request_seek(&mut self, t: f64) {
        self.paused_pos = t;
        self.ended = false;
        self.seek_ser += 1;
        self.seek_to = Some(t);
        if self.load == Load::Ready {
            self.seeking = true;
            self.vq.clear();
            self.emit("seeking");
        }
        self.rebase();
    }

    fn fail(&mut self, code: u8, msg: String) {
        self.load = Load::Failed;
        self.error = Some((code, msg));
        self.emit("error");
    }
}

impl Player {
    /// Starts the thread; `fetch` gives the bytes. `ext` is the file name extension (a hint for the container).
    pub fn start(fetch: Fetch, ext: Option<String>, audio: AudioMode, volume: f64, muted: bool, looping: bool) -> Player {
        let open: Open = Box::new(move || {
            let (bytes, mime) = fetch().map_err(|e| format!("\0{e}"))?;
            if bytes.len() > MAX_FILE {
                return Err("Datei zu gross".into());
            }
            Demux::open(bytes, ext.as_deref(), mime.as_deref())
        });
        Player::spawn(open, audio, volume, muted, looping)
    }

    /// Like [`Player::start`] for growing streams (`MediaSource`): `open` gives the reader.
    pub fn start_with(open: Open, audio: AudioMode, volume: f64, muted: bool, looping: bool) -> Player {
        Player::spawn(open, audio, volume, muted, looping)
    }

    fn spawn(open: Open, audio: AudioMode, volume: f64, muted: bool, looping: bool) -> Player {
        let inner = Inner {
            load: Load::Loading,
            info: Info { duration: f64::NAN, ..Info::default() },
            ready_state: 0,
            paused: true,
            ended: false,
            seeking: false,
            paused_pos: 0.0,
            wall_since: None,
            volume: volume.clamp(0.0, 1.0),
            muted,
            looping,
            rate: 1.0,
            vq: VecDeque::new(),
            shown: false,
            viewed: false,
            eof: false,
            seek_to: None,
            seek_ser: 0,
            events: vec!["loadstart"],
            error: None,
            audio: None,
            audio_done: false,
            last_tu: Instant::now(),
            playing_sent: false,
            starved: false,
            quit: false,
        };
        let s = Arc::new(Shared { m: Mutex::new(inner), cv: Condvar::new() });
        let t = s.clone();
        let spawned = std::thread::Builder::new().name("media".into()).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&t, open, audio)));
            if r.is_err() {
                lock(&t).fail(3, "Interner Fehler im Decoder".into());
            }
        });
        if spawned.is_err() {
            lock(&s).fail(2, "Thread nicht startbar".into());
        }
        Player { s }
    }

    pub fn play(&self) {
        let mut g = lock(&self.s);
        if g.load == Load::Failed || !g.paused {
            return;
        }
        let again = g.ended && !g.looping;
        g.ended = false;
        g.paused = false;
        g.playing_sent = false;
        g.emit("play");
        if again {
            g.request_seek(0.0);
        }
        g.rebase();
        self.s.cv.notify_all();
    }

    pub fn pause(&self) {
        let mut g = lock(&self.s);
        if g.paused {
            return;
        }
        g.rebase();
        g.paused = true;
        g.rebase();
        g.emit("timeupdate");
        g.emit("pause");
    }

    /// Moves the position to `t` seconds (clamped to the duration).
    pub fn seek(&self, t: f64) {
        let mut g = lock(&self.s);
        if g.load == Load::Failed || !t.is_finite() {
            return;
        }
        let t = if g.info.duration.is_finite() { t.clamp(0.0, g.info.duration) } else { t.max(0.0) };
        g.request_seek(t);
        self.s.cv.notify_all();
    }

    pub fn set_volume(&self, v: f64) {
        let mut g = lock(&self.s);
        let v = v.clamp(0.0, 1.0);
        if v != g.volume {
            g.volume = v;
            g.emit("volumechange");
        }
        if let Some(a) = &g.audio {
            a.set_gain(g.volume, g.muted);
        }
    }

    pub fn set_muted(&self, m: bool) {
        let mut g = lock(&self.s);
        if m != g.muted {
            g.muted = m;
            g.emit("volumechange");
        }
        if let Some(a) = &g.audio {
            a.set_gain(g.volume, g.muted);
        }
    }

    pub fn set_loop(&self, l: bool) {
        lock(&self.s).looping = l;
    }

    /// Stored and reported; sound plays at its own speed (see the notes of the crate).
    pub fn set_rate(&self, r: f64) {
        let mut g = lock(&self.s);
        if r.is_finite() && r > 0.0 && r != g.rate {
            g.rebase();
            g.rate = r.clamp(0.0625, 16.0);
            g.rebase();
            g.emit("ratechange");
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let g = lock(&self.s);
        Snapshot {
            network_state: match g.load {
                Load::Loading => 2,
                Load::Ready => 1,
                Load::Failed => 3,
            },
            // (A growing stream that ran dry has the current picture only.)
            ready_state: if g.starved && g.ready_state >= 3 { 2 } else { g.ready_state },
            paused: g.paused,
            ended: g.ended,
            seeking: g.seeking,
            current_time: g.pos(),
            info: g.info,
            volume: g.volume,
            muted: g.muted,
            looping: g.looping,
            rate: g.rate,
            error: g.error.clone(),
            has_frame: g.shown,
        }
    }

    /// Whether the picture or the clock changes by itself (the window keeps polling while this holds).
    pub fn busy(&self) -> bool {
        let g = lock(&self.s);
        g.load == Load::Loading || g.seeking || (!g.paused && !g.ended) || !g.events.is_empty()
    }

    /// Whether pictures follow each other now: it plays and the first one was handed out.
    pub fn shows_pictures(&self) -> bool {
        let g = lock(&self.s);
        g.running() && g.shown && g.info.has_video
    }

    /// [`Player::poll`] leaves the pictures to the viewer returned until that says [`Viewer::leave`]; it still gives the
    /// events. (Pictures nobody takes hold up the end of the video.)
    pub fn view(&self) -> Viewer {
        lock(&self.s).viewed = true;
        Viewer { s: self.s.clone() }
    }

    /// The picture that is due and the events since the last call.
    pub fn poll(&self) -> Poll {
        let mut g = lock(&self.s);
        let mut out = Poll::default();
        if g.load == Load::Ready {
            // The sound ran out before the picture does: the system clock takes over.
            if let Some(a) = g.audio.clone() {
                if g.running() && !g.audio_done && g.eof && a.queued_secs() <= 0.0 && a.clock().is_some() {
                    let end = a.clock().unwrap_or(0.0);
                    g.paused_pos = end;
                    g.audio_done = true;
                    g.rebase();
                }
            }
            let pos = g.pos();
            if !g.viewed {
                if let Some(due) = g.take_due(pos) {
                    (out.late, out.skipped, out.frame_time) = (due.late, due.skipped, due.time);
                    out.frame = Some(due.frame);
                }
                if g.running() && g.rate > 0.0 {
                    out.next = g.vq.front().map(|(t, _)| ((t - EARLY - pos) / g.rate).max(0.0));
                }
            }
            if g.running() && !g.playing_sent {
                g.playing_sent = true;
                g.emit("playing");
            }
            if g.running() && g.last_tu.elapsed() >= TIMEUPDATE_EVERY {
                g.last_tu = Instant::now();
                g.emit("timeupdate");
            }
            // The end: nothing left to decode or show, and the clock is there.
            if g.running() && g.eof && g.vq.is_empty() && g.audio.as_ref().is_none_or(|a| g.audio_done || a.queued_secs() <= 0.0) {
                let end = if g.info.duration.is_finite() { g.info.duration } else { pos };
                if pos >= end - 0.03 {
                    if g.looping {
                        g.eof = false;
                        g.request_seek(0.0);
                        self.s.cv.notify_all();
                    } else {
                        g.paused_pos = end;
                        g.paused = true;
                        g.ended = true;
                        g.rebase();
                        g.emit("timeupdate");
                        g.emit("pause");
                        g.emit("ended");
                    }
                }
            }
        }
        out.events = std::mem::take(&mut g.events);
        out
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        lock(&self.s).quit = true;
        self.s.cv.notify_all();
    }
}

/// What the thread keeps while it works.
struct Work {
    demux: Demux,
    vdec: Option<VideoDecoder>,
    adec: Option<AudioDecoder>,
    conv: Option<Converter>,
    audio: Option<Arc<AudioShared>>,
    _device: Option<crate::audio::AudioOut>,
    /// After a seek: drop video until a keyframe, then until `v_until`; hold the last picture before it.
    need_key: bool,
    v_until: Option<f64>,
    v_pre: Option<(f64, Frame)>,
    /// Where the demuxer was put by the last seek, and how far back the keyframe search goes.
    seek_t0: f64,
    seek_back: f64,
    seek_target: f64,
    a_until: Option<f64>,
    /// The seek the thread works on: its number, and whether it is not done yet.
    ser: u64,
    active: bool,
    v_eof: bool,
    a_eof: bool,
    bad: u32,
    /// The end of what was read so far.
    max_t: f64,
    /// Appends to a growing stream when it was last read.
    read_pushes: u64,
    /// Growing streams: the time of the last picture queued and the end of the last sound, so that what a page
    /// appends again is not played twice.
    v_last: f64,
    a_end: f64,
}

fn run(s: &Arc<Shared>, open: Open, mode: AudioMode) {
    let demux = match open() {
        Ok(d) => d,
        Err(e) => {
            // A leading NUL marks a failed fetch (network), else the file is not supported.
            match e.strip_prefix('\0') {
                Some(e) => lock(s).fail(2, e.to_owned()),
                None => lock(s).fail(4, e),
            }
            return;
        }
    };
    let vdec = match demux.video.as_ref().map(|v| VideoDecoder::new(&v.kind)) {
        Some(Ok(d)) => Some(d),
        Some(Err(e)) => {
            lock(s).fail(4, e);
            return;
        }
        None => None,
    };
    let adec = demux.audio_params().and_then(|p| AudioDecoder::new(&p).ok());
    let device = if adec.is_some() && mode == AudioMode::Device { open_device() } else { None };
    let audio = device.as_ref().map(|d| d.shared.clone());
    let conv = audio.as_ref().map(|a| {
        let q = a.queue_format();
        Converter::new(q.0, q.1)
    });
    let (w, h) = demux.video.as_ref().map_or((0, 0), |v| (v.width, v.height));
    if w > MAX_SIDE || h > MAX_SIDE {
        lock(s).fail(4, "Bild zu gross".into());
        return;
    }
    {
        let mut g = lock(s);
        g.info = Info { duration: demux.duration, width: w, height: h, has_video: vdec.is_some(), has_audio: adec.is_some() };
        g.load = Load::Ready;
        g.ready_state = 1;
        g.audio = audio.clone();
        if let Some(a) = &g.audio {
            a.set_gain(g.volume, g.muted);
        }
        g.emit("durationchange");
        g.emit("loadedmetadata");
        // A position set before the file was known.
        if let Some(t) = g.seek_to {
            g.seeking = true;
            g.emit("seeking");
            g.paused_pos = t;
        }
    }
    let mut w = Work {
        demux,
        vdec,
        adec,
        conv,
        audio,
        _device: device,
        need_key: false,
        v_until: None,
        v_pre: None,
        seek_t0: 0.0,
        seek_back: 0.0,
        seek_target: 0.0,
        a_until: None,
        ser: 0,
        active: false,
        v_eof: false,
        a_eof: false,
        bad: 0,
        max_t: 0.0,
        read_pushes: 0,
        v_last: f64::NEG_INFINITY,
        a_end: f64::NEG_INFINITY,
    };
    w.v_eof = w.vdec.is_none();
    w.a_eof = w.adec.is_none();
    loop {
        let live = w.demux.is_live().then(|| (w.demux.live_duration(), w.demux.live_open()));
        let mut resume = false;
        let (seek, need) = {
            let mut g = lock(s);
            if g.quit {
                return;
            }
            if let Some((duration, open)) = live {
                // Data after `endOfStream`: read on.
                if g.eof && (open || w.demux.live_pushes() != w.read_pushes) {
                    g.eof = false;
                    g.ended = false;
                    w.v_eof = w.vdec.is_none();
                    w.a_eof = w.adec.is_none();
                    resume = true;
                }
                if let Some(d) = duration.filter(|d| !g.eof && *d != g.info.duration) {
                    g.info.duration = d;
                    g.emit("durationchange");
                }
            }
            let seek = g.seek_to.take();
            if seek.is_some() {
                w.ser = g.seek_ser;
            }
            let need_v = !w.v_eof && g.vq.len() < VIDEO_AHEAD;
            let need_a = !w.a_eof && w.audio.as_ref().is_none_or(|a| a.queued_secs() < AUDIO_AHEAD) && w.audio.is_some();
            // Without a device the sound is read (to keep the file moving) but not kept: it is never needed.
            let need_a = need_a || (!w.a_eof && w.audio.is_none() && w.vdec.is_none());
            let need = seek.is_none() && (need_v || need_a);
            if seek.is_none() && !need {
                let (g2, _) = s.cv.wait_timeout(g, Duration::from_millis(15)).unwrap_or_else(|e| e.into_inner());
                drop(g2);
                continue;
            }
            (seek, need)
        };
        if resume {
            w.demux.resume();
        }
        if let Some(t) = seek {
            w.restart(s, t, 0.0);
            continue;
        }
        if need {
            w.step(s);
        }
    }
}

impl Work {
    /// Seeks the demuxer to `t - back` and clears everything decoded.
    fn restart(&mut self, s: &Arc<Shared>, target: f64, back: f64) {
        self.seek_target = target;
        self.seek_back = back;
        self.seek_t0 = (target - back).max(0.0);
        if let Ok(from) = self.demux.seek(self.seek_t0) {
            self.seek_t0 = from;
        }
        if let (Some(v), Some(vt)) = (self.vdec.as_mut(), self.demux.video.as_ref()) {
            v.reset(&vt.kind);
        }
        if let Some(a) = self.adec.as_mut() {
            a.reset();
        }
        if let Some(c) = self.conv.as_mut() {
            c.reset();
        }
        if let Some(a) = &self.audio {
            a.reset();
        }
        self.need_key = self.vdec.is_some();
        self.v_until = Some(target);
        self.a_until = Some(target);
        self.v_pre = None;
        self.v_last = f64::NEG_INFINITY;
        self.a_end = f64::NEG_INFINITY;
        self.v_eof = self.vdec.is_none();
        self.a_eof = self.adec.is_none();
        self.active = true;
        let mut g = lock(s);
        g.vq.clear();
        g.eof = false;
        g.starved = false;
        g.audio_done = false;
        if self.vdec.is_none() {
            // Sound only: the seek is done.
            self.active = false;
            g.seeking = self.ser != g.seek_ser;
            g.paused_pos = target;
            g.emit("timeupdate");
            g.emit("seeked");
            g.rebase();
        }
    }

    /// Reads and decodes one packet.
    fn step(&mut self, s: &Arc<Shared>) {
        // What was appended before this read: more after it means the end it may find is not the end.
        self.read_pushes = self.demux.live_pushes();
        let next = self.demux.next();
        if self.demux.is_live() {
            let waiting = matches!(next, Ok(Some(Packet::Wait)));
            // Nothing more comes for now: what the decoder holds back for reordering is shown.
            if waiting && self.demux.pictures_spent() {
                let mut tail = Vec::new();
                if let Some(v) = self.vdec.as_mut() {
                    v.finish(&mut tail);
                }
                self.push_frames(s, tail);
            }
            self.starve(s, waiting);
        }
        match next {
            Ok(None) | Err(_) => self.finish(s),
            Ok(Some(Packet::Video { pts, data })) => {
                self.max_t = self.max_t.max(pts + 0.04);
                self.video(s, pts, &data);
            }
            Ok(Some(Packet::Audio { pts, packet })) => {
                self.max_t = self.max_t.max(pts);
                self.audio(s, pts, &packet);
            }
            Ok(Some(Packet::Config(kind))) => {
                if self.vdec.is_some() {
                    // The pictures the old decoder still holds come first.
                    let mut tail = Vec::new();
                    if let Some(v) = self.vdec.as_mut() {
                        v.finish(&mut tail);
                        v.reset(&kind);
                    }
                    self.push_frames(s, tail);
                    self.need_key = true;
                    self.seek_t0 = 0.0;
                }
            }
            Ok(Some(Packet::AudioConfig)) => {
                if let Some(a) = self.demux.audio_params().and_then(|p| AudioDecoder::new(&p).ok()) {
                    self.adec = Some(a);
                }
            }
            Ok(Some(Packet::Wait)) => std::thread::sleep(Duration::from_millis(10)),
        }
    }

    /// A growing stream that has nothing more: once all that was decoded is played, the clock stops (`waiting`),
    /// and goes on when data comes.
    fn starve(&mut self, s: &Arc<Shared>, waiting: bool) {
        let mut g = lock(s);
        // Sound without a device is read without regard to the clock: it runs dry when the clock gets there.
        let played = self.vdec.is_some() || self.audio.is_some() || g.pos() >= self.max_t - 0.05;
        let dry = waiting && played && g.vq.is_empty() && self.audio.as_ref().is_none_or(|a| a.queued_secs() <= 0.0);
        if dry == g.starved || (!dry && waiting) {
            return;
        }
        g.rebase();
        g.starved = dry;
        g.rebase();
        // A seek into data that is not there yet waits too, even before the first picture was ready.
        if dry && (g.ready_state >= 3 || g.seeking) {
            g.playing_sent = false;
            g.emit("waiting");
        } else if !dry && g.ready_state >= 3 {
            g.emit("canplay");
        }
    }

    fn finish(&mut self, s: &Arc<Shared>) {
        // The end came while looking for a keyframe after a seek: look further back.
        if self.need_key && self.seek_t0 > 0.0 {
            let (t, back) = (self.seek_target, (self.seek_back * 2.0).max(2.0));
            self.restart(s, t, back);
            return;
        }
        let mut tail = Vec::new();
        if let Some(v) = self.vdec.as_mut() {
            v.finish(&mut tail);
        }
        self.v_eof = true;
        self.a_eof = true;
        self.push_frames(s, tail);
        let mut g = lock(s);
        g.starved = false;
        // The page may have announced more than it appended.
        if self.demux.is_live() && self.max_t > 0.0 && !(g.info.duration <= self.max_t + 0.5) {
            g.info.duration = self.max_t;
            g.emit("durationchange");
        }
        if let Some((t, f)) = self.v_pre.take() {
            g.vq.push_back((t, f));
        }
        if g.ready_state < 3 {
            // A file with no picture or sound that could be decoded.
            if !g.shown && g.vq.is_empty() && (self.vdec.is_some() || self.adec.is_some()) && g.info.has_video {
                g.fail(3, "Keine Bilder dekodierbar".into());
                return;
            }
            self.ready(&mut g);
        }
        self.seek_done(&mut g);
        g.eof = true;
        g.rebase();
    }

    /// A picture (or the end) came after a seek: the seek is over, unless a newer request came in meanwhile.
    fn seek_done(&mut self, g: &mut Inner) {
        if !self.active {
            return;
        }
        self.active = false;
        if g.seek_ser != self.ser {
            return;
        }
        g.seeking = false;
        g.paused_pos = self.seek_target;
        g.emit("timeupdate");
        g.emit("seeked");
        g.rebase();
    }

    fn ready(&self, g: &mut Inner) {
        if g.ready_state >= 3 {
            return;
        }
        g.ready_state = 4;
        g.emit("loadeddata");
        g.emit("canplay");
        g.emit("canplaythrough");
        g.rebase();
    }

    fn video(&mut self, s: &Arc<Shared>, pts: f64, data: &[u8]) {
        let Some(dec) = self.vdec.as_mut() else { return };
        if self.need_key {
            if !dec.is_key(data) {
                return;
            }
            // The first keyframe came later than the target: look further back (unless that is the start).
            if pts > self.seek_target + 0.001 && self.seek_t0 > 0.0 {
                let back = (self.seek_back * 2.0).max(2.0);
                let t = self.seek_target;
                self.restart(s, t, back);
                return;
            }
            self.need_key = false;
        }
        let mut out = Vec::new();
        match dec.decode(pts, data, &mut out) {
            Ok(()) => self.bad = 0,
            Err(_) => {
                self.bad += 1;
                // A stream the decoder cannot follow (needs a keyframe again): drop until the next one.
                if self.bad >= 3 {
                    self.need_key = true;
                    self.seek_t0 = 0.0;
                }
            }
        }
        self.push_frames(s, out);
    }

    /// Frames come out in display order: those before the seek target are dropped except the last.
    fn push_frames(&mut self, s: &Arc<Shared>, frames: Vec<(f64, Frame)>) {
        if frames.is_empty() {
            return;
        }
        let mut g = lock(s);
        let live = self.demux.is_live();
        for (t, f) in frames {
            if live {
                if t <= self.v_last + 0.001 {
                    continue;
                }
                self.v_last = t;
                // Another quality: the picture has another size.
                if (f.width, f.height) != (g.info.width, g.info.height) && g.info.width > 0 {
                    (g.info.width, g.info.height) = (f.width, f.height);
                    g.emit("resize");
                }
            }
            if let Some(until) = self.v_until {
                if t < until - 0.0005 {
                    self.v_pre = Some((t, f));
                    continue;
                }
                self.v_until = None;
                if let Some(p) = self.v_pre.take() {
                    g.vq.push_back(p);
                }
            }
            if g.info.width == 0 || g.info.height == 0 {
                g.info.width = f.width;
                g.info.height = f.height;
            }
            g.vq.push_back((t, f));
        }
        if !g.vq.is_empty() {
            if g.ready_state < 3 {
                self.ready(&mut g);
            }
            self.seek_done(&mut g);
        }
    }

    fn audio(&mut self, s: &Arc<Shared>, pts: f64, packet: &symphonia::core::packet::Packet) {
        let (Some(dec), Some(out), Some(conv)) = (self.adec.as_mut(), self.audio.clone(), self.conv.as_mut()) else { return };
        // While the keyframe search of a seek runs the sound is not wanted.
        let Ok((samples, rate, ch)) = dec.decode(packet) else { return };
        let frames = samples.len() / ch.max(1);
        if frames == 0 || rate == 0 {
            return;
        }
        let end = pts + frames as f64 / rate as f64;
        if self.demux.is_live() {
            if end <= self.a_end + 0.005 {
                return;
            }
            self.a_end = end;
        }
        let mut start = pts;
        let mut data = samples;
        if let Some(until) = self.a_until {
            if end <= until {
                return;
            }
            if pts < until {
                let skip = ((until - pts) * rate as f64) as usize;
                data = &samples[skip.min(frames) * ch..];
                start = until;
            }
            self.a_until = None;
        }
        let mut conv_out = Vec::with_capacity(data.len() * 2);
        conv.push(data, rate, ch, &mut conv_out);
        out.push(start, &conv_out);
        let mut g = lock(s);
        if !g.info.has_video && g.ready_state < 3 {
            self.ready(&mut g);
        }
    }
}

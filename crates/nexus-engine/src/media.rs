//! The `<video>` and `<audio>` elements of one page: a [`nexus_media::Player`] per element, the answers the scripts
//! get through `__media` (see `vmdom.js`), the pictures and events the window picks up each frame ([`MediaHub::tick`])
//! and the clicks on the controls.
//!
//! An element gets its player from a script (`play()`, `src = …`, `new Audio(url)`) or from the document itself
//! ([`MediaHub::scan`]: a `<video src>` that no script touched is loaded, too).

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nexus_dom::{Document, NodeId};
use nexus_image::Bitmap;
use nexus_js::MediaHost;
use nexus_layout::{ImageState, ImageStates};
use nexus_media::{can_play_type, AudioMode, Fetch, Player, MAX_FILE, Demux, Live, Open};
use nexus_paint::{media_hit, MediaHit, MediaView};
use url::Url;

/// How often [`MediaHub::scan`] looks at the document at most.
const SCAN_EVERY: Duration = Duration::from_millis(250);
/// The controls are painted again for a new time at most this often (a new display list each time).
const CONTROLS_EVERY: Duration = Duration::from_millis(200);
/// At most this many players per page.
const MAX_PLAYERS: usize = 16;

/// Where the files come from; the same rules as for images (`file:` only for a page loaded from a file).
pub use crate::image_service::ImageSource;

struct Slot {
    player: Player,
    url: String,
    /// The key of the picture in the window's bitmap cache.
    key: Arc<str>,
    /// The picture size the layout was told about.
    size: Option<(u32, u32)>,
    /// The `src` (and first `<source src>`) written in the document when the document was scanned.
    written: Option<String>,
    /// The element has `controls` (seen by the last scan).
    controls: bool,
    /// Whether a script made it (and it may live without being in the document: `new Audio()`).
    from_script: bool,
    /// It was in the document at some scan: once it leaves, the player goes.
    was_attached: bool,
    /// What the controls showed the last time they were painted.
    shown: Cell<Option<MediaView>>,
    /// The `MediaSource` this element plays (`blob:nexus-mse/<id>`), .
    mse: Option<u32>,
}

/// The streams of a `MediaSource`, one for each `SourceBuffer`, shared with the thread of the player.
#[derive(Default)]
struct MseData {
    /// The stream and whether it is one of pictures.
    bufs: Vec<(Arc<Live>, bool)>,
    ended: bool,
    closed: bool,
    /// `MediaSource.duration`, also for buffers added after it was set.
    duration: Option<f64>,
}

struct Mse {
    shared: Arc<(Mutex<MseData>, Condvar)>,
}

impl Mse {
    fn new() -> Mse {
        Mse { shared: Arc::new((Mutex::new(MseData::default()), Condvar::new())) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MseData> {
        self.shared.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The stream of buffer number `bi`.
    fn buf(&self, bi: &str) -> Option<Arc<Live>> {
        bi.parse::<usize>().ok().and_then(|i| self.lock().bufs.get(i).map(|b| b.0.clone()))
    }
}

/// The stretches every buffer covers.
fn intersect(all: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    let Some((first, rest)) = all.split_first() else { return Vec::new() };
    let mut out = first.clone();
    for other in rest {
        let mut next = Vec::new();
        for a in &out {
            for b in other {
                let (s, e) = (a.0.max(b.0), a.1.min(b.1));
                if e > s {
                    next.push((s, e));
                }
            }
        }
        out = next;
    }
    out
}

impl Drop for Mse {
    fn drop(&mut self) {
        let mut g = self.lock();
        g.closed = true;
        g.bufs.iter().for_each(|(l, _)| l.close());
        self.shared.1.notify_all();
    }
}

/// Opens the streams of a `MediaSource`, once every buffer got its initialisation and first fragment.
fn mse_open(shared: Arc<(Mutex<MseData>, Condvar)>) -> Open {
    Box::new(move || {
        let (lock, cv) = &*shared;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let start = Instant::now();
        while !g.closed && !g.ended && (g.bufs.is_empty() || !g.bufs.iter().all(|(l, _)| l.ready())) {
            if start.elapsed() > Duration::from_secs(120) {
                return Err("\0no data appended".to_owned());
            }
            g = cv.wait_timeout(g, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
        }
        if g.closed {
            return Err("\0closed".to_owned());
        }
        let video = g.bufs.iter().find(|b| b.1).map(|b| b.0.clone());
        let audio = g.bufs.iter().find(|b| !b.1).map(|b| b.0.clone());
        drop(g);
        match (video, audio) {
            (Some(v), Some(a)) => Demux::join(Demux::open_live(v)?, Demux::open_live(a)?),
            (Some(one), None) | (None, Some(one)) => Demux::open_live(one),
            (None, None) => Err("nothing appended".to_owned()),
        }
    })
}

/// What [`MediaHub::tick`] found; the window applies it.
#[derive(Default)]
pub struct MediaTick {
    /// New pictures: the bitmap cache key and the bitmap.
    pub frames: Vec<(Arc<str>, Bitmap)>,
    /// Events for the elements: node index and event name.
    pub events: Vec<(usize, &'static str)>,
    /// The size of a video became known or changed (or an element went): lay out again.
    pub relayout: bool,
    /// The controls show something else: paint the display list again.
    pub repaint: bool,
    /// Something is playing or loading: call again soon.
    pub busy: bool,
    /// Until the next picture of a playing video is due, if one is decoded already.
    pub next: Option<Duration>,
}

pub struct MediaHub {
    source: ImageSource,
    /// Makes the keys of this page's pictures unique across pages.
    page: u64,
    slots: HashMap<usize, Slot>,
    last_scan: Option<Instant>,
    last_controls: Option<Instant>,
    mse: HashMap<u32, Mse>,
    next_mse: u32,
    /// Set when a script loaded or removed a player: the size of a video may need to go (or be told) to the layout.
    layout_dirty: bool,
}

impl MediaHub {
    pub fn new(page: u64) -> MediaHub {
        MediaHub { source: ImageSource::default(), page, slots: HashMap::new(), mse: HashMap::new(), next_mse: 1, last_scan: None, last_controls: None, layout_dirty: false }
    }

    pub fn set_source(&mut self, source: ImageSource) {
        self.source = source;
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Something is playing or loading, or events wait.
    pub fn busy(&self) -> bool {
        self.slots.values().any(|s| s.player.busy())
    }

    fn start(&mut self, node: usize, url: &str, volume: f64, muted: bool, looping: bool, autoplay: bool, from_script: bool) {
        self.slots.remove(&node);
        if self.slots.len() >= MAX_PLAYERS {
            return;
        }
        let Ok(parsed) = Url::parse(url) else { return };
        let mse_id = url.strip_prefix("blob:nexus-mse/").and_then(|i| i.parse::<u32>().ok());
        let player = match mse_id {
            Some(id) => {
                let Some(m) = self.mse.get(&id) else { return };
                Player::start_with(mse_open(m.shared.clone()), AudioMode::Device, volume, muted, looping)
            }
            None => {
                let ext = Path::new(parsed.path()).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                let source = self.source.clone();
                let fetch: Fetch = Box::new(move || fetch_media(&parsed, &source));
                Player::start(fetch, ext, AudioMode::Device, volume, muted, looping)
            }
        };
        // A page may start sound by itself only when it is muted.
        if autoplay && muted {
            player.play();
        }
        let key: Arc<str> = Arc::from(format!("video:{}:{}", self.page, node));
        self.slots.insert(
            node,
            Slot {
                player,
                url: url.to_owned(),
                key,
                size: None,
                written: None,
                controls: false,
                from_script,
                was_attached: false,
                shown: Cell::new(None),
                mse: mse_id,
            },
        );
        self.layout_dirty = true;
    }

    fn state(&self, node: usize) -> String {
        let Some(s) = self.slots.get(&node) else { return String::new() };
        let n = s.player.snapshot();
        let b = |v: bool| if v { 1 } else { 0 };
        let (code, msg) = n.error.clone().unwrap_or((0, String::new()));
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            b(n.paused),
            b(n.ended),
            b(n.seeking),
            n.current_time,
            n.info.duration,
            n.ready_state,
            n.network_state,
            n.info.width,
            n.info.height,
            n.volume,
            b(n.muted),
            b(n.looping),
            n.rate,
            code,
            msg.replace('|', "/")
        )
    }

    /// The url the document names for `node` (`src`, else the first `<source>` of a type that can play).
    fn written_source(doc: &Document, base: Option<&Url>, node: NodeId) -> Option<(String, String)> {
        let resolve = |raw: &str| -> Option<String> {
            let raw = raw.trim();
            if raw.is_empty() {
                return None;
            }
            let mut url = match base {
                Some(b) => b.join(raw).ok()?,
                None => Url::parse(raw).ok()?,
            };
            url.set_fragment(None);
            Some(url.to_string())
        };
        if let Some(raw) = doc.attr(node, "src").filter(|s| !s.trim().is_empty()) {
            return resolve(raw).map(|u| (raw.to_owned(), u));
        }
        for c in doc.descendants(node) {
            if doc.local_name(c) != Some("source") || doc.node(c).parent != Some(node) {
                continue;
            }
            let Some(raw) = doc.attr(c, "src").filter(|s| !s.trim().is_empty()) else { continue };
            if doc.attr(c, "type").is_some_and(|t| can_play_type(t).is_empty()) {
                continue;
            }
            return resolve(raw).map(|u| (raw.to_owned(), u));
        }
        None
    }

    /// Looks at the `<video>`/`<audio>` elements of the document: new ones with a source start loading, ones whose
    /// source changed load again, ones that left the document stop. Throttled; `force` skips that.
    pub fn scan(&mut self, doc: &Document, base: Option<&Url>, force: bool) {
        if !force && self.last_scan.is_some_and(|t| t.elapsed() < SCAN_EVERY) {
            return;
        }
        self.last_scan = Some(Instant::now());
        let mut attached = Vec::new();
        for n in doc.descendants_deep(doc.root()) {
            if matches!(doc.local_name(n), Some("video" | "audio")) {
                attached.push(n);
            }
        }
        let mut seen = Vec::new();
        for n in attached {
            let i = n.index();
            seen.push(i);
            let controls = doc.attr(n, "controls").is_some();
            let written = Self::written_source(doc, base, n);
            match self.slots.get_mut(&i) {
                Some(slot) => {
                    slot.was_attached = true;
                    slot.controls = controls;
                    let raw = written.as_ref().map(|(r, _)| r.clone());
                    if slot.written.is_none() && slot.from_script {
                        // The scripts loaded it: take what the document says now as the state to compare with.
                        slot.written = raw;
                        continue;
                    }
                    if slot.written == raw {
                        continue;
                    }
                    match written {
                        Some((raw, url)) if slot.url != url => {
                            let (vol, muted, looping) = {
                                let n = slot.player.snapshot();
                                (n.volume, n.muted, n.looping)
                            };
                            let autoplay = doc.attr(n, "autoplay").is_some();
                            self.start(i, &url, vol, muted, looping, autoplay, false);
                            if let Some(s) = self.slots.get_mut(&i) {
                                s.written = Some(raw);
                                s.was_attached = true;
                                s.controls = controls;
                            }
                        }
                        Some((raw, _)) => slot.written = Some(raw),
                        None => {
                            self.slots.remove(&i);
                            self.layout_dirty = true;
                        }
                    }
                }
                None => {
                    let Some((raw, url)) = written else { continue };
                    let muted = doc.attr(n, "muted").is_some();
                    let looping = doc.attr(n, "loop").is_some();
                    let autoplay = doc.attr(n, "autoplay").is_some();
                    self.start(i, &url, 1.0, muted, looping, autoplay, false);
                    if let Some(s) = self.slots.get_mut(&i) {
                        s.written = Some(raw);
                        s.was_attached = true;
                        s.controls = controls;
                    }
                }
            }
        }
        // Players of elements that were in the document and are not any more.
        let gone: Vec<usize> = self.slots.iter().filter(|(i, s)| s.was_attached && !seen.contains(i)).map(|(i, _)| *i).collect();
        for i in gone {
            self.slots.remove(&i);
            self.layout_dirty = true;
        }
    }

    /// The pictures and events that are due now.
    pub fn tick(&mut self) -> MediaTick {
        let mut out = MediaTick::default();
        let now = Instant::now();
        let controls_due = self.last_controls.is_none_or(|t| now.duration_since(t) >= CONTROLS_EVERY);
        let mut controls_painted = false;
        for (&node, slot) in &mut self.slots {
            let poll = slot.player.poll();
            if let Some(frame) = poll.frame
                && let Some(bitmap) = Bitmap::new_opaque(frame.width, frame.height, frame.rgba.clone())
            {
                crate::perf(now, format_args!("media: picture {:.3} late {:.1} ms skipped {}", poll.frame_time, poll.late * 1000.0, poll.skipped));
                out.frames.push((slot.key.clone(), bitmap));
            }
            for e in poll.events {
                out.events.push((node, e));
            }
            let snap = slot.player.snapshot();
            let size = (snap.info.has_video && snap.info.width > 0 && snap.info.height > 0).then_some((snap.info.width, snap.info.height));
            if size != slot.size && size.is_some() {
                slot.size = size;
                out.relayout = true;
            }
            if slot.controls {
                let view = view_of(&slot.player);
                let shown = slot.shown.get();
                let changed = match shown {
                    None => true,
                    Some(old) => {
                        let flags = (old.paused, old.ended, old.muted, old.loading, old.failed) != (view.paused, view.ended, view.muted, view.loading, view.failed);
                        let moved = quantize(old.time) != quantize(view.time) || old.duration.to_bits() != view.duration.to_bits() || old.volume != view.volume;
                        flags || (moved && controls_due)
                    }
                };
                if changed {
                    out.repaint = true;
                    controls_painted = true;
                }
            }
            out.busy |= slot.player.busy();
            if let Some(next) = poll.next.filter(|n| n.is_finite()) {
                let next = Duration::from_secs_f64(next.clamp(0.0, 1.0));
                out.next = Some(out.next.map_or(next, |d| d.min(next)));
            }
        }
        if controls_painted {
            self.last_controls = Some(now);
        }
        if std::mem::take(&mut self.layout_dirty) {
            out.relayout = true;
        }
        out
    }

    /// The video whose pictures follow each other now and the key of its picture; `None` if there is none, or several.
    pub fn moving(&self) -> Option<Arc<str>> {
        let mut playing = self.slots.values().filter(|s| s.size.is_some() && s.player.shows_pictures());
        playing.next().filter(|_| playing.next().is_none()).map(|s| s.key.clone())
    }

    /// The pictures of the video `key` go to the viewer returned, no longer to [`MediaHub::tick`]; those of every other
    /// video (with `None`: of all) come from there.
    pub fn give_view(&mut self, key: Option<&str>) -> Option<nexus_media::Viewer> {
        let mut viewer = None;
        for slot in self.slots.values() {
            let on = key == Some(&*slot.key);
            let v = slot.player.view(on);
            viewer = if on { Some(v) } else { viewer };
        }
        viewer
    }

    /// The layout states of the videos whose size is known (their pictures are painted as images of `key`).
    pub fn extend_states(&self, states: &mut ImageStates) {
        for (&node, slot) in &self.slots {
            if let Some((width, height)) = slot.size {
                states.insert(NodeId::from_index(node), ImageState::Ready { key: slot.key.clone(), width, height, density: 1.0 });
            }
        }
    }

    /// What the controls of `node` show now; remembers it as what is painted.
    pub fn view(&self, node: NodeId) -> Option<MediaView> {
        let slot = self.slots.get(&node.index())?;
        let view = view_of(&slot.player);
        slot.shown.set(Some(view));
        Some(view)
    }

    /// Whether `node` has a player.
    pub fn has(&self, node: NodeId) -> bool {
        self.slots.contains_key(&node.index())
    }

    /// A click at (`x`, `y`) in the content box `content` of the element `node`; true if the click was for the
    /// player (its controls or, with controls, its picture).
    pub fn click(&mut self, node: NodeId, content: nexus_layout::Rect, x: f32, y: f32) -> bool {
        let Some(slot) = self.slots.get(&node.index()) else { return false };
        if !slot.controls {
            return false;
        }
        let snap = slot.player.snapshot();
        match media_hit(content, true, x, y) {
            MediaHit::Surface | MediaHit::Play => {
                if snap.paused || snap.ended {
                    slot.player.play();
                } else {
                    slot.player.pause();
                }
            }
            MediaHit::Seek(frac) => {
                if snap.info.duration.is_finite() {
                    slot.player.seek(f64::from(frac.clamp(0.0, 1.0)) * snap.info.duration);
                }
            }
            MediaHit::Mute => slot.player.set_muted(!snap.muted),
            MediaHit::Bar => {}
        }
        true
    }
}

impl MediaHub {
    /// [`MediaHost::call`] without the trait in scope (for tests).
    pub fn call_host(&mut self, node: usize, op: &str, arg: &str) -> String {
        MediaHost::call(self, node, op, arg)
    }
}

impl MediaHub {
    /// The `MediaSource` calls: `arg` is the id, then (split by tabs) what `op` needs.
    fn mse_call(&mut self, op: &str, arg: &str) -> String {
        let mut p = arg.splitn(2, '\t');
        let (Some(id), rest) = (p.next().and_then(|i| i.parse::<u32>().ok()), p.next().unwrap_or("")) else { return String::new() };
        // Detached from its element: the buffers go; attaching it again starts empty.
        if op == "mse_reset" {
            if let Some(m) = self.mse.get_mut(&id) {
                *m = Mse::new();
            }
            return String::new();
        }
        let Some(m) = self.mse.get(&id) else { return if op == "mse_buffered" { "0".to_owned() } else { String::new() } };
        match op {
            "mse_buf" => {
                // The MIME type of a new `SourceBuffer`: its number.
                let mut g = m.lock();
                let live = Arc::new(Live::default());
                if let Some(d) = g.duration {
                    live.set_duration(d);
                }
                g.bufs.push((live, rest.trim_start().starts_with("video/")));
                return (g.bufs.len() - 1).to_string();
            }
            "mse_append" => {
                // The buffer number, a tab, the bytes as a string of code points 0 to 255.
                let Some((bi, data)) = rest.split_once('\t') else { return String::new() };
                if let Some(live) = m.buf(bi) {
                    live.push(data.chars().map(|c| c as u32 as u8).collect::<Vec<_>>().into_iter());
                }
            }
            "mse_abort" => {
                if let Some(live) = m.buf(rest) {
                    live.abort();
                }
            }
            "mse_offset" => {
                if let Some((bi, o)) = rest.split_once('\t')
                    && let (Some(live), Ok(o)) = (m.buf(bi), o.parse::<f64>())
                {
                    live.set_offset(o);
                }
            }
            "mse_remove" => {
                let mut p = rest.split('\t');
                if let (Some(live), Some(Ok(start)), Some(end)) = (p.next().and_then(|i| m.buf(i)), p.next().map(str::parse::<f64>), p.next()) {
                    // `Infinity` as the scripts write it.
                    let end = if end == "Infinity" { f64::INFINITY } else { end.parse().unwrap_or(start) };
                    live.remove(start, end);
                }
            }
            "mse_end" | "mse_reopen" => {
                let ended = op == "mse_end";
                let mut g = m.lock();
                g.ended = ended;
                g.bufs.iter().for_each(|(l, _)| if ended { l.end() } else { l.reopen() });
            }
            "mse_buffered" => {
                // Seconds that every buffer reaches (0 before the first fragment).
                let d = m.lock().bufs.iter().map(|(l, _)| l.buffered()).fold(f64::INFINITY, f64::min);
                return if d.is_finite() { d.to_string() } else { "0".to_owned() };
            }
            "mse_ranges" => {
                // Of buffer `rest`, or (without one) what all of them cover: `start:end`, split by commas.
                let ranges = if rest.is_empty() {
                    let lives: Vec<_> = m.lock().bufs.iter().map(|(l, _)| l.clone()).collect();
                    intersect(&lives.iter().map(|l| l.ranges()).collect::<Vec<_>>())
                } else {
                    m.buf(rest).map(|l| l.ranges()).unwrap_or_default()
                };
                return ranges.iter().map(|(s, e)| format!("{s}:{e}")).collect::<Vec<_>>().join(",");
            }
            "mse_duration" => {
                let Ok(d) = rest.parse::<f64>() else { return String::new() };
                let mut g = m.lock();
                g.duration = (d.is_finite() && d > 0.0).then_some(d);
                g.bufs.iter().for_each(|(l, _)| l.set_duration(d));
            }
            _ => {}
        }
        m.shared.1.notify_all();
        String::new()
    }
}

impl MediaHost for MediaHub {
    fn append(&mut self, arg: &str, bytes: Vec<u8>) {
        let Some((id, bi)) = arg.split_once('\t') else { return };
        if let Some(live) = id.parse().ok().and_then(|id: u32| self.mse.get(&id)).and_then(|m| m.buf(bi)) {
            live.push(bytes.into_iter());
        }
    }

    fn call(&mut self, node: usize, op: &str, arg: &str) -> String {
        match op {
            "can" => return can_play_type(arg).to_owned(),
            "mse_new" => {
                let id = self.next_mse;
                self.next_mse += 1;
                self.mse.insert(id, Mse::new());
                return id.to_string();
            }
            _ if op.starts_with("mse_") => return self.mse_call(op, arg),
            "state" => return self.state(node),
            "load" => {
                let mut p = arg.split('\t');
                let url = p.next().unwrap_or("");
                let volume = p.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0).clamp(0.0, 1.0);
                let muted = p.next() == Some("1");
                let looping = p.next() == Some("1");
                let autoplay = p.next() == Some("1");
                // The document already started this very file (`scan`): the script takes over that player.
                if let Some(slot) = self.slots.get_mut(&node) {
                    if slot.url == url {
                        slot.from_script = true;
                        return String::new();
                    }
                }
                self.start(node, url, volume, muted, looping, autoplay, true);
                return String::new();
            }
            "unload" => {
                if self.slots.remove(&node).is_some() {
                    self.layout_dirty = true;
                }
                return String::new();
            }
            _ => {}
        }
        let Some(slot) = self.slots.get(&node) else { return String::new() };
        let num = || arg.parse::<f64>().ok();
        match op {
            "play" => slot.player.play(),
            "pause" => slot.player.pause(),
            "seek" => {
                if let Some(t) = num() {
                    slot.player.seek(t.max(0.0));
                }
            }
            "volume" => {
                if let Some(v) = num() {
                    slot.player.set_volume(v);
                }
            }
            "muted" => slot.player.set_muted(arg == "1"),
            "loop" => slot.player.set_loop(arg == "1"),
            "rate" => {
                if let Some(r) = num() {
                    slot.player.set_rate(r);
                }
            }
            _ => {}
        }
        String::new()
    }
}

/// Lets go of the media host of this thread (the page that had it is closing: its players stop when it drops).
pub fn release_media_host() {
    nexus_js::set_media_host(None);
}

/// The time rounded to a quarter second: the controls change at that pace.
fn quantize(t: f64) -> i64 {
    if t.is_finite() { (t * 4.0).floor() as i64 } else { -1 }
}

fn view_of(player: &Player) -> MediaView {
    let n = player.snapshot();
    MediaView {
        paused: n.paused,
        ended: n.ended,
        time: n.current_time,
        duration: n.info.duration,
        volume: n.volume,
        muted: n.muted,
        loading: n.network_state == 2,
        failed: n.error.is_some(),
    }
}

/// The bytes of `url` and their content type; `file:` only when the page came from a file, `http(s)` from the
/// corpus (never the network then) or over the client.
fn fetch_media(url: &Url, source: &ImageSource) -> Result<(Arc<[u8]>, Option<String>), String> {
    let read = |path: &Path| -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        std::fs::File::open(path).and_then(|f| f.take(MAX_FILE as u64 + 1).read_to_end(&mut out)).map_err(|e| e.to_string())?;
        if out.len() > MAX_FILE {
            return Err("file too large".to_owned());
        }
        Ok(out)
    };
    match url.scheme() {
        "file" if source.files => {
            let path = url.to_file_path().map_err(|()| "bad file URL".to_owned())?;
            Ok((read(&path)?.into(), None))
        }
        "http" | "https" => match (&source.corpus, &source.client) {
            (Some(corpus), _) => {
                let path = corpus.path(url).ok_or_else(|| "not in the corpus".to_owned())?;
                Ok((read(path)?.into(), None))
            }
            (None, Some(client)) => {
                let (body, mime) = client.fetch_media(url, MAX_FILE as u64).map_err(|e| e.to_string())?;
                Ok((body.into(), mime))
            }
            (None, None) => Err("no network".to_owned()),
        },
        other => Err(format!("scheme {other} not allowed")),
    }
}

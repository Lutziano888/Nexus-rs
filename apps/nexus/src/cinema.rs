//! Shows the pictures of a playing video from a thread of its own.
//!
//! The window's thread runs the scripts, lays out and paints; a page can keep it busy for hundreds of milliseconds, and
//! a video that waits for it stands still meanwhile. So the window's thread only says where the video is and what lies
//! over it ([`VideoPlace`]), each time it draws; the thread here scales every picture ahead of its time and puts it
//! into the window when that has come. Where a video cannot be shown that way, the page is painted for every picture as
//! for any other change.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nexus_engine::{NextPicture, VideoFrame, Viewer};
use nexus_image::Bitmap;
use nexus_paint::{VideoPicture, VideoPlace};
use nexus_sys::WindowPainter;

/// Looks again at least this often whether the clock still runs as expected (it follows the sound).
const LOOK: Duration = Duration::from_millis(5);
/// While nothing moves.
const REST: Duration = Duration::from_millis(100);

/// The video on show.
struct Show {
    key: Arc<str>,
    /// Different for every video that was put on show.
    number: u64,
    viewer: Viewer,
    place: Arc<VideoPlace>,
    /// The first row of the page area in the window.
    below: u32,
    /// The picture in the window, as decoded and as scaled.
    bitmap: Bitmap,
    picture: VideoPicture,
    /// The window changed: nothing goes there before the window's thread has drawn.
    held: bool,
}

#[derive(Default)]
struct State {
    show: Option<Show>,
    shows: u64,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    news: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// See the module; dropping it ends the thread.
pub struct Cinema {
    shared: Arc<Shared>,
}

/// While it lives, no picture goes into the window: the window's thread draws there itself.
pub struct Stage<'a> {
    state: MutexGuard<'a, State>,
}

impl Cinema {
    /// `None` where no other thread can draw in the window.
    pub fn new(window: isize) -> Option<Cinema> {
        let window = WindowPainter::new(window)?;
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        std::thread::Builder::new().name("video".into()).spawn(move || run(&own, window)).ok()?;
        Some(Cinema { shared })
    }

    /// The video whose pictures are shown. (`None` too if its element plays something else by now: that has the same key.)
    pub fn key(&self) -> Option<Arc<str>> {
        self.shared.lock().show.as_ref().filter(|s| !s.viewer.gone()).map(|s| s.key.clone())
    }

    /// Shows the pictures of `viewer` from now on, once [`Stage::set`] was called; `bitmap` is the one in the window.
    pub fn open(&self, key: Arc<str>, viewer: Viewer, place: Arc<VideoPlace>, bitmap: Bitmap) {
        let mut state = self.shared.lock();
        state.shows += 1;
        let number = state.shows;
        if let Some(old) = state.show.take() {
            old.viewer.leave();
        }
        state.show = Some(Show { key, number, viewer, place, below: 0, bitmap, picture: VideoPicture::default(), held: true });
    }

    /// Shows no video any more: its pictures come from its player again. Returns the key and the picture in the window, unless its element plays something else
    /// by now.
    pub fn close(&self) -> Option<(Arc<str>, Bitmap)> {
        self.shared.lock().show.take().filter(|s| !s.viewer.gone()).map(|s| {
            s.viewer.leave();
            (s.key, s.bitmap)
        })
    }

    /// The picture in the window and its key.
    pub fn current(&self) -> Option<(Arc<str>, Bitmap)> {
        self.shared.lock().show.as_ref().filter(|s| !s.viewer.gone()).map(|s| (s.key.clone(), s.bitmap.clone()))
    }

    /// The window changed: no picture before the next [`Stage::set`].
    pub fn hold(&self) {
        if let Some(show) = &mut self.shared.lock().show {
            show.held = true;
        }
    }

    /// Before the window's thread draws in the window.
    pub fn stage(&self) -> Stage<'_> {
        Stage { state: self.shared.lock() }
    }

    /// Something may have changed (a click on play): has the thread look.
    pub fn look(&self) {
        self.shared.news.notify_all();
    }
}

impl Drop for Cinema {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.news.notify_all();
    }
}

impl Stage<'_> {
    /// The video is at `place` now, below the first `below` rows of the window. Writes the rows `rows` of its picture
    /// into the pixels of the page area, `width` per row.
    pub fn set(&mut self, place: &Arc<VideoPlace>, below: u32, page: &mut [u32], width: u32, rows: &[(u32, u32)]) {
        let Some(show) = &mut self.state.show else { return };
        if !Arc::ptr_eq(place, &show.place) {
            show.place = place.clone();
        }
        show.below = below;
        show.held = false;
        if !show.picture.fits(&place.cut) {
            show.picture.take(&show.bitmap, &place.cut);
        }
        for &rows in rows {
            place.put(&show.picture, page, width, rows);
        }
    }
}

/// A picture scaled before its time.
#[derive(Default)]
struct Ready {
    /// Which video and which of its pictures.
    of: Option<(u64, f64)>,
    picture: VideoPicture,
}

fn bitmap(frame: VideoFrame) -> Option<Bitmap> {
    Bitmap::new_opaque(frame.width, frame.height, frame.rgba)
}

fn run(shared: &Shared, window: WindowPainter) {
    nexus_sys::prefer_this_thread();
    let mut ready = Ready::default();
    loop {
        let mut state = shared.lock();
        if state.closed {
            return;
        }
        let Some(show) = state.show.as_mut() else {
            drop(shared.news.wait_timeout(state, Duration::from_millis(200)));
            continue;
        };
        let (time, frame, wait) = match show.viewer.next() {
            NextPicture::Picture { time, frame, wait } => (time, frame, wait),
            NextPicture::Behind => {
                drop(state);
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            NextPicture::Rest | NextPicture::Gone => {
                drop(shared.news.wait_timeout(state, REST));
                continue;
            }
        };
        if show.held {
            // Nobody sees them (a minimized window), but the video goes on to its end.
            if wait.is_zero() && let Some(bitmap) = show.viewer.take(time).and_then(|due| bitmap(due.frame)) {
                show.bitmap = bitmap;
                show.picture = VideoPicture::default();
            }
            drop(state);
            std::thread::sleep(wait.clamp(Duration::from_millis(1), LOOK));
            continue;
        }
        // The one that is ready is shown even if the one after it is due by now: who scales slower than the pictures
        // follow each other would never show any otherwise.
        let has = ready.of.filter(|&(number, t)| number == show.number && t <= time && (t == time || wait.is_zero()) && ready.picture.fits(&show.place.cut));
        let Some((_, time)) = has else {
            let (number, place) = (show.number, show.place.clone());
            drop(state);
            let t = Instant::now();
            ready.of = Some((number, time));
            if let Some(bitmap) = bitmap(frame) {
                ready.picture.take(&bitmap, &place.cut);
            }
            nexus_engine::perf(t, format_args!("video: scale"));
            continue;
        };
        if !wait.is_zero() {
            drop(state);
            // (Waiting for a condition would only end with the next tick of the system's clock.)
            std::thread::sleep(wait.min(LOOK));
            continue;
        }
        ready.of = None;
        let Some(due) = show.viewer.take(time) else { continue };
        let Some(bitmap) = bitmap(due.frame) else { continue };
        show.bitmap = bitmap;
        std::mem::swap(&mut show.picture, &mut ready.picture);
        let t = Instant::now();
        let below = show.below;
        let place = show.place.clone();
        place.show(&mut show.picture, |pixels, stride, [x0, y0, x1, y1]| window.put(pixels, stride, [x0, below + y0, x1 - x0, y1 - y0]));
        nexus_engine::perf(t, format_args!("video: picture {:.3} late {:.1} ms skipped {}", due.time, due.late * 1000.0, due.skipped));
    }
}

//! Scrolls the page from a thread of its own.
//!
//! The window's thread runs the scripts, lays out and paints; a page can keep it busy for hundreds of milliseconds. A
//! page that glides (the wheel) would stand still meanwhile, or, if the glide goes first, its scripts would: they load
//! what comes into sight. So for as long as a page glides, the thread here has its [`Frame`]: it moves it with the beat
//! of the screen, paints what comes into sight and puts it into the window. The window's thread only tells it what
//! changed ([`Ride::show`], [`Ride::picture`], [`Ride::wheel`]), and takes the frame back ([`Ride::land`]) when the page
//! rests or something has to be drawn that this thread knows nothing of.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nexus_engine::Scroll;
use nexus_image::{Bitmap, DecodedCache};
use nexus_paint::{DisplayList, Frame};
use nexus_sys::{Beat, WindowPainter};
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};

/// The longest step of a glide, in seconds: after a hitch it goes on where it was.
const LONGEST_STEP: f32 = 0.05;

/// So long after a picture was begun rows are painted ahead: with the last of them it must be ready before the next one,
/// 6 ms later on the fastest common screens.
const AHEAD: Duration = Duration::from_millis(4);
/// How often the window's thread is to look for the wheel while the page stands still.
const LOOK: Duration = Duration::from_millis(8);
/// So many rows at a time.
const ROWS_AHEAD: u32 = 16;

/// All it takes to paint the page.
pub struct Job {
    pub frame: Frame,
    pub list: Arc<DisplayList>,
    pub fonts: Arc<Fonts>,
    pub bitmaps: DecodedCache,
    pub scroll: Scroll,
    /// The first row of the page area in the window.
    pub below: u32,
    /// Called over and over during the ride: has the window's thread look for turns of the wheel though it is busy, and
    /// say them with [`Wheel::turn`].
    pub look: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Turns of the wheel for a ride, from whoever hears of them before the window does.
#[derive(Clone)]
pub struct Wheel {
    news: Sender<News>,
    said: Arc<AtomicU64>,
}

impl Wheel {
    pub fn turn(&self, dy: f32) {
        self.said.fetch_add(1, Ordering::SeqCst);
        let _ = self.news.send(News::Wheel(dy));
    }
}

/// What the window's thread has to say.
enum News {
    Start(Box<Job>),
    Wheel(f32),
    /// Another list, the rows it paints differently (see [`DisplayList::changed_rows`]), the heights of the content and
    /// of the view.
    Show { list: Arc<DisplayList>, rows: Option<Vec<(f32, f32)>>, fonts: Arc<Fonts>, extent: (f32, f32) },
    Picture(Arc<str>, Bitmap),
    Land(Sender<Box<Job>>),
}

/// Where the page is, for the window's thread.
#[derive(Clone, Copy)]
struct View {
    scroll: Scroll,
    /// How many news of this ride the thread had heard by then.
    heard: u64,
}

fn lock(view: &Mutex<View>) -> MutexGuard<'_, View> {
    view.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread; dropping it ends it.
pub struct Rider {
    news: Sender<News>,
    view: Arc<Mutex<View>>,
}

impl Rider {
    /// `None` where no other thread can draw in the window.
    pub fn new(window: isize, beat: Option<Arc<Beat>>) -> Option<Rider> {
        let window = WindowPainter::new(window)?;
        Rider::with(beat, move |pixels, width, [x, y, w, h]| {
            window.put(pixels, width, [x, y, w, h]);
        })
    }

    /// `put` gets the pixels to show (0RGB words, so many from row to row) and where they belong in the window.
    fn with(beat: Option<Arc<Beat>>, put: impl FnMut(&[u32], usize, [u32; 4]) + Send + 'static) -> Option<Rider> {
        let (news, heard) = channel();
        let view = Arc::new(Mutex::new(View { scroll: Scroll::new(), heard: 0 }));
        let own = view.clone();
        std::thread::Builder::new().name("scroll".into()).spawn(move || run(&heard, &own, beat.as_deref(), put)).ok()?;
        Some(Rider { news, view })
    }

    /// The page of `job` glides on by itself from now on.
    pub fn start(&self, job: Job) -> Ride {
        *lock(&self.view) = View { scroll: job.scroll, heard: 0 };
        let area = (job.below, job.frame.width(), job.frame.height());
        let ride = Ride { news: self.news.clone(), view: self.view.clone(), sent: job.list.clone(), said: Arc::new(AtomicU64::new(1)), area, landed: false };
        let _ = self.news.send(News::Start(Box::new(job)));
        ride
    }
}

/// A page on its way. Dropped, it stands still, and nothing of it goes into the window any more.
pub struct Ride {
    news: Sender<News>,
    view: Arc<Mutex<View>>,
    /// The list the thread has.
    sent: Arc<DisplayList>,
    said: Arc<AtomicU64>,
    /// The first row of the page area in the window, its width and height.
    pub area: (u32, u32, u32),
    landed: bool,
}

impl Ride {
    fn say(&mut self, news: News) {
        self.said.fetch_add(1, Ordering::SeqCst);
        let _ = self.news.send(news);
    }

    /// For turns of the wheel.
    pub fn wheel(&self) -> Wheel {
        Wheel { news: self.news.clone(), said: self.said.clone() }
    }

    /// Where the page is, and whether it has come to rest.
    pub fn at(&self) -> (Scroll, bool) {
        let view = *lock(&self.view);
        (view.scroll, view.heard == self.said.load(Ordering::SeqCst) && !view.scroll.gliding())
    }

    /// The page looks like `list` now, unless it does already; its content is `extent.0` px high, the view `extent.1`.
    pub fn show(&mut self, list: &Arc<DisplayList>, fonts: &Arc<Fonts>, extent: (f32, f32)) {
        if Arc::ptr_eq(list, &self.sent) {
            return;
        }
        let t = Instant::now();
        let rows = list.changed_rows(&self.sent);
        nexus_engine::perf(t, format_args!("ride: new list, {} items, rows {rows:?}", list.items.len()));
        self.sent = list.clone();
        self.say(News::Show { list: list.clone(), rows, fonts: fonts.clone(), extent });
    }

    /// The picture of `key` came, or another one.
    pub fn picture(&mut self, key: Arc<str>, bitmap: Bitmap) {
        self.say(News::Picture(key, bitmap));
    }

    /// Takes the page back, where it is now; `None` if the thread is gone.
    pub fn land(mut self) -> Option<Box<Job>> {
        self.stop()
    }

    fn stop(&mut self) -> Option<Box<Job>> {
        if std::mem::replace(&mut self.landed, true) {
            return None;
        }
        let (give, take) = channel();
        self.news.send(News::Land(give)).ok()?;
        take.recv().ok()
    }
}

impl Drop for Ride {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the thread knows of the page it has.
struct Tour {
    job: Box<Job>,
    heard: u64,
    /// When the page was moved last, while it glides.
    moved: Option<Instant>,
    /// Something is to be painted, though the page may stand still.
    due: bool,
    /// The pixels in the window are those of `pixels`.
    shown: bool,
}

impl Tour {
    /// Paints some rows the page is heading for; false if there is nothing to paint.
    fn paint_ahead(&mut self, glyphs: &mut GlyphCache) -> bool {
        let job = &mut *self.job;
        let up = job.scroll.heads_up();
        job.frame.paint_ahead(&job.list, up, ROWS_AHEAD, &job.fonts, glyphs, &job.bitmaps) > 0
    }
}

fn run(news: &Receiver<News>, view: &Mutex<View>, beat: Option<&Beat>, mut put: impl FnMut(&[u32], usize, [u32; 4])) {
    nexus_sys::prefer_this_thread();
    // Kept from ride to ride: the letters of one page are mostly those of the next.
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut pixels: Vec<u32> = Vec::new();
    let mut tour: Option<Tour> = None;
    loop {
        let busy = tour.as_ref().is_some_and(|t| t.due || t.job.scroll.gliding());
        let look = tour.as_ref().and_then(|t| t.job.look.clone());
        if let Some(look) = &look {
            look();
        }
        if !busy {
            // The window's thread has not taken the page back yet: it is busy, and there may be more to come.
            let heard = match look {
                Some(_) => news.recv_timeout(LOOK),
                None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match heard {
                Ok(n) => hear(&mut tour, n),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        while let Ok(n) = news.try_recv() {
            hear(&mut tour, n);
        }
        let Some(tour) = &mut tour else { continue };
        let beats = beat.map(Beat::count);
        let began = Instant::now();
        let painted = tour.due || tour.job.scroll.gliding();
        if painted {
            step(tour, began);
            paint(tour, &mut glyphs, &mut pixels, &mut put);
            nexus_engine::perf(began, format_args!("ride: frame"));
        }
        *lock(view) = View { scroll: tour.job.scroll, heard: tour.heard };
        if painted {
            // The time until the next picture is for what comes into sight after it.
            while tour.job.scroll.gliding() && began.elapsed() < AHEAD && tour.paint_ahead(&mut glyphs) {}
            match (beat, beats) {
                (Some(beat), Some(beats)) => beat.after(beats),
                _ => std::thread::sleep(Duration::from_millis(4)),
            }
        }
    }
}

fn hear(tour: &mut Option<Tour>, news: News) {
    let news = match news {
        News::Start(job) => {
            *tour = Some(Tour { job, heard: 1, moved: None, due: false, shown: false });
            return;
        }
        News::Land(give) => {
            if let Some(tour) = tour.take() {
                let _ = give.send(tour.job);
            }
            return;
        }
        other => other,
    };
    let Some(tour) = tour else { return };
    tour.heard += 1;
    let job = &mut *tour.job;
    match news {
        News::Wheel(dy) => {
            job.scroll.glide_by(dy);
        }
        News::Show { list, rows, fonts, extent } => {
            job.frame.list_replaced(&list, &job.list, rows);
            (job.list, job.fonts) = (list, fonts);
            job.scroll.set_extent(extent.0, extent.1);
            tour.due = true;
        }
        News::Picture(key, bitmap) => {
            job.frame.image_arrived(&job.list, &key);
            job.bitmaps.insert(key, bitmap);
            tour.due = true;
        }
        News::Start(_) | News::Land(_) => {}
    }
}

/// Moves the page on to where it belongs at `now`.
fn step(tour: &mut Tour, now: Instant) {
    let scroll = &mut tour.job.scroll;
    if !scroll.gliding() {
        tour.moved = None;
        return;
    }
    let dt = tour.moved.replace(now).map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
    scroll.tick(dt.min(LONGEST_STEP));
}

fn paint(tour: &mut Tour, glyphs: &mut GlyphCache, pixels: &mut Vec<u32>, put: &mut impl FnMut(&[u32], usize, [u32; 4])) {
    tour.due = false;
    let job = &mut *tour.job;
    let (w, h) = (job.frame.width(), job.frame.height());
    pixels.resize(w as usize * h as usize, 0);
    let y = job.scroll.y();
    let (_, scrolled) = match tour.shown {
        true => job.frame.render_scrolling(&job.list, y, &job.fonts, glyphs, &job.bitmaps, pixels),
        false => (job.frame.render_with(&job.list, y, &job.fonts, glyphs, &job.bitmaps), false),
    };
    let t = Instant::now();
    match job.frame.changed_rows().filter(|_| tour.shown) {
        Some(rows) => {
            for &(first, end) in rows {
                job.frame.copy_xrgb_rows(pixels, first, end);
                let end = end.min(h);
                if first < end {
                    put(&pixels[first as usize * w as usize..], w as usize, [0, job.below + first, w, end - first]);
                }
            }
        }
        None => {
            if !scrolled {
                job.frame.copy_xrgb(pixels);
            }
            put(pixels, w as usize, [0, job.below, w, h]);
        }
    }
    tour.shown = true;
    nexus_engine::perf(t, format_args!("ride: picture"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::test_fonts;
    use nexus_css::Device;
    use nexus_engine::{NoLoader, Page};

    const SIZE: (u32, u32) = (200, 150);
    /// The rows of the bar over the page.
    const BELOW: u32 = 10;

    /// The pixels of a window; what lies outside the page area must stay as it is.
    type Window = Arc<Mutex<Vec<u32>>>;

    /// Colored rows, a bar that stays, and a box `width` px wide 400 px down.
    fn page(width: u32, fonts: &mut Fonts) -> Page {
        let rows: String = (0..100).map(|i| format!("<div style=\"height:17px;background:rgb({},{},{})\">Zeile {i}</div>", i * 37 % 256, i * 91 % 256, i * 13 % 256)).collect();
        let html = format!(
            "<body style=\"margin:0\">{rows}<div style=\"position:absolute;top:400px;width:{width}px;height:30px;background:#f00\"></div>\
             <div style=\"position:fixed;top:0;width:100%;height:12px;background:rgba(0,0,255,.5);backdrop-filter:blur(3px)\"></div>"
        );
        let mut page = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
        page.layout(fonts);
        page.paint(fonts);
        page
    }

    fn rider(window: &Window) -> Rider {
        let window = window.clone();
        Rider::with(None, move |pixels, stride, [x, y, w, h]| {
            let mut window = window.lock().unwrap();
            for row in 0..h as usize {
                let to = (y as usize + row) * SIZE.0 as usize + x as usize;
                window[to..to + w as usize].copy_from_slice(&pixels[row * stride..row * stride + w as usize]);
            }
        })
        .unwrap()
    }

    fn window() -> Window {
        Arc::new(Mutex::new(vec![7; (SIZE.0 * (SIZE.1 + BELOW)) as usize]))
    }

    fn job(page: &Page, fonts: &Fonts, glide: f32) -> Job {
        let list = page.display.clone().unwrap();
        let mut frame = Frame::with_spare(SIZE.0, SIZE.1, 1.0, SIZE.1).unwrap();
        frame.render(&list, 0.0, fonts, &mut GlyphCache::new(DEFAULT_GLYPH_BUDGET));
        let mut scroll = Scroll::new();
        scroll.set_extent(page.content_height(), SIZE.1 as f32);
        scroll.glide_by(glide);
        Job { frame, list, fonts: Arc::new(fonts.for_painting()), bitmaps: DecodedCache::new(1 << 20), scroll, below: BELOW, look: None }
    }

    /// Waits until the page rests; where it is then.
    fn rest(ride: &Ride) -> f32 {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let (scroll, resting) = ride.at();
            if resting {
                return scroll.y();
            }
            assert!(Instant::now() < end, "still at {}", scroll.y());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The window shows `page` scrolled to `y`, as a frame painted anew does, and nothing went into the bar.
    fn looks_like(window: &Window, page: &Page, y: f32, fonts: &Fonts) {
        let mut frame = Frame::new(SIZE.0, SIZE.1, 1.0).unwrap();
        frame.render(page.display.as_ref().unwrap(), y, fonts, &mut GlyphCache::new(DEFAULT_GLYPH_BUDGET));
        let mut fresh = vec![0; (SIZE.0 * SIZE.1) as usize];
        frame.copy_xrgb(&mut fresh);
        let window = window.lock().unwrap();
        let (bar, area) = window.split_at((SIZE.0 * BELOW) as usize);
        assert!(bar.iter().all(|&p| p == 7), "something went into the bar");
        assert!(area == fresh, "the window is not what the page looks like at {y}");
    }

    #[test]
    fn a_page_glides_to_its_place_while_nobody_looks() {
        let mut fonts = test_fonts();
        let page = page(50, &mut fonts);
        let window = window();
        let rider = rider(&window);
        let ride = rider.start(job(&page, &fonts, 300.0));
        assert!(!ride.at().1, "at rest before it began");
        ride.wheel().turn(100.0);
        assert_eq!(rest(&ride), 400.0);
        looks_like(&window, &page, 400.0, &fonts);
        // Back up, further than there is page; then the frame comes back and knows what it shows.
        ride.wheel().turn(-900.0);
        assert_eq!(rest(&ride), 0.0);
        looks_like(&window, &page, 0.0, &fonts);
        let job = ride.land().unwrap();
        assert_eq!((job.scroll.y(), job.frame.top()), (0.0, Some(0)));
        assert!(job.frame.pending(&job.list).is_some());
    }

    #[test]
    fn a_page_that_changes_on_the_way_shows_it() {
        let mut fonts = test_fonts();
        let (before, after) = (page(50, &mut fonts), page(120, &mut fonts));
        let window = window();
        let rider = rider(&window);
        let mut ride = rider.start(job(&before, &fonts, 350.0));
        let painting = Arc::new(fonts.for_painting());
        ride.show(after.display.as_ref().unwrap(), &painting, (after.content_height(), SIZE.1 as f32));
        assert_eq!(rest(&ride), 350.0);
        looks_like(&window, &after, 350.0, &fonts);
        // Also while it stands still, and when it gets too short for where it is.
        ride.show(before.display.as_ref().unwrap(), &painting, (before.content_height(), SIZE.1 as f32));
        assert_eq!(rest(&ride), 350.0);
        looks_like(&window, &before, 350.0, &fonts);
        ride.show(after.display.as_ref().unwrap(), &painting, (300.0, SIZE.1 as f32));
        assert_eq!(rest(&ride), 150.0);
        looks_like(&window, &after, 150.0, &fonts);
    }

    /// The window's thread is busy; whoever is asked to look for the wheel keeps the page going, also after it rested.
    #[test]
    fn the_wheel_is_looked_for_as_long_as_the_ride_lasts() {
        let mut fonts = test_fonts();
        let page = page(50, &mut fonts);
        let window = window();
        let rider = rider(&window);
        let (wheel, turns) = (Arc::new(Mutex::new(None::<Wheel>)), Arc::new(AtomicU64::new(0)));
        let mut job = job(&page, &fonts, 100.0);
        let (to, asked) = (wheel.clone(), turns.clone());
        job.look = Some(Arc::new(move || {
            let n = asked.load(Ordering::SeqCst);
            if let Some(wheel) = to.lock().unwrap().as_ref().filter(|_| n > 0) {
                asked.store(n - 1, Ordering::SeqCst);
                wheel.turn(100.0);
            }
        }));
        let ride = rider.start(job);
        *wheel.lock().unwrap() = Some(ride.wheel());
        assert_eq!(rest(&ride), 100.0);
        for y in [200.0, 300.0] {
            turns.store(1, Ordering::SeqCst);
            while turns.load(Ordering::SeqCst) > 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(rest(&ride), y);
        }
        ride.land().unwrap();
        turns.store(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(turns.load(Ordering::SeqCst), 1, "nobody looks after the ride");
        looks_like(&window, &page, 300.0, &fonts);
    }

    #[test]
    fn nothing_goes_into_the_window_after_a_ride() {
        let mut fonts = test_fonts();
        let page = page(50, &mut fonts);
        let window = window();
        let rider = rider(&window);
        for landed in [true, false] {
            let ride = rider.start(job(&page, &fonts, 1000.0));
            std::thread::sleep(Duration::from_millis(20));
            if landed {
                assert!(ride.land().is_some());
            } else {
                drop(ride);
            }
            window.lock().unwrap().fill(1);
            std::thread::sleep(Duration::from_millis(50));
            assert!(window.lock().unwrap().iter().all(|&p| p == 1));
        }
    }
}

//! Draws on the canvases of the pages from a thread of its own.
//!
//! Scripts only say what is to be drawn ([`Sheet::draw`]) and go on. Everything is carried out in the order it was
//! said, on whichever canvas; whoever wants to see one ([`Sheet::seen`]) waits until all of it is there.

use std::cell::RefCell;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nexus_paint::canvas::{Canvas, Picture, Prepared, Tools};
use nexus_text::{Fonts, GlyphCache};

/// Scripts that draw faster than the thread does wait when it is so far behind.
const BEHIND: Duration = Duration::from_millis(250);

/// A canvas, and how much is still to be drawn on it.
pub(crate) struct Sheet {
    canvas: Mutex<Canvas>,
    left: Mutex<Left>,
    done: Condvar,
}

#[derive(Default)]
struct Left {
    /// Drawings that change it or draw it on another canvas.
    jobs: usize,
    /// Since when there were always some.
    since: Option<Instant>,
}

/// Where a picture that is drawn comes from.
pub(crate) enum From {
    Picture(Picture),
    /// Another canvas, as it is when its turn has come.
    Sheet(Arc<Sheet>),
}

/// Operations on a canvas, with all they need.
pub(crate) struct Drawing {
    pub ops: Vec<f64>,
    pub prepared: Prepared,
    pub pictures: Vec<(i64, From)>,
    pub fonts: Arc<Fonts>,
}

struct Job {
    on: Arc<Sheet>,
    drawing: Drawing,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The way to the thread; `None` if there is none.
static PAINTER: LazyLock<Option<Mutex<Sender<Job>>>> = LazyLock::new(|| {
    let (say, heard) = channel::<Job>();
    let run = move || {
        while let Ok(job) = heard.recv() {
            // A drawing that fails must not take the others along; whoever waits for it is told by `Turn`.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run()));
        }
    };
    std::thread::Builder::new().name("canvas".into()).spawn(run).ok().map(|_| Mutex::new(say))
});

thread_local! {
    /// The letters of one drawing are mostly those of the next.
    static GLYPHS: RefCell<GlyphCache> = RefCell::default();
}

/// Says that a job is done with a canvas, however it ends.
struct Turn(Arc<Sheet>);

impl Drop for Turn {
    fn drop(&mut self) {
        let mut left = lock(&self.0.left);
        left.jobs -= 1;
        if left.jobs == 0 {
            left.since = None;
            self.0.done.notify_all();
        }
    }
}

impl Job {
    fn run(self) {
        let Job { on, drawing: Drawing { ops, prepared, pictures, fonts } } = self;
        let turns: Vec<Turn> = pictures.iter().filter_map(|(_, p)| if let From::Sheet(s) = p { Some(Turn(s.clone())) } else { None }).collect();
        // Nobody else has it any more: its page is gone.
        let gone = Arc::strong_count(&on) == 1;
        let turn = Turn(on);
        if !gone {
            let mut picture = |id: i64| match &pictures.iter().find(|(n, _)| *n == id)?.1 {
                From::Picture(p) => Some(p.clone()),
                From::Sheet(s) => lock(&s.canvas).picture(),
            };
            GLYPHS.with_borrow_mut(|glyphs| lock(&turn.0.canvas).run(&ops, &prepared, &mut Tools { fonts: &fonts, glyphs, picture: &mut picture }));
        }
        drop(turns);
    }
}

impl Sheet {
    pub(crate) fn new(canvas: Canvas) -> Arc<Sheet> {
        Arc::new(Sheet { canvas: Mutex::new(canvas), left: Mutex::default(), done: Condvar::new() })
    }

    /// The canvas with everything drawn on it so far.
    pub(crate) fn seen(&self) -> MutexGuard<'_, Canvas> {
        let mut left = lock(&self.left);
        while left.jobs > 0 {
            left = self.done.wait(left).unwrap_or_else(PoisonError::into_inner);
        }
        drop(left);
        lock(&self.canvas)
    }

    /// Since when there is something left to draw.
    pub(crate) fn busy(&self) -> Option<Instant> {
        lock(&self.left).since
    }

    /// Something is to be drawn, soon.
    pub(crate) fn draw(self: &Arc<Self>, drawing: Drawing) {
        if self.busy().is_some_and(|t| t.elapsed() > BEHIND) {
            drop(self.seen());
        }
        self.owe();
        for (_, from) in &drawing.pictures {
            if let From::Sheet(s) = from {
                s.owe();
            }
        }
        let job = Job { on: self.clone(), drawing };
        let left = match PAINTER.as_ref() {
            Some(painter) => lock(painter).send(job).err().map(|e| e.0),
            None => Some(job),
        };
        if let Some(job) = left {
            job.run();
        }
    }

    fn owe(&self) {
        let mut left = lock(&self.left);
        left.jobs += 1;
        left.since.get_or_insert_with(Instant::now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_paint::canvas::{op, Letters};

    /// Fills the canvas with an opaque gray, `times` times.
    fn fill(gray: u32, side: u32, times: usize) -> Vec<f64> {
        let color = gray << 24 | gray << 16 | gray << 8 | gray | 0xFF | 0xFF00_0000;
        let one = [op::COLOR, 0, color, op::FILL_RECT, 0, 0, side, side].map(f64::from);
        one.repeat(times)
    }

    fn drawing(ops: Vec<f64>, pictures: Vec<(i64, From)>) -> Drawing {
        let mut fonts = Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        let prepared = Letters::default().prepare(&ops, &[], &mut fonts);
        Drawing { ops, prepared, pictures, fonts: Arc::new(fonts.for_painting()) }
    }

    fn picture(id: f64, side: f64) -> Vec<f64> {
        vec![f64::from(op::IMAGE), id, 0.0, 0.0, side, side, 0.0, 0.0, side, side]
    }

    #[test]
    fn whoever_looks_sees_everything_drawn_so_far() {
        let sheet = Sheet::new(Canvas::new(600, 600, false));
        let before = sheet.seen().data().unwrap().to_vec();
        sheet.draw(drawing(fill(0x40, 600, 40), Vec::new()));
        sheet.draw(drawing(fill(0x80, 600, 1), Vec::new()));
        let seen = sheet.seen().data().unwrap().to_vec();
        assert!(sheet.busy().is_none());
        assert_ne!(seen, before);
        let alone = Sheet::new(Canvas::new(600, 600, false));
        alone.draw(drawing(fill(0x80, 600, 1), Vec::new()));
        assert!(alone.seen().data().unwrap() == seen);
    }

    /// A canvas drawn on another shows what it showed when that was said, though it changed since.
    #[test]
    fn a_canvas_on_another_is_as_it_was_when_it_was_drawn() {
        let (a, b) = (Sheet::new(Canvas::new(300, 300, false)), Sheet::new(Canvas::new(300, 300, false)));
        a.draw(drawing(fill(0x40, 300, 60), Vec::new()));
        b.draw(drawing(picture(-1.0, 300.0), vec![(-1, From::Sheet(a.clone()))]));
        let before = {
            // Waits for the drawing on the other one too.
            let mut a = a.seen();
            let before = a.data().unwrap().to_vec();
            a.reset(300, 300);
            before
        };
        assert!(b.seen().data().unwrap() == before);
        assert!(a.seen().data().unwrap().iter().all(|&v| v == 0));
    }

    #[test]
    fn a_canvas_nobody_has_is_not_drawn_and_holds_nobody_up() {
        let sheet = Sheet::new(Canvas::new(800, 800, false));
        for _ in 0..20 {
            sheet.draw(drawing(fill(0x40, 800, 2000), Vec::new()));
        }
        drop(sheet);
        let t = Instant::now();
        let next = Sheet::new(Canvas::new(8, 8, false));
        next.draw(drawing(fill(0x40, 8, 1), Vec::new()));
        assert_eq!(next.seen().data().unwrap()[3], 255);
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
    }
}

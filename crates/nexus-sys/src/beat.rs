//! The beat of the screen, counted by a thread of its own.
//!
//! The system's own wait only returns at the next picture if it began about a millisecond before it: who draws for 5.5
//! of the 6 ms between two pictures and then waits gets every second one. A thread that does nothing but wait misses
//! none, and whoever draws only looks at whether the beat came meanwhile.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Nobody asked for this long: the thread sleeps until someone does.
const IDLE: Duration = Duration::from_millis(100);

/// Longest wait for a beat (a screen that is off has none).
const LONGEST: Duration = Duration::from_millis(40);

struct State {
    count: u64,
    asked: Instant,
}

struct Shared {
    state: Mutex<State>,
    /// A beat came, or someone asked.
    news: Condvar,
}

pub struct Beat(Arc<Shared>);

impl Beat {
    /// `wait` returns at the next beat; false if there is none to wait for.
    pub fn new(wait: impl Fn() -> bool + Send + 'static) -> Beat {
        let shared = Arc::new(Shared { state: Mutex::new(State { count: 0, asked: Instant::now() }), news: Condvar::new() });
        let own = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().name("screen beat".into()).spawn(move || {
            while let Some(shared) = own.upgrade() {
                let Ok(state) = shared.state.lock() else { return };
                if state.asked.elapsed() > IDLE {
                    // Looks now and then whether anyone is left.
                    drop(shared.news.wait_timeout(state, Duration::from_secs(1)));
                    continue;
                }
                drop(state);
                if !wait() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let Ok(mut state) = shared.state.lock() else { return };
                state.count += 1;
                drop(state);
                shared.news.notify_all();
            }
        });
        Beat(shared)
    }

    /// The beats so far. Counting goes on for a while after the last call of this or [`Beat::after`].
    pub fn count(&self) -> u64 {
        let Ok(mut state) = self.0.state.lock() else { return 0 };
        self.ask(&mut state);
        state.count
    }

    /// Waits for the first beat after `count` was the number of them; returns at once if it came already.
    pub fn after(&self, count: u64) {
        let Ok(mut state) = self.0.state.lock() else { return };
        self.ask(&mut state);
        let end = Instant::now() + LONGEST;
        while state.count <= count {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            match self.0.news.wait_timeout(state, left) {
                Ok((s, _)) => state = s,
                Err(_) => return,
            }
        }
    }

    fn ask(&self, state: &mut State) {
        let slept = state.asked.elapsed() > IDLE;
        state.asked = Instant::now();
        if slept {
            self.0.news.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A beat given by hand.
    fn by_hand() -> (mpsc::Sender<()>, Beat) {
        let (give, take) = mpsc::channel();
        let take = Mutex::new(take);
        (give, Beat::new(move || take.lock().unwrap().recv_timeout(Duration::from_secs(5)).is_ok()))
    }

    #[test]
    fn a_beat_that_came_while_drawing_is_not_waited_for_again() {
        let (give, beat) = by_hand();
        let start = beat.count();
        give.send(()).unwrap();
        beat.after(start);
        assert_eq!(beat.count(), start + 1);
        // Drawn past the beat: no other is given, and it returns all the same.
        let t = Instant::now();
        beat.after(start);
        assert!(t.elapsed() < LONGEST / 2);
    }

    #[test]
    fn waits_for_the_next_beat_and_not_forever() {
        let (give, beat) = by_hand();
        let start = beat.count();
        let t = Instant::now();
        beat.after(start);
        assert!(t.elapsed() >= LONGEST, "none came");
        // A thread may take long to start: while another test opens the first window of the process, say.
        let (runs, started) = mpsc::channel();
        std::thread::spawn(move || {
            runs.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(10));
            give.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(1));
        });
        started.recv().unwrap();
        let t = Instant::now();
        beat.after(start);
        assert!(beat.count() > start && t.elapsed() < LONGEST);
    }

    #[test]
    fn nobody_asking_stops_the_counting_until_someone_does() {
        let beat = Beat::new(|| {
            std::thread::sleep(Duration::from_millis(2));
            true
        });
        beat.after(beat.count());
        std::thread::sleep(IDLE * 2);
        let still = beat.0.state.lock().unwrap().count;
        std::thread::sleep(IDLE);
        assert_eq!(beat.0.state.lock().unwrap().count, still);
        beat.after(still);
        assert!(beat.count() > still);
    }
}

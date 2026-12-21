//! The window sleeps until `next_wakeup`: a `setInterval` alone has to wake it. (A file of its own: exchanges other
//! tests have in flight would make everything due at once.)

use std::time::{Duration, Instant};

use nexus_dom::parse_html;
use nexus_js::VmScripting;

/// Only an interval is left: the window still has to wake for it (loading does not wait for intervals).
#[test]
fn an_interval_alone_still_wakes_the_window() {
    let mut doc = parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "globalThis.n = 0; setInterval(function () { console.log('tick ' + (++n)); }, 5);").unwrap();
    js.finish_loading(&mut doc);
    // Loading waits for one-shot timers only (the realm keeps a slow one of its own): the interval is due long before.
    let soon = Instant::now() + Duration::from_millis(100);
    assert!(js.next_timer_due().is_none_or(|t| t > soon), "loading does not wait for intervals");
    let mut out = Vec::new();
    for round in 1..=3 {
        let due = js.next_wakeup().expect("the interval wakes the window");
        assert!(due <= soon, "round {round}");
        std::thread::sleep(due.saturating_duration_since(Instant::now()) + Duration::from_millis(1));
        assert_eq!(js.run_due_timers(&mut doc), 1, "round {round}");
        out.extend(js.take_console());
    }
    assert_eq!(out, vec!["tick 1", "tick 2", "tick 3"]);
}

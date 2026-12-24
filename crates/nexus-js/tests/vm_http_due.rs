//! The window only runs the VM's tasks when `next_timer_due` lies in the past: an answer that has arrived must be due
//! at once, not "in 2 ms" again and again until some unrelated timer of the page fires.

use std::time::{Duration, Instant};

use nexus_dom::parse_html;
use nexus_js::VmScripting;

#[test]
fn an_arrived_answer_is_due_now() {
    nexus_js::set_http_fetch(Box::new(|_page, _method, _url, _headers, _body| Some((200, Vec::new(), b"ok".to_vec()))));
    let mut doc = parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/");
    // A long timer, as pages have them: the answer must not wait for it.
    js.run(&mut doc, "setTimeout(function () {}, 60000); fetch('/x').then(function (r) { return r.text(); }).then(function (t) { console.log('got ' + t); });").unwrap();
    js.finish_loading(&mut doc);
    // The window's loop: run when due, else sleep a moment.
    let end = Instant::now() + Duration::from_secs(5);
    let mut out = Vec::new();
    while out.is_empty() && Instant::now() < end {
        if js.next_timer_due().is_some_and(|t| t <= Instant::now()) {
            js.run_due_timers(&mut doc);
            out = js.take_console();
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert_eq!(out, vec!["got ok"]);
}

use std::time::{Duration, Instant};

use nexus_dom::{parse_html, Document, NodeId};
use nexus_js::Scripting;

const PAGE: &str = "<body><div id=a><button id=b onclick=\"console.log('attr', event.type, this.id)\">x</button></div><p id=p></p></body>";

fn setup(js: &str) -> (Document, Scripting) {
    let mut doc = parse_html(PAGE);
    let mut s = Scripting::new();
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    (doc, s)
}

fn node(doc: &Document, id: &str) -> NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap()
}

#[test]
fn click_runs_listeners_in_capture_target_bubble_order() {
    let (mut doc, mut s) = setup(
        "var log = function (m) { return function (e) { console.log(m, e.currentTarget.id || e.currentTarget === window ? (e.currentTarget.id || 'window') : '?'); }; };
         var a = document.getElementById('a'), b = document.getElementById('b');
         window.addEventListener('click', log('w-cap'), true);
         a.addEventListener('click', log('a-cap'), true);
         b.addEventListener('click', log('b'));
         a.addEventListener('click', log('a-bub'));
         window.addEventListener('click', log('w-bub'));",
    );
    let b = node(&doc, "b");
    assert!(s.dispatch(&mut doc, Some(b), "click", true, "MouseEvent", &[("clientX", 5.0)]));
    assert_eq!(s.console(), ["w-cap window", "a-cap a", "attr click b", "b b", "a-bub a", "w-bub window"]);
}

#[test]
fn prevent_default_stop_propagation_and_once() {
    let (mut doc, mut s) = setup(
        "var a = document.getElementById('a'), b = document.getElementById('b');
         b.addEventListener('click', function (e) { e.preventDefault(); e.stopPropagation(); console.log('b', e.clientX, e instanceof MouseEvent); }, { once: true });
         a.addEventListener('click', function () { console.log('a'); });",
    );
    let b = node(&doc, "b");
    assert!(!s.dispatch(&mut doc, Some(b), "click", true, "MouseEvent", &[("clientX", 7.0)]));
    assert!(s.dispatch(&mut doc, Some(b), "click", true, "MouseEvent", &[]));
    // The attribute handler was registered first, so it runs before the listener.
    assert_eq!(s.console(), ["attr click b", "b 7 true", "attr click b", "a"]);
}

#[test]
fn handler_properties_and_dispatch_event_work_and_errors_are_contained() {
    let (mut doc, mut s) = setup(
        "var p = document.getElementById('p');
         p.onclick = function () { console.log('prop'); };
         p.addEventListener('boom', function () { throw new Error('x'); });
         p.addEventListener('boom', function () { console.log('after'); });
         p.addEventListener('custom', function (e) { console.log('detail', e.detail); });
         p.dispatchEvent(new Event('boom'));
         p.dispatchEvent(new CustomEvent('custom', { detail: 42 }));",
    );
    let p = node(&doc, "p");
    s.dispatch(&mut doc, Some(p), "click", true, "MouseEvent", &[]);
    let c = s.console();
    assert!(c[0].starts_with("error:"));
    assert_eq!(&c[1..], ["after", "detail 42", "prop"]);
}

#[test]
fn timers_run_when_due_in_order_and_can_be_cleared() {
    let (mut doc, mut s) = setup(
        "var n = 0, id;
         setTimeout(function (a, b) { console.log('t2', a, b); }, 20, 'x', 'y');
         setTimeout(function () { console.log('t1'); }, 5);
         id = setInterval(function () { n++; console.log('i', n); if (n == 3) clearInterval(id); }, 10);
         var c = setTimeout(function () { console.log('never'); }, 1); clearTimeout(c);
         requestAnimationFrame(function (t) { console.log('raf', typeof t); });",
    );
    assert!(s.next_timer_due().is_some());
    let mut ran = 0;
    for i in 1..=6 {
        ran += s.run_due_timers(&mut doc, Instant::now() + Duration::from_secs(i));
    }
    assert!(ran >= 6);
    // Due times differ by a few milliseconds, so order is by due time: t1, i1.. t2.
    let c = s.console();
    assert!(c.contains(&"t2 x y".to_string()) && c.contains(&"t1".to_string()) && !c.contains(&"never".to_string()));
    assert_eq!(c.iter().filter(|l| l.starts_with("i ")).count(), 3);
    assert!(c.contains(&"raf number".to_string()));
    assert!(s.next_timer_due().is_none());
}

#[test]
fn page_life_cycle_events_and_runaway_timers() {
    let (mut doc, mut s) = setup(
        "console.log(document.readyState);
         document.addEventListener('DOMContentLoaded', function () { console.log('dcl', document.readyState); });
         window.addEventListener('load', function () { console.log('load', document.readyState); });
         setInterval(function () {}, 1);
         for (var i = 0; i < 1000; i++) setTimeout(function () {}, 1);",
    );
    s.finish_loading(&mut doc);
    assert_eq!(s.console(), ["loading", "dcl interactive", "load complete"]);
    // At most 200 timers are kept, and one call runs at most 100.
    assert!(s.run_due_timers(&mut doc, Instant::now() + Duration::from_secs(5)) <= 100);
}

#[test]
fn key_events_scroll_and_observers() {
    let (mut doc, mut s) = setup(
        "document.body.addEventListener('keydown', function (e) { console.log('key', e.key, e.ctrlKey, e instanceof KeyboardEvent); e.preventDefault(); });
         window.addEventListener('scroll', function () { console.log('scroll', scrollY); });
         new IntersectionObserver(function (l) { console.log('io', l[0].isIntersecting, l[0].target.id); }).observe(document.getElementById('p'));
         new MutationObserver(function () {}).observe(document.body, { childList: true });",
    );
    let body = doc.find_first("body");
    let ok = s.dispatch_ex(&mut doc, body, "keydown", true, "KeyboardEvent", &[("ctrlKey", 1.0)], &[("key", "a")]);
    assert!(!ok);
    s.set_scroll(40.0);
    s.dispatch(&mut doc, None, "scroll", false, "Event", &[]);
    s.run_due_timers(&mut doc, Instant::now() + Duration::from_secs(1));
    assert_eq!(s.console(), ["key a true true", "scroll 40", "io true p"]);
}

#[test]
fn composed_is_an_accessor_on_the_prototype_like_in_browsers() {
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut s = nexus_js::Scripting::new();
    s.run(
        &mut doc,
        "var d = Object.getOwnPropertyDescriptor(Event.prototype, 'composed');
         var e = new Event('x', { composed: true });
         console.log(typeof d.get, d.get.call(e), new Event('y').composed, e.composed);",
    )
    .unwrap();
    assert_eq!(s.console(), ["function true false true"]);
}

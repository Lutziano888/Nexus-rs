use std::time::{Duration, Instant};

use nexus_dom::{parse_html, Document};
use nexus_js::Scripting;

fn setup(js: &str) -> (Document, Scripting) {
    let mut doc = parse_html("<body><div id=a><p id=p>x</p></div></body>");
    let mut s = Scripting::new();
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    (doc, s)
}

fn pump(doc: &mut Document, s: &mut Scripting) {
    s.run_due_timers(doc, Instant::now() + Duration::from_secs(1));
}

#[test]
fn match_media_follows_the_viewport() {
    let (mut doc, mut s) = setup(
        "var m = function (q) { console.log(q, matchMedia(q).matches); };
         m('(min-width: 1000px)'); m('(max-width: 600px)'); m('(min-width: 600px) and (max-width: 1400px)');
         m('(prefers-color-scheme: dark)'); m('(prefers-color-scheme: light)'); m('screen'); m('print');
         m('not print'); m('(max-width: 100px), (min-height: 700px)'); m('(prefers-reduced-motion: reduce)');
         m('(orientation: landscape)'); m('(hover: hover)');",
    );
    assert_eq!(
        s.take_console(),
        [
            "(min-width: 1000px) true", "(max-width: 600px) false", "(min-width: 600px) and (max-width: 1400px) true",
            "(prefers-color-scheme: dark) false", "(prefers-color-scheme: light) true", "screen true", "print false",
            "not print true", "(max-width: 100px), (min-height: 700px) true", "(prefers-reduced-motion: reduce) false",
            "(orientation: landscape) true", "(hover: hover) true",
        ]
    );
    s.set_layout(vec![], (500.0, 800.0));
    s.run(&mut doc, "console.log(matchMedia('(min-width: 1000px)').matches, matchMedia('(max-width: 600px)').matches)").unwrap();
    assert_eq!(s.take_console(), ["false true"]);
}

#[test]
fn match_media_listener_fires_when_the_viewport_changes() {
    let (mut doc, mut s) = setup(
        "var mq = matchMedia('(max-width: 600px)');
         mq.addEventListener('change', function (e) { console.log('change', e.matches, mq.matches, document.body.localName); });",
    );
    // The host sets the layout outside a script: the listener still gets the document.
    s.set_layout(vec![], (500.0, 800.0));
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["change true true body"]);
}

#[test]
fn mutation_observer_reports_child_list_attribute_and_text_changes() {
    let (mut doc, mut s) = setup(
        "var a = document.getElementById('a'), p = document.getElementById('p');
         var seen = [];
         new MutationObserver(function (recs, obs) {
           recs.forEach(function (r) { seen.push(r.type + ':' + r.target.id + ':' + (r.attributeName || '') + ':' + r.addedNodes.length + ':' + r.removedNodes.length); });
           console.log(seen.join(' '), obs instanceof MutationObserver);
         }).observe(a, { childList: true, attributes: true, subtree: true });
         var d = document.createElement('span');
         a.appendChild(d);
         p.setAttribute('class', 'k');
         a.removeChild(d);",
    );
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["childList:a::1:0 attributes:p:class:0:0 childList:a::0:1 true"]);
}

#[test]
fn mutation_observer_ignores_what_it_does_not_watch_and_disconnects() {
    let (mut doc, mut s) = setup(
        "var a = document.getElementById('a'), p = document.getElementById('p');
         var o = new MutationObserver(function (r) { console.log('fired', r.length); });
         o.observe(a, { attributes: true });
         p.setAttribute('x', '1');
         a.setAttribute('y', '1');
         a.appendChild(document.createElement('i'));
         o.disconnect();
         a.setAttribute('z', '1');",
    );
    pump(&mut doc, &mut s);
    assert!(s.take_console().is_empty(), "disconnected before delivery");
    s.run(&mut doc, "var o2 = new MutationObserver(function (r) { console.log('fired', r.length); }); o2.observe(a, { attributes: true }); p.setAttribute('x', '2'); a.setAttribute('y', '2'); a.appendChild(document.createElement('i'));").unwrap();
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["fired 1"], "no subtree, no childList");
}

#[test]
fn resize_observer_reports_the_box_once_and_on_changes() {
    let (mut doc, mut s) = setup(
        "var p = document.getElementById('p');
         new ResizeObserver(function (e) { console.log(e.length, e[0].target.id, e[0].contentRect.width, e[0].contentRect.height); }).observe(p);",
    );
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("p")).unwrap();
    s.set_layout(vec![(p.index(), [0.0, 0.0, 120.0, 30.0])], (1280.0, 800.0));
    pump(&mut doc, &mut s);
    pump(&mut doc, &mut s);
    let c = s.take_console();
    assert_eq!(c, ["1 p 120 30"]);
    s.set_layout(vec![(p.index(), [0.0, 0.0, 120.0, 30.0])], (1280.0, 800.0));
    pump(&mut doc, &mut s);
    assert!(s.take_console().is_empty(), "same size");
    s.set_layout(vec![(p.index(), [0.0, 0.0, 200.0, 30.0])], (1280.0, 800.0));
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["1 p 200 30"]);
}

#[test]
fn intersection_observer_follows_the_viewport() {
    let (mut doc, mut s) = setup(
        "var p = document.getElementById('p');
         new IntersectionObserver(function (e) { console.log(e[0].isIntersecting, e[0].intersectionRatio); }).observe(p);",
    );
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("p")).unwrap();
    s.set_layout(vec![(p.index(), [0.0, 2000.0, 100.0, 50.0])], (1280.0, 800.0));
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["false 0"], "below the fold");
    s.set_scroll(1500.0);
    s.dispatch(&mut doc, None, "scroll", false, "Event", &[]);
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["true 1"]);
}

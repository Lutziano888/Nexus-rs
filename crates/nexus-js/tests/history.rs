use std::time::{Duration, Instant};

use nexus_dom::{parse_html, Document};
use nexus_js::Scripting;

fn pump(doc: &mut Document, s: &mut Scripting) {
    s.run_due_timers(doc, Instant::now() + Duration::from_secs(1));
}

fn setup(js: &str) -> (Document, Scripting) {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://example.org/a/b?x=1");
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    (doc, s)
}

#[test]
fn push_state_changes_the_url_and_back_fires_popstate() {
    let (mut doc, mut s) = setup(
        "window.addEventListener('popstate', function (e) { console.log('pop', JSON.stringify(e.state), location.pathname, history.length); });
         console.log(history.length, history.state);
         history.pushState({ n: 1 }, '', '/c');
         history.pushState({ n: 2 }, '', 'd?y=2#h');
         console.log(location.pathname, location.search, location.hash, history.length, JSON.stringify(history.state));
         history.back();",
    );
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["1 null", "/d ?y=2 #h 3 {\"n\":2}", "pop {\"n\":1} /c 3"]);
}

#[test]
fn replace_state_keeps_the_length_and_forward_walks_on() {
    let (mut doc, mut s) = setup(
        "window.onpopstate = function (e) { console.log('pop', JSON.stringify(e.state), location.pathname); };
         history.replaceState({ r: 1 }, '', '/r');
         history.pushState({ p: 1 }, '', '/p');
         history.go(-1); history.go(1); history.go(-2);",
    );
    pump(&mut doc, &mut s);
    s.run(&mut doc, "console.log(history.length, location.pathname)").unwrap();
    assert_eq!(s.take_console(), ["pop {\"r\":1} /r", "pop {\"p\":1} /p", "2 /p"]);
}

#[test]
fn a_new_push_drops_the_forward_entries() {
    let (mut doc, mut s) = setup(
        "history.pushState(1, '', '/1'); history.pushState(2, '', '/2'); history.back();",
    );
    pump(&mut doc, &mut s);
    s.run(&mut doc, "history.pushState(3, '', '/3'); history.forward(); console.log(history.length, history.state, location.pathname);").unwrap();
    pump(&mut doc, &mut s);
    assert_eq!(s.take_console(), ["3 3 /3"]);
}

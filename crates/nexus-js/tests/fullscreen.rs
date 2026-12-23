//! `requestFullscreen`: the window is asked, the page hears of it once it has the screen. What is expected was read from
//! Edge.

use nexus_js::{Js, MouseKind, VmScripting};

const WATCH: &str = "
    globalThis.at = (id) => document.getElementById(id); globalThis.fs = () => document.fullscreenElement && document.fullscreenElement.id;
    for (const t of ['fullscreenchange', 'fullscreenerror']) for (const [n, x] of [['a', at('a')], ['b', at('b')], ['doc', document], ['win', window]])
        x.addEventListener(t, (e) => console.log(n + ':' + t + ' ' + (e.target.id || e.target.nodeName) + ' ' + fs() + ' ' + e.bubbles + e.cancelable + e.composed));
    globalThis.ask = (p) => p.then(() => console.log('ok ' + fs()), (e) => console.log(e.name + ': ' + e.message));
";

fn run(js: &mut Js, doc: &mut nexus_dom::Document, code: &str) -> String {
    js.run(doc, code).unwrap();
    for _ in 0..3 {
        js.run_due_timers(doc, std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    js.take_console().join("|")
}

#[test]
fn an_element_gets_the_screen_and_gives_it_back() {
    if !VmScripting::runs_modules() {
        return;
    }
    let mut doc = nexus_dom::parse_html("<body><div id=a><div id=b></div></div></body>");
    let a = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    let mut js: Js = VmScripting::new().into();
    assert_eq!(run(&mut js, &mut doc, WATCH), "");
    assert_eq!(run(&mut js, &mut doc, "console.log(document.fullscreenEnabled, document.fullscreenElement)"), "true null");
    // Only someone who clicks may start it.
    let refused = run(&mut js, &mut doc, "ask(at('a').requestFullscreen())");
    assert!(refused.contains("TypeError: Permissions check failed") && refused.contains("a:fullscreenerror a null truefalsetrue|doc:fullscreenerror a null truefalsetrue|win:"), "{refused}");
    assert_eq!(js.take_fullscreen(), None);
    js.mouse(&mut doc, MouseKind::Down, Some(a), &[("buttons", 1.0), ("detail", 1.0)]);
    assert_eq!(run(&mut js, &mut doc, "ask(at('a').requestFullscreen())"), "");
    assert_eq!(js.take_fullscreen(), Some(true));
    js.fullscreen_is(&mut doc, true);
    assert_eq!(
        run(&mut js, &mut doc, "console.log(at('a').matches(':fullscreen'), at('b').matches(':fullscreen'))"),
        "a:fullscreenchange a a truefalsetrue|doc:fullscreenchange a a truefalsetrue|win:fullscreenchange a a truefalsetrue|ok a|true false"
    );
    // One inside it, and back to the first: the window stays as it is.
    js.mouse(&mut doc, MouseKind::Down, Some(a), &[("buttons", 1.0), ("detail", 1.0)]);
    run(&mut js, &mut doc, "ask(at('b').requestFullscreen())");
    assert_eq!(js.take_fullscreen(), Some(true));
    js.fullscreen_is(&mut doc, true);
    assert!(run(&mut js, &mut doc, "0").starts_with("b:fullscreenchange b b"));
    assert!(run(&mut js, &mut doc, "ask(document.exitFullscreen())").starts_with("b:fullscreenchange b a"));
    assert_eq!(js.take_fullscreen(), None);
    assert_eq!(run(&mut js, &mut doc, "ask(document.exitFullscreen())"), "");
    assert_eq!(js.take_fullscreen(), Some(false));
    js.fullscreen_is(&mut doc, false);
    assert_eq!(
        run(&mut js, &mut doc, "console.log(at('a').matches(':fullscreen'))"),
        "a:fullscreenchange a null truefalsetrue|doc:fullscreenchange a null truefalsetrue|win:fullscreenchange a null truefalsetrue|ok null|false"
    );
    assert_eq!(
        run(&mut js, &mut doc, "ask(document.exitFullscreen())"),
        "TypeError: Failed to execute 'exitFullscreen' on 'Document': Document not active"
    );
    assert!(run(&mut js, &mut doc, "ask(document.createElement('p').requestFullscreen())").starts_with("TypeError: Element is not connected"));
}

#[test]
fn an_element_that_leaves_the_page_gives_the_screen_back() {
    if !VmScripting::runs_modules() {
        return;
    }
    let mut doc = nexus_dom::parse_html("<body><div id=a><div id=b></div></div></body>");
    let a = doc.find_first("div");
    let mut js: Js = VmScripting::new().into();
    run(&mut js, &mut doc, WATCH);
    js.mouse(&mut doc, MouseKind::Down, a, &[("buttons", 1.0), ("detail", 1.0)]);
    run(&mut js, &mut doc, "ask(at('a').requestFullscreen())");
    js.take_fullscreen();
    js.fullscreen_is(&mut doc, true);
    run(&mut js, &mut doc, "at('a').remove()");
    js.set_layout(Vec::new(), (800.0, 600.0));
    assert!(run(&mut js, &mut doc, "0").starts_with("doc:fullscreenchange #document null"));
    assert_eq!(js.take_fullscreen(), Some(false));
}

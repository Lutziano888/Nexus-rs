//! The first styles and places of a page are work every page needs: they do not use up the time scripts have for
//! changing and asking in turns.
use nexus_dom::parse_html;
use nexus_js::{install_layouter, install_styler, Answer, Ask, VmScripting};
use std::cell::Cell;
use std::time::Duration;

#[test]
fn the_first_look_is_not_charged_to_the_script() {
    if !std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8") || !cfg!(feature = "v8") {
        return;
    }
    let mut doc = parse_html("<div id=a>x</div>");
    let mut js = VmScripting::new();
    js.set_viewport((800.0, 600.0));
    let (styled, laid) = (Cell::new(0), Cell::new(0));
    // Both take longer than all the time a script has.
    let mut styler = |_: &mut nexus_dom::Document, ask: &Ask| {
        if matches!(ask, Ask::Style(s) if s.stale) {
            styled.set(styled.get() + 1);
            std::thread::sleep(Duration::from_millis(60));
        }
        Answer::Text(Some(styled.get().to_string()))
    };
    let mut layouter = |_: &mut nexus_dom::Document| {
        laid.set(laid.get() + 1);
        std::thread::sleep(Duration::from_millis(1100));
        (vec![(1, [0.0, 0.0, 10.0, 10.0])], (800.0, 600.0))
    };
    let _s = install_styler(&mut styler);
    let _l = install_layouter(&mut layouter);
    let change = |n: i32| format!("a.className = 'c{n}';");
    let ask = "getComputedStyle(a).color;";
    js.run(&mut doc, &format!("{ask} {} {ask} {} {ask}", change(1), change(2))).unwrap();
    assert_eq!(styled.get(), 2, "the first look, one change; then the time is up");
    js.run(&mut doc, &format!("a.offsetWidth; {} a.offsetWidth; {} a.offsetWidth;", change(3), change(4))).unwrap();
    assert_eq!(laid.get(), 2, "the same for places");
}

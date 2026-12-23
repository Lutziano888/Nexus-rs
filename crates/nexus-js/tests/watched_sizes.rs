//! What a `ResizeObserver` reports comes from the layout the page gets anyway, not from one made just for it.

use std::cell::Cell;
use std::time::Duration;

use nexus_js::{install_layouter, VmScripting};

#[test]
fn a_watched_size_does_not_lay_the_page_out() {
    if !VmScripting::runs_modules() {
        return;
    }
    let mut doc = nexus_dom::parse_html("<body><p id=p>x</p></body>");
    let p = doc.find_first("p").unwrap();
    let mut js = VmScripting::new();
    let view = (1280.0, 800.0);
    let laid_out = Cell::new(0);
    // One turn of the window: the scripts run, then what they changed is laid out.
    let turn = |js: &mut VmScripting, doc: &mut nexus_dom::Document, width: f32| {
        let mut layouter = |_: &mut nexus_dom::Document| {
            laid_out.set(laid_out.get() + 1);
            (vec![(p.index(), [0.0, 0.0, width, 30.0])], view)
        };
        {
            let _measures = install_layouter(&mut layouter);
            js.run_due_timers(doc);
        }
        js.set_layout(vec![(p.index(), [0.0, 0.0, width, 30.0])], view);
        std::thread::sleep(Duration::from_millis(3));
    };
    js.run(&mut doc, "new ResizeObserver((l) => console.log(l[0].contentRect.width)).observe(document.getElementById('p')); document.body.className = 'a';").unwrap();
    for _ in 0..4 {
        turn(&mut js, &mut doc, 120.0);
    }
    assert_eq!(js.take_console(), ["120"]);
    js.run(&mut doc, "document.body.className = 'b';").unwrap();
    for _ in 0..4 {
        turn(&mut js, &mut doc, 200.0);
    }
    assert_eq!(js.take_console(), ["200"]);
    assert_eq!(laid_out.get(), 0);
    // A page that changes something in every turn still hears of it.
    js.run(&mut doc, "let n = 0; setInterval(() => { document.body.className = 'c' + n++; }, 1);").unwrap();
    for _ in 0..12 {
        turn(&mut js, &mut doc, 300.0);
    }
    assert_eq!(js.take_console(), ["300"]);
}

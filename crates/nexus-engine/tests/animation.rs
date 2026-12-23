use std::time::{Duration, Instant};

use nexus_css::{transform_matrix, Device};
use nexus_dom::NodeId;
use nexus_engine::{NoLoader, Page, Update};

const HTML: &str = "<style>
@keyframes spin { from { transform: rotate(0deg) } to { transform: rotate(360deg) } }
@keyframes fade { from { opacity: 0 } to { opacity: 1 } }
@keyframes pulse { 0% { opacity: 1 } 50% { opacity: 0.2 } 100% { opacity: 1 } }
@keyframes grow { to { width: 200px } }
div { opacity: 1; width: 100px }
#s { animation: spin 2s linear infinite }
#f { opacity: 0.5; animation: fade 1s linear forwards }
#g { animation: fade 1s linear 1s both }
#h { animation: fade 1s linear 1s }
#p { animation: pulse 2s linear alternate infinite }
#r { animation: fade 1s linear reverse forwards }
#t { animation: fade 1s linear 2 }
#w { animation: grow 1s linear forwards }
#n { animation: nothing 1s }
</style><div id=s></div><div id=f></div><div id=g></div><div id=h></div><div id=p></div><div id=r></div><div id=t></div><div id=w></div><div id=n></div>";

fn node(p: &Page, id: &str) -> NodeId {
    p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some(id)).unwrap()
}

fn opacity(p: &Page, id: &str) -> f32 {
    p.styles.get(node(p, id)).unwrap().reset.opacity.0
}

fn at(t0: Instant, ms: u64) -> Instant {
    t0 + Duration::from_millis(ms)
}

/// A page whose animations began at `t0`.
fn started() -> (Page, Instant) {
    let mut p = Page::load(HTML.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    let t0 = Instant::now();
    p.tick_animations(t0);
    (p, t0)
}

/// The matrix of the transform of `id`, about the origin 0 0.
fn matrix(p: &Page, id: &str) -> [f32; 6] {
    let st = p.styles.get(node(p, id)).unwrap();
    transform_matrix(&st.reset.transform, [nexus_css::LP::ZERO; 2], (0.0, 0.0, 0.0, 0.0))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_spinner_turns_and_never_stops() {
    let (mut p, t0) = started();
    assert!(p.animating());
    p.tick_animations(at(t0, 500));
    let m = matrix(&p, "s");
    assert!(near(m[0], 0.0) && near(m[1], 1.0), "90 degrees: {m:?}");
    p.tick_animations(at(t0, 3000));
    let m = matrix(&p, "s");
    assert!(near(m[0], -1.0) && near(m[1], 0.0), "180 degrees in the second round: {m:?}");
    p.tick_animations(at(t0, 100_000));
    assert!(p.animating());
}

#[test]
fn fill_forwards_keeps_the_last_value_and_stops_the_clock() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 500));
    assert!(near(opacity(&p, "f"), 0.5));
    p.tick_animations(at(t0, 2000));
    assert!(near(opacity(&p, "f"), 1.0), "held at the 100% frame, not the 0.5 of the style");
    p.tick_animations(at(t0, 3000));
    assert!(near(opacity(&p, "f"), 1.0));
}

#[test]
fn fill_backwards_and_the_delay() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 500));
    assert!(near(opacity(&p, "g"), 0.0), "backwards: the 0% frame while it waits");
    assert!(near(opacity(&p, "h"), 1.0), "no fill: the style's own value");
    p.tick_animations(at(t0, 1500));
    assert!(near(opacity(&p, "g"), 0.5));
    assert!(near(opacity(&p, "h"), 0.5));
    p.tick_animations(at(t0, 2500));
    assert!(near(opacity(&p, "h"), 1.0), "no fill after the end: back to the style");
}

#[test]
fn without_fill_the_end_returns_to_the_style_and_lays_out() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 500));
    assert_eq!(p.tick_animations(at(t0, 2500)), Update::Relayout);
    assert!(near(opacity(&p, "t"), 1.0));
    assert!(near(opacity(&p, "h"), 1.0));
}

#[test]
fn keyframes_in_between_and_alternating_direction() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 1000));
    assert!(near(opacity(&p, "p"), 0.2), "the 50% frame");
    p.tick_animations(at(t0, 500));
    assert!(near(opacity(&p, "p"), 0.6), "half way between 0% and 50%");
    // Second round runs backwards: 2.5 s is a quarter in, reversed: 75%.
    p.tick_animations(at(t0, 2500));
    assert!(near(opacity(&p, "p"), 0.6), "{}", opacity(&p, "p"));
    p.tick_animations(at(t0, 3000));
    assert!(near(opacity(&p, "p"), 0.2));
}

#[test]
fn reverse_and_iterations() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 250));
    assert!(near(opacity(&p, "r"), 0.75));
    p.tick_animations(at(t0, 1500));
    assert!(near(opacity(&p, "r"), 0.0), "reverse forwards ends at the 0% frame");
    p.tick_animations(at(t0, 1500));
    assert!(near(opacity(&p, "t"), 0.5), "the second iteration, half way");
}

#[test]
fn a_size_animation_asks_for_layout_every_step() {
    let (mut p, t0) = started();
    assert_eq!(p.tick_animations(at(t0, 500)), Update::Relayout);
    let st = p.styles.get(node(&p, "w")).unwrap();
    assert_eq!(st.reset.width, nexus_css::SizeC::Lp(nexus_css::LP::px(150.0)));
}

#[test]
fn an_unknown_name_animates_nothing() {
    let (mut p, t0) = started();
    p.tick_animations(at(t0, 500));
    assert!(near(opacity(&p, "n"), 1.0));
}

/// Until its name goes, or the element is not shown for a while, as in Edge.
#[test]
fn an_animation_that_is_over_does_not_begin_again_with_the_next_restyle() {
    let html = "<style>@keyframes fade { from { opacity: 0 } to { opacity: 1 } }
        .a { opacity: 0.8; animation: fade 1s linear } .hidden { display: none } .longer { animation-duration: 4s }</style>
        <div id=box><div id=e class=a></div></div><div id=other></div>";
    let mut p = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    let t0 = Instant::now();
    p.tick_animations(t0);
    p.tick_animations(at(t0, 1100));
    assert!(near(opacity(&p, "e"), 0.8) && !p.animating());
    let set = |p: &mut Page, id: &str, class: &str, ms: u64| {
        let n = node(p, id);
        p.doc.set_attr(n, "class", class);
        p.restyle_at(at(t0, ms));
        p.tick_animations(at(t0, ms));
    };
    set(&mut p, "other", "x", 1200);
    set(&mut p, "e", "a y", 1300);
    assert!(near(opacity(&p, "e"), 0.8) && !p.animating(), "{}", opacity(&p, "e"));
    assert_eq!(p.tick_animations(at(t0, 1400)), Update::None);
    // The box around it goes and comes back.
    set(&mut p, "box", "hidden", 1500);
    assert!(!p.animating());
    set(&mut p, "box", "", 2000);
    p.tick_animations(at(t0, 2250));
    assert!(near(opacity(&p, "e"), 0.25) && p.animating(), "{}", opacity(&p, "e"));
    p.tick_animations(at(t0, 3100));
    assert!(!p.animating());
    // The name goes and comes back.
    set(&mut p, "e", "", 3200);
    set(&mut p, "e", "a", 4000);
    p.tick_animations(at(t0, 4500));
    assert!(near(opacity(&p, "e"), 0.5), "{}", opacity(&p, "e"));
    p.tick_animations(at(t0, 5100));
    assert!(near(opacity(&p, "e"), 0.8) && !p.animating());
    // Longer than it was: it goes on where it would be.
    set(&mut p, "e", "a longer", 6000);
    assert!(near(opacity(&p, "e"), 0.5) && p.animating(), "{}", opacity(&p, "e"));
}

/// What the page hears, in the order and with the times Edge gives.
#[test]
fn the_page_hears_of_start_rounds_and_end() {
    let css = "@keyframes f { from { opacity: 0 } to { opacity: 1 } } @keyframes g { to { opacity: 0.5 } } @keyframes unknown { to { clip-path: inset(3px) } }";
    let events = |style: &str, stop: Option<&str>| -> String {
        let html = format!("<style>{css} .none {{ animation: none }} .hidden {{ display: none }}</style><div id=e></div>");
        let mut p = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
        let n = node(&p, "e");
        let t0 = Instant::now();
        p.doc.set_attr(n, "style", &format!("animation: {style}"));
        p.restyle_at(t0);
        let mut out = Vec::new();
        for ms in (0..600).step_by(10) {
            p.tick_animations(at(t0, ms));
            if let Some(stop) = stop.filter(|_| ms == 60) {
                p.doc.set_attr(n, "style", stop);
                p.restyle_at(at(t0, ms));
            }
            out.extend(p.take_animation_events().into_iter().map(|e| {
                assert_eq!(e.node, n);
                format!("{} {} {:.2}", &e.kind["animation".len()..], e.name, e.elapsed)
            }));
        }
        assert!(!p.animating(), "{style}");
        out.join(", ")
    };
    assert_eq!(events("f 0.2s linear", None), "start f 0.00, end f 0.20");
    assert_eq!(events("f 0.1s linear 3", None), "start f 0.00, iteration f 0.10, iteration f 0.20, end f 0.30");
    assert_eq!(events("f 0.2s linear 0.1s", None), "start f 0.00, end f 0.20");
    assert_eq!(events("f 0.2s linear forwards", None), "start f 0.00, end f 0.20");
    assert_eq!(events("f 0s", None), "start f 0.00, end f 0.00");
    assert_eq!(events("f 0.2s linear -0.1s", None), "start f 0.10, end f 0.20");
    assert_eq!(events("f 0.1s linear, g 0.3s linear", None), "start f 0.00, start g 0.00, end f 0.10, end g 0.30");
    assert_eq!(events("nope 0.1s", None), "");
    assert_eq!(events("f 0.1s linear 1.5", None), "start f 0.00, iteration f 0.10, end f 0.15");
    assert_eq!(events("f 0.1s linear infinite", Some("")), "start f 0.00, cancel f 0.06");
    assert_eq!(events("f 0.1s linear infinite", Some("display: none; animation: f 0.1s linear infinite")), "start f 0.00, cancel f 0.06");
    assert_eq!(events("unknown 0.2s", None), "start unknown 0.00, end unknown 0.20");
}

/// As in Edge: one that goes with the box around it is cancelled, one whose element leaves the page says nothing.
#[test]
fn the_page_hears_when_an_animation_is_hidden_but_not_when_it_is_removed() {
    let html = "<style>@keyframes f { from { opacity: 0 } } #e { animation: f 1s linear } .hidden { display: none }</style><div id=box><div id=e></div></div>";
    for hide in [true, false] {
        let mut p = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
        let (e, around, t0) = (node(&p, "e"), node(&p, "box"), Instant::now());
        p.tick_animations(t0);
        assert_eq!(p.take_animation_events().len(), 1);
        if hide {
            p.doc.set_attr(around, "class", "hidden");
        } else {
            p.doc.detach(e);
        }
        p.restyle_at(at(t0, 100));
        let events = p.take_animation_events();
        assert_eq!(events.iter().map(|e| e.kind).collect::<Vec<_>>(), if hide { vec!["animationcancel"] } else { vec![] });
        assert!(events.iter().all(|e| (e.elapsed - 0.1).abs() < 1e-3), "{events:?}");
        assert!(!p.animating());
    }
}

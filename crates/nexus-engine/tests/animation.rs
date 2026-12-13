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

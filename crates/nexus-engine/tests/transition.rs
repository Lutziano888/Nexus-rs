use std::time::{Duration, Instant};

use nexus_css::{Device, TransformOpC, F32, LP};
use nexus_dom::NodeId;
use nexus_engine::{NoLoader, Page, Update};

const CSS: &str = "<style>
#a { opacity: 1; width: 100px; height: 10px; color: rgb(0,0,0); background-color: rgb(200,0,0); transition: all 1s linear }
#a.x { opacity: 0; width: 200px; color: rgb(100,100,100); background-color: rgb(0,0,200) }
#b { transform: rotate(0deg); transition: transform 1s linear }
#b.x { transform: rotate(90deg) }
#c { transition: opacity 1s linear 0.5s; opacity: 1 }
#c.x { opacity: 0 }
#d { opacity: 1 }
#d.x { opacity: 0 }
</style><div id=a>a</div><div id=b>b</div><div id=c>c</div><div id=d>d</div>";

fn load() -> Page {
    Page::load(CSS.as_bytes(), None, None, &NoLoader, &Device::DESKTOP)
}

fn node(p: &Page, id: &str) -> NodeId {
    p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some(id)).unwrap()
}

fn toggle(p: &mut Page, id: &str, now: Instant) {
    let n = node(p, id);
    p.doc.set_attr(n, "class", "x");
    p.restyle_at(now);
}

fn opacity(p: &Page, id: &str) -> f32 {
    p.styles.get(node(p, id)).unwrap().reset.opacity.0
}

fn at(t0: Instant, ms: u64) -> Instant {
    t0 + Duration::from_millis(ms)
}

#[test]
fn a_change_starts_a_transition_that_runs_to_the_end() {
    let (mut p, t0) = (load(), Instant::now());
    // `c`: opacity only, after a delay of half a second.
    toggle(&mut p, "c", t0);
    assert_eq!(opacity(&p, "c"), 1.0, "still at the start");
    assert!(p.animating());
    assert_eq!(p.tick_animations(at(t0, 1000)), Update::Repaint, "only paint changes");
    assert!((opacity(&p, "c") - 0.5).abs() < 1e-3);
    assert_eq!(p.tick_animations(at(t0, 1500)), Update::Relayout, "at the end: lay out once for the final values");
    assert_eq!(opacity(&p, "c"), 0.0);
    assert!(!p.animating());
    assert_eq!(p.tick_animations(at(t0, 1600)), Update::None);
}

#[test]
fn colors_and_sizes_move_between_their_values() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "a", t0);
    p.tick_animations(at(t0, 500));
    let st = p.styles.get(node(&p, "a")).unwrap();
    assert_eq!(st.inherited.color, nexus_css::Rgba { r: 50, g: 50, b: 50, a: 255 });
    assert_eq!(st.reset.background_color, nexus_css::Rgba { r: 100, g: 0, b: 100, a: 255 });
    assert_eq!(st.reset.width, nexus_css::SizeC::Lp(LP::px(150.0)));
    // Width changes the layout on every step.
    assert_eq!(p.tick_animations(at(t0, 600)), Update::Relayout);
}

#[test]
fn nothing_transitions_without_a_transition_property_or_at_load() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "d", t0);
    assert_eq!(opacity(&p, "d"), 0.0, "no transition: the new value at once");
    assert!(!p.animating());
    // The first style of a page is not a change.
    assert!(!load().animating());
}

#[test]
fn the_delay_holds_the_start_value() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "c", t0);
    p.tick_animations(at(t0, 400));
    assert_eq!(opacity(&p, "c"), 1.0, "inside the delay");
    p.tick_animations(at(t0, 1000));
    assert!((opacity(&p, "c") - 0.5).abs() < 1e-3, "half way after delay + half the duration");
}

#[test]
fn a_new_change_starts_from_where_the_value_is() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "a", t0);
    p.tick_animations(at(t0, 500));
    // Back to the start value half way: the transition turns around from 0.5.
    let n = node(&p, "a");
    p.doc.set_attr(n, "class", "");
    p.restyle_at(at(t0, 500));
    assert!((opacity(&p, "a") - 0.5).abs() < 1e-3);
    p.tick_animations(at(t0, 1000));
    assert!((opacity(&p, "a") - 0.75).abs() < 1e-3, "{}", opacity(&p, "a"));
}

#[test]
fn rotation_goes_through_the_angles_in_between() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "b", t0);
    p.tick_animations(at(t0, 500));
    let st = p.styles.get(node(&p, "b")).unwrap();
    let TransformOpC::Matrix(m) = st.reset.transform[0] else { panic!("{:?}", st.reset.transform) };
    let (c, s) = (45f32.to_radians().cos(), 45f32.to_radians().sin());
    for (got, want) in [(m[0], c), (m[1], s), (m[2], -s), (m[3], c)] {
        assert!((got.0 - want).abs() < 1e-3, "{m:?}");
    }
    assert!(st.reset.transformed);
    let _ = F32(0.0);
}

#[test]
fn a_page_script_change_before_the_first_frame_is_no_transition() {
    let (mut p, t0) = (load(), Instant::now());
    let n = node(&p, "a");
    p.doc.set_attr(n, "class", "x");
    p.restyle_quiet();
    assert_eq!(opacity(&p, "a"), 0.0);
    assert!(!p.animating());
    let _ = t0;
}

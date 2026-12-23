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
    // The way back takes as long as it had come (Edge: 500 ms, 0.75 after 250 of them).
    p.tick_animations(at(t0, 750));
    assert!((opacity(&p, "a") - 0.75).abs() < 1e-3, "{}", opacity(&p, "a"));
    p.tick_animations(at(t0, 1000));
    assert!(opacity(&p, "a") == 1.0 && !p.animating());
}

#[test]
fn rotation_goes_through_the_angles_in_between() {
    let (mut p, t0) = (load(), Instant::now());
    toggle(&mut p, "b", t0);
    p.tick_animations(at(t0, 500));
    let st = p.styles.get(node(&p, "b")).unwrap();
    let TransformOpC::Rotate(a) = st.reset.transform[0] else { panic!("{:?}", st.reset.transform) };
    assert!((a.0 - 45.0).abs() < 1e-3, "{a:?}");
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

/// What the page hears, with the times Edge gives. Edge tells of the starts of several in no fixed order; here it is that
/// of the names, as the specification has it.
#[test]
fn the_page_hears_of_transitions() {
    let events = |base: &str, to: &str, then: &str| -> String {
        let html = "<style>.hidden { display: none } #e { position: relative }</style><div id=p><div id=e>a</div></div>";
        let mut p = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
        let (e, around) = (node(&p, "e"), node(&p, "p"));
        let t0 = Instant::now();
        p.doc.set_attr(e, "style", base);
        p.restyle_at(t0);
        p.tick_animations(t0);
        assert_eq!(p.take_animation_events(), []);
        p.doc.set_attr(e, "style", &format!("{base};{to}"));
        p.restyle_at(t0);
        let mut out = Vec::new();
        for ms in (0..700).step_by(10) {
            p.tick_animations(at(t0, ms));
            if ms == 100 && !then.is_empty() {
                match then {
                    "hide" => drop(p.doc.set_attr(around, "class", "hidden")),
                    "remove" => drop(p.doc.detach(e)),
                    _ => drop(p.doc.set_attr(e, "style", &format!("{base};{to};{then}"))),
                };
                p.restyle_at(at(t0, ms));
            }
            out.extend(p.take_animation_events().into_iter().map(|x| {
                assert_eq!(x.node, e);
                format!("{} {} {:.2}", &x.kind["transition".len()..], x.name, x.elapsed)
            }));
        }
        assert!(!p.animating(), "{base}");
        out.join(", ")
    };
    let all = |base: &str, to: &str| events(&format!("transition: all 0.2s linear; {base}"), to, "");
    let whole = |name: &str| format!("run {name} 0.00, start {name} 0.00, end {name} 0.20");
    let named = |t: &str, to: &str| events(&format!("transition: {t}; opacity: 1; width: 10px"), to, "");
    assert_eq!(named("opacity 0.2s linear", "opacity: 0"), whole("opacity"));
    assert_eq!(named("opacity 0.2s linear 0.1s", "opacity: 0"), whole("opacity"));
    assert_eq!(named("opacity 0.2s linear -0.1s", "opacity: 0"), "run opacity 0.10, start opacity 0.10, end opacity 0.20");
    assert_eq!(named("opacity 0.2s linear -0.3s", "opacity: 0"), "");
    assert_eq!(named("opacity 0s", "opacity: 0"), "");
    assert_eq!(named("opacity 0s linear 0.1s", "opacity: 0"), "run opacity 0.00, start opacity 0.00, end opacity 0.00");
    assert_eq!(named("opacity 0.2s linear", "width: 50px"), "");
    assert_eq!(
        named("width 0.1s, opacity 0.2s", "opacity: 0; width: 50px"),
        "run opacity 0.00, run width 0.00, start opacity 0.00, start width 0.00, end width 0.10, end opacity 0.20"
    );
    assert_eq!(all("opacity: 1", "opacity: 1"), "");
    assert_eq!(all("width: auto", "width: 50px"), "", "there is no way from auto");
    assert_eq!(all("", "transform: translateX(5px)"), whole("transform"));
    // Those that are not moved here end all the same.
    assert_eq!(all("", "visibility: hidden"), whole("visibility"));
    assert_eq!(all("max-height: 10px", "max-height: 50px"), whole("max-height"));
    assert_eq!(all("max-height: none", "max-height: 50px"), "");
    assert_eq!(all("left: 0", "left: 20px"), whole("left"));
    assert_eq!(all("box-shadow: none", "box-shadow: 0 0 3px red"), whole("box-shadow"));
    assert_eq!(all("margin: 0", "margin-left: 4px"), whole("margin-left"));
    assert_eq!(all("", "display: none"), "");
    // What comes in between.
    let midway = |delay: &str, then: &str| events(&format!("transition: opacity 0.2s linear {delay}; opacity: 1"), "opacity: 0", then);
    assert_eq!(midway("0s", "hide"), "run opacity 0.00, start opacity 0.00, cancel opacity 0.10");
    assert_eq!(midway("0.2s", "hide"), "run opacity 0.00, cancel opacity 0.00");
    assert_eq!(midway("0s", "transition: none"), "run opacity 0.00, start opacity 0.00, cancel opacity 0.10");
    assert_eq!(midway("0s", "remove"), "run opacity 0.00, start opacity 0.00");
    let again = "run opacity 0.00, start opacity 0.00, cancel opacity 0.10, run opacity 0.00, start opacity 0.00, end opacity";
    assert_eq!(midway("0s", "opacity: 0.2"), format!("{again} 0.20"));
    assert_eq!(midway("0s", "opacity: 1"), format!("{again} 0.10"), "back takes as long as it came");
}

/// What was not displayed has no value to start from, as in Edge.
#[test]
fn nothing_transitions_while_it_appears() {
    let html = "<style>#p { display: none } #p.x { display: block } #e { opacity: 0; transition: opacity 1s linear } #p.x #e { opacity: 1 }</style><div id=p><div id=e>a</div></div>";
    let mut p = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    toggle(&mut p, "p", Instant::now());
    assert_eq!(opacity(&p, "e"), 1.0);
    assert!(!p.animating());
    assert_eq!(p.take_animation_events(), []);
}

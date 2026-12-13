use nexus_css::*;
use nexus_dom::parse_html;

fn computed(css: &str) -> ComputedStyle {
    let doc = parse_html("<p id=t></p>");
    let sheet = parse_stylesheet(&format!("p{{{css}}}"), Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    let n = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("t")).unwrap();
    map.get(n).unwrap().clone()
}

fn of(css: &str, prop: &str) -> Option<(f32, f32, Timing)> {
    computed(css).reset.transition_for(prop)
}

const EASE: Timing = Timing::Bezier([F32(0.25), F32(0.1), F32(0.25), F32(1.0)]);

#[test]
fn nothing_transitions_by_default() {
    assert_eq!(of("color: red", "opacity"), None);
    assert_eq!(of("transition: none", "opacity"), None);
    // A zero duration and a zero delay: no transition.
    assert_eq!(of("transition: opacity 0s", "opacity"), None);
}

#[test]
fn the_shorthand_in_any_order() {
    assert_eq!(of("transition: opacity 0.3s", "opacity"), Some((0.3, 0.0, EASE)));
    assert_eq!(of("transition: opacity 0.3s", "color"), None);
    assert_eq!(of("transition: 300ms linear 100ms opacity", "opacity"), Some((0.3, 0.1, Timing::Bezier([F32(0.0), F32(0.0), F32(1.0), F32(1.0)]))));
    assert_eq!(of("transition: all 1s", "background-color").map(|t| t.0), Some(1.0));
    assert_eq!(of("transition: 2s", "width").map(|t| t.0), Some(2.0), "all is the default property");
}

#[test]
fn a_list_of_transitions_the_last_match_wins() {
    let css = "transition: opacity 1s, transform 2s ease-in, opacity 3s";
    assert_eq!(of(css, "opacity").map(|t| t.0), Some(3.0));
    assert_eq!(of(css, "transform").map(|t| t.0), Some(2.0));
    assert_eq!(of(css, "color"), None);
    assert_eq!(of("transition: all 1s, color 5s", "color").map(|t| t.0), Some(5.0));
}

#[test]
fn longhands_repeat_to_the_length_of_the_property_list() {
    let css = "transition-property: opacity, color, width; transition-duration: 1s, 2s; transition-delay: 0.5s";
    assert_eq!(of(css, "opacity").map(|t| (t.0, t.1)), Some((1.0, 0.5)));
    assert_eq!(of(css, "color").map(|t| (t.0, t.1)), Some((2.0, 0.5)));
    assert_eq!(of(css, "width").map(|t| (t.0, t.1)), Some((1.0, 0.5)), "the duration list starts over");
}

#[test]
fn timing_functions_parse() {
    let t = |css: &str| of(&format!("transition: opacity 1s {css}"), "opacity").unwrap().2;
    assert_eq!(t("ease-in"), Timing::Bezier([F32(0.42), F32(0.0), F32(1.0), F32(1.0)]));
    assert_eq!(t("cubic-bezier(0.1, 0.7, 1, 0.1)"), Timing::Bezier([F32(0.1), F32(0.7), F32(1.0), F32(0.1)]));
    assert_eq!(t("steps(4, end)"), Timing::Steps(4, false));
    assert_eq!(t("steps(3, jump-start)"), Timing::Steps(3, true));
    assert_eq!(t("step-start"), Timing::Steps(1, true));
    // x outside 0 ..= 1 is invalid: the whole declaration is dropped.
    assert_eq!(of("transition: opacity 1s cubic-bezier(2, 0, 1, 1)", "opacity"), None);
}

#[test]
fn easing_curves() {
    let lin = Timing::Bezier([F32(0.0), F32(0.0), F32(1.0), F32(1.0)]);
    assert!((lin.at(0.3) - 0.3).abs() < 1e-3);
    assert_eq!((EASE.at(0.0), EASE.at(1.0)), (0.0, 1.0));
    assert!(EASE.at(0.5) > 0.7 && EASE.at(0.5) < 0.9, "ease starts fast: {}", EASE.at(0.5));
    let steps = Timing::Steps(4, false);
    assert_eq!((steps.at(0.0), steps.at(0.24), steps.at(0.25), steps.at(0.99), steps.at(1.0)), (0.0, 0.0, 0.25, 0.75, 1.0));
    assert_eq!(Timing::Steps(2, true).at(0.0), 0.5);
    assert_eq!(lin.at(-1.0), 0.0);
    assert_eq!(lin.at(2.0), 1.0);
}

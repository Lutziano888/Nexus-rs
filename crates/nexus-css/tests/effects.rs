use nexus_css::*;
use nexus_dom::parse_html;

fn computed(css: &str) -> ComputedStyle {
    let doc = parse_html("<p id=t></p>");
    let sheet = parse_stylesheet(&format!("p{{{css}}}"), Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    let n = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("t")).unwrap();
    map.get(n).unwrap().clone()
}

fn f(v: f32) -> F32 {
    F32(v)
}

#[test]
fn filter_functions() {
    let s = computed("filter: blur(4px) brightness(150%) grayscale(.5) hue-rotate(90deg) invert() opacity(0.5)");
    assert_eq!(
        &*s.reset.filter,
        &[
            FilterOpC::Blur(f(4.0)),
            FilterOpC::Brightness(f(1.5)),
            FilterOpC::Grayscale(f(0.5)),
            FilterOpC::HueRotate(f(90.0)),
            FilterOpC::Invert(f(1.0)),
            FilterOpC::Opacity(f(0.5)),
        ]
    );
    assert!(computed("filter: none").reset.filter.is_empty());
    assert!(computed("filter: blur(2px) bogus(1)").reset.filter.is_empty(), "invalid value is dropped");
    let s = computed("filter: drop-shadow(2px 3px 4px red)");
    assert!(matches!(s.reset.filter[0], FilterOpC::DropShadow { .. }));
}

#[test]
fn backdrop_filter_and_blend_mode() {
    assert_eq!(computed("backdrop-filter: blur(10px)").reset.backdrop_filter.len(), 1);
    assert_eq!(computed("mix-blend-mode: multiply").reset.mix_blend_mode, BlendMode::Multiply);
    assert_eq!(computed("mix-blend-mode: soft-light").reset.mix_blend_mode, BlendMode::SoftLight);
    assert_eq!(computed("").reset.mix_blend_mode, BlendMode::Normal);
}

#[test]
fn clip_path_shapes() {
    assert!(computed("clip-path: none").reset.clip_path.is_none());
    assert!(matches!(computed("clip-path: inset(10px 20px round 5px)").reset.clip_path.as_deref(), Some(ClipShapeC::Inset { .. })));
    assert!(matches!(computed("clip-path: circle(40% at 50% 50%)").reset.clip_path.as_deref(), Some(ClipShapeC::Circle { .. })));
    assert!(matches!(computed("clip-path: ellipse(40% 30% at 10px 10px)").reset.clip_path.as_deref(), Some(ClipShapeC::Ellipse { .. })));
    match computed("clip-path: polygon(50% 0%, 100% 100%, 0% 100%)").reset.clip_path.as_deref() {
        Some(ClipShapeC::Polygon(p)) => assert_eq!(p.len(), 3),
        other => panic!("{other:?}"),
    }
    assert!(computed("clip-path: bogus(1)").reset.clip_path.is_none());
}

#[test]
fn prefixed_names_work() {
    assert_eq!(computed("-webkit-backdrop-filter: blur(2px)").reset.backdrop_filter.len(), 1);
    assert_eq!(computed("-webkit-filter: blur(2px)").reset.filter.len(), 1);
    assert!(!computed("-webkit-transform: rotate(5deg)").reset.transform.is_empty());
}

use nexus_css::*;
use nexus_dom::parse_html;

fn computed(css: &str) -> ComputedStyle {
    let doc = parse_html("<p id=t></p>");
    let sheet = parse_stylesheet(&format!("p{{{css}}}"), Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    let n = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("t")).unwrap();
    map.get(n).unwrap().clone()
}

/// Where the point (x, y) lands for `css` on the box (0, 0, 100, 50).
fn map(css: &str, x: f32, y: f32) -> (f32, f32) {
    let st = computed(css);
    let m = transform_matrix(&st.reset.transform, st.reset.transform_origin, (0.0, 0.0, 100.0, 50.0));
    let (px, py) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    ((px * 100.0).round() / 100.0, (py * 100.0).round() / 100.0)
}

#[test]
fn rotate_turns_about_the_center() {
    assert_eq!(map("transform: rotate(90deg)", 100.0, 25.0), (50.0, 75.0));
    assert_eq!(map("transform: rotate(0.25turn)", 100.0, 25.0), (50.0, 75.0));
    assert_eq!(map("transform: rotate(180deg)", 0.0, 0.0), (100.0, 50.0));
}

#[test]
fn scale_and_skew() {
    assert_eq!(map("transform: scale(2); transform-origin: 0 0", 10.0, 10.0), (20.0, 20.0));
    assert_eq!(map("transform: scale(2, 3); transform-origin: 0 0", 10.0, 10.0), (20.0, 30.0));
    assert_eq!(map("transform: scaleX(2) scaleY(0.5); transform-origin: 0 0", 10.0, 10.0), (20.0, 5.0));
    assert_eq!(map("transform: skewX(45deg); transform-origin: 0 0", 0.0, 10.0), (10.0, 10.0));
    assert_eq!(map("transform: skewY(45deg); transform-origin: 0 0", 10.0, 0.0), (10.0, 10.0));
    assert_eq!(map("transform: matrix(1,0,0,1,5,6); transform-origin: 0 0", 1.0, 1.0), (6.0, 7.0));
}

#[test]
fn the_order_of_functions_matters() {
    let o = "; transform-origin: 0 0";
    assert_eq!(map(&format!("transform: translate(10px, 5px) scale(2){o}"), 1.0, 1.0), (12.0, 7.0));
    assert_eq!(map(&format!("transform: scale(2) translate(10px, 5px){o}"), 1.0, 1.0), (22.0, 12.0));
    // Percentages of translate refer to the box.
    assert_eq!(map(&format!("transform: scale(2) translate(10%, 20%){o}"), 0.0, 0.0), (20.0, 20.0));
}

#[test]
fn transform_origin_keywords_lengths_and_percentages() {
    assert_eq!(map("transform: scale(2); transform-origin: left top", 10.0, 10.0), (20.0, 20.0));
    assert_eq!(map("transform: scale(2); transform-origin: right bottom", 100.0, 50.0), (100.0, 50.0));
    assert_eq!(map("transform: scale(2); transform-origin: 100% 0", 100.0, 0.0), (100.0, 0.0));
    assert_eq!(map("transform: scale(2); transform-origin: 10px 20px", 10.0, 20.0), (10.0, 20.0));
    assert_eq!(map("transform: scale(2); transform-origin: top", 50.0, 0.0), (50.0, 0.0));
    assert_eq!(map("transform: scale(2); transform-origin: 20px", 20.0, 25.0), (20.0, 25.0));
    assert_eq!(map("transform: scale(2); transform-origin: 0 0 10px", 10.0, 10.0), (20.0, 20.0));
}

#[test]
fn only_translations_keep_the_layout_path() {
    let st = computed("transform: translate(10px, 5px)");
    assert!(st.reset.transform.is_empty());
    assert_eq!(st.reset.translate[0], LP::px(10.0));
    let st = computed("transform: translate(10px) rotate(1deg)");
    assert_eq!(st.reset.transform.len(), 2);
    assert!(st.reset.transformed);
    assert_eq!(st.reset.translate, [LP::ZERO; 2]);
    assert!(computed("transform: none").reset.transform.is_empty());
}

#[test]
fn invalid_transform_is_dropped_and_matrix_is_identity_without_ops() {
    assert!(computed("transform: rotate(1px)").reset.transform.is_empty());
    assert!(!computed("transform: rotate(1px)").reset.transformed);
    let m = transform_matrix(&[], [LP::ZERO; 2], (3.0, 4.0, 5.0, 6.0));
    assert_eq!(m, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
}

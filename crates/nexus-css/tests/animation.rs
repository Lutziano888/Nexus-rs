use nexus_css::*;
use nexus_dom::parse_html;

fn computed(css: &str) -> ComputedStyle {
    let doc = parse_html("<p id=t></p>");
    let sheet = parse_stylesheet(&format!("p{{{css}}}"), Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    let n = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("t")).unwrap();
    map.get(n).unwrap().clone()
}

fn anims(css: &str) -> Vec<AnimationC> {
    computed(css).reset.animations()
}

#[test]
fn keyframes_are_collected_by_name_with_their_offsets() {
    let sheet = parse_stylesheet(
        "@keyframes spin { from { transform: rotate(0deg) } 50%, 60% { opacity: .5 } to { transform: rotate(360deg) } }
         @keyframes spin { 0% { opacity: 0 } 100% { opacity: 1 } }
         @keyframes Other { to { color: red } }",
        Origin::Author,
    );
    let k = sheet.keyframes("spin").expect("the last rule of that name");
    let offsets: Vec<f32> = k.frames.iter().map(|f| f.0).collect();
    assert_eq!(offsets, [0.0, 1.0]);
    assert_eq!(k.frames[0].1.decls.len(), 1);
    assert!(sheet.keyframes("Other").is_some());
    assert!(sheet.keyframes("other").is_none(), "names are case-sensitive");
    let sheet = parse_stylesheet("@keyframes a { 100% { color: red } from { color: blue } 50%, 10% { color: green } 150% { color: red } }", Origin::Author);
    let offsets: Vec<f32> = sheet.keyframes("a").unwrap().frames.iter().map(|f| f.0).collect();
    assert_eq!(offsets, [0.0, 0.1, 0.5, 1.0], "sorted, and 150% is dropped");
}

#[test]
fn the_shorthand_and_its_defaults() {
    let a = &anims("animation: spin 2s linear infinite")[0];
    assert_eq!(&*a.name, "spin");
    assert_eq!((a.duration, a.delay, a.iterations), (2.0, 0.0, f32::INFINITY));
    assert_eq!(a.timing, Timing::Bezier([F32(0.0), F32(0.0), F32(1.0), F32(1.0)]));
    assert_eq!((a.alternate, a.reverse), (false, false));
    let b = &anims("animation: 500ms ease-in 1s 3 alternate-reverse both fade")[0];
    assert_eq!(&*b.name, "fade");
    assert_eq!((b.duration, b.delay, b.iterations), (0.5, 1.0, 3.0));
    assert_eq!((b.alternate, b.reverse, b.fill_forwards, b.fill_backwards), (true, true, true, true));
    let c = &anims("animation: x 1s forwards")[0];
    assert_eq!((c.fill_forwards, c.fill_backwards), (true, false));
    assert_eq!(c.iterations, 1.0);
}

#[test]
fn lists_and_longhands() {
    let l = anims("animation: a 1s, b 2s infinite");
    assert_eq!(l.len(), 2);
    assert_eq!((&*l[1].name, l[1].duration, l[1].iterations), ("b", 2.0, f32::INFINITY));
    let l = anims("animation-name: a, b; animation-duration: 1s; animation-iteration-count: 2, infinite; animation-fill-mode: both");
    assert_eq!(l.len(), 2);
    assert_eq!((l[0].duration, l[1].duration), (1.0, 1.0));
    assert_eq!((l[0].iterations, l[1].iterations), (2.0, f32::INFINITY));
    assert!(l[0].fill_forwards && l[1].fill_backwards);
}

#[test]
fn none_and_zero_durations() {
    assert!(anims("animation: none").is_empty());
    assert!(anims("color: red").is_empty());
    // A zero duration still runs (it may fill), as the list entry says.
    assert_eq!(anims("animation: a 0s")[0].duration, 0.0);
    assert!(anims("animation: a -1s").is_empty(), "a negative duration is invalid");
}

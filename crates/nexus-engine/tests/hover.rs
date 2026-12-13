use nexus_css::Device;
use nexus_dom::NodeId;
use nexus_engine::{NoLoader, Page, Update};

const HTML: &str = "<style>
#a { color: rgb(0,0,0); } #a:hover { color: rgb(255,0,0) }
#b { width: 100px } #b:hover { width: 200px }
#c { opacity: 1; transition: opacity 1s linear } #c:hover { opacity: 0 }
#d:active { background-color: rgb(0,0,255) }
#e { color: rgb(1,2,3) } #e:hover span { color: rgb(9,9,9) }
</style><p id=a>a</p><p id=b>b</p><p id=c>c</p><p id=d>d</p><div id=e><span id=s>s</span></div><p id=f>f</p>";

fn load() -> Page {
    let mut p = Page::load(HTML.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    let mut fonts = nexus_text::Fonts::from_static(&[nexus_text::testfont::test()], "Test");
    p.layout(&mut fonts);
    p
}

fn node(p: &Page, id: &str) -> NodeId {
    p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some(id)).unwrap()
}

fn color(p: &Page, id: &str) -> u8 {
    p.styles.get(node(p, id)).unwrap().inherited.color.r
}

#[test]
fn hover_on_a_color_repaints_only() {
    let mut p = load();
    let a = node(&p, "a");
    assert_eq!(p.set_hover(Some(a)), Update::Repaint);
    assert_eq!(color(&p, "a"), 255);
    assert_eq!(p.set_hover(Some(a)), Update::None, "same element again");
    assert_eq!(p.set_hover(None), Update::Repaint);
    assert_eq!(color(&p, "a"), 0);
}

#[test]
fn hover_that_moves_a_box_relayouts() {
    let mut p = load();
    let b = node(&p, "b");
    assert_eq!(p.set_hover(Some(b)), Update::Relayout);
}

#[test]
fn hover_without_a_stateful_rule_does_nothing() {
    let mut p = load();
    let f = node(&p, "f");
    assert_eq!(p.set_hover(Some(f)), Update::None);
}

#[test]
fn hover_starts_a_transition() {
    let mut p = load();
    let c = node(&p, "c");
    p.set_hover(Some(c));
    assert!(p.animating());
    assert_eq!(p.styles.get(c).unwrap().reset.opacity.0, 1.0, "starts where it was");
}

#[test]
fn active_matches_while_pressed() {
    let mut p = load();
    let d = node(&p, "d");
    assert_eq!(p.set_active(Some(d)), Update::Repaint);
    assert_eq!(p.styles.get(d).unwrap().reset.background_color.b, 255);
    assert_eq!(p.set_active(None), Update::Repaint);
}

#[test]
fn hover_reaches_a_descendant_through_the_ancestor() {
    let mut p = load();
    let s = node(&p, "s");
    assert_eq!(p.set_hover(Some(s)), Update::Repaint);
    assert_eq!(color(&p, "s"), 9);
}

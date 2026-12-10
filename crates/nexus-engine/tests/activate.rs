use nexus_dom::{parse_html, Document, NodeId};
use nexus_engine::{activate, is_clickable};

fn id(doc: &Document, name: &str) -> NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(name)).unwrap()
}

#[test]
fn label_toggles_its_checkbox_and_a_click_on_the_checkbox_does_too() {
    let mut doc = parse_html("<input type=checkbox id=c><label for=c id=l>x<b id=b>y</b></label><label id=w><input id=i type=checkbox></label>");
    let (c, b) = (id(&doc, "c"), id(&doc, "b"));
    assert_eq!(activate(&mut doc, b), Some(c));
    assert!(doc.attr(c, "checked").is_some());
    assert_eq!(activate(&mut doc, c), Some(c));
    assert!(doc.attr(c, "checked").is_none());
    // A label around its input: one click toggles once.
    let (w, i) = (id(&doc, "w"), id(&doc, "i"));
    assert_eq!(activate(&mut doc, w), Some(i));
    assert!(doc.attr(i, "checked").is_some());
    assert_eq!(activate(&mut doc, i), Some(i));
    assert!(doc.attr(i, "checked").is_none());
}

#[test]
fn radio_buttons_of_a_group_exclude_each_other_and_disabled_ones_stay() {
    let mut doc = parse_html("<form><input type=radio name=g id=a checked><input type=radio name=g id=b><input type=checkbox id=d disabled></form>");
    let (a, b, d) = (id(&doc, "a"), id(&doc, "b"), id(&doc, "d"));
    assert_eq!(activate(&mut doc, b), Some(b));
    assert!(doc.attr(a, "checked").is_none() && doc.attr(b, "checked").is_some());
    assert_eq!(activate(&mut doc, b), None);
    assert_eq!(activate(&mut doc, d), None);
}

#[test]
fn summary_toggles_details_and_clickable_things_are_found() {
    let mut doc = parse_html("<details id=d><summary id=s>t</summary>x</details><p id=p>a<span id=o onclick='f()'>b</span></p><a id=a href=/x>l</a><a id=n>m</a>");
    let (d, s) = (id(&doc, "d"), id(&doc, "s"));
    assert_eq!(activate(&mut doc, s), Some(d));
    assert!(doc.attr(d, "open").is_some());
    assert_eq!(activate(&mut doc, s), Some(d));
    assert!(doc.attr(d, "open").is_none());
    let p = id(&doc, "p");
    assert_eq!(activate(&mut doc, p), None);
    assert!(is_clickable(&doc, s) && is_clickable(&doc, id(&doc, "o")) && is_clickable(&doc, id(&doc, "a")));
    assert!(!is_clickable(&doc, id(&doc, "p")) && !is_clickable(&doc, id(&doc, "n")));
}

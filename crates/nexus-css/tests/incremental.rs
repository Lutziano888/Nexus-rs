//! Restyling only what the changes of a script can reach gives the same styles as styling everything again.

use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

fn node(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).unwrap()
}

/// Styles `html` with `css`, runs `mutate` on the document and styles again from the changes it made; every
/// element must then have the style a full computation gives. Returns how many elements were looked at again.
fn check(html: &str, css: &str, mutate: impl Fn(&mut Document)) -> usize {
    let mut d = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let device = Device::DESKTOP;
    let ix = Interaction::default();
    let index = RuleIndex::new(&[&sheet], &device);
    let old = compute_styles_indexed(&d, &index, &nexus_css::Scopes::default(), &device, ix);
    d.track_changes();
    mutate(&mut d);
    let changes = d.take_changes().expect("the changes are known");
    let dirty = dirty_for_changes(&d, &changes, index.reach());
    let partial = recompute_styles(&d, &index, &nexus_css::Scopes::default(), &device, ix, &old, &dirty);
    let full = compute_styles_indexed(&d, &index, &nexus_css::Scopes::default(), &device, ix);
    for i in 0..d.len() {
        let n = NodeId::from_index(i);
        let name = format!("node {i} <{}> id={:?}", d.local_name(n).unwrap_or("-"), d.attr(n, "id"));
        assert_eq!(partial.get(n), full.get(n), "{name}: style");
        assert_eq!(partial.before(n), full.before(n), "{name}: ::before");
        assert_eq!(partial.after(n), full.after(n), "{name}: ::after");
    }
    dirty.len()
}

const LIST: &str = "<div id=box><ul id=list><li id=a>a</li><li id=b>b</li><li id=c>c</li></ul><p id=p>p</p><div id=empty></div></div>";

#[test]
fn a_class_reaches_descendants_and_children() {
    let css = "#box.on li{color:red} #box.on > p{color:blue} li{color:black}";
    check(LIST, css, |d| {
        let b = node(d, "box");
        d.set_attr(b, "class", "on");
    });
}

#[test]
fn a_class_reaches_following_siblings() {
    let css = "ul.on + p{color:red} ul.on ~ div{color:blue} li.hot + li{color:green}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "class", "on");
        let a = node(d, "a");
        d.set_attr(a, "class", "hot");
    });
}

#[test]
fn removing_an_attribute_restyles_like_a_full_pass() {
    let css = "[data-x] li{color:red} li[title]{color:blue}";
    let html = "<div id=box data-x=1><ul id=list><li id=a title=t>a</li><li id=b>b</li></ul></div>";
    check(html, css, |d| {
        let b = node(d, "box");
        d.remove_attr(b, "data-x");
        let a = node(d, "a");
        d.remove_attr(a, "title");
    });
}

#[test]
fn inline_style_reaches_inheriting_children() {
    let css = "li{margin:1px}";
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "style", "color:red;font-size:30px");
    });
    assert!(n >= 1);
}

#[test]
fn an_inserted_element_shifts_nth_child() {
    let css = "li:first-child{color:red} li:nth-child(2){color:blue} li:nth-child(odd){margin:3px}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let a = node(d, "a");
        let li = d.create_element("li");
        d.insert_before(a, li);
        assert_eq!(d.parent_element(li), Some(l));
    });
}

#[test]
fn an_appended_element_changes_the_last_child() {
    let css = "li:last-child{color:red} li:nth-last-child(2){color:blue} li{color:black}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
    });
}

#[test]
fn a_removed_element_changes_siblings() {
    let css = "li:last-child{color:red} li:nth-last-child(2){color:blue} li:first-child{margin:2px} li + li{padding:4px}";
    check(LIST, css, |d| {
        let c = node(d, "c");
        d.detach(c);
    });
    check(LIST, css, |d| {
        let a = node(d, "a");
        d.detach(a);
    });
}

#[test]
fn a_moved_element_is_removed_and_added() {
    let css = "li:last-child{color:red} li:first-child{margin:2px} p ~ li{color:blue}";
    check(LIST, css, |d| {
        let a = node(d, "a");
        let l = node(d, "list");
        d.append(l, a);
    });
}

#[test]
fn empty_follows_children_and_text() {
    let css = "div:empty{color:red} div:empty + p{color:blue} #box{margin:1px}";
    check(LIST, css, |d| {
        let e = node(d, "empty");
        let s = d.create_element("span");
        d.append(e, s);
    });
    check(LIST, css, |d| {
        let e = node(d, "empty");
        d.set_text_content(e, "now not empty");
    });
    check("<div id=x>text</div><p>q</p>", css, |d| {
        let x = node(d, "x");
        d.set_text_content(x, "");
    });
}

#[test]
fn not_and_is_follow_the_classes() {
    let css = "li:not(.off){color:red} :is(.on, .hot) li{color:blue} li:not(.off) + li{margin:2px}";
    check(LIST, css, |d| {
        let a = node(d, "a");
        d.set_attr(a, "class", "off");
        let l = node(d, "list");
        d.set_attr(l, "class", "hot");
    });
}

#[test]
fn a_subtree_built_apart_and_added_is_styled() {
    let css = "section .x{color:red} section > .y{color:blue} .x:first-child{margin:2px} section::before{content:'a'}";
    check(LIST, css, |d| {
        let b = node(d, "box");
        let s = d.create_element("section");
        let x = d.create_element("span");
        d.set_attr(x, "class", "x");
        let y = d.create_element("span");
        d.set_attr(y, "class", "y");
        d.append(s, x);
        d.append(s, y);
        // Changed while apart: not listed, but it comes with the subtree.
        d.set_attr(y, "class", "y x");
        d.append(b, s);
    });
}

#[test]
fn what_is_added_and_removed_again_costs_nothing() {
    let css = "li{color:red}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
        d.detach(li);
    });
}

#[test]
fn a_leaf_change_looks_at_one_element() {
    let css = "li.on{color:red} li{margin:1px} ul li:first-child{padding:1px}";
    let n = check(LIST, css, |d| {
        let c = node(d, "c");
        d.set_attr(c, "class", "on");
    });
    assert_eq!(n, 1, "no sibling or structural selector is in the rules");
}

#[test]
fn an_appended_item_looks_at_the_new_one_only_without_structural_rules() {
    let css = "li{color:red} li.on{color:blue}";
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
    });
    assert_eq!(n, 1);
}

#[test]
fn an_unknown_change_list_means_a_full_pass() {
    let mut d = parse_html(LIST);
    assert!(d.take_changes().is_none(), "not tracking yet");
    d.track_changes();
    let a = node(&d, "a");
    d.node_mut(a); // raw access: nothing is known about what changed
    assert!(d.take_changes().is_none());
    let b = node(&d, "b");
    d.set_attr(b, "class", "x");
    assert_eq!(d.take_changes().map(|c| c.len()), Some(1));
}

#[test]
fn styles_with_the_same_custom_properties_are_equal() {
    // The same properties, set in another order and held in other maps, make equal styles.
    let mut d = parse_html("<div id=a style='--a:1;--b:2;--c:3;--d:4;--e:5;--f:6'>x</div><div id=b style='--f:6;--e:5;--d:4;--c:3;--b:2;--a:1'>x</div>");
    let sheet = parse_stylesheet("", Origin::Author);
    let m = compute_styles_in(&d, &[&sheet], &Device::DESKTOP, Interaction::default());
    assert_eq!(m.get(node(&d, "a")), m.get(node(&d, "b")));
    let b = node(&d, "b");
    d.set_attr(b, "style", "--a:1;--b:2;--c:3;--d:4;--e:5;--f:7");
    let m = compute_styles_in(&d, &[&sheet], &Device::DESKTOP, Interaction::default());
    assert_ne!(m.get(node(&d, "a")), m.get(node(&d, "b")));
}

#[test]
fn an_attribute_only_asked_about_on_the_subject_stays_on_it() {
    let css = "ul[title]{color:red} li[data-open]{margin:2px} [data-open] li{padding:1px}";
    // `title` is only on the subject of a rule: only the list is looked at.
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "title", "t");
    });
    assert_eq!(n, 1);
    // `data-open` is asked about on an ancestor too: the items below are looked at.
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "data-open", "");
    });
    assert_eq!(n, 4);
}

#[test]
fn table_attributes_reach_the_cells() {
    let css = "td{color:red}";
    let html = "<table id=t><tr><td id=c>x</td></tr></table>";
    check(html, css, |d| {
        let t = node(d, "t");
        d.set_attr(t, "cellpadding", "5");
    });
    check(html, css, |d| {
        let t = node(d, "t");
        d.set_attr(t, "border", "1");
    });
}

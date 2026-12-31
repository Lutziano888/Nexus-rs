use nexus_dom::*;

fn el(doc: &mut Document, name: &str) -> NodeId {
    doc.create(NodeData::Element(Box::new(ElementData {
        name: QualName::new(None, ns!(html), LocalName::from(name)),
        attrs: vec![],
        template_contents: None,
    })))
}

fn text(doc: &mut Document, s: &str) -> NodeId {
    doc.create(NodeData::Text(s.to_string()))
}

fn names(doc: &Document, p: NodeId) -> Vec<String> {
    doc.children(p)
        .map(|c| doc.local_name(c).unwrap_or("#text").to_string())
        .collect()
}

#[test]
fn append_keeps_order() {
    let mut d = Document::new();
    let root = d.root();
    for n in ["a", "b", "c"] {
        let e = el(&mut d, n);
        d.append(root, e);
    }
    assert_eq!(names(&d, root), ["a", "b", "c"]);
}

#[test]
fn insert_before_first_and_middle() {
    let mut d = Document::new();
    let root = d.root();
    let a = el(&mut d, "a");
    let c = el(&mut d, "c");
    d.append(root, a);
    d.append(root, c);
    let b = el(&mut d, "b");
    d.insert_before(c, b);
    let z = el(&mut d, "z");
    d.insert_before(a, z);
    assert_eq!(names(&d, root), ["z", "a", "b", "c"]);
    assert_eq!(d.node(z).parent, Some(root));
}

#[test]
fn detach_relinks_siblings() {
    let mut d = Document::new();
    let root = d.root();
    let a = el(&mut d, "a");
    let b = el(&mut d, "b");
    let c = el(&mut d, "c");
    d.append(root, a);
    d.append(root, b);
    d.append(root, c);
    d.detach(b);
    assert_eq!(names(&d, root), ["a", "c"]);
    assert!(d.node(b).parent.is_none());
    d.detach(c);
    assert_eq!(d.node(root).last_child, Some(a));
}

#[test]
fn append_moves_existing_child() {
    let mut d = Document::new();
    let root = d.root();
    let p1 = el(&mut d, "p1");
    let p2 = el(&mut d, "p2");
    d.append(root, p1);
    d.append(root, p2);
    let x = el(&mut d, "x");
    d.append(p1, x);
    d.append(p2, x);
    assert_eq!(d.children(p1).count(), 0);
    assert_eq!(d.node(x).parent, Some(p2));
}

#[test]
fn text_content_concatenates_descendants() {
    let mut d = Document::new();
    let div = el(&mut d, "div");
    let root = d.root();
    d.append(root, div);
    let a = text(&mut d, "a");
    let span = el(&mut d, "span");
    let b = text(&mut d, "b");
    d.append(div, a);
    d.append(div, span);
    d.append(span, b);
    assert_eq!(d.text_content(div), "ab");
    assert_eq!(d.find_first("span"), Some(span));
}

#[test]
fn node_is_compact() {
    // 56, not 48: text/comment/doctype are owned `String`s (24 B) instead of `StrTendril` (16 B), which is
    // what makes `Document` and so `Page` `Send`.
    assert!(std::mem::size_of::<Node>() <= 56, "Node is {} bytes", std::mem::size_of::<Node>());
    assert_eq!(std::mem::size_of::<Option<NodeId>>(), 4);
}

#[test]
fn parent_element_skips_document_root() {
    let d = parse_html("<p>x");
    let html = d.find_first("html").unwrap();
    let body = d.find_first("body").unwrap();
    assert_eq!(d.parent_element(html), None);
    assert_eq!(d.parent_element(body), Some(html));
    let kids: Vec<_> = d.element_children(html).map(|c| d.local_name(c).unwrap().to_string()).collect();
    assert_eq!(kids, ["head", "body"]);
    assert_eq!(body.index(), body.index());
}

/// Whether `f` made the style sheets of the document worth another look.
fn sheets_touched(d: &mut Document, f: impl FnOnce(&mut Document)) -> bool {
    let before = d.sheets_version();
    f(d);
    d.sheets_version() != before
}

#[test]
fn the_sheets_version_goes_up_with_the_sheets_and_with_nothing_else() {
    let mut d = Document::new();
    let root = d.root();
    let (body, style, css, out) = (el(&mut d, "body"), el(&mut d, "style"), text(&mut d, "a{}"), el(&mut d, "div"));
    let (link, inner) = (el(&mut d, "link"), el(&mut d, "p"));
    d.append(root, body);
    // Everything else a page does.
    assert!(!sheets_touched(&mut d, |d| {
        d.append(body, out);
        d.set_attr(out, "style", "color:red");
        d.set_attr(out, "class", "x");
        d.set_text_content(out, "one");
        d.set_text_content(out, "");
        d.append(out, inner);
        d.remove_attr(out, "class");
        d.detach(inner);
        // Not in the document yet.
        d.append(style, css);
        d.append(inner, style);
        d.set_attr(link, "href", "x.css");
        d.append(inner, link);
    }));
    // A tree with sheets somewhere in it comes, moves and goes.
    assert!(sheets_touched(&mut d, |d| d.append(out, inner)));
    assert!(sheets_touched(&mut d, |d| d.insert_before(out, inner)));
    assert!(sheets_touched(&mut d, |d| d.detach(inner)));
    assert!(sheets_touched(&mut d, |d| d.append(body, inner)));
    assert!(sheets_touched(&mut d, |d| {
        d.set_text_data(css, "b{}");
    }));
    assert!(sheets_touched(&mut d, |d| d.set_text_content(css, "c{}")));
    assert!(sheets_touched(&mut d, |d| d.set_text_content(style, "d{}")));
    assert!(sheets_touched(&mut d, |d| {
        let more = text(d, "e{}");
        d.append(style, more);
    }));
    assert!(sheets_touched(&mut d, |d| {
        d.set_attr(link, "href", "y.css");
    }));
    assert!(sheets_touched(&mut d, |d| d.remove_attr(link, "href")));
    assert!(sheets_touched(&mut d, |d| {
        d.node_mut(body);
    }));
    assert!(!sheets_touched(&mut d, |d| {
        d.set_attr(inner, "class", "y");
    }));
}

#[test]
fn sheets_in_shadow_trees_count_and_so_do_adopted_ones() {
    let mut d = Document::new();
    let root = d.root();
    let (body, host, tree) = (el(&mut d, "body"), el(&mut d, "x-a"), el(&mut d, "div"));
    let (style, second, bare) = (el(&mut d, "style"), el(&mut d, "x-a"), el(&mut d, "div"));
    d.append(root, body);
    assert!(sheets_touched(&mut d, |d| d.attach_shadow(host, tree)), "the first shadow tree of all");
    assert!(!sheets_touched(&mut d, |d| d.append(tree, style)));
    assert!(sheets_touched(&mut d, |d| d.append(body, host)));
    assert!(sheets_touched(&mut d, |d| d.set_text_content(style, "a{}")));
    assert!(!sheets_touched(&mut d, |d| {
        d.append(body, second);
        d.attach_shadow(second, bare);
    }));
    assert!(sheets_touched(&mut d, |d| d.adopt_sheets(bare, vec![1])));
    assert!(sheets_touched(&mut d, |d| d.set_sheet_text(1, "b{}")));
    assert!(sheets_touched(&mut d, |d| d.detach(second)));
    assert!(sheets_touched(&mut d, |d| d.append(body, second)));
}

#[test]
fn links_are_told_once_each_time_they_change() {
    let mut d = Document::new();
    let root = d.root();
    let link = el(&mut d, "link");
    d.set_attr(link, "href", "a.css");
    assert_eq!(d.links_due(), []);
    d.append(root, link);
    assert_eq!(d.links_due(), [link]);
    assert_eq!(d.links_due(), []);
    d.detach(link);
    d.set_attr(link, "href", "b.css");
    assert_eq!(d.links_due(), []);
    d.append(root, link);
    assert_eq!(d.links_due(), [link]);
}

#[test]
fn a_name_is_known_however_an_element_got_it() {
    let mut d = parse_html("<body id=a><body name=b><p id=c><template><i id=d></i></template><form name=e></form>");
    for n in ["a", "b", "c", "d", "e"] {
        assert!(d.ever_named(n), "{n}");
    }
    assert!(!d.ever_named("f") && !d.ever_named("p"));
    let p = d.find_first("p").unwrap();
    d.set_attr(p, "class", "f");
    assert!(!d.ever_named("f"));
    d.set_attr(p, "id", "f");
    assert!(d.ever_named("f"));
}

/// What comes in and goes again before anybody asks is no change; what was there before is, whatever it did since.
#[test]
fn what_comes_and_goes_leaves_no_change() {
    let mut d = parse_html("<ul><li>1</li><li>2</li></ul>");
    let ul = d.find_first("ul").unwrap();
    let (one, two) = (d.node(ul).first_child.unwrap(), d.node(ul).last_child.unwrap());
    d.track_changes();
    for _ in 0..5000 {
        let new = d.create_element("li");
        d.append(ul, new);
        d.detach(new);
    }
    assert_eq!(d.take_changes().map(|c| c.len()), Some(0));

    // One stays, whichever went first.
    let (a, b, c) = (d.create_element("li"), d.create_element("li"), d.create_element("li"));
    d.append(ul, a);
    d.append(ul, b);
    d.append(ul, c);
    d.detach(a);
    d.detach(c);
    assert!(matches!(d.take_changes().unwrap()[..], [Change::Added(n)] if n == b));

    // It was there: going, coming back and going again is having gone.
    d.detach(one);
    d.append(ul, one);
    d.detach(one);
    assert!(matches!(d.take_changes().unwrap()[..], [Change::Removed { node, next, .. }] if node == one && next == Some(two)));

    // The gap is told by what came after it, so that stays listed.
    let new = d.create_element("li");
    d.insert_before(two, new);
    d.append(ul, one);
    d.insert_before(new, one);
    d.take_changes();
    let new = d.create_element("li");
    d.insert_before(two, new);
    let x = d.node(new).prev_sibling.unwrap();
    d.detach(x);
    d.detach(new);
    assert_eq!(d.take_changes().unwrap().len(), 3);
}

/// `may_have` never says no about something an element has, however it came to it.
#[test]
fn an_element_may_have_what_it_has() {
    use nexus_dom::{mark_of_attr, mark_of_class, mark_of_value, LocalName};
    let mut d = parse_html("<html lang=x><body><p class='a b' data-x=1>t</p><p>u</p><template><i class=in></i></template></body></html><html class=late>");
    let class = |c: &str| mark_of_class(c);
    let attr = |a: &str| mark_of_attr(&LocalName::from(a));
    let ps: Vec<_> = d.descendants(d.root()).filter(|&n| d.local_name(n) == Some("p")).collect();
    assert!(d.may_have(ps[0], class("a") | class("b") | attr("class") | attr("data-x")));
    assert!(!d.may_have(ps[1], class("a")) && !d.may_have(ps[1], attr("data-x")));
    let html = d.find_first("html").unwrap();
    assert!(d.may_have(html, class("late") | attr("lang")), "attributes that came after the element");
    d.set_attr(ps[1], "class", "one\ttwo\nthree");
    assert!(d.may_have(ps[1], class("one") | class("two") | class("three") | attr("class")));
    d.set_attr(ps[1], "class", "four");
    assert!(d.may_have(ps[1], class("four")) && !d.may_have(ps[1], class("one") | class("two") | class("three")));
    d.set_attr(ps[1], "hidden", "");
    d.remove_attr(ps[1], "class");
    assert!(d.may_have(ps[1], attr("hidden")));
    let copy = d.clone_node(ps[0], true);
    assert!(d.may_have(copy, class("a") | class("b") | attr("data-x")));
    // The value of a `data-*` attribute, as parsed, as set and as copied.
    let value = |v: &str| mark_of_value(&LocalName::from("data-x"), v);
    assert!(d.may_have(ps[0], value("1")) && d.may_have(copy, value("1")));
    d.set_attr(ps[0], "data-x", "second");
    assert!(d.may_have(ps[0], value("second") | attr("data-x") | class("a")));
    d.set_attr(ps[1], "data-x", "new");
    assert!(d.may_have(ps[1], value("new")));
    // Text has nothing, and everything has nothing asked for.
    let text = d.children(ps[0]).next().unwrap();
    assert!(!d.may_have(text, attr("class")) && d.may_have(text, 0));
}

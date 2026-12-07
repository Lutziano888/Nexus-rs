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

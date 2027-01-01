//! `one_with_value` says what a look at every element says, whatever happened to the document before.
use nexus_dom::{Document, NodeId};

fn all(doc: &Document, root: NodeId, name: &str, value: &str) -> Vec<NodeId> {
    doc.descendants(root).filter(|&n| n != root && doc.attr(n, name) == Some(value)).collect()
}

#[test]
fn it_finds_what_a_look_at_every_element_finds() {
    for seed in 1..200u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut dice = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut doc = nexus_dom::parse_html("<body><div data-a=1><p data-a=2></p></div><ul></ul>");
        let mut known: Vec<NodeId> = doc.descendants(doc.root()).filter(|&n| doc.element(n).is_some()).collect();
        doc.track_changes();
        for step in 0..120 {
            let (n, m) = (known[dice(known.len())], known[dice(known.len())]);
            let value = dice(6).to_string();
            let name = ["data-a", "data-b"][dice(2)];
            match dice(8) {
                0 => {
                    let new = doc.create_element("i");
                    doc.append(n, new);
                    known.push(new);
                }
                1 if !doc.is_inclusive_descendant(n, m) => doc.append(n, m),
                2 if n != known[0] => doc.detach(n),
                3 => doc.remove_attr(n, name),
                4 => {
                    for new in nexus_dom::quick_fragment(&mut doc, &format!("<b {name}={value}>x</b><i {name}='{value}'></i>"), "div").unwrap() {
                        doc.append(n, new);
                        known.push(new);
                    }
                    // Given up half way: these nodes are taken back.
                    assert!(nexus_dom::quick_fragment(&mut doc, &format!("<b {name}={value}></i>"), "div").is_none());
                }
                _ => {
                    doc.set_attr(n, name, &value);
                }
            }
            let (root, name, value) = ([doc.root(), m][dice(2)], ["data-a", "data-b"][dice(2)], dice(6).to_string());
            let want = all(&doc, root, name, &value);
            match doc.one_with_value(root, name, &value) {
                Some(found) => assert_eq!(found.into_iter().collect::<Vec<_>>(), want, "seed {seed}, step {step}"),
                None => assert!(step < 4 || want.len() > 1, "seed {seed}, step {step}: {want:?}"),
            }
        }
    }
}

#[test]
fn other_attributes_take_a_look_at_each_element() {
    let mut doc = nexus_dom::parse_html("<p title=a>");
    for _ in 0..9 {
        assert_eq!(doc.one_with_value(doc.root(), "title", "a"), None);
    }
}

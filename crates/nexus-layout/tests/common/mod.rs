#![allow(dead_code)]

use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin, StyleMap};
use nexus_dom::{parse_html, Document, NodeId};
use nexus_layout::build_box_tree;
use nexus_text::{testfont, Fonts};

/// Prepended to every test page: with the test font every character is 10 px wide and a
/// line is 10 px high (ascent 8, descent 2).
pub const BASE: &str = "<style>body{margin:0;font-size:10px}</style>";

pub fn fonts() -> Fonts {
    Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test")
}

pub fn find(doc: &Document, id: &str) -> NodeId {
    doc.descendants(doc.root())
        .find(|&n| doc.attr(n, "id") == Some(id))
        .unwrap_or_else(|| panic!("no element #{id}"))
}

/// `BASE` + `html`, styled with the UA sheet and the page's `<style>` elements.
pub fn styled(html: &str) -> (Document, StyleMap) {
    let doc = parse_html(&format!("{BASE}{html}"));
    let css: String = doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("style"))
        .map(|n| doc.text_content(n))
        .collect();
    let author = parse_stylesheet(&css, Origin::Author);
    let styles = compute_styles(&doc, &[ua_stylesheet(), &author], &Device::DESKTOP);
    (doc, styles)
}

/// The box tree dump from the box of `#id`.
pub fn boxes(html: &str, id: &str) -> String {
    let (doc, styles) = styled(html);
    let tree = build_box_tree(&doc, &styles, &mut fonts());
    tree.dump_boxes(&doc, find(&doc, id))
}

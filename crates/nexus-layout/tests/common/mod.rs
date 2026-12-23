#![allow(dead_code)]

use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin, StyleMap};
use nexus_dom::{parse_html, Document, NodeId};
use nexus_layout::{build_box_tree, build_box_tree_with, ImageState, ImageStates};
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

/// A laid-out test page.
pub struct Laid {
    pub doc: Document,
    pub styles: StyleMap,
    pub tree: nexus_layout::BoxTree,
}

/// `BASE` + `html` laid out in an 800 × 600 viewport.
pub fn lay(html: &str) -> Laid {
    lay_w(html, 800.0)
}

/// `BASE` + `html` laid out in a viewport `w` wide and 600 high.
pub fn lay_w(html: &str, w: f32) -> Laid {
    let (doc, styles) = styled(html);
    let mut tree = build_box_tree(&doc, &styles, &mut fonts());
    nexus_layout::layout(&mut tree, w, 600.0);
    Laid { doc, styles, tree }
}

/// Like `lay`, with image `states` for the elements `(id, state)`.
pub fn lay_images(html: &str, states: &[(&str, ImageState)]) -> Laid {
    let (doc, styles) = styled(html);
    let images: ImageStates = states.iter().map(|(id, s)| (find(&doc, id), s.clone())).collect();
    let mut tree = build_box_tree_with(&doc, &styles, &mut fonts(), &images);
    nexus_layout::layout(&mut tree, 800.0, 600.0);
    Laid { doc, styles, tree }
}

pub fn el(l: &Laid, id: &str) -> NodeId {
    find(&l.doc, id)
}

/// Border box of `#id`: x, y, width, height.
pub fn rect(l: &Laid, id: &str) -> (f32, f32, f32, f32) {
    let r = l.tree.element_rects()[&el(l, id)];
    (r.x, r.y, r.width, r.height)
}

/// Texts of the lines of `#id`'s own inline content.
pub fn line_texts(l: &Laid, id: &str) -> Vec<String> {
    let n = el(l, id);
    (0..l.tree.lines(n).len()).map(|i| l.tree.line_text(n, i)).collect()
}

pub fn line_boxes(l: &Laid, id: &str) -> Vec<nexus_layout::LineBox> {
    l.tree.lines(el(l, id)).to_vec()
}

/// Border box of the outside marker of `#id`: x, y, width, height.
pub fn marker(l: &Laid, id: &str) -> (f32, f32, f32, f32) {
    let r = l.tree.marker_rect(el(l, id)).unwrap_or_else(|| panic!("no marker for #{id}"));
    (r.x, r.y, r.width, r.height)
}

/// Where the first text in the box of `#id` starts: x and top.
pub fn line_box(l: &Laid, id: &str) -> (f32, f32) {
    use nexus_layout::{Children, FragKind, Source};
    let n = el(l, id);
    let mut at = l.tree.boxes.iter().position(|b| b.source == Source::Element(n)).expect("a box");
    loop {
        let b = &l.tree.boxes[at];
        match &b.children {
            Children::Blocks(list) => at = list[0].0 as usize,
            Children::Inline(i) => {
                let f = l.tree.inlines[*i as usize].frags.iter().find(|f| matches!(f.kind, FragKind::Text { .. })).expect("text");
                let c = b.geo.content_box();
                return (c.x + f.x, c.y + f.y);
            }
            Children::Empty => panic!("no text in #{id}"),
        }
    }
}

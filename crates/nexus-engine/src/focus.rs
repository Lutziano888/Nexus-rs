//! The keyboard focus order (M13.2): what Tab steps through, in document order.

use nexus_dom::{Document, NodeId};
use nexus_layout::BoxTree;

/// Whether `node` takes the focus with Tab: a link, a form control, or an element with a `tabindex` of 0 or more.
/// Disabled controls and elements without a box (`display: none`) are skipped; a `tabindex` of -1 keeps an element
/// out of the order.
fn takes_focus(doc: &Document, tree: &BoxTree, node: NodeId) -> bool {
    if doc.attr(node, "disabled").is_some() || !tree.is_rendered(node) {
        return false;
    }
    let tabindex = doc.attr(node, "tabindex").and_then(|v| v.trim().parse::<i32>().ok());
    if tabindex == Some(-1) {
        return false;
    }
    match doc.local_name(node) {
        Some("a" | "area") => doc.attr(node, "href").is_some(),
        Some("button" | "select" | "textarea") => true,
        Some("input") => !doc.attr(node, "type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")),
        _ => tabindex.is_some(),
    }
}

/// The elements Tab steps through, in document order. Positive `tabindex` values do not come first (a browser
/// would order them by the value); links and controls stay in the order of the document.
pub fn focus_order(doc: &Document, tree: &BoxTree) -> Vec<NodeId> {
    doc.descendants(doc.root()).filter(|&n| takes_focus(doc, tree, n)).collect()
}

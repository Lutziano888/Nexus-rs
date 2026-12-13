//! Focus: what Tab steps through (M13.2, in document order) and what a click focuses.

use nexus_dom::{Document, NodeId};
use nexus_layout::BoxTree;

fn tabindex(doc: &Document, node: NodeId) -> Option<i32> {
    doc.attr(node, "tabindex").and_then(|v| v.trim().parse().ok())
}

/// Whether `node` can hold the focus: a link, a form control, or an element with a `tabindex`. Disabled controls
/// and elements without a box (`display: none`) cannot.
fn focusable(doc: &Document, tree: &BoxTree, node: NodeId) -> bool {
    if doc.attr(node, "disabled").is_some() || !tree.is_rendered(node) {
        return false;
    }
    match doc.local_name(node) {
        Some("a" | "area") => doc.attr(node, "href").is_some(),
        Some("button" | "select" | "textarea") => true,
        Some("input") => !doc.attr(node, "type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")),
        _ => tabindex(doc, node).is_some(),
    }
}

/// Whether Tab stops at `node`: a `tabindex` of -1 keeps an element out of the order.
fn takes_focus(doc: &Document, tree: &BoxTree, node: NodeId) -> bool {
    focusable(doc, tree, node) && tabindex(doc, node) != Some(-1)
}

/// The element a click on `node` gives the focus to: the nearest of `node` and its ancestors that can hold it.
/// `None` for plain content, where a click takes the focus away.
pub(crate) fn click_focus(doc: &Document, tree: &BoxTree, node: NodeId) -> Option<NodeId> {
    std::iter::successors(Some(node), |&n| doc.parent_element(n)).find(|&n| focusable(doc, tree, n))
}

/// The elements Tab steps through, in document order. Positive `tabindex` values do not come first (a browser
/// would order them by the value); links and controls stay in the order of the document.
pub fn focus_order(doc: &Document, tree: &BoxTree) -> Vec<NodeId> {
    doc.descendants(doc.root()).filter(|&n| takes_focus(doc, tree, n)).collect()
}

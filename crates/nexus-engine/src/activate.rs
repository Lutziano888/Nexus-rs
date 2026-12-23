//! Default actions of a click that need no script: checkboxes, radio buttons, labels and `<details>`.

use nexus_dom::{Document, NodeId};

fn is(doc: &Document, n: NodeId, name: &str) -> bool {
    doc.local_name(n) == Some(name)
}

fn input_type(doc: &Document, n: NodeId) -> Option<String> {
    is(doc, n, "input").then(|| doc.attr(n, "type").unwrap_or("text").to_ascii_lowercase())
}

/// The nearest ancestor of `node` (or `node` itself) that is an element called `name`.
fn up(doc: &Document, node: NodeId, name: &str) -> Option<NodeId> {
    doc.around(node).into_iter().find(|&n| is(doc, n, name))
}

/// The control a `label` stands for: the element its `for` names, else its first input below it.
fn label_control(doc: &Document, label: NodeId) -> Option<NodeId> {
    if let Some(id) = doc.attr(label, "for") {
        return doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(id) && doc.element(n).is_some());
    }
    doc.descendants(label).find(|&n| n != label && is(doc, n, "input"))
}

fn is_disabled(doc: &Document, n: NodeId) -> bool {
    doc.attr(n, "disabled").is_some()
}

/// Ticks a checkbox or radio button (a radio button also clears its group); true when something changed.
fn toggle(doc: &mut Document, input: NodeId) -> bool {
    let Some(kind) = input_type(doc, input) else { return false };
    if is_disabled(doc, input) {
        return false;
    }
    match kind.as_str() {
        "checkbox" => {
            if doc.attr(input, "checked").is_some() {
                doc.remove_attr(input, "checked");
            } else {
                doc.set_attr(input, "checked", "");
            }
            true
        }
        "radio" => {
            if doc.attr(input, "checked").is_some() {
                return false;
            }
            if let Some(name) = doc.attr(input, "name").map(str::to_owned).filter(|n| !n.is_empty()) {
                let form = up(doc, input, "form");
                let group: Vec<NodeId> = doc
                    .descendants(form.unwrap_or(doc.root()))
                    .filter(|&n| input_type(doc, n).as_deref() == Some("radio") && doc.attr(n, "name") == Some(name.as_str()))
                    .collect();
                for n in group {
                    doc.remove_attr(n, "checked");
                }
            }
            doc.set_attr(input, "checked", "");
            true
        }
        _ => false,
    }
}

/// Runs the default action of a click on `node`; returns the node that changed (the control, or the `<details>`),
/// `None` when the click does nothing of the kind.
pub fn activate(doc: &mut Document, node: NodeId) -> Option<NodeId> {
    if let Some(input) = up(doc, node, "input") {
        return toggle(doc, input).then_some(input);
    }
    if let Some(label) = up(doc, node, "label") {
        let control = label_control(doc, label)?;
        return toggle(doc, control).then_some(control);
    }
    if let Some(summary) = up(doc, node, "summary") {
        let details = doc.node(summary).parent.filter(|&p| is(doc, p, "details"))?;
        if doc.attr(details, "open").is_some() {
            doc.remove_attr(details, "open");
        } else {
            doc.set_attr(details, "open", "");
        }
        return Some(details);
    }
    None
}

/// Whether Enter (or Space) on the focused `node` is a click on it: links take Enter, checkboxes and radio buttons
/// Space, buttons and `<summary>` both.
pub fn pressed_by(doc: &Document, node: NodeId, space: bool) -> bool {
    if doc.attr(node, "disabled").is_some() {
        return false;
    }
    match doc.local_name(node) {
        Some("button" | "summary") => true,
        Some("a" | "area") => !space && doc.attr(node, "href").is_some(),
        Some("input") => match doc.attr(node, "type").unwrap_or("").to_ascii_lowercase().as_str() {
            "submit" | "button" | "reset" | "image" => true,
            "checkbox" | "radio" => space,
            _ => false,
        },
        _ => false,
    }
}

/// Whether a click on `node` does something the mouse pointer should show: a link, button, label, form control or
/// summary around it, or one with an `onclick` attribute.
pub fn is_clickable(doc: &Document, node: NodeId) -> bool {
    for n in doc.around(node) {
        if let Some(name) = doc.local_name(n) {
            let hit = match name {
                "a" | "area" => doc.attr(n, "href").is_some(),
                "button" | "label" | "summary" | "select" | "textarea" => true,
                "input" => doc.attr(n, "type").is_none_or(|t| !t.eq_ignore_ascii_case("hidden")),
                _ => false,
            };
            if hit || doc.attr(n, "onclick").is_some() || doc.attr(n, "role") == Some("button") {
                return true;
            }
        }
    }
    false
}
/// The element that a button pressed at `down` and released at `up` clicks: the innermost one that holds both.
pub fn click_target(doc: &Document, down: NodeId, up: NodeId) -> Option<NodeId> {
    let line = doc.around(down);
    doc.around(up).into_iter().find(|n| line.contains(n))
}


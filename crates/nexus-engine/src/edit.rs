//! Editing the text of form controls from the keyboard (M13): the value, the caret and the key's effect.
//! The value lives in the DOM, so layout and paint show it without a second copy.

use nexus_dom::{Document, NodeId};
use nexus_layout::BoxTree;
use nexus_text::Fonts;

/// The `input` types that take typed text.
const TEXT_TYPES: [&str; 11] =
    ["text", "search", "url", "tel", "email", "password", "number", "date", "datetime-local", "month", "week"];

/// Whether `node` is an `input` of a text type.
fn is_text_input(doc: &Document, node: NodeId) -> bool {
    if doc.local_name(node) != Some("input") {
        return false;
    }
    let kind = doc.attr(node, "type").unwrap_or("text").to_ascii_lowercase();
    TEXT_TYPES.contains(&kind.as_str())
}

/// The text a `textarea` holds, with its line ends normalized (HTML §4.10.11).
fn textarea_text(doc: &Document, node: NodeId) -> String {
    let raw = doc.text_content(node);
    let raw = raw.strip_prefix("\r\n").or_else(|| raw.strip_prefix('\n')).unwrap_or(&raw);
    raw.replace("\r\n", "\n")
}

/// The value of the text control `node`: the `value` attribute of a text `input`, the text of a `textarea`.
/// `None` for other elements.
pub fn control_value(doc: &Document, node: NodeId) -> Option<String> {
    if is_text_input(doc, node) {
        Some(doc.attr(node, "value").unwrap_or("").to_owned())
    } else if doc.local_name(node) == Some("textarea") {
        Some(textarea_text(doc, node))
    } else {
        None
    }
}

/// Whether the user can type into `node`: a text control that is neither disabled nor read-only.
pub fn is_text_control(doc: &Document, node: NodeId) -> bool {
    control_value(doc, node).is_some()
        && doc.attr(node, "disabled").is_none()
        && doc.attr(node, "readonly").is_none()
}

/// A key's change of the text or the caret.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Insert(String),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}

/// The character boundary before `at`.
fn prev_boundary(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
}

/// The character boundary after `at`.
fn next_boundary(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
}

/// The start of the line that holds `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the line that holds `at` (the next line break or the end of the text).
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Writes the value back into the document: the `value` attribute of an `input`, the text of a `textarea`.
fn store(doc: &mut Document, node: NodeId, text: &str) {
    if doc.local_name(node) == Some("input") {
        doc.set_attr(node, "value", text);
    } else {
        doc.set_text_content(node, text);
    }
}

/// Applies `edit` to the value of `node` with the caret at byte `caret`; writes the new value into the document and
/// returns the new caret. `None` when `node` takes no typed text or is disabled. The caret snaps to a character
/// boundary; `Home` and `End` stay on the caret's line.
pub fn edit(doc: &mut Document, node: NodeId, caret: usize, edit: Edit) -> Option<usize> {
    let mut text = control_value(doc, node)?;
    if !is_text_control(doc, node) {
        return None;
    }
    let mut at = caret.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let at_new = match edit {
        Edit::Insert(s) => {
            text.insert_str(at, &s);
            at + s.len()
        }
        Edit::Backspace => {
            let from = prev_boundary(&text, at);
            text.replace_range(from..at, "");
            from
        }
        Edit::Delete => {
            let to = next_boundary(&text, at);
            text.replace_range(at..to, "");
            at
        }
        Edit::Left => prev_boundary(&text, at),
        Edit::Right => next_boundary(&text, at),
        Edit::Home => line_start(&text, at),
        Edit::End => line_end(&text, at),
    };
    store(doc, node, &text);
    Some(at_new)
}

/// The text to measure for `value` on screen: a password shows one bullet per character.
pub(crate) fn shown(doc: &Document, node: NodeId, value: &str) -> String {
    let password = doc.attr(node, "type").is_some_and(|t| t.eq_ignore_ascii_case("password"));
    if password { value.chars().map(|_| '\u{2022}').collect() } else { value.to_owned() }
}

/// The caret's byte offset in the value of `node` for a click at (`x`, `y`) in document px: the line under `y`, then
/// the character boundary nearest to `x`. The end of the value without layout or for other elements.
pub fn caret_at(doc: &Document, tree: Option<&BoxTree>, node: NodeId, x: f32, y: f32, fonts: &mut Fonts) -> usize {
    let Some(value) = control_value(doc, node) else { return 0 };
    let Some(tree) = tree else { return value.len() };
    let Some(id) = tree.box_of(node) else { return value.len() };
    let content = tree.get(id).geo.content_box();
    let style = &tree.get(id).style.inherited;
    let metrics = nexus_layout::line_metrics(fonts, style);
    let line_height = metrics.line_height.max(metrics.font_size).max(1.0);
    let last_line = value.matches('\n').count();
    let line = (((y - content.y) / line_height).floor().max(0.0) as usize).min(last_line);
    let start = value.split('\n').take(line).map(|l| l.len() + 1).sum::<usize>();
    let end = line_end(&value, start);
    let local = (x - content.x).max(0.0);
    let mut at = start;
    for (i, _) in value[start..end].char_indices() {
        let prefix = shown(doc, node, &value[start..start + i]);
        if nexus_layout::text_width(fonts, style, &prefix) <= local {
            at = start + i;
        } else {
            break;
        }
    }
    at
}

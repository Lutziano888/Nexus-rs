//! Editing the text of form controls from the keyboard (M13): the value, the selection and the caret.
//! The value lives in the DOM, so layout and paint show it without a second copy.

use std::ops::Range;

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

/// The caret of a text control: `anchor` is where the selection started, `head` where it ends. Both are byte
/// offsets in the value; equal offsets mean no selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub node: NodeId,
    pub anchor: usize,
    pub head: usize,
}

impl Caret {
    /// The selected bytes, `None` without a selection.
    pub fn selection(&self) -> Option<Range<usize>> {
        (self.anchor != self.head).then(|| self.anchor.min(self.head)..self.anchor.max(self.head))
    }
}

/// Where a caret movement goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Home,
    End,
}

/// A key's change of the text or the caret.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Insert(String),
    Backspace,
    Delete,
    /// Moves the caret; `extend` keeps the anchor and so selects.
    Move { to: Move, extend: bool },
    SelectAll,
}

/// What an edit did.
pub struct Edited {
    pub caret: Caret,
    /// The value changed; caret movements leave it as it was.
    pub text_changed: bool,
}

/// The character boundary at or before `at`.
fn snap(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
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
pub(crate) fn line_end(text: &str, at: usize) -> usize {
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

/// Where `Move` takes the caret `at`.
fn move_to(text: &str, at: usize, to: Move) -> usize {
    match to {
        Move::Left => prev_boundary(text, at),
        Move::Right => next_boundary(text, at),
        Move::Home => line_start(text, at),
        Move::End => line_end(text, at),
    }
}

/// Applies `edit` to the value of `node` with the selection `anchor`..`head`; writes a changed value into the
/// document and returns the new caret. `None` when `node` takes no typed text or is disabled. Offsets snap to
/// character boundaries; `Home` and `End` stay on the caret's line. Typing, Backspace and Delete replace a
/// selection; a movement without `extend` collapses it.
pub fn edit(doc: &mut Document, node: NodeId, anchor: usize, head: usize, edit: Edit) -> Option<Edited> {
    let mut text = control_value(doc, node)?;
    if !is_text_control(doc, node) {
        return None;
    }
    let anchor = snap(&text, anchor);
    let head = snap(&text, head);
    let selection = (anchor != head).then(|| anchor.min(head)..anchor.max(head));
    let caret;
    let mut changed = false;
    match edit {
        Edit::Insert(s) => {
            let at = match &selection {
                Some(r) => {
                    text.replace_range(r.clone(), "");
                    changed = true;
                    r.start
                }
                None => head,
            };
            if !s.is_empty() {
                text.insert_str(at, &s);
                changed = true;
            }
            caret = Caret { node, anchor: at + s.len(), head: at + s.len() };
        }
        Edit::Backspace => {
            let at = match &selection {
                Some(r) => {
                    text.replace_range(r.clone(), "");
                    changed = true;
                    r.start
                }
                None if head > 0 => {
                    let from = prev_boundary(&text, head);
                    text.replace_range(from..head, "");
                    changed = true;
                    from
                }
                None => head,
            };
            caret = Caret { node, anchor: at, head: at };
        }
        Edit::Delete => {
            let at = match &selection {
                Some(r) => {
                    text.replace_range(r.clone(), "");
                    changed = true;
                    r.start
                }
                None if head < text.len() => {
                    let to = next_boundary(&text, head);
                    text.replace_range(head..to, "");
                    changed = true;
                    head
                }
                None => head,
            };
            caret = Caret { node, anchor: at, head: at };
        }
        Edit::SelectAll => caret = Caret { node, anchor: 0, head: text.len() },
        Edit::Move { to, extend } => {
            // A movement without `extend` first collapses the selection to the side it goes to.
            let from = match (&selection, to, extend) {
                (Some(r), Move::Left | Move::Home, false) => r.start,
                (Some(r), Move::Right | Move::End, false) => r.end,
                _ => head,
            };
            let at = if !extend && selection.is_some() { from } else { move_to(&text, from, to) };
            caret = Caret { node, anchor: if extend { anchor } else { at }, head: at };
        }
    }
    if changed {
        store(doc, node, &text);
    }
    Some(Edited { caret, text_changed: changed })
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
    // A click past the last character puts the caret after it, so the last character can be selected too.
    let line = shown(doc, node, &value[start..end]);
    if nexus_layout::text_width(fonts, style, &line) <= local {
        at = end;
    }
    at
}

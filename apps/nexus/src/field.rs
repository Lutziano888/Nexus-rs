//! The editable one-line text field of the address bar: pure editing model plus key classification.

use std::ops::Range;

/// Longest text the field holds, in bytes.
const MAX_BYTES: usize = 8192;

/// Single-line text with a caret and an optional selection anchor. All offsets are byte offsets on char boundaries.
pub struct TextField {
    text: String,
    caret: usize,
    anchor: Option<usize>,
}

/// Drops control characters (line breaks, tabs, ...), which would break the one-line field.
fn one_line(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

impl TextField {
    pub fn new() -> TextField {
        TextField { text: String::new(), caret: 0, anchor: None }
    }

    /// Replaces the whole text; the caret goes to the end.
    pub fn set(&mut self, text: &str) {
        self.text.clear();
        self.caret = 0;
        self.anchor = None;
        self.insert(text);
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The selected byte range, if any (an anchor equal to the caret selects nothing).
    pub fn selection(&self) -> Option<Range<usize>> {
        match self.anchor {
            Some(a) if a != self.caret => Some(a.min(self.caret)..a.max(self.caret)),
            _ => None,
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.text.len();
    }

    /// Inserts `s` as one line, replacing the selection; the whole text stays within 8192 bytes.
    pub fn insert(&mut self, s: &str) {
        self.delete_selection();
        let mut room = MAX_BYTES.saturating_sub(self.text.len());
        let mut clean = one_line(s);
        if clean.len() > room {
            while !clean.is_char_boundary(room) {
                room -= 1;
            }
            clean.truncate(room);
        }
        self.text.insert_str(self.caret, &clean);
        self.caret += clean.len();
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() || self.caret == 0 {
            return;
        }
        let from = self.prev_boundary(self.caret);
        self.text.drain(from..self.caret);
        self.caret = from;
    }

    pub fn delete(&mut self) {
        if self.delete_selection() || self.caret == self.text.len() {
            return;
        }
        let to = self.next_boundary(self.caret);
        self.text.drain(self.caret..to);
    }

    /// Moves the caret one char left; with an active selection and no `extend` it collapses to the selection start.
    pub fn left(&mut self, extend: bool) {
        match self.selection() {
            Some(sel) if !extend => self.move_to(sel.start, false),
            _ => self.move_to(self.prev_boundary(self.caret), extend),
        }
    }

    /// Like `left`, to the right (collapses to the selection end).
    pub fn right(&mut self, extend: bool) {
        match self.selection() {
            Some(sel) if !extend => self.move_to(sel.end, false),
            _ => self.move_to(self.next_boundary(self.caret), extend),
        }
    }

    pub fn home(&mut self, extend: bool) {
        self.move_to(0, extend);
    }

    pub fn end(&mut self, extend: bool) {
        self.move_to(self.text.len(), extend);
    }

    /// Puts the caret at `at` (floored to a char boundary, clamped to the length) and clears the selection.
    pub fn set_caret(&mut self, at: usize) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.move_to(at, false);
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|r| &self.text[r])
    }

    /// Removes the selection and returns it.
    pub fn cut(&mut self) -> Option<String> {
        let taken = self.selected_text()?.to_string();
        self.delete_selection();
        Some(taken)
    }

    fn move_to(&mut self, at: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = at;
    }

    /// Deletes the selection if there is one; true when something was deleted.
    fn delete_selection(&mut self) -> bool {
        let Some(sel) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.text.drain(sel.clone());
        self.caret = sel.start;
        self.anchor = None;
        true
    }

    fn prev_boundary(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next_boundary(&self, at: usize) -> usize {
        self.text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
    }
}

/// What a key press means for the field.
#[derive(Debug, PartialEq)]
pub enum FieldKey {
    Insert(String),
    Shortcut(char),
    Other,
}

/// Classifies a key press. `logical` is the logical key's character string, `text` the text the press produces.
/// Ctrl without Alt is a shortcut (lowercase letter from `logical`); Ctrl+Alt is how winit reports AltGr, so
/// its text (`@`, `\`, `{`, ...) is typed.
pub fn classify_key(ctrl: bool, alt: bool, logical: Option<&str>, text: Option<&str>) -> FieldKey {
    if ctrl && !alt {
        let mut chars = logical.unwrap_or("").chars();
        return match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_alphabetic() => FieldKey::Shortcut(c.to_lowercase().next().unwrap_or(c)),
            _ => FieldKey::Other,
        };
    }
    match text {
        Some(t) if !t.is_empty() && !t.chars().any(char::is_control) => FieldKey::Insert(t.to_string()),
        _ => FieldKey::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> TextField {
        let mut f = TextField::new();
        f.set(text);
        f
    }

    #[test]
    fn typing_and_deleting() {
        let mut f = TextField::new();
        f.insert("abc");
        f.left(false);
        f.backspace();
        assert_eq!((f.text(), f.caret()), ("ac", 1));
        f.delete();
        assert_eq!((f.text(), f.caret()), ("a", 1));
    }

    #[test]
    fn editing_respects_char_boundaries() {
        let mut f = field("Größe");
        f.end(false);
        f.left(false);
        f.left(false);
        assert_eq!(f.caret(), 4);
        f.backspace();
        assert_eq!((f.text(), f.caret()), ("Grße", 2));
        f.set("Größe");
        f.set_caret(3);
        assert_eq!(f.caret(), 2);
        f.set_caret(99);
        assert_eq!(f.caret(), 7);
    }

    #[test]
    fn selection_replace_and_cut() {
        let mut f = field("hallo welt");
        f.select_all();
        f.insert("x");
        assert_eq!((f.text(), f.caret(), f.selection()), ("x", 1, None));
        let mut f = field("hallo");
        f.home(false);
        f.right(true);
        f.right(true);
        assert_eq!(f.selected_text(), Some("ha"));
        assert_eq!(f.cut(), Some("ha".to_string()));
        assert_eq!((f.text(), f.caret()), ("llo", 0));
        assert_eq!(f.cut(), None);
    }

    #[test]
    fn collapsing_and_deleting_a_selection() {
        let mut f = field("hallo");
        f.home(false);
        f.right(true);
        f.right(true);
        f.right(false);
        assert_eq!((f.caret(), f.selection()), (2, None));
        f.left(true);
        f.left(false);
        assert_eq!((f.caret(), f.selection()), (1, None));
        f.right(true);
        f.backspace();
        assert_eq!((f.text(), f.caret()), ("hllo", 1));
        f.end(true);
        f.delete();
        assert_eq!(f.text(), "h");
    }

    #[test]
    fn paste_is_one_line_and_bounded() {
        let mut f = TextField::new();
        f.insert("a\r\nb\tc");
        assert_eq!(f.text(), "abc");
        f.insert(&"x".repeat(10_000));
        assert_eq!(f.text().len(), 8192);
        let mut f = field(&"ö".repeat(5000));
        assert_eq!(f.text().len(), 8192);
        f.insert("ö");
        assert_eq!(f.text().len(), 8192);
    }

    #[test]
    fn altgr_text_is_typed() {
        let ins = |s: &str| FieldKey::Insert(s.to_string());
        assert_eq!(classify_key(true, true, Some("q"), Some("@")), ins("@"));
        assert_eq!(classify_key(true, true, Some("ß"), Some("\\")), ins("\\"));
        assert_eq!(classify_key(true, false, Some("v"), Some("\u{16}")), FieldKey::Shortcut('v'));
        assert_eq!(classify_key(true, false, Some("L"), None), FieldKey::Shortcut('l'));
        assert_eq!(classify_key(true, false, None, None), FieldKey::Other);
        assert_eq!(classify_key(false, false, Some("a"), Some("a")), ins("a"));
        assert_eq!(classify_key(false, false, None, Some("\r")), FieldKey::Other);
        assert_eq!(classify_key(false, false, None, Some("")), FieldKey::Other);
    }
}

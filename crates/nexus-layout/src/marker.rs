//! List item numbering and marker text.

use std::collections::HashMap;

use nexus_css::ListStyleType;
use nexus_dom::{Document, NodeId};

/// Ordinal counters per list owner (HTML §4.4.8).
#[derive(Default)]
pub(crate) struct Counters {
    /// Owner → (value of its next item, step).
    next: HashMap<NodeId, (i64, i64)>,
}

impl Counters {
    /// The ordinal value of list item `item` in the list of `owner`; advances that list.
    pub(crate) fn value(&mut self, doc: &Document, owner: NodeId, item: NodeId) -> i64 {
        let entry = self.next.entry(owner).or_insert_with(|| start(doc, owner));
        if doc.local_name(item) == Some("li") {
            if let Some(v) = doc.attr(item, "value").and_then(parse_integer) {
                entry.0 = v;
            }
        }
        let value = entry.0;
        entry.0 = value.saturating_add(entry.1);
        value
    }
}

/// First value and step of the list of `owner`.
fn start(doc: &Document, owner: NodeId) -> (i64, i64) {
    if doc.local_name(owner) != Some("ol") {
        return (1, 1);
    }
    let reversed = doc.attr(owner, "reversed").is_some();
    let first = doc.attr(owner, "start").and_then(parse_integer).unwrap_or_else(|| {
        if reversed {
            doc.element_children(owner).filter(|&c| doc.local_name(c) == Some("li")).count() as i64
        } else {
            1
        }
    });
    (first, if reversed { -1 } else { 1 })
}

/// HTML "rules for parsing integers", clamped to the 32-bit range.
pub(crate) fn parse_integer(s: &str) -> Option<i64> {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0C', '\r']);
    let (negative, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits = &digits[..digits.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for d in digits.bytes() {
        v = (v * 10 + i64::from(d - b'0')).min(1 << 32);
    }
    let v = if negative { -v } else { v };
    Some(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)))
}

/// Marker text of list item `value`, with its trailing space; `None` for `none`.
pub(crate) fn marker_text(ty: ListStyleType, value: i64) -> Option<String> {
    let text = match ty {
        ListStyleType::None => return None,
        ListStyleType::Disc => "\u{2022} ".to_owned(),
        ListStyleType::Circle => "\u{25E6} ".to_owned(),
        ListStyleType::Square => "\u{25AA} ".to_owned(),
        ListStyleType::Decimal => format!("{value}. "),
        ListStyleType::LowerAlpha => format!("{}. ", alphabetic(value).unwrap_or_else(|| value.to_string())),
        ListStyleType::UpperAlpha => {
            format!("{}. ", alphabetic(value).map_or_else(|| value.to_string(), |s| s.to_ascii_uppercase()))
        }
        ListStyleType::LowerRoman => format!("{}. ", roman(value).unwrap_or_else(|| value.to_string())),
        ListStyleType::UpperRoman => {
            format!("{}. ", roman(value).map_or_else(|| value.to_string(), |s| s.to_ascii_uppercase()))
        }
    };
    Some(text)
}

/// Bijective base 26 (a … z, aa …); `None` below 1.
fn alphabetic(value: i64) -> Option<String> {
    if value < 1 {
        return None;
    }
    let mut n = value;
    let mut letters = Vec::new();
    while n > 0 {
        n -= 1;
        letters.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    letters.reverse();
    String::from_utf8(letters).ok()
}

/// Lowercase roman numeral for 1 … 3999.
fn roman(value: i64) -> Option<String> {
    if !(1..=3999).contains(&value) {
        return None;
    }
    const TABLE: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut n = value;
    let mut out = String::new();
    for (v, s) in TABLE {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers() {
        assert_eq!(parse_integer(" 12abc"), Some(12));
        assert_eq!(parse_integer("-3"), Some(-3));
        assert_eq!(parse_integer("+4"), Some(4));
        assert_eq!(parse_integer("x"), None);
        assert_eq!(parse_integer("-"), None);
        assert_eq!(parse_integer("99999999999999999999"), Some(i64::from(i32::MAX)));
    }

    #[test]
    fn counter_styles() {
        assert_eq!(alphabetic(1).as_deref(), Some("a"));
        assert_eq!(alphabetic(26).as_deref(), Some("z"));
        assert_eq!(alphabetic(27).as_deref(), Some("aa"));
        assert_eq!(roman(1994).as_deref(), Some("mcmxciv"));
        assert_eq!(marker_text(ListStyleType::Decimal, -2).as_deref(), Some("-2. "));
        assert_eq!(marker_text(ListStyleType::UpperRoman, 0).as_deref(), Some("0. "));
    }
}

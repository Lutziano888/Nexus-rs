//! Character-encoding detection for HTML bytes.
//!
//! Order: byte-order mark → `charset=` in the Content-Type header → `<meta>` prescan of
//! the document head → UTF-8 if the bytes are (almost entirely) valid UTF-8, otherwise
//! windows-1252.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

use crate::arena::Document;
use crate::sink::parse_html;

/// Decoded page text together with the encoding that was used.
#[derive(Debug)]
pub struct Decoded {
    pub text: String,
    pub encoding: &'static Encoding,
}

/// How far the `<meta>` prescan looks if no `<body` appears earlier.
const PRESCAN_LIMIT: usize = 64 * 1024;

pub fn decode_html(bytes: &[u8], content_type: Option<&str>) -> Decoded {
    let encoding = Encoding::for_bom(bytes)
        .map(|(enc, _)| enc)
        .or_else(|| content_type.and_then(|ct| charset_param(ct.as_bytes())).and_then(Encoding::for_label))
        .or_else(|| prescan_meta(bytes))
        .unwrap_or_else(|| guess_utf8_or_1252(bytes));
    let (text, _, _) = encoding.decode(bytes);
    Decoded { text: text.into_owned(), encoding }
}

/// Decodes with [`decode_html`] and parses the result.
pub fn parse_html_bytes(bytes: &[u8], content_type: Option<&str>) -> Document {
    parse_html(&decode_html(bytes, content_type).text)
}

/// Undeclared pages: UTF-8 unless invalid sequences outnumber valid multi-byte
/// characters. A single stray byte in a UTF-8 page must not flip the whole page.
fn guess_utf8_or_1252(bytes: &[u8]) -> &'static Encoding {
    let mut multibyte = 0usize;
    let mut invalid = 0usize;
    for chunk in bytes.utf8_chunks() {
        multibyte += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        if !chunk.invalid().is_empty() {
            invalid += 1;
        }
    }
    if invalid == 0 || multibyte > invalid { UTF_8 } else { WINDOWS_1252 }
}

/// Simplified WHATWG prescan: walks tags in the head, skipping comments, and honours
/// `<meta charset>` or `<meta http-equiv="content-type" content="…charset=…">`.
fn prescan_meta(bytes: &[u8]) -> Option<&'static Encoding> {
    let s = &bytes[..bytes.len().min(PRESCAN_LIMIT)];
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        if rest.starts_with(b"<!--") {
            i += find(&rest[4..], b"-->").map_or(s.len(), |e| e + 7);
            continue;
        }
        if starts_with_ci(rest, b"<body") {
            return None;
        }
        if starts_with_ci(rest, b"<meta") && rest.get(5).is_some_and(|&b| b.is_ascii_whitespace() || b == b'/') {
            let (attrs, len) = parse_attrs(&rest[5..]);
            if let Some(enc) = meta_encoding(&attrs) {
                // A meta tag claiming UTF-16 cannot be true for ASCII-compatible bytes.
                return Some(if enc == UTF_16LE || enc == UTF_16BE { UTF_8 } else { enc });
            }
            i += 5 + len;
            continue;
        }
        i += 1;
    }
    None
}

fn meta_encoding(attrs: &[(Vec<u8>, Vec<u8>)]) -> Option<&'static Encoding> {
    let get = |name: &[u8]| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_slice());
    if let Some(label) = get(b"charset") {
        return Encoding::for_label(label);
    }
    let is_content_type = get(b"http-equiv").is_some_and(|v| v.eq_ignore_ascii_case(b"content-type"));
    if is_content_type {
        return get(b"content").and_then(charset_param).and_then(Encoding::for_label);
    }
    None
}

/// Parses attributes up to the closing `>`; returns (lower-cased name, value) pairs and
/// the number of bytes consumed.
fn parse_attrs(s: &[u8]) -> (Vec<(Vec<u8>, Vec<u8>)>, usize) {
    let mut attrs = Vec::new();
    let mut i = 0;
    loop {
        while i < s.len() && (s[i].is_ascii_whitespace() || s[i] == b'/') {
            i += 1;
        }
        if i >= s.len() || s[i] == b'>' {
            return (attrs, (i + 1).min(s.len()));
        }
        let start = i;
        while i < s.len() && !matches!(s[i], b'=' | b'>' | b'/') && !s[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = s[start..i].to_ascii_lowercase();
        while i < s.len() && s[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = Vec::new();
        if i < s.len() && s[i] == b'=' {
            i += 1;
            while i < s.len() && s[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < s.len() && (s[i] == b'"' || s[i] == b'\'') {
                let q = s[i];
                i += 1;
                let vstart = i;
                while i < s.len() && s[i] != q {
                    i += 1;
                }
                value = s[vstart..i].to_vec();
                i += 1;
            } else {
                let vstart = i;
                while i < s.len() && s[i] != b'>' && !s[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = s[vstart..i].to_vec();
            }
        }
        if !attrs.iter().any(|(n, _)| *n == name) {
            attrs.push((name, value));
        }
    }
}

/// Extracts the value of a `charset=` parameter (case-insensitive), without quotes.
fn charset_param(s: &[u8]) -> Option<&[u8]> {
    let lower = s.to_ascii_lowercase();
    let at = find(&lower, b"charset")? + 7;
    let rest = s[at..].trim_ascii_start().strip_prefix(b"=")?.trim_ascii_start();
    let rest = rest.strip_prefix(b"\"").or_else(|| rest.strip_prefix(b"'")).unwrap_or(rest);
    let len = rest
        .iter()
        .position(|b| matches!(b, b'"' | b'\'' | b';') || b.is_ascii_whitespace())
        .unwrap_or(rest.len());
    (len > 0).then(|| &rest[..len])
}

fn starts_with_ci(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

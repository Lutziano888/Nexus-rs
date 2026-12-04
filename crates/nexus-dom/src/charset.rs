//! Character-encoding detection for HTML bytes.
//!
//! Order: byte-order mark → `charset=` in the Content-Type header → `<meta>` prescan of
//! the first 1024 bytes → UTF-8 if the bytes are valid UTF-8, otherwise windows-1252.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

use crate::arena::Document;
use crate::sink::parse_html;

/// Decoded page text together with the encoding that was used.
#[derive(Debug)]
pub struct Decoded {
    pub text: String,
    pub encoding: &'static Encoding,
}

const PRESCAN_LEN: usize = 1024;

pub fn decode_html(bytes: &[u8], content_type: Option<&str>) -> Decoded {
    let encoding = Encoding::for_bom(bytes)
        .map(|(enc, _)| enc)
        .or_else(|| content_type.and_then(|ct| charset_value(ct.as_bytes())).and_then(Encoding::for_label))
        .or_else(|| prescan_meta(&bytes[..bytes.len().min(PRESCAN_LEN)]))
        .unwrap_or_else(|| if std::str::from_utf8(bytes).is_ok() { UTF_8 } else { WINDOWS_1252 });
    let (text, _, _) = encoding.decode(bytes);
    Decoded { text: text.into_owned(), encoding }
}

/// Decodes with [`decode_html`] and parses the result.
pub fn parse_html_bytes(bytes: &[u8], content_type: Option<&str>) -> Document {
    parse_html(&decode_html(bytes, content_type).text)
}

/// Looks for `charset=` inside `<meta …>` tags.
fn prescan_meta(head: &[u8]) -> Option<&'static Encoding> {
    let lower = head.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(off) = find(&lower[pos..], b"<meta") {
        let start = pos + off + 5;
        let end = find(&lower[start..], b">").map_or(lower.len(), |e| start + e);
        if let Some(enc) = charset_value(&lower[start..end]).and_then(Encoding::for_label) {
            // A meta tag claiming UTF-16 cannot be true for ASCII-compatible bytes.
            return Some(if enc == UTF_16LE || enc == UTF_16BE { UTF_8 } else { enc });
        }
        pos = end;
    }
    None
}

/// Extracts the value after `charset=` (case-insensitive), without quotes.
fn charset_value(s: &[u8]) -> Option<&[u8]> {
    let lower = s.to_ascii_lowercase();
    let at = find(&lower, b"charset")? + 7;
    let rest = &s[at..];
    let rest = rest.trim_ascii_start().strip_prefix(b"=")?.trim_ascii_start();
    let rest = rest.strip_prefix(b"\"").or_else(|| rest.strip_prefix(b"'")).unwrap_or(rest);
    let len = rest
        .iter()
        .position(|b| matches!(b, b'"' | b'\'' | b';' | b'>' | b'/') || b.is_ascii_whitespace())
        .unwrap_or(rest.len());
    (len > 0).then(|| &rest[..len])
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

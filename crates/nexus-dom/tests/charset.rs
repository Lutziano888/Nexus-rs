use nexus_dom::*;

#[test]
fn utf8_bom() {
    let d = decode_html(b"\xEF\xBB\xBF<p>\xC3\xA4", None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
    assert_eq!(d.text, "<p>ä");
}

#[test]
fn utf16le_bom() {
    let d = decode_html(b"\xFF\xFE<\x00p\x00>\x00", None);
    assert_eq!(d.encoding, encoding_rs::UTF_16LE);
    assert_eq!(d.text, "<p>");
}

#[test]
fn header_wins_over_meta() {
    let d = decode_html(b"<meta charset=utf-8>\xE4", Some("text/html; charset=\"ISO-8859-1\""));
    assert_eq!(d.text.chars().last(), Some('ä'));
}

#[test]
fn meta_charset_latin1() {
    let d = decode_html(
        b"<html><head><meta charset=\"iso-8859-1\"></head><body>Enzyklop\xE4die",
        None,
    );
    assert!(d.text.ends_with("Enzyklopädie"), "{}", d.text);
}

#[test]
fn meta_http_equiv() {
    let d = decode_html(
        b"<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=windows-1252\">\x80",
        None,
    );
    assert!(d.text.ends_with('€'), "{}", d.text);
}

#[test]
fn meta_utf16_label_means_utf8() {
    let d = decode_html("<meta charset=utf-16>ä".as_bytes(), None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
}

#[test]
fn fallback_invalid_utf8_is_1252() {
    let d = decode_html(b"caf\xE9", None);
    assert_eq!(d.text, "café");
}

#[test]
fn fallback_valid_utf8() {
    assert_eq!(decode_html("ü".as_bytes(), None).encoding, encoding_rs::UTF_8);
}

#[test]
fn parse_html_bytes_uses_detected_charset() {
    let d = parse_html_bytes(b"<meta charset=latin1><p>\xFC", None);
    let p = d.find_first("p").unwrap();
    assert_eq!(d.text_content(p), "ü");
}

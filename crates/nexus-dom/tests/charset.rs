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

#[test]
fn utf8_with_one_stray_byte_stays_utf8() {
    let mut bytes = "<p>Grüße aus Köln, schöne Grüße</p>".repeat(20).into_bytes();
    bytes.extend_from_slice(b"<p>kaputt: \xFF</p>");
    let d = decode_html(&bytes, None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
    assert!(d.text.contains("Grüße"));
}

#[test]
fn meta_after_1024_bytes_is_found() {
    let mut bytes = b"<html><head>".to_vec();
    bytes.extend_from_slice(&b"<link rel=\"preload\" href=\"/a.css\">".repeat(60));
    bytes.extend_from_slice(b"<meta charset=\"windows-1251\"></head><body>\xE4\xE0");
    let d = decode_html(&bytes, None);
    assert!(d.text.ends_with("да"), "{:?}", d.encoding);
}

#[test]
fn meta_inside_comment_is_ignored() {
    let d = decode_html(b"<!-- <meta charset=koi8-r> --><p>\xC3\xA4", None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
}

#[test]
fn charset_word_inside_other_meta_content_is_ignored() {
    let d = decode_html(b"<meta name=\"description\" content=\"charset=koi8-r demo\"><meta charset=utf-8>\xC3\xA4", None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
}

#[test]
fn content_without_http_equiv_is_ignored() {
    let d = decode_html(b"<meta content=\"text/html; charset=windows-1251\"><p>\xC3\xA4", None);
    assert_eq!(d.encoding, encoding_rs::UTF_8);
}

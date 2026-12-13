use nexus_text::break_opportunities;

fn breaks(text: &str) -> Vec<(u32, bool)> {
    let mut out = Vec::new();
    break_opportunities(text, &mut out);
    out
}

#[test]
fn break_opportunities_follow_uax14() {
    assert_eq!(breaks("aaa bbb"), [(4, false)]);
    assert_eq!(breaks("a\nb"), [(2, true)], "mandatory after a newline");
    assert_eq!(breaks("a\u{FFFC}b"), [(1, false), (4, false)], "around an object replacement character");
    assert_eq!(breaks("abc"), [], "none at the end of the text");
    assert_eq!(breaks("Silben\u{ad}trennung"), [(8, false)], "after a soft hyphen");
    assert_eq!(breaks(""), []);
}

use nexus_css::*;
use nexus_dom::{parse_html, LocalName};

fn m(html: &str, sel: &str, target: &str) -> bool {
    let doc = parse_html(html);
    let el = doc
        .descendants(doc.root())
        .find(|&n| doc.attr(n, "id") == Some(target))
        .expect("target element");
    let list = parse_selector_list(sel).expect("selector parses");
    list.0.iter().any(|s| matches(s, &doc, el))
}

fn spec(sel: &str) -> u32 {
    parse_selector_list(sel).unwrap().0[0].specificity()
}

#[test]
fn type_class_id() {
    assert!(m(r#"<p id=t class="a b">"#, "p.a.b#t", "t"));
    assert!(!m(r#"<p id=t class="a">"#, ".b", "t"));
    assert!(m(r#"<p id=t>"#, "*", "t"));
}

#[test]
fn tag_is_case_insensitive() {
    assert!(m("<p id=t>", "P", "t"));
}

#[test]
fn class_is_case_sensitive() {
    assert!(!m(r#"<p id=t class=A>"#, ".a", "t"));
}

#[test]
fn attribute_operators() {
    for s in ["[lang]", "[lang=de-DE]", "[lang|=de]", "[lang^=de]", "[lang$=DE]", "[lang*=e-D]", "[lang=DE-de i]", "[LANG]", r#"[lang~="de-DE"]"#] {
        assert!(m(r#"<p id=t lang="de-DE">"#, s, "t"), "{s}");
    }
    assert!(!m(r#"<p id=t lang="de-DE">"#, "[lang=de]", "t"));
    assert!(m(r#"<p id=t class="x  y">"#, "[class~=y]", "t"));
}

#[test]
fn combinators() {
    let h = r#"<div class=a><ul><li id=x></li><li id=y></li><li id=t></li></ul></div>"#;
    assert!(m(h, ".a li", "t"));
    assert!(m(h, "ul > li", "t"));
    assert!(!m(h, ".a > li", "t"));
    assert!(m(h, "#y + li", "t"));
    assert!(!m(h, "#x + li", "t"));
    assert!(m(h, "#x ~ li", "t"));
    assert!(m(h, "div > ul li#t", "t"));
}

#[test]
fn nth_child() {
    let h = "<ul><li><li id=t><li></ul>";
    assert!(m(h, "li:nth-child(2)", "t"));
    assert!(m(h, "li:nth-child(2n)", "t"));
    assert!(!m(h, "li:nth-child(odd)", "t"));
    assert!(m(h, "li:nth-last-child(2)", "t"));
    assert!(m(h, "li:nth-of-type(2)", "t"));
}

#[test]
fn structural() {
    let h = "<div><span></span><p id=t></p><span></span></div>";
    assert!(m(h, "p:first-of-type", "t"));
    assert!(m(h, "p:last-of-type", "t"));
    assert!(m(h, "p:only-of-type", "t"));
    assert!(!m(h, "p:first-child", "t"));
    assert!(!m(h, "p:last-child", "t"));
    assert!(m("<html id=t>", ":root", "t"));
    assert!(m("<p id=t></p>", ":empty", "t"));
    assert!(!m("<p id=t>x</p>", ":empty", "t"));
    assert!(m("<div><p id=t></p></div>", "p:only-child", "t"));
}

#[test]
fn not_is_where() {
    assert!(m(r#"<p id=t class=a>"#, "p:not(.b, .c)", "t"));
    assert!(!m(r#"<p id=t class=a>"#, "p:not(.a)", "t"));
    assert!(m(r#"<p id=t class=a>"#, ":is(div, .a)", "t"));
    assert!(m(r#"<p id=t class=a>"#, ":where(.a)", "t"));
    assert!(m(r#"<div class=x><p id=t></p></div>"#, ":is(.x) p", "t"));
}

#[test]
fn link_and_form_states() {
    assert!(m(r#"<a id=t href=x>"#, "a:link", "t"));
    assert!(m(r#"<a id=t href=x>"#, ":any-link", "t"));
    assert!(!m(r#"<a id=t>"#, ":link", "t"));
    assert!(m(r#"<input id=t disabled>"#, ":disabled", "t"));
    assert!(m(r#"<input id=t>"#, ":enabled", "t"));
    assert!(m(r#"<input id=t type=checkbox checked>"#, ":checked", "t"));
}

#[test]
fn never_matching_pseudos() {
    assert!(!m(r#"<a id=t href=x>"#, "a:hover", "t"));
    assert!(!m(r#"<a id=t href=x>"#, "a:visited", "t"));
}

#[test]
fn specificity_values() {
    for (s, v) in [
        ("*", 0),
        ("p", 1),
        (".a", 1 << 10),
        ("#a", 1 << 20),
        ("p.a#b", (1 << 20) | (1 << 10) | 1),
        (":where(#a) p", 1),
        (":is(#a, p)", 1 << 20),
        ("a::before", 2),
        ("[x]", 1 << 10),
        ("li:nth-child(2)", (1 << 10) | 1),
    ] {
        assert_eq!(spec(s), v, "{s}");
    }
}

#[test]
fn pseudo_elements() {
    assert_eq!(parse_selector_list("p::before").unwrap().0[0].pseudo_element(), Some(PseudoElement::Before));
    assert_eq!(parse_selector_list("p:after").unwrap().0[0].pseudo_element(), Some(PseudoElement::After));
    assert_eq!(parse_selector_list("input::placeholder").unwrap().0[0].pseudo_element(), Some(PseudoElement::Placeholder));
    assert_eq!(
        parse_selector_list("input::-webkit-input-placeholder").unwrap().0[0].pseudo_element(),
        Some(PseudoElement::Placeholder)
    );
    assert_eq!(parse_selector_list("p").unwrap().0[0].pseudo_element(), None);
}

#[test]
fn unknown_pseudo_invalidates_list_but_not_inside_is() {
    assert!(parse_selector_list("p, a:frobnicate").is_err());
    assert!(parse_selector_list(":is(p, a:frobnicate)").is_ok());
    assert!(parse_selector_list("p >").is_err());
    assert!(parse_selector_list("").is_err());
}

#[test]
fn rule_key() {
    assert_eq!(parse_selector_list("div .a#b").unwrap().0[0].key(), RuleKey::Id(LocalName::from("b")));
    assert_eq!(parse_selector_list("ul > li.x").unwrap().0[0].key(), RuleKey::Class(LocalName::from("x")));
    assert_eq!(parse_selector_list("ul > LI").unwrap().0[0].key(), RuleKey::Tag(LocalName::from("li")));
    assert_eq!(parse_selector_list("ul > *").unwrap().0[0].key(), RuleKey::Universal);
}

#[test]
fn many_descendant_combinators_on_deep_dom_are_fast() {
    let html = format!("{}<span id=t></span>", "<div>".repeat(1000));
    let sel = format!("{} p span", "div ".repeat(30));
    let start = std::time::Instant::now();
    assert!(!m(&html, &sel, "t"));
    assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
}

#[test]
fn nested_is_with_descendant_combinators_is_not_exponential() {
    let sel = ":is(:is(:is(:is(:is(p *) *) *) *) *) b";
    let start = std::time::Instant::now();
    let miss = format!("<div>{}<b id=t></b>", "<span>".repeat(60));
    assert!(!m(&miss, sel, "t"));
    let hit = format!("<p>{}<b id=t></b>", "<span>".repeat(60));
    assert!(m(&hit, sel, "t"));
    assert!(start.elapsed() < std::time::Duration::from_millis(500), "{:?}", start.elapsed());
}

#[test]
fn has_asks_about_what_is_below() {
    assert!(m(r#"<div id=t><p></p></div>"#, "div:has(p)", "t"));
    assert!(!m(r#"<div id=t><p></p></div>"#, "div:has(b)", "t"));
}

use nexus_css::*;

#[test]
fn style_rules_and_blocks() {
    let s = parse_stylesheet("p, .a { color: red } div{margin:0}", Origin::Author);
    assert_eq!(s.style_rule_count(), 2);
    assert_eq!(s.origin, Origin::Author);
    match &s.rules[0] {
        CssRule::Style(r) => {
            assert_eq!(r.selectors.0.len(), 2);
            assert_eq!(r.block.decls.len(), 1);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn invalid_selector_drops_rule_only() {
    assert_eq!(parse_stylesheet("p:frob{color:red} a{color:blue}", Origin::Author).style_rule_count(), 1);
}

#[test]
fn dirty_real_world_css_survives() {
    let css = "a{color:red} @-ms-viewport{width:device-width} .x{*zoom:1;_height:1px} @font-face{font-family:x;src:url(a.woff)} @keyframes k{from{opacity:0}to{opacity:1}} .n{ .inner{color:red} color:blue } @container (min-width: 1px){p{color:red}} b{color:green} .unclosed{color:red";
    let s = parse_stylesheet(css, Origin::Author);
    // a, .x, .n, `.n .inner` (nested), b, .unclosed (closed at EOF)
    assert_eq!(s.style_rule_count(), 6);
}

#[test]
fn media_rule_kept_with_query() {
    let s = parse_stylesheet("@media (min-width: 600px) { p{color:red} }", Origin::Author);
    assert!(matches!(&s.rules[0], CssRule::Media(q, r) if q.evaluate(&Device::DESKTOP) && r.len() == 1));
}

#[test]
fn supports_true_is_spliced_false_dropped() {
    let s = parse_stylesheet(
        "@supports (display: grid) { a{color:red} } @supports (display: frob) { b{color:red} } @supports not (color: rgb(1 2, 3)) { i{color:red} } @supports selector(:is(a)) and ((color: red) or (frob: 1)) { u{color:red} }",
        Origin::Author,
    );
    assert_eq!(s.style_rule_count(), 3);
    assert!(s.rules.iter().all(|r| matches!(r, CssRule::Style(_))));
}

#[test]
fn layer_block_is_spliced() {
    assert_eq!(parse_stylesheet("@layer base { p{color:red} } @layer a, b;", Origin::Author).style_rule_count(), 1);
}

#[test]
fn import_recorded() {
    let s = parse_stylesheet("@import url(\"x.css\") screen; @import 'y.css'; p{}", Origin::Author);
    assert!(matches!(&s.rules[0], CssRule::Import(u, q) if &**u == "x.css" && q.evaluate(&Device::DESKTOP)));
    assert!(matches!(&s.rules[1], CssRule::Import(u, _) if &**u == "y.css"));
}

#[test]
fn import_after_rules_is_ignored() {
    let s = parse_stylesheet("p{} @import 'late.css';", Origin::Author);
    assert!(!s.rules.iter().any(|r| matches!(r, CssRule::Import(..))));
}

#[test]
fn media_queries() {
    let d = Device::DESKTOP;
    for (q, want) in [
        ("", true),
        ("screen", true),
        ("all", true),
        ("print", false),
        ("not print", true),
        ("only screen and (min-width: 1000px)", true),
        ("(max-width: 600px)", false),
        ("(width >= 1280px)", true),
        ("(400px < width <= 700px)", false),
        ("(1000px <= width)", true),
        ("(orientation: landscape)", true),
        ("(prefers-color-scheme: dark)", false),
        ("(prefers-color-scheme: light)", true),
        ("(min-width: 80em)", true),
        ("(frobnicate)", false),
        ("not (frobnicate)", false),
        ("print, (min-width: 100px)", true),
        ("(min-resolution: 2dppx)", false),
        ("(-webkit-min-device-pixel-ratio: 1)", true),
        ("(hover: hover) and (pointer: fine)", true),
        ("(min-aspect-ratio: 16/9)", false),
        ("screen and (max-width: 100px), print", false),
    ] {
        assert_eq!(parse_media_query_list(q).evaluate(&d), want, "{q:?}");
    }
    let dark = Device { dark: true, ..d };
    assert!(parse_media_query_list("(prefers-color-scheme: dark)").evaluate(&dark));
    assert!(!parse_media_query_list("(prefers-color-scheme: light)").evaluate(&dark));
}

#[test]
fn deeply_nested_media_is_bounded() {
    let css = format!("{}p{{color:red}}{}", "@media all {".repeat(100), "}".repeat(100));
    let s = parse_stylesheet(&css, Origin::Author);
    assert_eq!(s.style_rule_count(), 0);
}

#[test]
fn resolve_urls_rewrites_nested_rules() {
    use std::sync::Arc;
    let mut s = parse_stylesheet("@media all{a{background:url(i.png), none}} b{background-image:url(j.png)}", Origin::Author);
    s.resolve_urls(&|u| Some(Arc::from(format!("https://x/{u}"))));
    let imgs = |r: &CssRule| match r {
        CssRule::Style(r) => r
            .block
            .decls
            .iter()
            .filter_map(|d| match &d.decl {
                PropertyDeclaration::BackgroundImage(v) => Some(v.to_vec()),
                _ => None,
            })
            .next()
            .unwrap(),
        other => panic!("{other:?}"),
    };
    let CssRule::Media(_, inner) = &s.rules[0] else { panic!() };
    assert_eq!(imgs(&inner[0]), vec![Some(Arc::from("https://x/i.png")), None]);
    assert_eq!(imgs(&s.rules[1]), vec![Some(Arc::from("https://x/j.png"))]);
    s.resolve_urls(&|_| None);
    assert_eq!(imgs(&s.rules[1]), vec![None]);
}

#[test]
fn font_face_rules_carry_family_sources_and_descriptors() {
    let css = "@font-face{font-family:'Icon Font';src:url(icons.woff2) format('woff2'), url(\"icons.ttf\");\
                font-weight:700;font-style:italic;unicode-range:U+0-7F, U+E000-E0FF;font-display:swap} p{color:red}";
    let s = parse_stylesheet(css, Origin::Author);
    let CssRule::FontFace(f) = &s.rules[0] else { panic!("{:?}", s.rules[0]) };
    assert_eq!(f.family.as_ref(), "Icon Font");
    assert_eq!(f.sources.len(), 2);
    assert_eq!(f.sources[0].url.as_ref(), "icons.woff2");
    assert_eq!(f.sources[0].format.as_deref(), Some("woff2"));
    assert_eq!(f.sources[1].url.as_ref(), "icons.ttf");
    assert_eq!(f.sources[1].format, None);
    assert_eq!(f.weight, 700);
    assert!(f.italic);
    assert_eq!(f.unicode_range, vec![(0, 0x7F), (0xE000, 0xE0FF)]);
    assert_eq!(f.display, FontDisplay::Swap);
    assert_eq!(s.style_rule_count(), 1);
    // A rule without a family or source is ignored; a wildcard range is expanded.
    let mut s = parse_stylesheet("@font-face{src:url(x.woff)} @font-face{font-family:a} @font-face{font-family:b;src:url(b.woff);unicode-range:u+4??}", Origin::Author);
    assert_eq!(s.rules.len(), 1);
    let CssRule::FontFace(f) = &s.rules[0] else { panic!() };
    assert_eq!(f.weight, 400);
    assert_eq!(f.unicode_range, vec![(0x400, 0x4FF)]);
    // Font URLs resolve like image URLs.
    s.resolve_urls(&|u| Some(std::sync::Arc::from(format!("https://x/{u}"))));
    let CssRule::FontFace(f) = &s.rules[0] else { panic!() };
    assert_eq!(f.sources[0].url.as_ref(), "https://x/b.woff");
}

#[test]
fn compressed_media_queries_parse() {
    // Apple's minified sheets: no space after `@media`, none before `and`.
    let css = "@media(min-width:735px)and (max-width:1068px)and (min-height:734px){a{color:red}} @media(min-width:1069px)and (min-height:776px){b{color:red}} @media only screen and (max-width: 833px){c{color:red}}";
    let s = parse_stylesheet(css, Origin::Author);
    let hits: Vec<bool> = s.rules.iter().map(|r| matches!(r, CssRule::Media(q, _) if q.evaluate(&Device::DESKTOP))).collect();
    assert_eq!(s.rules.len(), 3);
    assert_eq!(hits, vec![false, true, false], "desktop is 1280x800: only the second matches");
}

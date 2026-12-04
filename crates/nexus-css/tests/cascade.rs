use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };
const GREEN: Rgba = Rgba { r: 0, g: 128, b: 0, a: 255 };

fn style(html: &str, css: &str) -> (Document, StyleMap) {
    let doc = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    (doc, map)
}

fn id(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn s<'a>(d: &Document, m: &'a StyleMap, el: &str) -> &'a ComputedStyle {
    m.get(id(d, el)).expect("styled element")
}

#[test]
fn specificity_beats_order() {
    let (d, m) = style("<p id=t>", "#t{color:red} p{color:blue}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn later_wins_on_equal_specificity() {
    let (d, m) = style("<p id=t>", "p{color:red} p{color:blue}");
    assert_eq!(s(&d, &m, "t").inherited.color, BLUE);
}

#[test]
fn inline_style_beats_id_and_important_beats_inline() {
    let (d, m) = style(r#"<p id=t style="color:blue">"#, "#t{color:red}");
    assert_eq!(s(&d, &m, "t").inherited.color, BLUE);
    let (d, m) = style(r#"<p id=t style="color:blue">"#, "#t{color:red!important}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn invalid_later_declaration_keeps_earlier() {
    let (d, m) = style("<p id=t>", "p{color:red; color: oklch(1 2 3)}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn inheritance() {
    let (d, m) = style(r#"<div id=a style="color:red;margin:5px"><p id=t></p></div>"#, "");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
    assert_eq!(s(&d, &m, "t").reset.margin[0], SizeC::Lp(LP::ZERO));
    assert_eq!(s(&d, &m, "a").reset.margin[0], SizeC::Lp(LP::px(5.0)));
}

#[test]
fn inherit_keyword_on_reset_property() {
    let (d, m) = style(r#"<div style="margin:5px"><p id=t></p></div>"#, "p{margin:inherit}");
    assert_eq!(s(&d, &m, "t").reset.margin[3], SizeC::Lp(LP::px(5.0)));
}

#[test]
fn initial_and_unset() {
    let (d, m) = style(r#"<div style="color:red"><p id=a></p><p id=b></p></div>"#, "#a{color:initial} #b{color:unset}");
    assert_eq!(s(&d, &m, "a").inherited.color, Rgba::BLACK);
    assert_eq!(s(&d, &m, "b").inherited.color, RED);
}

#[test]
fn em_rem_percent_vw() {
    let (d, m) = style(
        "<div><p id=t></p></div>",
        "html{font-size:10px} div{font-size:20px} p{font-size:2em;padding-left:1em;padding-right:2rem;margin-left:10vw;width:50%}",
    );
    let t = s(&d, &m, "t");
    assert_eq!(t.inherited.font_size, F32(40.0));
    assert_eq!(t.reset.padding[3], LP::px(40.0));
    assert_eq!(t.reset.padding[1], LP::px(20.0));
    assert_eq!(t.reset.margin[3], SizeC::Lp(LP::px(128.0)));
    assert_eq!(t.reset.width, SizeC::Lp(LP { px: F32(0.0), pct: F32(50.0) }));
}

#[test]
fn font_size_keywords_and_percent() {
    let (d, m) = style("<div><p id=a></p><p id=b></p><p id=c></p></div>", "div{font-size:20px} #a{font-size:small} #b{font-size:150%} #c{font-size:larger}");
    assert_eq!(s(&d, &m, "a").inherited.font_size, F32(13.0));
    assert_eq!(s(&d, &m, "b").inherited.font_size, F32(30.0));
    assert_eq!(s(&d, &m, "c").inherited.font_size, F32(24.0));
}

#[test]
fn font_weight_bolder() {
    let (d, m) = style("<div><p id=a></p></div><b><p id=b></p></b>", "b{font-weight:700} p{font-weight:bolder}");
    assert_eq!(s(&d, &m, "a").inherited.font_weight, 700);
    assert_eq!(s(&d, &m, "b").inherited.font_weight, 900);
}

#[test]
fn line_height_number_is_inherited_as_number() {
    let (d, m) = style("<div><p id=t></p></div>", "div{font-size:10px;line-height:2} p{font-size:20px}");
    assert_eq!(s(&d, &m, "t").inherited.line_height, LineHeightC::Number(F32(2.0)));
    let (d, m) = style("<div><p id=t></p></div>", "div{font-size:10px;line-height:2em} p{font-size:20px}");
    assert_eq!(s(&d, &m, "t").inherited.line_height, LineHeightC::Px(F32(20.0)));
}

#[test]
fn monospace_medium_is_13px() {
    let (d, m) = style("<pre id=a></pre><pre id=b></pre><pre id=c></pre>", "pre{font-family:monospace} #b{font-size:16px} #c{font-family:Consolas,monospace}");
    assert_eq!(s(&d, &m, "a").inherited.font_size, F32(13.0));
    assert_eq!(s(&d, &m, "b").inherited.font_size, F32(16.0));
    assert_eq!(s(&d, &m, "c").inherited.font_size, F32(16.0));
}

#[test]
fn var_basic_fallback_and_missing() {
    let (d, m) = style(
        "<p id=a></p><p id=b></p><p id=c></p>",
        ":root{--c:red} body{color:green} #a{color:var(--c)} #b{color:var(--x, blue)} #c{color:var(--missing)}",
    );
    assert_eq!(s(&d, &m, "a").inherited.color, RED);
    assert_eq!(s(&d, &m, "b").inherited.color, BLUE);
    assert_eq!(s(&d, &m, "c").inherited.color, GREEN);
}

#[test]
fn var_inside_calc_and_nested_fallback() {
    let (d, m) = style("<p id=t></p>", ":root{--w: 10px} p{width: calc(var(--w) * 3); margin-left: var(--a, var(--w))}");
    assert_eq!(s(&d, &m, "t").reset.width, SizeC::Lp(LP::px(30.0)));
    assert_eq!(s(&d, &m, "t").reset.margin[3], SizeC::Lp(LP::px(10.0)));
}

#[test]
fn var_cycle_uses_fallback() {
    let (d, m) = style("<p id=t></p>", ":root{--a:var(--b);--b:var(--a)} p{color:var(--a, green)}");
    assert_eq!(s(&d, &m, "t").inherited.color, GREEN);
}

#[test]
fn var_in_shorthand() {
    let (d, m) = style("<p id=t></p>", ":root{--m: 1px 2px} p{margin:var(--m)}");
    assert_eq!(s(&d, &m, "t").reset.margin[1], SizeC::Lp(LP::px(2.0)));
    assert_eq!(s(&d, &m, "t").reset.margin[2], SizeC::Lp(LP::px(1.0)));
}

#[test]
fn var_explosion_is_capped() {
    let mut css = String::from(":root{--l0: xxxxxxxxxxxxxxxx;");
    for i in 1..30 {
        css += &format!("--l{i}: var(--l{}) var(--l{});", i - 1, i - 1);
    }
    css += "} p{color: var(--l29, red)}";
    let start = std::time::Instant::now();
    let (d, m) = style("<p id=t>", &css);
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
    assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
}

#[test]
fn display_none_subtree_has_no_styles() {
    let (d, m) = style(r#"<div id=a style="display:none"><p id=t></p></div>"#, "");
    assert!(m.get(id(&d, "a")).is_some());
    assert!(m.get(id(&d, "t")).is_none());
}

#[test]
fn float_blockifies() {
    let (d, m) = style("<span id=t></span><span id=u></span>", "#t{float:left} #u{position:absolute;display:inline-flex}");
    assert_eq!(s(&d, &m, "t").reset.display, Display::Block);
    assert_eq!(s(&d, &m, "u").reset.display, Display::Flex);
}

#[test]
fn root_is_blockified() {
    let (d, m) = style("<html id=t>", "");
    assert_eq!(s(&d, &m, "t").reset.display, Display::Block);
}

#[test]
fn border_width_zero_without_style_and_currentcolor() {
    let (d, m) = style("<p id=a></p><p id=b></p>", "#a{border-width:4px} #b{color:red;border:2px solid}");
    assert_eq!(s(&d, &m, "a").reset.border_width[0], F32(0.0));
    assert_eq!(s(&d, &m, "b").reset.border_width[2], F32(2.0));
    assert_eq!(s(&d, &m, "b").reset.border_color[2], RED);
}

#[test]
fn media_rules_respect_device() {
    let (d, m) = style("<p id=t>", "@media (min-width:1000px){p{color:red}} @media (min-width:2000px){p{color:blue}}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn before_after_only_with_content() {
    let (d, m) = style(r#"<p id=t title="T"></p>"#, r#"p::before{content:"»" attr(title)} p::after{color:red}"#);
    let t = id(&d, "t");
    let before = m.before(t).expect("before style");
    assert_eq!(before.reset.content, ContentC::Items(vec![std::sync::Arc::from("»"), std::sync::Arc::from("T")].into()));
    assert!(m.after(t).is_none());
}

#[test]
fn identical_styles_are_shared() {
    let html = "<p>x</p>".repeat(1000);
    let (_d, m) = style(&html, "p{margin:1em}");
    let (inh, reset) = m.distinct();
    assert!(reset <= 3, "reset styles: {reset}");
    assert!(inh <= 3, "inherited styles: {inh}");
}

#[test]
fn summary_format() {
    let (d, m) = style(r#"<p id=t style="margin:1px 2px;width:calc(50% + 3px);color:#ff0000">"#, "");
    assert_eq!(
        s(&d, &m, "t").summary(),
        "display=inline position=static float=none width=calc(3px+50%) height=auto margin=1px 2px 1px 2px padding=0px 0px 0px 0px font-size=16px font-weight=400 color=#ff0000ff background=#00000000"
    );
}

#[test]
fn deep_dom_does_not_overflow() {
    let html = "<div>".repeat(5000);
    let n = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let d = parse_html(&html);
            let m = compute_styles(&d, &[], &Device::DESKTOP);
            m.distinct().1
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(n >= 1);
}

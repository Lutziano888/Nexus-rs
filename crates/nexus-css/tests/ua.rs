use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

fn styled(html: &str) -> (Document, StyleMap) {
    let doc = parse_html(html);
    let map = compute_styles(&doc, &[ua_stylesheet()], &Device::DESKTOP);
    (doc, map)
}

fn by_id(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn ua(html: &str, id: &str) -> ComputedStyle {
    let (d, m) = styled(html);
    m.get(by_id(&d, id)).expect("styled element").clone()
}

fn px(v: f32) -> SizeC {
    SizeC::Lp(LP::px(v))
}

fn close(a: SizeC, b: f32) -> bool {
    matches!(a, SizeC::Lp(lp) if (lp.px.0 - b).abs() < 0.01 && lp.pct.0 == 0.0)
}

#[test]
fn ua_sheet_is_user_agent_origin() {
    assert_eq!(ua_stylesheet().origin, Origin::UserAgent);
    assert!(ua_stylesheet().style_rule_count() > 30);
}

#[test]
fn hidden_elements() {
    let (d, m) = styled("<head><title>x</title></head><body><script id=s></script><p id=h hidden><b id=b>x</b>");
    // A display:none element keeps its own style (cascade semantics); its subtree has none.
    let none = |n: NodeId| m.get(n).map(|s| s.reset.display) == Some(Display::None);
    assert!(none(d.find_first("head").unwrap()));
    assert!(m.get(d.find_first("title").unwrap()).is_none());
    assert!(none(by_id(&d, "s")));
    assert!(none(by_id(&d, "h")));
    assert!(m.get(by_id(&d, "b")).is_none());
    assert!(m.get(d.find_first("body").unwrap()).is_some());
    let (d, m) = styled("<p id=u hidden=until-found>x");
    assert_eq!(m.get(by_id(&d, "u")).unwrap().reset.display, Display::Block);
}

#[test]
fn body_margin_8px() {
    let (d, m) = styled("<p>x");
    let body = m.get(d.find_first("body").unwrap()).unwrap();
    assert_eq!(body.reset.margin, [px(8.0); 4]);
    assert_eq!(body.reset.display, Display::Block);
    let html = m.get(d.find_first("html").unwrap()).unwrap();
    assert_eq!(html.reset.display, Display::Block);
}

#[test]
fn headings() {
    let h1 = ua("<h1 id=t>", "t");
    assert_eq!(h1.inherited.font_size, F32(32.0));
    assert!(close(h1.reset.margin[0], 21.44), "{:?}", h1.reset.margin[0]);
    assert_eq!(h1.inherited.font_weight, 700);
    assert_eq!(h1.reset.display, Display::Block);
    let h2 = ua("<h2 id=t>", "t");
    assert_eq!(h2.inherited.font_size, F32(24.0));
    assert!(close(h2.reset.margin[0], 19.92), "{:?}", h2.reset.margin[0]);
    let h3 = ua("<h3 id=t>", "t");
    assert!((h3.inherited.font_size.0 - 18.72).abs() < 0.01);
    assert!(close(h3.reset.margin[0], 18.72), "{:?}", h3.reset.margin[0]);
}

#[test]
fn paragraph_and_lists() {
    let p = ua("<p id=t>", "t");
    assert_eq!(p.reset.margin[0], px(16.0));
    assert_eq!(p.reset.margin[3], px(0.0));
    let ul = ua("<ul id=t><li id=l>", "t");
    assert_eq!(ul.reset.padding[3], LP::px(40.0));
    assert_eq!(ul.inherited.list_style_type, ListStyleType::Disc);
    assert_eq!(ua("<ol id=t>", "t").inherited.list_style_type, ListStyleType::Decimal);
    assert_eq!(ua("<ul><li id=l>", "l").reset.display, Display::ListItem);
    let nested = ua("<ul><li><ul id=t><li>", "t");
    assert_eq!(nested.inherited.list_style_type, ListStyleType::Circle);
    assert_eq!(nested.reset.margin[0], px(0.0));
}

#[test]
fn inline_semantics() {
    assert_eq!(ua("<b id=t>", "t").inherited.font_weight, 700);
    assert_eq!(ua("<strong id=t>", "t").inherited.font_weight, 700);
    assert_eq!(ua("<i id=t>", "t").inherited.font_style, FontStyle::Italic);
    assert_eq!(ua("<em id=t>", "t").inherited.font_style, FontStyle::Italic);
    let a = ua("<a id=t href=x>", "t");
    assert_eq!(a.inherited.color, Rgba { r: 0, g: 0, b: 0xee, a: 255 });
    assert_eq!(a.reset.text_decoration_line, text_decoration::UNDERLINE);
    assert_eq!(a.reset.display, Display::Inline);
    let anchor = ua("<a id=t name=x>", "t");
    assert_eq!(anchor.reset.text_decoration_line, 0);
    let code = ua("<code id=t>", "t");
    assert_eq!(code.inherited.font_size, F32(13.0));
    assert!(code.inherited.is_monospace_only());
}

#[test]
fn pre_is_preformatted_monospace() {
    let pre = ua("<pre id=t>", "t");
    assert_eq!(pre.inherited.white_space, WhiteSpace::Pre);
    assert_eq!(pre.inherited.font_size, F32(13.0));
    assert_eq!(pre.reset.margin[0], px(13.0));
}

#[test]
fn tables() {
    let html = "<table id=t><tr id=r><th id=h>a<td id=d>b</table>";
    assert_eq!(ua(html, "t").reset.display, Display::Table);
    assert_eq!(ua(html, "r").reset.display, Display::TableRow);
    assert_eq!(ua(html, "d").reset.display, Display::TableCell);
    let th = ua(html, "h");
    assert_eq!(th.reset.display, Display::TableCell);
    assert_eq!(th.inherited.font_weight, 700);
    assert_eq!(th.inherited.text_align, TextAlign::Center);
    let (d, m) = styled(html);
    let tbody = m.get(d.find_first("tbody").unwrap()).unwrap();
    assert_eq!(tbody.reset.display, Display::TableRowGroup);
}

#[test]
fn blockquote_and_hr() {
    assert_eq!(ua("<blockquote id=t>", "t").reset.margin[3], px(40.0));
    let hr = ua("<hr id=t>", "t");
    assert_eq!(hr.reset.border_style[0], BorderStyle::Inset);
    assert_eq!(hr.reset.border_width[0], F32(1.0));
    assert_eq!(hr.border_color(0), Rgba { r: 128, g: 128, b: 128, a: 255 });
    assert_eq!(hr.reset.display, Display::Block);
}

#[test]
fn form_controls_are_inline_block() {
    for tag in ["input", "select", "textarea", "button"] {
        assert_eq!(ua(&format!("<{tag} id=t>"), "t").reset.display, Display::InlineBlock, "{tag}");
    }
    // A button is an inline flex box (a column) so that its content sits in the middle of a taller button.
    assert_eq!(ua("<button id=t>", "t").reset.display, Display::InlineBlock);
}

#[test]
fn noscript_is_visible() {
    let (d, m) = styled("<body><noscript id=n><p id=p>x</p></noscript>");
    assert!(m.get(by_id(&d, "n")).is_some());
    // Scripting is off, so the fallback content is real markup and gets styled.
    assert_eq!(m.get(by_id(&d, "p")).unwrap().reset.display, Display::Block);
}

#[test]
fn every_ua_rule_parses() {
    let blocks = include_str!("../src/ua.css").matches('{').count();
    assert_eq!(ua_stylesheet().style_rule_count(), blocks);
}

fn with_author(html: &str, css: &str) -> (Document, StyleMap) {
    let doc = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let map = compute_styles(&doc, &[ua_stylesheet(), &sheet], &Device::DESKTOP);
    (doc, map)
}

#[test]
fn revert_rolls_back_to_the_ua_sheet() {
    let (d, m) = with_author(
        "<div id=a></div><ul id=b></ul><h1 id=c></h1><p id=e></p><div id=v></div><div id=w></div>",
        "div{display:inline} div{display:revert} ul{padding:0} ul{padding-left:revert} \
         h1{font-size:10px;font-size:revert} p{margin:0;margin-top:revert-layer;color:red} p{color:revert} \
         #v{display:inline;display:var(--missing, revert)} #w{--r:revert;display:var(--r)}",
    );
    let get = |id: &str| m.get(by_id(&d, id)).unwrap().clone();
    assert_eq!(get("a").reset.display, Display::Block);
    assert_eq!(get("b").reset.padding[3], LP::px(40.0));
    assert_eq!(get("c").inherited.font_size, F32(32.0));
    assert_eq!(get("e").reset.margin[0], px(16.0));
    assert_eq!(get("e").inherited.color, Rgba::BLACK, "no UA color: revert acts as unset");
    assert_eq!(get("v").reset.display, Display::Block, "revert produced by var() substitution");
    // A CSS-wide keyword on a custom property applies to that property and is not its value:
    // --r has none, so `display: var(--r)` is invalid at computed-value time → unset → inline.
    assert_eq!(get("w").reset.display, Display::Inline);
}

//! Presentational hints: HTML attributes that map to CSS (HTML §15 "Rendering").

use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };

fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r, g, b, a: 255 }
}

fn find(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

/// Style of `#id` with the UA sheet and the page's `<style>` elements as author sheet.
fn styled(html: &str, id: &str) -> ComputedStyle {
    let doc = parse_html(html);
    let css: String = doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("style"))
        .map(|n| doc.text_content(n))
        .collect();
    let author = parse_stylesheet(&css, Origin::Author);
    let map = compute_styles(&doc, &[ua_stylesheet(), &author], &Device::DESKTOP);
    map.get(find(&doc, id)).expect("styled element").clone()
}

fn px(v: f32) -> SizeC {
    SizeC::Lp(LP::px(v))
}

fn pct(v: f32) -> SizeC {
    SizeC::Lp(LP { px: F32(0.0), pct: F32(v) })
}

#[test]
fn legacy_colors() {
    assert_eq!(parse_legacy_color("red"), Some(RED));
    assert_eq!(parse_legacy_color("#f00"), Some(RED));
    assert_eq!(parse_legacy_color("  #0a0b0c "), Some(rgb(10, 11, 12)));
    assert_eq!(parse_legacy_color("chucknorris"), Some(rgb(192, 0, 0)));
    assert_eq!(parse_legacy_color("fff"), Some(rgb(15, 15, 15)));
    assert_eq!(parse_legacy_color("transparent"), None);
    assert_eq!(parse_legacy_color(""), None);
}

#[test]
fn bgcolor_maps_to_background() {
    let html = r##"<body id=b bgcolor=ff6600><table id=t bgcolor=red><tr><td id=c bgcolor="#00ff00">x</td></tr></table>"##;
    assert_eq!(styled(html, "t").reset.background_color, RED);
    assert_eq!(styled(html, "c").reset.background_color, rgb(0, 255, 0));
    assert_eq!(styled(html, "b").reset.background_color, rgb(255, 102, 0));
}

#[test]
fn font_element() {
    let s = styled(r#"<font id=a color=blue size=5 face="Arial, Verdana, sans-serif">x</font>"#, "a");
    assert_eq!(s.inherited.color, BLUE);
    assert_eq!(s.inherited.font_size, F32(24.0));
    assert_eq!(
        &*s.inherited.font_family,
        &[
            FontFamily::Named("Arial".into()),
            FontFamily::Named("Verdana".into()),
            FontFamily::Generic(GenericFamily::SansSerif)
        ]
    );
    let size = |v: &str| styled(&format!("<font id=a size=\"{v}\">x</font>"), "a").inherited.font_size.0;
    assert_eq!(size("+1"), 18.0);
    assert_eq!(size("-2"), 10.0);
    assert_eq!(size("9"), 48.0);
    assert_eq!(size("0"), 10.0);
    assert_eq!(size("x"), 16.0);
}

#[test]
fn dimensions() {
    let s = styled("<img id=a width=20 height=40>", "a");
    assert_eq!((s.reset.width, s.reset.height), (px(20.0), px(40.0)));
    assert_eq!(styled(r#"<img id=a width="50%">"#, "a").reset.width, pct(50.0));
    assert_eq!(styled(r#"<img id=a width="100px">"#, "a").reset.width, px(100.0));
    assert_eq!(styled("<img id=a width=abc>", "a").reset.width, SizeC::Auto);
    assert_eq!(styled("<table id=a width=0><tr><td>x</td></tr></table>", "a").reset.width, SizeC::Auto);
    assert_eq!(styled("<table><tr><td id=a width=0>x</td></tr></table>", "a").reset.width, SizeC::Auto);
    assert_eq!(styled("<img id=a width=0>", "a").reset.width, px(0.0));
    let s = styled("<svg id=a width=24 height=24></svg>", "a");
    assert_eq!((s.reset.width, s.reset.height), (px(24.0), px(24.0)));
}

#[test]
fn svg_dimensions_are_css_lengths() {
    let svg = |attrs: &str| styled(&format!("<div style=\"font-size:16px\"><svg id=a {attrs}></svg></div>"), "a");
    let s = svg("width=\"1em\" height=\"2em\"");
    assert_eq!((s.reset.width, s.reset.height), (px(16.0), px(32.0)));
    assert_eq!(svg("width=\"2.5\"").reset.width, px(2.5));
    assert_eq!(svg("width=\"1e1\"").reset.width, px(10.0));
    assert_eq!(svg("width=\"calc(10px + 5px)\"").reset.width, px(15.0));
    assert_eq!(svg("width=\"50%\"").reset.width, pct(50.0));
    assert_eq!(svg("width=\" 20px \"").reset.width, px(20.0));
    assert_eq!(svg("width=\"20 px\"").reset.width, SizeC::Auto);
    assert_eq!(svg("width=\"foo\"").reset.width, SizeC::Auto);
}

#[test]
fn align_and_valign() {
    assert_eq!(styled("<div id=a align=center>x</div>", "a").inherited.text_align, TextAlign::Center);
    assert_eq!(styled("<p id=a align=right>x</p>", "a").inherited.text_align, TextAlign::Right);
    let td = |attrs: &str| styled(&format!("<table><tr><td id=a {attrs}>x</td></tr></table>"), "a");
    assert_eq!(td("align=middle").inherited.text_align, TextAlign::Center);
    assert_eq!(td("valign=top").reset.vertical_align, VerticalAlignC::Top);
    assert_eq!(td("nowrap").inherited.white_space, WhiteSpace::Nowrap);
    let t = styled("<table id=a align=center><tr><td>x</td></tr></table>", "a");
    assert_eq!((t.reset.margin[1], t.reset.margin[3]), (SizeC::Auto, SizeC::Auto));
    assert_eq!(styled("<table id=a align=left><tr><td>x</td></tr></table>", "a").reset.float, Float::Left);
    assert_eq!(styled("<img id=a align=right>", "a").reset.float, Float::Right);
    assert_eq!(styled("<img id=a align=middle>", "a").reset.vertical_align, VerticalAlignC::Middle);
    let hr = styled("<hr id=a align=left>", "a");
    assert_eq!((hr.reset.margin[3], hr.reset.margin[1]), (px(0.0), SizeC::Auto));
}

#[test]
fn author_css_beats_hints() {
    assert_eq!(styled("<style>#a{width:5px}</style><img id=a width=20>", "a").reset.width, px(5.0));
    assert_eq!(styled(r#"<img id=b width=20 style="width:7px">"#, "b").reset.width, px(7.0));
    assert_eq!(styled("<style>#c{width:revert}</style><img id=c width=20>", "c").reset.width, SizeC::Auto);
}

#[test]
fn misc_hints() {
    let b = styled("<body id=b marginwidth=0 marginheight=0 text=red>", "b");
    assert_eq!(b.reset.margin, [px(0.0); 4]);
    assert_eq!(b.inherited.color, RED);
    let img = styled("<img id=a hspace=5 vspace=6>", "a");
    assert_eq!(img.reset.margin, [px(6.0), px(5.0), px(6.0), px(5.0)]);
    let t = styled("<table id=a border=2><tr><td>x</td></tr></table>", "a");
    assert_eq!(t.reset.border_width, [F32(2.0); 4]);
    assert_eq!(t.reset.border_style, [BorderStyle::Outset; 4]);
    let t = styled("<table id=a border=x><tr><td>x</td></tr></table>", "a");
    assert_eq!(t.reset.border_width, [F32(1.0); 4]);
    let img = styled("<img id=a border=3>", "a");
    assert_eq!((img.reset.border_width, img.reset.border_style), ([F32(3.0); 4], [BorderStyle::Solid; 4]));
    assert_eq!(styled("<ol id=a type=a><li>x</ol>", "a").inherited.list_style_type, ListStyleType::LowerAlpha);
    assert_eq!(styled("<ol id=a type=I><li>x</ol>", "a").inherited.list_style_type, ListStyleType::UpperRoman);
    assert_eq!(styled("<ul id=a type=SQUARE><li>x</ul>", "a").inherited.list_style_type, ListStyleType::Square);
    assert_eq!(styled("<ol><li id=a type=i>x</ol>", "a").inherited.list_style_type, ListStyleType::LowerRoman);
    assert_eq!(styled("<p>a<br id=a clear=all>b", "a").reset.clear, Clear::Both);
}

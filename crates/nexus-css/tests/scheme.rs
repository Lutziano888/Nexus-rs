//! The color scheme: what the user prefers, what the page supports, and the colors that depend on it.
//! The dark values are the ones Edge computes.

use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, ComputedStyle, Device, Origin, Rgba, StyleMap};
use nexus_dom::{parse_html, Document};

const DARK: Device = Device { dark: true, ..Device::DESKTOP };

fn styles(html: &str, css: &str, device: &Device) -> (Document, StyleMap) {
    let doc = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let map = compute_styles(&doc, &[ua_stylesheet(), &sheet], device);
    (doc, map)
}

fn of<'a>((doc, map): &'a (Document, StyleMap), name: &str) -> &'a ComputedStyle {
    map.get(doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some(name)).expect("element")).expect("style")
}

fn hex(v: u32) -> Rgba {
    Rgba { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 }
}

#[test]
fn a_page_follows_the_scheme_the_user_prefers_if_it_supports_it() {
    for (scheme, device, dark) in [
        ("light dark", &DARK, true),
        ("light dark", &Device::DESKTOP, false),
        ("dark", &Device::DESKTOP, true),
        ("light", &DARK, false),
        ("only light", &DARK, false),
        ("normal", &DARK, false),
    ] {
        let by_css = styles("<p>x</p>", &format!(":root{{color-scheme:{scheme}}}"), device);
        let by_meta = styles(&format!("<head><meta name=Color-Scheme content='{scheme}'></head><p>x</p>"), "", device);
        for page in [&by_css, &by_meta] {
            let p = of(page, "p");
            assert_eq!(p.inherited.color_scheme.is_dark(), dark, "{scheme}");
            assert_eq!(p.inherited.color, hex(if dark { 0xffffff } else { 0 }), "{scheme}");
        }
    }
    // A page that says nothing stays as it is.
    assert!(!of(&styles("<p>x</p>", "", &DARK), "p").inherited.color_scheme.is_dark());
    // The style sheet is stronger than the `<meta>`.
    let page = styles("<head><meta name=color-scheme content=dark></head><p>x</p>", ":root{color-scheme:light}", &DARK);
    assert!(!of(&page, "p").inherited.color_scheme.is_dark());
}

#[test]
fn colors_follow_the_scheme() {
    let css = |scheme: &str| {
        format!(
            "p{{color:canvastext;background:light-dark(#112233,#445566);border:1px solid light-dark(red,blue);\
             color-scheme:{scheme};box-shadow:0 0 1px linktext;outline:1px solid buttonface;\
             text-decoration:underline light-dark(red,blue)}} i{{background:color-mix(in srgb,light-dark(#000,#fff) 50%,#f00)}} b{{color:initial}}"
        )
    };
    // `color-scheme` comes after the colors that need it.
    for (scheme, text, back, edge, shadow, outline, mixed) in [
        ("light", 0, 0x112233, 0xff0000, 0x0000ee, 0xefefef, 0x800000),
        ("dark", 0xffffff, 0x445566, 0x0000ff, 0x9e9eff, 0x6b6b6b, 0xff8080),
    ] {
        let page = styles("<p>x<i>y</i><b>z</b></p>", &css(scheme), &Device::DESKTOP);
        let p = of(&page, "p");
        assert_eq!(p.inherited.color, hex(text), "{scheme}");
        assert_eq!(p.reset.background_color, hex(back), "{scheme}");
        assert_eq!(p.reset.border_color[0].resolve(Rgba::BLACK), hex(edge), "{scheme}");
        assert_eq!(p.reset.box_shadow[0].color, hex(shadow), "{scheme}");
        assert_eq!(p.reset.outline_color.resolve(Rgba::BLACK), hex(outline), "{scheme}");
        assert_eq!(p.reset.text_decoration_color.resolve(Rgba::BLACK), hex(edge), "{scheme}");
        assert_eq!(of(&page, "i").reset.background_color, hex(mixed), "{scheme}");
        assert_eq!(of(&page, "b").inherited.color, hex(text), "{scheme}");
    }
}

#[test]
fn controls_and_links_have_the_browsers_dark_colors_but_keep_what_the_page_gives_them() {
    let html = "<a href=x>l</a><input><button>b</button><select></select><textarea></textarea>";
    let page = styles(html, ":root{color-scheme:light dark}", &DARK);
    assert_eq!(of(&page, "a").inherited.color, hex(0x9e9eff));
    for (name, back) in [("input", 0x3b3b3b), ("button", 0x6b6b6b), ("select", 0x3b3b3b), ("textarea", 0x3b3b3b)] {
        assert_eq!(of(&page, name).reset.background_color, hex(back), "{name}");
        assert_eq!(of(&page, name).inherited.color, hex(0xffffff), "{name}");
    }
    // White and #efefef are what the browser uses in the light scheme: from the page they are the page's.
    let page = styles(html, ":root{color-scheme:dark} button{background:#fff;color:#123} input{background:#efefef}", &DARK);
    assert_eq!(of(&page, "button").reset.background_color, hex(0xffffff));
    assert_eq!(of(&page, "button").inherited.color, hex(0x112233));
    assert_eq!(of(&page, "input").reset.background_color, hex(0xefefef));
    // The text of a control is not the one around it (white fields on a dark page).
    let page = styles(html, "body{color:#fff;background:#000}", &Device::DESKTOP);
    assert_eq!(of(&page, "input").inherited.color, hex(0));
    assert_eq!(of(&page, "button").inherited.color, hex(0));
}

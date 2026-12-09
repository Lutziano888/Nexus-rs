use nexus_css::Device;
use nexus_engine::*;

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

/// `html` loaded from https://x.test/a/ with the UA styles and laid out with the test fonts (16 px: every
/// character is 16 × 16 px).
fn laid_out(html: &str) -> Page {
    let base = Url::parse("https://x.test/a/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
    page.layout(&mut test_fonts());
    page
}

#[test]
fn link_at_resolves_and_skips() {
    let html = "<base href=\"/b/\"><body style=\"margin:0\">\
                <div style=\"height:20px\"><a href=\"c\">x</a></div>\
                <div style=\"height:20px\"><a href=\"  #f \">x</a></div>\
                <div style=\"height:20px\"><a href=\"\">x</a></div>\
                <div style=\"height:20px\"><a href=\"http://[\">x</a></div>\
                <div style=\"height:20px\"><a>x</a></div>\
                <div style=\"height:20px\"><a href=\"javascript:void(0)\">x</a></div>\
                <div style=\"height:20px\">\
                <a href=\"d\"><b>x</b><span style=\"display:inline-block\">y</span></a></div>";
    let page = laid_out(html);
    let at = |x: f32, y: f32| page.link_at(x, y).map(|u| u.to_string());
    assert_eq!(at(5.0, 5.0).as_deref(), Some("https://x.test/b/c"));
    assert_eq!(at(5.0, 25.0).as_deref(), Some("https://x.test/b/#f"));
    assert_eq!(at(5.0, 45.0), None);
    assert_eq!(at(5.0, 65.0), None);
    assert_eq!(at(5.0, 85.0), None);
    assert_eq!(at(5.0, 105.0).as_deref(), Some("javascript:void(0)"));
    // Through an inline element and an inline-block in the link.
    assert_eq!(at(5.0, 125.0).as_deref(), Some("https://x.test/b/d"));
    assert_eq!(at(20.0, 125.0).as_deref(), Some("https://x.test/b/d"));
    // Beside the link text: the div, no link.
    assert_eq!(at(500.0, 5.0), None);
    assert_eq!(at(f32::NAN, 5.0), None);
    assert_eq!(at(5.0, 1e9), None);
}

#[test]
fn link_at_needs_layout() {
    let base = Url::parse("https://x.test/a/").unwrap();
    let html = "<body style=\"margin:0\"><a href=\"c\">x</a>";
    let page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
    assert_eq!(page.link_at(5.0, 5.0), None);
    assert_eq!(page.anchor_top(""), None);
}

#[test]
fn anchor_top_finds_ids_and_names() {
    let html = "<body style=\"margin:0\"><div style=\"height:100px\"></div>\
                <h2 id=\"Große\" style=\"margin:0;height:100px\">T</h2>\
                <div><a name=n>x</a></div><div id=n style=\"height:10px\"></div>\
                <span id=hidden style=\"display:none\">h</span><div style=\"height:2000px\"></div>";
    let page = laid_out(html);
    assert_eq!(page.anchor_top("Gro%C3%9Fe"), Some(100.0));
    assert_eq!(page.anchor_top("Große"), Some(100.0));
    // An id comes before a name, wherever it is.
    assert_eq!(page.anchor_top("n"), Some(216.0));
    assert_eq!(page.anchor_top(""), Some(0.0));
    assert_eq!(page.anchor_top("top"), Some(0.0));
    assert_eq!(page.anchor_top("TOP"), Some(0.0));
    assert_eq!(page.anchor_top("fehlt"), None);
    assert_eq!(page.anchor_top("hidden"), None);
    // Broken escapes stay literal or become U+FFFD; nothing panics.
    assert_eq!(page.anchor_top("%"), None);
    assert_eq!(page.anchor_top("%E4%"), None);
    assert_eq!(page.anchor_top("%zz"), None);
}

#[test]
fn anchor_top_finds_a_name() {
    let html = "<body style=\"margin:0\"><div style=\"height:200px\"></div><div><a name=n>x</a></div>\
                <div style=\"height:2000px\"></div>";
    let page = laid_out(html);
    assert_eq!(page.anchor_top("n"), Some(200.0));
    // Only `a` elements are found by name.
    let html = "<body style=\"margin:0\"><div style=\"height:200px\"></div><div name=m>x</div>";
    assert_eq!(laid_out(html).anchor_top("m"), None);
}

#[test]
fn link_in_fixed_bar_after_scroll() {
    let html = "<body style=\"margin:0\"><div style=\"height:3000px\"></div>\
                <div style=\"position:fixed;top:0;left:0;height:20px;width:100px\"><a href=\"/bar\">x</a></div>";
    let page = laid_out(html);
    // Scrolled by 1000 the bar is at page rows 1000..1020.
    let at = |y: f32, scroll: f32| page.link_at_scrolled(5.0, y, scroll, 600.0).map(|u| u.to_string());
    assert_eq!(at(5.0, 0.0).as_deref(), Some("https://x.test/bar"));
    assert_eq!(at(1005.0, 1000.0).as_deref(), Some("https://x.test/bar"));
    assert_eq!(at(5.0, 1000.0), None);
    // The scroll-unaware `link_at` finds it where the layout put it.
    assert_eq!(page.link_at(5.0, 5.0).map(|u| u.to_string()).as_deref(), Some("https://x.test/bar"));
}

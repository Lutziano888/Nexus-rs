use nexus_css::Device;
use nexus_engine::{focus_order, NoLoader, Page};

fn load(html: &str) -> Page {
    Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP)
}

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

#[test]
fn tab_order_lists_links_and_controls_that_take_focus() {
    let html = "<a id=a1 href=/>l</a><a id=a2>no</a><input id=i1><input id=i2 disabled><input id=h type=hidden>\
                <select id=s><option>x</option></select><textarea id=t></textarea><button id=b>b</button>\
                <div id=d tabindex=0>x</div><div id=n tabindex=-1>y</div>\
                <div style='display:none'><input id=gone></div>";
    let mut p = load(html);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let doc = &p.doc;
    let ids: Vec<&str> = focus_order(doc, p.boxes.as_ref().expect("laid out"))
        .iter()
        .filter_map(|&n| doc.attr(n, "id"))
        .collect();
    assert_eq!(ids, ["a1", "i1", "s", "t", "b", "d"]);
}

//! `Page::restyle_changes` skips the box tree and layout when only paint and `translate` differ: the picture must be
//! the one a new layout gives.

use std::collections::HashMap;

use nexus_css::Device;
use nexus_engine::*;

const PAGE: &str = "<style>
body { margin: 0; font: 10px Test; }
#player { position: relative; width: 400px; height: 200px; overflow: hidden; background: #000; }
#bar { position: absolute; bottom: 0; left: 0; width: 100%; height: 5px; background: #f00; transform-origin: 0 0; transform: scaleX(0.1); }
#scrub { position: absolute; left: 0; bottom: 0; width: 10px; height: 10px; background: #fff; transform: translateX(0px); }
#card { width: 200px; padding: 4px; background: #eee; transform: translate(5px, 2px); }
#card:hover { transform: translate(5px, -3px); }
#inner { position: absolute; width: 4px; height: 4px; background: #00f; }
#dim { opacity: 1; background: #0a0; height: 20px; }
#dim.off { opacity: 0.5; }
#dim.wide { width: 300px; }
#card.red { color: #f00; }
#dim.note::after { content: 'x'; }
</style>
<div id=player><div id=bar></div><div id=scrub></div></div>
<div id=card>Text <span id=s>in a span</span> <div style='display:inline-block;width:20px;height:8px;background:#f0f'></div><div id=inner></div></div>
<div id=dim>dim</div>
<div id=last>after</div>";

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

fn load() -> (Page, nexus_text::Fonts) {
    let base = Url::parse("https://ex.test/page.html").unwrap();
    let mut page = Page::load(PAGE.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &Device::DESKTOP);
    let mut fonts = test_fonts();
    page.restyle();
    page.layout(&mut fonts);
    page.paint(&fonts);
    (page, fonts)
}

fn node(p: &Page, id: &str) -> NodeId {
    let d = &p.doc;
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn picture(p: &Page) -> String {
    let list = p.display.as_ref().expect("painted");
    let mut rects: Vec<_> = p.node_rects().into_iter().map(|(n, r)| (n, r.map(|v| (v * 100.0).round()))).collect();
    rects.sort_by_key(|r| r.0);
    format!("{:?}\n{:?}\n{:?}\n{:?}", list.items, list.bounds, list.glyphs, rects)
}

/// Makes the changes one after the other on a page that takes the short way where it can, and checks it against a
/// page that always lays out anew.
fn both_ways(changes: &[(&str, &str, &str, Update)]) {
    let (mut short, mut fonts) = load();
    let (mut full, mut full_fonts) = load();
    for &(id, name, value, want) in changes {
        let n = node(&short, id);
        short.doc.set_attr(n, name, value);
        let update = short.restyle_changes();
        assert_eq!(update, want, "{id} {name}={value}");
        if update == Update::Relayout {
            short.layout(&mut fonts);
        }
        if update != Update::None {
            short.paint(&fonts);
        }
        let n = node(&full, id);
        full.doc.set_attr(n, name, value);
        full.restyle();
        full.layout(&mut full_fonts);
        full.paint(&full_fonts);
        assert_eq!(picture(&short), picture(&full), "{id} {name}={value}");
    }
}

#[test]
fn transforms_translations_and_opacity_need_no_layout() {
    both_ways(&[
        ("bar", "style", "transform: scaleX(0.4)", Update::Repaint),
        ("bar", "aria-valuenow", "4", Update::None),
        ("bar", "data-state", "playing", Update::None),
        ("scrub", "style", "transform: translateX(160px)", Update::Repaint),
        ("card", "style", "transform: translate(30px, 6px)", Update::Repaint),
        ("card", "style", "transform: translate(10%, 50%)", Update::Repaint),
        ("dim", "class", "off", Update::Repaint),
        ("dim", "style", "background: #123456", Update::Repaint),
        ("s", "style", "background-color: #ff0", Update::Repaint),
        ("scrub", "style", "transform: translateX(2px)", Update::Repaint),
    ]);
}

#[test]
fn everything_else_is_laid_out_again() {
    both_ways(&[
        ("dim", "class", "wide", Update::Relayout),
        ("card", "class", "red", Update::Relayout),
        ("dim", "class", "note", Update::Relayout),
        ("last", "hidden", "", Update::Relayout),
        ("card", "style", "transform: none", Update::Relayout),
    ]);
}

#[test]
fn a_text_change_is_laid_out_again() {
    let (mut p, _) = load();
    let n = node(&p, "last");
    let text = p.doc.node(n).first_child.unwrap();
    p.doc.set_text_data(text, "changed");
    assert_eq!(p.restyle_changes(), Update::Relayout);
    // A restyle that was not laid out leaves the boxes behind: the next one may not patch them.
    let bar = node(&p, "bar");
    p.doc.set_attr(bar, "aria-valuenow", "1");
    assert_eq!(p.restyle_changes(), Update::Relayout);
}

#[test]
fn hover_moves_a_translated_box() {
    let (mut p, fonts) = load();
    let card = node(&p, "card");
    let before = p.node_rects().into_iter().find(|r| r.0 == card.index()).unwrap().1;
    let update = p.set_hover(Some(card));
    assert_eq!(update, Update::Repaint);
    p.paint(&fonts);
    let after = p.node_rects().into_iter().find(|r| r.0 == card.index()).unwrap().1;
    assert_eq!(after[1], before[1] - 5.0);
}

#[test]
fn inline_svg_pictures_follow_their_markup_and_color() {
    let html = "<div id=d style='color:#f00'><svg id=s width=10 height=10><path id=p d='M0 0h10v10z' fill=currentColor></path></svg></div>";
    let base = Url::parse("https://ex.test/page.html").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &Device::DESKTOP);
    let mut fonts = test_fonts();
    // The `data:` URL asked for after the latest change, written out.
    let mut asked = |page: &mut Page| {
        page.restyle();
        page.layout(&mut fonts);
        let mut urls: Vec<String> = page.image_requests(0.0).into_iter().map(|r| r.url.to_string()).collect();
        assert!(urls.len() <= 1);
        urls.pop()
    };
    let first = asked(&mut page).expect("the icon");
    assert!(first.contains("%23ff0000") && first.contains("h10v10z"), "{first}");
    assert_eq!(asked(&mut page), None, "asked for once");
    let d = node(&page, "d");
    page.doc.set_attr(d, "style", "color:#0f0");
    assert!(asked(&mut page).expect("new colour").contains("%2300ff00"));
    let path = node(&page, "p");
    page.doc.set_attr(path, "d", "M0 0h5v5z");
    assert!(asked(&mut page).expect("new shape").contains("h5v5z"));
}

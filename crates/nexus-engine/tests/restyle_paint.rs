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
#pic { width: 36px; height: 36px; visibility: hidden; }
x-shadow[loaded] #pic { visibility: visible; }
</style>
<div id=player><div id=bar></div><div id=scrub></div></div>
<div id=card>Text <span id=s>in a span</span> <div style='display:inline-block;width:20px;height:8px;background:#f0f'></div><div id=inner></div></div>
<div id=dim>dim</div>
<div id=last>after</div>
<div style='display:inline-block'><span id=time>0:07</span> / 3:32</div><div id=gone style='display:none'>x</div><x-shadow id=shadow><img id=pic></x-shadow><img id=free>";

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
        let update = short.restyle_changes(&mut fonts);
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

/// A profile picture on YouTube: the source comes when it scrolls into view, then its element is marked as loaded.
#[test]
fn a_picture_of_fixed_size_gets_its_source_without_a_layout() {
    both_ways(&[
        ("pic", "src", "https://ex.test/a.png", Update::None),
        ("shadow", "loaded", "", Update::Repaint),
        ("pic", "src", "https://ex.test/b.png", Update::None),
        ("free", "src", "https://ex.test/a.png", Update::Relayout),
        ("pic", "width", "40", Update::Relayout),
    ]);
    let (mut p, mut fonts) = load();
    let (pic, shadow) = (node(&p, "pic"), node(&p, "shadow"));
    p.doc.set_attr(shadow, "loaded", "");
    p.doc.set_attr(pic, "src", "https://ex.test/a.png");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Repaint);
    let asked = p.image_requests(0.0);
    assert_eq!(asked.iter().map(|r| &*r.key).collect::<Vec<_>>(), ["https://ex.test/a.png"], "the new source is asked for");
    assert_eq!(p.image_probed("https://ex.test/a.png", Probe::Ready { width: 88, height: 88 }), Update::Repaint);
    p.paint(&fonts);
    let short = picture(&p);
    assert!(short.contains("a.png"));
    p.restyle();
    p.layout(&mut fonts);
    p.paint(&fonts);
    assert_eq!(short, picture(&p));
    // A known picture shows at once, and goes with its source.
    p.doc.set_attr(pic, "src", "https://ex.test/none.png");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Repaint);
    p.doc.set_attr(pic, "src", "https://ex.test/a.png");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Repaint);
    p.paint(&fonts);
    assert_eq!(short, picture(&p));
}

#[test]
fn everything_else_is_laid_out_again() {
    both_ways(&[
        ("dim", "class", "wide", Update::Relayout),
        ("card", "class", "red", Update::Repaint),
        ("dim", "class", "note", Update::Relayout),
        ("last", "hidden", "", Update::Relayout),
        ("card", "style", "transform: none", Update::Relayout),
    ]);
}

#[test]
fn a_text_change_is_laid_out_again() {
    let (mut p, mut fonts) = load();
    let n = node(&p, "last");
    let text = p.doc.node(n).first_child.unwrap();
    p.doc.set_text_data(text, "changed");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Relayout);
    // A restyle that was not laid out leaves the boxes behind: the next one may not patch them.
    let bar = node(&p, "bar");
    p.doc.set_attr(bar, "aria-valuenow", "1");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Relayout);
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

/// Every way a change can reach an icon that itself did not change (its picture is written anew only then).
#[test]
fn an_inline_svg_picture_follows_every_change_that_reaches_it() {
    let html = "<style>.red { color: #f00 } .on path { fill: #0f0 } .off path { display: none } i ~ svg path { fill: #00f }</style>\
        <div id=d><b id=w>x</b><svg id=s width=10 height=10><g id=g><path id=p d='M0 0h10v10z' fill=currentColor></path></g><text id=t>a</text></svg></div>";
    let base = Url::parse("https://ex.test/page.html").unwrap();
    let steps: [(&str, fn(&mut Page), &str, bool); 9] = [
        ("inherited color", |p| { p.doc.set_attr(node(p, "d"), "class", "red"); }, "%23ff0000", true),
        ("a class outside", |p| { p.doc.set_attr(node(p, "d"), "class", "on"); }, "fill:%2300ff00", true),
        ("a part hidden", |p| { p.doc.set_attr(node(p, "d"), "class", "off"); }, "display:none", true),
        ("a sibling before", |p| { let i = p.doc.create_element("i"); let w = node(p, "w"); p.doc.insert_before(w, i); }, "fill:%230000ff", true),
        ("an attribute", |p| { p.doc.set_attr(node(p, "p"), "d", "M0 0h5v5z"); }, "h5v5z", true),
        ("a part taken out", |p| { let q = node(p, "p"); p.doc.detach(q); }, "h10v10z", false),
        ("a part added", |p| { let c = p.doc.create_element("circle"); p.doc.append(node(p, "g"), c); }, "%3Ccircle", true),
        ("text", |p| { let q = p.doc.node(node(p, "t")).first_child.unwrap(); p.doc.set_text_data(q, "bcd"); }, "bcd", true),
        ("something else", |p| { p.doc.set_attr(node(p, "w"), "style", "display:block"); }, "h10v10z", true),
    ];
    for (what, change, part, there) in steps {
        let mut page = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &Device::DESKTOP);
        let mut fonts = test_fonts();
        page.restyle();
        page.layout(&mut fonts);
        let first = page.image_requests(0.0).pop().expect("the icon").url.to_string();
        change(&mut page);
        if page.restyle_changes(&mut fonts) == Update::Relayout {
            page.layout(&mut fonts);
        }
        let now = page.image_requests(0.0).pop().map_or(first, |r| r.url.to_string());
        assert_eq!(now.contains(part), there, "{what}: {now}");
    }
}

/// Another text color under the mouse is painted without a new layout: the text carries the color itself.
#[test]
fn a_hovered_text_color_is_painted() {
    let html = "<style>body { margin: 0; font: 10px Test } a:hover { color: #090 } div:hover { color: #00c }
        li:hover { color: #c00 }
        #w:hover, #o:hover { background: #ff0 }</style>
        <div id=d>plain <a id=a href=x>link <b>bold</b></a> <span style='display:contents'>contents</span></div>
        <ul><li id=li>item</li></ul><div style='width:60px'><span id=w>a link that goes over several lines</span></div>
        <p><span id=o>one</span></p>";
    let base = Url::parse("https://ex.test/page.html").unwrap();
    let load = || {
        let mut p = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &Device::DESKTOP);
        let mut fonts = test_fonts();
        p.restyle();
        p.layout(&mut fonts);
        p.paint(&fonts);
        (p, fonts)
    };
    for id in ["d", "a", "li", "w", "o"] {
        let (mut short, mut fonts) = load();
        for target in [Some(id), None] {
            let n = target.map(|t| node(&short, t));
            if short.set_hover(n) == Update::Relayout {
                short.layout(&mut fonts);
            }
            short.paint(&fonts);
            let (mut full, mut full_fonts) = load();
            full.set_hover(target.map(|t| node(&full, t)));
            full.layout(&mut full_fonts);
            full.paint(&full_fonts);
            assert_eq!(picture(&short), picture(&full), "hover {target:?} after {id}");
        }
    }
}

/// A clock that counts, a view counter: only digits change, every width stays, so only the glyphs are exchanged.
#[test]
fn other_digits_of_the_same_width_need_no_layout() {
    let (mut short, mut fonts) = load();
    let (mut full, mut full_fonts) = load();
    let steps = [("time", "0:08", Update::Repaint), ("time", "1:59", Update::Repaint), ("gone", "other words", Update::None),
        ("time", "10:00", Update::Relayout), ("time", "1 :00", Update::Relayout), ("dim", "dom", Update::Relayout)];
    for (id, text, want) in steps {
        let n = node(&short, id);
        short.doc.set_text_content(n, text);
        let update = short.restyle_changes(&mut fonts);
        assert_eq!(update, want, "{id} {text}");
        if update == Update::Relayout {
            short.layout(&mut fonts);
        }
        short.paint(&fonts);
        full.doc.set_text_content(node(&full, id), text);
        full.restyle();
        full.layout(&mut full_fonts);
        full.paint(&full_fonts);
        assert_eq!(picture(&short), picture(&full), "{id} {text}");
    }
    // The text node itself changed, as `firstChild.nodeValue = …` does.
    let n = short.doc.node(node(&short, "time")).first_child.unwrap();
    short.doc.set_text_data(n, "2 :01");
    assert_eq!(short.restyle_changes(&mut fonts), Update::Repaint);
    short.paint(&fonts);
    full.doc.set_text_content(node(&full, "time"), "2 :01");
    full.restyle();
    full.layout(&mut full_fonts);
    full.paint(&full_fonts);
    assert_eq!(picture(&short), picture(&full));
}

/// A script that measures the page has the changes styled and laid out before the frame: the frame then finds nothing
/// new, but has to paint (Speedometer's start page stayed on screen after "Start Test").
#[test]
fn what_a_measurement_took_over_is_still_to_be_painted() {
    let (mut p, mut fonts) = load();
    assert_eq!(p.unpainted(), Update::None);
    let gone = node(&p, "gone");
    p.doc.set_attr(gone, "style", "display:block");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Relayout);
    p.layout(&mut fonts);
    // The frame.
    assert_eq!(p.restyle_changes(&mut fonts), Update::None);
    assert_eq!(p.unpainted(), Update::Relayout);
    p.paint(&fonts);
    assert_eq!(p.unpainted(), Update::None);
    let bar = node(&p, "bar");
    p.doc.set_attr(bar, "style", "transform: scaleX(0.7)");
    assert_eq!(p.restyle_changes(&mut fonts), Update::Repaint);
    assert_eq!(p.restyle_changes(&mut fonts), Update::None);
    assert_eq!(p.unpainted(), Update::Repaint);
}

/// A click restyles the page for what its script changed, then looks which element is under the mouse: that must not
/// make the old boxes count as current.
#[test]
fn hover_does_not_hide_that_a_layout_is_due() {
    let (mut p, mut fonts) = load();
    let gone = node(&p, "gone");
    p.doc.set_attr(gone, "style", "display:block");
    p.restyle();
    let card = node(&p, "card");
    assert_eq!(p.set_hover(Some(card)), Update::Relayout);
    assert_eq!(p.restyle_changes(&mut fonts), Update::Relayout);
}

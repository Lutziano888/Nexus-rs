use nexus_css::Device;
use nexus_engine::*;

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

/// `html` loaded from https://h/ for `device`, laid out and painted with the test fonts.
fn page_on(html: &str, device: &Device) -> Page {
    let base = Url::parse("https://h/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, device);
    let mut fonts = test_fonts();
    page.layout(&mut fonts);
    page.paint(&fonts);
    page
}

fn page(html: &str) -> Page {
    page_on(html, &Device::DESKTOP)
}

fn keys(reqs: &[ImageRequest]) -> Vec<String> {
    reqs.iter().map(|r| r.key.to_string()).collect()
}

fn relayout(page: &mut Page) {
    let mut fonts = test_fonts();
    page.layout(&mut fonts);
    page.paint(&fonts);
}

#[test]
fn requests_resolve_and_filter() {
    let mut p = page(
        r#"<img src=a.png><img src="javascript:x"><img src=file:///c:/x.png>
        <div style="background:url(b.png)">x</div>"#,
    );
    let reqs = p.image_requests(0.0);
    assert_eq!(keys(&reqs), ["https://h/a.png", "https://h/b.png"]);
    assert_eq!(reqs[0].url.as_str(), "https://h/a.png");
    assert_eq!(p.image_stats().requested, 2);
}

#[test]
fn file_images_only_on_file_pages() {
    let base = Url::parse("file:///c:/dir/page.html").unwrap();
    let mut p = Page::load(b"<img src=x.png>", None, Some(&base), &NoLoader, &Device::DESKTOP);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    assert_eq!(keys(&p.image_requests(0.0)), ["file:///c:/dir/x.png"]);
}

#[test]
fn a_file_base_on_a_remote_page_allows_no_file_images() {
    let mut p = page(r#"<base href="file:///c:/dir/"><img src=x.png><img src=https://h/y.png>"#);
    assert_eq!(keys(&p.image_requests(0.0)), ["https://h/y.png"]);
}

#[test]
fn fragments_share_a_key() {
    let mut p = page("<img src=a.png#one><img src=a.png#two>");
    let reqs = p.image_requests(0.0);
    assert_eq!(keys(&reqs), ["https://h/a.png"]);
}

#[test]
fn lazy_images_wait_for_the_viewport() {
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let mut p = page_on(r#"<div style="height:2000px"></div><img loading=lazy src=l.png width=10 height=10>"#, &device);
    assert!(p.image_requests(0.0).is_empty());
    assert_eq!(keys(&p.image_requests(900.0)), ["https://h/l.png"]);
    assert!(p.image_requests(900.0).is_empty());
}

/// Lazy pictures load 1250 px before they come into sight, above and below, as in Chrome; the visible ones come first.
#[test]
fn lazy_images_load_well_before_they_show() {
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let lazy = |name: &str, top: u32| format!("<img loading=lazy src={name}.png style=\"position:absolute;top:{top}px;width:10px;height:10px\">");
    let html = ["a", "b", "c", "d", "e"].iter().zip([2700, 2800, 4300, 5840, 5900]).map(|(n, y)| lazy(n, y)).collect::<String>();
    let mut p = page_on(&html, &device);
    // From 2750 to 5850.
    assert_eq!(keys(&p.image_requests(4000.0)), ["https://h/c.png", "https://h/b.png", "https://h/d.png"]);
    // A tall view looks at least one of its heights ahead.
    assert_eq!(near(100.0, 600.0), (-1150.0, 1950.0));
    assert_eq!(near(0.0, 2000.0), (-2000.0, 4000.0));
}

#[test]
fn visible_images_come_first() {
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let mut p = page_on(r#"<img src=a.png><div style="height:2000px"></div><img src=b.png>"#, &device);
    assert_eq!(keys(&p.image_requests(1500.0)), ["https://h/b.png", "https://h/a.png"]);
}

#[test]
fn hidden_images_are_never_requested() {
    let mut p = page(r#"<div style="display:none"><img src=a.png><p style="background:url(b.png)">x</p></div>"#);
    assert!(p.image_requests(0.0).is_empty());
}

#[test]
fn same_url_twice_is_one_request_with_the_larger_size() {
    let mut p = page(
        r#"<img src=a.png width=100 height=100>
        <div style="width:400px;height:400px;background:url(a.png) 0 0/400px 400px"></div>"#,
    );
    let reqs = p.image_requests(0.0);
    assert_eq!(keys(&reqs), ["https://h/a.png"]);
    assert_eq!(p.image_probed("https://h/a.png", Probe::Ready { width: 800, height: 800 }), Update::Repaint);
    p.paint(&test_fonts());
    let a: std::sync::Arc<str> = "https://h/a.png".into();
    assert_eq!(p.wanted_sizes(1.0), [(a.clone(), 400, 400)]);
    assert_eq!(p.wanted_sizes(2.0), [(a.clone(), 800, 800)]);
    assert_eq!(p.wanted_sizes(3.0), [(a, 800, 800)]);
}

#[test]
fn wanted_sizes_clamp_each_side_to_the_image() {
    let mut p = page(r#"<img src=a.png style="width:400px;height:100px;object-fit:fill">"#);
    p.image_requests(0.0);
    p.image_probed("https://h/a.png", Probe::Ready { width: 200, height: 100 });
    p.paint(&test_fonts());
    assert_eq!(p.wanted_sizes(1.0), [("https://h/a.png".into(), 200, 100)]);
}

#[test]
fn wanted_sizes_in_a_range_only_for_images_painted_there() {
    let mut p = page(
        r#"<img src=a.png width=100 height=100 style="display:block">
        <div style="height:2000px"></div>
        <div style="width:50px;height:50px;background:url(b.png)"></div>"#,
    );
    p.image_requests(0.0);
    p.image_requests(1800.0);
    for key in ["https://h/a.png", "https://h/b.png"] {
        p.image_probed(key, Probe::Ready { width: 400, height: 400 });
    }
    p.paint(&test_fonts());
    let (a, b): (std::sync::Arc<str>, std::sync::Arc<str>) = ("https://h/a.png".into(), "https://h/b.png".into());
    assert_eq!(p.wanted_sizes(1.0), [(a.clone(), 100, 100), (b.clone(), 400, 400)]);
    assert_eq!(p.wanted_sizes_in(1.0, 0.0, 1200.0), [(a.clone(), 100, 100)]);
    assert_eq!(p.wanted_sizes_in(1.0, 1500.0, 2700.0), [(b.clone(), 400, 400)]);
    // The range is half open: a box ending at `top` or starting at `bottom` is outside.
    let a_bottom = 8.0 + 100.0;
    assert!(p.wanted_sizes_in(1.0, a_bottom, 1000.0).is_empty());
    assert_eq!(p.wanted_sizes_in(1.0, a_bottom - 1.0, 1000.0), [(a, 100, 100)]);
    assert!(p.wanted_sizes_in(1.0, 2200.0, 3000.0).is_empty());
    // A range that is not finite counts as unbounded on that side.
    assert_eq!(p.wanted_sizes_in(1.0, f32::NAN, f32::NAN).len(), 2);
}

#[test]
fn wanted_sizes_only_for_ready_images() {
    let mut p = page(r#"<div style="width:40px;height:40px;background:url(a.png)"></div>"#);
    p.image_requests(0.0);
    assert!(p.wanted_sizes(1.0).is_empty());
}

#[test]
fn probe_updates() {
    let mut p = page(r#"<img src=a.png><img src=b.png width=5 height=5><div style="background:url(c.png)">x</div>"#);
    assert_eq!(p.image_requests(0.0).len(), 3);
    assert_eq!(p.image_probed("https://h/a.png", Probe::Ready { width: 30, height: 20 }), Update::Relayout);
    relayout(&mut p);
    let img = p.doc.find_first("img").unwrap();
    let tree = p.boxes.as_ref().unwrap();
    let content = tree.get(tree.box_of(img).unwrap()).geo.content_box();
    assert_eq!((content.width, content.height), (30.0, 20.0));
    assert_eq!(p.image_probed("https://h/b.png", Probe::Ready { width: 50, height: 50 }), Update::Repaint);
    assert_eq!(p.image_probed("https://h/c.png", Probe::Ready { width: 8, height: 8 }), Update::Repaint);
    p.paint(&test_fonts());
    // The fixed-size `<img>` paints its image without a new layout.
    let painted = p.display.as_ref().unwrap().items.iter().any(|i| {
        matches!(i, nexus_paint::Item::Image { key, tile, .. } if &**key == "https://h/b.png" && tile.width == 5.0)
    });
    assert!(painted);
    let sizes = p.wanted_sizes(1.0);
    assert!(sizes.iter().any(|(k, _, _)| &**k == "https://h/c.png"));
    assert_eq!(p.image_stats(), ImageStats { requested: 3, ready: 3, broken: 0, skipped: 0 });
}

#[test]
fn broken_images_with_alt_relayout() {
    let mut p = page(r#"<img src=a.png alt="hello"><img src=b.png>"#);
    p.image_requests(0.0);
    assert_eq!(p.image_probed("https://h/a.png", Probe::Broken), Update::Relayout);
    assert_eq!(p.image_probed("https://h/b.png", Probe::Broken), Update::None);
    assert_eq!(p.image_probed("https://h/unknown.png", Probe::Ready { width: 1, height: 1 }), Update::None);
    assert_eq!(p.image_stats().broken, 2);
}

#[test]
fn a_page_has_a_limit_of_urls_that_long_scrolling_does_not_reach() {
    let n = MAX_IMAGES + 88;
    let html: String = (0..n).map(|i| format!("<img src=i{i}.png>")).collect();
    let mut p = page(&html);
    assert_eq!(p.image_requests(0.0).len(), MAX_IMAGES);
    const { assert!(MAX_IMAGES >= 10_000) };
    assert!(p.image_requests(0.0).is_empty());
    let stats = p.image_stats();
    assert_eq!((stats.requested, stats.skipped), (MAX_IMAGES as u32, 88));
}

#[test]
fn srcset_follows_the_scale() {
    let mut p = page(r#"<img srcset="a.png 1x, b.png 2x">"#);
    assert_eq!(keys(&p.image_requests(0.0)), ["https://h/a.png"]);
    let mut fonts = test_fonts();
    assert!(p.resize(&Device { scale: 2.0, ..Device::DESKTOP }, &mut fonts));
    assert_eq!(keys(&p.image_requests(0.0)), ["https://h/b.png"]);
}

#[test]
fn update_max_is_the_stronger() {
    use Update::*;
    for (a, b, want) in [(None, None, None), (None, Repaint, Repaint), (Repaint, None, Repaint),
        (Repaint, Relayout, Relayout), (Relayout, None, Relayout), (Relayout, Repaint, Relayout)]
    {
        assert_eq!(a.max(b), want, "{a:?} {b:?}");
    }
}

/// Profile pictures and thumbnails fill a box of a fixed size (`height: 100%`): they show without a new layout, and the
/// page looks as after one. Where the box follows the picture it is laid out.
#[test]
fn a_picture_that_fills_a_box_of_fixed_size_needs_no_layout() {
    let fill = "style='display:block;width:100%;height:100%'";
    for (html, want) in [
        (format!("<div style='width:36px;height:36px'><img src=a.png {fill}></div>"), Update::Repaint),
        (format!("<div style='display:inline-flex'><div style='width:36px;height:36px'><img src=a.png {fill}></div></div>"), Update::Repaint),
        (format!("<div style='position:relative;width:90px;padding-top:50px'><div style='position:absolute;top:0;width:100%;height:100%'><img src=a.png {fill}></div></div>"), Update::Repaint),
        (format!("<div style='width:36px;height:36px'><div style='width:100%;height:100%'><img src=a.png {fill}></div></div>"), Update::Repaint),
        (format!("<div style='width:36px'><img src=a.png {fill}></div>"), Update::Relayout),
        (format!("<div style='display:inline-block;height:36px'><img src=a.png {fill}></div>"), Update::Relayout),
        (format!("<div style='width:36px;height:36px'><span><img src=a.png {fill}></span></div>"), Update::Relayout),
        ("<div style='width:36px;height:36px'><img src=a.png></div>".to_string(), Update::Relayout),
    ] {
        let mut p = page(&html);
        p.image_requests(0.0);
        assert_eq!(p.image_probed("https://h/a.png", Probe::Ready { width: 88, height: 44 }), want, "{html}");
        if want == Update::Relayout {
            continue;
        }
        let look = |p: &mut Page| {
            p.paint(&test_fonts());
            let mut rects = p.node_rects();
            rects.sort_by_key(|r| r.0);
            format!("{:?} {:?}", p.display.as_ref().unwrap().items, rects)
        };
        let short = look(&mut p);
        assert!(short.contains("a.png"), "{html}");
        relayout(&mut p);
        assert_eq!(short, look(&mut p), "{html}");
    }
}

/// Every `<img>` hears once that its picture is there, also one that gets a picture the page has already: YouTube keeps
/// an emoji hidden until its `load`, and the second comment with the same one never showed it.
#[test]
fn an_image_that_gets_a_known_picture_is_told_too() {
    let mut p = page("<img id=a src=a.png width=9 height=9><img id=b width=9 height=9><svg width=9 height=9></svg>");
    let node = |p: &Page, id: &str| p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some(id)).unwrap();
    let (a, b) = (node(&p, "a"), node(&p, "b"));
    p.image_requests(0.0);
    assert!(p.take_loaded_images().is_empty());
    p.image_probed("https://h/a.png", Probe::Ready { width: 30, height: 20 });
    assert_eq!(p.take_loaded_images(), [(a, true)]);
    assert!(p.take_loaded_images().is_empty());
    let mut fonts = test_fonts();
    p.doc.set_attr(b, "src", "a.png");
    p.restyle_changes(&mut fonts);
    assert_eq!(p.take_loaded_images(), [(b, true)]);
    p.doc.set_attr(b, "class", "loaded");
    p.restyle_changes(&mut fonts);
    assert!(p.take_loaded_images().is_empty());
    // Taken away and set again it loads again; one that fails later says so.
    p.doc.remove_attr(b, "src");
    p.restyle_changes(&mut fonts);
    assert!(p.take_loaded_images().is_empty());
    p.doc.set_attr(b, "src", "a.png");
    p.restyle_changes(&mut fonts);
    assert_eq!(p.take_loaded_images(), [(b, true)]);
    p.image_probed("https://h/a.png", Probe::Broken);
    assert_eq!(p.take_loaded_images(), [(a, false), (b, false)]);
}

/// The boxes of `p` that show a picture: left edge, width and height.
fn shown(p: &Page) -> Vec<(f32, f32, f32)> {
    let boxes = &p.boxes.as_ref().unwrap().boxes;
    boxes
        .iter()
        .filter(|b| matches!(&b.kind, nexus_layout::BoxKind::Replaced { image: Some(_), .. }))
        .map(|b| (b.geo.border_box().x, b.geo.content_box().width, b.geo.content_box().height))
        .collect()
}

/// `content: url(…)` puts a picture into a pseudo-element in its natural size (Bing's logo), as Edge does.
#[test]
fn a_pseudo_element_shows_the_picture_of_its_content() {
    for (css, x) in [
        ("#a::after { content: url(l.png) }", 0.0),
        ("#a::before { content: 'AB' url(l.png) 'C' }", 20.0),
        ("#a::after { content: url(l.png); position: absolute; left: 7px; width: 100px; height: 50px }", 7.0),
        ("#a::after { content: url(l.png) / 'a logo' }", 0.0),
    ] {
        let mut p = page(&format!("<style>body {{ margin: 0; font: 10px Test }} {css}</style><span id=a></span>"));
        assert_eq!(keys(&p.image_requests(0.0)), ["https://h/l.png"], "{css}");
        assert_eq!(shown(&p), [], "{css}: not there yet");
        assert_eq!(p.image_probed("https://h/l.png", Probe::Ready { width: 30, height: 12 }), Update::Relayout, "{css}");
        relayout(&mut p);
        assert_eq!(shown(&p), [(x, 30.0, 12.0)], "{css}");
        let wanted = p.wanted_sizes(1.0);
        assert_eq!(wanted.iter().map(|w| (&*w.0, w.1, w.2)).collect::<Vec<_>>(), [("https://h/l.png", 30, 12)], "{css}: painted");
    }
}

#[test]
fn the_address_of_a_content_picture_is_relative_to_its_sheet() {
    let mut loader = MapLoader(std::collections::HashMap::new());
    loader.0.insert("https://h/css/a.css".to_owned(), b"#a::after { content: url(l.png) }".to_vec());
    let base = Url::parse("https://h/").unwrap();
    let mut p = Page::load(b"<link rel=stylesheet href=css/a.css><span id=a></span>", None, Some(&base), &loader, &Device::DESKTOP);
    relayout(&mut p);
    assert_eq!(keys(&p.image_requests(0.0)), ["https://h/css/l.png"]);
}

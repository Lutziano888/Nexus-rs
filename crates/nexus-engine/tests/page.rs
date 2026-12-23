use std::collections::HashMap;

use nexus_css::{Device, Rgba, SizeC, LP};
use nexus_engine::*;
use nexus_paint::Item;

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };

fn load(html: &str, files: &[(&str, &str)]) -> Page {
    let map: HashMap<String, Vec<u8>> = files.iter().map(|(u, c)| (u.to_string(), c.as_bytes().to_vec())).collect();
    let base = Url::parse("https://ex.test/dir/page.html").unwrap();
    let mut p = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(map), &Device::DESKTOP);
    p.run_scripts();
    p
}

fn node(p: &Page, id: &str) -> NodeId {
    let d = &p.doc;
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn color(p: &Page, id: &str) -> Rgba {
    p.styles.get(node(p, id)).expect("styled").inherited.color
}

#[test]
fn script_sets_value_and_checked_that_layout_shows() {
    let mut p = load(
        "<input id=t><input type=checkbox id=c>\
         <script>document.getElementById('t').value='neu';document.getElementById('c').checked=true</script>",
        &[],
    );
    // The value and the checked state go into the DOM, so a restyle, layout and paint show them.
    assert_eq!(p.doc.attr(node(&p, "t"), "value"), Some("neu"));
    assert!(p.doc.attr(node(&p, "c"), "checked").is_some());
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let tree = p.boxes.as_ref().expect("laid out");
    let t = node(&p, "t");
    let texts: Vec<String> = (0..tree.lines(t).len()).map(|i| tree.line_text(t, i)).collect();
    assert_eq!(texts, ["neu"], "the field shows the script's value");
}

#[test]
fn password_shows_bullets_and_dark_scheme_darkens_the_field() {
    let mut p = load(
        "<input id=p type=password value=abc><input id=d style=\"color-scheme:dark\" value=x>",
        &[],
    );
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let tree = p.boxes.as_ref().expect("laid out");
    let pn = node(&p, "p");
    let texts: Vec<String> = (0..tree.lines(pn).len()).map(|i| tree.line_text(pn, i)).collect();
    assert_eq!(texts, ["\u{2022}\u{2022}\u{2022}"], "a password shows bullets, never its value");
    // The dark field as Edge computes it: background #3b3b3b, border #858585, white text.
    let d = p.styles.get(node(&p, "d")).expect("styled");
    assert_eq!(d.reset.background_color, Rgba { r: 0x3b, g: 0x3b, b: 0x3b, a: 255 });
    assert_eq!(d.reset.border_color[0].resolve(Rgba::BLACK), Rgba { r: 0x85, g: 0x85, b: 0x85, a: 255 });
    assert_eq!(d.inherited.color, Rgba { r: 255, g: 255, b: 255, a: 255 });
}

#[test]
fn caret_is_painted_in_the_focused_field_and_takes_caret_color() {
    let mut p = load("<input id=t value=abcd><input id=r style='caret-color:red' value=x>", &[]);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let t = node(&p, "t");
    p.set_focus(Some(t));
    p.caret = Some(Caret { node: t, anchor: 2, head: 2 });
    p.layout(&mut fonts);
    p.paint(&fonts);
    let list = p.display.as_ref().expect("painted");
    let caret = |list: &nexus_paint::DisplayList| {
        list.items.iter().find_map(|i| match i {
            Item::Rect { rect, color, .. } if rect.width == 1.0 && rect.height > 5.0 => Some((*rect, *color)),
            _ => None,
        })
    };
    let (rect, color) = caret(list).expect("a caret");
    let field = p.boxes.as_ref().expect("laid out").node_rects().find(|(n, _)| *n == t).expect("field box").1;
    assert!(rect.x > field.x && rect.x < field.x + field.width, "{rect:?} in {field:?}");
    assert_eq!(color, Rgba::BLACK, "the caret is the text color without caret-color");
    // A caret-color of the page colors the caret.
    let r = node(&p, "r");
    p.set_focus(Some(r));
    p.caret = Some(Caret { node: r, anchor: 1, head: 1 });
    p.layout(&mut fonts);
    p.paint(&fonts);
    assert_eq!(caret(p.display.as_ref().expect("painted")).expect("a caret").1, RED);
}

#[test]
fn the_selection_is_painted_under_the_field_text() {
    let mut p = load("<style>#y::selection{background:#ff0}</style><input id=t value=abcd><input id=y value=abcd>", &[]);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let t = node(&p, "t");
    p.set_focus(Some(t));
    p.caret = Some(Caret { node: t, anchor: 1, head: 3 });
    p.layout(&mut fonts);
    p.paint(&fonts);
    let list = p.display.as_ref().expect("painted");
    let default = Rgba { r: 0xb4, g: 0xd5, b: 0xfe, a: 255 };
    let rect = list
        .items
        .iter()
        .find_map(|i| match i {
            Item::Rect { rect, color, .. } if *color == default => Some(*rect),
            _ => None,
        })
        .expect("selection");
    let field = p.boxes.as_ref().expect("laid out").node_rects().find(|(n, _)| *n == t).expect("field").1;
    assert!(rect.x > field.x && rect.x + rect.width < field.x + field.width, "{rect:?} in {field:?}");
    assert!(rect.height > 5.0);
    // A page's own ::selection background wins.
    let y = node(&p, "y");
    p.set_focus(Some(y));
    p.caret = Some(Caret { node: y, anchor: 0, head: 2 });
    p.layout(&mut fonts);
    p.paint(&fonts);
    let yellow = Rgba { r: 255, g: 255, b: 0, a: 255 };
    assert!(p.display.as_ref().expect("painted").items.iter().any(|i| matches!(i, Item::Rect { color, .. } if *color == yellow)));
}

#[test]
fn an_open_select_list_has_a_row_for_every_option() {
    let mut p = load("<select id=s><option>Erste</option><option selected>Gewaehlt</option><option>Dritte</option></select>", &[]);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    let s = node(&p, "s");
    p.set_open_select(Some(s));
    p.layout(&mut fonts);
    p.paint(&fonts);
    let open = p.open_select().expect("open list");
    assert_eq!(open.options.len(), 3);
    // The selected row is blue, the list is a closed box under the select.
    let list = p.display.as_ref().expect("painted");
    let accent = Rgba { r: 0, g: 117, b: 255, a: 255 };
    assert!(list.items.iter().any(|i| matches!(i, Item::Rect { color, .. } if *color == accent)), "highlight");
    assert!(open.rect.y >= open.options[0].1.y - 2.0);
    assert!(open.rect.height > 2.5 * open.options[0].1.height);
    // Closing takes the list off the page.
    p.set_open_select(None);
    p.layout(&mut fonts);
    p.paint(&fonts);
    assert!(p.open_select().is_none());
    assert!(!p.display.as_ref().expect("painted").items.iter().any(|i| matches!(i, Item::Rect { color, .. } if *color == accent)));
}

#[test]
fn focus_is_matched_and_restyled() {
    let mut p = load("<style>#a:focus{color:red} #b:focus-visible{color:blue}</style><input id=a><input id=b>", &[]);
    assert_eq!(color(&p, "a"), Rgba::BLACK);
    assert!(p.set_focus(Some(node(&p, "a"))));
    assert_eq!(color(&p, "a"), RED);
    // The same focus again changes nothing.
    assert!(!p.set_focus(Some(node(&p, "a"))));
    // Moving the focus restyles both elements.
    assert!(p.set_focus(Some(node(&p, "b"))));
    assert_eq!(color(&p, "a"), Rgba::BLACK);
    assert_eq!(color(&p, "b"), BLUE);
    assert!(p.set_focus(None));
    assert_eq!(color(&p, "b"), Rgba::BLACK);
}

#[test]
fn inline_style_tag_applies() {
    let p = load("<style>p{color:red}</style><p id=t>", &[]);
    assert_eq!(color(&p, "t"), RED);
    assert_eq!(p.stylesheets.len(), 1);
}

#[test]
fn ua_sheet_applies() {
    let p = load("<p id=t>", &[]);
    let d = &p.doc;
    let t = d.find_first("p").unwrap();
    assert_eq!(p.styles.get(t).unwrap().reset.margin[0], SizeC::Lp(LP::px(16.0)));
}

#[test]
fn print_style_is_ignored() {
    let p = load("<style media=print>p{color:red}</style><p id=t>", &[]);
    assert_eq!(color(&p, "t"), Rgba::BLACK);
}

#[test]
fn non_css_style_type_is_ignored() {
    let p = load("<style type=text/less>p{color:red}</style><p id=t>", &[]);
    assert_eq!(color(&p, "t"), Rgba::BLACK);
}

#[test]
fn linked_stylesheet_resolved_relative() {
    let p = load(r#"<link rel=stylesheet href="../s.css"><p id=t>"#, &[("https://ex.test/s.css", "p{color:red}")]);
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn link_rel_is_a_case_insensitive_token_list() {
    let p = load(r#"<link rel="preload StyleSheet" href="s.css"><p id=t>"#, &[("https://ex.test/dir/s.css", "p{color:red}")]);
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn alternate_stylesheet_is_ignored() {
    let p = load(
        r#"<link rel="alternate stylesheet" href="s.css"><p id=t>"#,
        &[("https://ex.test/dir/s.css", "p{color:red}")],
    );
    assert_eq!(color(&p, "t"), Rgba::BLACK);
}

#[test]
fn link_media_is_evaluated() {
    let p = load(r#"<link rel=stylesheet media=print href="s.css"><p id=t>"#, &[("https://ex.test/dir/s.css", "p{color:red}")]);
    assert_eq!(color(&p, "t"), Rgba::BLACK);
}

#[test]
fn import_is_loaded_before_importer() {
    let p = load(
        r#"<link rel=stylesheet href="css/a.css"><p id=t>"#,
        &[("https://ex.test/dir/css/a.css", "@import 'b.css'; p{color:red}"), ("https://ex.test/dir/css/b.css", "p{color:blue}")],
    );
    assert_eq!(color(&p, "t"), RED);
    assert_eq!(p.stylesheets.len(), 2);
}

#[test]
fn import_cycle_terminates() {
    let p = load(r#"<link rel=stylesheet href="a.css"><p id=t>"#, &[("https://ex.test/dir/a.css", "@import 'a.css'; p{color:red}")]);
    assert_eq!(color(&p, "t"), RED);
    assert!(p.stylesheets.len() <= 5, "{}", p.stylesheets.len());
}

#[test]
fn missing_resource_is_skipped() {
    let p = load("<link rel=stylesheet href=nope.css><style>p{color:red}</style><p id=t>", &[]);
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn link_order_with_style_tags() {
    let p = load(
        r#"<style>p{color:red}</style><link rel=stylesheet href="b.css"><p id=t>"#,
        &[("https://ex.test/dir/b.css", "p{color:blue}")],
    );
    assert_eq!(color(&p, "t"), BLUE);
}

#[test]
fn base_href_is_respected() {
    let p = load(
        r#"<base href="https://cdn.test/x/"><link rel=stylesheet href="s.css"><p id=t>"#,
        &[("https://cdn.test/x/s.css", "p{color:red}")],
    );
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn css_with_bom_and_bad_utf8_still_parses() {
    let mut css = b"\xEF\xBB\xBFp{color:red} /* \xFF */".to_vec();
    css.extend_from_slice(b" i{color:blue}");
    let mut map = HashMap::new();
    map.insert("https://ex.test/dir/s.css".to_string(), css);
    let base = Url::parse("https://ex.test/dir/page.html").unwrap();
    let p = Page::load(b"<link rel=stylesheet href=s.css><p id=t>", None, Some(&base), &MapLoader(map), &Device::DESKTOP);
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn timings_are_recorded() {
    let p = load("<style>p{color:red}</style><p id=t>", &[]);
    assert!(p.timings.parse_ms >= 0.0 && p.timings.css_ms >= 0.0 && p.timings.style_ms >= 0.0);
}

#[test]
fn corpus_loader_reads_manifest() {
    let dir = std::env::temp_dir().join(format!("nexus-engine-corpus-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("css")).unwrap();
    std::fs::write(dir.join("url.txt"), "https://ex.test/\n").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://ex.test/a.css\tcss/00.css\nhttps://ex.test/evil.css\t../x.css\n").unwrap();
    std::fs::write(dir.join("css/00.css"), "p{color:red}").unwrap();
    let (loader, base) = CorpusLoader::open(&dir).expect("manifest");
    assert_eq!(base.as_str(), "https://ex.test/");
    assert_eq!(loader.load(&Url::parse("https://ex.test/a.css").unwrap()).as_deref(), Some(&b"p{color:red}"[..]));
    assert_eq!(loader.load(&Url::parse("https://ex.test/b.css").unwrap()), None);
    // Manifest paths may not leave the corpus directory.
    assert_eq!(loader.load(&Url::parse("https://ex.test/evil.css").unwrap()), None);
    assert!(CorpusLoader::open(&dir.join("css")).is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_loader_loads_nothing() {
    assert_eq!(NoLoader.load(&Url::parse("https://ex.test/a.css").unwrap()), None);
}

#[test]
fn import_fanout_is_bounded() {
    // 10 imports per sheet, 4 levels deep: 11 111 sheets without a limit.
    let fan = |next: &str| format!("{}p{{color:red}}", format!("@import '{next}';").repeat(10));
    let (a, b, c, d) = (fan("b.css"), fan("c.css"), fan("d.css"), fan("e.css"));
    let p = load(
        r#"<link rel=stylesheet href="a.css"><p id=t>"#,
        &[
            ("https://ex.test/dir/a.css", &a),
            ("https://ex.test/dir/b.css", &b),
            ("https://ex.test/dir/c.css", &c),
            ("https://ex.test/dir/d.css", &d),
            ("https://ex.test/dir/e.css", "p{color:blue}"),
        ],
    );
    assert!(p.stylesheets.len() <= 256, "{} sheets", p.stylesheets.len());
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn import_cycle_skips_sheets_already_on_the_chain() {
    let p = load(
        r#"<link rel=stylesheet href="a.css"><p id=t>"#,
        &[("https://ex.test/dir/a.css", "@import 'b.css'; p{color:red}"), ("https://ex.test/dir/b.css", "@import 'a.css'; p{color:blue}")],
    );
    assert_eq!(p.stylesheets.len(), 2);
    assert_eq!(color(&p, "t"), RED);
}

#[test]
fn layout_produces_boxes() {
    let mut page = Page::load(b"<p id=a>hello</p>", None, None, &NoLoader, &Device::DESKTOP);
    assert_eq!(page.viewport, (1280.0, 800.0));
    assert!(page.boxes.is_none());
    page.layout(&mut nexus_text::Fonts::from_static(&[nexus_text::testfont::test()], "Test"));
    let d = &page.doc;
    let a = d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some("a")).expect("element with id");
    let boxes = page.boxes.as_ref().expect("laid out");
    assert_eq!(boxes.element_rects()[&a], nexus_layout::Rect { x: 8.0, y: 16.0, width: 1264.0, height: 16.0 });
    assert_eq!(boxes.line_count(), 1);
    assert!(page.timings.box_ms >= 0.0 && page.timings.layout_ms >= 0.0);
}

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("nexus-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn open_file_reads_corpus_dirs() {
    let dir = temp_dir("open");
    std::fs::create_dir_all(dir.join("css")).unwrap();
    std::fs::write(dir.join("index.html"), "<link rel=stylesheet href=\"https://x.test/a.css\"><p id=a>hi").unwrap();
    std::fs::write(dir.join("url.txt"), "https://x.test/").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://x.test/a.css\tcss/00.css").unwrap();
    std::fs::write(dir.join("css").join("00.css"), "#a{color:red}").unwrap();
    let opened = open_file(&dir.join("index.html"), &Device::DESKTOP).unwrap();
    assert_eq!(opened.page.stylesheets.len(), 1);
    assert_eq!(opened.encoding, "UTF-8");
    assert_eq!(color(&opened.page, "a"), RED);

    std::fs::write(dir.join("bin.dat"), [b'a', 0, 0, 1, 2]).unwrap();
    let err = open_file(&dir.join("bin.dat"), &Device::DESKTOP).err().expect("binary file is rejected");
    assert!(err.contains("not an HTML"), "{err}");
    assert!(open_file(&dir.join("missing.html"), &Device::DESKTOP).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn paint_builds_display_list() {
    let mut fonts = test_fonts();
    let mut page = Page::load(b"<div style=\"background:#f00;height:10px\">x</div>", None, None, &NoLoader, &Device::DESKTOP);
    assert!(page.display.is_none());
    page.layout(&mut fonts);
    page.paint(&fonts);
    let list = page.display.as_ref().expect("painted");
    let dump = list.dump(&fonts);
    assert!(dump.contains("#ff0000ff"), "{dump}");
    assert!(dump.lines().any(|l| l.starts_with("text")), "{dump}");
    assert!(page.timings.paint_ms >= 0.0);
}

#[test]
fn scrolling_never_relayouts() {
    let mut fonts = test_fonts();
    let mut page = Page::load(b"<div style=\"height:5000px\">x</div>", None, None, &NoLoader, &Device::DESKTOP);
    page.layout(&mut fonts);
    page.paint(&fonts);
    assert_eq!(page.layout_count, 1);
    let mut frame = nexus_paint::Frame::new(200, 100, 1.0).expect("frame");
    let mut glyphs = nexus_text::GlyphCache::new(nexus_text::DEFAULT_GLYPH_BUDGET);
    let list = page.display.as_ref().unwrap();
    for i in 0..20 {
        frame.render(list, i as f32 * 100.0, &fonts, &mut glyphs);
    }
    assert_eq!(page.layout_count, 1);
}

#[test]
fn resize_relayouts_on_width_change_only() {
    let mut fonts = test_fonts();
    let html = "<style>@media (max-width: 500px){#a{width:10px}}</style><div id=a style=\"height:5px\"></div>";
    let mut page = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    page.layout(&mut fonts);
    assert_eq!(page.layout_count, 1);
    assert!(!page.resize(&Device { width: 1280.0, height: 600.0, scale: 1.0, dark: false }, &mut fonts));
    assert_eq!(page.layout_count, 1);
    assert_eq!(page.viewport, (1280.0, 600.0));
    assert_eq!(page.device.height, 600.0);
    assert!(page.resize(&Device { width: 400.0, height: 600.0, scale: 1.0, dark: false }, &mut fonts));
    assert_eq!(page.layout_count, 2);
    assert!(page.display.is_some());
    let d = &page.doc;
    let a = d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(page.boxes.as_ref().unwrap().element_rects()[&a].width, 10.0);
}

#[test]
fn content_height_of_page() {
    let mut fonts = test_fonts();
    let mut page = Page::load(b"<div style=\"height:3000px\"></div>", None, None, &NoLoader, &Device::DESKTOP);
    assert_eq!(page.content_height(), 0.0);
    page.layout(&mut fonts);
    page.paint(&fonts);
    assert_eq!(page.content_height(), 3016.0);
}

#[test]
fn scroll_clamps_and_steps() {
    let mut s = Scroll::new();
    s.set_extent(3000.0, 800.0);
    assert!(s.by(100.0));
    assert_eq!(s.y(), 100.0);
    assert!(s.by(-500.0));
    assert_eq!(s.y(), 0.0);
    assert!(!s.by(-500.0));
    assert!(s.to(1e9));
    assert_eq!(s.y(), 2200.0);
    assert!(!s.by(f32::NAN));
    assert!(!s.to(f32::INFINITY));
    assert_eq!(s.y(), 2200.0);
    assert_eq!(s.page(), 700.0);
    s.set_extent(500.0, 800.0);
    assert_eq!(s.y(), 0.0);
    s.set_extent(f32::NAN, 800.0);
    assert_eq!(s.y(), 0.0);
    s.set_extent(3000.0, 10.0);
    assert_eq!(s.page(), Scroll::LINE);
}

#[test]
fn layout_drops_the_stale_display_list() {
    let mut fonts = test_fonts();
    let mut page = Page::load(b"<div style=\"height:50px\">x</div>", None, None, &NoLoader, &Device::DESKTOP);
    page.layout(&mut fonts);
    page.paint(&fonts);
    assert!(page.display.is_some());
    page.layout(&mut fonts);
    assert!(page.display.is_none(), "the old display list no longer matches the boxes");
    assert_eq!(page.content_height(), 0.0);
    page.paint(&fonts);
    assert!(page.display.is_some());
}

#[derive(Debug, PartialEq)]
enum Call {
    Prefetch(Vec<String>),
    Load(String),
}

/// Records every call; serves the given files.
struct Recorder {
    files: HashMap<String, Vec<u8>>,
    calls: std::sync::Mutex<Vec<Call>>,
}

impl ResourceLoader for Recorder {
    fn load(&self, url: &Url) -> Option<Vec<u8>> {
        self.calls.lock().unwrap().push(Call::Load(url.to_string()));
        self.files.get(url.as_str()).cloned()
    }

    fn prefetch(&self, urls: &[Url]) {
        self.calls.lock().unwrap().push(Call::Prefetch(urls.iter().map(|u| u.to_string()).collect()));
    }
}

fn record(html: &str, files: &[(&str, &str)]) -> (Page, Vec<Call>) {
    let files = files.iter().map(|(u, c)| (u.to_string(), c.as_bytes().to_vec())).collect();
    let rec = Recorder { files, calls: Default::default() };
    let base = Url::parse("https://x.test/").unwrap();
    let page = Page::load(html.as_bytes(), None, Some(&base), &rec, &Device::DESKTOP);
    (page, rec.calls.into_inner().unwrap())
}

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn stylesheets_are_prefetched_first() {
    let html = r#"<link rel=stylesheet href=a.css><link rel=stylesheet media=print href=p.css>
        <style>@import "i.css";</style><link rel=stylesheet href=b.css><link rel=stylesheet href=a.css>"#;
    let (_, calls) = record(html, &[]);
    assert_eq!(calls[0], Call::Prefetch(urls(&["https://x.test/a.css", "https://x.test/b.css"])));
    assert!(!format!("{calls:?}").contains("p.css"));
    assert!(calls.contains(&Call::Prefetch(urls(&["https://x.test/i.css"]))));
}

#[test]
fn imports_are_prefetched_per_sheet() {
    let html = "<link rel=stylesheet href=a.css>";
    let files = [
        ("https://x.test/a.css", "@import 'c.css'; @import 'd.css'; p{color:red}"),
        ("https://x.test/c.css", "p{color:blue}"),
        ("https://x.test/d.css", "b{} u{}"),
    ];
    let (page, calls) = record(html, &files);
    let at = |c: &Call| calls.iter().position(|x| x == c).unwrap();
    let pre = at(&Call::Prefetch(urls(&["https://x.test/c.css", "https://x.test/d.css"])));
    assert!(pre < at(&Call::Load("https://x.test/c.css".into())));
    assert!(at(&Call::Load("https://x.test/a.css".into())) < pre);
    // Cascade order stays imports first: c, d, a. The sheets differ in rule count: c has 1 rule,
    // d has 2, a has 3 (two @imports and one style rule).
    let sizes: Vec<usize> = page.stylesheets.iter().map(|s| s.rules.len()).collect();
    assert_eq!(sizes, [1, 2, 3]);
}

#[test]
fn page_is_send() {
    fn send<T: Send>() {}
    send::<nexus_engine::Page>();
}

/// The engine's sheet budget (`MAX_SHEETS` in lib.rs, private): stylesheets fetched or started per page.
const BUDGET: usize = 256;

/// Distinct URLs announced by `prefetch` and the number of `load` calls.
fn fetch_counts(calls: &[Call]) -> (usize, usize) {
    let mut announced = std::collections::HashSet::new();
    let mut loads = 0;
    for call in calls {
        match call {
            Call::Prefetch(list) => announced.extend(list.iter().cloned()),
            Call::Load(_) => loads += 1,
        }
    }
    (announced.len(), loads)
}

#[test]
fn many_links_stay_within_the_sheet_budget() {
    let names: Vec<String> = (0..3000).map(|i| format!("https://x.test/s{i}.css")).collect();
    let html: String = names.iter().map(|u| format!("<link rel=stylesheet href={u}>")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|u| (u.as_str(), "p{}")).collect();
    let (page, calls) = record(&html, &files);
    assert_eq!(fetch_counts(&calls), (BUDGET, BUDGET));
    assert_eq!(page.stylesheets.len(), BUDGET);
    // Failing fetches use up the budget too: no fresh fetch after the first BUDGET.
    let (page, calls) = record(&html, &[]);
    assert_eq!(fetch_counts(&calls), (BUDGET, BUDGET));
    assert!(page.stylesheets.is_empty());
    // One URL linked 3000 times: one fetch, at most BUDGET sheets.
    let html = "<link rel=stylesheet href=a.css>".repeat(3000);
    let (page, calls) = record(&html, &[("https://x.test/a.css", "p{}")]);
    assert_eq!(fetch_counts(&calls), (1, BUDGET));
    assert_eq!(page.stylesheets.len(), BUDGET);
}

#[test]
fn many_imports_stay_within_the_sheet_budget() {
    let names: Vec<String> = (0..3000).map(|i| format!("https://x.test/i{i}.css")).collect();
    let css: String = names.iter().map(|u| format!("@import '{u}';")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|u| (u.as_str(), "p{}")).collect();
    files.push(("https://x.test/a.css", &css));
    let html = "<link rel=stylesheet href=a.css>";
    let (page, calls) = record(html, &files);
    // a.css plus BUDGET - 1 imports.
    assert_eq!(fetch_counts(&calls), (BUDGET, BUDGET));
    assert_eq!(page.stylesheets.len(), BUDGET);
    // Imports that fail use up the budget too.
    let (page, calls) = record(html, &[("https://x.test/a.css", &css)]);
    assert_eq!(fetch_counts(&calls), (BUDGET, BUDGET));
    assert_eq!(page.stylesheets.len(), 1);
}

#[test]
fn media_failing_and_cyclic_imports_are_not_prefetched() {
    let html = "<link rel=stylesheet href=a.css>";
    let files = [
        ("https://x.test/a.css", "@import 'p.css' print; @import 'a.css'; @import 'b.css'; p{}"),
        ("https://x.test/b.css", "@import 'a.css'; @import 'b.css'; @import 'q.css' print; b{}"),
        ("https://x.test/p.css", "p{}"),
        ("https://x.test/q.css", "q{}"),
    ];
    let (page, calls) = record(html, &files);
    assert_eq!(
        calls,
        [
            Call::Prefetch(urls(&["https://x.test/a.css"])),
            Call::Load("https://x.test/a.css".into()),
            Call::Prefetch(urls(&["https://x.test/b.css"])),
            Call::Load("https://x.test/b.css".into()),
        ]
    );
    assert_eq!(page.stylesheets.len(), 2);
}

#[test]
fn resize_with_another_scale_restyles() {
    let mut fonts = test_fonts();
    let html = "<style>@media (min-resolution:2dppx){p{color:red}}</style><p id=t>x";
    let mut page = Page::load(html.as_bytes(), None, None, &NoLoader, &Device::DESKTOP);
    page.layout(&mut fonts);
    assert_eq!(color(&page, "t"), Rgba::BLACK);
    assert!(page.resize(&Device { scale: 2.0, ..Device::DESKTOP }, &mut fonts));
    assert_eq!(color(&page, "t"), RED);
}

#[test]
fn stylesheet_urls_resolve_against_the_sheet() {
    let map: HashMap<String, Vec<u8>> =
        [("https://h/css/s.css".to_string(), b"div{background-image:url(../img/a.png)}".to_vec())].into();
    let base = Url::parse("https://h/p/index.html").unwrap();
    let html = b"<link rel=stylesheet href=../css/s.css><div id=a></div><style>span{background-image:url(b.png)}</style><span id=b></span>";
    let p = Page::load(html, None, Some(&base), &MapLoader(map), &Device::DESKTOP);
    let img = |tag: &str| {
        let n = p.doc.find_first(tag).unwrap();
        p.styles.get(n).unwrap().reset.background_image.to_vec()
    };
    assert_eq!(img("div"), vec![Some("https://h/img/a.png".into())]);
    assert_eq!(img("span"), vec![Some("b.png".into())]);
}

#[test]
fn corpus_images_load_from_resources() {
    let dir = std::env::temp_dir().join(format!("nexus-corpus-images-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("img")).unwrap();
    std::fs::write(dir.join("url.txt"), "https://h/").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://h/i/a.png\timg/a.png\n").unwrap();
    std::fs::write(dir.join("index.html"), "<img src=i/a.png>").unwrap();
    let img = image::RgbaImage::from_pixel(7, 5, image::Rgba([10, 200, 30, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(dir.join("img/a.png"), png.into_inner()).unwrap();

    // Opened the way the engine does it: through `load_target`, which hands out the corpus as the image source.
    let mut loaded = load_target(&Target::File(dir.join("index.html")), &Device::DESKTOP, &Client::new()).unwrap();
    let mut fonts = nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    );
    loaded.page.layout(&mut fonts);
    let requests = loaded.page.image_requests(0.0);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url.as_str(), "https://h/i/a.png");

    let (tx, rx) = std::sync::mpsc::channel();
    let service = ImageService::new(Box::new(move |e| { let _ = tx.send(e); }));
    service.start_page(1, loaded.images.clone());
    service.request(1, requests);
    let event = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("an image event within 5 s");
    match event {
        ImageEvent::Probed { generation: 1, probe: Probe::Ready { width: 7, height: 5 }, .. } => {}
        e => panic!("expected Probed Ready 7x5, got {e:?}"),
    }
    drop(service);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scripts_change_the_page_before_it_is_styled() {
    let p = load(
        "<style>.on{color:red}</style><p id=t>x</p><script>document.getElementById('t').className = 'on';</script>\
         <script src=\"a.js\"></script><script type=text/plain>document.getElementById('t').className='no'</script>",
        &[("https://ex.test/dir/a.js", "document.getElementById('t').textContent = 'from file';")],
    );
    assert_eq!(color(&p, "t"), RED);
    let d = &p.doc;
    let n = d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some("t")).unwrap();
    assert_eq!(d.text_content(n), "from file");
}

#[test]
fn a_broken_script_does_not_stop_the_page_and_noscript_is_hidden() {
    let p = load("<script>throw new Error('x')</script><script>nope(</script><p id=t>ok</p><noscript><b id=n>no js</b></noscript>", &[]);
    assert_eq!(color(&p, "t"), Rgba { r: 0, g: 0, b: 0, a: 255 });
    let d = &p.doc;
    let ns = d.find_first("noscript").unwrap();
    assert!(d.attr(ns, "hidden").is_some());
}

#[test]
fn a_click_handler_changes_the_style_after_restyle() {
    let base = Url::parse("https://ex.test/").unwrap();
    let html = "<style>.open{color:red}</style><button id=b>menu</button>\
                <script>document.getElementById('b').addEventListener('click', function () { this.classList.toggle('open'); });\
                console.log(location.hostname, typeof setTimeout)</script>";
    let mut p = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
    let mut js = p.run_scripts().expect("realm");
    assert_eq!(js.console(), ["ex.test function"]);
    assert_ne!(color(&p, "b"), RED);
    let b = p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some("b")).unwrap();
    assert!(js.dispatch(&mut p.doc, Some(b), "click", true, "MouseEvent", &[]));
    assert!(js.take_dirty());
    p.restyle();
    assert_eq!(color(&p, "b"), RED);
}

#[test]
fn a_style_element_added_by_a_script_applies() {
    let p = load(
        "<style>#a{color:blue}</style><p id=a>x</p>\
         <script>var s = document.createElement('style'); s.textContent = '#a{color:red}'; document.head.appendChild(s);</script>",
        &[],
    );
    assert_eq!(color(&p, "a"), RED);
}

#[test]
fn a_style_element_changed_by_a_script_is_read_again() {
    let p = load(
        "<style id=s>#a{color:blue}</style><p id=a>x</p>\
         <script>document.getElementById('s').textContent = '#a{color:red}';</script>",
        &[],
    );
    assert_eq!(color(&p, "a"), RED);
}

/// Google's sign-in page blanks itself in `<noscript><style>body{opacity:0}</style></noscript>`: with scripting on
/// a browser reads that as text.
#[test]
fn styles_and_scripts_inside_noscript_do_not_apply_when_scripting_is_on() {
    let p = load(
        "<head><noscript><meta http-equiv=refresh content='0;url=/no-js'><style>body{opacity:0} #t{color:red}</style></noscript></head>\
         <body><p id=t>ok</p><noscript><script>document.getElementById('t').textContent='ran'</script></noscript>\
         <script>var x = 1;</script></body>",
        &[],
    );
    let d = &p.doc;
    let body = d.find_first("body").unwrap();
    assert_eq!(p.styles.get(body).unwrap().reset.opacity.0, 1.0);
    assert_eq!(color(&p, "t"), Rgba { r: 0, g: 0, b: 0, a: 255 });
    let t = d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some("t")).unwrap();
    assert_eq!(d.text_content(t), "ok");
}

/// The colour in the middle of the picture the inline `<svg>` of `body` (a square filling it) is drawn as.
fn svg_pixel(body: &str) -> [u8; 4] {
    let mut p = load(body, &[]);
    p.layout(&mut test_fonts());
    let requests = p.image_requests(0.0);
    let bytes = data_url(requests.first().expect("a picture").url.as_str()).expect("data url");
    let bitmap = nexus_image::decode(&bytes, 8, 8).expect("svg");
    let middle = (4 * 8 + 4) * 4;
    bitmap.data()[middle..middle + 4].try_into().expect("a pixel")
}

/// YouTube's icons have no colour of their own: a wrapper says `fill: currentcolor`.
#[test]
fn the_css_fill_of_an_inline_svg_colours_its_shapes() {
    let icon = |root: &str, shape: &str| format!("<svg width=8 height=8 {root}><rect width=8 height=8 {shape} /></svg>");
    let dark = |wrap: &str, svg: String| format!("<div style='color:#f1f1f1'><div style='{wrap}'>{svg}</div></div>");
    assert_eq!(svg_pixel(&dark("fill:currentcolor", icon("", ""))), [241, 241, 241, 255]);
    assert_eq!(svg_pixel(&dark("", icon("", ""))), [0, 0, 0, 255], "black without a fill");
    assert_eq!(svg_pixel(&dark("fill:red", icon("", "fill=#0000ff"))), [0, 0, 255, 255], "a shape's own wins");
    assert_eq!(svg_pixel(&dark("fill:red", icon("fill=none", ""))), [0, 0, 0, 0], "so does the svg's own");
    assert_eq!(svg_pixel(&dark("", icon("fill=currentColor", ""))), [241, 241, 241, 255]);
    let ruled = format!("<style>svg {{ fill: #00ff00 }}</style>{}", icon("fill=red", ""));
    assert_eq!(svg_pixel(&ruled), [0, 255, 0, 255], "a style rule beats the attribute");
}

/// Stylesheets and classic scripts of the markup are announced together, before the first of them is read.
#[test]
fn a_page_announces_its_sheets_and_scripts_at_once_before_reading_any() {
    struct Announced(std::sync::Mutex<Vec<String>>);
    impl ResourceLoader for Announced {
        fn load(&self, url: &Url) -> Option<Vec<u8>> {
            self.0.lock().unwrap().push(format!("load {url}"));
            Some(Vec::new())
        }
        fn prefetch_page(&self, sheets: &[Url], scripts: &[Url]) {
            let list = |u: &[Url]| u.iter().map(Url::path).collect::<Vec<_>>().join(" ");
            self.0.lock().unwrap().push(format!("page [{}] [{}]", list(sheets), list(scripts)));
        }
    }
    let html = "<script src=one.js></script><link rel=stylesheet href=a.css>\
        <script type=text/template src=no.js></script><script nomodule src=old.js></script>\
        <script src=web-animations-next.min.js></script><script src=two.js></script>";
    let loader = Announced(Default::default());
    let base = Url::parse("https://x.test/").unwrap();
    Page::load(html.as_bytes(), None, Some(&base), &loader, &Device::DESKTOP);
    let calls = loader.0.into_inner().unwrap();
    assert_eq!(calls.first().map(String::as_str), Some("page [/a.css] [/one.js /two.js]"), "{calls:?}");
}

// The rules of the sheets are kept from one styling to the next: a changed `<style>` and another width get new ones.
#[test]
fn restyling_picks_up_changed_sheets_and_another_width() {
    let mut p = load("<style id=s>#t{color:red}@media(max-width:600px){#t{color:blue}}</style><p id=t>x</p>", &[]);
    p.restyle();
    assert_eq!(color(&p, "t"), RED);
    let s = node(&p, "s");
    p.doc.set_text_content(s, "#t{color:blue}@media(max-width:600px){#t{color:red}}");
    p.restyle();
    assert_eq!(color(&p, "t"), BLUE);
    let mut fonts = test_fonts();
    p.resize(&Device { width: 500.0, ..Device::DESKTOP }, &mut fonts);
    assert_eq!(color(&p, "t"), RED);
    p.restyle();
    assert_eq!(color(&p, "t"), RED);
}

// A restyle after small changes of the document styles what they reach and keeps the rest.
#[test]
fn restyling_after_changes_gives_the_same_as_styling_everything() {
    let css = "#a.on ~ p{color:red} ul.on li{color:blue} ul li:last-child{color:red} div:empty + b{color:blue} i{color:black}";
    let mut p = load(
        &format!("<style>{css}</style><span id=a></span><p id=p1>x</p><p id=p2>y</p><ul id=u><li id=l1>1</li><li id=l2>2</li></ul><div id=e></div><b id=b>z</b><i id=i>i</i>"),
        &[],
    );
    p.restyle();
    assert_ne!(color(&p, "p1"), RED);
    // A class on an element reaches the siblings after it.
    let a = node(&p, "a");
    p.doc.set_attr(a, "class", "on");
    p.restyle();
    assert_eq!((color(&p, "p1"), color(&p, "p2")), (RED, RED));
    // A class on the list reaches its items; the last one keeps its own rule (it comes later).
    let u = node(&p, "u");
    p.doc.set_attr(u, "class", "on");
    p.restyle();
    assert_eq!((color(&p, "l1"), color(&p, "l2")), (BLUE, RED));
    // An appended item is the last one now.
    let li = p.doc.create_element("li");
    p.doc.append(u, li);
    p.restyle();
    assert_eq!((color(&p, "l2"), p.styles.get(li).unwrap().inherited.color), (BLUE, RED));
    // The empty div gets a child: the rule with `:empty` stops matching.
    assert_eq!(color(&p, "b"), BLUE);
    let e = node(&p, "e");
    let s = p.doc.create_element("span");
    p.doc.append(e, s);
    p.restyle();
    assert_ne!(color(&p, "b"), BLUE);
    p.doc.detach(s);
    p.restyle();
    assert_eq!(color(&p, "b"), BLUE);
    // Taking the class off again.
    p.doc.remove_attr(a, "class");
    p.restyle();
    assert_ne!(color(&p, "p1"), RED);
}

/// GitHub, MDN and others colour the parts of an icon with rules of their own (values as Edge computes them).
#[test]
fn style_rules_reach_the_shapes_inside_an_inline_svg() {
    let icon = |css: &str, inner: &str| svg_pixel(&format!("<style>{css}</style><svg width=8 height=8>{inner}</svg>"));
    let rect = |attrs: &str| format!("<rect width=8 height=8 {attrs} />");
    let green = [0, 255, 0, 255];
    assert_eq!(icon(".p { fill: #00ff00 }", &rect("class=p")), green);
    assert_eq!(icon(".p { fill: #00ff00 }", &rect("class=p fill=red")), green, "a rule beats the attribute");
    assert_eq!(icon("svg, .p { fill: #00ff00 }", &rect("class=p fill=red")), green, "also with the parent's colour");
    assert_eq!(icon("svg { fill: #00ff00 }", &rect("fill=#0000ff")), [0, 0, 255, 255], "without a rule the attribute stays");
    assert_eq!(icon("svg { fill: red } .p { fill: #00ff00 }", &rect("class=p style='fill:#0000ff'")), [0, 0, 255, 255]);
    assert_eq!(icon(".p { fill: none }", &rect("class=p")), [0, 0, 0, 0]);
    assert_eq!(icon(".g { fill: #00ff00 }", &format!("<g class=g>{}</g>", rect(""))), green, "the shapes inherit it");
    assert_eq!(icon(".g { color: #00ff00 }", &format!("<g class=g>{}</g>", rect("fill=currentColor"))), green, "each part has its own text color");
    assert_eq!(icon(".p { display: none }", &rect("class=p")), [0, 0, 0, 0], "a part that is not displayed");
    let gradient = "<linearGradient id=k><stop stop-color='#00ff00'/></linearGradient>";
    assert_eq!(icon("svg { fill: red }", &format!("{gradient}{}", rect("fill='url(#k)'"))), green, "a gradient stays");
}

/// The width of the box of `#a`, whose style is `css`, in fonts whose "0" is 1em wide.
fn width_in_test_font(css: &str) -> f32 {
    let mut p = load(&format!("<style>body {{ font: 20px Test }} #a {{ {css} }}</style><div id=a>x</div>"), &[]);
    p.layout(&mut test_fonts());
    let a = p.doc.descendants(p.doc.root()).find(|&n| p.doc.attr(n, "id") == Some("a")).unwrap();
    p.boxes.as_ref().unwrap().node_rects().find(|(n, _)| *n == a).unwrap().1.width
}

/// `ch` is the advance of "0" and `ex` the x-height, both of the font used (DuckDuckGo's heading is `21ch` wide).
#[test]
fn ch_and_ex_are_measures_of_the_font() {
    assert_eq!(width_in_test_font("width: 21ch"), 420.0);
    assert_eq!(width_in_test_font("width: calc(10ch + 5px)"), 205.0);
    assert_eq!(width_in_test_font("width: 10ex"), 100.0);
    assert_eq!(width_in_test_font("width: 10ch; letter-spacing: 3px"), 200.0, "spacing is no part of it");
    assert_eq!(width_in_test_font("font-size: 2ch; width: 1em"), 40.0, "in font-size the parent's font");
    assert_eq!(width_in_test_font("width: 10ch; transition: width 1s"), 200.0, "learning the measure is no transition");
}

/// Learning what `ch` is computes only the styles again that lacked it, and what inherits from them.
#[test]
fn learning_ch_gives_the_styles_of_a_whole_computation() {
    let pages = [
        "#a { width: 3ch } #a::before { content: 'x'; margin-left: 2ex } p { color: red }",
        "#a { font-size: 2ch } #b { width: 2em } #a::after { content: 'y'; width: 1ch }",
        "#a { --w: 4ch; line-height: 3ch } #b { width: var(--w); font-size: 10px }",
        "html { font-size: 2ch } #b { width: 3rem }",
        "body { counter-reset: n } p { counter-increment: n } p::before { content: counter(n); width: 2ch }",
    ];
    for css in pages {
        let html = format!("<style>body {{ font: 20px Test }} {css}</style><p>1<div id=a>x<div id=b>y<i>z</i></div></div><p>2");
        let mut p = load(&html, &[]);
        let mut fonts = test_fonts();
        p.layout(&mut fonts);
        let ids: Vec<_> = p.doc.descendants(p.doc.root()).collect();
        let styles = |p: &Page| ids.iter().map(|&n| format!("{:?} {:?} {:?}", p.styles.get(n), p.styles.before(n), p.styles.after(n))).collect::<Vec<_>>();
        let learned = styles(&p);
        // Another width and back: everything is computed anew, the measure is known by now.
        let device = p.device;
        for width in [500.0, device.width] {
            p.resize(&Device { width, ..device }, &mut fonts);
        }
        assert_eq!(learned, styles(&p), "{css}");
    }
}

use std::collections::HashMap;

use nexus_css::Device;
use nexus_engine::{MapLoader, Page, Url};
use nexus_text::{testfont, Family, Fonts};

/// A page whose `@font-face` family "Page" comes from `https://x.test/f.ttf`.
fn page_with_font(loader: &MapLoader) -> Page {
    let base = Url::parse("https://x.test/").unwrap();
    let html = "<style>@font-face{font-family:Page;src:url(f.ttf) format('truetype')}\
                p{font-family:Page, serif}</style><p id=p>ABC</p>";
    Page::load(html.as_bytes(), None, Some(&base), loader, &Device::DESKTOP)
}

fn primary_name(page: &mut Page, fonts: &mut Fonts) -> String {
    page.layout(fonts);
    let group = fonts.group(&[Family::Name("Page")], 400, false);
    fonts.face_name(fonts.primary(group)).to_owned()
}

#[test]
fn a_page_font_is_registered_at_layout() {
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.ttf".to_owned(), testfont::fallback().to_vec());
    let mut page = page_with_font(&loader);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut fonts), "Fallback-Regular");
}

#[test]
fn a_missing_font_file_leaves_the_fallback() {
    let loader = MapLoader(HashMap::new());
    let mut page = page_with_font(&loader);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut fonts), "Test-Regular");
}

#[test]
fn a_new_fonts_instance_gets_the_faces_on_its_first_layout() {
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.ttf".to_owned(), testfont::fallback().to_vec());
    let mut page = page_with_font(&loader);
    let mut first = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut first), "Fallback-Regular");
    // The app keeps one Fonts; a fresh one (as in a test) is registered again rather than left empty.
    let mut second = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut second), "Fallback-Regular");
}

#[test]
fn a_woff2_source_is_loaded_and_decoded() {
    let data = std::fs::read("../../corpus/probe/fonts/roboto-subset.woff2").expect("probe font");
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.woff2".to_owned(), data);
    let base = Url::parse("https://x.test/").unwrap();
    let html = "<style>@font-face{font-family:Page;src:url(f.woff2) format('woff2')}</style><p>x</p>";
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &loader, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    page.layout(&mut fonts);
    let group = fonts.group(&[Family::Name("Page")], 400, false);
    assert!(fonts.face_name(fonts.primary(group)).starts_with("Roboto"));
}

#[test]
fn an_unsupported_format_is_not_fetched() {
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.eot".to_owned(), testfont::fallback().to_vec());
    let base = Url::parse("https://x.test/").unwrap();
    let html = "<style>@font-face{font-family:Page;src:url(f.eot) format('embedded-opentype')}</style><p>x</p>";
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &loader, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut fonts), "Test-Regular");
}

/// A page without `@font-face` that asks for the family "Page".
fn plain_page() -> Page {
    let base = Url::parse("https://other.test/").unwrap();
    let html = "<style>p{font-family:Page, serif}</style><p>ABC</p>";
    Page::load(html.as_bytes(), None, Some(&base), &MapLoader(HashMap::new()), &Device::DESKTOP)
}

fn font_loader() -> MapLoader {
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.ttf".to_owned(), testfont::fallback().to_vec());
    loader
}

#[test]
fn the_fonts_of_a_page_do_not_reach_the_next_one() {
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page_with_font(&font_loader()), &mut fonts), "Fallback-Regular");
    assert_eq!(primary_name(&mut plain_page(), &mut fonts), "Test-Regular");
}

#[test]
fn going_back_to_a_page_brings_its_fonts_back() {
    let mut page = page_with_font(&font_loader());
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    assert_eq!(primary_name(&mut page, &mut fonts), "Fallback-Regular");
    assert_eq!(primary_name(&mut plain_page(), &mut fonts), "Test-Regular");
    assert_eq!(primary_name(&mut page, &mut fonts), "Fallback-Regular");
}

#[test]
fn a_font_file_is_loaded_once_however_often_its_page_is_opened() {
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    let open = |fonts: &mut Fonts| {
        page_with_font(&font_loader()).layout(fonts);
        let group = fonts.group(&[Family::Name("Page")], 400, false);
        fonts.primary(group)
    };
    let first = open(&mut fonts);
    plain_page().layout(&mut fonts);
    assert_eq!(open(&mut fonts), first);
}

#[test]
fn a_page_font_never_stands_in_for_an_installed_family() {
    // The file calls itself "Test" like the installed font; only its CSS family "Page" may use it.
    let mut loader = MapLoader(HashMap::new());
    loader.0.insert("https://x.test/f.ttf".to_owned(), testfont::test_bold().to_vec());
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    page_with_font(&loader).layout(&mut fonts);
    let group = fonts.group(&[Family::Name("Test")], 700, false);
    assert_eq!(fonts.face_name(fonts.primary(group)), "Test-Regular");
}

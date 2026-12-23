//! The order of a page's scripts and the events their elements get, on the engines that run in the window
//! (`NEXUS_ENGINE=vm` or `v8`).

use nexus_css::Device;
use nexus_engine::{Page, ResourceLoader, Url};
use nexus_text::{testfont, Fonts};

struct Files;

impl ResourceLoader for Files {
    fn load(&self, _: &Url) -> Option<Vec<u8>> {
        None
    }
    fn load_script(&self, url: &Url) -> Option<Vec<u8>> {
        let name = url.path().trim_start_matches('/').strip_suffix(".js")?.to_string();
        (name != "missing").then(|| format!("log.push('{name} ' + document.readyState);").into_bytes())
    }
}

#[test]
fn scripts_run_in_the_order_of_the_standard_and_their_elements_hear_of_it() {
    if !std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "vm" || v == "v8") {
        return;
    }
    let html = "<!doctype html><script>var log = []; document.addEventListener('DOMContentLoaded', function () { log.push('ready'); });\
            function heard(e) { if (e.target.tagName === 'SCRIPT') log.push(e.target.id + ' ' + e.type); }\
            document.addEventListener('load', heard, true); document.addEventListener('error', heard, true);</script>\
        <script src=async.js async id=a></script>\
        <script src=defer.js defer id=d></script>\
        <script src=plain.js id=p></script>\
        <script src=missing.js id=m></script>\
        <script>log.push('inline');</script><p></p>\
        <script>window.addEventListener('load', function () { document.querySelector('p').setAttribute('title', log.join()); });</script>";
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let base = Url::parse("https://a.test/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &Files, &device);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    page.run_scripts_live(&mut fonts).expect("realm");
    let p = page.doc.find_first("p").unwrap();
    assert_eq!(
        page.doc.attr(p, "title"),
        Some("plain loading,p load,m error,inline,defer interactive,d load,async interactive,a load,ready")
    );
}

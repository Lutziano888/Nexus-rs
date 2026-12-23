//! The order of a page's scripts and the events their elements get, on the engines that run in the window
//! (`NEXUS_ENGINE=vm` or `v8`).

use nexus_css::Device;
use nexus_engine::{MapLoader, Page, ResourceLoader, Update, Url};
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

fn on_v8() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8")
}

struct Later;

impl ResourceLoader for Later {
    fn load(&self, _: &Url) -> Option<Vec<u8>> {
        None
    }
    fn load_script(&self, url: &Url) -> Option<Vec<u8>> {
        let text = match url.path() {
            "/defer.js" => "say('defer'); a.className = ''; say(getComputedStyle(a).opacity);",
            "/module.js" => "say('module');",
            "/async.js" => "say('async');",
            _ => return None,
        };
        Some(text.into())
    }
}

/// Edge paints a page whose `defer`, module and `async` scripts are still on their way, and runs them afterwards. A
/// change before anybody saw or measured the page starts no transition, one after the first picture does. The values are
/// those of Edge (it runs `async` ones after `DOMContentLoaded` here, Nexus before).
#[test]
fn the_page_can_be_shown_before_the_scripts_that_wait() {
    if !on_v8() {
        return;
    }
    let html = "<!doctype html><style>#a { opacity: 1; width: 100px; height: 10px; transition: opacity 10s linear } #a.x { opacity: 0 }</style>\
        <div id=a>a</div><p>b</p><script src=async.js async></script><script src=defer.js defer></script><script type=module src=module.js></script>\
        <script>var log = [], a = document.getElementById('a'); function say(w) { log.push(w); a.setAttribute('title', log.join()); }\
            a.className = 'x'; document.addEventListener('DOMContentLoaded', function () { say('ready'); });</script>\
        <script>say(document.elementFromPoint(50, 12).id); say(a.offsetWidth); say(getComputedStyle(a).opacity);</script>";
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let base = Url::parse("https://a.test/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &Later, &device);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    let mut js = page.start_scripts(&mut fonts).expect("realm");
    let a = page.doc.descendants(page.doc.root()).find(|&n| page.doc.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(page.doc.attr(a, "title"), Some("a,100,0"), "only what stands in the parser's way ran");
    assert!(page.scripts_left() && !page.animating());
    page.layout(&mut fonts);
    page.paint(&fonts);
    assert!(page.display.as_ref().is_some_and(|d| !d.items.is_empty()), "there is a picture");

    page.finish_scripts(&mut js, &mut fonts);
    assert_eq!(page.doc.attr(a, "title"), Some("a,100,0,defer,0,module,async,ready"));
    assert!(!page.scripts_left() && page.animating());
}

/// Without a script that waits, everything ran before the first picture.
#[test]
fn a_page_whose_scripts_all_block_has_nothing_left() {
    if !on_v8() {
        return;
    }
    let html = "<!doctype html><p></p><script>addEventListener('load', function () { document.querySelector('p').title = 'done'; });</script>";
    let mut page = Page::load(html.as_bytes(), None, None, &Files, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    page.start_scripts(&mut fonts).expect("realm");
    let p = page.doc.find_first("p").unwrap();
    assert!(!page.scripts_left());
    assert_eq!(page.doc.attr(p, "title"), Some("done"));
}

/// Loads `html` with the page font "Page" (other widths than the font of the system) and runs all of its scripts.
fn run_page(html: &str, budget: bool) -> (Page, Fonts) {
    let mut loader = MapLoader(Default::default());
    loader.0.insert("https://a.test/f.ttf".to_owned(), testfont::build("Wide", "Wide-Regular", 400, false, &[(32, 126)], 2.0));
    let base = Url::parse("https://a.test/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &loader, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    if budget {
        page.run_scripts_with_layout(&mut fonts);
    } else {
        page.run_scripts_live(&mut fonts).expect("realm");
    }
    (page, fonts)
}

fn title(page: &Page) -> String {
    let n = page.doc.descendants(page.doc.root()).find(|&n| page.doc.attr(n, "id") == Some("a")).unwrap();
    page.doc.attr(n, "title").unwrap_or("").to_owned()
}

/// Nobody saw the page as it was before its first script (`no-js` to `js`), also if a handler measures at the end.
#[test]
fn what_scripts_change_before_anybody_looks_starts_no_transition() {
    if !on_v8() {
        return;
    }
    let (page, _) = run_page(
        "<!doctype html><style>#a { opacity: 0; transition: opacity 1s } .js #a { opacity: 1 }</style><div id=a>x</div>\
         <script>document.documentElement.className = 'js';</script>\
         <script>addEventListener('load', function () { a.title = document.body.offsetHeight > 0; });</script>",
        false,
    );
    assert_eq!(title(&page), "true");
    assert!(!page.animating());
}

/// Asking for a style is looking: what changes afterwards moves.
#[test]
fn asking_for_a_style_makes_the_next_change_a_transition() {
    if !on_v8() {
        return;
    }
    let (page, _) = run_page(
        "<!doctype html><style>#a { opacity: 0; transition: opacity 10s linear } #a.x { opacity: 1 }</style><div id=a>x</div>\
         <script>var was = getComputedStyle(a).opacity; a.className = 'x'; a.title = was + ' ' + getComputedStyle(a).opacity;</script>",
        false,
    );
    assert_eq!(title(&page), "0 0");
    assert!(page.animating());
}

/// The first question of a script finds the measures of the fonts, though the page was not laid out yet.
#[test]
fn a_script_reads_ch_as_it_is_before_any_layout() {
    if !on_v8() {
        return;
    }
    let (page, _) = run_page(
        "<!doctype html><style>#a { font: 20px Test; max-width: 10ch }</style><div id=a>x</div><script>a.title = getComputedStyle(a).maxWidth;</script>",
        false,
    );
    assert_eq!(title(&page), "200px");
}

/// A canvas knows the fonts the page brought, also if it is the first to ask.
#[test]
fn a_canvas_measures_with_the_fonts_of_the_page() {
    if !on_v8() {
        return;
    }
    let (page, _) = run_page(
        "<!doctype html><style>@font-face { font-family: Page; src: url(f.ttf) format('truetype') }</style><div id=a>x</div>\
         <script>var c = document.createElement('canvas').getContext('2d'); c.font = '20px Page'; a.title = c.measureText('ab').width;</script>",
        false,
    );
    assert_eq!(title(&page), "80");
}

/// Without a window the timers of a page run here: they measure what is there, though no script changed anything.
#[test]
fn timers_measure_a_page_nobody_changed() {
    if !on_v8() {
        return;
    }
    let (page, _) = run_page("<!doctype html><div id=a style='width: 70px'>x</div><script>setTimeout(function () { a.title = a.offsetWidth; });</script>", true);
    assert_eq!(title(&page), "70");
}

/// Scripts are on, so `<noscript>` shows nothing, whenever it comes in and whatever was measured last.
#[test]
fn a_noscript_from_a_script_stays_hidden() {
    if !on_v8() {
        return;
    }
    let html = "<!doctype html><div id=a></div><script src=x.js defer></script><script>addEventListener('load', function () {\
        a.innerHTML = '<noscript><p>Enable it</p></noscript>'; a.offsetHeight; });</script>";
    let base = Url::parse("https://a.test/").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &Later, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    let mut js = page.start_scripts(&mut fonts).expect("realm");
    page.layout(&mut fonts);
    page.paint(&fonts);
    page.finish_scripts(&mut js, &mut fonts);
    // As the window does it: what was measured is not laid out again.
    if !js.measured_layout_is_current() && page.restyle_changes(&mut fonts) == Update::Relayout {
        page.layout(&mut fonts);
    }
    let p = page.doc.find_first("p").unwrap();
    assert!(page.boxes.as_ref().unwrap().node_rects().all(|(n, _)| n != p), "it has no box");
}

/// Edge: the first script finds the `#part` in `location`, and loading fires neither `hashchange` nor `popstate`. An
/// address a script gives the page stays.
#[test]
fn scripts_know_the_part_the_page_was_opened_with() {
    if !on_v8() {
        return;
    }
    let html = "<!doctype html><div id=a></div><script>var log = [location.hash];\
        ['hashchange', 'popstate'].forEach(function (e) { addEventListener(e, function () { log.push(e); }); });\
        addEventListener('load', function () { log.push(location.href); a.title = log.join(); });</script>\
        <script type=module>log.push(location.hash); history.replaceState({}, '', '/b');</script>";
    let base = Url::parse("https://a.test/a?u=1").unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(Default::default()), &Device::DESKTOP);
    page.fragment = Some("x".to_owned());
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    page.run_scripts_live(&mut fonts).expect("realm");
    assert_eq!(title(&page), "#x,#x,https://a.test/b");
}

/// Between the first picture and the waiting scripts a frame was laid out, with fonts of its own.
#[test]
fn a_waiting_script_draws_with_the_fonts_of_its_page() {
    if !on_v8() {
        return;
    }
    let mut loader = MapLoader(Default::default());
    loader.0.insert("https://a.test/f.ttf".to_owned(), testfont::build("Wide", "Wide-Regular", 400, false, &[(32, 126)], 2.0));
    let base = Url::parse("https://a.test/").unwrap();
    let html = "<!doctype html><style>@font-face { font-family: Page; src: url(f.ttf) format('truetype') }</style><div id=a>x</div>\
        <script type=module>var c = document.createElement('canvas').getContext('2d'); c.font = '20px Page'; a.title = c.measureText('ab').width;</script>";
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &loader, &Device::DESKTOP);
    let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
    let mut js = page.start_scripts(&mut fonts).expect("realm");
    page.layout(&mut fonts);
    Page::load(b"<p>another", None, Some(&base), &loader, &Device::DESKTOP).layout(&mut fonts);
    page.finish_scripts(&mut js, &mut fonts);
    assert_eq!(title(&page), "80");
}

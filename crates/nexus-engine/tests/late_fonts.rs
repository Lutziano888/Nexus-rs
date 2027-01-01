//! A page from the network is there before its `@font-face` files are, and only those its text needs are fetched
//! (`load_target_early`, `Page::take_fonts`). What is asked for and when text shows is that of Chromium 141.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::{load_target_early, Client, Js, Page, Target, Update};
use nexus_net::{Reply, TestServer};
use nexus_paint::Item;
use nexus_text::{testfont, Fonts};

/// Without an engine for scripts pages are not shown early.
fn early() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8")
}

#[derive(Default)]
struct State {
    asked: HashMap<String, u32>,
    open: Vec<(String, u16)>,
}

/// Serves a page and, once they were let go, font files: always the same font.
struct Site {
    server: TestServer,
    state: Arc<(Mutex<State>, Condvar)>,
}

impl Site {
    fn new(page: &'static str) -> Site {
        let state: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let held = state.clone();
        let server = TestServer::start(move |req| {
            let typed = |status, kind: &str, body: Vec<u8>| Reply::Normal { status, headers: vec![("content-type".into(), kind.into())], body };
            if req.path == "/" {
                return typed(200, "text/html", page.into());
            }
            let (lock, cv) = &*held;
            let mut s = lock.lock().unwrap();
            *s.asked.entry(req.path.clone()).or_default() += 1;
            let (s, _) = cv.wait_timeout_while(s, Duration::from_secs(20), |s| !s.open.iter().any(|f| f.0 == req.path)).unwrap();
            let status = s.open.iter().find(|f| f.0 == req.path).map_or(500, |f| f.1);
            typed(status, "font/ttf", testfont::build("Page", "Page-Regular", 400, false, &[(0x20, 0x7E)], 0.5))
        });
        Site { server, state }
    }

    fn let_go(&self, path: &str, status: u16) {
        self.state.0.lock().unwrap().open.push((path.into(), status));
        self.state.1.notify_all();
    }

    fn asked(&self) -> Vec<String> {
        let mut all: Vec<String> = self.state.0.lock().unwrap().asked.keys().cloned().collect();
        all.sort();
        all
    }

    fn until_asked(&self, path: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.asked().iter().any(|p| p == path) {
            assert!(Instant::now() < end, "{path} was never asked for");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

struct Shown {
    page: Page,
    js: Option<Js>,
    fonts: Fonts,
    came: Receiver<()>,
}

impl Shown {
    fn open(site: &Site) -> Shown {
        let (tell, came) = channel();
        let wake = Box::new(move || {
            let _ = tell.send(());
        });
        let t = Instant::now();
        let mut page = load_target_early(&Target::Url(site.server.url("/")), &Device::DESKTOP, &Client::new(), wake).expect("page").page;
        assert!(t.elapsed() < Duration::from_secs(10), "it waited for a font");
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        page.take_fonts(None, &mut fonts);
        let js = page.start_scripts(&mut fonts);
        page.layout(&mut fonts);
        page.paint(&fonts);
        Shown { page, js, fonts, came }
    }

    /// Takes what comes within `most`; whether the page is another then.
    fn take(&mut self, most: Duration) -> bool {
        if self.came.recv_timeout(most).is_err() {
            return false;
        }
        let update = self.page.take_fonts(self.js.as_mut(), &mut self.fonts);
        self.page.paint(&self.fonts);
        update != Update::None
    }

    /// The font of each painted text; one that is not seen in brackets.
    fn faces(&self) -> Vec<String> {
        let items = &self.page.display.as_ref().unwrap().items;
        let runs = items.iter().filter_map(|i| match i {
            Item::Text { face, .. } => Some(*face),
            _ => None,
        });
        runs.map(|f| {
            let name = self.fonts.face_name(f).to_owned();
            if self.fonts.face_data(f).is_some() { name } else { format!("({name})") }
        })
        .collect()
    }

    fn title(&self) -> String {
        self.page.doc.attr(self.page.doc.find_first("p").unwrap(), "title").unwrap_or("").to_owned()
    }
}

const LONG: Duration = Duration::from_secs(20);

#[test]
fn only_the_fonts_that_text_needs_are_fetched() {
    if !early() {
        return;
    }
    let site = Site::new(
        "<!doctype html><style>\
        @font-face{font-family:A;src:url(a4.ttf);font-weight:400}@font-face{font-family:A;src:url(a7.ttf);font-weight:700}\
        @font-face{font-family:A;src:url(ai.ttf);font-style:italic}@font-face{font-family:A;src:url(cyr.ttf);unicode-range:U+400-4FF}\
        @font-face{font-family:B;src:url(b.ttf)}@font-face{font-family:C;src:url(c.ttf)}@font-face{font-family:D;src:url(d.ttf)}\
        @font-face{font-family:E;src:url(e.ttf)}\
        p{font-family:A,B}.c::before{content:'A';font-family:C}.e{font-family:E}</style>\
        <p>ABC</p><p style='font-weight:700'>ABC</p><div class=c></div><div style='display:none;font-family:D'>ABC</div><div id=x>ABC</div>\
        <script>function late() { document.getElementById('x').className = 'e' }</script>",
    );
    let mut s = Shown::open(&site);
    for path in ["/a4.ttf", "/a7.ttf", "/c.ttf"] {
        site.until_asked(path);
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(site.asked(), ["/a4.ttf", "/a7.ttf", "/c.ttf"]);
    let Some(Js::Vm(js)) = &mut s.js else { panic!("no scripts") };
    js.run_script(&mut s.page.doc, "late()", None).unwrap();
    s.page.restyle_changes(&mut s.fonts);
    s.page.layout(&mut s.fonts);
    site.until_asked("/e.ttf");
}

/// The width comes before the weight, and narrower faces before wider ones; the order of the rules says nothing.
#[test]
fn of_faces_of_several_widths_the_nearest_to_normal_is_fetched() {
    if !early() {
        return;
    }
    let site = Site::new(
        "<!doctype html><style>\
        @font-face{font-family:A;src:url(a75.ttf);font-stretch:75%}@font-face{font-family:A;src:url(a100.ttf);font-stretch:normal}\
        @font-face{font-family:A;src:url(a125.ttf);font-stretch:125%}@font-face{font-family:B;src:url(b75.ttf);font-stretch:condensed}\
        @font-face{font-family:B;src:url(b87.ttf);font-stretch:semi-condensed}@font-face{font-family:B;src:url(b112.ttf);font-stretch:semi-expanded}\
        @font-face{font-family:C;src:url(c7.ttf);font-weight:700;font-stretch:150%}@font-face{font-family:C;src:url(c4.ttf);font-weight:400}\
        @font-face{font-family:D;src:url(d1.ttf);font-stretch:50% 80%}@font-face{font-family:D;src:url(d2.ttf);font-stretch:90% 120%}\
        @font-face{font-family:D;src:url(d3.ttf);font-stretch:200%}</style>\
        <p style='font-family:A'>A</p><p style='font-family:B'>A</p><p style='font-family:C;font-weight:700'>A</p><p style='font-family:D'>A</p>",
    );
    let _shown = Shown::open(&site);
    for path in ["/a100.ttf", "/b87.ttf", "/c4.ttf", "/d2.ttf"] {
        site.until_asked(path);
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(site.asked(), ["/a100.ttf", "/b87.ttf", "/c4.ttf", "/d2.ttf"]);
}

#[test]
fn text_waits_unseen_for_its_font_or_shows_in_another_with_swap() {
    if !early() {
        return;
    }
    let site = Site::new(
        "<!doctype html><style>@font-face{font-family:A;src:url(a.ttf)}@font-face{font-family:B;src:url(b.ttf);font-display:swap}\
        @font-face{font-family:C;src:url(c.ttf);font-display:optional}@font-face{font-family:D;src:url(d.ttf)}</style>\
        <p style='font-family:A'>A</p><p style='font-family:B'>A</p><p style='font-family:C'>A</p><p style='font-family:D'>A</p>",
    );
    let mut s = Shown::open(&site);
    let (here, away) = ("Test-Regular", "(Test-Regular)");
    assert_eq!(s.faces(), [away, here, here, away]);
    std::thread::sleep(Duration::from_millis(200));
    site.let_go("/b.ttf", 200);
    assert!(s.take(LONG));
    assert_eq!(s.faces(), [away, "Page-Regular", here, away]);
    // Too late for `optional`, and a file that cannot be had.
    site.let_go("/c.ttf", 200);
    s.take(LONG);
    site.let_go("/d.ttf", 404);
    s.take(LONG);
    assert_eq!(s.faces(), [away, "Page-Regular", here, here]);
    // After three seconds the text shows in another font, and in its own once that is there.
    assert!(s.take(LONG));
    assert_eq!(s.faces(), [here, "Page-Regular", here, here]);
    site.let_go("/a.ttf", 200);
    assert!(s.take(LONG));
    assert_eq!(s.faces(), ["Page-Regular", "Page-Regular", here, here]);
}

/// Also what `ch` means.
#[test]
fn the_page_is_laid_out_again_with_the_font() {
    if !early() {
        return;
    }
    let site = Site::new("<!doctype html><style>@font-face{font-family:A;src:url(a.ttf);font-display:swap}</style><p style='font-family:A;width:10ch;float:left'>A</p>");
    let mut s = Shown::open(&site);
    let p = s.page.doc.find_first("p").unwrap();
    let width = |s: &Shown| s.page.boxes.as_ref().unwrap().node_rects().find(|(n, _)| *n == p).unwrap().1.width;
    let before = width(&s);
    site.let_go("/a.ttf", 200);
    assert!(s.take(LONG));
    let after = width(&s);
    // The same as in a page that had its font from the start.
    let again = Shown::open(&site);
    assert_eq!(again.faces(), ["Page-Regular"], "a font that is here at once is in the first picture");
    assert_eq!(after, width(&again));
    assert_ne!(before, after);
}

#[test]
fn document_fonts_waits_for_the_fonts() {
    if !early() {
        return;
    }
    let site = Site::new(
        "<!doctype html><style>@font-face{font-family:A;src:url(a.ttf)}@font-face{font-family:B;src:url(b.ttf)}</style><p style='font-family:A'>A</p>\
        <script>const L = [], log = (x) => { L.push(x); document.querySelector('p').title = L.join(' '); };\
        log(document.fonts.status); document.fonts.onloadingdone = () => log('done');\
        document.fonts.ready.then((f) => log('ready:' + (f === document.fonts) + ':' + f.status));\
        document.fonts.load('16px B', 'A').then((l) => log('load:' + Array.isArray(l)));</script>",
    );
    let mut s = Shown::open(&site);
    site.until_asked("/b.ttf");
    assert_eq!(s.title(), "loading");
    site.let_go("/a.ttf", 200);
    s.take(LONG);
    assert_eq!(s.title(), "loading");
    site.let_go("/b.ttf", 200);
    s.take(LONG);
    assert_eq!(s.title(), "loading load:true done ready:true:loaded");
}

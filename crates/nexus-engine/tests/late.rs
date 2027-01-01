//! A page from the network is there before its `defer`, `async` and module scripts are (`load_target_early`).

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::{load_target_early, Client, Js, Page, Target, Url};
use nexus_net::{Reply, TestServer};
use nexus_text::{testfont, Fonts};

fn on_v8() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8")
}

/// Serves `page` and, once they were let go, files: a path with its status and text.
struct Site {
    server: TestServer,
    /// How often each file was asked for, and those that may be answered.
    state: Arc<(Mutex<(HashMap<String, u32>, Vec<(String, u16, String)>)>, Condvar)>,
}

impl Site {
    fn new(page: &'static str) -> Site {
        let state: Arc<(Mutex<(HashMap<String, u32>, Vec<(String, u16, String)>)>, Condvar)> = Arc::default();
        let held = state.clone();
        let server = TestServer::start(move |req| {
            let typed = |status, kind: &str, body: &str| Reply::Normal { status, headers: vec![("content-type".into(), kind.into())], body: body.into() };
            if req.path == "/" {
                return typed(200, "text/html", page);
            }
            let (lock, cv) = &*held;
            let mut s = lock.lock().unwrap();
            *s.0.entry(req.path.clone()).or_default() += 1;
            let (s, _) = cv.wait_timeout_while(s, Duration::from_secs(20), |s| !s.1.iter().any(|f| f.0 == req.path)).unwrap();
            match s.1.iter().find(|f| f.0 == req.path) {
                Some((_, status, text)) => typed(*status, "text/javascript", text),
                None => typed(500, "text/plain", "nobody let it go"),
            }
        });
        Site { server, state }
    }

    fn let_go(&self, path: &str, status: u16, text: &str) {
        self.state.0.lock().unwrap().1.push((path.into(), status, text.into()));
        self.state.1.notify_all();
    }

    fn asked(&self, path: &str) -> u32 {
        self.state.0.lock().unwrap().0.get(path).copied().unwrap_or(0)
    }
}

struct Shown {
    page: Page,
    js: Js,
    fonts: Fonts,
    came: Receiver<()>,
}

impl Shown {
    fn open(site: &Site) -> Shown {
        let (tell, came) = channel();
        let target = Target::Url(site.server.url("/"));
        let wake = Box::new(move || {
            let _ = tell.send(());
        });
        let t = Instant::now();
        let mut page = load_target_early(&target, &Device::DESKTOP, &Client::new(), wake).expect("page").page;
        assert!(t.elapsed() < Duration::from_secs(10), "it waited for a script");
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        let js = page.start_scripts(&mut fonts).expect("realm");
        page.layout(&mut fonts);
        page.paint(&fonts);
        Shown { page, js, fonts, came }
    }

    /// Runs what comes until the log of the page ends with `last`.
    fn until(&mut self, last: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.log().ends_with(last) {
            assert!(Instant::now() < end, "{last} never came: {}", self.log());
            if self.came.recv_timeout(Duration::from_millis(100)).is_ok() {
                self.page.finish_scripts(&mut self.js, &mut self.fonts);
            }
        }
    }

    fn log(&self) -> String {
        let p = self.page.doc.find_first("p").unwrap();
        self.page.doc.attr(p, "title").unwrap_or("").to_owned()
    }
}

/// The order is that of Chromium 141 for the same page, with files that take 600, 0, 0, 100, 200, 300, 1200 and 900 ms.
#[test]
fn scripts_run_as_they_come_and_in_the_order_of_the_standard() {
    if !on_v8() {
        return;
    }
    let site = Site::new(
        "<!doctype html><p>Hallo</p><script>var L = []; function log(x) { L.push(x + ':' + document.readyState); document.querySelector('p').title = L.join(' '); }\
            addEventListener('DOMContentLoaded', () => log('DCL')); addEventListener('load', () => log('load'));</script>\
        <script defer src=/a.js onload=\"log('a-load')\"></script><script defer src=/b.js></script><script defer src=/c.js onerror=\"log('c-error')\"></script>\
        <script type=module src=/m.js></script><script type=module async src=/n.js onload=\"log('n-load')\"></script>\
        <script async src=/d.js></script><script async src=/e.js></script><script async src=/f.js onerror=\"log('f-error')\"></script>\
        <script type=module>log('inline module')</script><script>log('blocking')</script>",
    );
    let mut s = Shown::open(&site);
    assert_eq!(s.log(), "blocking:loading");
    assert!(s.page.scripts_left() && s.page.display.as_ref().is_some_and(|d| !d.items.is_empty()), "there is a picture");
    s.page.finish_scripts(&mut s.js, &mut s.fonts);
    assert_eq!(s.log(), "blocking:loading", "nothing came yet");
    site.let_go("/b.js", 200, "log('fastdefer')");
    site.let_go("/c.js", 404, "");
    site.let_go("/m.js", 200, "log('module')");
    site.let_go("/n.js", 200, "log('asyncmodule')");
    s.until("n-load:interactive");
    site.let_go("/d.js", 200, "log('fastasync')");
    s.until("fastasync:interactive");
    site.let_go("/a.js", 200, "log('slowdefer')");
    s.until("DCL:interactive");
    site.let_go("/f.js", 404, "");
    s.until("f-error:interactive");
    assert!(s.page.scripts_left());
    site.let_go("/e.js", 200, "log('slowasync')");
    s.until("load:complete");
    assert!(!s.page.scripts_left());
    assert_eq!(
        s.log(),
        "blocking:loading asyncmodule:interactive n-load:interactive fastasync:interactive slowdefer:interactive a-load:interactive \
         fastdefer:interactive c-error:interactive module:interactive inline module:interactive DCL:interactive f-error:interactive slowasync:interactive load:complete"
    );
}

/// A module waits for what it imports; an import that cannot be had is asked for once, not again while the page stands
/// still, and the next module runs all the same.
#[test]
fn a_module_waits_for_its_imports_and_a_missing_one_is_not_asked_for_again() {
    if !on_v8() {
        return;
    }
    let site = Site::new(
        "<!doctype html><p>x</p><script>function log(x) { const p = document.querySelector('p'); p.title += x + ' '; } addEventListener('load', () => log('load'));</script>\
        <script type=module src=/broken.js onerror=\"log('broken')\"></script><script type=module>import { two } from '/two.js'; log(two);</script>",
    );
    site.let_go("/broken.js", 200, "import '/gone.js'; log('never')");
    site.let_go("/gone.js", 404, "");
    site.let_go("/two.js", 200, "export { two } from '/deep.js'");
    let mut s = Shown::open(&site);
    s.until("broken ");
    assert!(s.page.scripts_left());
    site.let_go("/deep.js", 200, "export const two = 'two'");
    s.until("load ");
    assert_eq!(s.log(), "broken two load ");
    assert_eq!(["/broken.js", "/gone.js", "/two.js", "/deep.js"].map(|f| site.asked(f)), [1; 4]);
}

/// Who leaves the page does not fetch the rest of it.
#[test]
fn a_page_that_is_gone_fetches_nothing_more() {
    if !on_v8() {
        return;
    }
    let site = Site::new("<!doctype html><p>x</p><script>1</script><script type=module src=/one.js></script>");
    let s = Shown::open(&site);
    let end = Instant::now() + Duration::from_secs(10);
    while site.asked("/one.js") == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(s);
    site.let_go("/one.js", 200, "import '/next.js'");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((site.asked("/one.js"), site.asked("/next.js")), (1, 0));
}

/// Without a script that waits nothing is left, and nobody is woken.
#[test]
fn a_page_without_such_scripts_is_done_at_once() {
    let site = Site::new("<!doctype html><p>x</p><script>document.querySelector('p').title = 'here'</script>");
    let (tell, came) = channel();
    let wake = Box::new(move || {
        let _ = tell.send(());
    });
    let url: Url = site.server.url("/");
    let mut page = load_target_early(&Target::Url(url), &Device::DESKTOP, &Client::new(), wake).expect("page").page;
    page.start_scripts(&mut Fonts::from_static(&[testfont::test()], "Test"));
    assert!(!page.scripts_left() && came.try_recv().is_err());
}

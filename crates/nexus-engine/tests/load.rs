use std::path::PathBuf;

use nexus_css::{Device, Rgba, SizeC, LP};
use nexus_engine::*;
use nexus_net::{Reply, TestServer};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };

fn reply(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Reply {
    let headers = headers.iter().map(|&(n, v)| (n.to_string(), v.to_string())).collect();
    Reply::Normal { status, headers, body: body.to_vec() }
}

fn html(body: &[u8]) -> Reply {
    reply(200, &[("content-type", "text/html")], body)
}

fn load(target: &Target) -> Result<Loaded, LoadError> {
    load_target(target, &Device::DESKTOP, &Client::new())
}

fn load_err(target: &Target) -> LoadError {
    match load(target) {
        Ok(_) => panic!("{target:?} loads"),
        Err(e) => e,
    }
}

fn by_id(p: &Page, id: &str) -> nexus_dom::NodeId {
    let d = &p.doc;
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn text(p: &Page) -> String {
    p.doc.text_content(p.doc.root())
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nexus-engine-load-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_file_url_with_a_form_query_opens_the_file() {
    let dir = temp_dir("file-query");
    let path = dir.join("index.html");
    std::fs::write(&path, "<p id=p>datei</p><script>document.getElementById('p').textContent = location.search</script>").unwrap();
    let mut url = Url::from_file_path(&path).unwrap();
    url.set_query(Some("q=nexus+test&c=on"));
    let mut loaded = load(&Target::Url(url)).expect("loads");
    let doc = &loaded.page.doc;
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("p")).expect("#p");
    assert_eq!(doc.text_content(p), "datei");
    // The query must survive: the address bar and `location.search` show what the form sent.
    assert_eq!(loaded.load_url.query(), Some("q=nexus+test&c=on"));
    assert_eq!(loaded.doc_url.query(), Some("q=nexus+test&c=on"));
    let _ = loaded.page.run_scripts();
    assert_eq!(loaded.page.doc.text_content(p), "?q=nexus+test&c=on");
}

#[test]
fn loads_page_and_css_over_http() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/" => html(b"<link rel=stylesheet href=a.css><link rel=stylesheet href=b.css><p id=p>x"),
        "/a.css" => reply(200, &[("content-type", "text/css")], b"#p{color:red}"),
        "/b.css" => reply(200, &[("content-type", "text/css")], b"#p{margin-left:7px}"),
        _ => reply(404, &[], b""),
    });
    let loaded = load(&Target::Url(server.url("/"))).unwrap();
    let page = &loaded.page;
    assert_eq!(page.stylesheets.len(), 2);
    let style = page.styles.get(by_id(page, "p")).unwrap();
    assert_eq!(style.inherited.color, RED);
    assert_eq!(style.reset.margin[3], SizeC::Lp(LP::px(7.0)));
    assert_eq!(loaded.load_url, server.url("/"));
    assert_eq!(loaded.doc_url, server.url("/"));
    assert_eq!(page.base.as_ref(), Some(&server.url("/")));
    assert!(page.timings.net_ms > 0.0);
}

#[test]
fn redirect_sets_load_and_doc_url() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/old" => reply(301, &[("location", "/new")], b""),
        "/new" => html(b"<p>neu"),
        _ => reply(404, &[], b""),
    });
    let loaded = load(&Target::Url(server.url("/old"))).unwrap();
    assert!(loaded.load_url.as_str().ends_with("/new"), "{}", loaded.load_url);
    assert_eq!(loaded.doc_url, loaded.load_url);
    assert!(loaded.page.base.as_ref().unwrap().as_str().ends_with("/new"));
    assert!(text(&loaded.page).contains("neu"));
}

#[test]
fn content_types_decide() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01";
    let server = TestServer::start(move |req| match req.path.as_str() {
        "/latin" => reply(200, &[("content-type", "text/html; charset=windows-1252")], b"<p>\xE4"),
        "/xhtml" => reply(200, &[("content-type", "application/xhtml+xml")], b"<p>x"),
        "/untyped" => reply(200, &[], png),
        "/png" => reply(200, &[("content-type", "image/png")], png),
        "/untyped-html" => reply(200, &[], b"<p>ohne Typ"),
        _ => reply(404, &[], b""),
    });
    let latin = load(&Target::Url(server.url("/latin"))).unwrap();
    assert!(text(&latin.page).contains('ä'), "{}", text(&latin.page));
    assert_eq!(latin.encoding, "windows-1252");
    assert!(load(&Target::Url(server.url("/xhtml"))).is_ok());
    assert!(load(&Target::Url(server.url("/untyped-html"))).is_ok());
    for path in ["/untyped", "/png"] {
        let err = load_err(&Target::Url(server.url(path)));
        assert_eq!(err.message, "Diese Art von Inhalt kann Lazuli nicht anzeigen.", "{path}");
        assert_eq!(err.url, server.url(path).as_str());
    }
}

#[test]
fn css_404_is_ignored() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/" => html(b"<link rel=stylesheet href=a.css><p id=p>x"),
        _ => reply(404, &[("content-type", "text/html")], b"<style>p{color:red}</style>Fehlt"),
    });
    let loaded = load(&Target::Url(server.url("/"))).unwrap();
    assert!(loaded.page.stylesheets.is_empty());
}

#[test]
fn server_404_page_is_shown() {
    let server = TestServer::start(|_| reply(404, &[("content-type", "text/html")], b"<h1>Fehlt</h1>"));
    let loaded = load(&Target::Url(server.url("/"))).unwrap();
    assert!(text(&loaded.page).contains("Fehlt"));
}

#[test]
fn network_errors_become_messages() {
    let server = TestServer::start(|_| html(b"<p>x"));
    let url = server.url("/weg");
    drop(server);
    let err = load_err(&Target::Url(url.clone()));
    assert_eq!(err.message, "Keine Verbindung zum Server.");
    assert_eq!(err.url, url.as_str());

    let ftp = Url::parse("ftp://x/").unwrap();
    let err = load_err(&Target::Url(ftp));
    assert_eq!(err.message, "Diese Adresse kann Lazuli nicht öffnen.");
    assert_eq!(err.url, "ftp://x/");
}

#[test]
fn file_targets_keep_corpus_urls() {
    let dir = temp_dir("corpus");
    std::fs::create_dir_all(dir.join("css")).unwrap();
    let html = r#"<base href="https://cdn.test/"><link rel=stylesheet href="/s.css"><p id=a>x"#;
    std::fs::write(dir.join("index.html"), html).unwrap();
    std::fs::write(dir.join("url.txt"), "https://x.test/\n").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://cdn.test/s.css\tcss/00.css\n").unwrap();
    std::fs::write(dir.join("css/00.css"), "#a{color:red}").unwrap();
    let path = dir.join("index.html");
    let file_url = Url::from_file_path(std::path::absolute(&path).unwrap()).unwrap();

    let from_file = load(&Target::File(path.clone())).unwrap();
    assert_eq!(from_file.load_url, file_url);
    assert_eq!(from_file.doc_url.as_str(), "https://x.test/");
    assert_eq!(from_file.page.timings.net_ms, 0.0);
    assert_eq!(from_file.page.styles.get(by_id(&from_file.page, "a")).unwrap().inherited.color, RED);

    let from_url = load(&Target::Url(file_url.clone())).unwrap();
    assert_eq!(from_url.load_url, file_url);
    assert_eq!(from_url.doc_url, from_file.doc_url);
    assert_eq!(from_url.page.stylesheets.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn plain_file_has_its_file_url() {
    let dir = temp_dir("plain");
    let path = dir.join("a.html");
    std::fs::write(&path, "<p>x").unwrap();
    let loaded = load(&Target::File(path.clone())).unwrap();
    let file_url = Url::from_file_path(std::path::absolute(&path).unwrap()).unwrap();
    assert_eq!(loaded.load_url, file_url);
    assert_eq!(loaded.doc_url, file_url);
    assert_eq!(loaded.page.base.as_ref(), Some(&file_url));
    assert_eq!(loaded.encoding, "UTF-8");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn file_errors_become_messages() {
    let dir = temp_dir("errors");
    let missing = dir.join("fehlt.html");
    let err = load_err(&Target::File(missing.clone()));
    assert_eq!(err.message, "Die Datei kann nicht gelesen werden.");
    assert_eq!(err.url, missing.display().to_string());

    let binary = dir.join("bild.png");
    std::fs::write(&binary, [0u8; 64]).unwrap();
    let err = load_err(&Target::File(binary));
    assert_eq!(err.message, "Diese Art von Inhalt kann Lazuli nicht anzeigen.");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn error_page_escapes() {
    let err = LoadError { url: "http://a/<b>".into(), message: "x & öffnen".into() };
    let page = error_page(&err, &Device::DESKTOP);
    let t = text(&page);
    assert!(t.contains("http://a/<b>"), "{t}");
    assert!(t.contains("x & öffnen"), "{t}");
    assert!(t.contains("Seite kann nicht geladen werden"), "{t}");
    assert!(page.doc.find_first("b").is_none());
    assert!(page.doc.find_first("h1").is_some());
}

#[test]
fn stylesheets_are_fetched_once() {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let server = TestServer::start(move |req| {
        log.lock().unwrap().push(req.path.clone());
        match req.path.as_str() {
            "/" => html(b"<link rel=stylesheet href=a.css><link rel=stylesheet href=a.css#x><p id=p>x"),
            _ => reply(200, &[("content-type", "text/css")], b"@import 'b.css'; #p{color:red}"),
        }
    });
    let loaded = load(&Target::Url(server.url("/"))).unwrap();
    assert_eq!(loaded.page.stylesheets.len(), 4, "a.css twice, each with its import");
    let mut seen = seen.lock().unwrap().clone();
    seen.sort();
    assert_eq!(seen, ["/", "/a.css", "/b.css"]);
}

#[test]
fn the_start_page_needs_no_network_fits_every_window_and_comes_to_rest() {
    use std::time::{Duration, Instant};
    let (home, _) = interpret_input(START, Search::default()).unwrap();
    for (width, height, dark) in [(1280.0, 692.0, false), (500.0, 900.0, true), (2560.0, 600.0, false), (200.0, 40.0, true)] {
        let device = Device { width, height, dark, ..Device::DESKTOP };
        let mut l = load_target(&home, &device, &Client::new()).ok().expect("the start page loads");
        assert_eq!(l.load_url.as_str(), START);
        let mut fonts = nexus_text::Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        l.page.layout(&mut fonts);
        assert!(l.page.content_height() <= height + 0.5, "{width}x{height}: {}", l.page.content_height());
        // The ball falls, jumps and then lies still: nothing is painted any more.
        let start = Instant::now();
        l.page.tick_animations(start);
        assert!(l.page.animating());
        l.page.tick_animations(start + Duration::from_millis(1400));
        l.page.tick_animations(start + Duration::from_millis(1500));
        assert!(!l.page.animating(), "{width}x{height}");
    }
}

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nexus_net::{Client, Kind, Limits, NetErrorKind, Reply, Request, TestServer};
use url::Url;

fn limits() -> Limits {
    Limits { connect: Duration::from_secs(2), total: Duration::from_secs(2), ..Limits::default() }
}

fn client() -> Client {
    Client::with_limits(limits())
}

fn ok(headers: &[(&str, &str)], body: &[u8]) -> Reply {
    let headers = headers.iter().map(|&(n, v)| (n.to_string(), v.to_string())).collect();
    Reply::Normal { status: 200, headers, body: body.to_vec() }
}

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

/// A server that records every request it gets.
fn recording(handler: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> (TestServer, Arc<Mutex<Vec<Request>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let server = TestServer::start(move |req| {
        log.lock().unwrap().push(req.clone());
        handler(req)
    });
    (server, seen)
}

#[test]
fn fetches_body_status_and_type() {
    let (server, seen) = recording(|_| ok(&[("content-type", "text/html; charset=utf-8")], b"<p>hi"));
    let res = client().fetch(&server.url("/"), Kind::Document).unwrap();
    assert_eq!(res.status, 200);
    assert_eq!(res.content_type.as_deref(), Some("text/html; charset=utf-8"));
    assert_eq!(res.body, b"<p>hi");
    assert!(!res.truncated);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(header(&seen[0], "user-agent"), Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1"));
    assert_eq!(header(&seen[0], "accept-language"), Some("de,en;q=0.8"));
    assert_eq!(header(&seen[0], "accept"), Some("text/html,*/*;q=0.8"));
}

#[test]
fn status_404_is_a_response() {
    let server = TestServer::start(|_| Reply::Normal { status: 404, headers: Vec::new(), body: b"nope".to_vec() });
    let res = client().fetch(&server.url("/missing"), Kind::Document).unwrap();
    assert_eq!(res.status, 404);
    assert_eq!(res.body, b"nope");
}

#[test]
fn follows_redirects_to_final_url() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/a" => Reply::Normal { status: 302, headers: vec![("location".into(), "/b".into())], body: Vec::new() },
        _ => ok(&[], b"b"),
    });
    let res = client().fetch(&server.url("/a"), Kind::Document).unwrap();
    assert_eq!(res.status, 200);
    assert!(res.url.as_str().ends_with("/b"), "{}", res.url);
    assert_eq!(res.body, b"b");
}

#[test]
fn redirect_loop_stops() {
    let server = TestServer::start(|_| Reply::Normal {
        status: 302,
        headers: vec![("location".into(), "/loop".into())],
        body: Vec::new(),
    });
    let start = Instant::now();
    let err = client().fetch(&server.url("/loop"), Kind::Document).unwrap_err();
    assert_eq!(err.kind, NetErrorKind::TooManyRedirects);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}

#[test]
fn decodes_gzip_and_brotli() {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(b"hallo welt").unwrap();
    let gz = gz.finish().unwrap();
    // One uncompressed meta-block (RFC 7932 section 9.2) holding "hi", then an empty last block.
    let br = vec![0x10, 0x00, 0x10, b'h', b'i', 0x03];
    let (server, seen) = recording(move |req| match req.path.as_str() {
        "/gz" => ok(&[("content-encoding", "gzip")], &gz),
        _ => ok(&[("content-encoding", "br")], &br),
    });
    let c = client();
    assert_eq!(c.fetch(&server.url("/gz"), Kind::Document).unwrap().body, b"hallo welt");
    assert_eq!(c.fetch(&server.url("/br"), Kind::Document).unwrap().body, b"hi");
    let seen = seen.lock().unwrap();
    let accept = header(&seen[0], "accept-encoding").unwrap_or("");
    assert!(accept.contains("gzip") && accept.contains("br"), "{accept}");
}

#[test]
fn keeps_cookies_for_the_session() {
    let (server, seen) = recording(|req| match req.path.as_str() {
        "/set" => ok(&[("set-cookie", "s=1; Path=/")], b"set"),
        _ => ok(&[], b"check"),
    });
    let c = client();
    c.fetch(&server.url("/set"), Kind::Document).unwrap();
    c.fetch(&server.url("/check"), Kind::Document).unwrap();
    let seen = seen.lock().unwrap();
    let check = seen.iter().find(|r| r.path == "/check").unwrap();
    let cookie = header(check, "cookie").unwrap_or("");
    assert!(cookie.contains("s=1"), "{cookie:?}");
}

#[test]
fn endless_body_is_truncated() {
    let server = TestServer::start(|_| Reply::Endless);
    let c = Client::with_limits(Limits { html_bytes: 1000, css_bytes: 1000, ..limits() });
    let res = c.fetch(&server.url("/"), Kind::Document).unwrap();
    assert_eq!(res.status, 200);
    assert_eq!(res.body.len(), 1000);
    assert!(res.truncated);
    let err = c.fetch(&server.url("/style.css"), Kind::Stylesheet).unwrap_err();
    assert_eq!(err.kind, NetErrorKind::TooLarge);
}

#[test]
fn stylesheet_asks_for_css() {
    let (server, seen) = recording(|_| ok(&[("content-type", "text/css")], b"p{}"));
    let res = client().fetch(&server.url("/a.css"), Kind::Stylesheet).unwrap();
    assert_eq!(res.body, b"p{}");
    assert!(!res.truncated);
    assert_eq!(header(&seen.lock().unwrap()[0], "accept"), Some("text/css,*/*;q=0.1"));
}

#[test]
fn image_kind_sends_accept_and_limits() {
    let big = vec![0u8; (16 << 20) + 1];
    let (server, seen) = recording(move |req| match req.path.as_str() {
        "/big.png" => ok(&[("content-type", "image/png")], &big),
        _ => ok(&[("content-type", "image/png")], &[1, 2, 3]),
    });
    let c = Client::with_limits(Limits { total: Duration::from_secs(10), ..limits() });
    assert_eq!(c.fetch(&server.url("/a.png"), Kind::Image).unwrap().body, [1, 2, 3]);
    assert_eq!(header(&seen.lock().unwrap()[0], "accept"), Some("image/webp,image/png,image/jpeg,image/gif,*/*;q=0.5"));
    let err = c.fetch(&server.url("/big.png"), Kind::Image).unwrap_err();
    assert_eq!(err.kind, NetErrorKind::TooLarge);
    assert_eq!(Limits::default().image_bytes, 16 << 20);
}

#[test]
fn silent_server_times_out() {
    let server = TestServer::start(|_| Reply::Silent);
    let start = Instant::now();
    let err = client().fetch(&server.url("/"), Kind::Document).unwrap_err();
    assert_eq!(err.kind, NetErrorKind::Timeout);
    assert!(start.elapsed() < Duration::from_millis(3500), "{:?}", start.elapsed());
}

#[test]
fn fetch_many_keeps_order() {
    let server = TestServer::start(|req| {
        let i: u64 = req.path.trim_start_matches('/').parse().unwrap_or(0);
        std::thread::sleep(Duration::from_millis((8 - i.min(8)) * 20));
        ok(&[], req.path.as_bytes())
    });
    let urls: Vec<Url> = (0..8).map(|i| server.url(&format!("/{i}"))).collect();
    let results = client().fetch_many(&urls, Kind::Document);
    assert_eq!(results.len(), 8);
    for (i, res) in results.into_iter().enumerate() {
        assert_eq!(res.unwrap().body, format!("/{i}").into_bytes());
    }
    assert!(client().fetch_many(&[], Kind::Document).is_empty());
}

#[test]
fn other_schemes_are_refused() {
    for url in ["ftp://x/", "file:///c:/x"] {
        let err = client().fetch(&Url::parse(url).unwrap(), Kind::Document).unwrap_err();
        assert_eq!(err.kind, NetErrorKind::Scheme, "{url}");
        assert_eq!(err.message(), "Diese Adresse kann Lazuli nicht öffnen.");
    }
}

#[test]
fn messages_are_german() {
    use nexus_net::NetError;
    let msg = |kind| NetError { kind, detail: String::new() }.message();
    assert_eq!(msg(NetErrorKind::Dns), "Der Server wurde nicht gefunden.");
    assert_eq!(msg(NetErrorKind::Connect), "Keine Verbindung zum Server.");
    assert_eq!(msg(NetErrorKind::Tls), "Die sichere Verbindung ist fehlgeschlagen.");
    assert_eq!(msg(NetErrorKind::Timeout), "Der Server hat nicht rechtzeitig geantwortet.");
    assert_eq!(msg(NetErrorKind::TooManyRedirects), "Zu viele Weiterleitungen.");
    assert_eq!(msg(NetErrorKind::TooLarge), "Die Antwort des Servers ist fehlerhaft.");
    assert_eq!(msg(NetErrorKind::Protocol), "Die Antwort des Servers ist fehlerhaft.");
}

#[test]
fn default_limits() {
    let l = Limits::default();
    assert_eq!((l.connect, l.total, l.redirects), (Duration::from_secs(10), Duration::from_secs(30), 10));
    assert_eq!((l.html_bytes, l.css_bytes), (16 << 20, 4 << 20));
}

#[test]
fn client_is_send_and_sync() {
    fn check<T: Send + Sync + Clone>() {}
    check::<Client>();
}

#[test]
#[ignore = "fragt den DNS-Resolver des Systems"]
fn unknown_host_fails() {
    let err = client().fetch(&Url::parse("http://nexus-test.invalid/").unwrap(), Kind::Document).unwrap_err();
    assert_eq!(err.kind, NetErrorKind::Dns);
}

#[test]
fn sends_a_script_request_with_method_headers_and_body() {
    let (server, seen) = recording(|_| ok(&[("x-a", "1")], b"pong"));
    let req = nexus_net::ScriptRequest {
        method: "POST".into(),
        url: server.url("/api"),
        headers: vec![("content-type".into(), "text/plain".into())],
        body: b"ping".to_vec(),
    };
    let res = client().send(&req).unwrap();
    assert_eq!((res.status, res.body.as_slice()), (200, &b"pong"[..]));
    assert!(res.headers.iter().any(|(n, v)| n == "x-a" && v == "1"));
    let seen = seen.lock().unwrap();
    assert_eq!(header(&seen[0], "content-type"), Some("text/plain"));
}

#[test]
fn cookies_on_a_redirect_hop_are_kept_and_scripts_see_them() {
    let (server, seen) = recording(|req| match req.path.as_str() {
        "/hop" => Reply::Normal {
            status: 302,
            headers: vec![("location".into(), "/final".into()), ("set-cookie".into(), "hop=1; Path=/".into()), ("set-cookie".into(), "secret=2; Path=/; HttpOnly".into())],
            body: vec![],
        },
        _ => ok(&[], b"final"),
    });
    let c = client();
    let res = c.fetch(&server.url("/hop"), Kind::Document).unwrap();
    assert_eq!(res.url.path(), "/final");
    {
        let seen = seen.lock().unwrap();
        let last = seen.iter().find(|r| r.path == "/final").unwrap();
        let cookie = header(last, "cookie").unwrap_or("");
        assert!(cookie.contains("hop=1") && cookie.contains("secret=2"), "{cookie:?}");
    }
    // A script sees the cookie but not the HttpOnly one, and what it sets goes out with the next request.
    assert_eq!(c.script_cookies(&server.url("/x")), "hop=1");
    c.set_script_cookie(&server.url("/x"), "js=3; Path=/");
    c.fetch(&server.url("/again"), Kind::Document).unwrap();
    let seen = seen.lock().unwrap();
    let again = seen.iter().find(|r| r.path == "/again").unwrap();
    assert!(header(again, "cookie").unwrap_or("").contains("js=3"));
}

/// Pages fetch their big code on demand (YouTube: 10 MB); a second visit must take it from disk.
#[test]
fn a_module_that_may_be_cached_is_fetched_once() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let server = nexus_net::TestServer::start(move |r| {
        count.fetch_add(1, Ordering::SeqCst);
        let status = if r.path.starts_with("/missing") { 404 } else { 200 };
        let headers = vec![("cache-control".to_string(), "public, max-age=31536000".to_string())];
        nexus_net::Reply::Normal { status, headers, body: b"var a = 1;".to_vec() }
    });
    let dir = std::env::temp_dir().join(format!("nexus-module-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let client = nexus_net::Client::new();
    client.set_cache_dir(dir.clone());
    let url = server.url("/m.js");
    assert_eq!(client.module_text(&url).as_deref(), Some("var a = 1;"));
    assert_eq!(client.module_text(&url).as_deref(), Some("var a = 1;"));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(client.module_text(&server.url("/missing.js")), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures and a script's plain GETs (YouTube's icon files) are cached too, but only when the server allows it
/// and the answer does not depend on cookies or other request headers.
#[test]
fn pictures_and_script_gets_are_cached_when_allowed() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let server = nexus_net::TestServer::start(move |r| {
        count.fetch_add(1, Ordering::SeqCst);
        let cc = |v: &str| vec![("cache-control".to_string(), v.to_string())];
        let (headers, body): (Vec<(String, String)>, &[u8]) = match r.path.as_str() {
            "/icon.svg" => (cc("public, max-age=86400"), b"<svg/>"),
            "/private.svg" => (cc("private, max-age=86400"), b"<svg id=p/>"),
            "/short.svg" => (cc("public, max-age=60"), b"<svg id=s/>"),
            "/vary.svg" => (vec![("cache-control".into(), "public, max-age=86400".into()), ("vary".into(), "Cookie".into())], b"<svg id=v/>"),
            _ => (cc("no-store"), b"x"),
        };
        nexus_net::Reply::Normal { status: 200, headers, body: body.to_vec() }
    });
    let dir = std::env::temp_dir().join(format!("nexus-web-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let client = nexus_net::Client::new();
    client.set_cache_dir(dir.clone());
    let get = |path: &str| nexus_net::ScriptRequest { method: "GET".into(), url: server.url(path), headers: vec![], body: vec![] };

    // script GET: second one from disk
    assert_eq!(client.send(&get("/icon.svg")).unwrap().body, b"<svg/>");
    let again = client.send(&get("/icon.svg")).unwrap();
    assert_eq!(again.body, b"<svg/>");
    assert!(again.headers.iter().any(|(n, v)| n == "x-nexus-cache" && v == "hit"));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    // a picture fetched with the same URL comes from the same entry
    assert_eq!(client.fetch(&server.url("/icon.svg"), Kind::Image).unwrap().body, b"<svg/>");
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // not allowed to keep: private, short, depends on cookies, no-store, a request that asks for fresh data
    for p in ["/private.svg", "/short.svg", "/vary.svg", "/other"] {
        client.send(&get(p)).unwrap();
        client.send(&get(p)).unwrap();
    }
    assert_eq!(hits.load(Ordering::SeqCst), 1 + 8);
    let mut fresh = get("/icon.svg");
    fresh.headers.push(("Cache-Control".into(), "no-cache".into()));
    client.send(&fresh).unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1 + 8 + 1);
    // POST is never cached
    let mut post = get("/icon.svg");
    post.method = "POST".into();
    post.body = b"a=1".to_vec();
    client.send(&post).unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1 + 8 + 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn text_of_keeps_valid_text_and_replaces_bad_bytes() {
    assert_eq!(nexus_net::text_of("grüße €".as_bytes().to_vec()), "grüße €");
    assert_eq!(nexus_net::text_of_slice(b"ab\xFFcd\xC3"), "ab\u{FFFD}cd\u{FFFD}");
    assert_eq!(nexus_net::text_of(b"x\xE2\x82".to_vec()), "x\u{FFFD}");
    assert_eq!(nexus_net::text_of_slice(b""), "");
}

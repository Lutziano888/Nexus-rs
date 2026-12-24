//! What `fetch` hands a page: the exact bytes through `arrayBuffer()`, the text through `text()` and `json()`.
//! Run with `NEXUS_ENGINE=v8` (and `--features v8`) for the other engine. Its own file: the HTTP hook is global.

use nexus_dom::parse_html;
use nexus_js::VmScripting;

fn run(script: &str, lines: usize) -> Vec<String> {
    // Finished exchanges wait in one queue for all realms: one test at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    nexus_js::set_http_fetch(Box::new(|_page, _method, url, _headers, _body| {
        let (kind, body): (&str, Vec<u8>) = match url.rsplit('/').next().unwrap_or("") {
            "video" => ("video/mp4", vec![0, 255, 128, 10, 65, 200, 200]),
            "plain" => ("application/octet-stream", b"AB".to_vec()),
            "text" => ("text/plain; charset=utf-8", "h\u{e9}\u{20ac}\u{1f600}".as_bytes().to_vec()),
            "broken" => ("text/plain", vec![b'a', 0xff, b'b']),
            "json" => ("application/json", "{\"a\":\"\u{e4}\"}".as_bytes().to_vec()),
            _ => return None,
        };
        Some((200, vec![("Content-Type".to_owned(), kind.to_owned())], body))
    }));
    let mut doc = parse_html("<p>x</p>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/");
    js.run(&mut doc, "function show(b) { console.log(Array.prototype.join.call(new Uint8Array(b), ',')); }").unwrap();
    js.run(&mut doc, script).unwrap();
    js.finish_loading(&mut doc);
    let mut out = Vec::new();
    for _ in 0..1000 {
        js.run_due_timers(&mut doc);
        out.extend(js.take_console());
        if out.len() >= lines {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    out.sort();
    out
}

#[test]
fn array_buffer_gives_the_bytes_of_the_answer() {
    let out = run(
        "fetch('/video').then(function (r) { r.clone().arrayBuffer().then(show); return r.arrayBuffer(); }).then(function (b) { console.log('len ' + b.byteLength); });
         fetch('/plain').then(function (r) { return r.arrayBuffer(); }).then(show);
         fetch('/text').then(function (r) { return r.arrayBuffer(); }).then(show);",
        4,
    );
    assert_eq!(out, ["0,255,128,10,65,200,200", "104,195,169,226,130,172,240,159,152,128", "65,66", "len 7"]);
}

#[test]
fn text_and_json_read_as_before() {
    let out = run(
        "fetch('/text').then(function (r) { return r.text(); }).then(function (t) { console.log('t ' + t); });
         fetch('/broken').then(function (r) { return r.text(); }).then(function (t) { console.log('b ' + t); });
         fetch('/json').then(function (r) { return r.json(); }).then(function (o) { console.log('j ' + o.a); });",
        3,
    );
    assert_eq!(out, ["b a\u{fffd}b", "j \u{e4}", "t h\u{e9}\u{20ac}\u{1f600}"]);
}

#[test]
fn a_response_made_of_bytes_keeps_them() {
    let out = run("new Response(new Uint8Array([1, 0, 250])).arrayBuffer().then(show);", 1);
    assert_eq!(out, ["1,0,250"]);
}

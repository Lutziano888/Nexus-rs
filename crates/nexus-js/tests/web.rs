use std::time::{Duration, Instant};

use nexus_dom::parse_html;
use nexus_js::Scripting;

fn run(html: &str, js: &str) -> Vec<String> {
    let mut doc = parse_html(html);
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    s.run_due_timers(&mut doc, Instant::now() + Duration::from_secs(1));
    let out = s.take_console();
    assert!(!out.iter().any(|l| l.starts_with("error") || l.starts_with("web:") || l.starts_with("compat:")), "{out:?}");
    out
}

#[test]
fn digests_match_the_known_vectors() {
    let out = run(
        "<body></body>",
        "var hex = function (b) { return Array.from(new Uint8Array(b)).map(function (x) { return ('0' + x.toString(16)).slice(-2); }).join(''); };
         Promise.all(['SHA-1', 'SHA-256', 'SHA-384', 'SHA-512'].map(function (a) { return crypto.subtle.digest(a, new TextEncoder().encode('abc')).then(hex); })).then(function (r) { r.forEach(function (x) { console.log(x); }); });
         crypto.subtle.importKey('raw', new TextEncoder().encode('key'), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']).then(function (k) { return crypto.subtle.sign('HMAC', k, new TextEncoder().encode('The quick brown fox jumps over the lazy dog')); }).then(function (s) { console.log('hmac', hex(s)); });",
    );
    assert_eq!(out[0], "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(out[1], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(out[2], "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7");
    assert_eq!(out[3], "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f");
    assert_eq!(out[4], "hmac f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
}

#[test]
fn streams_events_and_geometry() {
    let out = run(
        "<body></body>",
        "var rs = new ReadableStream({ start: function (c) { c.enqueue('a'); c.enqueue('b'); c.close(); } });
         var r = rs.getReader(); r.read().then(function (x) { console.log(x.value, x.done); return r.read(); }).then(function (x) { console.log(x.value); return r.read(); }).then(function (x) { console.log(x.done); });
         var e = new WheelEvent('wheel', { deltaY: 5 }); console.log(e.deltaY, e instanceof MouseEvent, e instanceof Event, new MessageEvent('message', { data: 3 }).data);
         var d = new DOMRect(1, 2, 3, 4); console.log(d.right, d.bottom, JSON.stringify(DOMRect.fromRect({ width: 2 }).toJSON().width));
         console.log(isSecureContext, typeof scheduler.postTask, trustedTypes.createPolicy('p', { createHTML: function (s) { return s + '!'; } }).createHTML('x'));",
    );
    assert_eq!(out, ["5 true true 3", "4 6 2", "true function x!", "a false", "b", "true"]);
}

#[test]
fn canvas_dialog_and_media_stand_ins() {
    let out = run(
        "<body><canvas id=c width=100 height=50></canvas><dialog id=d></dialog><video id=v></video></body>",
        "var c = document.getElementById('c'), x = c.getContext('2d'); x.fillRect(0, 0, 1, 1); console.log(typeof x.measureText('abc').width, c.getContext('webgl'), x.getImageData(0, 0, 2, 2).data.length, c.toDataURL());
         var d = document.getElementById('d'); d.showModal(); console.log(d.hasAttribute('open')); d.close('ok'); console.log(d.hasAttribute('open'), d.returnValue, d instanceof HTMLDialogElement);
         var v = document.getElementById('v'); console.log(v.paused, v.canPlayType('video/mp4') === '', typeof MediaSource); v.play().catch(function (e) { console.log(e.name); });",
    );
    assert_eq!(out, ["number null 16 data:,", "true", "false ok true", "true true undefined", "NotSupportedError"]);
}

#[test]
fn document_cookie_without_a_jar_lives_in_the_realm() {
    let out = run(
        "<body></body>",
        "document.cookie = 'a=1; path=/'; document.cookie = 'b=2'; console.log(document.cookie, navigator.cookieEnabled); document.cookie = 'a=; max-age=0'; console.log(document.cookie)",
    );
    assert_eq!(out, ["a=1; b=2 true", "b=2"]);
}

#[test]
fn text_decoder_honours_the_view_window() {
    let out = run(
        "<body></body>",
        "var b = new TextEncoder().encode('hello world'); var d = new TextDecoder();
         console.log(d.decode(b.subarray(6, 11)), d.decode(b.buffer.slice(0, 5)), d.decode(new DataView(b.buffer, 0, 5)), d.decode(new Uint8Array([0xc3, 0xa4])));",
    );
    assert_eq!(out, ["world hello hello ä"]);
}

#[test]
fn composed_path_lists_target_ancestors_and_window() {
    let out = run(
        "<div id=a><button id=b>x</button></div>",
        "document.addEventListener('click', function (e) { var p = e.composedPath(); console.log(p[0].id, p[1].id, p[p.length - 1] === window, p.includes(document)); });
         document.getElementById('b').click();",
    );
    assert_eq!(out, ["b a true true"]);
}

#[test]
fn rejections_nobody_listens_to_reach_the_console() {
    let out = run("<body></body>", "Promise.reject(new Error('boom')); Promise.reject(1).catch(function () {});");
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].starts_with("unhandled rejection: Error: boom"), "{out:?}");
}

#[test]
fn cache_storage_has_keys_and_delete() {
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut s = nexus_js::Scripting::new();
    s.run(&mut doc, "caches.keys().then(function (k) { console.log('keys', k.length); }); caches.delete('x').then(function (r) { console.log('del', r); });").unwrap();
    s.run_due_timers(&mut doc, std::time::Instant::now());
    assert_eq!(s.console(), ["keys 0", "del false"]);
}

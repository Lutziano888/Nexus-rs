use nexus_dom::parse_html;
use nexus_js::{NetReply, Scripting};

fn reply(status: u16, headers: &[(&str, &str)], body: &str) -> Result<NetReply, ()> {
    Ok(NetReply {
        status,
        url: "https://a.test/x".into(),
        headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        body: body.as_bytes().to_vec(),
    })
}

#[test]
fn fetch_resolves_json_and_xhr_loads() {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/dir/page.html");
    s.run(
        &mut doc,
        "fetch('/api?q=1', { method: 'POST', headers: { 'X-T': 'k' }, body: 'hi' })
           .then(function (r) { console.log('fetch', r.status, r.ok, r.headers.get('X-A')); return r.json(); })
           .then(function (j) { console.log('json', j.n); });
         var x = new XMLHttpRequest(); x.open('GET', 'rel.txt');
         x.onload = function () { console.log('xhr', x.readyState, x.status, x.responseText, x.getResponseHeader('x-a')); };
         x.send();
         fetch('https://other.test/d').catch(function (e) { console.log('blocked', e.name); });
         fetch('https://open.test/d').then(function (r) { console.log('open', r.status); });",
    )
    .unwrap();
    let reqs = s.take_requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!((reqs[0].method.as_str(), reqs[0].url.as_str(), reqs[0].body.as_str()), ("POST", "https://a.test/api?q=1", "hi"));
    assert_eq!(reqs[0].headers, [("x-t".to_string(), "k".to_string())]);
    assert_eq!(reqs[1].url, "https://a.test/dir/rel.txt");
    s.net_done(&mut doc, reqs[0].id, reply(200, &[("x-a", "yes")], "{\"n\":5}"));
    s.net_done(&mut doc, reqs[1].id, reply(200, &[("x-a", "z")], "text"));
    s.net_done(&mut doc, reqs[2].id, reply(200, &[], "secret"));
    s.net_done(&mut doc, reqs[3].id, reply(200, &[("Access-Control-Allow-Origin", "*")], "ok"));
    assert_eq!(s.console(), ["fetch 200 true yes", "json 5", "xhr 4 200 text z", "blocked TypeError", "open 200"]);
}

#[test]
fn inserted_scripts_are_fetched_and_run_and_fire_load() {
    let mut doc = parse_html("<head></head><body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/dir/page.html");
    s.run(
        &mut doc,
        "var el = document.createElement('script'); el.src = '/chunks/1.js';
         el.onload = function () { console.log('load', typeof window.__chunk, document.currentScript); };
         el.onerror = function () { console.log('error'); };
         document.head.appendChild(el);
         var inl = document.createElement('script'); inl.textContent = 'window.__inline = 7'; document.body.appendChild(inl);
         var f = document.createDocumentFragment(), e2 = document.createElement('script'); e2.src = 'bad.js'; e2.onerror = function () { console.log('error2'); };
         f.appendChild(e2); document.body.appendChild(f);
         console.log('inline', window.__inline);",
    )
    .unwrap();
    let reqs = s.take_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].url, "https://a.test/chunks/1.js");
    assert_eq!(reqs[1].url, "https://a.test/dir/bad.js");
    s.net_done(&mut doc, reqs[0].id, reply(200, &[], "window.__chunk = 1;"));
    s.net_done(&mut doc, reqs[1].id, reply(404, &[], "nope"));
    assert_eq!(s.console(), ["inline 7", "load number null", "error2"]);
}

#[test]
fn fetch_with_a_request_object_keeps_method_headers_and_body() {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    s.run(&mut doc, "fetch(new Request('/p', { method: 'POST', headers: { 'X-T': 'k' }, body: '{\"a\":1}' }));").unwrap();
    let reqs = s.take_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!((reqs[0].method.as_str(), reqs[0].body.as_str()), ("POST", "{\"a\":1}"));
    assert_eq!(reqs[0].headers, [("x-t".to_string(), "k".to_string())]);
}

#[test]
fn binary_and_blob_bodies_reach_the_host_as_bytes() {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    s.run(
        &mut doc,
        "fetch('/a', { method: 'POST', body: new Uint8Array([31, 139, 8, 0, 255]) });
         fetch('/b', { method: 'POST', body: new Blob(['{\"x\":1}']) });
         fetch('/c', { method: 'POST', body: new Uint8Array([65, 66]).buffer });",
    )
    .unwrap();
    let reqs = s.take_requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].body_bytes(), vec![31, 139, 8, 0, 255]);
    assert_eq!(reqs[1].body_bytes(), b"{\"x\":1}".to_vec());
    assert_eq!(reqs[2].body_bytes(), b"AB".to_vec());
}

#[test]
fn a_stream_body_is_read_before_it_is_sent() {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    s.run(
        &mut doc,
        "var st = new ReadableStream({ start: function (c) { c.enqueue('ab'); c.enqueue('cd'); c.close(); } });
         fetch('/s', { method: 'POST', body: st });",
    )
    .unwrap();
    s.run_due_timers(&mut doc, std::time::Instant::now());
    let reqs = s.take_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].body_bytes(), b"abcd".to_vec());
}

#[test]
fn reading_a_stream_that_is_filled_later_does_not_spin() {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    // The reader waits for `enqueue`; the page must still get to run the timer (no endless promise loop).
    s.run(
        &mut doc,
        "var ctl; var st = new ReadableStream({ start: function (c) { ctl = c; } });
         st.getReader().read().then(function (x) { console.log('got', x.value, x.done); });
         setTimeout(function () { ctl.enqueue('late'); }, 5);",
    )
    .unwrap();
    s.run_due_timers(&mut doc, std::time::Instant::now() + std::time::Duration::from_millis(50));
    assert_eq!(s.console(), ["got late false"]);
}

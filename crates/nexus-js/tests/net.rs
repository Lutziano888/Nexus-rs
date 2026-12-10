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

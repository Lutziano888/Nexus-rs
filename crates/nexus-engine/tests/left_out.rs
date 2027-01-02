//! Pages without their advertising: what is not requested, not shown and taken out of data, with rules as the usual
//! lists write them. The scripts run on the engines of the window (`NEXUS_ENGINE=vm` or `v8`).

use std::sync::{Arc, Mutex};

use nexus_block::{Blocker, Choice};
use nexus_css::{Device, Display};
use nexus_engine::{frames, load_target, Page, Target};
use nexus_net::{Client, Reply, TestServer};
use nexus_text::{testfont, Fonts};

const DEVICE: Device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };

/// A server for `files` (path, content) and the paths it was asked for.
fn serve(files: &[(&'static str, &str)]) -> (TestServer, Arc<Mutex<Vec<String>>>) {
    let files: Vec<(&str, String)> = files.iter().map(|&(p, c)| (p, c.to_owned())).collect();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = asked.clone();
    let server = TestServer::start(move |r| {
        seen.lock().unwrap().push(r.path.clone());
        let kind = match r.path.rsplit('.').next() {
            Some("js") => "text/javascript",
            Some("css") => "text/css",
            Some("json") => "application/json",
            _ => "text/html",
        };
        let reply = |status, headers, body| Reply::Normal { status, headers, body };
        match files.iter().find(|(p, _)| *p == r.path) {
            Some((_, to)) if to.starts_with("to ") => reply(302, vec![("location".to_owned(), to[3..].to_owned())], Vec::new()),
            Some((_, body)) => reply(200, vec![("content-type".to_owned(), kind.to_owned())], body.clone().into_bytes()),
            None => reply(404, Vec::new(), Vec::new()),
        }
    });
    (server, asked)
}

fn client(rules: &str) -> (Client, Arc<Blocker>) {
    let blocker = Arc::new(Blocker::with_lists(&[rules]));
    let client = Client::new();
    client.set_gate(blocker.clone());
    (client, blocker)
}

fn load(server: &TestServer, client: &Client) -> Page {
    load_target(&Target::Url(server.url("/")), &DEVICE, client).expect("the page").page
}

fn fonts() -> Fonts {
    Fonts::from_static(&[testfont::test()], "Test")
}

fn asked(list: &Mutex<Vec<String>>) -> Vec<String> {
    let mut list = std::mem::take(&mut *list.lock().unwrap());
    list.sort();
    list
}

fn shown(page: &Page, selector_id: &str) -> bool {
    let n = page.doc.descendants(page.doc.root()).find(|&n| page.doc.attr(n, "id") == Some(selector_id)).expect("the element");
    page.styles.get(n).is_some_and(|s| s.reset.display != Display::None)
}

fn runs_scripts() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "vm" || v == "v8")
}

#[test]
fn files_of_advertising_are_not_asked_for() {
    let html = "<link rel=stylesheet href=/ad.css><link rel=stylesheet href=/own.css><script src=/ad.js></script><script src=/own.js></script>\
        <script src=/detour.js></script>";
    let files = [("/", html), ("/ad.css", ""), ("/own.css", ""), ("/ad.js", ""), ("/own.js", ""), ("/detour.js", "to /ad.js")];
    let (server, list) = serve(&files);
    let (client, blocker) = client("/ad.js$script\n/ad.css");
    load(&server, &client);
    assert_eq!(asked(&list), ["/", "/detour.js", "/own.css", "/own.js"]);
    // The user wants to see this site as it is.
    let mut choice = Choice::default();
    choice.except.insert("127.0.0.1".to_owned());
    blocker.choose(choice);
    load(&server, &client);
    assert_eq!(asked(&list), ["/", "/ad.css", "/ad.js", "/ad.js", "/detour.js", "/own.css", "/own.js"]);
    blocker.choose(Choice { on: false, ..Choice::default() });
    load(&server, &client);
    assert_eq!(asked(&list).len(), 7);
}

#[test]
fn the_page_itself_and_what_the_browser_wants_is_never_stopped() {
    let (server, list) = serve(&[("/", "<p>a")]);
    let (client, _) = client("127.0.0.1\n||127.0.0.1^\n||127.0.0.1^$document");
    assert!(load(&server, &client).doc.find_first("p").is_some());
    assert!(client.fetch(&server.url("/"), nexus_net::Kind::Script).is_ok());
    assert_eq!(asked(&list), ["/", "/"]);
}

#[test]
fn elements_of_advertising_take_no_room() {
    let html = "<style>#c { display: block !important }</style><div id=a class='x box-ad'></div><div id=b class=box></div><div id=c class=here></div>\
        <div id=wall-ad></div><div id=d class=fine-ad></div><div id=e class=broken></div>";
    let (server, _) = serve(&[("/", html)]);
    let (client, _) = client("##.box-ad\n##.other-ad\n###wall-ad\n##.fine-ad\n127.0.0.1#@#.fine-ad\n127.0.0.1##.here\n127.0.0.1##.broken:hmm(3)\n127.0.0.1##.x::y::z");
    let mut page = load(&server, &client);
    let all = |page: &Page| ["a", "b", "c", "wall-ad", "d", "e"].map(|id| shown(page, id));
    assert_eq!(all(&page), [false, true, false, false, true, true]);
    // What comes later is found as well, also below what is put in.
    let b = page.doc.descendants(page.doc.root()).find(|&n| page.doc.attr(n, "id") == Some("b")).unwrap();
    page.doc.set_attr(b, "class", "box other-ad");
    page.restyle();
    assert_eq!(all(&page), [false, false, false, false, true, true]);
    page.doc.set_attr(b, "class", "box");
    page.restyle();
    assert!(shown(&page, "b"));
}

#[test]
fn a_site_can_be_left_out_of_the_general_rules() {
    let (server, _) = serve(&[("/", "<div id=a class=box-ad></div><div id=b class=own></div>")]);
    let (client, _) = client("##.box-ad\n127.0.0.1##.own\n@@||127.0.0.1^$generichide");
    let page = load(&server, &client);
    assert_eq!([shown(&page, "a"), shown(&page, "b")], [true, false]);
}

#[test]
fn a_frame_of_advertising_is_not_loaded_and_takes_no_room() {
    // Frames have documents of their own on V8 only.
    if std::env::var("NEXUS_ENGINE").as_deref() != Ok("v8") {
        return;
    }
    let (server, list) = serve(&[("/", "<iframe id=a src=/ad/1></iframe><iframe id=b src=/own></iframe>"), ("/own", "<p>b"), ("/ad/1", "<p>a")]);
    let (client, _) = client("/ad/$subdocument");
    let mut page = load(&server, &client);
    let mut fonts = fonts();
    frames::begin(Some(&page));
    page.layout(&mut fonts);
    for load in frames::step(&mut page, &mut fonts, 0.0).loads {
        let done = load.run(&client.for_page(&server.url("/")));
        frames::loaded(&mut page, &mut fonts, done);
    }
    page.restyle();
    assert_eq!([shown(&page, "a"), shown(&page, "b")], [false, true]);
    assert_eq!(asked(&list), ["/", "/own"]);
}

/// The `title` that the scripts of `html` give the first `<p>`, with `rules` and `files`.
fn title(html: &str, rules: &str, files: &[(&'static str, &str)]) -> String {
    let files: Vec<_> = [("/", html)].iter().chain(files).copied().collect();
    let (server, _) = serve(&files);
    let (client, _) = client(rules);
    let mut page = load(&server, &client);
    page.run_scripts_live(&mut fonts()).expect("realm");
    let p = page.doc.find_first("p").unwrap();
    page.doc.attr(p, "title").unwrap_or("").to_owned()
}

#[test]
fn an_empty_file_takes_the_place_of_a_script_others_wait_for() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>var log = [];</script><script src=/ad.js onload=\"log.push('load')\" onerror=\"log.push('error')\"></script>\
        <script src=/ad2.js onload=\"log.push('load')\" onerror=\"log.push('error')\"></script>\
        <script>document.querySelector('p').title = log.join() + ' ' + window.ran;</script>";
    let files = [("/ad.js", "window.ran = 1"), ("/ad2.js", "window.ran = 1")];
    assert_eq!(title(html, "/ad.js$script,redirect=noopjs\n/ad2.js", &files), "load,error undefined");
}

#[test]
fn advertising_is_taken_out_of_data_before_the_scripts_read_it() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>\
        var first = { ads: [1], text: 'a', player: { ads: 2, name: 'n' } };\
        var out = [JSON.stringify(first)];\
        out.push(JSON.stringify(JSON.parse('{\"ads\":[1],\"list\":[{\"ad\":1},{\"b\":2,\"ads\":3}],\"player\":{\"ads\":1}}')));\
        out.push(JSON.stringify(JSON.parse('[1,{\"ads\":0}]')));\
        document.querySelector('p').title = out.join(' ');</script>";
    let rules = "127.0.0.1##+js(set, first.ads, undefined)\n127.0.0.1##+js(set-constant, first.player.ads, undefined)\n\
        127.0.0.1##+js(json-prune, ads player.ads list.[-].ad)\n127.0.0.1##+js(json-prune, list, nothere)\n127.0.0.1##+js(unknown, a)\n127.0.0.1##+js(trusted-set, out, 1)";
    assert_eq!(title(html, rules, &[]), r#"{"text":"a","player":{"name":"n"}} {"list":[{"b":2,"ads":3}],"player":{}} [1,{"ads":0}]"#);
}

#[test]
fn a_script_that_touches_what_a_rule_names_ends_there() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>var log = ''; window.lib = {};</script><script>log += 'a'; lib.ads; log += 'b';</script>\
        <script>log += 'c'; window.sold = 1; log += 'd';</script><script>document.querySelector('p').title = log;</script>";
    assert_eq!(title(html, "127.0.0.1##+js(aopr, lib.ads)\n127.0.0.1##+js(abort-on-property-write, sold)", &[]), "ac");
    assert_eq!(title(html, "", &[]), "abcd");
}

#[test]
fn only_the_script_with_the_text_a_rule_names_ends_or_does_not_run() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>var log = ''; window.lib = { ads: 1 };</script><script>log += 'a' + lib.ads; log += 'b';</script>\
        <script>log += 'c' + lib.ads; /* sells things */ log += 'd';</script><script>log += 'e'; // homad\n</script>\
        <script>var s = document.createElement('div'); s.innerHTML = '<b>ho' + 'mad</b>'; document.body.append(s); document.querySelector('p').title = log + s.textContent;</script>";
    assert_eq!(title(html, "127.0.0.1##+js(acs, lib.ads, /sells?/)\n127.0.0.1##+js(rmnt, script, homad)", &[]), "a1bhomad");
    // The property itself stays what it is, also when it only comes later.
    let html = "<p></p><script>window.later = { x: 2 }; later.x += 1; document.querySelector('p').title = later.x;</script>";
    assert_eq!(title(html, "127.0.0.1##+js(acs, later.x, nothing)", &[]), "3");
}

#[test]
fn timers_a_rule_names_do_nothing() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>var log = '', f = function () { sell(); };\
        function sell() { log += 's'; } setTimeout(f, 10); setTimeout(f, 11); setTimeout(function () { log += 'n'; }, 10); window.setTimeout('sell()', 10);\
        setTimeout(function (a) { document.querySelector('p').title = log + a; }, 30, '!');</script>";
    let titled = |rules: &str| {
        let (server, _) = serve(&[("/", html)]);
        let (client, _) = client(rules);
        let mut page = load(&server, &client);
        let mut fonts = fonts();
        let mut js = page.start_scripts(&mut fonts).expect("realm");
        if page.scripts_left() {
            page.finish_scripts(&mut js, &mut fonts);
        }
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            js.run_due_timers(&mut page.doc, std::time::Instant::now());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let p = page.doc.find_first("p").unwrap();
        page.doc.attr(p, "title").unwrap_or("").to_owned()
    };
    assert_eq!(titled(""), "snss!");
    assert_eq!(titled("127.0.0.1##+js(nostif, sell(), 10)"), "ns!");
    assert_eq!(titled("127.0.0.1##+js(nostif, /sell/)"), "n!");
    assert_eq!(titled("127.0.0.1##+js(nosiif, sell)"), "snss!");
}

/// The answer YouTube gives when one goes on to another video, pruned by the rule in `own.txt`.
#[test]
fn advertising_is_taken_out_of_the_answer_to_a_fetch() {
    if !runs_scripts() {
        return;
    }
    let html = "<p></p><script>\
        Promise.all(['/v1/get_watch?a=1', '/v1/get_watch', '/v1/one/get_watch?a', '/v1/other'].map(function (u) {\
            return fetch(u, { method: 'POST', body: '{}' }).then(function (r) { return r.text(); }); }))\
        .then(function (all) { document.querySelector('p').title = all.join(' '); });</script>";
    let player = r#"{"videoDetails":1,"adPlacements":[1],"adSlots":[1],"playerAds":[1]}"#;
    let (list, one) = (format!(r#"[{{"playerResponse":{player}}},{{"next":1}}]"#), format!(r#"{{"playerResponse":{player}}}"#));
    let server = TestServer::start(move |r| {
        let body = match r.path.as_str() {
            "/" => html.to_owned(),
            p if p.starts_with("/v1/one/") => one.clone(),
            _ => list.clone(),
        };
        let kind = if r.path == "/" { "text/html" } else { "application/json" };
        Reply::Normal { status: 200, headers: vec![("content-type".to_owned(), kind.to_owned())], body: body.into_bytes() }
    });
    let own = include_str!("../../nexus-block/src/own.txt").replace("www.youtube.com", "127.0.0.1");
    let (client, _) = client(&own);
    let hook = client.for_page(&server.url("/"));
    nexus_js::set_http_fetch(Box::new(move |_, method, url, headers, body| {
        let url = url::Url::parse(url).ok()?;
        let r = hook.send(&nexus_net::ScriptRequest { method: method.into(), url, headers: headers.to_vec(), body: body.to_vec() }).ok()?;
        Some((r.status, r.headers, r.body))
    }));
    let mut page = load(&server, &client);
    let mut fonts = fonts();
    let mut js = page.start_scripts(&mut fonts).expect("realm");
    if page.scripts_left() {
        page.finish_scripts(&mut js, &mut fonts);
    }
    let title = |page: &Page| page.doc.attr(page.doc.find_first("p").unwrap(), "title").unwrap_or("").to_owned();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while title(&page).is_empty() && std::time::Instant::now() < until {
        js.run_due_timers(&mut page.doc, std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let clean = r#"[{"playerResponse":{"videoDetails":1}},{"next":1}]"#;
    let all = format!(r#"[{{"playerResponse":{player}}},{{"next":1}}]"#);
    assert_eq!(title(&page), format!(r#"{clean} {clean} {{"playerResponse":{{"videoDetails":1}}}} {all}"#));
}

use nexus_css::Device;
use nexus_dom::parse_html;
use nexus_engine::{announce_submit, invalid_control, submission, submitter, NoLoader, Page, Target, Url};

fn load(html: &str) -> Page {
    let base = Url::parse("https://ex.test/dir/page.html").expect("base");
    Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP)
}

fn by_id(doc: &nexus_dom::Document, id: &str) -> nexus_dom::NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).expect("element with id")
}

#[test]
fn a_get_form_sends_its_successful_controls_in_document_order() {
    let html = "<form action=/s><input id=q name=q value='a b'><input type=checkbox name=c checked>\
                <input type=checkbox name=d><input name=off disabled>\
                <select name=s><option value=1 selected>Eins</option><option value=2>Zwei</option></select>\
                <textarea name=t>hi there</textarea><button id=go name=b value=x>Go</button></form>";
    let p = load(html);
    let go = by_id(&p.doc, "go");
    let target = submission(&p, go, Some(go)).expect("submission");
    match target {
        Target::Url(url) => assert_eq!(url.as_str(), "https://ex.test/s?q=a+b&c=on&s=1&t=hi+there&b=x"),
        other => panic!("{other:?}"),
    }
    // Enter in a field sends the same pairs without the button's.
    let q = by_id(&p.doc, "q");
    match submission(&p, q, None).expect("submission") {
        Target::Url(url) => assert_eq!(url.as_str(), "https://ex.test/s?q=a+b&c=on&s=1&t=hi+there"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_post_form_sends_the_pairs_as_its_body() {
    let html = "<form action='/login' method=post><input id=u name=user value=anna>\
                <input type=password name=pw value=geheim><input type=submit value=Go></form>";
    let p = load(html);
    let u = by_id(&p.doc, "u");
    match submission(&p, u, None).expect("submission") {
        Target::Post { url, body } => {
            assert_eq!(url.as_str(), "https://ex.test/login");
            assert_eq!(String::from_utf8(body).expect("utf-8"), "user=anna&pw=geheim");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn buttons_send_only_the_pressed_one_and_fields_without_names_send_nothing() {
    let html = "<form action=/x><input value=no-name><button name=a value=1>One</button>\
                <button name=b value=2 id=two>Two</button><input type=reset name=r>\
                <input type=file name=f><input type=radio name=g value=1 checked>\
                <input type=radio name=g value=2></form>";
    let p = load(html);
    let two = by_id(&p.doc, "two");
    match submission(&p, two, Some(two)).expect("submission") {
        Target::Url(url) => assert_eq!(url.as_str(), "https://ex.test/x?b=2&g=1"),
        other => panic!("{other:?}"),
    }
    // The action's own query is replaced.
    let html = "<form action='/x?old=1'><input id=n name=n value=v></form>";
    let p = load(html);
    let n = by_id(&p.doc, "n");
    match submission(&p, n, None).expect("submission") {
        Target::Url(url) => assert_eq!(url.as_str(), "https://ex.test/x?n=v"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_required_field_without_a_value_stops_the_submission() {
    let html = "<form action=/s><input id=q name=q required><input id=c type=checkbox required>\
                <select id=s name=s required><option value=''>Bitte wählen</option>\
                <option id=one value=1>Eins</option></select></form>";
    let mut p = load(html);
    let (q, c, s) = (by_id(&p.doc, "q"), by_id(&p.doc, "c"), by_id(&p.doc, "s"));
    assert_eq!(invalid_control(&p, q), Some(q), "the text field is empty");
    p.doc.set_attr(q, "value", "nexus");
    assert_eq!(invalid_control(&p, q), Some(c), "the checkbox is not checked");
    p.doc.set_attr(c, "checked", "");
    assert_eq!(invalid_control(&p, q), Some(s), "the select shows only the empty option");
    let one = by_id(&p.doc, "one");
    p.doc.set_attr(one, "selected", "");
    assert_eq!(invalid_control(&p, q), None, "everything is filled in");
}

#[test]
fn disabled_or_readonly_required_fields_count_as_valid() {
    let html = "<form action=/s><input id=q name=q required disabled>\n\
                <input id=r name=r required readonly value=''><button id=go>Go</button></form>";
    let p = load(html);
    let go = by_id(&p.doc, "go");
    assert_eq!(invalid_control(&p, go), None);
    // Outside a form nothing is validated.
    let p = load("<input id=x required>");
    assert_eq!(invalid_control(&p, by_id(&p.doc, "x")), None);
}

#[test]
fn a_click_on_text_inside_a_button_finds_the_button() {
    let doc = parse_html("<form><button id=b><span id=s>Go</span></button><div id=d>x</div><button id=off disabled>x</button></form>");
    let (b, s, d, off) = (by_id(&doc, "b"), by_id(&doc, "s"), by_id(&doc, "d"), by_id(&doc, "off"));
    assert_eq!(submitter(&doc, s), Some(b));
    assert_eq!(submitter(&doc, b), Some(b));
    assert_eq!(submitter(&doc, d), None);
    assert_eq!(submitter(&doc, off), None);
}

/// Google's sign-in fills a hidden field (`bgresponse`) in a `submit` listener; without the event it goes out empty.
#[test]
fn submit_listeners_run_first_and_may_fill_a_field_or_stop_the_submission() {
    let mut p = load("<form action=/login method=post><input id=u name=user value=anna>\
                      <input type=hidden name=token id=t></form>");
    let mut js = nexus_js::Js::from(nexus_js::VmScripting::new());
    let fill = "document.addEventListener('submit', function () { document.getElementById('t').value = 'filled'; });";
    js.run(&mut p.doc, fill).expect("script");
    let u = by_id(&p.doc, "u");
    assert!(announce_submit(&mut p, &mut js, u));
    match submission(&p, u, None).expect("submission") {
        Target::Post { body, .. } => assert_eq!(body, b"user=anna&token=filled"),
        other => panic!("{other:?}"),
    }
    let stop = "document.querySelector('form').addEventListener('submit', function (e) { e.preventDefault(); });";
    js.run(&mut p.doc, stop).expect("script");
    assert!(!announce_submit(&mut p, &mut js, u));
}

/// Runs `script` on the loaded page and returns the form it sent.
fn sent_by_script(html: &str, script: &str) -> (Option<nexus_js::FormData>, Page, nexus_js::Js) {
    let mut p = load(&format!("{html}<script>var ready = 1;</script>"));
    let mut fonts = nexus_text::Fonts::from_static(&[nexus_text::testfont::test()], "Test");
    let mut js = p.run_scripts_live(&mut fonts).expect("scripts");
    js.run(&mut p.doc, script).expect("script");
    let form = js.take_form();
    (form, p, js)
}

fn post(url: &str, body: &str) -> Option<nexus_js::FormData> {
    Some(nexus_js::FormData { url: url.into(), body: Some(body.as_bytes().to_vec()) })
}

const LOGIN: &str = "<form id=f action=/next method=post><input type=hidden name=t value=1><button id=b name=go value=yes><i id=i>Go</i></button></form>";

#[test]
fn a_script_sends_a_form() {
    if !vm() {
        return;
    }
    let (sent, ..) = sent_by_script(LOGIN, "document.getElementById('f').submit();");
    assert_eq!(sent, post("https://ex.test/next", "t=1"));
    // The data is taken at once: the form may be gone right after.
    let made = "var f = document.createElement('form'); f.method = 'POST'; f.action = '/made'; var i = document.createElement('input'); \
                i.type = 'hidden'; i.name = 'a'; i.value = 'b c'; f.appendChild(i); document.body.appendChild(f); f.submit(); f.remove();";
    assert_eq!(sent_by_script("<p>x</p>", made).0, post("https://ex.test/made", "a=b+c"));
    // One that is not in the document goes nowhere.
    let loose = "var f = document.createElement('form'); f.action = '/x'; f.submit();";
    assert_eq!(sent_by_script("<p>x</p>", loose).0, None);
    let (sent, ..) = sent_by_script("<form id=f action='s?old=1'><input name=q value=z></form>", "document.getElementById('f').submit();");
    assert_eq!(sent, Some(nexus_js::FormData { url: "https://ex.test/dir/s?q=z".into(), body: None }));
}

#[test]
fn a_page_that_only_passes_a_form_on_sends_it_when_it_has_loaded() {
    if !vm() {
        return;
    }
    let html = format!("<body onload='document.forms[0].submit()'>{LOGIN}");
    assert_eq!(sent_by_script(&html, "1").0, post("https://ex.test/next", "t=1"));
}

#[test]
fn a_click_by_a_script_sends_the_form_with_the_button_unless_a_listener_keeps_it() {
    if !vm() {
        return;
    }
    let with_button = post("https://ex.test/next", "t=1&go=yes");
    assert_eq!(sent_by_script(LOGIN, "document.getElementById('i').click();").0, with_button);
    assert_eq!(sent_by_script(LOGIN, "document.getElementById('f').requestSubmit(document.getElementById('b'));").0, with_button);
    for ty in ["click", "submit"] {
        let keep = format!("document.addEventListener('{ty}', function (e) {{ e.preventDefault(); }}); document.getElementById('b').click();");
        assert_eq!(sent_by_script(LOGIN, &keep).0, None, "{ty}");
    }
    assert_eq!(sent_by_script(&LOGIN.replace("id=b", "id=b disabled"), "document.getElementById('b').click();").0, None);
}

#[test]
fn a_click_by_a_script_follows_links_and_toggles_boxes() {
    if !vm() {
        return;
    }
    let html = "<a id=a href=/there><b id=in>x</b></a><a id=s href=/save download>y</a><input type=checkbox id=c>\
                <input type=radio name=r id=r1 checked><input type=radio name=r id=r2>";
    let (_, mut p, mut js) = sent_by_script(html, "var changes = 0; document.addEventListener('change', function () { changes++; }); document.getElementById('in').click();");
    assert_eq!(js.take_navigation().as_deref(), Some("https://ex.test/there"));
    js.run(&mut p.doc, "document.getElementById('s').click(); document.getElementById('c').click(); document.getElementById('r2').click(); \
        document.body.setAttribute('data-n', String(changes));").unwrap();
    assert_eq!(js.take_navigation(), None, "a download is no navigation");
    let checked = |p: &Page, id| p.doc.attr(by_id(&p.doc, id), "checked").is_some();
    assert_eq!((checked(&p, "c"), checked(&p, "r1"), checked(&p, "r2")), (true, false, true));
    assert_eq!(p.doc.attr(p.doc.find_first("body").unwrap(), "data-n"), Some("2"));
    // A listener that prevents the click puts the box back.
    js.run(&mut p.doc, "document.addEventListener('click', function (e) { e.preventDefault(); }); document.getElementById('c').click(); document.getElementById('r1').click();").unwrap();
    assert_eq!((checked(&p, "c"), checked(&p, "r1"), checked(&p, "r2")), (true, false, true));
}

/// Whether the page's scripts run on an engine that can leave the page (all but the old Boa one).
fn vm() -> bool {
    std::env::var("NEXUS_ENGINE").is_ok_and(|e| e == "vm" || e == "v8")
}

#[test]
fn a_page_says_when_it_moves_on_by_itself() {
    let refresh = |content: &str| {
        let p = load(&format!("<meta http-equiv=Refresh content=\"{content}\"><p>x</p>"));
        p.refresh().map(|(after, url)| (after.as_secs(), url.map(String::from)))
    };
    let to = |s: u64, u: &str| Some((s, Some(u.to_owned())));
    assert_eq!(refresh("5; url=/a?b=1"), to(5, "https://ex.test/a?b=1"));
    assert_eq!(refresh(" 0;URL='next.html' "), to(0, "https://ex.test/dir/next.html"));
    assert_eq!(refresh("1.5, https://o.test/"), to(1, "https://o.test/"));
    assert_eq!(refresh("3"), Some((3, None)));
    assert_eq!(refresh("soon"), None);
    assert_eq!(refresh(""), None);
    // With scripts, what is in `<noscript>` does not count.
    let hidden = "<noscript><meta http-equiv=refresh content='0;url=/no'></noscript>";
    assert!(load(&format!("{hidden}<script>1</script>")).refresh().is_none());
    assert!(load(hidden).refresh().is_some());
}

#[test]
fn a_listener_that_clicks_its_element_again_does_not_go_on_for_ever() {
    if !vm() {
        return;
    }
    let again = "var n = 0, b = document.getElementById('b'); b.addEventListener('click', function () { n++; b.click(); }); b.click(); document.body.setAttribute('data-n', String(n));";
    let (sent, p, _) = sent_by_script(LOGIN, again);
    assert_eq!(p.doc.attr(p.doc.find_first("body").unwrap(), "data-n"), Some("1"));
    assert_eq!(sent, post("https://ex.test/next", "t=1&go=yes"));
}

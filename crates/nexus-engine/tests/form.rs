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

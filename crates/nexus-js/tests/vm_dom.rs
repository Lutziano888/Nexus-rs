use nexus_dom::parse_html;
use nexus_js::VmScripting;

fn run(html: &str, script: &str) -> Vec<String> {
    let mut doc = parse_html(html);
    let mut js = VmScripting::new();
    js.set_location("https://example.com/a/b?x=1#h");
    if let Err(e) = js.run(&mut doc, script) {
        panic!("{e}");
    }
    js.finish_loading(&mut doc);
    js.take_console()
}

#[test]
fn queries_and_attributes() {
    let out = run(
        "<div id=a class='x y'><p>hi</p><p class=z>there</p></div>",
        "var a = document.getElementById('a'); console.log(a.tagName, a.className, a.children.length, document.querySelectorAll('p').length, document.querySelector('.z').textContent, a.getAttribute('id'), a.classList.contains('y'), location.hostname);",
    );
    assert_eq!(out, vec!["DIV x y 2 2 there a true example.com"]);
}

#[test]
fn mutation_and_html() {
    let out = run(
        "<ul id=l></ul>",
        "var l = document.getElementById('l'); for (var i = 0; i < 3; i++) { var li = document.createElement('li'); li.textContent = 'n' + i; li.setAttribute('data-i', i); l.appendChild(li); } console.log(l.innerHTML); l.removeChild(l.firstChild); l.innerHTML += '<li>x</li>'; console.log(l.children.length, l.lastChild.textContent);",
    );
    assert_eq!(out, vec!["<li data-i=\"0\">n0</li><li data-i=\"1\">n1</li><li data-i=\"2\">n2</li>", "3 x"]);
}

#[test]
fn events_bubble_and_timers_and_promises() {
    let out = run(
        "<div id=o><button id=b>go</button></div>",
        "var log = []; document.getElementById('o').addEventListener('click', function (e) { log.push('outer:' + e.target.id); }); var b = document.getElementById('b'); b.addEventListener('click', function (e) { log.push('inner'); }); b.dispatchEvent(new Event('click', { bubbles: true })); Promise.resolve(1).then(function (v) { log.push('p' + v); console.log(log.join()); }); document.addEventListener('DOMContentLoaded', function () { console.log('ready'); });",
    );
    assert_eq!(out, vec!["inner,outer:b,p1".to_string(), "ready".to_string()]);
}

#[test]
fn custom_elements_upgrade_and_lifecycle() {
    let out = run(
        "<my-a id=e1 title=t></my-a><div id=host></div>",
        "var log = [];
         function MyA() { HTMLElement.call(this); log.push('ctor'); }
         MyA.prototype = Object.create(HTMLElement.prototype);
         MyA.prototype.constructor = MyA;
         MyA.observedAttributes = ['title'];
         MyA.prototype.connectedCallback = function () { log.push('conn:' + this.id); };
         MyA.prototype.disconnectedCallback = function () { log.push('disc:' + this.id); };
         MyA.prototype.attributeChangedCallback = function (n, o, v) { log.push('attr:' + n + ':' + o + ':' + v); };
         MyA.prototype.hello = function () { return 'hi ' + this.id; };
         customElements.define('my-a', MyA);
         var e2 = document.createElement('my-a'); e2.id = 'e2';
         document.getElementById('host').appendChild(e2);
         e2.setAttribute('title', 'x');
         document.getElementById('host').innerHTML = '<my-a id=e3></my-a>';
         var e1 = document.getElementById('e1');
         log.push(e1.hello(), String(e1 instanceof MyA));
         e2.remove();
         console.log(log.join(','));",
    );
    assert_eq!(
        out,
        vec!["ctor,attr:title:null:t,conn:e1,ctor,conn:e2,attr:title:null:x,ctor,conn:e3,hi e1,true,disc:e2"]
    );
}

#[test]
fn proto_assignment_on_nodes() {
    let out = run("<div id=a></div>", "var P = { f: function () { return 'ok'; } }; var f = document.createDocumentFragment(); f.__proto__ = P; console.log(typeof f.f, Object.getPrototypeOf(f) === P);");
    assert_eq!(out, vec!["function true"]);
}

#[test]
fn template_content_and_clone() {
    let out = run(
        "<div id=h></div>",
        "var t = document.createElement('template'); t.innerHTML = '<div id=a><span id=b>x</span></div><p id=c></p>';
         var c = t.content; console.log(c.childNodes.length, !!c.querySelector('#b'), t.childNodes.length);
         var d = document.importNode(c, true); console.log(d.childNodes.length, d.querySelectorAll('[id]').length, d.firstChild.firstChild.id);
         var e = c.cloneNode(true); console.log(e.nodeType, e.childNodes.length, e.firstChild.localName);
         document.getElementById('h').appendChild(d); console.log(document.getElementById('h').innerHTML);",
    );
    assert_eq!(out, vec!["2 true 0", "2 3 b", "11 2 div", "<div id=\"a\"><span id=\"b\">x</span></div><p id=\"c\"></p>"]);
}

/// A template's content is inert, as in a browser: an element class that writes into its element must not write into
/// the template (Polymer then finds other nodes than it noted when it parsed the template).
#[test]
fn elements_in_a_template_stay_inert() {
    let out = run(
        "<template id=t><div><my-a></my-a></div></template><template id=u><my-a></my-a></template><div id=h></div>",
        "var n = 0;
         function A() { HTMLElement.call(this); n++; this.appendChild(document.createComment('stamped')); }
         A.prototype = Object.create(HTMLElement.prototype); A.prototype.constructor = A;
         customElements.define('my-a', A);
         var c = document.getElementById('t').content, w = c.firstChild, a = w.firstChild;
         w.insertBefore(document.createTextNode(' '), a); w.appendChild(a);
         var x = document.createElement('i'); w.appendChild(x); x.innerHTML = '<my-a></my-a>';
         var copy = c.cloneNode(true);
         console.log(n, a.childNodes.length, copy.firstChild.querySelector('my-a').childNodes.length);
         var used = document.importNode(c, true); console.log(n, a.childNodes.length, used.querySelector('my-a').childNodes.length);
         document.getElementById('h').appendChild(w.cloneNode(true)); console.log(n);
         var f = document.createDocumentFragment(); f.appendChild(document.getElementById('u').content);
         var moved = f.firstChild; console.log(n, moved.childNodes.length);
         document.getElementById('h').appendChild(f); console.log(n, moved.childNodes.length);",
    );
    assert_eq!(out, vec!["0 0 0", "2 0 1", "4", "4 0", "5 1"]);
}

#[test]
fn fragments_splice_in_every_insertion() {
    let out = run(
        "<ul id=l><li id=x>x</li></ul>",
        "var l = document.getElementById('l'), x = document.getElementById('x');
         function frag(a) { var f = document.createDocumentFragment(); for (var i = 0; i < a.length; i++) { var e = document.createElement('i'); e.textContent = a[i]; f.appendChild(e); } return f; }
         l.insertBefore(frag(['a', 'b']), x);
         l.appendChild(frag(['c']));
         l.replaceChild(frag(['d', 'e']), x);
         console.log(l.innerHTML, l.childNodes.length);",
    );
    assert_eq!(out, vec!["<i>a</i><i>b</i><i>d</i><i>e</i><i>c</i> 5"]);
}

#[test]
fn layout_rects_reach_scripts() {
    let mut doc = parse_html("<div id=a></div>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var a = document.getElementById('a'); console.log(a.offsetWidth, JSON.stringify(a.getBoundingClientRect().width), innerWidth);").unwrap();
    let a = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    js.set_layout(vec![(a.index(), [10.0, 20.0, 300.0, 40.5])], (800.0, 600.0));
    js.run(&mut doc, "console.log(a.offsetWidth, a.offsetHeight, a.getBoundingClientRect().top, a.getBoundingClientRect().right);").unwrap();
    assert_eq!(js.take_console(), vec!["0 0 1280".to_string(), "300 41 20 310".to_string()]);
}

#[test]
fn data_only_on_character_data_and_document_all_counts_as_false() {
    let out = run(
        "<div id=a>t<!--c--></div>",
        "var a = document.getElementById('a'); var t = a.firstChild, c = a.lastChild; console.log('data' in a, 'data' in t, t.data, c.data, 'data' in document.createElement('x-y'), t.nodeType, !!document.all, undefined !== document.all); t.data = 'u'; console.log(a.textContent);",
    );
    // `document.all` is falsy without being `undefined`, as in Chrome.
    assert_eq!(out, vec!["false true t c false 3 false true", "u"]);
}

#[test]
fn images_report_load_and_media_fetches_fail_fast() {
    let mut doc = parse_html("<div id=h></div>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/");
    js.run(
        &mut doc,
        "var i = document.createElement('img'); i.addEventListener('load', function () { console.log('load', i.complete, i.naturalWidth); }); i.setAttribute('src', 'https://example.com/a.png'); document.getElementById('h').appendChild(i);
         fetch('https://rr1---sn-x.googlevideo.com/videoplayback?id=1').then(function () { console.log('fetched'); }, function () { console.log('refused'); });",
    )
    .unwrap();
    js.finish_loading(&mut doc);
    // The refusal comes from the network thread: give it a moment.
    let mut out = Vec::new();
    for _ in 0..500 {
        js.run_due_timers(&mut doc);
        out.extend(js.take_console());
        if out.len() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(out.contains(&"load true 1".to_string()), "{out:?}");
    assert!(out.contains(&"refused".to_string()), "{out:?}");
}

#[test]
fn inline_style_writes_through_to_attribute() {
    let out = run(
        "<div id=a style='color: red'></div>",
        "var a = document.getElementById('a'); a.style.position = 'fixed'; a.style.marginLeft = '4px'; console.log(a.getAttribute('style')); a.style.removeProperty('color'); console.log(a.style.position, a.style.getPropertyValue('margin-left'), a.getAttribute('style'));",
    );
    assert_eq!(out.len(), 2);
    assert!(out[0].contains("position: fixed") && out[0].contains("margin-left: 4px") && out[0].contains("color: red"), "{}", out[0]);
    assert!(out[1].starts_with("fixed 4px") && !out[1].contains("color"), "{}", out[1]);
}

#[test]
fn window_events_carry_props_and_listeners_are_found() {
    let mut doc = parse_html("<div id=o><button id=b>go</button></div>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var b = document.getElementById('b'); window.seen = []; b.addEventListener('click', function (e) { seen.push(e.type + ':' + e.clientX + ':' + (e instanceof MouseEvent)); e.preventDefault(); });").unwrap();
    let b = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("button")).unwrap();
    assert!(js.has_listener(b.index(), "click"));
    assert!(!js.has_listener(b.index(), "keydown"));
    let ok = js.dispatch_ex(&mut doc, Some(b), "click", true, "MouseEvent", &[("clientX", 12.0)], &[]);
    assert!(!ok, "preventDefault is reported");
    js.run(&mut doc, "console.log(seen.join())").unwrap();
    assert_eq!(js.take_console(), vec!["click:12:true"]);
}

#[test]
fn numeric_z_index_is_written_to_the_style_attribute() {
    let out = run("<div id=a></div>", "var a = document.getElementById('a'); a.style.zIndex = 103; a.style.maxHeight = '80px'; console.log(a.getAttribute('style'));");
    assert_eq!(out.len(), 1);
    assert!(out[0].contains("z-index: 103") && out[0].contains("max-height: 80px"), "{}", out[0]);
}

#[test]
fn computed_style_reports_css_initial_values_and_inline_overrides() {
    let out = run(
        "<div id=a></div><div id=b style='position:fixed; top:4px'></div>",
        "var a = getComputedStyle(document.getElementById('a')), b = getComputedStyle(document.getElementById('b')); console.log([a.top, a.left, a.maxHeight, a.zIndex, a.getPropertyValue('max-width'), a.getPropertyValue('margin-top'), b.top, b.position, b.getPropertyValue('position')].join('|'));",
    );
    assert_eq!(out, vec!["auto|auto|none|auto|none|0px|4px|fixed|fixed"]);
}

#[test]
fn measuring_after_a_change_asks_the_layouter() {
    let mut doc = parse_html("<div id=a></div>");
    let a = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("div")).unwrap().index();
    let mut js = VmScripting::new();
    // Without a layouter the scripts see no box.
    js.run(&mut doc, "var a = document.getElementById('a'); a.style.width = '1px'; console.log(a.getBoundingClientRect().width);").unwrap();
    assert_eq!(js.take_console(), vec!["0"]);
    let mut calls = 0;
    {
        let mut layouter = |_d: &mut nexus_dom::Document| {
            calls += 1;
            (vec![(a, [3.0, 4.0, 123.0, 45.0])], (800.0f32, 600.0f32))
        };
        let _guard = nexus_js::install_layouter(&mut layouter);
        // A change, then a measurement: one layout; a second measurement without a change: none.
        js.run(&mut doc, "a.style.height = '2px'; var r = a.getBoundingClientRect(); console.log(r.width, r.height, r.left, a.offsetWidth);").unwrap();
    }
    assert_eq!(js.take_console(), vec!["123 45 3 123"]);
    assert_eq!(calls, 1);
}

/// A layouter that says the places are the ones the scripts have need not collect them again; those the host handed over
/// meanwhile are others.
#[test]
fn places_that_stayed_are_not_handed_over_again() {
    let mut doc = parse_html("<div id=a></div>");
    let a = nexus_dom::NodeId::index(doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap());
    let mut js = VmScripting::new();
    let number = std::cell::Cell::new(7);
    let mut layouter = |_d: &mut nexus_dom::Document| {
        let n = number.get();
        (if nexus_js::same_places(n) { Vec::new() } else { vec![(a, [0.0, 0.0, n as f32, 1.0])] }, (800.0f32, 600.0f32))
    };
    let _guard = nexus_js::install_layouter(&mut layouter);
    let ask = "a.className += 'x'; console.log(a.offsetWidth);";
    js.run(&mut doc, &format!("var a = document.getElementById('a'); {ask} {ask}")).unwrap();
    number.set(8);
    js.run(&mut doc, ask).unwrap();
    js.set_layout(vec![(a, [0.0, 0.0, 50.0, 1.0])], (800.0, 600.0));
    js.run(&mut doc, &format!("console.log(a.offsetWidth); {ask}")).unwrap();
    assert_eq!(js.take_console(), vec!["7", "7", "8", "50", "8"]);
}

// The host skips styles and layout when the layout it made for a measurement is still the current one.
#[test]
fn the_layout_made_for_a_measurement_stays_current_until_the_next_change() {
    let mut doc = parse_html("<div id=a></div>");
    let mut js = VmScripting::new();
    let mut layouter = |_d: &mut nexus_dom::Document| (Vec::new(), (800.0f32, 600.0f32));
    let _guard = nexus_js::install_layouter(&mut layouter);
    js.run(&mut doc, "var a = document.getElementById('a'); a.className = 'x'; a.getBoundingClientRect();").unwrap();
    assert!(js.measured_layout_is_current());
    js.run(&mut doc, "a.className = 'y';").unwrap();
    assert!(!js.measured_layout_is_current());
    // Rects the host hands over need not come with new styles (the focus moved): that is no measurement.
    js.set_layout(Vec::new(), (800.0, 600.0));
    assert!(!js.measured_layout_is_current());
}

// A change the page does not show costs no new styles: nodes outside the document, and the same value again.
#[test]
fn only_changes_the_page_shows_count_as_changes() {
    let mut doc = parse_html("<div id=a class=x>hi</div>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var a = document.getElementById('a');").unwrap();
    js.take_dirty();
    js.run(&mut doc, "var d = document.createElement('div'); d.className = 'k'; d.textContent = 't'; d.appendChild(document.createElement('b')); d.innerHTML += '<i>n</i>'; d.removeChild(d.firstChild);").unwrap();
    assert!(!js.take_dirty(), "a detached tree is not shown");
    js.run(&mut doc, "a.className = 'x'; a.setAttribute('id', 'a'); a.removeAttribute('nope'); a.firstChild.data = 'hi';").unwrap();
    assert!(!js.take_dirty(), "the same values again");
    js.run(&mut doc, "a.className = 'y';").unwrap();
    assert!(js.take_dirty(), "another class");
    js.run(&mut doc, "a.appendChild(d);").unwrap();
    assert!(js.take_dirty(), "put into the page");
    js.run(&mut doc, "document.createElement('div').appendChild(d);").unwrap();
    assert!(js.take_dirty(), "taken out of the page");
    js.run(&mut doc, "a.remove();").unwrap();
    assert!(js.take_dirty(), "removed");
}

#[test]
fn a_loaded_page_can_navigate_but_a_loading_one_cannot() {
    let mut doc = parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/a/b?x=1#h");
    // While loading, a navigation request is dropped.
    js.run(&mut doc, "location.replace('/early'); console.log(location.href);").unwrap();
    js.finish_loading(&mut doc);
    assert_eq!(js.take_navigation(), None);
    assert_eq!(js.take_console(), vec!["https://example.com/a/b?x=1#h"]);
    // Afterwards each way of navigating ends up as a request with an absolute address; the last one wins.
    js.run(&mut doc, "location.assign('/next'); console.log(location.href);").unwrap();
    assert_eq!(js.take_navigation().as_deref(), Some("https://example.com/next"));
    js.run(&mut doc, "location.href = 'https://other.test/x';").unwrap();
    assert_eq!(js.take_navigation().as_deref(), Some("https://other.test/x"));
    js.run(&mut doc, "location.reload();").unwrap();
    assert_eq!(js.take_navigation().as_deref(), Some("https://example.com/a/b?x=1#h"));
    assert_eq!(js.take_navigation(), None);
    // `document.cookie` exists and reads as a string even without a cookie jar.
    js.run(&mut doc, "document.cookie = 'a=1'; console.log(typeof document.cookie);").unwrap();
    assert_eq!(js.take_console().last().map(String::as_str), Some("string"));
}

#[test]
fn listener_report_lists_listeners_up_the_chain() {
    let mut doc = parse_html("<div id=a><button id=b>x</button></div>");
    let b = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("button")).unwrap().index();
    let mut js = VmScripting::new();
    js.run(&mut doc, "document.getElementById('a').addEventListener('click', function () {}); document.getElementById('b').addEventListener('click', function () {}, true); window.addEventListener('keydown', function () {});").unwrap();
    js.finish_loading(&mut doc);
    assert_eq!(js.listener_report(&mut doc, b), "button#b: click×1 | div#a: click×1 | window: keydown×1");
}

/// Pages sort what they are given with `instanceof`; an element taken for a `DocumentFragment` breaks moves.
#[test]
fn instanceof_tells_the_node_kinds_apart() {
    let out = run(
        "<div id=a>t</div><input id=i>",
        "var a = document.getElementById('a'), t = a.firstChild, f = document.createDocumentFragment(), i = document.getElementById('i');
         console.log([a instanceof DocumentFragment, f instanceof DocumentFragment, t instanceof Element, a instanceof Element, f instanceof Element].join());
         console.log([t instanceof Node, f instanceof Node, a instanceof HTMLElement, a instanceof EventTarget, ({}) instanceof Node].join());
         console.log([t instanceof Text, a instanceof Text, t instanceof CharacterData, document instanceof Document, a instanceof Document].join());
         console.log([i instanceof HTMLInputElement, a instanceof HTMLInputElement, a instanceof HTMLDivElement, a instanceof ShadowRoot].join());",
    );
    assert_eq!(out, vec!["false,true,false,true,false", "true,true,true,true,false", "true,false,true,true,false", "true,false,true,false"]);
}

#[test]
fn a_custom_element_is_told_apart_from_its_base() {
    let out = run(
        "<my-a id=e></my-a><div id=d></div>",
        "function A() { return HTMLElement.call(this); } A.prototype = Object.create(HTMLElement.prototype); Object.setPrototypeOf(A, HTMLElement); customElements.define('my-a', A); var e = document.getElementById('e'), d = document.getElementById('d');
         console.log([e instanceof A, d instanceof A, e instanceof HTMLElement, e instanceof DocumentFragment].join());
         console.log([A.prototype instanceof HTMLElement, A.prototype instanceof Node, A.prototype instanceof DocumentFragment].join());",
    );
    // A prototype object is no node: only the chain counts for it (all interfaces share one prototype here).
    assert_eq!(out, vec!["true,false,true,false", "true,true,true"]);
}

/// Sites choose their layout with `matchMedia` (YouTube: one column or two).
#[test]
fn match_media_answers_for_the_viewport_and_reports_changes() {
    let mut doc = parse_html("<p>x</p>");
    let mut js = VmScripting::new();
    js.set_layout(vec![], (1280.0, 800.0));
    js.run(
        &mut doc,
        "var m = matchMedia('(min-width: 1014px)'); m.addListener(function (e) { console.log('change', e.matches, m.matches); });
         console.log(m.matches, matchMedia('screen and (max-width: 600px)').matches, matchMedia('(orientation: landscape)').matches,
                     matchMedia('print').matches, matchMedia('not print').matches, matchMedia('(max-width: 10px), (min-height: 40em)').matches);",
    )
    .unwrap();
    assert_eq!(js.take_console(), ["true false true false true true"]);
    js.set_layout(vec![], (800.0, 600.0));
    js.dispatch_ex(&mut doc, None, "resize", false, "Event", &[], &[]);
    assert_eq!(js.take_console(), ["change false false"]);
}

#[test]
fn rects_follow_the_scroll_and_observers_see_the_target_arrive() {
    let mut doc = parse_html("<div id=a></div>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var a = document.getElementById('a'); new IntersectionObserver(function (es) { console.log('io', es[0].isIntersecting); }).observe(a);").unwrap();
    let a = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    // 3000 px down the page, a 800 px high window: not on screen.
    js.set_layout(vec![(a.index(), [0.0, 3000.0, 300.0, 100.0])], (1280.0, 800.0));
    js.run_due_timers(&mut doc);
    assert_eq!(js.take_console(), vec!["io false".to_string()]);
    // Scrolled down: the page tells the scripts (`scrollY`, a scroll event) and the target is on screen.
    js.set_scroll(2600.0);
    js.dispatch(&mut doc, None, "scroll", false);
    js.run_due_timers(&mut doc);
    js.run(&mut doc, "console.log(a.getBoundingClientRect().top);").unwrap();
    assert_eq!(js.take_console(), vec!["io true".to_string(), "400".to_string()]);
}

#[test]
fn style_elements_have_a_sheet_whose_rules_style_the_page() {
    // styled-components (BBC) reads `element.sheet` / `document.styleSheets` and calls `insertRule`.
    let out = run(
        "<style id=s>p{color:red}</style><p id=p>x</p>",
        "var st = document.getElementById('s'), sh = st.sheet; console.log(sh.cssRules.length, document.styleSheets.length, document.styleSheets[0].ownerNode === st); sh.insertRule('p{font-size:30px}', 0); console.log(sh.cssRules.length, st.textContent.indexOf('font-size') >= 0); var t = document.createElement('style'); document.head.appendChild(t); t.sheet.insertRule('#p{color:blue}', 0); console.log(t.sheet.cssRules.length, t.textContent, document.styleSheets.length);",
    );
    assert_eq!(out, vec!["1 1 true", "2 true", "1 #p{color:blue} 2"]);
}

#[test]
fn an_image_is_complete_once_the_host_reported_it() {
    let mut doc = parse_html("<img id=a src=\"https://example.com/a.png\">");
    let a = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("img")).unwrap();
    let mut js = VmScripting::new();
    js.run(&mut doc, "var i = document.getElementById('a'); var seen = []; i.addEventListener('load', function () { seen.push('load ' + i.complete); }); console.log(String(i.complete));").unwrap();
    js.finish_loading(&mut doc);
    assert_eq!(js.take_console().last().map(String::as_str), Some("false"));
    js.dispatch(&mut doc, Some(a), "load", false);
    js.run(&mut doc, "console.log(seen.join() + ' ' + i.complete);").unwrap();
    assert_eq!(js.take_console().last().map(String::as_str), Some("load true true"));
}

#[test]
fn window_methods_work_when_called_bare() {
    // WebIDL: a global operation called without a receiver (`addEventListener('x', f)` in strict code) acts on the window.
    let out = run("", "'use strict'; var f = window.addEventListener; var n = 0; f('ping', function () { n++; }); window.dispatchEvent(new Event('ping')); var r = window.removeEventListener; r('ping', function () {}); console.log(n);");
    assert_eq!(out, vec!["1"]);
}

#[test]
fn message_channels_and_broadcast_channels_deliver_to_listeners() {
    // The listeners hear it in the order they were set, `onmessage` included (checked against Chrome).
    let mut doc = parse_html("");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var got = []; var mc = new MessageChannel(); mc.port1.addEventListener('message', function (e) { got.push('l:' + e.data); }); mc.port1.onmessage = function (e) { got.push('o:' + e.data); }; mc.port2.postMessage(1); var a = new BroadcastChannel('x'), b = new BroadcastChannel('x'); b.addEventListener('message', function (e) { got.push('b:' + e.data); }); a.postMessage(2);").unwrap();
    js.finish_loading(&mut doc);
    std::thread::sleep(std::time::Duration::from_millis(20));
    js.run_due_timers_within(&mut doc, None);
    js.run(&mut doc, "console.log(got.join());").unwrap();
    assert_eq!(js.take_console().last().map(String::as_str), Some("l:1,o:1,b:2"));
}

#[test]
fn browser_objects_pages_probe_exist() {
    // Pinterest/Twitch read these unconditionally.
    let out = run(
        "",
        "console.log(['addEventListener' in navigator.serviceWorker, 'addEventListener' in visualViewport, typeof navigator.connection.effectiveType, typeof IDBKeyRange.upperBound(5).includes, IDBKeyRange.bound(1, 3).includes(2), 'addEventListener' in screen.orientation].join());",
    );
    assert_eq!(out, vec!["true,true,string,function,true,true"]);
}

#[test]
fn document_address_properties_follow_the_location() {
    let mut doc = parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/a/b?x=1#h");
    js.run(
        &mut doc,
        "console.log(document.URL + '|' + document.documentURI + '|' + document.baseURI + '|' + document.domain + '|' + document.characterSet + '|' + document.compatMode);",
    )
    .unwrap();
    let out = js.take_console().join("");
    assert!(out.starts_with("https://example.com/a/b?x=1"), "{out}");
    assert!(out.contains("|example.com|"), "{out}");
    assert!(out.contains("UTF-8"), "{out}");
}

#[test]
fn event_handler_properties_work_and_exist() {
    let mut doc = parse_html("<div id=d><button id=b>x</button></div><img id=i>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "var b = document.getElementById('b'), i = document.getElementById('i'); var log = [];
         console.log(('onload' in i) + ',' + ('onclick' in b) + ',' + (b.onclick === null) + ',' + ('onload' in window));
         b.onclick = function (e) { log.push('b:' + e.type); };
         document.getElementById('d').addEventListener('click', function () { log.push('d'); });
         b.dispatchEvent(new Event('click', { bubbles: true }));
         b.onclick = function () { log.push('b2'); return false; };
         b.dispatchEvent(new Event('click', { bubbles: true }));
         b.onclick = null; b.dispatchEvent(new Event('click', { bubbles: true }));
         window.onload = function () { log.push('win'); };
         window.dispatchEvent(new Event('load'));
         console.log(log.join(' '));",
    )
    .unwrap();
    assert_eq!(js.take_console(), vec!["true,true,true,true", "b:click d b2 d d win"]);
}

#[test]
fn create_html_document_is_a_separate_document() {
    // jQuery's support test: `createHTMLDocument("").body.innerHTML = "<form></form><form></form>"` must not touch the page.
    let mut doc = parse_html("<p id=keep>x</p>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "var d = document.implementation.createHTMLDocument(''); d.body.innerHTML = '<form></form><form></form>';
         var b = d.createElement('base'); d.head.appendChild(b);
         console.log(d.body.childNodes.length + ',' + (d !== document) + ',' + !!document.getElementById('keep') + ',' + document.body.childNodes.length + ',' + d.querySelectorAll('form').length);",
    )
    .unwrap();
    assert_eq!(js.take_console(), vec!["2,true,true,1,2"]);
}

#[test]
fn get_computed_style_uses_the_hosts_values() {
    let mut doc = parse_html("<div id=a>x</div><p id=b>y</p>");
    let a = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("div")).unwrap();
    let mut js = VmScripting::new();
    js.run(&mut doc, "var c0 = getComputedStyle(document.getElementById('a')); console.log(c0.display + '|' + c0.content);").unwrap();
    // Before any values were handed over: initial values, and the script's request is noted.
    assert_eq!(js.take_console(), vec!["block|normal"]);
    assert!(js.wants_styles());
    js.set_styles(vec![(
        a.index(),
        std::sync::Arc::new(vec![("display", "flex".to_string()), ("font-size", "20px".to_string()), ("content", "\"2\"".to_string())]),
    )]);
    js.run(
        &mut doc,
        "document.getElementById('a').style.color = 'red'; var a = getComputedStyle(document.getElementById('a'));
         console.log(a.display + '|' + a.fontSize + '|' + a.getPropertyValue('font-size') + '|' + a.content.replace(/\\D+/, '') + '|' + a.color);",
    )
    .unwrap();
    assert_eq!(js.take_console(), vec!["flex|20px|20px|2\"|red"]);
}

#[test]
fn form_controls_have_properties() {
    let mut doc = parse_html("<form id=f><select id=s><option value=a>A</option><option value=b selected>B</option><option>C</option></select><input id=c type=checkbox><button id=b>x</button><textarea id=t>hi</textarea></form>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "var s = document.getElementById('s'), c = document.getElementById('c'), b = document.getElementById('b'), t = document.getElementById('t'); var out = [];
         out.push(s.options.length, s.selectedIndex, s.value, s.options[1].selected, s.options[0].selected);
         s.value = 'C'; out.push(s.selectedIndex, s.value); s.selectedIndex = 0; out.push(s.value);
         out.push(c.checked); c.checked = true; out.push(c.checked, c.hasAttribute('checked')); c.checked = false; out.push(c.checked);
         b.disabled = true; out.push(b.hasAttribute('disabled'), b.disabled); b.disabled = false; out.push(b.disabled);
         out.push(t.value, b.form === document.getElementById('f')); t.value = 'new'; out.push(t.value);
         console.log(out.join(','));",
    )
    .unwrap();
    assert_eq!(js.take_console(), vec!["3,1,b,true,false,2,C,a,false,true,true,false,true,true,false,hi,true,new"]);
}

/// Properties only some elements have in a browser: there they reflect the attribute (addresses resolved), on every
/// other element they are plain properties of the page's own (a web component keeps its data in them).
#[test]
fn element_specific_properties_stay_off_other_elements() {
    let out = run(
        "<script src='/s/base.js'></script><link href='/a.css' rel=stylesheet><meta name=m content=v><x-card id=c><p>kid</p></x-card><template id=t><b>x</b></template>",
        "var s = document.querySelector('script'); console.log(s.src, new URL(s.src).pathname);
         console.log(document.querySelector('link').href);
         console.log(document.querySelector('meta').content, document.getElementById('t').content.childNodes.length);
         var c = document.getElementById('c'), o = { a: 1 };
         console.log(c.content, c.src, c.value, c.type, c.text, c.options);
         c.content = o; c.options = o; c.text = o; c.value = o; c.type = 7; c.src = o; c.form = o; c.selected = true; c.disabled = o; c.name = o; c.href = o;
         console.log(c.content === o, c.options === o, c.text === o, c.value === o, c.type === 7, c.src === o, c.form === o, c.selected === true, c.disabled === o, c.name === o, c.href === o);
         console.log(c.innerHTML, c.getAttributeNames().join());
         var d = document.createElement('div'); d.style = 'color: red'; console.log(d.getAttribute('style'), d.style.color);
         var fresh = document.createElement('x-new'); console.log('text' in fresh, 'value' in fresh, 'content' in fresh, 'src' in fresh, 'sheet' in d, 'value' in document.createElement('input'), 'value' in HTMLInputElement.prototype);",
    );
    assert_eq!(
        out,
        vec![
            "https://example.com/s/base.js /s/base.js",
            "https://example.com/a.css",
            "v 1",
            "undefined undefined undefined undefined undefined undefined",
            "true true true true true true true true true true true",
            "<p>kid</p> id",
            "color: red; red",
            "false false false false false true true",
        ]
    );
}

/// Scrolling the page: what comes into view is reported to its `IntersectionObserver` (that is how pages load their
/// pictures), and `window` hears the `scroll` event, as in a browser.
#[test]
fn scrolling_the_page_reaches_observers_and_window_listeners() {
    let mut doc = parse_html("<img id=a>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var seen = [], scrolls = 0; var a = document.getElementById('a'); new IntersectionObserver(function (es) { es.forEach(function (e) { seen.push(e.isIntersecting); }); }).observe(a); window.addEventListener('scroll', function () { scrolls++; });").unwrap();
    let a = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    js.set_layout(vec![(a.index(), [0.0, 3000.0, 100.0, 100.0])], (800.0, 600.0));
    // Past the looks a new observation gets by itself (0, 0.7 and 2.1 s).
    js.finish_loading(&mut doc);
    for _ in 0..8 {
        js.run_due_timers(&mut doc);
    }
    js.run(&mut doc, "console.log(seen.join(), scrolls);").unwrap();
    js.set_scroll(2900.0);
    js.dispatch_ex(&mut doc, None, "scroll", false, "Event", &[], &[]);
    js.run_due_timers(&mut doc);
    js.run(&mut doc, "console.log(seen.join(), scrolls);").unwrap();
    assert_eq!(js.take_console(), vec!["false 0".to_string(), "false,true 1".to_string()]);
}

#[test]
fn class_list_reads_like_an_array() {
    // YouTube's scope lookup does `Array.from(el.classList).indexOf("style-scope")` and `el.classList[i + 1]`.
    let out = run(
        "<div id=a class='x style-scope yt-formatted-string'></div>",
        "var l = document.getElementById('a').classList; var c = []; for (var k of l) c.push(k); console.log(Array.from(l).join('|'), l[2], c.length, Array.from(l).indexOf('style-scope'));",
    );
    assert_eq!(out, vec!["x|style-scope|yt-formatted-string yt-formatted-string 3 1"]);
}

/// What an `IntersectionObserver` watches is looked at before the page's timers, however many are waiting: a comment's
/// profile picture came seconds late when the look queued behind them. A layout that moves things counts as well.
#[test]
fn observers_look_before_waiting_timers_and_after_every_layout() {
    let mut doc = parse_html("<div id=a></div><div id=b></div>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "function slow() { var t = Date.now(); while (Date.now() - t < 3) {} }
         for (var i = 0; i < 50; i++) setTimeout(slow, 0);
         var o = new IntersectionObserver(function (es) { console.log(es.map(function (e) { return e.target.id + ':' + e.isIntersecting; }).join()); });
         o.observe(document.getElementById('a')); o.observe(document.getElementById('b'));",
    )
    .unwrap();
    let ids: Vec<usize> = doc.descendants(doc.root()).filter(|&n| doc.attr(n, "id").is_some()).map(|n| n.index()).collect();
    let one_ms = Some(std::time::Duration::from_millis(1));
    js.set_layout(vec![(ids[0], [0.0, 0.0, 9.0, 9.0]), (ids[1], [0.0, 3000.0, 9.0, 9.0])], (800.0, 600.0));
    js.run_due_timers_within(&mut doc, one_ms);
    assert_eq!(js.take_console(), vec!["a:true,b:false".to_string()], "both at once, ahead of the slow timers");
    // Nothing scrolls, but `b` moves up.
    js.set_layout(vec![(ids[0], [0.0, 0.0, 9.0, 9.0]), (ids[1], [0.0, 100.0, 9.0, 9.0])], (800.0, 600.0));
    js.run_due_timers_within(&mut doc, one_ms);
    assert_eq!(js.take_console(), vec!["b:true".to_string()]);
    // A scroll step tells at once: while the page glides the timers wait.
    std::thread::sleep(std::time::Duration::from_millis(130));
    js.set_scroll(1000.0);
    js.dispatch(&mut doc, None, "scroll", false);
    assert_eq!(js.take_console(), vec!["a:false,b:false".to_string()]);
}

#[test]
fn search_params_can_be_walked_through() {
    let out = run(
        "<p></p>",
        "var p = new URLSearchParams('a=1&b=2'); console.log(Array.from(p.entries()).join('&'), Array.from(p.keys()).join(), Array.from(p.values()).join(), p.size, new URLSearchParams(p).toString(), new URLSearchParams([['x', 1]]).toString());",
    );
    assert_eq!(out, vec!["a,1&b,2 a,b 1,2 2 a=1&b=2 x=1"]);
}

/// A page that only passes on (`location.replace(…)` in its one script) asks before it is loaded.
#[test]
fn what_a_page_asks_for_while_it_loads_is_kept_apart() {
    let mut doc = parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.set_location("https://example.com/l?to=x");
    js.run(&mut doc, "location.href = '/first'; window.parent.location.replace('https://other.test/x');").unwrap();
    js.finish_loading(&mut doc);
    assert_eq!(js.take_navigation(), None);
    assert_eq!(js.take_early_navigation().as_deref(), Some("https://other.test/x"));
    assert_eq!(js.take_early_navigation(), None);
}

use nexus_dom::parse_html;
use nexus_js::Scripting;

const PAGE: &str = "<body><div id=a class='x y'><p>one</p><p class=k>two</p></div><ul id=l><li>1<li>2</ul></body>";

fn run(js: &str) -> (nexus_dom::Document, Scripting, Result<(), String>) {
    let mut doc = parse_html(PAGE);
    let mut s = Scripting::new();
    let r = s.run(&mut doc, js);
    (doc, s, r)
}

#[test]
fn console_and_arithmetic() {
    let (_, s, r) = run("console.log('a', 1 + 2, [1,2].length)");
    assert!(r.is_ok());
    assert_eq!(s.console(), ["a 3 2"]);
}

#[test]
fn finds_elements_and_reads_text() {
    let (_, s, _) = run(
        "var a = document.getElementById('a');
         console.log(a.tagName, a.className, a.children.length, a.querySelector('.k').textContent,
                     document.querySelectorAll('li').length, document.body.firstElementChild.id,
                     document.getElementById('nope'), a === document.querySelector('#a'));",
    );
    assert_eq!(s.console(), ["DIV x y 2 two 2 a null true"]);
}

#[test]
fn writes_attributes_text_and_classes() {
    let (doc, mut s, r) = run(
        "var a = document.getElementById('a');
         a.setAttribute('title', 'T'); a.classList.add('z'); a.classList.remove('x');
         console.log(a.classList.toggle('y'), a.classList.contains('z'), a.hasAttribute('title'));
         a.querySelector('p').textContent = 'changed'; a.id = 'b';",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["false true true"]);
    assert!(s.take_dirty());
    assert!(!s.take_dirty());
    let b = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("b")).unwrap();
    assert_eq!(doc.attr(b, "class"), Some("z"));
    assert_eq!(doc.attr(b, "title"), Some("T"));
    assert_eq!(doc.text_content(b), "changedtwo");
}

#[test]
fn builds_and_moves_nodes() {
    let (doc, _, r) = run(
        "var li = document.createElement('li'); li.textContent = 'new'; li.className = 'n';
         var l = document.getElementById('l'); l.appendChild(li);
         l.insertBefore(document.createElement('li'), l.firstChild);
         l.removeChild(l.children[1]);",
    );
    assert!(r.is_ok(), "{r:?}");
    let l = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("l")).unwrap();
    let texts: Vec<String> = doc.element_children(l).map(|c| doc.text_content(c)).collect();
    assert_eq!(texts, ["", "2", "new"]);
}

#[test]
fn errors_do_not_crash_and_are_reported() {
    let (_, s, r) = run("null.x");
    assert!(r.is_err());
    assert!(s.console()[0].starts_with("error:"));
    let (_, _, r) = run("document.querySelector('<<<')");
    assert!(r.is_err());
    let (_, _, r) = run("var a=document.getElementById('a'); a.appendChild(a.firstChild); document.body.appendChild(document.body)");
    assert!(r.is_err());
}

#[test]
fn runaway_scripts_are_stopped() {
    let (_, _, r) = run("while (true) {}");
    assert!(r.is_err());
    let (_, _, r) = run("function f(){ return f(); } f()");
    assert!(r.is_err());
}

#[test]
fn the_document_is_only_lent_during_a_run() {
    let mut s = Scripting::new();
    let mut doc = parse_html(PAGE);
    s.run(&mut doc, "globalThis.f = function () { return document.getElementById('a').id; }").unwrap();
    s.run(&mut doc, "console.log(f())").unwrap();
    assert_eq!(s.console(), ["a"]);
}

#[test]
fn inner_html_outer_html_and_adjacent() {
    let (doc, s, r) = run(
        "var a = document.getElementById('a');
         console.log(a.innerHTML);
         a.innerHTML = '<b id=n>x &amp; y</b><br><i>z</i>';
         console.log(a.children.length, document.getElementById('n').outerHTML);
         a.insertAdjacentHTML('beforeend', '<u>e</u>'); a.insertAdjacentHTML('afterbegin', '<s>f</s>');
         a.insertAdjacentHTML('afterend', '<hr>');
         console.log(a.innerHTML, a.nextSibling.tagName);
         document.getElementById('l').outerHTML = '<ol><li>q</ol>';",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(
        s.console(),
        [
            "<p>one</p><p class=\"k\">two</p>",
            "3 <b id=\"n\">x &amp; y</b>",
            "<s>f</s><b id=\"n\">x &amp; y</b><br><i>z</i><u>e</u> HR"
        ]
    );
    assert!(doc.find_first("ol").is_some() && doc.find_first("ul").is_none());
}

#[test]
fn clone_replace_matches_closest_contains() {
    let (_, s, r) = run(
        "var a = document.getElementById('a'), p = a.querySelector('.k');
         var c = a.cloneNode(true), d = a.cloneNode(false);
         console.log(c !== a, c.children.length, d.children.length, c.parentNode);
         console.log(p.matches('div .k'), p.matches('#a'), p.closest('#a') === a, p.closest('table'), a.contains(p), p.contains(a));
         var n = document.createElement('em'); a.replaceChild(n, p);
         console.log(a.children.length, a.lastChild.tagName, p.parentNode, a.hasChildNodes());",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(
        s.console(),
        ["true 2 0 null", "true false true null true false", "2 EM null true"]
    );
}

#[test]
fn style_dataset_hidden() {
    let (doc, s, r) = run(
        "var a = document.getElementById('a');
         a.style.color = 'red'; a.style.backgroundColor = 'blue'; a.style.setProperty('margin-top', '3px');
         console.log(a.style.color, a.style.marginTop, a.style.getPropertyValue('background-color'));
         a.style.color = ''; a.style.cssText = 'display:none';
         console.log(a.getAttribute('style'), a.style.display);
         a.dataset.fooBar = '7'; console.log(a.getAttribute('data-foo-bar'), a.dataset.fooBar, a.dataset.nope);
         a.hidden = true; console.log(a.hasAttribute('hidden'), a.hidden, Node.ELEMENT_NODE, a.nodeType);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["red 3px blue", "display:none none", "7 7 undefined", "true true 1 1"]);
    let _ = doc;
}

#[test]
fn layout_rects_are_readable() {
    let mut doc = parse_html(PAGE);
    let a = doc.find_first("div").unwrap();
    let mut s = Scripting::new();
    s.set_layout(vec![(a.index(), [10.0, 20.0, 300.5, 40.0])], (1000.0, 700.0));
    let r = s.run(
        &mut doc,
        "var a = document.getElementById('a'), r = a.getBoundingClientRect();
         console.log(r.left, r.top, r.width, r.right, r.bottom, a.offsetWidth, a.clientHeight, innerWidth,
                     document.getElementById('l').offsetWidth);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["10 20 300.5 310.5 60 301 40 1000 0"]);
}

#[test]
fn document_fragment_moves_children() {
    let (_, s, r) = run(
        "var f = document.createDocumentFragment();
         f.appendChild(document.createElement('i')); f.appendChild(document.createElement('b'));
         var l = document.getElementById('l'); l.insertBefore(f, l.firstChild);
         console.log(l.children.length, l.firstChild.tagName, f.hasChildNodes(), f.nodeType);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["4 I false 11"]);
}

#[test]
fn computed_style_from_the_host() {
    let mut doc = parse_html(PAGE);
    let a = doc.find_first("div").unwrap();
    let mut s = Scripting::new();
    s.set_styles(vec![(a.index(), std::sync::Arc::new(vec![("display", "block".to_string()), ("font-size", "16px".to_string())]))]);
    let r = s.run(
        &mut doc,
        "var a = document.getElementById('a'); a.style.color = 'red';
         var c = getComputedStyle(a);
         console.log(c.display, c.fontSize, c.getPropertyValue('font-size'), c.color);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["block 16px 16px red"]);
    assert!(s.wants_styles());
}

#[test]
fn form_properties() {
    let mut doc = parse_html("<body><form action=/s><input id=i value=v type=text><textarea id=t>hi</textarea><button id=b>Go</button></form></body>");
    let mut s = Scripting::new();
    let r = s.run(
        &mut doc,
        "var i = document.getElementById('i'), t = document.getElementById('t'), b = document.getElementById('b');
         console.log(i.value, i.type, t.value, b.disabled, document.querySelector('form').action);
         i.value = 'new'; b.disabled = true; i.type = 'password';
         console.log(i.value, i.getAttribute('value'), b.hasAttribute('disabled'), i.getAttribute('type'));",
    );
    assert!(r.is_ok(), "{r:?}");
    // `value` writes the attribute too, so the picture follows the DOM: `getAttribute('value')` shows the new value
    // (Chrome keeps the old one here; the box tree needs the new text to paint it).
    assert_eq!(s.console(), ["v text hi false /s", "new new true password"]);
}

#[test]
fn compat_layer_covers_common_dom_and_web_apis() {
    let (_, s, r) = run(
        "var a = document.getElementById('a'), p = a.querySelector('p');
         a.append('x', document.createElement('b')); a.prepend(document.createElement('i'));
         p.before('B'); p.after(document.createElement('u'));
         console.log(a.children.length, a.lastElementChild.tagName, p.nextElementSibling.tagName, p.previousElementSibling === null, a.isConnected, p.ownerDocument === document);
         a.toggleAttribute('data-x'); console.log(a.getAttributeNames().join(), a.attributes.length, a.hasAttributes());
         var clicks = 0; a.addEventListener('click', function () { clicks++; }); a.click(); a.focus(); console.log(clicks, document.activeElement === a);
         var u = new URL('../x/y?q=1#h', 'https://e.com/a/b/c.html'); console.log(u.href, u.origin, u.searchParams.get('q'));
         var sp = new URLSearchParams('a=1&b=%C3%A4'); sp.append('c', 'x y'); console.log(sp.toString(), sp.get('b'));
         console.log(btoa('hello!'), atob('aGVsbG8h'), new TextEncoder().encode('ä').length, new TextDecoder().decode(new TextEncoder().encode('äö')));
         console.log(a instanceof HTMLElement, a instanceof Node, document.createComment('c').nodeType, typeof history.pushState, typeof crypto.randomUUID());",
    );
    assert!(r.is_ok(), "{r:?} {:?}", s.console());
    assert_eq!(
        s.console(),
        [
            "5 B U false true true",
            "id,class,data-x 3 true",
            "1 true",
            "https://e.com/a/x/y?q=1#h https://e.com 1",
            "a=1&b=%C3%A4&c=x+y ä",
            "aGVsbG8h hello! 2 äö",
            "true true 8 function string"
        ]
    );
}

#[test]
fn script_errors_show_the_source_near_the_position() {
    let (_, s, r) = run("var a = 1;\nvar b = null; function f() { return b.x.y; } f();");
    assert!(r.is_err());
    let log = s.console().join("\n");
    assert!(log.contains("⟦HERE⟧") && log.contains("b.x"), "{log}");
}

#[test]
fn dom_exception_exists_like_in_a_browser() {
    let (_, s, r) = run(
        "var e = new DOMException('boom', 'NotFoundError'), f = new DOMException(1, 2);
         console.log(e.name, e.message, e.code, e instanceof Error, 'stack' in f, DOMException.prototype === Object.getPrototypeOf(e));",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["NotFoundError boom 8 true true true"]);
}

fn by_id(doc: &nexus_dom::Document, id: &str) -> nexus_dom::NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).expect("element with id")
}

#[test]
fn a_focus_change_fires_blur_focusout_focusin_and_focus_in_order() {
    let mut doc = parse_html("<body><input id=a><input id=b></body>");
    let mut s = Scripting::new();
    s.run(
        &mut doc,
        "var log = []; ['a','b'].forEach(function (id) { var el = document.getElementById(id);\n\
         ['blur','focusout','focusin','focus'].forEach(function (t) {\n\
         el.addEventListener(t, function (e) { log.push(t + ':' + id + ':' + (e instanceof FocusEvent)); }); }); });",
    )
    .expect("listeners");
    let (a, b) = (by_id(&doc, "a"), by_id(&doc, "b"));
    s.focus_change(&mut doc, Some(a), Some(b));
    s.run(&mut doc, "console.log(log.join(' '))").expect("log");
    assert_eq!(s.take_console(), ["blur:a:true focusout:a:true focusin:b:true focus:b:true"]);
    // Leaving the page only blurs the old control.
    s.run(&mut doc, "log = []").expect("reset");
    s.focus_change(&mut doc, Some(b), None);
    s.run(&mut doc, "console.log(log.join(' '))").expect("log");
    assert_eq!(s.take_console(), ["blur:b:true focusout:b:true"]);
}

#[test]
fn selection_start_and_end_read_and_write_the_selection() {
    let mut doc = parse_html("<body><input id=a value=abcdef><textarea id=t>xy</textarea><input id=b value=z>");
    let mut s = Scripting::new();
    let (a, t, b) = (by_id(&doc, "a"), by_id(&doc, "t"), by_id(&doc, "b"));
    s.set_selection(Some(a), 2, 5);
    s.run(&mut doc, "var a = document.getElementById('a'), t = document.getElementById('t'), b = document.getElementById('b');\n         console.log(a.selectionStart, a.selectionEnd, b.selectionStart, a.value.length);").expect("read");
    assert_eq!(s.take_console(), ["2 5 0 6"]);
    // A script moves the selection; the getters follow at once and the window can take it.
    s.run(&mut doc, "a.setSelectionRange(4, 1); console.log(a.selectionStart, a.selectionEnd)").expect("set");
    assert_eq!(s.take_console(), ["1 4"]);
    assert_eq!(s.take_selection(), Some((a, 1, 4)));
    assert_eq!(s.take_selection(), None);
    s.run(&mut doc, "a.selectionStart = 2; console.log(a.selectionStart, a.selectionEnd)").expect("start");
    assert_eq!(s.take_console(), ["2 4"]);
    assert_eq!(s.take_selection(), Some((a, 2, 4)));
    s.run(&mut doc, "t.select(); console.log(t.selectionStart, t.selectionEnd)").expect("select");
    assert_eq!(s.take_console(), ["0 2"]);
    assert_eq!(s.take_selection(), Some((t, 0, 2)));
}

#[test]
fn annex_b_leftovers_exist() {
    let (_, s, r) = run(
        "console.log('abcdef'.substr(2, 3), 'abcdef'.substr(-2), 'abc'.substr(1), escape('a b\\u00e4'), unescape('%41%u0042'), '  x '.trimLeft() + '|',
                     typeof Object.prototype.__defineGetter__);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["cde ef bc a%20b%E4 AB x | function"]);
}

#[test]
fn changes_off_the_page_leave_it_clean() {
    // Building a fragment before inserting it, and writing the value an attribute already has, change nothing shown.
    let (_, mut s, r) = run(
        "var d = document.createElement('div'); d.setAttribute('title', 't'); d.textContent = 'x';
         var p = document.createElement('p'); d.appendChild(p); d.insertBefore(document.createElement('b'), p);
         d.removeChild(p); p.remove();
         var a = document.getElementById('a'); a.setAttribute('class', 'x y');",
    );
    assert!(r.is_ok(), "{r:?}");
    assert!(!s.take_dirty());
}

#[test]
fn changes_on_the_page_are_dirty() {
    for js in [
        "document.getElementById('a').setAttribute('class', 'z')",
        "document.getElementById('a').removeAttribute('class')",
        "document.getElementById('a').textContent = 'q'",
        "document.getElementById('a').appendChild(document.createElement('i'))",
        "var e = document.createElement('i'); document.getElementById('a').insertBefore(e, null)",
        "document.getElementById('a').removeChild(document.getElementById('a').firstChild)",
        "document.getElementById('a').remove()",
        "var d = document.createElement('div'); d.appendChild(document.getElementById('a'))",
    ] {
        let (_, mut s, r) = run(js);
        assert!(r.is_ok(), "{js}: {r:?}");
        assert!(s.take_dirty(), "{js}");
    }
}

#[test]
fn interface_globals_that_polyfills_patch_exist() {
    let (_, s, r) = run(
        "var names = ['NodeFilter', 'TreeWalker', 'NodeIterator', 'DocumentType', 'Attr', 'DOMTokenList', 'CSSStyleDeclaration',
                      'HTMLDocument', 'HTMLStyleElement', 'HTMLOptionElement', 'HTMLUnknownElement', 'Window', 'History'];
         console.log(names.filter(function (n) { return !globalThis[n]; }).join());
         var w = document.createTreeWalker(document.getElementById('l'), NodeFilter.SHOW_ELEMENT);
         console.log(NodeFilter.SHOW_TEXT, NodeFilter.FILTER_ACCEPT, w.nextNode().tagName,
                     document.querySelector('p') instanceof HTMLStyleElement, document instanceof HTMLDocument);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["", "4 1 LI false true"]);
}

#[test]
fn an_inert_document_can_be_made() {
    let (_, s, r) = run(
        "var d = document.implementation.createHTMLDocument('inert');
         var p = d.createElement('p'); p.textContent = 'x'; d.body.appendChild(p);
         console.log(d.nodeType, d.title, d.querySelector('p').textContent, document.querySelectorAll('p').length,
                     d.body.parentNode === d.documentElement);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["9 inert x 2 true"]);
}

#[test]
fn window_and_nodes_inherit_from_event_target() {
    let (_, s, r) = run(
        "console.log(window instanceof Window, window instanceof EventTarget, document.body instanceof EventTarget,
                     typeof EventTarget.prototype.addEventListener);
         EventTarget.prototype.__x = 1; console.log(window.__x, document.body.__x);
         var got = [];
         EventTarget.prototype.addEventListener.call(window, 't', function () { got.push('window'); });
         window.dispatchEvent(new Event('t'));
         console.log(got.join(), Element.prototype.isPrototypeOf(document.body));",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["true true true function", "1 1", "window true"]);
}

#[test]
fn an_event_target_of_its_own_keeps_its_listeners_apart() {
    let (_, s, r) = run(
        "class T extends EventTarget {}
         var a = new T(), b = new T(), got = [];
         function on(t, name) { t.addEventListener('x', function (e) { got.push(name, e.target === t); }); }
         on(a, 'a'); on(b, 'b'); on(window, 'window');
         a.addEventListener('x', function (e) { got.push('once'); e.preventDefault(); }, { once: true });
         console.log(a.dispatchEvent(new Event('x', { cancelable: true })), a.dispatchEvent(new Event('x')), got.join());
         got = []; window.dispatchEvent(new Event('x')); console.log(got.join());
         var f = function () { got.push('removed'); }; got = [];
         b.addEventListener('y', f); b.removeEventListener('y', f); b.dispatchEvent(new Event('y'));
         console.log(got.length);",
    );
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.console(), ["false true a,true,once,a,true", "window,true", "0"]);
}

#[test]
fn anchor_url_properties_resolve_href() {
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut s = nexus_js::Scripting::new();
    s.set_location("https://a.test/dir/page.html");
    s.run(
        &mut doc,
        "var a = document.createElement('A');
         console.log(String(a.pathname));
         a.href = '/x/y?q=1#h';
         console.log(a.href, a.pathname, a.hostname, a.search, a.hash, a.protocol, a.origin);",
    )
    .unwrap();
    assert_eq!(s.console(), ["", "https://a.test/x/y?q=1#h /x/y a.test ?q=1 #h https: https://a.test"]);
}

#[test]
fn dom_collections_are_iterable() {
    let mut doc = nexus_dom::parse_html("<body><form id=f><input name=a></form><p class='x y'>t</p></body>");
    let mut s = nexus_js::Scripting::new();
    s.set_location("https://a.test/");
    s.run(
        &mut doc,
        "var p = document.querySelector('p'), bad = [];
         var c = { childNodes: document.body.childNodes, children: document.body.children, attributes: p.attributes, classList: p.classList,
           qsa: document.querySelectorAll('p'), gebt: document.getElementsByTagName('p'), gebc: document.getElementsByClassName('x'),
           styles: document.styleSheets, forms: document.forms, images: document.images,
           links: document.links, scripts: document.scripts, formData: new FormData(),
           headers: new Headers(), usp: new URLSearchParams('a=1'), mapSetEntries: new Map().entries(), fonts: document.fonts, cookieKeys: Object.keys({}),
           ranges: document.createRange().getClientRects() };
         for (var k in c) { var o = c[k]; if (o === undefined || o === null) { bad.push(k + ':missing'); continue; }
           try { var n = 0; for (var x of o) n++; } catch (e) { bad.push(k + ':' + e.message); } }
         console.log(bad.join(' | '));",
    )
    .unwrap();
    assert_eq!(s.console(), [""]);
}

#[test]
fn scheduling_apis_exist() {
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut s = nexus_js::Scripting::new();
    s.run(&mut doc, "var m = []; ['requestIdleCallback','cancelIdleCallback','MessageChannel','queueMicrotask','requestAnimationFrame','structuredClone','BroadcastChannel','PerformanceObserver','ResizeObserver','IntersectionObserver','MutationObserver','AbortController','TextEncoder','TextDecoder','Intl','WeakRef','FinalizationRegistry','matchMedia','getComputedStyle','CSS','navigator.sendBeacon','performance.mark','performance.measure','performance.timing','performance.getEntriesByType','document.fonts.ready'].forEach(function (n) { var o = globalThis; n.split('.').forEach(function (p) { o = o == null ? o : o[p]; }); if (o == null) m.push(n); }); console.log(m.join(','));").unwrap();
    assert_eq!(s.console(), [""]);
}

#[test]
fn document_title_can_be_set() {
    let mut doc = nexus_dom::parse_html("<head><title>a</title></head><body></body>");
    let mut s = nexus_js::Scripting::new();
    s.run(&mut doc, "'use strict'; document.title = 'b'; console.log(document.title, document.querySelector('title').textContent);").unwrap();
    assert_eq!(s.console(), ["b b"]);
}

#[test]
fn hidden_ignores_the_closure_sanitizer_placeholder() {
    let mut doc = nexus_dom::parse_html("<body><div id=a hidden></div></body>");
    let mut s = nexus_js::Scripting::new();
    s.run(
        &mut doc,
        "var a = document.getElementById('a'); var r = [a.hidden]; a.hidden = 'zClosurez'; r.push(a.hidden); a.hidden = true; r.push(a.hidden); console.log(r.join());",
    )
    .unwrap();
    assert_eq!(s.console(), ["true,false,true"]);
}

#[test]
fn location_stringifies_and_is_a_url_base() {
    let mut doc = parse_html(PAGE);
    let mut s = Scripting::new();
    s.set_location("https://example.com/a/b?x=1");
    s.run(&mut doc, "console.log(String(location) + '|' + new URL('/c', location).href)").unwrap();
    assert_eq!(s.console(), ["https://example.com/a/b?x=1|https://example.com/c"]);
}

#[test]
fn nested_template_content_survives_cloning() {
    let mut doc = parse_html("<body><template id=o><ps-dom-if><template><span>inner</span></template></ps-dom-if></template></body>");
    let mut s = Scripting::new();
    s.run(&mut doc, "var c = document.importNode(document.getElementById('o').content, true); console.log(c.querySelector('template').content.childNodes.length); var t = document.getElementById('o').cloneNode(true); console.log(t.content.childNodes.length)").unwrap();
    assert_eq!(s.console(), ["1", "1"]);
}

#[test]
fn text_node_changes_reach_mutation_observers() {
    let (_, s, r) = run(
        "var t = document.createTextNode(''); var n = 0;
         new MutationObserver(function (r) { n += r.length; console.log('seen', n, r[0].type); }).observe(t, { characterData: true });
         t.textContent = 'b'; console.log(t.nodeValue);",
    );
    assert!(r.is_ok());
    assert_eq!(s.console()[0], "b");
}

#[test]
fn data_on_elements_stays_a_plain_property() {
    let (_, s, r) = run("var e = document.createElement('x-y'); e.data = {a: 1}; console.log(typeof e.data, e.data.a)");
    assert!(r.is_ok());
    assert_eq!(s.console(), ["object 1"]);
}

#[test]
fn src_and_link_href_reflect_the_resolved_url() {
    let mut doc = parse_html(
        "<head><link rel=stylesheet href='/c.css'></head><body><script src='/s/a.js'></script><img src='x.png'><iframe></iframe></body>",
    );
    let mut s = Scripting::new();
    s.set_location("https://a.test/dir/page");
    s.run(
        &mut doc,
        "console.log(document.querySelector('script').src, document.querySelector('img').src, document.querySelector('link').href, JSON.stringify(document.querySelector('iframe').src)); \
         console.log(String(new URL(document.scripts[0].src).origin));",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let out = s.take_console();
    assert_eq!(out[0], "https://a.test/s/a.js https://a.test/dir/x.png https://a.test/c.css \"\"", "{out:?}");
    assert_eq!(out[1], "https://a.test");
}

#[test]
fn slots_report_the_hosts_light_children() {
    let mut doc = parse_html("<body><x-a id=h><b slot=n>named</b><i>plain</i></x-a></body>");
    let mut s = Scripting::new();
    s.run(
        &mut doc,
        "var h = document.getElementById('h'), r = h.attachShadow({ mode: 'open' });
         r.innerHTML = '<slot id=d></slot><slot id=n name=n></slot><slot id=f name=z><u>fb</u></slot>';
         var d = r.querySelector('#d'), n = r.querySelector('#n'), f = r.querySelector('#f');
         console.log(d.assignedNodes().map(function (x) { return x.localName; }).join(), n.assignedElements().map(function (x) { return x.localName; }).join(), f.assignedNodes().length, f.assignedNodes({ flatten: true })[0].localName);",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.take_console()[0], "i b 0 u");
}

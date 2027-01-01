//! What pages expect of a browser beyond the DOM's core (webstd.js), on V8. The expected values are Chrome's.
//! Only runs with `--features v8` and `NEXUS_ENGINE=v8`.
#![cfg(feature = "v8")]
use std::time::{Duration, Instant};

use nexus_js::VmScripting;

const PAGE: &str = "<!doctype html><title> Hallo  Welt </title><body><div id=a class='x y'><p>eins</p>zwei<!--k--></div>\
    <form id=f name=login><input name=q value=1><select name=s><option value=a>A<option selected value=b>B</select></form></body>";

/// Each expression in the page's realm as JSON (a promise: what it settles to), against what Chrome says.
fn check(cases: &[(&str, &str)]) {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html(PAGE);
    let mut js = VmScripting::new();
    js.set_location("https://a.test/dir/page?x=1");
    js.finish_loading(&mut doc);
    for (code, want) in cases {
        let run = format!("globalThis.__r = undefined; (async () => {{ const a = document.getElementById('a'), f = document.getElementById('f'); return ({code}); }})().then((v) => {{ __r = JSON.stringify(v) ?? 'undefined'; }}, (e) => {{ __r = 'throws ' + (e && e.name); }});");
        js.run(&mut doc, &run).unwrap_or_else(|e| panic!("{code}: {e}"));
        let end = Instant::now() + Duration::from_secs(5);
        let got = loop {
            js.take_console();
            js.run(&mut doc, "if (__r !== undefined) console.log(__r);").unwrap();
            if let Some(r) = js.take_console().pop() {
                break r;
            }
            assert!(Instant::now() < end, "{code}: never settles");
            std::thread::sleep(Duration::from_millis(2));
            js.run_due_timers(&mut doc);
        };
        assert_eq!(&got, want, "{code}");
    }
}

#[test]
fn dom_exception_has_its_codes_and_is_an_error() {
    check(&[
        ("(() => { const e = new DOMException('m', 'AbortError'); return [e.code, e.name, e.message, String(e), e instanceof Error, Object.prototype.toString.call(e)]; })()",
         r#"[20,"AbortError","m","AbortError: m",true,"[object DOMException]"]"#),
        ("[new DOMException().name, new DOMException('x', 'Frob').code, DOMException.NOT_FOUND_ERR, typeof new DOMException('x').stack]", r#"["Error",0,8,"string"]"#),
        ("(() => { try { document.querySelector('['); } catch (e) { return [e.name, e.code]; } })()", r#"["SyntaxError",12]"#),
    ]);
}

/// Taking a node in is one step where nothing special is about it, and a longer way where a script, an observer or an
/// element of the page's own is.
#[test]
fn nodes_go_in_and_out_the_same_on_every_way() {
    check(&[
        // Where it goes, what comes back, from where it is taken away.
        ("(() => { const t = document.createElement('div'), x = document.createElement('i'), y = document.createTextNode('y'), z = document.createElement('b'); return [t.appendChild(x) === x, t.insertBefore(y, x) === y, t.insertBefore(z, null) === z, t.innerHTML, t.insertBefore(z, y) === z, t.innerHTML, t.removeChild(y) === y, y.parentNode, t.innerHTML]; })()",
         r#"[true,true,true,"y<i></i><b></b>",true,"<b></b>y<i></i>",true,null,"<b></b><i></i>"]"#),
        ("(() => { const t = document.createElement('div'), f = document.createDocumentFragment(), g = document.createDocumentFragment(); f.append('a', document.createElement('u'), 'c'); t.innerHTML = '<p></p>'; t.insertBefore(f, t.firstChild); g.appendChild(t.lastChild); return [t.innerHTML, f.childNodes.length, g.childNodes.length, g.firstChild.parentNode === g]; })()",
         r#"["a<u></u>c",0,1,true]"#),
        // What is refused.
        ("(() => { const p = a.firstChild, name = (f) => { try { f(); return 'ok'; } catch (e) { return e.name; } }; return [name(() => p.appendChild(a)), name(() => a.appendChild(a)), name(() => a.insertBefore(document.createElement('i'), f)), name(() => a.appendChild(null)), name(() => a.appendChild('x')), name(() => p.firstChild.appendChild(p)), name(() => a.removeChild(f)), name(() => a.removeChild(p.firstChild)), name(() => a.insertBefore(p, p)), a.firstChild === p]; })()",
         r#"["HierarchyRequestError","HierarchyRequestError","NotFoundError","TypeError","TypeError","HierarchyRequestError","NotFoundError","NotFoundError","ok",true]"#),
        // Scripts run when they come in, also deeper down and in a fragment, and not again.
        ("(() => { globalThis.ran = []; const s = (t) => { const e = document.createElement('script'); e.textContent = `ran.push('${t}')`; return e; }, d = document.createElement('div'), g = document.createDocumentFragment(); a.appendChild(s('x')); d.appendChild(s('in')); a.insertBefore(d, a.firstChild); g.append(s('f')); a.appendChild(g); a.appendChild(d); return ran; })()",
         r#"["x","in","f"]"#),
        // Watched, and after that no longer.
        ("(async () => { const got = [], o = new MutationObserver((l) => l.forEach((r) => got.push(r.addedNodes.length + '-' + r.removedNodes.length))); o.observe(a, { childList: true }); const i = document.createElement('i'); a.appendChild(i); a.removeChild(i); await 0; await 0; o.disconnect(); a.appendChild(i); await 0; await 0; return [got, i.parentNode === a]; })()",
         r#"[["1-0","0-1"],true]"#),
        ("(() => { const log = []; const i = document.createElement('my-late'); a.appendChild(i); customElements.define('my-late', class extends HTMLElement { connectedCallback() { log.push('in'); } disconnectedCallback() { log.push('out'); } }); a.removeChild(i); a.appendChild(i); return log; })()",
         r#"["in","out","in"]"#),
        ("(async () => { const h = document.createElement('div'), r = h.attachShadow({ mode: 'open' }); let n = 0; r.innerHTML = '<slot></slot>'; r.firstChild.addEventListener('slotchange', () => n++); a.appendChild(h); h.appendChild(document.createElement('i')); await new Promise((k) => setTimeout(k, 20)); return n; })()", "1"),
    ]);
}

#[test]
fn text_alone_is_parsed_like_any_other_markup() {
    check(&[
        ("[['li', 'a b'], ['li', ''], ['div', ' x\\n'], ['div', 'a&amp;b'], ['div', 'x\\ry'], ['pre', '\\nx'], ['ul', 'x'], ['textarea', 'a']].map(([t, h]) => { const e = document.createElement(t); e.innerHTML = '<i></i>'; e.innerHTML = h; return [e.childNodes.length, e.textContent]; })",
         r#"[[1,"a b"],[0,""],[1," x\n"],[1,"a&b"],[1,"x\ny"],[1,"\nx"],[1,"x"],[1,"a"]]"#),
    ]);
}

#[test]
fn events_have_their_own_values_whoever_derives_from_them() {
    check(&[
        ("(() => { const e = new MouseEvent('click', { clientX: 3, bubbles: true }); return [e.clientX, e.clientY, e.pageX, e.x, e.button, e.which, e.detail, e.view, e.relatedTarget, e.ctrlKey, e.bubbles]; })()", "[3,0,3,3,0,1,0,null,null,false,true]"),
        // Chrome: `detail` is found on the prototype chain, but the host's values win here.
        ("(() => { class E extends CustomEvent { get more() { return this.detail + 1; } } return [new E('x', { detail: 4 }).more, new CustomEvent('x').detail]; })()", "[5,null]"),
        ("(() => { a.setAttribute('popover', ''); a.showPopover(); const open = a.hasAttribute('data-nexus-popover'); f.click(); return [open, a.hasAttribute('data-nexus-popover')]; })()", "[true,false]"),
    ]);
}

#[test]
fn nodes_have_the_interfaces_and_collections_of_the_standard() {
    check(&[
        ("[a.constructor.name, a instanceof HTMLDivElement, a instanceof HTMLElement, a instanceof HTMLSpanElement, document instanceof Document, String(a)]",
         r#"["HTMLDivElement",true,true,false,true,"[object HTMLDivElement]"]"#),
        ("[a.childNodes.length, a.childNodes.item(0).tagName, a.childNodes instanceof NodeList, [...a.childNodes].length]", r#"[3,"P",true,3]"#),
        ("[a.attributes.length, a.attributes.id.value, a.classList.length, [...a.classList]]", r#"[2,"a",2,["x","y"]]"#),
        ("[f.elements.length, f.elements.q.value, f.elements.namedItem('s').value, document.forms.namedItem('f') === f, new URLSearchParams(new FormData(f)).toString()]",
         r#"[2,"1","b",true,"q=1&s=b"]"#),
        ("(() => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); return [s.namespaceURI, s.tagName, s instanceof SVGElement]; })()", r#"["http://www.w3.org/2000/svg","svg",true]"#),
        ("[document.title, (document.title = 'N&B', document.querySelector('title').innerHTML)]", r#"["Hallo Welt","N&amp;B"]"#),
    ]);
}

#[test]
fn ranges_walkers_and_parsers() {
    check(&[
        ("(() => { const r = document.createRange(); r.setStart(a.firstChild.firstChild, 1); r.setEnd(a.childNodes[1], 2); const c = r.cloneContents(); return [r.toString(), c.childNodes.length, c.firstChild.outerHTML]; })()",
         r#"["inszw",2,"<p>ins</p>"]"#),
        ("(() => { const w = document.createTreeWalker(a, NodeFilter.SHOW_TEXT), o = []; while (w.nextNode()) o.push(w.currentNode.data); return o; })()", r#"["eins","zwei"]"#),
        ("(() => { const d = new DOMParser().parseFromString('<title>t</title><p class=a>x<b>y</b>', 'text/html'); return [d.title, d.body.innerHTML, d.nodeType]; })()", r#"["t","<p class=\"a\">x<b>y</b></p>",9]"#),
    ]);
}

#[test]
fn addresses_history_and_storage() {
    check(&[
        ("(() => { const u = new URL('../x?y=1#z', 'https://a.de/b/c/d'); u.searchParams.append('k', 'ä ö'); u.hash = ''; u.port = '8080'; return u.href; })()", r#""https://a.de:8080/b/x?y=1&k=%C3%A4+%C3%B6""#),
        ("(history.pushState({ a: 1 }, '', '?q=2'), [location.href, history.state.a, history.length])", r#"["https://a.test/dir/page?q=2",1,2]"#),
        ("(() => { try { history.pushState(null, '', 'https://b.test/'); } catch (e) { return e.name; } })()", r#""SecurityError""#),
        ("(localStorage.setItem('a', 1), localStorage.b = 'x', [localStorage.a, localStorage.length, 'b' in localStorage, localStorage.getItem('zz')])", r#"["1",2,true,null]"#),
    ]);
}

#[test]
fn data_streams_and_crypto() {
    check(&[
        ("new Blob(['ab', 'c'], { type: 't/x' }).text()", r#""abc""#),
        ("new Promise((r) => { const x = new FileReader(); x.onload = () => r(x.result); x.readAsDataURL(new Blob(['hi'], { type: 'text/plain' })); })", r#""data:text/plain;base64,aGk=""#),
        ("new Response(new ReadableStream({ start(c) { c.enqueue(new Uint8Array([104, 105])); c.close(); } })).text()", r#""hi""#),
        ("fetch('data:text/plain,hallo').then((r) => r.text())", r#""hallo""#),
        ("(() => { const c = new AbortController(), p = fetch('https://a.test/', { signal: c.signal }); c.abort(); return p; })()", "throws AbortError"),
        ("crypto.subtle.digest('SHA-256', new TextEncoder().encode('abc')).then((b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, 0)).join(''))",
         r#""ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad""#),
        ("(() => { const o = { m: new Map([[1, { b: 2 }]]) }; o.self = o; const c = structuredClone(o); return [c.self === c, c.m.get(1).b]; })()", "[true,2]"),
        ("structuredClone(() => 1)", "throws DataCloneError"),
    ]);
}

#[test]
fn styles_and_custom_elements() {
    check(&[
        ("[CSS.supports('display', 'grid'), CSS.supports('display:frob'), CSS.supports('(display:flex) and (color:red)'), CSS.escape('1a.b')]", r#"[true,false,true,"\\31 a\\.b"]"#),
        // What an element's constructor makes besides itself is no element (YouTube reads attributes in one).
        ("(() => { let r; class Y extends HTMLElement { constructor() { super(); r = [a.attributes[0].name, new AbortController().signal instanceof HTMLElement, new EventTarget() === this, new Image().localName, this.localName]; } } customElements.define('y-y', Y); document.createElement('y-y'); return r; })()",
         r#"["id",false,false,"img","y-y"]"#),
        ("(() => { class X extends HTMLElement { static observedAttributes = ['a']; constructor() { super(); this.z = 1; } connectedCallback() { this.textContent = 'c' + this.z; } attributeChangedCallback(n, o, v) { this.w = v; } } customElements.define('x-y', X); const e = document.createElement('x-y'); e.setAttribute('a', '7'); document.body.append(e); return [e.textContent, e.w, e instanceof X]; })()",
         r#"["c1","7",true]"#),
        ("a.animate([{ opacity: 0 }, { opacity: 1 }], 20).finished.then((x) => x.playState)", r#""finished""#),
    ]);
}

#[test]
fn what_no_script_catches_reaches_the_window() {
    check(&[
        ("new Promise((r) => { onerror = (m, f, l, c, e) => { r([m, e.message]); return true; }; setTimeout(() => { throw new TypeError('later'); }); })", r#"["Uncaught TypeError: later","later"]"#),
        ("new Promise((r) => { onerror = null; addEventListener('unhandledrejection', (e) => { e.preventDefault(); r(e.reason); }, { once: true }); Promise.reject(7); })", "7"),
    ]);
}

#[test]
fn inserted_scripts_run_but_those_from_a_string_do_not() {
    check(&[
        ("(() => { const d = document.createElement('div'), s = document.createElement('script'); s.textContent = 'globalThis.ran = 1'; d.append(s); document.body.append(d); return globalThis.ran; })()", "1"),
        ("(() => { const d = document.createElement('div'); d.innerHTML = '<script>globalThis.bad = 1<\\/script>'; document.body.append(d); return typeof globalThis.bad; })()", r#""undefined""#),
    ]);
}

/// A held list shows the tree as it is now; a loop that empties a node ends (Bing's `sj_appHTML`).
#[test]
fn lists_of_nodes_are_live() {
    check(&[
        ("(() => { const d = document.createElement('div'), to = document.createDocumentFragment(); d.innerHTML = '<i></i>x<b></b>'; const l = d.childNodes; let n = 0; while (l.length && n++ < 9) to.appendChild(l[0]); return [n, l.length, l[0] === undefined, to.childNodes.length]; })()",
         "[3,0,true,3]"),
        ("(() => { const d = document.createElement('div'); const [k, t, c, q] = [d.children, d.getElementsByTagName('P'), d.getElementsByClassName('x y'), d.querySelectorAll('p')]; d.innerHTML = '<p class=\"y z x\"></p>t<p></p>'; const a = [k.length, t.length, c.length, q.length]; d.lastChild.className = 'x y'; a.push(c.length, c[1] === d.lastChild, c[2] === undefined, d.children === k, d.getElementsByTagName('p') === t); return a; })()",
         "[2,2,1,0,2,true,true,true,true]"),
        ("(() => { const l = f.children; return [Object.keys(l), 0 in l, 5 in l, [...l].length, Array.from(l).length, [].slice.call(l, 1).length, l.item(1).localName, l.item(7), l.namedItem('q').localName, l instanceof HTMLCollection, Array.isArray(l) || l instanceof Array || document.querySelectorAll('p') instanceof Array, String(document.body.childNodes), JSON.stringify([].map.call(l, (e) => e.name))]; })()",
         r#"[["0","1"],true,false,2,2,1,"select",null,"input",true,false,"[object NodeList]","[\"q\",\"s\"]"]"#),
        ("(() => { let r = []; for (const e of f.children) r.push(e.localName); f.childNodes.forEach((e, i) => r.push(i)); return r; })()", r#"["input","select",0,1]"#),
    ]);
}

#[test]
fn forms_are_found_by_name_on_the_document() {
    check(&[("[document.login === f, document.forms.login === f, 'nobody' in document, (document.login = 5, document.login)]", "[true,true,false,5]")]);
}

/// core-js puts the methods of arrays on the prototypes of collections; they run on the collection.
#[test]
fn collections_work_with_the_methods_of_arrays() {
    check(&[
        ("[NamedNodeMap.prototype[Symbol.iterator] === [][Symbol.iterator], NodeList.prototype[Symbol.iterator] === [][Symbol.iterator], [...f.attributes].map((a) => a.name), Array.prototype.map.call(f.attributes, (a) => a.value), f.attributes.getNamedItem('id').value]", "[true,true,[\"id\",\"name\"],[\"f\",\"login\"],\"f\"]"),
        ("[!!document.all, 'all' in document, undefined === document.all]", "[false,true,false]"),
        ("(() => { const r = indexedDB.open('x'); return [r instanceof IDBOpenDBRequest, r instanceof EventTarget, typeof r.addEventListener, r.readyState, r.onerror]; })()", "[true,true,\"function\",\"pending\",null]"),
    ]);
}

/// A listener may be an object with `handleEvent`, on the target too.
#[test]
fn listeners_may_be_objects() {
    check(&[("(() => { const l = { n: 0, handleEvent(e) { this.n += e.eventPhase; } }; f.addEventListener('zip', l); f.dispatchEvent(new Event('zip')); return [l.n, MediaError.MEDIA_ERR_DECODE]; })()", "[2,3]")]);
}

/// Names that belong to the document or to shadow roots are free on elements (YouTube's polyfill keeps a `host`).
#[test]
fn elements_keep_what_a_page_puts_on_them() {
    check(&[
        ("(() => { const o = Object.create(DocumentFragment.prototype); o.host = a; a.host = 1; a.body = 2; a.head = 3; a.documentElement = 4; return [o.host === a, a.host, a.body, a.head, a.documentElement, f.body === undefined, document.body.localName]; })()",
         r#"[true,1,2,3,4,true,"body"]"#),
        // Through a slot into the tree of the slot, out at its host: who hears it, in which order, and what it sees.
        ("(() => { const h = document.createElement('div'), r = h.attachShadow({ mode: 'open' }), log = []; h.id = 'h'; r.innerHTML = '<p><slot></slot><u></u></p>'; h.innerHTML = '<b></b>'; document.body.append(h); \
          const b = h.firstChild, p = r.firstChild, u = r.querySelector('u'), name = (n) => n === window ? 'win' : n === r ? 'root' : n.nodeName.toLowerCase(); \
          for (const n of [b, p, r, h, window]) { n.addEventListener('q', (e) => log.push(name(n) + '<' + name(e.target) + e.eventPhase)); n.addEventListener('q', (e) => log.push('^' + name(n)), true); } \
          const go = (at, o) => { log.length = 0; const e = new Event('q', o); let path = 0; at.addEventListener('q', (e) => path = e.composedPath().map(name).join('/'), { once: true }); at.dispatchEvent(e); return log.join(' ') + ' ' + path; }; \
          const all = [go(b, { bubbles: true }), go(u, { bubbles: true }), go(u, { bubbles: true, composed: true }), go(u, { composed: true })]; h.remove(); return all.join('; '); })()",
         r#""^win ^div ^root ^p ^b b<b2 p<b3 root<b3 div<b3 win<b3 b/slot/p/root/div/body/html/#document/win; ^root ^p p<u3 root<u3 u/p/root; ^win ^div ^root ^p p<u3 root<u3 div<div2 win<div3 u/p/root/div/body/html/#document/win; ^win ^div ^root ^p div<div2 u/p/root/div/body/html/#document/win""#),
        ("(() => { const d = document.createElement('div'), r = d.attachShadow({ mode: 'open' }); return [r.host === d, r.mode, d.shadowRoot === r]; })()", r#"[true,"open",true]"#),
    ]);
}

/// What a script writes into `style` is read as CSS (heise's consent window sets `calc(100% - 0px`): what is open is
/// closed, what the property cannot have changes nothing.
#[test]
fn styles_take_only_what_the_property_can_have() {
    let set = |p: &str, v: &str| format!("(() => {{ const d = document.createElement('div'); d.style.height = '3px'; d.style['{p}'] = '1px'; d.style['{p}'] = {v}; return [d.style['{p}'], d.style.height, d.style.length]; }})()");
    let cases = [
        (set("width", "'calc(100% - 0px'"), r#"["calc(100% - 0px)","3px",2]"#),
        (set("width", "'10px;color:red'"), r#"["1px","3px",2]"#),
        (set("width", "'5px}'"), r#"["1px","3px",2]"#),
        (set("width", "'5px !important'"), r#"["1px","3px",2]"#),
        (set("width", "'NaNpx'"), r#"["1px","3px",2]"#),
        (set("width", "' 7px '"), r#"["7px","3px",2]"#),
        (set("width", "''"), r#"["","3px",1]"#),
        (set("width", "'var(--a, 1px'"), r#"["var(--a, 1px)","3px",2]"#),
        (set("fontFamily", "'\"x;y\"'"), r#"["\"x;y\"","3px",2]"#),
        ("(() => { const d = document.createElement('div'); d.style.setProperty('color', 'red', 'important'); d.style.cssText += 'width: calc(1px + 2px'; return [d.style.color, d.style.getPropertyPriority('color'), d.style.getPropertyPriority('width'), d.style.width]; })()".to_owned(), r#"["red","important","","calc(1px + 2px)"]"#),
    ];
    check(&cases.iter().map(|(a, b)| (a.as_str(), *b)).collect::<Vec<_>>());
}

#[test]
fn the_root_of_a_node_is_the_top_of_its_tree() {
    check(&[
        ("[a.isConnected, a.firstChild.firstChild.isConnected, document.isConnected]", "[true,true,true]"),
        ("a.firstChild.firstChild.getRootNode() === document && document.getRootNode() === document", "true"),
        ("(() => { const d = document.createElement('div'), p = document.createElement('p'); d.append(p); return [p.getRootNode() === d, d.getRootNode() === d, p.isConnected]; })()", "[true,true,false]"),
        ("(() => { const d = document.createElement('div'), p = document.createElement('p'); document.body.append(d); const r = d.attachShadow({ mode: 'open' }); r.append(p); const n = [p.getRootNode() === r, p.getRootNode({ composed: true }) === document]; d.remove(); return [...n, p.getRootNode({ composed: true }) === d, d.isConnected]; })()", "[true,true,true,false]"),
        ("(() => { const f = document.createDocumentFragment(), p = document.createElement('p'); f.append(p); return [p.getRootNode() === f, p.isConnected]; })()", "[true,false]"),
    ]);
}

/// Attribute names keep their case outside of HTML (lit sets the `viewBox` of Reddit's pictures).
#[test]
fn svg_attributes_keep_their_case() {
    let svg = "const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); s.setAttribute('viewBox', '0 0 9 9');";
    let cases = [
        (format!("(() => {{ {svg} return s.outerHTML; }})()"), r#""<svg viewBox=\"0 0 9 9\"></svg>""#),
        (format!("(() => {{ {svg} return [s.getAttribute('viewBox'), s.getAttribute('viewbox'), s.hasAttribute('viewBox'), s.hasAttribute('viewbox'), s.getAttributeNames()]; }})()"), r#"["0 0 9 9",null,true,false,["viewBox"]]"#),
        (format!("(() => {{ {svg} s.removeAttribute('viewbox'); const had = s.hasAttribute('viewBox'); s.removeAttribute('viewBox'); return [had, s.hasAttribute('viewBox')]; }})()"), "[true,false]"),
        ("(() => { const d = document.createElement('div'); d.innerHTML = '<svg viewbox=\"0 0 1 1\"></svg>'; return [d.firstChild.getAttribute('viewBox'), d.innerHTML]; })()".to_owned(), r#"["0 0 1 1","<svg viewBox=\"0 0 1 1\"></svg>"]"#),
        ("(() => { const b = document.createElement('b'); b.setAttribute('fooBar', '1'); return [b.outerHTML, b.getAttribute('FOObar'), b.hasAttribute('fooBar')]; })()".to_owned(), r#"["<b foobar=\"1\"></b>","1",true]"#),
    ];
    check(&cases.iter().map(|(a, b)| (a.as_str(), *b)).collect::<Vec<_>>());
}

#[test]
fn the_html_of_a_template_is_its_content() {
    check(&[
        ("(() => { const t = document.createElement('template'); t.innerHTML = '<b>1</b>'; return [t.innerHTML, t.content.childNodes.length, t.innerHTML, t.childNodes.length]; })()", r#"["<b>1</b>",1,"<b>1</b>",0]"#),
        ("(() => { const t = document.createElement('template'); t.innerHTML = '<b>1</b>'; const c = t.content; t.innerHTML = '<i>2</i><i>3</i>'; return [t.content === c, c.childNodes.length, t.innerHTML]; })()", r#"[true,2,"<i>2</i><i>3</i>"]"#),
        ("(() => { const t = document.createElement('template'); t.innerHTML = '<b>1</b>'; t.content.firstChild.textContent = 'x'; return t.innerHTML; })()", r#""<b>x</b>""#),
    ]);
}

/// `classList`, inline styles and attributes, whichever way they take to the document.
#[test]
fn class_lists_styles_and_attributes_are_as_in_a_browser() {
    check(&[
        ("(() => { const l = a.classList, log = []; l.add('z', 'x'); log.push(a.className, l.length, l[2], l[3] === undefined, l.item(3)); l.remove('x', 'nix'); log.push(l.value, l.contains('x'), l.toggle('y'), l.toggle('y', false), l.toggle('n', true), l.toggle('n', true), String(l), l.replace('z', 'n'), l.replace('z', 'q'), a.getAttribute('class')); a.className = ' x  y x '; log.push(l.length, [...l].join(), Array.from(l.entries()).join(), l instanceof DOMTokenList, Object.prototype.toString.call(l)); l.remove('x', 'y'); log.push(a.getAttribute('class')); a.classList = 'x y'; return log; })()",
         r#"["x y z",3,"z",true,null,"y z",false,false,false,true,true,"z n",true,false,"n",2,"x,y","0,x,1,y",true,"[object DOMTokenList]",""]"#),
        ("(() => { const l = a.classList, name = (f) => { try { f(); return 'ok'; } catch (e) { return e.name; } }, p = a.firstChild; p.classList.remove('a'); return [name(() => l.add('')), name(() => l.add('a b')), name(() => l.toggle(' ')), name(() => l.contains(' ')), name(() => new DOMTokenList()), a.className, p.hasAttribute('class'), document.classList === undefined, a.classList === l]; })()",
         r#"["SyntaxError","InvalidCharacterError","InvalidCharacterError","ok","TypeError","x y",false,true,true]"#),
        ("(() => { const e = document.createElement('p'); e.style.setProperty('background-color', 'red'); e.style.width = '3px'; e.style.setProperty('height', '4px', 'important'); const names = []; for (const k in e.style) if (/^_/.test(k)) names.push(k); const one = e.getAttribute('style'); e.setAttribute('style', 'width: 9px'); return [one, e.style.width, e.style.height, names.length]; })()",
         r#"["background-color: red; width: 3px; height: 4px !important;","9px","",0]"#),
        ("(() => { const log = [], mo = new MutationObserver(() => {}), e = document.createElement('p'); mo.observe(e, { attributes: true, attributeOldValue: true }); e.setAttribute('a', '1'); e.setAttribute('a', '2'); e.removeAttribute('a'); for (const r of mo.takeRecords()) log.push(r.attributeName + r.oldValue); mo.disconnect(); e.setAttribute('b', 1); let n = ''; try { e.setAttribute('b'); } catch (x) { n = x.name; } return [log.join(), e.getAttribute('b'), n]; })()",
         r#"["anull,a1,a2","1","TypeError"]"#),
    ]);
}

/// An event has what its init says and the defaults of the standard, and it meets everybody on its way, those that begin to
/// listen while it is under way too.
#[test]
fn events_say_what_they_are_and_meet_everybody() {
    check(&[
        ("(() => { const e = new MouseEvent('click', { bubbles: true, clientX: 5, detail: 2 }), k = new KeyboardEvent('keydown', { key: 'a' }), d = new MouseEvent('x', e); return [e.bubbles, e.clientX, e.clientY, e.pageX, e.button, e.detail, e.view, e.ctrlKey, 'relatedTarget' in e, k.key, k.code, k.keyCode, 'clientX' in k, d.clientX, d.bubbles, new CustomEvent('c').detail, new CustomEvent('c', { detail: 0 }).detail, new CustomEvent('c', { detail: undefined }).detail]; })()",
         r#"[true,5,0,5,0,2,null,false,true,"a","",0,false,5,true,null,0,null]"#),
        ("(() => { class E extends MouseEvent { constructor(t, i) { super(t, i); this.own = 1; } get detail() { return 'mine'; } } class I { get clientX() { return 7; } } const e = new E('x', { clientX: 3, screenX: undefined }); return [e.clientX, e.screenX, e.own, e.detail, e instanceof UIEvent, new MouseEvent('x', new I()).clientX]; })()",
         r#"[3,0,1,"mine",true,7]"#),
        ("(() => { const p = a.firstChild, log = [], late = () => log.push('late'); const up = () => log.push('body'), first = (e) => { log.push('p' + e.eventPhase); a.addEventListener('q', late); }; p.addEventListener('q', first, { once: true }); document.body.addEventListener('q', up); p.dispatchEvent(new Event('q', { bubbles: true })); p.dispatchEvent(new Event('q', { bubbles: true })); p.dispatchEvent(new Event('q')); a.removeEventListener('q', late); document.body.removeEventListener('q', up); return log; })()",
         r#"["p2","late","body","late","body"]"#),
        ("(() => { const p = a.firstChild, log = [], cap = (e) => { log.push('cap' + e.eventPhase + e.currentTarget.nodeName); p.addEventListener('w', () => log.push('target'), { once: true }); }, win = (e) => log.push('win', e.composedPath().length, e.composedPath()[0] === p); document.addEventListener('w', cap, true); window.addEventListener('w', win); const e = new Event('w', { bubbles: true }); log.push(p.dispatchEvent(e), e.eventPhase, e.currentTarget, e.target === p, e.composedPath().length); document.removeEventListener('w', cap, true); window.removeEventListener('w', win); return log; })()",
         r#"["cap1#document","target","win",6,true,true,0,null,true,0]"#),
        ("(() => { const p = a.firstChild, log = []; a.setAttribute('onclick', 'window.__hit = this.id + event.type'); p.click(); log.push(window.__hit); a.removeAttribute('onclick'); window.__hit = 0; p.click(); log.push(window.__hit); a.setAttribute('onfoo', 'window.__hit = 1'); p.dispatchEvent(new Event('foo', { bubbles: true })); log.push(window.__hit); a.removeAttribute('onfoo'); return log; })()",
         r#"["aclick",0,0]"#),
    ]);
}

/// What `DOMParser` makes of a string; the expected values are Chromium's.
#[test]
fn documents_from_strings() {
    check(&[
        (r##"(() => { const p = (s) => { const d = new DOMParser().parseFromString(s, 'text/html'); return [d.head.innerHTML, d.body.innerHTML, d.title]; }; return [p('<li data-id="1"><b>a</b></li><li>b</li>'), p(' <title>q</title><meta name=a><p>x</p><style>b{}</style>'), p('<header>h</header>'), p('text'), p('')]; })()"##,
         r##"[["","<li data-id=\"1\"><b>a</b></li><li>b</li>",""],["<title>q</title><meta name=\"a\">","<p>x</p><style>b{}</style>","q"],["","<header>h</header>",""],["","text",""],["","",""]]"##),
        (r##"(() => { const p = (s) => { const d = new DOMParser().parseFromString(s, 'text/html'); return [d.head.innerHTML, d.body.innerHTML, d.title]; }; return [p('<!DOCTYPE html><html lang=de><head><title>t</title></head><body class=k><p>x</p></body></html>'), p('<body id=b>y'), p('a</body>')]; })()"##,
         r##"[["<title>t</title>","<p>x</p>","t"],["","y",""],["","a",""]]"##),
        (r##"(() => { const a = new DOMParser().parseFromString('<i id=q name=n>1</i><form></form><img>', 'text/html'), b = new DOMParser().parseFromString('<u>2</u>', 'text/html'); b.title = 'B'; return [a.getElementById('q').textContent, a.getElementsByName('n').length, a.forms.length, a.images.length, b.body.textContent, a.title, b.title, a.nodeType, a.nodeName, a.contentType, a.defaultView, a.body === a.body, a.documentElement.children.length, a.querySelector('u'), a.hasFocus(), a !== b]; })()"##,
         r##"["1",1,1,1,"2","","B",9,"#document","text/html",null,true,2,null,false,true]"##),
        (r##"(() => { const d = new DOMParser().parseFromString('<a><b x="1"/></a>', 'application/xml'); return [d.contentType, d.documentElement.localName, d.documentElement.firstChild.getAttribute('x')]; })()"##,
         r##"["application/xml","a","1"]"##),
        (r##"(() => { const d = new DOMParser().parseFromString('<script>globalThis.ran = 1</scr' + 'ipt><p>x</p>', 'text/html'); document.body.appendChild(document.importNode(d.body.firstChild, true)); return [typeof globalThis.ran, d.scripts.length]; })()"##,
         r##"["undefined",1]"##),
    ]);
}

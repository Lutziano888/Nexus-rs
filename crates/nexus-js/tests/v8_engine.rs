//! Only meaningful with `--features v8` and `NEXUS_ENGINE=v8`: the realm really is V8.
#![cfg(feature = "v8")]
use nexus_js::VmScripting;

#[test]
fn v8_runs_real_javascript_the_nexus_engine_lacks() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html("<html><body><p id=a>x</p></body></html>");
    let mut js = VmScripting::new();
    // Spread, destructuring, classes and real typed arrays: V8 has them, the Nexus engine does not.
    js.run(&mut doc, "class A { constructor(...r) { const [x, y] = r; this.s = x + y; } } var a = new A(...[1, 2]); document.getElementById('a').setAttribute('data-s', String(a.s) + '/' + new Uint8Array([1,2,3]).byteLength + '/' + typeof WebAssembly);").unwrap();
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(doc.attr(p, "data-s"), Some("3/3/object"));
}

#[test]
fn realms_may_be_dropped_in_any_order() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    // A new page builds its realm before the old one is dropped.
    let mut doc = nexus_dom::parse_html("<html><body><p id=a>x</p></body></html>");
    let mut old = VmScripting::new();
    old.run(&mut doc, "var one = 1;").unwrap();
    let mut new = VmScripting::new();
    drop(old);
    new.run(&mut doc, "document.getElementById('a').setAttribute('data-k', String(typeof one));").unwrap();
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(doc.attr(p, "data-k"), Some("undefined"));
}

#[test]
fn es2015_class_custom_elements_run_their_constructor_on_the_element() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    // `class` cannot be called without `new`: the upgrade constructs it, and `super()` hands back the element.
    let mut doc = nexus_dom::parse_html("<x-a id=a></x-a>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "class Base extends HTMLElement { constructor(x) { super(); this.base = 1; } } class A extends Base { constructor() { super(); this.logger = 'L'; } connectedCallback() { console.log(this.logger, this.base, this === document.getElementById('a')); } } customElements.define('x-a', A);").unwrap();
    assert_eq!(js.take_console(), vec!["L 1 true".to_string()]);
}

/// What the fast paths of the V8 bindings must still do: the child lists follow every change of the tree, and
/// `contains` answers for the node itself, what is below it and nothing else. (`before`, held from before a move, is
/// live, as in Chrome.)
#[test]
fn child_lists_follow_the_tree_and_contains_looks_upwards() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html("<div id=a>t<p id=b><i id=c></i></p><p id=d></p></div><div id=e></div><pre id=out></pre>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "var by = function (id) { return document.getElementById(id); }; var a = by('a'), b = by('b'), c = by('c'), d = by('d'), e = by('e'); var out = [];
         var lists = function () { return a.children.length + '/' + a.childNodes.length + '/' + e.children.length; };
         out.push(lists(), a.children === a.children, a.childNodes[1] === b, a.lastElementChild === d);
         var before = a.children;
         e.appendChild(d); out.push(lists(), before.length, a.lastElementChild === b);
         a.insertBefore(d, b); out.push(lists(), a.children[0] === d);
         d.remove(); out.push(lists());
         a.textContent = 'x'; out.push(lists());
         a.innerHTML = '<i></i><i></i>'; out.push(lists());
         out.push(document.contains(a), a.contains(a), a.contains(b), b.contains(c), c.contains(b), e.contains(a), a.contains(null));
         a.appendChild(b); out.push(a.contains(c), document.body.contains(c)); b.remove(); out.push(document.body.contains(c), b.contains(c));
         by('out').textContent = out.join(' ');",
    )
    .unwrap();
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("out")).unwrap();
    assert_eq!(
        doc.text_content(p),
        "2/3/0 true true true 1/2/1 1 true 2/3/0 true 1/2/0 0/1/0 2/2/0 true true false true false false false true true false true"
    );
}

#[test]
fn queries_by_id_and_by_position_give_what_matching_gives() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html("<div id=a><ul><li id=x>1</li><li>2</li><li id=x>3</li><li>4</li></ul></div><pre id=out></pre>");
    let mut js = VmScripting::new();
    js.run(
        &mut doc,
        "var a = document.getElementById('a'), out = [];
         var text = function (l) { return Array.prototype.map.call(l, function (e) { return e.textContent; }).join(''); };
         out.push(document.querySelector('#x').textContent, text(document.querySelectorAll('#x')), a.querySelector('#a'), text(a.querySelectorAll(' #x ')));
         out.push(text(a.querySelectorAll('li:nth-child(odd)')), text(a.querySelectorAll('li:nth-last-child(1), li:first-child')), document.querySelector('#none'));
         out.push(text(a.querySelectorAll('ul #x')), text(a.querySelectorAll('li#x:not(:first-child)')));
         document.getElementById('out').textContent = out.join(' ');",
    )
    .unwrap();
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("out")).unwrap();
    assert_eq!(doc.text_content(p), "1 13  13 13 14  13 3");
}

/// Runs the module scripts `entries` of a page at `https://ex.test/dir/` with these files; what they logged.
fn run_modules(entries: &[&str], files: &[(&str, &str)], import_map: Option<&str>) -> Vec<String> {
    let mut doc = nexus_dom::parse_html("<html><body><p id=a>x</p></body></html>");
    let mut set = nexus_js::ModuleSet {
        entries: entries.iter().map(|s| s.to_string()).collect(),
        sources: files.iter().map(|(u, t)| (u.to_string(), t.to_string())).collect(),
        import_map: import_map.map(str::to_string),
    };
    let mut js = VmScripting::new();
    js.set_modules(&mut set, url::Url::parse("https://ex.test/dir/page.html").ok());
    js.run(&mut doc, "addEventListener('DOMContentLoaded', function () { console.log('ready'); })").unwrap();
    let mut out = Vec::new();
    for key in &set.entries {
        if let Err(e) = js.run_module(&mut doc, key) {
            out.push(format!("error: {e}"));
        }
    }
    js.finish_loading(&mut doc);
    for _ in 0..20 {
        js.run_due_timers(&mut doc);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    out.extend(js.take_console());
    out
}

#[test]
fn module_scripts_import_each_other() {
    if !VmScripting::runs_modules() {
        return;
    }
    let out = run_modules(
        &["https://ex.test/dir/app.js", "https://ex.test/dir/second.js"],
        &[
            ("https://ex.test/dir/app.js", "import { add, count } from './lib/math.js'; import def from 'pkg/d.js'; import data from './data.json' with { type: 'json' };
               console.log(add(2, 3), def, data.k, this === undefined, import.meta.url, import.meta.resolve('./x.js'), document.getElementById('a').textContent, count.n);"),
            ("https://ex.test/dir/second.js", "import { count } from './lib/math.js'; await Promise.resolve(); console.log('second', count.n)"),
            ("https://ex.test/dir/lib/math.js", "export const count = { n: 0 }; count.n++; export const add = (a, b) => a + b;"),
            ("https://ex.test/p/d.js", "export default 'dflt'"),
            ("https://ex.test/dir/data.json", "{\"k\": \"v \\u2028\"}"),
        ],
        Some("{\"imports\": {\"pkg/\": \"/p/\"}}"),
    );
    assert_eq!(out, ["5 dflt v \u{2028} true https://ex.test/dir/app.js https://ex.test/dir/x.js x 1", "second 1", "ready"]);
}

#[test]
fn modules_are_imported_at_run_time_and_failures_are_told() {
    if !VmScripting::runs_modules() {
        return;
    }
    let out = run_modules(
        &["https://ex.test/dir/app.js", "https://ex.test/dir/broken.js", "https://ex.test/dir/missing.js", "https://ex.test/dir/throws.js"],
        &[
            ("https://ex.test/dir/app.js", "import('./d.js').then(m => console.log('dyn', m.v)); import('./nope').catch(e => console.log('caught', e.name));
               import('./throws.js').catch(e => console.log('threw', e.message));
               const s = document.createElement('script'); s.type = 'module'; s.textContent = \"import { v } from './d.js'; console.log('inserted', v)\"; document.body.appendChild(s);"),
            ("https://ex.test/dir/d.js", "export const v = 7"),
            ("https://ex.test/dir/broken.js", "let let = 1"),
            ("https://ex.test/dir/missing.js", "import './gone.js'"),
            ("https://ex.test/dir/throws.js", "throw new Error('no')"),
        ],
        None,
    );
    assert!(out[0].starts_with("error: SyntaxError"), "{out:?}");
    assert!(out[1].starts_with("error: TypeError") && out[1].contains("gone.js"), "{out:?}");
    assert_eq!(out[2], "error: Error: no");
    for line in ["dyn 7", "caught TypeError", "threw no", "inserted 7", "ready"] {
        assert!(out.iter().any(|l| l == line), "{line} missing in {out:?}");
    }
}

#[test]
fn modules_come_from_data_and_blob_addresses() {
    if !VmScripting::runs_modules() {
        return;
    }
    let out = run_modules(
        &["https://ex.test/app.js"],
        &[("https://ex.test/app.js", "import { v } from 'data:text/javascript,export%20const%20v%20=%201'; console.log('static', v);
               import('data:text/javascript;base64,ZXhwb3J0IGNvbnN0IHYgPSAn5p2xJw==').then(m => console.log('data', m.v));
               import(URL.createObjectURL(new Blob(['export const v = 3'], { type: 'text/javascript' }))).then(m => console.log('blob', m.v));")],
        None,
    );
    for line in ["static 1", "data 東", "blob 3"] {
        assert!(out.iter().any(|l| l == line), "{line} missing in {out:?}");
    }
}

#[test]
fn search_params_are_iterable_like_a_map() {
    if !VmScripting::runs_modules() {
        return;
    }
    let mut doc = nexus_dom::parse_html("<p></p>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "const p = new URLSearchParams('a=1&b=2'); let c = []; for (const [k, v] of p) c.push(k + v); console.log(c.join(), new Set(p.keys()).size, `${new URLSearchParams(p)}`)").unwrap();
    assert_eq!(js.take_console(), ["a1,b2 2 a=1&b=2"]);
}

/// Somebody else has this thread look at something while a script keeps it busy.
#[test]
fn a_busy_script_is_interrupted_for_a_look() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html("<html><body><p id=a>x</p></body></html>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var one = 1;").unwrap();
    let looks = std::rc::Rc::new(std::cell::Cell::new(0));
    let own = looks.clone();
    let ask = nexus_js::look_while_scripts_run(move || own.set(own.get() + 1)).expect("there were scripts");
    let asking = std::thread::spawn(move || {
        for _ in 0..20 {
            ask();
            ask();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    });
    js.run(&mut doc, "var n = 0; for (var t = Date.now(); Date.now() - t < 400;) n++; document.getElementById('a').setAttribute('data-n', String(n > 0));").unwrap();
    asking.join().unwrap();
    // Not once for each of the 40 calls: two at a time are one.
    assert!((5..=21).contains(&looks.get()), "{} looks", looks.get());
    let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(doc.attr(p, "data-n"), Some("true"));
}

/// V8 compiles WebAssembly on a thread of its own and leaves the answer as a task; the handler uses the page.
#[test]
fn webassembly_compiled_in_the_background_arrives() {
    if std::env::var("NEXUS_ENGINE").map_or(true, |v| v != "v8") {
        return;
    }
    let mut doc = nexus_dom::parse_html("<p id=a></p>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "WebAssembly.instantiate(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])).then(function (r) { document.getElementById('a').id = 'b'; console.log(r.instance instanceof WebAssembly.Instance, document.getElementById('b') !== null); }, function (e) { console.log(String(e)); });").unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut said = Vec::new();
    while said.is_empty() && std::time::Instant::now() < end {
        js.run_due_timers(&mut doc);
        js.run_engine_tasks(&mut doc);
        said = js.take_console();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(said, vec!["true true".to_string()]);
}

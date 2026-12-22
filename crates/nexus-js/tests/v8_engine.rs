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
/// `contains` answers for the node itself, what is below it and nothing else.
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
        "2/3/0 true true true 1/2/1 2 true 2/3/0 true 1/2/0 0/1/0 2/2/0 true true false true false false false true true false true"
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

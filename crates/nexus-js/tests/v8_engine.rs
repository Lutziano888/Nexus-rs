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

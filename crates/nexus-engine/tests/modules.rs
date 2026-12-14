use std::collections::HashMap;

use nexus_css::Device;
use nexus_engine::*;

fn run(html: &str, files: &[(&str, &str)]) -> Vec<String> {
    let map: HashMap<String, Vec<u8>> = files.iter().map(|(u, c)| (u.to_string(), c.as_bytes().to_vec())).collect();
    let base = Url::parse("https://ex.test/dir/page.html").unwrap();
    let mut p = Page::load(html.as_bytes(), None, Some(&base), &MapLoader(map), &Device::DESKTOP);
    p.run_scripts().expect("realm").console()
}

#[test]
fn an_external_module_imports_relative_modules() {
    let out = run(
        "<script type=module src=app.js></script>",
        &[
            ("https://ex.test/dir/app.js", "import { add } from './lib/math.js'; import def, * as ns from './lib/math.js'; console.log(add(2, 3), def, typeof ns.add, import.meta.url)"),
            ("https://ex.test/dir/lib/math.js", "export const add = (a, b) => a + b; export default 'dflt';"),
        ],
    );
    assert_eq!(out, ["5 dflt function https://ex.test/dir/app.js"]);
}

#[test]
fn an_inline_module_uses_an_import_map() {
    let out = run(
        "<script type=importmap>{\"imports\":{\"lib\":\"./lib.js\",\"pkg/\":\"/p/\"}}</script>\
         <script type=module>import x from 'lib'; import { y } from 'pkg/y.js'; console.log(x, y, this === undefined)</script>",
        &[("https://ex.test/dir/lib.js", "export default 'X'"), ("https://ex.test/p/y.js", "export const y = 'Y'")],
    );
    assert_eq!(out, ["X Y true"]);
}

#[test]
fn modules_run_after_classic_scripts_and_dynamic_import_works() {
    let out = run(
        "<script type=module>console.log('module'); import('./d.js').then(m => console.log('dyn', m.v))</script>\
         <script>console.log('classic')</script>",
        &[("https://ex.test/dir/d.js", "export const v = 7")],
    );
    assert_eq!(out, ["classic", "module", "dyn 7"]);
}

#[test]
fn a_missing_module_is_reported_and_other_modules_still_run() {
    let out = run(
        "<script type=module>import './nope.js'</script><script type=module>console.log('ok')</script>",
        &[],
    );
    assert!(out.iter().any(|l| l.starts_with("error:")), "{out:?}");
    assert!(out.contains(&"ok".to_string()));
}

#[test]
fn a_module_error_names_the_position() {
    let out = run("<script type=module src=a.js></script>", &[("https://ex.test/dir/a.js", "const o = null;\nfunction f() { return o.x.y; }\nf();")]);
    let e = out.iter().find(|l| l.starts_with("error:")).expect("error");
    println!("{e}");
    assert!(e.contains("a.js") || e.contains(":2:"), "{e}");
}

#[test]
fn template_content_is_a_fragment() {
    let out = run(
        "<template id=t><b>hi</b></template><script>var t = document.getElementById('t'); var c = t.content; console.log(c.nodeType, c.firstChild.tagName, document.importNode(c, true).firstChild.tagName); var n = document.createElement('template'); n.innerHTML = '<i>x</i>'; console.log(n.content.firstChild.tagName, typeof document.createElement('div').content)</script>",
        &[],
    );
    assert_eq!(out, ["11 B B", "I undefined"]);
}

#[test]
fn constructable_stylesheets_apply() {
    let out = run(
        "<p id=p>x</p><script>var s = new CSSStyleSheet(); s.replaceSync('p { color: red }'); document.adoptedStyleSheets = [s]; console.log(s.cssRules.length, document.adoptedStyleSheets.length, document.querySelectorAll('style[data-adopted]').length)</script>",
        &[],
    );
    assert_eq!(out, ["1 1 1"]);
}

//! `import()` fetches what is not here beside the script thread, with everything it imports, each file once.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use nexus_js::{set_module_fetch, static_imports, ModuleSet, VmScripting};

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[test]
fn what_a_module_needs_to_run_is_not_what_it_may_import_later() {
    let src = "import{a}from\"./a.js\";import './b.js'; export * from './c.js'; const l = () => import('./late.js'), m = import ( \"./later.js\" ); import d from './d.js'";
    assert_eq!(static_imports(src), ["./a.js", "./b.js", "./c.js", "./d.js"]);
}

#[test]
fn import_fetches_a_graph_without_stopping_the_page() {
    if !VmScripting::runs_modules() {
        return;
    }
    set_module_fetch(Box::new(|url| {
        ASKED.lock().unwrap().push(url.to_owned());
        std::thread::sleep(Duration::from_millis(60));
        Some(
            match url.strip_prefix("https://a.test/")? {
                // They import each other, and one is missing something.
                "lazy.js" => "import { b } from './b.js'; import { c } from './c.js'; export const v = b + c;",
                "b.js" => "import './c.js'; export const b = 'b';",
                "c.js" => "import './b.js'; import('./never.js?' + 1); export const c = 'c';",
                "broken.js" => "import './gone.js';",
                "d.json" => "{\"k\": 5}",
                _ => return None,
            }
            .to_owned(),
        )
    }));
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut js = VmScripting::new();
    let main = "https://a.test/main.js";
    let text = "console.log('start'); setTimeout(() => console.log('timer'), 1);
        import('./lazy.js').then((m) => console.log('lazy', m.v)); import('./b.js').then((m) => console.log('b', m.b));
        import('./broken.js').catch((e) => console.log(e.name)); import('./d.json', { with: { type: 'json' } }).then((m) => console.log(m.default.k));";
    let mut set = ModuleSet { entries: vec![main.into()], sources: [(main.to_owned(), text.to_owned())].into(), import_map: None };
    js.set_modules(&mut set, url::Url::parse("https://a.test/").ok());
    let started = Instant::now();
    js.run_module(&mut doc, main).unwrap();
    assert!(started.elapsed() < Duration::from_millis(50), "import() held the page up: {:?}", started.elapsed());
    let mut said = Vec::new();
    while said.len() < 6 && started.elapsed() < Duration::from_secs(5) {
        js.run_due_timers(&mut doc);
        said.extend(js.take_console().into_iter().filter(|l| !l.contains("caught") && !l.contains("rejection")));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(said[..2], ["start", "timer"]);
    for line in ["lazy bc", "b b", "TypeError", "5"] {
        assert!(said.iter().any(|l| l == line), "{line} missing in {said:?}");
    }
    let mut asked = ASKED.lock().unwrap().clone();
    asked.retain(|u| !u.contains("never"));
    asked.sort();
    assert_eq!(asked, ["b.js", "broken.js", "c.js", "d.json", "gone.js", "lazy.js"].map(|f| format!("https://a.test/{f}")));
}

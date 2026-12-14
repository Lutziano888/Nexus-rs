use nexus_dom::parse_html;
use nexus_js::{set_module_fetch, ModuleSet, Scripting};

#[test]
fn a_module_nobody_prefetched_is_fetched_when_imported() {
    set_module_fetch(Box::new(|url| (url == "https://a.test/lazy/x.js").then(|| "export const v = 42;".to_string())));
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/");
    let mut set = ModuleSet::default();
    set.entries.push("https://a.test/main.js".into());
    set.sources.insert(
        "https://a.test/main.js".into(),
        "const n = 'x'; import(`./lazy/${n}.js`).then(m => console.log('got', m.v)); import('./nope.js').catch(e => console.log('miss'));".into(),
    );
    let out = s.run_modules(&mut doc, set, url::Url::parse("https://a.test/").ok());
    assert!(out.iter().all(|(_, r)| r.is_ok()), "{out:?}");
    s.run_due_timers(&mut doc, std::time::Instant::now() + std::time::Duration::from_secs(1));
    let log = s.take_console();
    assert!(log.contains(&"got 42".to_string()) && log.contains(&"miss".to_string()), "{log:?}");
}

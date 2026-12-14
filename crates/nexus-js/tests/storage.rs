use nexus_dom::parse_html;
use nexus_js::{set_storage_dir, Scripting};

fn run(url: &str, js: &str) -> Vec<String> {
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location(url);
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    s.take_console()
}

#[test]
fn local_storage_survives_a_new_realm_and_is_kept_per_origin() {
    let dir = std::env::temp_dir().join(format!("nexus-storage-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    set_storage_dir(dir.clone());
    // Basic API, property access and the length/key bookkeeping.
    let out = run(
        "https://a.test/x",
        "localStorage.setItem('k', 'v'); localStorage.n = 5; console.log(localStorage.getItem('k'), localStorage.n, localStorage.length, localStorage.key(0), 'k' in localStorage, Object.keys(localStorage).join());
         localStorage.removeItem('n'); console.log(localStorage.length, localStorage.getItem('n'));
         sessionStorage.setItem('s', '1'); console.log(sessionStorage.length)",
    );
    assert_eq!(out, ["v 5 2 k true k,n", "1 null", "1"]);
    // A new realm for the same origin sees the data, another origin and sessionStorage do not.
    assert_eq!(run("https://a.test/y", "console.log(localStorage.getItem('k'), sessionStorage.length)"), ["v 0"]);
    assert_eq!(run("https://b.test/", "console.log(localStorage.getItem('k'), localStorage.length)"), ["null 0"]);
    // clear() persists too.
    run("https://a.test/", "localStorage.clear()");
    assert_eq!(run("https://a.test/", "console.log(localStorage.length)"), ["0"]);
    // Over quota throws.
    assert_eq!(run("https://a.test/", "try { localStorage.setItem('big', 'x'.repeat(3000000)) } catch (e) { console.log(e.name) }"), ["QuotaExceededError"]);
    let _ = std::fs::remove_dir_all(&dir);
}

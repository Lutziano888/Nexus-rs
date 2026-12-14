use std::sync::{Arc, Mutex};

use nexus_dom::parse_html;
use nexus_js::{set_cookie_hooks, Scripting};

#[test]
fn document_cookie_goes_through_the_hooks_with_the_page_url() {
    let sets = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let log = sets.clone();
    set_cookie_hooks(
        Box::new(|url| format!("from={url}")),
        Box::new(move |url, c| log.lock().unwrap().push((url.to_string(), c.to_string()))),
    );
    let mut doc = parse_html("<body></body>");
    let mut s = Scripting::new();
    s.set_location("https://a.test/p?q=1");
    s.run(&mut doc, "document.cookie = 'x=1; Path=/'; console.log(document.cookie)").unwrap();
    assert_eq!(s.take_console(), ["from=https://a.test/p?q=1"]);
    assert_eq!(*sets.lock().unwrap(), [("https://a.test/p?q=1".to_string(), "x=1; Path=/".to_string())]);
}

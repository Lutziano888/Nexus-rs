//! `prefers-color-scheme` for scripts. A file of its own: the wish is the same for all pages of a process.

#[test]
fn match_media_knows_that_the_user_prefers_dark_pages() {
    let mut doc = nexus_dom::parse_html("<body></body>");
    let mut js = nexus_js::VmScripting::new();
    let code = "q = matchMedia('(prefers-color-scheme: dark)'); console.log(q.matches, matchMedia('(prefers-color-scheme: light)').matches, matchMedia('(prefers-color-scheme)').matches)";
    js.run(&mut doc, code).unwrap();
    nexus_js::set_prefers_dark(true);
    js.run(&mut doc, "console.log(q.matches)").unwrap();
    js.run(&mut doc, code).unwrap();
    assert_eq!(js.take_console(), ["false true true", "true", "true false true"]);
}

use std::path::PathBuf;

use nexus_engine::*;

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

fn target(s: &str) -> Target {
    Target::Url(url(s))
}

fn korpus() -> PathBuf {
    std::env::temp_dir().join("nexus-nav-korpus").join("a.html")
}

fn gen_of(actions: &[Action]) -> u64 {
    match actions {
        [Action::Load { generation, .. }] => *generation,
        other => panic!("expected one Load, got {other:?}"),
    }
}

#[test]
fn input_is_interpreted() {
    let t = |s: &str| interpret_input(s, Search::default());
    assert_eq!(t("  https://a.de/x#k "), Some((target("https://a.de/x"), Some("k".to_string()))));
    assert_eq!(t("de.wikipedia.org/wiki/Rust"), Some((target("https://de.wikipedia.org/wiki/Rust"), None)));
    assert_eq!(t("müller.de"), Some((target("https://xn--mller-kva.de/"), None)));
    assert_eq!(t("localhost:8080/x"), Some((target("https://localhost:8080/x"), None)));
    assert_eq!(t("192.168.0.1"), Some((target("https://192.168.0.1/"), None)));
    assert_eq!(t("rust"), Some((target("https://start.duckduckgo.com/?q=rust"), None)));
    assert_eq!(
        t("Borrow Checker"),
        Some((target("https://start.duckduckgo.com/?q=Borrow+Checker"), None))
    );
    let win = r"D:\a b.html";
    assert_eq!(t(win), Some((Target::File(PathBuf::from(win)), None)));
    let unc = r"\\server\share\x.html";
    assert_eq!(t(unc), Some((Target::File(PathBuf::from(unc)), None)));
    assert!(matches!(t("file:///D:/x.html"), Some((Target::File(_), None))));
    assert_eq!(t(""), None);
    assert_eq!(t("   "), None);
    let long = "a".repeat(10_000);
    assert_eq!(t(&long), Some((Target::Url(Search::DuckDuckGo.url(&long)), None)));
}

#[test]
fn what_is_no_address_goes_to_the_chosen_search_engine() {
    let t = |s: Search| interpret_input("a b&c", s).unwrap().0;
    assert_eq!(t(Search::Google), target("https://www.google.com/search?q=a+b%26c"));
    assert_eq!(t(Search::Yahoo), target("https://search.yahoo.com/search?p=a+b%26c"));
    for s in Search::ALL {
        assert_eq!(Search::named(&format!("{}\n", s.name())), Some(s));
        assert_eq!(interpret_input("a.de", s).unwrap().0, target("https://a.de/"));
        assert_eq!(interpret_input(s.home(), s).unwrap().0, target(s.home()));
    }
    assert_eq!((Search::named("else"), Search::default()), (None, Search::DuckDuckGo));
}

#[test]
fn the_pages_of_the_browser_itself_have_addresses_no_page_of_the_web_leads_to() {
    let own = "lazuli://settings?look=dark";
    assert_eq!(interpret_input(own, Search::default()), Some((target(own), None)));
    assert_eq!(interpret_input("lazuli:x", Search::default()).unwrap().0, target("https://start.duckduckgo.com/?q=lazuli%3Ax"));
    assert!(!link_allowed(&url("https://x/a"), &url(own)));
}

#[test]
fn fragment_only_compares_without_fragment() {
    let doc = url("https://x/a");
    assert!(fragment_only(&doc, &url("https://x/a#k")));
    assert!(!fragment_only(&doc, &url("https://x/a")));
    assert!(!fragment_only(&doc, &url("https://x/b#k")));
    assert_eq!(split_fragment(&url("https://x/a#k")), (url("https://x/a"), Some("k".to_string())));
    assert_eq!(split_fragment(&url("https://x/a")), (url("https://x/a"), None));
}

#[test]
fn links_allowed_by_scheme() {
    let web = url("https://x/a");
    for ok in ["http://y/", "https://y/"] {
        assert!(link_allowed(&web, &url(ok)), "{ok}");
    }
    for bad in ["file:///D:/x.html", "javascript:alert(1)", "mailto:a@b.de", "tel:123", "data:text/html,hi"] {
        assert!(!link_allowed(&web, &url(bad)), "{bad}");
    }
    assert!(link_allowed(&url("file:///D:/a.html"), &url("file:///D:/b.html")));
}

#[test]
fn history_moves_and_truncates() {
    let mut h = History::new();
    assert!(h.current().is_none());
    assert!(h.back().is_none());
    for s in ["https://x/a", "https://x/b", "https://x/c"] {
        h.push(target(s), None);
    }
    assert_eq!(h.back().unwrap().target, target("https://x/b"));
    assert_eq!(h.back().unwrap().target, target("https://x/a"));
    assert!(h.back().is_none());
    assert_eq!(h.current().unwrap().target, target("https://x/a"));
    assert!(!h.can_back() && h.can_forward());
    assert_eq!(h.forward().unwrap().target, target("https://x/b"));
    h.push(target("https://x/d"), Some("f".to_string()));
    assert!(!h.can_forward() && h.can_back());
    h.set_scroll(50.0);
    assert_eq!(h.current().unwrap().scroll, 50.0);
    assert_eq!(h.current().unwrap().fragment.as_deref(), Some("f"));
    assert_eq!(h.back().unwrap().target, target("https://x/b"));
    assert_eq!(h.back().unwrap().target, target("https://x/a"));
    assert!(h.back().is_none());

    let mut h = History::new();
    for i in 0..150 {
        h.push(target(&format!("https://x/{i}")), None);
    }
    let mut n = 1;
    while h.back().is_some() {
        n += 1;
    }
    assert_eq!(n, History::MAX);
    assert_eq!(h.current().unwrap().target, target("https://x/50"));
}

#[test]
fn stale_results_are_dropped() {
    let mut n = Navigator::new();
    let n1 = n.start();
    let n2 = n.start();
    assert!(!n.accept(n1));
    assert!(n.accept(n2));

    let mut s = Session::new();
    let g1 = gen_of(&s.open(target("https://x/a"), None, 0.0));
    let g2 = gen_of(&s.open(target("https://x/b"), None, 0.0));
    assert!(s.loading());
    assert_eq!(s.loaded(g1, url("https://x/a"), url("https://x/a")), None);
    assert_eq!(s.loaded(g2, url("https://x/b"), url("https://x/b")), Some(vec![Action::ScrollTo(0.0)]));
    assert!(!s.loading());
    assert_eq!(s.bar_text(), "https://x/b");
}

#[test]
fn session_anchor_links_only_scroll() {
    let mut s = Session::new();
    let g = gen_of(&s.open(Target::File(korpus()), None, 0.0));
    let file_url = Url::from_file_path(korpus()).unwrap();
    s.loaded(g, file_url, url("https://x.test/a")).unwrap();
    assert!(!s.can_back());

    assert_eq!(s.link(&url("https://x.test/a#k"), 120.0), vec![Action::ScrollToAnchor("k".to_string())]);
    assert!(!s.loading());
    assert!(s.can_back());
    assert_eq!(s.back(300.0), vec![Action::ScrollTo(120.0)]);
    assert!(!s.loading());
    assert_eq!(s.forward(120.0), vec![Action::ScrollTo(300.0)]);

    match s.link(&url("https://x.test/b"), 0.0).as_slice() {
        [Action::Load { target, .. }] => assert_eq!(*target, self::target("https://x.test/b")),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.link(&url("javascript:x"), 0.0), vec![]);
}

#[test]
fn session_restores_scroll_after_back() {
    let mut s = Session::new();
    let a = target("https://x/a");
    let g = gen_of(&s.open(a.clone(), None, 0.0));
    s.loaded(g, url("https://x/a"), url("https://x/a")).unwrap();
    let g = gen_of(&s.open(target("https://x/b"), None, 500.0));
    s.loaded(g, url("https://x/b"), url("https://x/b")).unwrap();
    let actions = s.back(0.0);
    assert_eq!(actions.len(), 1);
    assert!(matches!(&actions[0], Action::Load { target, .. } if *target == a));
    let g = gen_of(&actions);
    assert_eq!(s.loaded(g, url("https://x/a"), url("https://x/a")), Some(vec![Action::ScrollTo(500.0)]));
}

#[test]
fn session_scrolls_to_fragment_after_fresh_load() {
    let mut s = Session::new();
    let g = gen_of(&s.open(target("https://x/a"), Some("k".to_string()), 0.0));
    assert_eq!(s.bar_text(), "https://x/a#k");
    assert_eq!(
        s.loaded(g, url("https://x/a"), url("https://x/a")),
        Some(vec![Action::ScrollToAnchor("k".to_string())])
    );
    assert!(s.bar_text().ends_with("#k"));
}

#[test]
fn session_shows_redirect_target() {
    let mut s = Session::new();
    let g = gen_of(&s.open(target("http://x/old"), None, 0.0));
    assert_eq!(s.bar_text(), "http://x/old");
    s.loaded(g, url("http://x/new"), url("http://x/new")).unwrap();
    assert_eq!(s.bar_text(), "http://x/new");
    // The history entry holds the final URL: reloading via back/forward goes there.
    let g = gen_of(&s.open(target("http://x/other"), None, 0.0));
    s.loaded(g, url("http://x/other"), url("http://x/other")).unwrap();
    assert!(matches!(&s.back(0.0)[..], [Action::Load { target, .. }] if *target == self::target("http://x/new")));
}

fn show(s: &mut Session, actions: Vec<Action>, u: &str) {
    let g = gen_of(&actions);
    s.loaded(g, url(u), url(u)).unwrap();
}

#[test]
fn superseded_load_leaves_no_history_entry() {
    let mut s = Session::new();
    let a = s.open(target("https://x/a"), None, 0.0);
    show(&mut s, a, "https://x/a");
    s.open(target("https://x/b"), None, 500.0);
    // The user scrolled A to 900 while B was loading, then opened C.
    let c = s.open(target("https://x/c"), None, 900.0);
    show(&mut s, c, "https://x/c");
    assert!(s.can_back());
    let back = s.back(0.0);
    assert!(matches!(&back[..], [Action::Load { target, .. }] if *target == self::target("https://x/a")));
    assert_eq!(s.loaded(gen_of(&back), url("https://x/a"), url("https://x/a")), Some(vec![Action::ScrollTo(900.0)]));
    assert!(!s.can_back());
}

#[test]
fn back_during_load_keeps_real_scroll() {
    let mut s = Session::new();
    let g = gen_of(&s.open(target("https://x/a"), None, 0.0));
    s.loaded(g, url("https://x/a"), url("https://x/a")).unwrap();
    s.link(&url("https://x/a#k"), 100.0);
    // A#k is shown at 900 while B loads; back goes to A on the same page.
    let b = gen_of(&s.open(target("https://x/b"), None, 900.0));
    assert_eq!(s.back(900.0), vec![Action::ScrollTo(100.0)]);
    assert!(!s.loading());
    assert_eq!(s.loaded(b, url("https://x/b"), url("https://x/b")), None);
    assert_eq!(s.forward(100.0), vec![Action::ScrollTo(900.0)]);

    // Back to an earlier page during a load stores the shown page's scroll.
    let mut s = Session::new();
    let z = s.open(target("https://x/z"), None, 0.0);
    show(&mut s, z, "https://x/z");
    let a = s.open(target("https://x/a"), None, 10.0);
    show(&mut s, a, "https://x/a");
    s.open(target("https://x/b"), None, 500.0);
    let back = s.back(900.0);
    assert!(matches!(&back[..], [Action::Load { target, .. }] if *target == self::target("https://x/z")));
    assert!(s.loaded(gen_of(&back), url("https://x/z"), url("https://x/z")).is_some());
    let fwd = s.forward(0.0);
    assert_eq!(s.loaded(gen_of(&fwd), url("https://x/a"), url("https://x/a")), Some(vec![Action::ScrollTo(900.0)]));
}

#[test]
fn anchor_during_load_cancels_it_without_ghost_entry() {
    let mut s = Session::new();
    let g = gen_of(&s.open(target("https://x/a"), None, 0.0));
    s.loaded(g, url("https://x/a"), url("https://x/a")).unwrap();
    let b = gen_of(&s.open(target("https://x/b"), None, 0.0));
    assert_eq!(s.link(&url("https://x/a#k"), 700.0), vec![Action::ScrollToAnchor("k".to_string())]);
    assert!(!s.loading());
    assert_eq!(s.loaded(b, url("https://x/b"), url("https://x/b")), None);
    assert_eq!(s.bar_text(), "https://x/a#k");
    assert!(s.can_back() && !s.can_forward());
    assert_eq!(s.back(800.0), vec![Action::ScrollTo(700.0)]);
    assert!(!s.can_back());
}

/// A session showing `pages` one after another, the last one shown.
fn visited(pages: &[&str]) -> Session {
    let mut s = Session::new();
    for p in pages {
        let actions = s.open(target(p), None, 0.0);
        show(&mut s, actions, p);
    }
    s
}

fn load_target(actions: &[Action]) -> &Target {
    match actions {
        [Action::Load { target, .. }] => target,
        other => panic!("expected one Load, got {other:?}"),
    }
}

#[test]
fn quick_backs_step_from_the_pending_entry() {
    let mut s = visited(&["https://x/a", "https://x/b", "https://x/c", "https://x/d"]);
    // d stays shown at 400 while the loads run.
    let first = s.back(400.0);
    assert_eq!(*load_target(&first), target("https://x/c"));
    assert_eq!(*load_target(&s.back(400.0)), target("https://x/b"));
    let last = s.back(400.0);
    assert_eq!(*load_target(&last), target("https://x/a"));
    assert!(!s.can_back() && s.can_forward());
    assert_eq!(s.back(400.0), vec![]);
    assert_eq!(s.loaded(gen_of(&first), url("https://x/c"), url("https://x/c")), None);
    assert_eq!(s.loaded(gen_of(&last), url("https://x/a"), url("https://x/a")), Some(vec![Action::ScrollTo(0.0)]));
    assert_eq!(s.bar_text(), "https://x/a");
    // The scroll position went to d, the page shown at the time.
    for step in ["https://x/b", "https://x/c", "https://x/d"] {
        let fwd = s.forward(0.0);
        assert_eq!(*load_target(&fwd), target(step));
        let scroll = if step == "https://x/d" { 400.0 } else { 0.0 };
        assert_eq!(s.loaded(gen_of(&fwd), url(step), url(step)), Some(vec![Action::ScrollTo(scroll)]));
    }
}

#[test]
fn quick_back_back_forward_lands_one_back() {
    let mut s = visited(&["https://x/a", "https://x/b", "https://x/c", "https://x/d"]);
    s.back(0.0);
    s.back(0.0);
    let fwd = s.forward(0.0);
    assert_eq!(*load_target(&fwd), target("https://x/c"));
    s.loaded(gen_of(&fwd), url("https://x/c"), url("https://x/c")).unwrap();
    assert_eq!(s.bar_text(), "https://x/c");
    assert!(s.can_back() && s.can_forward());
    assert_eq!(*load_target(&s.forward(0.0)), target("https://x/d"));

    // Stepping back onto the shown page cancels the pending load and scrolls.
    let mut s = visited(&["https://x/a", "https://x/b"]);
    let back = s.back(250.0);
    assert_eq!(s.forward(260.0), vec![Action::ScrollTo(260.0)]);
    assert!(!s.loading());
    assert_eq!(s.loaded(gen_of(&back), url("https://x/a"), url("https://x/a")), None);
    assert!(s.can_back() && !s.can_forward());
}

#[test]
fn anchor_link_during_a_history_load_pushes_after_the_shown_entry() {
    let mut s = visited(&["https://x/a", "https://x/b", "https://x/c", "https://x/d"]);
    let back = s.back(0.0);
    show(&mut s, back, "https://x/c");
    assert!(s.can_forward());
    // c is shown, d lies ahead; back to b starts a load, then an anchor link on c.
    let pending = s.back(300.0);
    assert_eq!(s.link(&url("https://x/c#k"), 300.0), vec![Action::ScrollToAnchor("k".to_string())]);
    assert!(!s.loading());
    assert_eq!(s.loaded(gen_of(&pending), url("https://x/b"), url("https://x/b")), None);
    assert_eq!(s.bar_text(), "https://x/c#k");
    assert!(s.can_back() && !s.can_forward(), "d was dropped like for any new entry");
    assert_eq!(s.back(0.0), vec![Action::ScrollTo(300.0)]);
    assert_eq!(*load_target(&s.back(0.0)), target("https://x/b"));
}

#[test]
fn a_suspended_session_resumes_its_entry_with_the_scroll_position() {
    let mut s = Session::new();
    let g = gen_of(&s.open(target("https://a.de/1"), None, 0.0));
    s.loaded(g, url("https://a.de/1"), url("https://a.de/1")).unwrap();
    let g = gen_of(&s.open(target("https://a.de/2"), None, 0.0));
    s.loaded(g, url("https://a.de/2"), url("https://a.de/2")).unwrap();
    s.suspend(340.0);
    assert!(!s.loading());
    assert_eq!(s.bar_text(), "https://a.de/2");
    assert!(s.can_back());
    let actions = s.resume();
    assert!(matches!(&actions[..], [Action::Load { target: t, .. }] if *t == target("https://a.de/2")));
    assert!(s.resume().is_empty(), "already loading");
    let g = gen_of(&actions);
    let after = s.loaded(g, url("https://a.de/2"), url("https://a.de/2")).unwrap();
    assert_eq!(after, vec![Action::ScrollTo(340.0)]);
    assert!(s.can_back() && !s.can_forward());
    assert!(s.resume().is_empty(), "page on display");
    assert!(Session::new().resume().is_empty());
}

#[test]
fn a_page_that_moves_on_by_itself_gives_its_place_in_the_history() {
    let mut s = Session::new();
    let mut show = |s: &mut Session, actions: Vec<Action>, at: &str| {
        s.loaded(gen_of(&actions), url(at), url(at)).expect("current load");
    };
    let first = s.open(target("https://a.de/1"), None, 0.0);
    show(&mut s, first, "https://a.de/1");
    let wait = s.open(target("https://a.de/wait"), None, 0.0);
    show(&mut s, wait, "https://a.de/wait");
    let on = s.refresh(Some(&url("https://a.de/done#k")), 40.0);
    assert!(matches!(&on[..], [Action::Load { target: t, .. }] if *t == target("https://a.de/done")));
    show(&mut s, on, "https://a.de/done");
    assert_eq!(s.bar_text(), "https://a.de/done#k");
    let back = s.back(0.0);
    assert!(matches!(&back[..], [Action::Load { target: t, .. }] if *t == target("https://a.de/1")));
    show(&mut s, back, "https://a.de/1");
    // Without an address the page itself is loaded again; a web page cannot send the window to a local file.
    let again = s.refresh(None, 0.0);
    assert!(matches!(&again[..], [Action::Load { target: t, .. }] if *t == target("https://a.de/1")));
    assert!(s.refresh(Some(&url("file:///C:/x.html")), 0.0).is_empty());
}


#[test]
fn reload_keeps_the_place_in_the_history_and_on_the_page() {
    let mut s = Session::new();
    assert!(s.reload(0.0).is_empty(), "nothing to load again");
    let first = s.open(target("https://a.de/1"), None, 0.0);
    show(&mut s, first, "https://a.de/1");
    let second = s.open(target("https://a.de/2"), Some("part".to_owned()), 0.0);
    show(&mut s, second, "https://a.de/2");
    let again = s.reload(300.0);
    let [Action::Load { generation, target: t }] = &again[..] else { panic!("{again:?}") };
    assert_eq!(*t, target("https://a.de/2"));
    assert_eq!(s.bar_text(), "https://a.de/2#part");
    assert_eq!(s.loaded(*generation, url("https://a.de/2"), url("https://a.de/2")), Some(vec![Action::ScrollTo(300.0)]));
    assert_eq!(s.bar_text(), "https://a.de/2#part");
    assert!(s.can_back() && !s.can_forward());
    // A page on its way starts over, the one shown stays.
    let third = s.open(target("https://a.de/3"), None, 0.0);
    let over = s.reload(0.0);
    assert!(matches!(&over[..], [Action::Load { target: t, .. }] if *t == target("https://a.de/3")));
    let Action::Load { generation, .. } = &third[0] else { panic!() };
    assert_eq!(s.loaded(*generation, url("https://a.de/3"), url("https://a.de/3")), None, "the first try is stale");
    show(&mut s, over, "https://a.de/3");
    assert_eq!(s.bar_text(), "https://a.de/3");
}

#[test]
fn a_page_that_changes_its_address_is_reloaded_from_there() {
    let u = |s: &str| Url::parse(s).expect("url");
    let mut s = Session::new();
    s.open(Target::Url(u("https://a.test/list")), None, 0.0);
    s.loaded(1, u("https://a.test/list"), u("https://a.test/list")).expect("shown");
    s.page_address(&u("https://a.test/item?id=2#part"));
    assert_eq!(s.bar_text(), "https://a.test/item?id=2#part");
    // Another origin's address is no page's to take.
    s.page_address(&u("https://bank.test/"));
    assert_eq!(s.bar_text(), "https://a.test/item?id=2#part");
    assert!(!s.can_back(), "no page was left");
}

#[test]
fn the_start_page_is_built_in_has_no_address_and_is_no_place_to_go_back_to() {
    let (home, fragment) = interpret_input(START, Search::default()).unwrap();
    assert_eq!((&home, fragment), (&target(START), None));
    let mut s = Session::new();
    let g = gen_of(&s.open(home, None, 0.0));
    assert_eq!(s.bar_text(), "");
    s.loaded(g, url(START), url(START)).unwrap();
    assert_eq!(s.bar_text(), "");
    // The next page takes its place.
    let g = gen_of(&s.open(target("https://x/a"), None, 0.0));
    s.loaded(g, url("https://x/a"), url("https://x/a")).unwrap();
    assert!(!s.can_back() && !s.can_forward());
    assert_eq!(s.bar_text(), "https://x/a");
    let g = gen_of(&s.open(target("https://x/b"), None, 0.0));
    s.loaded(g, url("https://x/b"), url("https://x/b")).unwrap();
    assert!(s.can_back());
    // A page cannot lead there.
    assert!(!link_allowed(&url("https://x/a"), &url(START)));
    assert!(s.link(&url(START), 0.0).is_empty());
}

#[test]
fn a_stopped_load_leaves_the_page_shown() {
    let mut s = Session::new();
    let first = gen_of(&s.open(target("https://x/a"), None, 0.0));
    assert!(!s.stop(), "there is no page yet");
    assert_eq!(s.loaded(first, url("https://x/a"), url("https://x/a")), None);
    let g = gen_of(&s.open(target("https://x/a"), None, 0.0));
    s.loaded(g, url("https://x/a"), url("https://x/a")).unwrap();
    let g = gen_of(&s.open(target("https://x/b"), None, 0.0));
    assert!(s.stop() && !s.loading());
    assert_eq!(s.bar_text(), "https://x/a");
    assert_eq!(s.loaded(g, url("https://x/b"), url("https://x/b")), None);
}

#[test]
fn a_tab_in_the_background_waits_with_its_page_until_it_is_looked_at() {
    let (target, fragment) = interpret_input("https://a.de/x#y", Search::default()).unwrap();
    let mut tab = Session::waiting(target, fragment);
    assert!(!tab.loading() && !tab.can_back());
    assert_eq!(tab.bar_text(), "https://a.de/x#y");
    assert!(matches!(&tab.resume()[..], [Action::Load { target: Target::Url(u), .. }] if u.as_str() == "https://a.de/x"));
}

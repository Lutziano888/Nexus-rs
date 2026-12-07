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
    let t = |s: &str| interpret_input(s).map(|(t, f)| (t, f));
    assert_eq!(t("  https://a.de/x#k "), Some((target("https://a.de/x"), Some("k".to_string()))));
    assert_eq!(t("de.wikipedia.org/wiki/Rust"), Some((target("https://de.wikipedia.org/wiki/Rust"), None)));
    assert_eq!(t("müller.de"), Some((target("https://xn--mller-kva.de/"), None)));
    assert_eq!(t("localhost:8080/x"), Some((target("https://localhost:8080/x"), None)));
    assert_eq!(t("192.168.0.1"), Some((target("https://192.168.0.1/"), None)));
    assert_eq!(t("rust"), Some((Target::Url(search_url("rust")), None)));
    assert_eq!(
        t("Borrow Checker"),
        Some((target("https://html.duckduckgo.com/html/?q=Borrow+Checker"), None))
    );
    let win = r"D:\a b.html";
    assert_eq!(t(win), Some((Target::File(PathBuf::from(win)), None)));
    let unc = r"\\server\share\x.html";
    assert_eq!(t(unc), Some((Target::File(PathBuf::from(unc)), None)));
    assert!(matches!(t("file:///D:/x.html"), Some((Target::File(_), None))));
    assert_eq!(t(""), None);
    assert_eq!(t("   "), None);
    let long = "a".repeat(10_000);
    assert_eq!(t(&long), Some((Target::Url(search_url(&long)), None)));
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

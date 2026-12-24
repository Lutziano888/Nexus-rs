//! Restyling only what the changes of a script can reach gives the same styles as styling everything again.

use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

fn node(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).unwrap()
}

/// Styles `html` with `css`, runs `mutate` on the document and styles again from the changes it made; every
/// element must then have the style a full computation gives. Returns how many elements were looked at again.
fn check(html: &str, css: &str, mutate: impl Fn(&mut Document)) -> usize {
    let mut d = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let device = Device::DESKTOP;
    let ix = Interaction::default();
    let index = RuleIndex::new(&[&sheet], &device);
    let old = compute_styles_indexed(&d, &index, &nexus_css::Scopes::default(), &device, ix);
    d.track_changes();
    mutate(&mut d);
    let loose = d.take_loose();
    let changes = d.take_changes().expect("the changes are known");
    let dirty = dirty_for_changes(&d, &changes, index.reach());
    let gone = gone_nodes(&d, &changes, loose).expect("no slots");
    let scopes = nexus_css::Scopes::default();
    let full = compute_styles_indexed(&d, &index, &scopes, &device, ix);
    for (way, partial) in [
        ("everywhere", recompute_styles(&d, &index, &scopes, &device, ix, &old, &dirty)),
        ("changes only", recompute_changed(&d, &index, &scopes, &device, ix, &old, &dirty, &gone)),
    ] {
        same(&d, &partial, &full, way);
    }
    dirty.len()
}

fn same(d: &Document, partial: &StyleMap, full: &StyleMap, way: &str) {
    for i in 0..d.len() {
        let n = NodeId::from_index(i);
        let name = format!("{way}: node {i} <{}> id={:?}", d.local_name(n).unwrap_or("-"), d.attr(n, "id"));
        assert_eq!(partial.get(n), full.get(n), "{name}: style");
        assert_eq!(partial.before(n), full.before(n), "{name}: ::before");
        assert_eq!(partial.after(n), full.after(n), "{name}: ::after");
    }
}

/// Elements that come, go, move and are taken apart outside of the document, change their classes and are hidden, many
/// at a time and in any order: looking only at what changed gives what styling everything gives.
#[test]
fn any_changes_give_what_styling_everything_gives() {
    let css = "li:first-child{color:red} .a > .b{margin:1px} .a .c{padding:2px} .b + *{color:blue} .hide{display:none} .thru{display:contents}
        .flex{display:flex} .c::before{content:'x'} .a:empty{width:3px} .big{font-size:2em} span{width:1em} p:nth-last-child(2){height:4px}
        .c ~ .a span{color:green} [title] .b{--v:7px} .b{margin-left:var(--v, 1px)} :not(.a) > span::after{content:'y'}";
    let sheet = parse_stylesheet(css, Origin::Author);
    let (device, ix, scopes) = (Device::DESKTOP, Interaction::default(), nexus_css::Scopes::default());
    let index = RuleIndex::new(&[&sheet], &device);
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    for seed in 1..=seeds {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut d = parse_html("<div class=a><ul><li>1<li class=c>2</ul><p class=b><span>x</span></p></div><div class=flex><p><span></span></p></div>");
        let mut all: Vec<NodeId> = d.descendants(d.find_first("body").unwrap()).filter(|&n| d.element(n).is_some()).collect();
        let body = all.remove(0);
        let mut styles = compute_styles_indexed(&d, &index, &scopes, &device, ix);
        d.track_changes();
        for step in 0..30 {
            for _ in 0..1 + next(5) {
                let (n, at) = (all[next(all.len())], if next(8) == 0 { body } else { all[next(all.len())] });
                match next(11) {
                    0 | 1 => {
                        let class = ["a", "b", "c", "a b", "hide", "thru", "flex", "big", "thru c", ""][next(10)];
                        d.set_attr(n, "class", class);
                    }
                    2 => d.detach(n),
                    3 | 4 if !d.is_inclusive_descendant(at, n) => d.append(at, n),
                    5 if at != body && d.node(at).parent.is_some() && !d.is_inclusive_descendant(at, n) => d.insert_before(at, n),
                    6 => {
                        let new = d.create_element(["p", "li", "span", "div"][next(4)]);
                        d.append(at, new);
                        all.push(new);
                    }
                    7 => {
                        d.set_attr(n, "title", "t");
                    }
                    // In and out again, alone or with something from elsewhere in it, and what is beside it goes too.
                    8 | 9 => {
                        let new = d.create_element(["p", "li", "span", "div"][next(4)]);
                        if at != body && d.node(at).parent.is_some() { d.insert_before(at, new) } else { d.append(at, new) }
                        if next(3) == 0 {
                            d.detach(at);
                        }
                        if next(3) == 0 && !d.is_inclusive_descendant(new, n) {
                            d.append(new, n);
                        }
                        if next(4) != 0 {
                            d.detach(new);
                        }
                        all.push(new);
                    }
                    _ => d.remove_attr(n, "title"),
                }
            }
            let loose = d.take_loose();
            let changes = d.take_changes().expect("known");
            let dirty = dirty_for_changes(&d, &changes, index.reach());
            let gone = gone_nodes(&d, &changes, loose).expect("no slots");
            styles = recompute_changed(&d, &index, &scopes, &device, ix, &styles, &dirty, &gone);
            same(&d, &styles, &compute_styles_indexed(&d, &index, &nexus_css::Scopes::default(), &device, ix), &format!("seed {seed} step {step}"));
        }
    }
}

const LIST: &str = "<div id=box><ul id=list><li id=a>a</li><li id=b>b</li><li id=c>c</li></ul><p id=p>p</p><div id=empty></div></div>";

#[test]
fn a_class_reaches_descendants_and_children() {
    let css = "#box.on li{color:red} #box.on > p{color:blue} li{color:black}";
    check(LIST, css, |d| {
        let b = node(d, "box");
        d.set_attr(b, "class", "on");
    });
}

#[test]
fn a_class_reaches_following_siblings() {
    let css = "ul.on + p{color:red} ul.on ~ div{color:blue} li.hot + li{color:green}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "class", "on");
        let a = node(d, "a");
        d.set_attr(a, "class", "hot");
    });
}

/// What is gone has no style any more, also where something else came in, and what is hidden has none below it.
#[test]
fn what_leaves_the_tree_or_is_hidden_loses_its_style() {
    let css = "li::before{content:'x'} .off{display:none} p::after{content:'y'}";
    let same = |mutate: &dyn Fn(&mut Document)| check(LIST, css, |d| mutate(d));
    same(&|d| d.detach(node(d, "a")));
    same(&|d| d.detach(node(d, "list")));
    same(&|d| {
        // As many come as go; and one is taken out of what is out already.
        let (list, b) = (node(d, "list"), node(d, "b"));
        d.detach(list);
        d.detach(b);
        let empty = node(d, "empty");
        d.append(empty, b);
    });
    same(&|d| {
        let list = node(d, "list");
        d.set_attr(list, "class", "off");
        let p = node(d, "p");
        d.append(list, p);
    });
    // And comes back.
    check(&LIST.replace("id=list", "id=list class=off"), css, |d| {
        let list = node(d, "list");
        d.set_attr(list, "class", "");
    });
}

/// A small change on a large page: the styles before and after share all but a little, whatever scripts threw away.
#[test]
fn a_small_change_shares_the_rest_of_the_styles() {
    let mut d = parse_html(&format!("<ul id=list>{}</ul>", "<li>x</li>".repeat(3000)));
    let sheet = parse_stylesheet("li{color:red} .on{color:blue} li::before{content:'x'}", Origin::Author);
    let (device, ix, scopes) = (Device::DESKTOP, Interaction::default(), nexus_css::Scopes::default());
    let index = RuleIndex::new(&[&sheet], &device);
    let old = compute_styles_indexed(&d, &index, &scopes, &device, ix);
    let li = d.children(node(&d, "list")).nth(1500).unwrap();
    d.track_changes();
    d.set_attr(li, "class", "on");
    let changes = d.take_changes().unwrap();
    let dirty = dirty_for_changes(&d, &changes, index.reach());
    let new = recompute_styles(&d, &index, &scopes, &device, ix, &old, &dirty);
    let other: Vec<_> = new.table().unlike(old.table()).collect();
    assert!(other.contains(&li) && other.len() < 100, "{} of {}", other.len(), d.len());
    assert_ne!(new.get(li), old.get(li));
}

#[test]
fn removing_an_attribute_restyles_like_a_full_pass() {
    let css = "[data-x] li{color:red} li[title]{color:blue}";
    let html = "<div id=box data-x=1><ul id=list><li id=a title=t>a</li><li id=b>b</li></ul></div>";
    check(html, css, |d| {
        let b = node(d, "box");
        d.remove_attr(b, "data-x");
        let a = node(d, "a");
        d.remove_attr(a, "title");
    });
}

#[test]
fn inline_style_reaches_inheriting_children() {
    let css = "li{margin:1px}";
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "style", "color:red;font-size:30px");
    });
    assert!(n >= 1);
}

#[test]
fn an_inserted_element_shifts_nth_child() {
    let css = "li:first-child{color:red} li:nth-child(2){color:blue} li:nth-child(odd){margin:3px}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let a = node(d, "a");
        let li = d.create_element("li");
        d.insert_before(a, li);
        assert_eq!(d.parent_element(li), Some(l));
    });
}

#[test]
fn an_appended_element_changes_the_last_child() {
    let css = "li:last-child{color:red} li:nth-last-child(2){color:blue} li{color:black}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
    });
}

#[test]
fn a_removed_element_changes_siblings() {
    let css = "li:last-child{color:red} li:nth-last-child(2){color:blue} li:first-child{margin:2px} li + li{padding:4px}";
    check(LIST, css, |d| {
        let c = node(d, "c");
        d.detach(c);
    });
    check(LIST, css, |d| {
        let a = node(d, "a");
        d.detach(a);
    });
}

#[test]
fn a_moved_element_is_removed_and_added() {
    let css = "li:last-child{color:red} li:first-child{margin:2px} p ~ li{color:blue}";
    check(LIST, css, |d| {
        let a = node(d, "a");
        let l = node(d, "list");
        d.append(l, a);
    });
}

#[test]
fn empty_follows_children_and_text() {
    let css = "div:empty{color:red} div:empty + p{color:blue} #box{margin:1px}";
    check(LIST, css, |d| {
        let e = node(d, "empty");
        let s = d.create_element("span");
        d.append(e, s);
    });
    check(LIST, css, |d| {
        let e = node(d, "empty");
        d.set_text_content(e, "now not empty");
    });
    check("<div id=x>text</div><p>q</p>", css, |d| {
        let x = node(d, "x");
        d.set_text_content(x, "");
    });
}

#[test]
fn not_and_is_follow_the_classes() {
    let css = "li:not(.off){color:red} :is(.on, .hot) li{color:blue} li:not(.off) + li{margin:2px}";
    check(LIST, css, |d| {
        let a = node(d, "a");
        d.set_attr(a, "class", "off");
        let l = node(d, "list");
        d.set_attr(l, "class", "hot");
    });
}

#[test]
fn items_are_found_through_display_contents() {
    let css = ".flex{display:flex} .through{display:contents}";
    let html = "<div id=box><p class=through><b class=through><i id=i>x</i></b></p></div>";
    check(html, css, |d| {
        let b = node(d, "box");
        d.set_attr(b, "class", "flex");
    });
    check(&html.replace("id=box", "id=box class=flex"), css, |d| {
        let b = node(d, "box");
        d.set_attr(b, "class", "");
    });
}

#[test]
fn a_subtree_built_apart_and_added_is_styled() {
    let css = "section .x{color:red} section > .y{color:blue} .x:first-child{margin:2px} section::before{content:'a'}";
    check(LIST, css, |d| {
        let b = node(d, "box");
        let s = d.create_element("section");
        let x = d.create_element("span");
        d.set_attr(x, "class", "x");
        let y = d.create_element("span");
        d.set_attr(y, "class", "y");
        d.append(s, x);
        d.append(s, y);
        // Changed while apart: not listed, but it comes with the subtree.
        d.set_attr(y, "class", "y x");
        d.append(b, s);
    });
}

#[test]
fn what_is_added_and_removed_again_costs_nothing() {
    let css = "li{color:red}";
    check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
        d.detach(li);
    });
}

#[test]
fn a_leaf_change_looks_at_one_element() {
    let css = "li.on{color:red} li{margin:1px} ul li:first-child{padding:1px}";
    let n = check(LIST, css, |d| {
        let c = node(d, "c");
        d.set_attr(c, "class", "on");
    });
    assert_eq!(n, 1, "no sibling or structural selector is in the rules");
}

#[test]
fn an_appended_item_looks_at_the_new_one_only_without_structural_rules() {
    let css = "li{color:red} li.on{color:blue}";
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        let li = d.create_element("li");
        d.append(l, li);
    });
    assert_eq!(n, 1);
}

#[test]
fn an_unknown_change_list_means_a_full_pass() {
    let mut d = parse_html(LIST);
    assert!(d.take_changes().is_none(), "not tracking yet");
    d.track_changes();
    let a = node(&d, "a");
    d.node_mut(a); // raw access: nothing is known about what changed
    assert!(d.take_changes().is_none());
    let b = node(&d, "b");
    d.set_attr(b, "class", "x");
    assert_eq!(d.take_changes().map(|c| c.len()), Some(1));
}

#[test]
fn styles_with_the_same_custom_properties_are_equal() {
    // The same properties, set in another order and held in other maps, make equal styles.
    let mut d = parse_html("<div id=a style='--a:1;--b:2;--c:3;--d:4;--e:5;--f:6'>x</div><div id=b style='--f:6;--e:5;--d:4;--c:3;--b:2;--a:1'>x</div>");
    let sheet = parse_stylesheet("", Origin::Author);
    let m = compute_styles_in(&d, &[&sheet], &Device::DESKTOP, Interaction::default());
    assert_eq!(m.get(node(&d, "a")), m.get(node(&d, "b")));
    let b = node(&d, "b");
    d.set_attr(b, "style", "--a:1;--b:2;--c:3;--d:4;--e:5;--f:7");
    let m = compute_styles_in(&d, &[&sheet], &Device::DESKTOP, Interaction::default());
    assert_ne!(m.get(node(&d, "a")), m.get(node(&d, "b")));
}

#[test]
fn an_attribute_only_asked_about_on_the_subject_stays_on_it() {
    let css = "ul[title]{color:red} li[data-open]{margin:2px} [data-open] li{padding:1px}";
    // `title` is only on the subject of a rule: only the list is looked at.
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "title", "t");
    });
    assert_eq!(n, 1);
    // `data-open` is asked about on an ancestor too: the items below are looked at.
    let n = check(LIST, css, |d| {
        let l = node(d, "list");
        d.set_attr(l, "data-open", "");
    });
    assert_eq!(n, 4);
}

#[test]
fn table_attributes_reach_the_cells() {
    let css = "td{color:red}";
    let html = "<table id=t><tr><td id=c>x</td></tr></table>";
    check(html, css, |d| {
        let t = node(d, "t");
        d.set_attr(t, "cellpadding", "5");
    });
    check(html, css, |d| {
        let t = node(d, "t");
        d.set_attr(t, "border", "1");
    });
}

/// Fifty items with an element each, between `#first` and `#last`.
fn long_list() -> String {
    let item = "<div class=item><b>x</b></div>";
    format!("<div id=box><p id=first>f</p>{}<p id=last class=end><b>l</b></p></div>", item.repeat(50))
}

#[test]
fn a_new_sibling_reaches_only_what_the_rules_about_siblings_name() {
    // The rules are about others than the items: only `.end` (with what is below it) can match differently.
    let css = ".x + .end b{color:red} ul li:first-child{color:blue} .tab:not(:last-child){margin:1px} nav:empty{color:red}";
    let n = check(&long_list(), css, |d| {
        let first = node(d, "first");
        let new = d.create_element("div");
        d.set_attr(new, "class", "x");
        d.insert_before(first, new);
    });
    assert!(n <= 4, "{n} elements");
    let n = check(&long_list(), css, |d| {
        let first = node(d, "first");
        d.detach(first);
    });
    assert!(n <= 4, "{n} elements");
}

#[test]
fn a_rule_about_the_place_of_the_styled_element_leaves_out_what_is_below_it() {
    let css = "div:nth-child(odd){margin:3px} div:first-child{color:red}";
    let n = check(&long_list(), css, |d| {
        let first = node(d, "first");
        d.detach(first);
    });
    assert!((50..60).contains(&n), "{n} elements");
}

#[test]
fn places_named_inside_brackets_are_found() {
    for css in [
        ".item:not(:first-child) b{color:red}",
        "b:is(.item:nth-child(3) b){color:red}",
        "*:is(p + div, div ~ p) > b{color:red}",
        ":not(:nth-child(2n)) > b{color:red}",
        "DIV:Nth-Child(2) b{color:red}",
        "p ~ .end > b{color:blue} p + * b{margin:2px}",
        "div:last-child b{color:red} .item:nth-last-child(2) b{color:blue} p:last-of-type b{margin:1px}",
        ".item:not(:last-child) b{color:red}",
    ] {
        for at in ["first", "last"] {
            check(&long_list(), css, |d| {
                let n = node(d, at);
                d.detach(n);
            });
            check(&long_list(), css, |d| {
                let n = node(d, at);
                let new = d.create_element("p");
                d.insert_before(n, new);
            });
            check(&long_list(), css, |d| {
                let (n, b) = (node(d, at), node(d, "box"));
                d.set_attr(n, "class", "item");
                let new = d.create_element("div");
                d.append(b, new);
            });
        }
    }
}

#[test]
fn a_place_from_the_end_decides_about_the_element_after_it() {
    let html = "<div id=box><p class=item></p><p id=last><b>x</b></p></div>";
    check(html, ".item:nth-last-child(3) + #last > b{color:red}", |d| {
        let new = d.create_element("div");
        d.append(node(d, "box"), new);
    });
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn of<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.next(from.len())]
    }

    fn compound(&mut self, depth: usize) -> String {
        let mut s = self.of(&["", "", "p", "div", "b", "*"]).to_owned();
        for _ in 0..self.next(3) {
            s += self.of(&[".x", ".y", "#n3", "#n7", "[t]"]);
        }
        if self.next(3) > 0 {
            s += self.of(&[
                ":first-child", ":last-child", ":only-child", ":nth-child(2n)", ":nth-child(3)", ":nth-last-child(2)", ":empty",
                ":first-of-type", ":last-of-type", ":nth-of-type(2)", ":not(:first-child)", ":not(:last-child)", ":not(:empty)",
            ]);
        }
        if depth > 0 && self.next(4) == 0 {
            let inner = self.selector(depth - 1);
            s += &format!("{}({inner})", self.of(&[":is", ":not", ":where"]));
        }
        if s.is_empty() { "b".to_owned() } else { s }
    }

    fn selector(&mut self, depth: usize) -> String {
        let mut s = self.compound(depth);
        for _ in 0..self.next(3) {
            s += self.of(&[" ", " > ", " + ", " ~ "]);
            s += &self.compound(depth);
        }
        s
    }
}

/// Random rules about places, siblings and emptiness, and random changes of the tree.
/// `NEXUS_FUZZ_SEEDS=100000` for a long run, `NEXUS_FUZZ_FIRST` to start elsewhere.
#[test]
fn random_rules_and_changes_give_the_styles_of_a_full_pass() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let first = env("NEXUS_FUZZ_FIRST", 1);
    for seed in first..first + env("NEXUS_FUZZ_SEEDS", 2000) {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let css: String = (0..1 + rng.next(4))
            .map(|i| format!("{}{{{}:{}px}}\n", rng.selector(2), rng.of(&["margin-left", "padding-top", "text-indent", "letter-spacing"]), i + 1))
            .collect();
        let html = "<div id=n0><p id=n1 class=x><b id=n2>a</b><b id=n3 class=y></b></p><div id=n4 class=y><p id=n5 t></p><b id=n6>c</b>\
            <div id=n7 class='x y'><b id=n8></b></div></div><p id=n9></p><b id=n10 class=x>d</b><p id=n11 class=y><b id=n12>e</b></p></div>";
        let done = std::panic::catch_unwind(|| {
            check(html, &css, |d| {
                let mut rng = Rng(seed.wrapping_mul(0xd134_2543_de82_ef95) | 1);
                let mut all: Vec<NodeId> = (0..13).map(|i| node(d, &format!("n{i}"))).collect();
                for _ in 0..1 + rng.next(4) {
                    let (n, at) = (all[1 + rng.next(all.len() - 1)], all[rng.next(all.len())]);
                    match rng.next(7) {
                        0 => d.detach(n),
                        1 if !d.descendants(n).any(|x| x == at) => {
                            d.detach(n);
                            d.append(at, n);
                        }
                        2 if n != at && !d.descendants(n).any(|x| x == at) && d.node(at).parent.is_some() => {
                            d.detach(n);
                            d.insert_before(at, n);
                        }
                        3 => {
                            let new = d.create_element(rng.of(&["p", "b", "div"]));
                            if rng.next(2) == 0 {
                                d.set_attr(new, "class", rng.of(&["x", "y"]));
                            }
                            d.append(at, new);
                            all.push(new);
                        }
                        4 => {
                            d.set_attr(n, "class", rng.of(&["", "x", "y", "x y"]));
                        }
                        5 => {
                            d.set_attr(n, "t", "");
                        }
                        6 if d.element_children(n).next().is_none() => {
                            d.set_text_content(n, rng.of(&["", "text"]));
                        }
                        _ => {}
                    }
                }
            })
        });
        assert!(done.is_ok(), "seed {seed}:\n{css}");
    }
}

/// What one computation remembers for the next holds for the same window, the same root and the same rules only.
#[test]
fn what_is_remembered_fits_its_surroundings() {
    let html = "<div class=a><p class=b>x</p><p class=b>y</p></div><div class='a w'><p class=b>z</p></div>";
    let mut d = parse_html(html);
    let root = d.find_first("html").unwrap();
    let css = |size: u32, color: &str| {
        format!(
            "html{{font-size:{size}px}} .a{{--c:{color};--n:2}} .w{{--n:3}} .b{{width:10vw;height:2rem;color:var(--c);margin:calc(var(--n) * 1px);
            background:light-dark(red, blue)}} .b::before{{content:counter(k);counter-increment:k}}"
        )
    };
    let scopes = nexus_css::Scopes::default();
    let wide = Device::DESKTOP;
    let narrow = Device { width: 300.0, ..wide };
    let dark = Device { dark: true, ..wide };
    for round in 0..3 {
        for (size, color, device) in [(16, "red", wide), (16, "red", narrow), (20, "red", narrow), (20, "blue", dark), (16, "blue", wide), (16, "red", wide)] {
            let sheet = parse_stylesheet(&css(size, color), Origin::Author);
            let index = RuleIndex::new(&[&sheet], &device);
            let ix = Interaction::default();
            for style in ["", "font-size:30px"] {
                d.set_attr(root, "style", style);
                let got = compute_styles_indexed(&d, &index, &scopes, &device, ix);
                let want = compute_styles_indexed(&d, &index, &nexus_css::Scopes::default(), &device, ix);
                same(&d, &got, &want, &format!("round {round} {size} {color} {} {style}", device.width));
            }
        }
    }
}

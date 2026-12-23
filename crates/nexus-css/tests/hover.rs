use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

fn node(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).unwrap()
}

fn sheet(css: &str) -> Stylesheet {
    parse_stylesheet(css, Origin::Author)
}

fn full(d: &Document, s: &Stylesheet, ix: Interaction) -> StyleMap {
    compute_styles_in(d, &[s], &Device::DESKTOP, ix)
}

const HTML: &str = "<div id=menu><a id=a href=/><span id=s>x</span></a><a id=b href=/>y</a><ul id=sub><li id=li>z</ul></div><p id=p>q</p>";
const CSS: &str = "a{color:blue} a:hover{color:red} #sub{display:none} #menu:hover #sub{display:block} \
                   a:hover span{color:green} a:hover + a{color:orange} #p:active{color:red}";

#[test]
fn hover_matches_the_element_and_its_ancestors() {
    let d = parse_html(HTML);
    let sh = sheet(CSS);
    let red = Rgba { r: 255, g: 0, b: 0, a: 255 };
    let m = full(&d, &sh, Interaction::default());
    assert_ne!(m.get(node(&d, "a")).unwrap().inherited.color, red);
    // The mouse is over the span inside the first link.
    let m = full(&d, &sh, Interaction { hover: Some(node(&d, "s")), ..Interaction::default() });
    assert_eq!(m.get(node(&d, "a")).unwrap().inherited.color, red, "the link around the hovered span");
    assert_eq!(m.get(node(&d, "s")).unwrap().inherited.color, Rgba { r: 0, g: 128, b: 0, a: 255 });
    assert_ne!(m.get(node(&d, "b")).unwrap().inherited.color, red, "not the other link");
    assert_eq!(m.get(node(&d, "b")).unwrap().inherited.color, Rgba { r: 255, g: 165, b: 0, a: 255 }, "the next sibling");
    assert_eq!(m.get(node(&d, "sub")).unwrap().reset.display, Display::Block, "a menu opens under the hovered child");
}

#[test]
fn active_matches_like_hover_and_focus_is_unchanged() {
    let d = parse_html(HTML);
    let sh = sheet(CSS);
    let m = full(&d, &sh, Interaction { active: Some(node(&d, "p")), ..Interaction::default() });
    assert_eq!(m.get(node(&d, "p")).unwrap().inherited.color, Rgba { r: 255, g: 0, b: 0, a: 255 });
    let m = full(&d, &sh, Interaction { hover: Some(node(&d, "p")), ..Interaction::default() });
    assert_ne!(m.get(node(&d, "p")).unwrap().inherited.color, Rgba { r: 255, g: 0, b: 0, a: 255 }, ":active is not :hover");
}

#[test]
fn only_what_a_hover_rule_can_change_is_listed() {
    let d = parse_html(HTML);
    let sh = sheet(CSS);
    let (none, on_s) = (Interaction::default(), Interaction { hover: Some(node(&d, "s")), ..Interaction::default() });
    let mut ids: Vec<String> = state_changed_nodes(&d, &[&sh], &nexus_css::Scopes::default(), &Device::DESKTOP, none, on_s)
        .into_iter()
        .map(|n| d.attr(n, "id").unwrap_or("?").to_string())
        .collect();
    ids.sort();
    // a (a:hover), s (a:hover span), b (a:hover + a), sub (#menu:hover #sub), menu itself has no style change source.
    assert_eq!(ids, ["a", "b", "s", "sub"]);
    assert!(state_changed_nodes(&d, &[&sh], &nexus_css::Scopes::default(), &Device::DESKTOP, none, none).is_empty());
    // A page without any state rule has nothing to list.
    let plain = sheet("a{color:blue}");
    assert!(state_changed_nodes(&d, &[&plain], &nexus_css::Scopes::default(), &Device::DESKTOP, none, on_s).is_empty());
}

#[test]
fn a_partial_restyle_equals_a_full_one() {
    let d = parse_html(HTML);
    let sh = sheet(CSS);
    let (none, on_s) = (Interaction::default(), Interaction { hover: Some(node(&d, "s")), ..Interaction::default() });
    let old = full(&d, &sh, none);
    let changed = state_changed_nodes(&d, &[&sh], &nexus_css::Scopes::default(), &Device::DESKTOP, none, on_s);
    let partial = recompute_styles(&d, &RuleIndex::new(&[&sh], &Device::DESKTOP), &nexus_css::Scopes::default(), &Device::DESKTOP, on_s, &old, &changed);
    let want = full(&d, &sh, on_s);
    for n in d.descendants(d.root()) {
        assert_eq!(partial.get(n), want.get(n), "node {n:?}");
    }
    // And back.
    let back = recompute_styles(&d, &RuleIndex::new(&[&sh], &Device::DESKTOP), &nexus_css::Scopes::default(), &Device::DESKTOP, none, &partial, &changed);
    for n in d.descendants(d.root()) {
        assert_eq!(back.get(n), old.get(n), "node {n:?}");
    }
}

#[test]
fn a_changed_parent_restyles_the_children_that_inherit() {
    let d = parse_html("<div id=a><span id=s>x</span></div>");
    let sh = sheet("#a{color:blue} #a:hover{color:red}");
    let (none, on_a) = (Interaction::default(), Interaction { hover: Some(node(&d, "a")), ..Interaction::default() });
    let old = full(&d, &sh, none);
    let changed = state_changed_nodes(&d, &[&sh], &nexus_css::Scopes::default(), &Device::DESKTOP, none, on_a);
    let partial = recompute_styles(&d, &RuleIndex::new(&[&sh], &Device::DESKTOP), &nexus_css::Scopes::default(), &Device::DESKTOP, on_a, &old, &changed);
    assert_eq!(partial.get(node(&d, "s")).unwrap().inherited.color, Rgba { r: 255, g: 0, b: 0, a: 255 });
}

/// Skipping the rules that cannot apply must not skip one that does: the listed elements are those whose style differs.
#[test]
fn every_kind_of_state_rule_is_still_found() {
    let html = "<div id=o class='Card big'><p id=a class=t>x</p><p id=b>y</p></div><div id=other class=card><p id=c class=t>z</p></div>";
    let d = parse_html(html);
    let on_a = Interaction { hover: Some(node(&d, "a")), ..Interaction::default() };
    let listed = |css: &str| {
        let mut ids: Vec<String> = state_changed_nodes(&d, &[&sheet(css)], &nexus_css::Scopes::default(), &Device::DESKTOP, Interaction::default(), on_a)
            .into_iter()
            .map(|n| d.attr(n, "id").unwrap_or("?").to_string())
            .collect();
        ids.sort();
        ids.join(",")
    };
    assert_eq!(listed(".Card:hover .t{color:red}"), "a", "a class on an ancestor");
    assert_eq!(listed("#o:hover > #b{color:red}"), "b", "an id on an ancestor");
    assert_eq!(listed("DIV:hover p{color:red}"), "a,b", "a tag, in either case");
    assert_eq!(listed("*:hover{color:red}"), "?,?,a,o", "any element");
    assert_eq!(listed("#a:hover ~ p{color:red}"), "b", "a sibling after it");
    assert_eq!(listed(".t:not(:hover){color:red}"), "a", "a negated state");
    assert_eq!(listed("p:is(:hover, .zzz){color:red}"), "a", "a state inside :is()");
    assert_eq!(listed("#b:is(.big:hover *){color:red}"), "b", "a state further up, inside :is()");
    assert_eq!(listed("@media (min-width: 1px) { .big:hover{color:red} }"), "o", "inside a media rule");
    assert_eq!(listed(".card:hover .t, .zzz:hover p{color:red}"), "", "rules for other elements");
}

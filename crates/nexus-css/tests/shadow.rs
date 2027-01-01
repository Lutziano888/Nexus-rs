//! Styles in shadow trees, and `:has()`.

use std::collections::HashMap;
use std::sync::Arc;

use nexus_css::{
    compute_styles_indexed, dirty_for_changes, gone_nodes, has_changed_nodes, parse_stylesheet, recompute_changed, recompute_styles, state_changed_nodes, ua_stylesheet, Device,
    Interaction, Origin, RuleIndex, Scopes, StyleMap, Stylesheet,
};
use nexus_dom::{parse_html, Document, NodeId};

fn by_id(doc: &Document, id: &str) -> NodeId {
    doc.descendants_deep(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap_or_else(|| panic!("#{id}"))
}

struct Page {
    doc: Document,
    sheet: Stylesheet,
    index: RuleIndex,
    scopes: Scopes,
    device: Device,
    styles: StyleMap,
}

impl Page {
    /// `shadows`: host, the element whose content becomes its shadow tree, and the rules of the tree.
    fn new(html: &str, css: &str, shadows: &[(&str, &str, &str)]) -> Self {
        let mut doc = parse_html(html);
        let device = Device::DESKTOP;
        let mut trees = HashMap::new();
        for (host, from, css) in shadows {
            let (host, from) = (by_id(&doc, host), by_id(&doc, from));
            let root = doc.create(nexus_dom::NodeData::Document);
            while let Some(c) = doc.node(from).first_child {
                doc.append(root, c);
            }
            doc.attach_shadow(host, root);
            trees.insert(root, Arc::new(RuleIndex::new(&[&parse_stylesheet(css, Origin::Author)], &device)));
        }
        let sheet = parse_stylesheet(css, Origin::Author);
        let index = RuleIndex::new(&[ua_stylesheet(), &sheet], &device);
        let scopes = Scopes::new(Arc::new(RuleIndex::new(&[ua_stylesheet()], &device)), trees);
        let styles = compute_styles_indexed(&doc, &index, &scopes, &device, Interaction::default());
        doc.track_changes();
        Page { doc, sheet, index, scopes, device, styles }
    }

    fn color(&self, id: &str) -> String {
        self.styles.get(by_id(&self.doc, id)).map_or("none".into(), |s| {
            let c = s.inherited.color;
            match (c.r, c.g, c.b) {
                (255, 0, 0) => "red".into(),
                (0, 128, 0) => "green".into(),
                (0, 0, 255) => "blue".into(),
                (0, 0, 0) => "black".into(),
                other => format!("{other:?}"),
            }
        })
    }

    fn colors(&self, ids: &str) -> String {
        ids.split(' ').map(|i| self.color(i)).collect::<Vec<_>>().join(" ")
    }

    /// Restyles what the changes reach and checks that against styling everything.
    fn restyle(&mut self, ix: Interaction) {
        let loose = self.doc.take_loose();
        let changes = self.doc.take_changes().expect("known");
        let reaches = [self.index.reach(), self.scopes.reach()];
        let mut reach = self.index.reach().clone();
        reach.merge(self.scopes.reach());
        let mut dirty = dirty_for_changes(&self.doc, &changes, &reach);
        dirty.extend(has_changed_nodes(&self.doc, &mut self.styles, &reaches, ix, Some(&changes)));
        let short = gone_nodes(&self.doc, &changes, loose)
            .map(|gone| recompute_changed(&self.doc, &self.index, &self.scopes, &self.device, ix, &self.styles, &dirty, &gone));
        self.styles = recompute_styles(&self.doc, &self.index, &self.scopes, &self.device, ix, &self.styles, &dirty);
        self.check(ix);
        self.styles = short.unwrap_or(self.styles.clone());
        self.check(ix);
    }

    fn check(&self, ix: Interaction) {
        self.scopes.memory.forget();
        let full = compute_styles_indexed(&self.doc, &self.index, &self.scopes, &self.device, ix);
        for n in (0..self.doc.len()).map(NodeId::from_index) {
            assert!(self.styles.get(n) == full.get(n), "{:?} {:?}", self.doc.local_name(n), self.doc.attr(n, "id"));
        }
    }

    fn hover(&mut self, id: &str) {
        let (before, after) = (Interaction::default(), Interaction { hover: Some(by_id(&self.doc, id)), ..Interaction::default() });
        let mut dirty = state_changed_nodes(&self.doc, &[ua_stylesheet(), &self.sheet], &self.scopes, &self.device, before, after);
        dirty.extend(has_changed_nodes(&self.doc, &mut self.styles, &[self.index.reach(), self.scopes.reach()], after, None));
        self.styles = recompute_changed(&self.doc, &self.index, &self.scopes, &self.device, after, &self.styles, &dirty, &[]);
        self.check(after);
    }
}

const HTML: &str = "<div id=host class=c><b id=light class=x>l</b><i id=lost slot=no>n</i></div><p id=out class=x>o</p>\
    <div id=tpl><p id=in class=x>i</p><div id=wrap class=w><slot id=slot><u id=spare>f</u></slot></div><span id=part part='p q'>p</span></div>";

#[test]
fn rules_stay_in_their_tree() {
    let p = Page::new(HTML, ".x{color:red}", &[("host", "tpl", "p{color:green} b{color:blue}")]);
    // The page's rules do not reach in, those of the tree do not reach out; what no slot takes has no style.
    assert_eq!(p.colors("out in light lost spare"), "red green red none none");
}

#[test]
fn a_tree_styles_its_host_and_what_its_slots_show() {
    let css = ":host{color:green} :host(.c) .w{color:blue} ::slotted(.x){font-weight:700;color:green} .w ::slotted(i){color:red}";
    let p = Page::new(HTML, "#host{font-style:italic} .x{color:red}", &[("host", "tpl", css)]);
    // The host's color goes down through the tree; the page's own rule for a slotted element is the stronger one.
    assert_eq!(p.colors("host in wrap slot light"), "green green blue blue red");
    assert_eq!(p.styles.get(by_id(&p.doc, "light")).unwrap().inherited.font_weight, 700);
    let p = Page::new(HTML, "#host{color:red}", &[("host", "tpl", ":host{color:green} .w{color:blue}")]);
    assert_eq!(p.colors("host light"), "red blue");
    let p = Page::new(HTML, "#host{color:red}", &[("host", "tpl", ":host{color:green!important}")]);
    assert_eq!(p.color("host"), "green");
}

#[test]
fn parts_are_styled_from_around_the_host() {
    let p = Page::new(HTML, ".c::part(p){color:red} .c::part(no){color:blue} .d::part(p){color:blue}", &[("host", "tpl", "#part{color:green}")]);
    assert_eq!(p.colors("part in"), "red black");
}

#[test]
fn a_tree_inside_a_tree_takes_part_in_both() {
    let html = "<div id=a><b id=l>x</b></div><div id=ta><div id=b><slot id=sa></slot></div></div><div id=tb><p id=pb><slot id=sb></slot></p></div>";
    let p = Page::new(html, "", &[("b", "tb", "p{color:blue} ::slotted(*){font-weight:700}"), ("a", "ta", "::slotted(b){font-style:italic}")]);
    assert_eq!(p.colors("l sa"), "blue blue");
    assert_eq!(p.styles.get(by_id(&p.doc, "sa")).unwrap().inherited.font_weight, 700);
}

#[test]
fn changes_reach_into_and_out_of_shadow_trees() {
    let css = ":host([on]) p{color:green} ::slotted(.y){color:blue} :host-context(.dark) .w{color:red}";
    let mut p = Page::new(HTML, "", &[("host", "tpl", css)]);
    assert_eq!(p.colors("in light"), "black black");
    let (host, light, body) = (by_id(&p.doc, "host"), by_id(&p.doc, "light"), p.doc.find_first("body").unwrap());
    p.doc.set_attr(host, "on", "");
    p.doc.set_attr(light, "class", "y");
    p.restyle(Interaction::default());
    assert_eq!(p.colors("in light"), "green blue");
    p.doc.set_attr(body, "class", "dark");
    p.restyle(Interaction::default());
    assert_eq!(p.colors("wrap light"), "red blue");
    // Without anything for the slot, its own content is shown.
    p.doc.detach(light);
    let text: Vec<_> = p.doc.children(host).filter(|&n| p.doc.element(n).is_none()).collect();
    text.into_iter().for_each(|t| p.doc.detach(t));
    p.restyle(Interaction::default());
    assert_eq!(p.color("spare"), "red");
}

#[test]
fn hover_goes_through_shadow_trees() {
    let mut p = Page::new(HTML, "", &[("host", "tpl", ":host(:hover) p{color:green} .w:hover{color:blue}")]);
    p.hover("light");
    assert_eq!(p.colors("in wrap light"), "green blue blue");
}

#[test]
fn has_looks_down_and_beside() {
    let html = "<div id=a class=box><p id=p1><b class=k></b></p></div><div id=b class=box><p id=p2></p></div><h1 id=h>x</h1><p id=p3 class=n></p>";
    let css = ".box:has(.k){color:red} .box:has(> .k) p{color:blue} h1:has(+ .n){color:green} .box:not(:has(b)){color:green}";
    let mut p = Page::new(html, css, &[]);
    assert_eq!(p.colors("a p1 b h"), "red red green green");
    // A change deep below, one beside, and one that takes away.
    let (a, p2, p3) = (by_id(&p.doc, "a"), by_id(&p.doc, "p2"), by_id(&p.doc, "p3"));
    let k = p.doc.create_element("b");
    p.doc.set_attr(k, "class", "k");
    p.doc.append(p2, k);
    p.doc.set_attr(p3, "class", "other");
    p.restyle(Interaction::default());
    assert_eq!(p.colors("b p2 h"), "red red black");
    p.doc.append(a, k);
    p.restyle(Interaction::default());
    assert_eq!(p.colors("a p1 b p2"), "red blue green green");
}

#[test]
fn has_may_ask_for_the_mouse() {
    let mut p = Page::new("<div id=a><p id=x></p><p id=y></p></div>", "div:has(#x:hover) #y{color:red}", &[]);
    p.hover("x");
    assert_eq!(p.color("y"), "red");
}

#[test]
fn states_kept_in_attributes_reach_the_siblings() {
    let mut p = Page::new("<input id=i type=checkbox><label id=l>x</label>", "input:checked + label{color:red}", &[]);
    let i = by_id(&p.doc, "i");
    p.doc.set_attr(i, "checked", "");
    p.restyle(Interaction::default());
    assert_eq!(p.color("l"), "red");
}

#[test]
fn a_custom_element_is_defined_once_a_script_says_so() {
    let mut doc = parse_html("<my-a id=a>x</my-a>");
    let list = nexus_css::parse_selector_list(":not(:defined)").unwrap();
    let a = by_id(&doc, "a");
    assert!(nexus_css::matches(&list.0[0], &doc, a));
    doc.set_defined(a);
    assert!(!nexus_css::matches(&list.0[0], &doc, a));
}

#[test]
fn languages_and_empty_fields_match() {
    let doc = parse_html("<div lang=de-AT><p id=p></p></div><input id=i placeholder=x><input id=j placeholder=x value=v required>");
    let is = |id: &str, s: &str| nexus_css::matches(&nexus_css::parse_selector_list(s).unwrap().0[0], &doc, by_id(&doc, id));
    assert!(is("p", ":lang(de)") && !is("p", ":lang(en)") && is("p", ":dir(ltr)"));
    assert!(is("i", ":placeholder-shown") && !is("j", ":placeholder-shown") && is("j", ":required") && is("i", ":optional"));
}

/// Hosts with and without children, whose trees and slots come while they are in the page or before.
#[test]
fn random_shadow_trees_are_styled_as_from_nothing() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as usize % n
    };
    for _ in 0..120 {
        let mut p = Page::new("<div id=a class=x><p>t</p></div><div id=b><i class=y>t</i></div>", ".x{color:red} .x p{color:blue} .y + *{color:green} :empty{color:blue}", &[]);
        let body = p.doc.find_first("body").unwrap();
        for _ in 0..8 {
            for _ in 0..1 + below(3) {
                let all: Vec<NodeId> = p.doc.descendants_deep(body).filter(|&n| n != body && p.doc.element(n).is_some()).collect();
                if all.is_empty() {
                    break;
                }
                let (n, at) = (all[below(all.len())], all[below(all.len())]);
                let doc = &mut p.doc;
                let at = doc.shadow_root(at).filter(|_| below(2) == 0).unwrap_or(at);
                match below(6) {
                    0 | 1 => {
                        // A host like a list of components gets them, or one that is there already.
                        let new = doc.create_element("div");
                        let host = if below(2) == 0 || doc.shadow_root(n).is_some() || doc.local_name(n) == Some("slot") { new } else { n };
                        let early = below(2) == 0;
                        if early && host == new {
                            doc.append(at, new);
                        }
                        let root = doc.create(nexus_dom::NodeData::Document);
                        doc.attach_shadow(host, root);
                        for tag in ["p", "slot", "b"] {
                            let k = doc.create_element(tag);
                            doc.set_attr(k, "class", ["x", "y", "z"][below(3)]);
                            doc.append(root, k);
                            if tag == "slot" {
                                let spare = doc.create_element("i");
                                doc.append(k, spare);
                            }
                        }
                        if !early && host == new {
                            doc.append(at, new);
                        }
                    }
                    2 | 3 => {
                        let k = doc.create_element(["p", "slot", "i"][below(3)]);
                        doc.append(at, k);
                    }
                    4 => doc.detach(n),
                    _ => {
                        doc.set_attr(n, "class", ["x", "y", "z"][below(3)]);
                    }
                }
            }
            p.restyle(Interaction::default());
        }
    }
}

//! The events the mouse makes (`mouseover`, `pointermove`, `click`, ...): which, in which order and at whom. The expected
//! lists were read from Edge with the same page (`Input.dispatchMouseEvent`).

use nexus_dom::{Document, NodeId};
use nexus_js::{Js, MouseKind, VmScripting};

const PAGE: &str = "<body><div id=a><div id=b></div><div id=c></div></div><div id=d></div></body>";

/// Logs every mouse event at its target: `b:mouseover<html>` (its `relatedTarget`), then the letters of what Edge says:
/// `P`ointer or `M`ouse event, button/buttons, detail, `-` where it does not bubble, cannot be cancelled and stays in its tree.
const LOG: &str = "
    globalThis.log = []; globalThis.at = (id) => document.getElementById(id);
    const types = 'pointerover pointerenter pointerout pointerleave pointermove pointerdown pointerup mouseover mouseenter mouseout mouseleave mousemove mousedown mouseup click dblclick gotpointercapture lostpointercapture'.split(' ');
    for (const id of ['a', 'b', 'c', 'd']) for (const t of types) { const e = at(id); e.addEventListener(t, (ev) => { if (ev.target === e)
        log.push(id + ':' + t + (ev.relatedTarget ? '<' + (ev.relatedTarget.id || ev.relatedTarget.localName) + '>' : '') + ' ' + ev.constructor.name[0] + ev.button + '/' + ev.buttons + ' ' + ev.detail + (ev.bubbles ? '' : '-') + (ev.cancelable ? '' : '-') + (ev.composed ? '' : '-') + (ev.movementX || ev.movementY ? ' by ' + ev.movementX + ',' + ev.movementY : '')); }); }
";

struct Mouse {
    doc: Document,
    js: Js,
}

impl Mouse {
    fn new(html: &str) -> Option<Mouse> {
        if !VmScripting::runs_modules() {
            return None;
        }
        let mut m = Mouse { doc: nexus_dom::parse_html(html), js: VmScripting::new().into() };
        m.run(LOG);
        Some(m)
    }

    fn run(&mut self, code: &str) {
        self.js.run(&mut self.doc, code).unwrap();
    }

    fn node(&self, id: &str) -> Option<NodeId> {
        self.doc.descendants(self.doc.root()).find(|&n| self.doc.attr(n, "id") == Some(id) || self.doc.local_name(n) == Some(id))
    }

    /// The mouse does `kind` over `id` (nothing: `""`); true unless a script prevented what comes next.
    fn at(&mut self, kind: MouseKind, id: &str, x: f64, buttons: u32, clicks: u32) -> bool {
        let node = self.node(id);
        let props = [("clientX", x), ("clientY", 10.0), ("screenX", x), ("screenY", 10.0), ("button", 0.0), ("buttons", f64::from(buttons)), ("detail", f64::from(clicks))];
        self.js.mouse(&mut self.doc, kind, node, &props)
    }

    fn log(&mut self) -> Vec<String> {
        self.run("console.log(log.join('|')); log.length = 0;");
        self.js.take_console().concat().split('|').filter(|s| !s.is_empty()).map(str::to_string).collect()
    }
}

macro_rules! mouse {
    ($html:expr) => {
        match Mouse::new($html) {
            Some(m) => m,
            None => return,
        }
    };
}

#[test]
fn moving_leaves_one_element_and_enters_the_next() {
    use MouseKind::Move;
    let mut m = mouse!(PAGE);
    m.at(Move, "html", 400.0, 0, 0);
    assert!(m.log().is_empty());
    m.at(Move, "b", 10.0, 0, 0);
    assert_eq!(
        m.log(),
        [
            "b:pointerover<html> P-1/0 0", "a:pointerenter<html> P-1/0 0---", "b:pointerenter<html> P-1/0 0---", "b:mouseover<html> M0/0 0",
            "a:mouseenter<html> M0/0 0---", "b:mouseenter<html> M0/0 0---", "b:pointermove P-1/0 0 by -390,0", "b:mousemove M0/0 0 by -390,0",
        ]
    );
    m.at(Move, "b", 12.0, 0, 0);
    assert_eq!(m.log(), ["b:pointermove P-1/0 0 by 2,0", "b:mousemove M0/0 0 by 2,0"]);
    m.at(Move, "c", 60.0, 0, 0);
    assert_eq!(
        m.log(),
        [
            "b:pointerout<c> P-1/0 0", "b:pointerleave<c> P-1/0 0---", "c:pointerover<b> P-1/0 0", "c:pointerenter<b> P-1/0 0---", "b:mouseout<c> M0/0 0",
            "b:mouseleave<c> M0/0 0---", "c:mouseover<b> M0/0 0", "c:mouseenter<b> M0/0 0---", "c:pointermove P-1/0 0 by 48,0", "c:mousemove M0/0 0 by 48,0",
        ]
    );
    m.at(Move, "d", 210.0, 0, 0);
    assert_eq!(
        m.log(),
        [
            "c:pointerout<d> P-1/0 0", "c:pointerleave<d> P-1/0 0---", "a:pointerleave<d> P-1/0 0---", "d:pointerover<c> P-1/0 0", "d:pointerenter<c> P-1/0 0---",
            "c:mouseout<d> M0/0 0", "c:mouseleave<d> M0/0 0---", "a:mouseleave<d> M0/0 0---", "d:mouseover<c> M0/0 0", "d:mouseenter<c> M0/0 0---",
            "d:pointermove P-1/0 0 by 150,0", "d:mousemove M0/0 0 by 150,0",
        ]
    );
    // Off the page.
    m.at(MouseKind::Look, "", 210.0, 0, 0);
    assert_eq!(m.log(), ["d:pointerout P-1/0 0", "d:pointerleave P-1/0 0---", "d:mouseout M0/0 0", "d:mouseleave M0/0 0---"]);
}

#[test]
fn a_press_and_its_release_make_a_click_where_both_were() {
    use MouseKind::{Down, Move, Up};
    let mut m = mouse!(PAGE);
    m.at(Move, "d", 210.0, 0, 0);
    m.log();
    assert!(m.at(Down, "d", 210.0, 1, 1));
    assert_eq!(m.log(), ["d:pointerdown P0/1 0", "d:mousedown M0/1 1"]);
    // Dragged to another place: the click goes to what holds both (the body here).
    m.run("document.body.addEventListener('click', (e) => log.push('body click at ' + e.target.localName));");
    m.at(Move, "c", 60.0, 1, 0);
    let log = m.log();
    assert_eq!((log.len(), log[0].as_str(), log[11].as_str()), (12, "d:pointerout<c> P-1/1 0", "c:mousemove M0/1 0 by -150,0"));
    m.at(Up, "c", 60.0, 0, 1);
    assert_eq!(m.log(), ["c:pointerup P0/0 0", "c:mouseup M0/0 1", "body click at body"]);
    m.at(Down, "c", 60.0, 1, 1);
    m.at(Up, "c", 60.0, 0, 1);
    m.at(Down, "c", 60.0, 1, 2);
    m.at(Up, "c", 60.0, 0, 2);
    let log: Vec<String> = m.log().into_iter().filter(|l| l.starts_with("c:")).collect();
    let one = |n: u32| [format!("c:pointerdown P0/1 0"), format!("c:mousedown M0/1 {n}"), format!("c:pointerup P0/0 0"), format!("c:mouseup M0/0 {n}"), format!("c:click P0/0 {n}")];
    assert_eq!(log, [one(1).as_slice(), &one(2), &["c:dblclick M0/0 2".to_string()]].concat());
}

#[test]
fn what_a_script_prevents_does_not_happen() {
    use MouseKind::{Down, Move, Up};
    let mut m = mouse!(PAGE);
    m.at(Move, "c", 60.0, 0, 0);
    m.run("at('c').onpointerdown = (e) => e.preventDefault();");
    m.log();
    // No mouse events until the button is up again, but the click.
    assert!(m.at(Down, "c", 60.0, 1, 1));
    m.at(Move, "c", 61.0, 1, 0);
    assert!(m.at(Up, "c", 61.0, 0, 1));
    m.at(Move, "c", 62.0, 0, 0);
    assert_eq!(
        m.log(),
        ["c:pointerdown P0/1 0", "c:pointermove P-1/1 0 by 1,0", "c:pointerup P0/0 0", "c:click P0/0 1", "c:pointermove P-1/0 0 by 1,0", "c:mousemove M0/0 0 by 1,0"]
    );
    m.run("at('c').onpointerdown = null; at('c').onmousedown = (e) => e.preventDefault(); at('c').onclick = () => false;");
    assert!(!m.at(Down, "c", 60.0, 1, 1));
    assert!(!m.at(Up, "c", 60.0, 0, 1));
}

#[test]
fn a_captured_pointer_stays_with_its_element() {
    use MouseKind::{Down, Move, Up};
    let mut m = mouse!(PAGE);
    m.run("at('d').onpointerdown = (e) => { e.target.setPointerCapture(e.pointerId); globalThis.has = e.target.hasPointerCapture(1); }");
    m.at(Move, "d", 210.0, 0, 0);
    m.log();
    m.at(Down, "d", 210.0, 1, 1);
    m.at(Move, "c", 60.0, 1, 0);
    m.at(Up, "c", 60.0, 0, 1);
    assert_eq!(
        m.log(),
        [
            "d:pointerdown P0/1 0", "d:mousedown M0/1 1", "d:gotpointercapture P-1/1 0-", "d:pointermove P-1/1 0 by -150,0", "d:mousemove M0/1 0 by -150,0",
            "d:pointerup P0/0 0", "d:mouseup M0/0 1", "d:lostpointercapture P0/0 0-", "d:click P0/0 1",
            "d:pointerout<c> P0/0 0", "d:pointerleave<c> P0/0 0---", "c:pointerover<d> P0/0 0", "a:pointerenter<d> P0/0 0---", "c:pointerenter<d> P0/0 0---",
            "d:mouseout<c> M0/0 0", "d:mouseleave<c> M0/0 0---", "c:mouseover<d> M0/0 0", "a:mouseenter<d> M0/0 0---", "c:mouseenter<d> M0/0 0---",
        ]
    );
    m.run("console.log(has, at('d').hasPointerCapture(1)); try { at('d').setPointerCapture(7) } catch (e) { console.log(e.name) }");
    assert_eq!(m.js.take_console(), ["true false", "NotFoundError"]);
}

#[test]
fn an_element_that_goes_away_under_the_mouse_is_left() {
    use MouseKind::{Look, Move};
    let mut m = mouse!(PAGE);
    m.at(Move, "c", 60.0, 0, 0);
    m.log();
    // Hidden: the mouse is over what was behind it.
    m.at(Look, "a", 60.0, 0, 0);
    assert_eq!(
        m.log(),
        ["c:pointerout<a> P-1/0 0", "c:pointerleave<a> P-1/0 0---", "a:pointerover<c> P-1/0 0", "c:mouseout<a> M0/0 0", "c:mouseleave<a> M0/0 0---", "a:mouseover<c> M0/0 0"]
    );
    m.at(Look, "c", 60.0, 0, 0);
    m.log();
    // Removed: nothing is left to tell it, and what is around it was never left.
    m.run("at('c').remove();");
    m.at(Look, "a", 60.0, 0, 0);
    assert_eq!(m.log(), ["a:pointerover<a> P-1/0 0", "a:mouseover<a> M0/0 0"]);
}

#[test]
fn from_outside_a_shadow_tree_the_mouse_is_over_its_host() {
    use MouseKind::Move;
    let mut m = mouse!("<body><div id=a></div><div id=b></div><div id=c></div><div id=d></div><div id=h></div><div id=o></div></body>");
    m.run(
        "const r = at('h').attachShadow({ mode: 'open' }); r.innerHTML = '<div id=s1></div><div id=s2></div>';
         for (const [n, x] of [['h', at('h')], ['s1', r.getElementById('s1')], ['s2', r.getElementById('s2')], ['o', at('o')], ['doc', document]])
           for (const t of ['mouseover', 'mouseout', 'mouseenter', 'mouseleave']) x.addEventListener(t, (ev) => log.push(n + ':' + t + ' ' + (ev.target.id || ev.target.localName) + '<' + (ev.relatedTarget && (ev.relatedTarget.id || ev.relatedTarget.localName)) + '>'));",
    );
    let deep = |m: &Mouse, id: &str| m.doc.descendants_deep(m.doc.root()).find(|&n| m.doc.attr(n, "id") == Some(id));
    let go = |m: &mut Mouse, node: Option<NodeId>| {
        m.js.mouse(&mut m.doc, Move, node, &[("buttons", 0.0), ("screenX", 0.0), ("screenY", 0.0)]);
        m.log()
    };
    let html = m.node("html");
    go(&mut m, html);
    let (s1, s2, o) = (deep(&m, "s1"), deep(&m, "s2"), m.node("o"));
    assert_eq!(
        go(&mut m, s1),
        ["doc:mouseout html<h>", "s1:mouseover s1<html>", "h:mouseover h<html>", "doc:mouseover h<html>", "h:mouseenter h<html>", "s1:mouseenter s1<html>"]
    );
    // Inside the tree nobody outside hears of it.
    assert_eq!(go(&mut m, s2), ["s1:mouseout s1<s2>", "s1:mouseleave s1<s2>", "s2:mouseover s2<s1>", "s2:mouseenter s2<s1>"]);
    assert_eq!(
        go(&mut m, o),
        [
            "s2:mouseout s2<o>", "h:mouseout h<o>", "doc:mouseout h<o>", "s2:mouseleave s2<o>", "h:mouseleave h<o>", "o:mouseover o<h>", "doc:mouseover o<h>",
            "o:mouseenter o<h>",
        ]
    );
}

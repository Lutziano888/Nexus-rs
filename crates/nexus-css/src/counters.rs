//! Counters (CSS Lists 3 §4): what `counter()` and `counters()` say depends on all that comes before an element, so
//! it is found in a walk of its own over the finished styles. That is also what makes it right after a partial
//! computation: whatever changed, the walk is over the whole tree, and it costs little.

use std::sync::Arc;

use nexus_dom::{Document, NodeId, NodeMap};

use crate::computed::{ComputedStyle, ContentC, ContentPart, ResetStyle};
use crate::hash::FastMap;
use crate::properties::{format_counter, Display};
use crate::table::StyleTable;

/// The counter of list items, which counts without being told to.
const LIST_ITEM: &str = "list-item";

/// Which counters the `content` of a document asks for: without any there is nothing to walk for.
#[derive(Clone, Copy, Default)]
pub(crate) struct Asked {
    pub(crate) any: bool,
    /// `list-item` is among them.
    pub(crate) list_items: bool,
}

impl Asked {
    pub(crate) fn note(&mut self, name: &str) {
        self.any = true;
        self.list_items |= name == LIST_ITEM;
    }

    pub(crate) fn merge(&mut self, other: Asked) {
        self.any |= other.any;
        self.list_items |= other.list_items;
    }
}

/// An element (or pseudo-element) the walk is in.
struct Open {
    el: Option<NodeId>,
    /// `display: contents`: it has no box, so what is in it counts as if it were in the element around.
    boxless: bool,
    /// For a list (`<ol>` …): what each of its items adds, -1 with `reversed`.
    step: Option<i64>,
    /// The counters it made itself. Those reach its later siblings only if there is none of the name further out.
    own: Vec<Arc<str>>,
    /// Those its children left to their later siblings.
    left: Vec<Arc<str>>,
}

impl Open {
    fn new(el: Option<NodeId>) -> Open {
        Open { el, boxless: false, step: None, own: Vec::new(), left: Vec::new() }
    }
}

struct Walk<'d> {
    doc: &'d Document,
    /// The counters in scope by name, the innermost last.
    scopes: FastMap<Arc<str>, Vec<i64>>,
    /// The elements the walk is in, the innermost last; the first stands for what is around the root.
    open: Vec<Open>,
    list_items: bool,
    list_item: Arc<str>,
}

/// Writes the texts of all counters into the `content` of `styles` and of the pseudo-elements.
pub(crate) fn number(
    doc: &Document,
    styles: &mut StyleTable,
    before: &mut Arc<NodeMap<ComputedStyle>>,
    after: &mut Arc<NodeMap<ComputedStyle>>,
    asked: Asked,
) {
    if !asked.any {
        return;
    }
    let (before, after) = (Arc::make_mut(before), Arc::make_mut(after));
    let mut walk = Walk { doc, scopes: FastMap::default(), open: vec![Open::new(None)], list_items: asked.list_items, list_item: LIST_ITEM.into() };
    let flat = doc.flat();
    for el in flat.descendants(doc.root()) {
        // What generates no box counts nothing, nor does anything in it (which has no style).
        let Some(style) = styles.get(el).filter(|s| s.reset.display != Display::None) else { continue };
        let parent = flat.parent_element(el);
        while walk.open.len() > 1 && walk.open.last().and_then(|o| o.el) != parent {
            walk.close(after);
        }
        walk.enter(Some(el), &style.reset);
        if let Some(content) = walk.written(style)
            && let Some(style) = styles.get_mut(el)
        {
            Arc::make_mut(&mut style.reset).content = content;
        }
        if let Some(style) = before.get_mut(&el) {
            walk.pseudo(style);
        }
    }
    while walk.open.len() > 1 {
        walk.close(after);
    }
}

impl Walk<'_> {
    /// Opens an element and does what its style says about counters.
    fn enter(&mut self, el: Option<NodeId>, style: &ResetStyle) {
        let list = el.filter(|&el| self.list_items && matches!(self.doc.local_name(el), Some("ol" | "ul" | "menu" | "dir")));
        let list = list.map(|el| list_start(self.doc, el));
        let boxless = style.display == Display::Contents;
        self.open.push(Open { boxless, step: list.map(|(_, step)| step), ..Open::new(el) });
        if boxless {
            return;
        }
        let names = |list: &[(Arc<str>, i64)]| list.iter().any(|(n, _)| &**n == LIST_ITEM);
        if let Some((first, step)) = list.filter(|_| !names(&style.counter_reset)) {
            self.reset(&self.list_item.clone(), first.saturating_sub(step));
        }
        for (name, value) in style.counter_reset.iter() {
            self.reset(name, *value);
        }
        let mut set = None;
        if let Some(el) = el.filter(|_| self.list_items && style.display == Display::ListItem) {
            if !names(&style.counter_increment) {
                let step = self.open.iter().rev().find_map(|o| o.step).unwrap_or(1);
                let counter = self.at(&self.list_item.clone());
                *counter = clamp(*counter + step);
            }
            if self.doc.local_name(el) == Some("li") && !names(&style.counter_set) {
                set = self.doc.attr(el, "value").and_then(parse_integer);
            }
        }
        for (name, delta) in style.counter_increment.iter() {
            let counter = self.at(name);
            *counter = clamp(counter.saturating_add(*delta));
        }
        if let Some(value) = set {
            *self.at(&self.list_item.clone()) = value;
        }
        for (name, value) in style.counter_set.iter() {
            *self.at(name) = clamp(*value);
        }
    }

    /// Makes a counter on the innermost open element. One of an earlier sibling (or its own) gives way to it.
    fn reset(&mut self, name: &Arc<str>, value: i64) {
        let (own, around) = self.open.split_last_mut().expect("the element is open");
        let mut beside = around.iter().rev().scan(true, |more, o| std::mem::replace(more, o.boxless).then_some(o));
        let replaces = own.own.contains(name) || beside.any(|o| o.left.contains(name));
        let stack = self.scopes.entry(name.clone()).or_default();
        if replaces {
            stack.pop();
        } else {
            own.own.push(name.clone());
        }
        stack.push(clamp(value));
    }

    /// The innermost counter of that name; without one it is made here.
    fn at(&mut self, name: &Arc<str>) -> &mut i64 {
        if self.scopes.get(name).is_none_or(Vec::is_empty) {
            self.reset(name, 0);
        }
        self.scopes.get_mut(name).and_then(|s| s.last_mut()).expect("made above")
    }

    /// A `::before` or `::after` of the innermost open element: a child of it that has no children.
    fn pseudo(&mut self, style: &mut ComputedStyle) {
        self.enter(None, &style.reset);
        self.write(style);
        self.leave();
    }

    fn close(&mut self, after: &mut NodeMap<ComputedStyle>) {
        if let Some(style) = self.open.last().and_then(|o| o.el).and_then(|el| after.get_mut(&el)) {
            self.pseudo(style);
        }
        self.leave();
    }

    /// Leaves the innermost open element: takes the counters out of scope that do not reach further.
    fn leave(&mut self) {
        let Some(done) = self.open.pop() else { return };
        if done.boxless {
            if let Some(around) = self.open.last_mut() {
                around.left.extend(done.left);
            }
            return;
        }
        for name in done.left {
            self.scopes.get_mut(&name).and_then(Vec::pop);
        }
        for name in done.own {
            let stack = self.scopes.get_mut(&name).expect("it was made");
            if stack.len() > 1 {
                stack.pop();
            } else if let Some(around) = self.open.last_mut() {
                around.left.push(name);
            }
        }
    }

    /// Puts the values into the `content` of `style`, if it has counters and they say something else than before.
    fn write(&self, style: &mut ComputedStyle) {
        if let Some(content) = self.written(style) {
            Arc::make_mut(&mut style.reset).content = content;
        }
    }

    /// The `content` of `style` with the counters as they are here; `None` if it says that already.
    fn written(&self, style: &ComputedStyle) -> Option<ContentC> {
        let ContentC::Items(parts) = &style.reset.content else { return None };
        let text = |part: &ContentPart| match part {
            ContentPart::Counter { name, between, style, text } => {
                let stack = self.scopes.get(name).map_or(&[][..], Vec::as_slice);
                let now = match (between, stack) {
                    (_, []) => format_counter(0, *style),
                    (None, [.., last]) => format_counter(*last, *style),
                    (Some(between), all) => all.iter().map(|c| format_counter(*c, *style)).collect::<Vec<_>>().join(between),
                };
                (now != **text).then_some(now)
            }
            _ => None,
        };
        let new: Vec<Option<String>> = parts.iter().map(text).collect();
        if new.iter().all(Option::is_none) {
            return None;
        }
        let written = parts.iter().zip(new).map(|(part, new)| {
            let mut part = part.clone();
            if let (ContentPart::Counter { text, .. }, Some(new)) = (&mut part, new) {
                *text = new.into();
            }
            part
        });
        Some(ContentC::Items(written.collect()))
    }
}

/// Counters are 32-bit numbers that stay at their ends, as in the other browsers.
fn clamp(value: i64) -> i64 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX))
}

/// The number of the first item of the list `owner`, and what each further one adds.
pub fn list_start(doc: &Document, owner: NodeId) -> (i64, i64) {
    if doc.local_name(owner) != Some("ol") {
        return (1, 1);
    }
    let reversed = doc.attr(owner, "reversed").is_some();
    let first = doc.attr(owner, "start").and_then(parse_integer).unwrap_or_else(|| {
        if reversed {
            doc.element_children(owner).filter(|&c| doc.local_name(c) == Some("li")).count() as i64
        } else {
            1
        }
    });
    (first, if reversed { -1 } else { 1 })
}

/// HTML "rules for parsing integers", clamped to the 32-bit range.
pub fn parse_integer(s: &str) -> Option<i64> {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0C', '\r']);
    let (negative, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits = &digits[..digits.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for d in digits.bytes() {
        v = (v * 10 + i64::from(d - b'0')).min(1 << 32);
    }
    Some(clamp(if negative { -v } else { v }))
}

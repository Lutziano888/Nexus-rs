//! What a layout found out is kept with the box tree, for the next layout of the same page: scripts change a little
//! and measure, again and again. What the next box tree did not take over from this one (see `renew`) is compared with
//! it, box by box; the parts that are the same in every respect the layout looks at keep what was found for them, and only the rest (and the
//! boxes around it) is laid out. The result is exactly that of a layout from nothing.

use std::collections::HashMap;
use std::ops::Range;

use nexus_css::{BorderCollapse, ComputedStyle, Display, Position};

use crate::block::{is_bfc_root, Flow};
use crate::layout::BoxKey;
use crate::pool::Pool;
use crate::renew::Before;
use crate::tree::{BoxId, BoxTree, Children, Ellipsis, FragKind, Fragment, Geometry, Hyphen, InlineContent, ItemKind, LayoutBox, Level, Source};

pub(crate) const NONE: u32 = u32::MAX;

/// Answers remembered per box.
const MAX_SEEN: usize = 8;

/// The boxes of a tree with their parents and children.
#[derive(Default)]
pub(crate) struct Kin {
    /// All boxes, parents before their children; the children of a box are next to each other.
    pub(crate) order: Vec<BoxId>,
    /// The box each box is a child of ([`NONE`] for none).
    pub(crate) parent: Vec<u32>,
    /// Where the children of each box are in `order`: its marker, then its blocks or the boxes in its inline content.
    kids: Vec<Range<u32>>,
    /// Where each box is in `order`.
    pub(crate) place: Vec<u32>,
    /// What each box is ([`traits`]).
    pub(crate) traits: Vec<u16>,
}

/// What the passes over all boxes ask of each of them: noted once, for a style is somewhere else in memory for every box.
pub(crate) mod traits {
    /// It starts a block formatting context.
    pub(crate) const CONTEXT: u16 = 1;
    pub(crate) const FLOAT: u16 = 2;
    /// `Level::OutOfFlow`.
    pub(crate) const OUT: u16 = 4;
    pub(crate) const TRANSFORMED: u16 = 8;
    /// `position` is not `static`.
    pub(crate) const POSITIONED: u16 = 16;
    pub(crate) const FIXED: u16 = 32;
    pub(crate) const STICKY: u16 = 64;
    /// A row or a group of rows.
    pub(crate) const ROW: u16 = 128;
    /// `border-collapse: collapse`.
    pub(crate) const COLLAPSED: u16 = 256;
}

impl Kin {
    pub(crate) fn of(tree: &BoxTree, root: BoxId) -> Kin {
        let n = tree.boxes.len();
        let mut kin = Kin { order: Vec::with_capacity(n), parent: vec![NONE; n], kids: vec![0..0; n], place: vec![NONE; n], traits: vec![0; n] };
        kin.order.push(root);
        kin.place[root.0 as usize] = 0;
        let mut i = 0;
        while i < kin.order.len() {
            let id = kin.order[i];
            i += 1;
            let start = kin.order.len() as u32;
            let b = tree.get(id);
            kin.traits[id.0 as usize] = traits_of(tree, id);
            if let Some(m) = b.marker {
                kin.add(id, m);
            }
            match &b.children {
                Children::Empty => {}
                Children::Blocks(list) => list.iter().for_each(|&k| kin.add(id, k)),
                Children::Inline(c) => {
                    for item in &tree.inlines[*c as usize].items {
                        if let ItemKind::Atomic(k) | ItemKind::Float(k) | ItemKind::OutOfFlow(k) = item.kind {
                            kin.add(id, k);
                        }
                    }
                }
            }
            kin.kids[id.0 as usize] = start..kin.order.len() as u32;
        }
        kin
    }

    fn add(&mut self, parent: BoxId, kid: BoxId) {
        if self.place[kid.0 as usize] == NONE {
            self.place[kid.0 as usize] = self.order.len() as u32;
            self.parent[kid.0 as usize] = parent.0;
            self.order.push(kid);
        }
    }

    pub(crate) fn kids(&self, id: BoxId) -> &[BoxId] {
        let r = &self.kids[id.0 as usize];
        &self.order[r.start as usize..r.end as usize]
    }
}

fn traits_of(tree: &BoxTree, id: BoxId) -> u16 {
    use traits::*;
    let b = tree.get(id);
    let r = &b.style.reset;
    let place = match r.position {
        Position::Static => 0,
        Position::Fixed => POSITIONED | FIXED,
        Position::Sticky => POSITIONED | STICKY,
        _ => POSITIONED,
    };
    let level = match b.level {
        Level::Float => FLOAT,
        Level::OutOfFlow => OUT,
        _ => 0,
    };
    let row = matches!(r.display, Display::TableRow | Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup);
    let when = |yes: bool, what: u16| if yes { what } else { 0 };
    place
        | level
        | when(is_bfc_root(tree, id), CONTEXT)
        | when(r.transformed, TRANSFORMED)
        | when(row, ROW)
        | when(b.style.inherited.border_collapse == BorderCollapse::Collapse, COLLAPSED)
}

/// One answer: what a box came out as for an input. Its position is its parent's business.
#[derive(Clone, Copy)]
pub(crate) struct Seen {
    pub(crate) key: BoxKey,
    pub(crate) flow: Flow,
    pub(crate) geo: Geometry,
}

/// What is known about one box (only of boxes whose layout depends on nothing but the input).
#[derive(Default)]
pub(crate) struct Known {
    seen: Vec<Seen>,
    /// The input that what is inside the box is laid out for now.
    pub(crate) placed: Option<BoxKey>,
    /// The input it was asked for last, if that is another one: the answer was known, the inside has yet to follow.
    pub(crate) owed: Option<BoxKey>,
}

impl Known {
    /// The answer for `key`, if it is known; the box now owes the inside that goes with it.
    pub(crate) fn ask(&mut self, key: &BoxKey) -> Option<Seen> {
        let seen = self.seen.iter().find(|s| s.key == *key).copied()?;
        self.owed = (self.placed != Some(*key)).then_some(*key);
        Some(seen)
    }

    /// The box was laid out.
    pub(crate) fn learn(&mut self, seen: Seen) {
        (self.placed, self.owed) = (Some(seen.key), None);
        if self.seen.iter().all(|s| s.key != seen.key) {
            if self.seen.len() >= MAX_SEEN {
                self.seen.remove(0);
            }
            self.seen.push(seen);
        }
    }

    /// The inside is no longer what any input gives.
    pub(crate) fn displaced(&mut self) {
        (self.placed, self.owed) = (None, None);
    }
}

/// What the layout of a tree leaves for the next one.
pub(crate) struct Kept {
    pub(crate) kin: Kin,
    pub(crate) known: Vec<Known>,
    /// Min- and max-content widths.
    pub(crate) sizes: Vec<Option<(f32, f32)>>,
    /// The boxes before they got their places on the page.
    pub(crate) flow: Vec<Geometry>,
    /// The fragments of inline contents whose `position: relative` moved them, before that.
    pub(crate) frags: HashMap<u32, Vec<Fragment>>,
}

/// What a new tree gets from the one before.
pub(crate) struct Carried {
    pub(crate) known: Vec<Known>,
    pub(crate) sizes: Vec<Option<(f32, f32)>>,
}

/// Whether two styles are the same for the layout (custom properties are not its concern).
fn same_style(a: &ComputedStyle, b: &ComputedStyle) -> bool {
    use std::sync::Arc;
    (Arc::ptr_eq(&a.reset, &b.reset) || a.reset == b.reset) && (Arc::ptr_eq(&a.inherited, &b.inherited) || a.inherited == b.inherited)
}

/// Compares the boxes of `new` with those of `old`.
struct Match<'a> {
    new: &'a BoxTree,
    old: &'a Before,
    /// The inline box of the new tree each one of the old tree is.
    inline_boxes: Vec<u32>,
}

impl Match<'_> {
    /// Whether box `b` is the same as `a`, their children aside.
    fn same_box(&mut self, b: &LayoutBox, a: &LayoutBox) -> bool {
        // The layout itself changes the borders of tables with collapsed borders and of their cells.
        let collapses = b.style.inherited.border_collapse == BorderCollapse::Collapse
            && matches!(b.style.reset.display, Display::Table | Display::InlineTable | Display::TableCell);
        if collapses
            || (b.level, b.item, b.control, b.span, b.source) != (a.level, a.item, a.control, a.span, a.source)
            || b.marker.is_some() != a.marker.is_some()
            || b.kind != a.kind
            || !same_style(&b.style, &a.style)
        {
            return false;
        }
        match (&b.children, &a.children) {
            (Children::Empty, Children::Empty) | (Children::Blocks(_), Children::Blocks(_)) => true,
            (&Children::Inline(x), &Children::Inline(y)) => self.same_content(x, y),
            _ => false,
        }
    }

    /// The same for inline contents `x` (new) and `y` (old), which has been laid out.
    fn same_content(&mut self, x: u32, y: u32) -> bool {
        let b = &self.new.inlines[x as usize];
        let Some(a) = self.old.inlines.get(y) else { return false };
        let (items, runs, glyphs) = a.own_counts();
        if b.items.len() != items
            || b.runs.len() != runs
            || b.glyphs.len() != glyphs
            || b.text != a.text
            || b.strut != a.strut
            || b.first_line != a.first_line
            || b.runs[..] != a.runs[..runs]
            || b.glyphs[..] != a.glyphs[..glyphs]
            || !same_option(&b.ellipsis, &a.ellipsis, same_ellipsis)
            || !same_option(&b.hyphen, &a.hyphen, same_hyphen)
        {
            return false;
        }
        match (b.carried, a.carried) {
            (None, None) => {}
            (Some(b), Some(a)) if self.same_inline_box(b, a) => {}
            _ => return false,
        }
        b.items.iter().zip(&a.items).all(|(b, a)| {
            (b.start, b.end) == (a.start, a.end)
                && match (&b.kind, &a.kind) {
                    (
                        ItemKind::Text { style, metrics, runs, node },
                        ItemKind::Text { style: old_style, metrics: old_metrics, runs: old_runs, node: old_node },
                    ) => (metrics, runs, node) == (old_metrics, old_runs, old_node) && same_style(style, old_style),
                    (&ItemKind::Open(b), &ItemKind::Open(a)) | (&ItemKind::Close(b), &ItemKind::Close(a)) => self.same_inline_box(b, a),
                    // The boxes themselves are compared as children.
                    (ItemKind::Atomic(_), ItemKind::Atomic(_)) | (ItemKind::Float(_), ItemKind::Float(_)) | (ItemKind::OutOfFlow(_), ItemKind::OutOfFlow(_)) => true,
                    (ItemKind::Break(b), ItemKind::Break(a)) => b == a,
                    _ => false,
                }
        })
    }

    /// Whether inline box `x` (new) is the same as `y` (old), and the ones around them too.
    fn same_inline_box(&mut self, x: u32, y: u32) -> bool {
        let mut pairs = Vec::new();
        let (mut x, mut y) = (x, y);
        loop {
            match self.inline_boxes[y as usize] {
                NONE => {}
                known if known == x => break,
                _ => return false,
            }
            let b = &self.new.inline_boxes[x as usize];
            let Some(a) = self.old.inline_boxes.get(y) else { return false };
            if b.source != a.source || b.metrics != a.metrics || b.base != a.base || b.culled != a.culled || !same_style(&b.style, &a.style) {
                return false;
            }
            pairs.push((x, y));
            (x, y) = match (b.parent, a.parent) {
                (None, None) => break,
                (Some(b), Some(a)) => (b, a),
                _ => return false,
            };
        }
        for (x, y) in pairs {
            self.inline_boxes[y as usize] = x;
        }
        true
    }
}

fn same_option<T>(a: &Option<T>, b: &Option<T>, same: impl Fn(&T, &T) -> bool) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same(a, b),
        _ => false,
    }
}

fn same_ellipsis(a: &Ellipsis, b: &Ellipsis) -> bool {
    (a.metrics, a.width, a.counts, a.node) == (b.metrics, b.width, b.counts, b.node) && a.run == b.run && a.glyphs == b.glyphs && same_style(&a.style, &b.style)
}

fn same_hyphen(a: &Hyphen, b: &Hyphen) -> bool {
    (a.item, &a.glyphs, a.metrics, a.width, a.counts) == (b.item, &b.glyphs, b.metrics, b.width, b.counts)
}

impl InlineContent {
    /// Items, runs and glyphs without the ellipsis a layout appended.
    pub(crate) fn own_counts(&self) -> (usize, usize, usize) {
        let counts = self.ellipsis.as_ref().map(|e| e.counts).or_else(|| self.hyphen.as_ref().map(|h| h.counts));
        counts.unwrap_or((self.items.len(), self.runs.len(), self.glyphs.len()))
    }

    /// Takes the ellipsis of an earlier layout off again.
    pub(crate) fn cut_ellipsis(&mut self) {
        let counts = self.own_counts();
        self.items.truncate(counts.0);
        self.runs.truncate(counts.1);
        self.glyphs.truncate(counts.2);
    }
}

/// Gives the boxes of `new` that are as in `old` what was found out about them. `reusable`: the boxes whose layout
/// depends on nothing but the input.
pub(crate) fn carry(new: &mut BoxTree, kin: &Kin, reusable: &[bool], mut old: Before) -> Option<Carried> {
    let (root, old_root) = (new.root?, old.root);
    // The old box each box may be: an element finds its own, anything else has the place of its neighbor's.
    let mut was = vec![NONE; new.boxes.len()];
    let mut is = vec![NONE; old.boxes.len()];
    // Which of them are, with all that is in them.
    let mut same = vec![false; new.boxes.len()];
    let moved = |&(from, to, n): &(u32, u32, u32)| (from as usize, to as usize, n as usize);
    for (from, to, n) in old.moved.iter().map(moved) {
        for i in 0..n {
            (was[to + i], is[from + i]) = ((from + i) as u32, (to + i) as u32);
        }
        same[to..to + n].fill(true);
    }
    if was[root.0 as usize] == NONE && is[old_root.0 as usize] == NONE {
        (was[root.0 as usize], is[old_root.0 as usize]) = (old_root.0, root.0);
    }
    let kept = &old.kept;
    for &id in &kin.order {
        // What is in it moved with it.
        if same[id.0 as usize] {
            continue;
        }
        let a = was[id.0 as usize];
        let old_kids = if a == NONE { &[] } else { kept.kin.kids(BoxId(a)) };
        let mut next = 0;
        for &k in kin.kids(id) {
            if same[k.0 as usize] {
                let o = was[k.0 as usize] as usize;
                if kept.kin.parent[o] == a {
                    next = (kept.kin.place[o] - kept.kin.kids[a as usize].start) as usize + 1;
                }
                continue;
            }
            let source = new.get(k).source;
            let main = match source {
                Source::Element(n) if new.by_node.get(&n) == Some(&k) => Some(old.by_node.get(&n).copied()),
                _ => None,
            };
            let found = match main {
                Some(own) => own.filter(|o| kept.kin.place[o.0 as usize] != NONE),
                None => old_kids.get(next).copied().filter(|&o| old.get(o.0).is_some_and(|b| b.source == source)),
            };
            let Some(o) = found.filter(|o| is[o.0 as usize] == NONE) else { continue };
            is[o.0 as usize] = k.0;
            was[k.0 as usize] = o.0;
            if kept.kin.parent[o.0 as usize] == a {
                next = (kept.kin.place[o.0 as usize] - kept.kin.kids[a as usize].start) as usize + 1;
            }
        }
    }
    let mut m = Match { new, old: &old, inline_boxes: vec![NONE; old.inline_boxes.len()] };
    for &id in kin.order.iter().rev() {
        let a = was[id.0 as usize];
        if a == NONE || same[id.0 as usize] || (id == root) != (a == old_root.0) {
            continue;
        }
        let (kids, old_kids) = (kin.kids(id), kept.kin.kids(BoxId(a)));
        same[id.0 as usize] = kids.len() == old_kids.len()
            && kids.iter().zip(old_kids).all(|(k, o)| same[k.0 as usize] && was[k.0 as usize] == o.0)
            && m.old.get(a).is_some_and(|a| m.same_box(m.new.get(id), a));
    }
    let inline_boxes = m.inline_boxes;
    let kept = &mut old.kept;
    let n = new.boxes.len();
    let mut out = Carried { known: Vec::with_capacity(n), sizes: vec![None; n] };
    let mut known = Pool::new(std::mem::take(&mut kept.known));
    // The place of a box in a new surrounding is not known yet.
    let settled = |i: usize, same: &[bool]| kin.parent[i] != NONE && same[kin.parent[i] as usize];
    // What moved is all there already, but it holds its place on the page.
    for (from, to, n) in old.moved.iter().map(moved) {
        for (b, geo) in new.boxes[to..to + n].iter_mut().zip(&kept.flow[from..from + n]) {
            (b.geo, b.anchor) = (*geo, None);
        }
        if !settled(to, &same) {
            new.boxes[to].geo = Geometry::default();
        }
        out.sizes[to..to + n].copy_from_slice(&kept.sizes[from..from + n]);
        // (One block after the other, as they are in the tree.)
        out.known.resize_with(to, Known::default);
        known.take(from..from + n, &mut out.known);
        for (known, _) in out.known[to..].iter_mut().zip(&reusable[to..]).filter(|(_, reusable)| !**reusable) {
            *known = Known::default();
        }
        // Done with.
        same[to..to + n].fill(false);
    }
    out.known.resize_with(n, Known::default);
    for &id in &kin.order {
        let i = id.0 as usize;
        if !same[i] {
            continue;
        }
        let a = was[i] as usize;
        out.sizes[i] = kept.sizes[a];
        if reusable[i] {
            out.known[i] = known.get_mut(a as u32).map(std::mem::take).unwrap_or_default();
        }
        if settled(i, &same) {
            new.boxes[i].geo = kept.flow[a];
        }
        if let (&Children::Inline(x), Some(&Children::Inline(y))) = (&new.boxes[i].children, old.boxes.get(a as u32).map(|b| &b.children))
            && let (to, Some(from)) = (&mut new.inlines[x as usize], old.inlines.get_mut(y))
        {
            let counts = from.own_counts();
            // The ellipsis has no boxes in it.
            to.items.extend(from.items.drain(counts.0..));
            to.runs.extend(from.runs.drain(counts.1..));
            to.glyphs.extend(from.glyphs.drain(counts.2..));
            to.lines = std::mem::take(&mut from.lines);
            to.frags = kept.frags.remove(&y).unwrap_or_else(|| std::mem::take(&mut from.frags));
            for line in &mut to.lines {
                line.through = line.through.map(|b| inline_boxes[b as usize]);
            }
            for f in &mut to.frags {
                match &mut f.kind {
                    FragKind::Text { .. } => {}
                    FragKind::Box { ib, .. } => *ib = inline_boxes[*ib as usize],
                    FragKind::Atomic(b) => *b = BoxId(is[b.0 as usize]),
                }
            }
        }
    }
    Some(out)
}

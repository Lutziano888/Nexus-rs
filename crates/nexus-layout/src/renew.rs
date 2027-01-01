//! Building the box tree of a page that changed a little: what an element generates is taken over from the tree before
//! where nothing it is made of changed. The boxes of an element and of everything in it are next to each other in the
//! arenas, so they move as a block, and the new tree is box for box the one that building from nothing gives.

use nexus_css::{BorderCollapse, StyleShot};
use nexus_dom::{Change, Document, Flat, NodeId, NodeMap, NodeSet};

use crate::build::is_table_part;
use crate::carry::{Kept, NONE};
use crate::pool::Pool;
use crate::tree::{BoxId, BoxTree, Children, FragKind, ImageStates, InlineBox, InlineContent, ItemKind, LayoutBox, Level, Source};

/// More nodes than this are not worth listing.
const MAX_STALE: usize = 8192;

/// What changed in a document since its boxes were made, styles aside, and in the boxes themselves (see
/// [`crate::rebuild_box_tree`]).
#[derive(Default)]
pub struct Stale {
    nodes: Vec<NodeId>,
    /// Came into the document, or what they show did: what is in them may have changed outside, unseen.
    added: Vec<NodeId>,
    /// Their boxes are not as they were built: the styles and pictures of that time say nothing about them.
    patched: NodeSet,
    all: bool,
}

impl Stale {
    /// Nothing is known: everything may have changed.
    pub fn everything(&mut self) {
        *self = Stale { all: true, ..Stale::default() };
    }

    /// The boxes of `n` were given another paint or picture where they are.
    pub fn patched(&mut self, n: NodeId) {
        if !self.all {
            self.patched.insert(n);
        }
    }

    /// Adds what the document says of itself: `changes` of `Document::take_changes` and `loose` of
    /// `Document::take_loose`.
    pub fn note(&mut self, doc: &Document, changes: &[Change], loose: &[NodeId]) {
        if self.all {
            return;
        }
        let shadows = doc.has_shadows();
        let slots = |n: NodeId| shadows && doc.descendants(n).any(|n| doc.local_name(n) == Some("slot"));
        // Where a slot was that is gone is not known any more.
        if loose.iter().any(|&n| slots(n)) {
            return self.everything();
        }
        // The children of a host are shown in its slots: a change to either may move each of them.
        let host_around = |n: NodeId| doc.containing_shadow(n).and_then(|root| doc.shadow_host(root));
        for change in changes {
            match *change {
                Change::Attr(n, ref name) if shadows && &**name == "slot" => self.added.extend(doc.node(n).parent.filter(|&p| doc.shadow_root(p).is_some())),
                Change::Attr(n, ref name) if shadows && &**name == "name" && doc.local_name(n) == Some("slot") => self.added.extend(host_around(n)),
                // They only count through the styles.
                Change::Attr(_, ref name) if matches!(&**name, "class" | "style" | "id" | "title" | "href" | "role") || name.starts_with("data-") || name.starts_with("aria-") => {}
                Change::Attr(n, _) | Change::Text(n) => self.nodes.push(n),
                Change::Added(n) => {
                    self.added.push(n);
                    if slots(n) {
                        // (Without children of the host the slots show what is in them.)
                        self.added.extend(host_around(n).filter(|&host| doc.node(host).first_child.is_some()));
                    }
                    self.added.extend(doc.node(n).parent.filter(|&p| doc.shadow_root(p).is_some()));
                }
                Change::Removed { node, .. } if slots(node) => return self.everything(),
                Change::Removed { parent, .. } if doc.shadow_root(parent).is_some() => self.added.push(parent),
                Change::Removed { parent, .. } => self.nodes.push(doc.shadow_host(parent).unwrap_or(parent)),
                Change::Shadow(host) => self.added.push(host),
            }
        }
        if self.nodes.len() + self.added.len() > MAX_STALE {
            self.everything();
        }
    }
}

/// What a tree was made from, to find out what is another now.
pub(crate) struct Made {
    pub(crate) styles: StyleShot,
    pub(crate) images: ImageStates,
    /// See `Fonts::version`.
    pub(crate) fonts: (u64, u64),
}

/// What is known about the boxes an element generated, beside its main box.
#[derive(Clone, Copy, Default)]
pub(crate) struct Span {
    /// Where the boxes, inline contents and inline boxes of the element and what is in it start and end.
    pub(crate) start: [u32; 3],
    pub(crate) end: [u32; 3],
    /// How deep the box is nested.
    pub(crate) depth: u32,
    /// The number of a list item.
    pub(crate) number: Option<i64>,
    /// In it are list items that a list around it numbers.
    pub(crate) numbered: bool,
}

/// The tree before, while the next one is made of it.
pub(crate) struct Before {
    pub(crate) boxes: Pool<LayoutBox>,
    pub(crate) inlines: Pool<InlineContent>,
    pub(crate) inline_boxes: Pool<InlineBox>,
    pub(crate) root: BoxId,
    pub(crate) by_node: NodeMap<BoxId>,
    pub(crate) kept: Box<Kept>,
    spans: Vec<Span>,
    /// The blocks of boxes that were taken over: where they were, where they are and how many.
    pub(crate) moved: Vec<(u32, u32, u32)>,
}

impl Before {
    /// `None` if nothing was kept for the tree after `old`.
    pub(crate) fn of(old: BoxTree) -> Option<Before> {
        Some(Before {
            root: old.root?,
            kept: old.kept?,
            boxes: Pool::new(old.boxes),
            inlines: Pool::new(old.inlines),
            inline_boxes: Pool::new(old.inline_boxes),
            by_node: old.by_node,
            spans: old.spans,
            moved: Vec::new(),
        })
    }

    pub(crate) fn get(&self, id: u32) -> Option<&LayoutBox> {
        self.boxes.get(id)
    }

    /// Whether `id` is a part of a table with collapsed borders: the layout changed its style.
    fn joined(&self, id: BoxId) -> bool {
        let mut id = id.0;
        while let Some(b) = self.get(id) {
            if !is_table_part(b.style.reset.display) {
                return b.style.inherited.border_collapse == BorderCollapse::Collapse;
            }
            id = self.kept.kin.parent[id as usize];
        }
        // One around it was taken away, or there is none.
        true
    }

    /// Takes the elements out of `tree.by_node` whose boxes of this tree, which it started from, were not taken over and
    /// that have none now.
    pub(crate) fn forget_gone(&self, tree: &mut BoxTree) {
        for (_, b) in self.boxes.left() {
            let Source::Element(n) = b.source else { continue };
            // Who has a box now has put it there.
            if let Some(&id) = tree.by_node.get(&n)
                && tree.boxes.get(id.0 as usize).is_none_or(|b| b.source != Source::Element(n))
            {
                tree.by_node.remove(&n);
            }
        }
    }

    /// Moves the box of element `n` with all that is in it to the end of `tree`, if it is there and as asked.
    pub(crate) fn take_over(&mut self, tree: &mut BoxTree, n: NodeId, level: Level, item: bool, depth: u32, number: Option<i64>) -> Option<BoxId> {
        let old = *self.by_node.get(&n)?;
        let span = self.spans[old.0 as usize];
        let b = self.get(old.0)?;
        let part = is_table_part(b.style.reset.display);
        if (b.level, b.item, span.depth, span.number) != (level, item, depth, number)
            || span.numbered
            || span.end[0] <= old.0
            || self.kept.kin.place[old.0 as usize] == NONE
            || (part && self.joined(old))
        {
            return None;
        }
        let to = [tree.boxes.len() as u32, tree.inlines.len() as u32, tree.inline_boxes.len() as u32];
        let by: [u32; 3] = std::array::from_fn(|i| to[i].wrapping_sub(span.start[i]));
        let range = |i: usize| span.start[i] as usize..span.end[i] as usize;
        let stay = by == [0; 3];
        self.boxes.take(range(0), &mut tree.boxes);
        self.inlines.take(range(1), &mut tree.inlines);
        self.inline_boxes.take(range(2), &mut tree.inline_boxes);
        if stay {
            tree.spans.extend_from_slice(&self.spans[range(0)]);
        } else {
            for (i, b) in (to[0]..).zip(&mut tree.boxes[to[0] as usize..]) {
                b.marker = b.marker.map(|m| moved(m, by[0]));
                match &mut b.children {
                    Children::Empty => {}
                    Children::Blocks(list) => list.iter_mut().for_each(|k| *k = moved(*k, by[0])),
                    Children::Inline(c) => *c = c.wrapping_add(by[1]),
                }
                if let Source::Element(n) = b.source {
                    tree.by_node.insert(n, BoxId(i));
                }
            }
            tree.spans.extend(self.spans[range(0)].iter().map(|s| Span {
                start: std::array::from_fn(|k| s.start[k].wrapping_add(by[k])),
                end: std::array::from_fn(|k| s.end[k].wrapping_add(by[k])),
                ..*s
            }));
            for b in &mut tree.inline_boxes[to[2] as usize..] {
                b.parent = b.parent.map(|p| p.wrapping_add(by[2]));
            }
        }
        // (Most pages have none.)
        let moved_frags = !self.kept.frags.is_empty();
        if moved_frags || !stay {
            for (i, c) in range(1).zip(&mut tree.inlines[to[1] as usize..]) {
                if let Some(frags) = self.kept.frags.remove(&(i as u32)) {
                    c.frags = frags;
                }
                if !stay {
                    shift(c, by);
                }
            }
        }
        self.moved.push((old.0, to[0], span.end[0] - span.start[0]));
        Some(BoxId(to[0]))
    }
}

fn moved(id: BoxId, by: u32) -> BoxId {
    BoxId(id.0.wrapping_add(by))
}

/// Everything in `c` that names boxes or inline boxes names them where they are now.
fn shift(c: &mut InlineContent, by: [u32; 3]) {
    let inline = |ib: &mut u32| *ib = ib.wrapping_add(by[2]);
    c.carried.iter_mut().for_each(inline);
    for item in &mut c.items {
        match &mut item.kind {
            ItemKind::Text { .. } | ItemKind::Break(_) => {}
            ItemKind::Open(ib) | ItemKind::Close(ib) => inline(ib),
            ItemKind::Atomic(b) | ItemKind::Float(b) | ItemKind::OutOfFlow(b) => *b = moved(*b, by[0]),
        }
    }
    c.lines.iter_mut().filter_map(|l| l.through.as_mut()).for_each(inline);
    for f in &mut c.frags {
        match &mut f.kind {
            FragKind::Text { .. } => {}
            FragKind::Box { ib, .. } => inline(ib),
            FragKind::Atomic(b) => *b = moved(*b, by[0]),
        }
    }
}

/// The nodes that something changed in or below, `styled` and the pictures of `images` included; `None` if that may be
/// all.
pub(crate) fn stale_paths(doc: &Document, flat: &Flat<'_>, stale: &Stale, styled: Vec<NodeId>, before: &ImageStates, images: &ImageStates) -> Option<NodeSet> {
    // Pictures in `content` are known by their address only.
    if stale.all || before.contents != images.contents {
        return None;
    }
    let mut path = NodeSet::default();
    let mut mark = |n: NodeId| {
        let mut cur = Some(n);
        while let Some(n) = cur.filter(|&n| path.insert(n)) {
            cur = flat.parent(n);
        }
    };
    stale.nodes.iter().chain(&stale.patched).copied().chain(styled).for_each(&mut mark);
    let mut whole = NodeSet::default();
    for &n in &stale.added {
        if !whole.contains(&n) && doc.is_connected(n) {
            for n in flat.descendants(n) {
                whole.insert(n);
                mark(n);
            }
        }
    }
    images.iter().filter(|(n, state)| before.get(n) != Some(state)).for_each(|(&n, _)| mark(n));
    before.keys().filter(|n| !images.contains_key(n)).for_each(|&n| mark(n));
    Some(path)
}

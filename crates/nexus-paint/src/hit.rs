//! Hit testing: the element painted last at a point, in the paint order of the display list (see
//! [`crate::build_display_list`]); and the top of an element, for scrolling to it. Without recursion: a work stack
//! of [`Task`]s like the display list builder's.

use std::collections::HashSet;

use nexus_css::{transform_matrix, PointerEvents, Visibility};
use nexus_dom::NodeId;
use nexus_layout::{BoxId, BoxTree, Children, FragKind, InlineBox, ItemKind, Rect, Source};

use crate::clip::{clip_contains, clip_of, containing_clips, parents};
use crate::build::{box_alpha, children, deferred, has_matrix, inline_alpha, own_context, screen_reader_only, sort_by_z, z_of};
use crate::text::{block_inlines, ifc_item_boxes};

/// The nearest element at or above a box.
type Elem = Option<NodeId>;

/// The element painted last at (`x`, `y`) (page coordinates in CSS px) of `tree` (laid out), in paint order: the
/// backgrounds and borders of the block boxes in flow, then the inline content in flow (inline boxes and text),
/// then the positioned boxes and those with `opacity` < 1 in tree order, each whole. Text counts for the innermost
/// inline box it is in, else for the owner of its line; anonymous boxes and pseudo-elements count for the nearest
/// element above. Boxes with `visibility` other than `visible` are not hit; boxes with `opacity: 0` are (as in
/// browsers). `None` outside every box or for a point that is not finite.
pub fn hit_test(tree: &BoxTree, x: f32, y: f32) -> Option<NodeId> {
    let root = tree.root?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    hit_from(tree, root, x, y, None)
}

/// Like [`hit_test`] for a page scrolled by `scroll` px in a window `view_h` px high: (`x`, `y`) is the point in
/// page coordinates (the window row plus the scroll). `fixed` and `sticky` boxes (see [`nexus_layout::Anchor`]) are
/// where they are painted, over the page and in front of each other in reverse order of painting.
pub fn hit_test_scrolled(tree: &BoxTree, x: f32, y: f32, scroll: f32, view_h: f32) -> Option<NodeId> {
    let root = tree.root?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    // One walk in paint order; an anchored box is walked with the point moved by its anchor, so it is in front of
    // or behind the rest exactly as it is painted (its `z-index` in the stacking context it belongs to).
    hit_from(tree, root, x, y, Some((scroll, view_h)))
}

/// The element at (`x`, `y`) in box `start` and what is in it; with `scroll` (and the window height) the anchored
/// boxes in it are where they are painted for that scroll.
fn hit_from(tree: &BoxTree, start: BoxId, x: f32, y: f32, scroll: Option<(f32, f32)>) -> Option<NodeId> {
    let inline_alpha = inline_alpha(tree);
    let block_inlines = block_inlines(tree);
    let mut hit = Hit {
        tree,
        x,
        y,
        alpha: box_alpha(tree, &inline_alpha, &block_inlines),
        item_boxes: None,
        found: None,
        outside: 0,
        parents: parents(tree),
        work: Vec::new(),
        contexts: Vec::new(),
        scroll,
    };
    hit.work.push(Task::Context(start, node(tree.get(start).source)));
    hit.run();
    hit.found
}

/// A step of the walk in paint order; the tasks of [`crate::build`] with the element of the box instead of its
/// decorations.
enum Task {
    Context(BoxId, Elem),
    Backgrounds(BoxId, Elem),
    Content(BoxId, Elem),
    Frags { owner: BoxId, ifc: u32, next: u32, elem: Elem },
    Deferred,
    /// The backgrounds of the block descendants of a box (its own is done).
    BackgroundsOf(BoxId, Elem),
    /// Ends a clip group; `true` if the point was outside it.
    PopClip(bool),
    /// Puts the point's row back (after or before an anchored box).
    SetY(f32),
}

/// What a stacking context still has to walk, in paint order, the next one last (see [`crate::build`]).
struct HitContext {
    id: BoxId,
    elem: Elem,
    waiting: Vec<Waiting>,
    /// The point as it was outside this context, if its box is transformed (inside, it is mapped back).
    restore: Option<(f32, f32)>,
}

enum Waiting {
    Box(BoxId, Elem),
    Content,
}

struct Hit<'a> {
    tree: &'a BoxTree,
    x: f32,
    y: f32,
    /// Per box: its alpha for deferring, as in the display list builder.
    alpha: Vec<f32>,
    /// The innermost inline box of every item of one inline formatting context, made when a text in it is hit.
    item_boxes: Option<(u32, Vec<Option<u32>>)>,
    /// The element of the last box, inline box or text at the point.
    found: Elem,
    work: Vec<Task>,
    /// Per open stacking context: its deferred boxes still to walk, the next one last.
    contexts: Vec<HitContext>,
    /// The scroll and window height: anchored boxes are moved by their anchor (`None`: they stay where laid out).
    scroll: Option<(f32, f32)>,
    /// Per box: the box it is in.
    parents: Vec<Option<BoxId>>,
    /// The number of open clips the point is outside of: nothing is hit while it is above 0.
    outside: u32,
}

impl Hit<'_> {
    fn run(&mut self) {
        while let Some(task) = self.work.pop() {
            match task {
                Task::Context(id, elem) => self.context(id, elem),
                Task::Backgrounds(id, elem) => self.backgrounds(id, elem),
                Task::Content(id, elem) => self.content(id, elem),
                Task::Frags { owner, ifc, next, elem } => self.frags(owner, ifc, next, elem),
                Task::Deferred => self.deferred(),
                Task::PopClip(outside) => self.outside -= u32::from(outside),
                Task::SetY(y) => self.y = y,
                Task::BackgroundsOf(id, elem) => self.backgrounds_inner(id, elem),
            }
        }
    }

    /// Like the builder's, but also for `opacity: 0`: such boxes are hit though not painted.
    fn context(&mut self, id: BoxId, elem: Elem) {
        // Inside a transformed box the point is the one that the transformation brought here.
        let restore = has_matrix(self.tree.get(id)).then(|| {
            let old = (self.x, self.y);
            let b = self.tree.get(id);
            let r = b.geo.border_box();
            let m = transform_matrix(&b.style.reset.transform, b.style.reset.transform_origin, (r.x, r.y, r.width, r.height));
            let det = m[0] * m[3] - m[1] * m[2];
            if det.is_finite() && det.abs() > 1e-12 {
                let (px, py) = (old.0 - m[4], old.1 - m[5]);
                self.x = (m[3] * px - m[2] * py) / det;
                self.y = (m[0] * py - m[1] * px) / det;
            } else {
                (self.x, self.y) = (f32::NAN, f32::NAN);
            }
            old
        });
        let mut found = self.positioned(id, elem);
        let negative = sort_by_z(self.tree, &mut found);
        let mut waiting: Vec<Waiting> = found.drain(..negative).map(|(b, e)| Waiting::Box(b, e)).collect();
        waiting.push(Waiting::Content);
        waiting.extend(found.into_iter().map(|(b, e)| Waiting::Box(b, e)));
        waiting.reverse();
        // The box itself first.
        let b = self.tree.get(id);
        if self.hits(&b.style, b.geo.border_box()) {
            self.found = elem;
        }
        self.contexts.push(HitContext { id, elem, waiting, restore });
        self.work.push(Task::Deferred);
    }

    fn deferred(&mut self) {
        let Some(context) = self.contexts.last_mut() else { return };
        let (id, ctx_elem) = (context.id, context.elem);
        let Some(waiting) = context.waiting.pop() else {
            if let Some(done) = self.contexts.pop()
                && let Some((x, y)) = done.restore
            {
                (self.x, self.y) = (x, y);
            }
            return;
        };
        self.work.push(Task::Deferred);
        let (next, elem) = match waiting {
            Waiting::Box(b, e) => (b, e),
            Waiting::Content => {
                self.work.extend([Task::Content(id, ctx_elem), Task::BackgroundsOf(id, ctx_elem)]);
                return;
            }
        };
        // An anchored box is walked with the point moved to where the box was laid out; the row comes back after it.
        let moved = match (self.scroll, self.tree.get(next).anchor) {
            (Some((scroll, view_h)), Some(anchor)) => Some(self.y - anchor.offset(scroll, view_h)),
            _ => None,
        };
        if moved.is_some() {
            self.work.push(Task::SetY(self.y));
        }
        // A positioned box is cut by the boxes it is contained in (as when painting).
        if self.tree.get(next).anchor.is_none() {
            for (rect, radii) in containing_clips(self.tree, &self.parents, next) {
                self.begin_clip(rect, radii);
            }
        }
        if own_context(self.tree.get(next), self.alpha(next)) {
            self.work.push(Task::Context(next, elem));
            if let Some(y) = moved {
                self.work.push(Task::SetY(y));
            }
            return;
        }
        let found = self.positioned(next, elem);
        let tree = self.tree;
        if let Some(context) = self.contexts.last_mut() {
            // As when painting: a positive `z-index` belongs to the stacking context around and goes to its place
            // among the boxes the context already waits for; the others come right after this box.
            let mut near = Vec::new();
            for (b, e) in found {
                let z = z_of(tree.get(b));
                if z > 0 {
                    let at = context.waiting.iter().take_while(|w| matches!(w, Waiting::Box(x, _) if z_of(tree.get(*x)) > z)).count();
                    context.waiting.insert(at, Waiting::Box(b, e));
                } else {
                    near.push((b, e));
                }
            }
            context.waiting.extend(near.into_iter().rev().map(|(b, e)| Waiting::Box(b, e)));
        }
        self.work.extend([Task::Content(next, elem), Task::Backgrounds(next, elem)]);
        if let Some(y) = moved {
            self.work.push(Task::SetY(y));
        }
    }

    /// The deferred descendants of `id` (with element `elem`) in tree order, with their elements; not those inside
    /// such a box.
    fn positioned(&self, id: BoxId, elem: Elem) -> Vec<(BoxId, Elem)> {
        let mut found = Vec::new();
        let mut stack = Vec::new();
        children(self.tree, id, elem, &mut stack);
        while let Some((c, outer)) = stack.pop() {
            let elem = self.elem(outer, c);
            let b = self.tree.get(c);
            if screen_reader_only(b) {
                continue;
            }
            if deferred(b, self.alpha(c)) {
                found.push((c, elem));
            } else {
                children(self.tree, c, elem, &mut stack);
            }
        }
        found
    }

    fn backgrounds(&mut self, id: BoxId, elem: Elem) {
        let b = self.tree.get(id);
        if self.hits(&b.style, b.geo.border_box()) {
            self.found = elem;
        }
        self.backgrounds_inner(id, elem);
    }

    fn backgrounds_inner(&mut self, id: BoxId, elem: Elem) {
        let b = self.tree.get(id);
        self.clip_descendants(id);
        if let Children::Blocks(list) = &b.children {
            for &c in list.iter().rev() {
                if !deferred(self.tree.get(c), self.alpha(c)) {
                    let elem = self.elem(elem, c);
                    self.work.push(Task::Backgrounds(c, elem));
                }
            }
        }
    }

    fn content(&mut self, id: BoxId, elem: Elem) {
        let tree = self.tree;
        let b = tree.get(id);
        self.clip_descendants(id);
        match &b.children {
            Children::Empty => {}
            Children::Blocks(list) => {
                for &c in list.iter().rev() {
                    if !deferred(tree.get(c), self.alpha(c)) {
                        let elem = self.elem(elem, c);
                        self.work.push(Task::Content(c, elem));
                    }
                }
            }
            Children::Inline(i) => {
                self.work.push(Task::Frags { owner: id, ifc: *i, next: 0, elem });
                for item in tree.inlines.get(*i as usize).map_or(&[][..], |c| &c.items[..]).iter().rev() {
                    if let ItemKind::Float(f) = item.kind
                        && !deferred(tree.get(f), self.alpha(f))
                    {
                        let elem = self.elem(elem, f);
                        self.work.extend([Task::Content(f, elem), Task::Backgrounds(f, elem)]);
                    }
                }
            }
        }
        if let Some(m) = b.marker
            && let Children::Inline(i) = tree.get(m).children
        {
            let elem = self.elem(elem, m);
            self.work.push(Task::Frags { owner: m, ifc: i, next: 0, elem });
        }
    }

    fn frags(&mut self, owner: BoxId, ifc: u32, next: u32, elem: Elem) {
        let tree = self.tree;
        let Some(content) = tree.inlines.get(ifc as usize) else { return };
        let origin = tree.get(owner).geo.content_box();
        for (k, f) in content.frags.iter().enumerate().skip(next as usize) {
            let rect = Rect { x: origin.x + f.x, y: origin.y + f.y, width: f.width, height: f.height };
            match f.kind {
                FragKind::Box { ib, .. } => {
                    let style = tree.inline_boxes.get(ib as usize).map(|b| &b.style);
                    let visible = style.is_some_and(|s| self.hits(s, rect));
                    if visible {
                        self.found = self.inline_elem(Some(ib), elem);
                    }
                }
                FragKind::Text { item, .. } => {
                    let visible = match content.items.get(item as usize).map(|i| &i.kind) {
                        Some(ItemKind::Text { style, .. }) => self.hits(style, rect),
                        _ => false,
                    };
                    if visible {
                        let ib = self.item_box(ifc, item);
                        self.found = self.inline_elem(ib, elem);
                    }
                }
                FragKind::Atomic(id) => {
                    if deferred(tree.get(id), self.alpha(id)) {
                        continue;
                    }
                    let next = u32::try_from(k + 1).unwrap_or(u32::MAX);
                    let inner = self.elem(elem, id);
                    let resume = Task::Frags { owner, ifc, next, elem };
                    self.work.extend([resume, Task::Content(id, inner), Task::Backgrounds(id, inner)]);
                    return;
                }
            }
        }
    }

    /// Starts a clip group for the tasks pushed next; the point being outside it hides what is in it.
    fn begin_clip(&mut self, rect: Rect, radii: crate::list::Radii) {
        let outside = !clip_contains(rect, radii, self.x, self.y);
        self.outside += u32::from(outside);
        self.work.push(Task::PopClip(outside));
    }

    fn clip_descendants(&mut self, id: BoxId) {
        if let Some((rect, radii)) = clip_of(self.tree, &self.parents, id) {
            self.begin_clip(rect, radii);
        }
    }

    fn alpha(&self, id: BoxId) -> f32 {
        self.alpha.get(id.0 as usize).copied().unwrap_or(1.0)
    }

    /// The point is in `r` (left and top edges included). NaN never is.
    fn contains(&self, r: Rect) -> bool {
        self.x >= r.x && self.x < r.x + r.width && self.y >= r.y && self.y < r.y + r.height
    }

    /// A box (or a part of one) with `style` at `r` is hit here: visible, `pointer-events` not `none`, and the
    /// point is in `r` and inside every open clip. A child that sets `pointer-events: auto` again is hit though
    /// its parent is `none`: the walk does not stop at such a parent.
    fn hits(&self, style: &nexus_css::ComputedStyle, r: Rect) -> bool {
        style.inherited.visibility == Visibility::Visible
            && style.inherited.pointer_events != PointerEvents::None
            && self.outside == 0
            && self.contains(r)
    }

    /// The element of box `id` in a box with element `outer`.
    fn elem(&self, outer: Elem, id: BoxId) -> Elem {
        node(self.tree.get(id).source).or(outer)
    }

    /// The element of inline box `ib` (or of the nearest inline box around it that has one), else `owner`.
    fn inline_elem(&self, ib: Option<u32>, owner: Elem) -> Elem {
        let boxes = &self.tree.inline_boxes;
        std::iter::successors(ib, |&b| boxes.get(b as usize).and_then(|b| b.parent))
            .take(boxes.len())
            .find_map(|b| boxes.get(b as usize).and_then(|b| node(b.source)))
            .or(owner)
    }

    /// The innermost inline box item `item` of inline formatting context `ifc` is in.
    fn item_box(&mut self, ifc: u32, item: u32) -> Option<u32> {
        if self.item_boxes.as_ref().is_none_or(|(i, _)| *i != ifc) {
            let content = self.tree.inlines.get(ifc as usize)?;
            self.item_boxes = Some((ifc, ifc_item_boxes(self.tree, content)));
        }
        self.item_boxes.as_ref().and_then(|(_, v)| v.get(item as usize)).copied().flatten()
    }
}

/// The element that generated a box: the element itself, or the one of its pseudo-element; `None` if anonymous.
fn node(source: Source) -> Option<NodeId> {
    match source {
        Source::Element(n) | Source::Before(n) | Source::After(n) | Source::Marker(n) => Some(n),
        Source::Anonymous => None,
    }
}

/// The border boxes of the inline elements of `tree` (laid out), which have no box of their own there: around all their
/// parts on the lines and the blocks in them.
pub fn inline_rects(tree: &BoxTree) -> Vec<(NodeId, Rect)> {
    let boxes = &tree.inline_boxes;
    if boxes.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Option<Rect>> = vec![None; boxes.len()];
    let mut add = |ib: u32, r: Rect| {
        let Some(slot) = out.get_mut(ib as usize) else { return };
        *slot = Some(match *slot {
            None => r,
            Some(o) => {
                let (x, y) = (o.x.min(r.x), o.y.min(r.y));
                Rect { x, y, width: (o.x + o.width).max(r.x + r.width) - x, height: (o.y + o.height).max(r.y + r.height) - y }
            }
        });
    };
    let chain = |ib: Option<u32>| std::iter::successors(ib, |&b| boxes.get(b as usize).and_then(|b| b.parent)).take(boxes.len());
    for b in &tree.boxes {
        let Children::Inline(i) = b.children else { continue };
        let Some(content) = tree.inlines.get(i as usize) else { continue };
        if content.frags.is_empty() || (content.carried.is_none() && !content.items.iter().any(|i| matches!(i.kind, ItemKind::Open(_)))) {
            continue;
        }
        let items = ifc_item_boxes(tree, content);
        let origin = b.geo.content_box();
        for f in &content.frags {
            let r = Rect { x: origin.x + f.x, y: origin.y + f.y, width: f.width, height: f.height };
            match f.kind {
                FragKind::Box { ib, .. } => add(ib, r),
                // On the lines in between, a box without a look of its own is only where its text is.
                FragKind::Text { item, .. } => {
                    chain(items.get(item as usize).copied().flatten()).filter(|&b| boxes.get(b as usize).is_some_and(InlineBox::is_culled)).for_each(|b| add(b, r));
                }
                FragKind::Atomic(_) => {}
            }
        }
    }
    // Only an inline box that goes on behind a block has one in it.
    let split = tree.inlines.iter().any(|c| c.carried.is_some());
    for (b, ib) in tree.boxes.iter().zip(if split { block_inlines(tree) } else { Vec::new() }) {
        if ib.is_some() {
            chain(ib).for_each(|i| add(i, b.geo.border_box()));
        }
    }
    let of = |(b, r): (&InlineBox, Option<Rect>)| match b.source {
        Source::Element(n) => Some((n, r?)),
        _ => None,
    };
    boxes.iter().zip(out).filter_map(of).collect()
}

/// The top of element `node` of `tree` (laid out) in page coordinates: of its border box; for an inline element,
/// the top of its first (topmost) fragment: a part of its inline box, text, an atomic inline or a block in it.
/// `None` for an element without boxes (`display: none`, `contents`) or a top that is not finite.
pub fn element_top(tree: &BoxTree, node: NodeId) -> Option<f32> {
    if let Some(b) = tree.box_of(node) {
        return Some(tree.get(b).geo.border_box().y).filter(|y| y.is_finite());
    }
    let target = Source::Element(node);
    let ib = tree.inline_boxes.iter().position(|b| b.source == target)?;
    let ib = u32::try_from(ib).ok()?;
    let boxes = &tree.inline_boxes;
    // Inline box `inner` is `ib` or in it.
    let within = |inner: Option<u32>| {
        let mut chain = std::iter::successors(inner, |&b| boxes.get(b as usize).and_then(|b| b.parent));
        chain.by_ref().take(boxes.len()).any(|b| b == ib)
    };
    let mut owners = vec![None; tree.inlines.len()];
    for (i, b) in tree.boxes.iter().enumerate() {
        if let Children::Inline(c) = b.children
            && let Some(slot) = owners.get_mut(c as usize)
        {
            *slot = u32::try_from(i).ok().map(BoxId);
        }
    }
    let mut top: Option<f32> = None;
    let mut add = |y: f32| {
        if y.is_finite() {
            top = Some(top.map_or(y, |t| t.min(y)));
        }
    };
    for (content, owner) in tree.inlines.iter().zip(&owners) {
        let Some(owner) = *owner else { continue };
        let opens = content.items.iter().any(|i| matches!(i.kind, ItemKind::Open(b) if b == ib));
        if !opens && !within(content.carried) {
            continue;
        }
        let items = ifc_item_boxes(tree, content);
        let atomics: HashSet<BoxId> = content
            .items
            .iter()
            .zip(&items)
            .filter_map(|(i, &b)| match i.kind {
                ItemKind::Atomic(c) | ItemKind::Float(c) if within(b) => Some(c),
                _ => None,
            })
            .collect();
        let origin = tree.get(owner).geo.content_box();
        for f in &content.frags {
            let ours = match f.kind {
                FragKind::Box { ib: b, .. } => within(Some(b)),
                FragKind::Text { item, .. } => within(items.get(item as usize).copied().flatten()),
                FragKind::Atomic(c) => atomics.contains(&c),
            };
            if ours {
                add(origin.y + f.y);
            }
        }
        // Floats have no fragment of their own.
        for (i, &b) in content.items.iter().zip(&items) {
            if let ItemKind::Float(c) = i.kind
                && within(b)
            {
                add(tree.get(c).geo.border_box().y);
            }
        }
    }
    // Blocks in the element split it: they are its content too.
    for (b, inline) in tree.boxes.iter().zip(block_inlines(tree)) {
        if within(inline) {
            add(b.geo.border_box().y);
        }
    }
    top
}

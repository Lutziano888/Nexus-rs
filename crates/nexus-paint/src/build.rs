//! The display list of a laid-out box tree: the canvas, block boxes, inline boxes, text and the paint order, a
//! simplified CSS 2.1 Appendix E (see the M4 plan). Without recursion: a work stack of [`Task`]s.

use std::sync::Arc;

use nexus_css::{transform_matrix, BlendMode, ClipShapeC, Color, FilterOpC, bg_layer, Appearance, BorderStyle, BgSizeC, ComputedStyle, LP, Overflow, Position, Rgba, Visibility, ZIndex};
use nexus_dom::{Document, NodeId};
use nexus_layout::{BoxId, BoxKind, BoxTree, Children, FragKind, ItemKind, LayoutBox, Level, Rect, Source};
use nexus_text::Fonts;

use crate::clip::{self, clip_of, containing_clips};
use crate::image::{inset, object_size, place, tile_size, ImageLookup, NoImages};
use crate::list::{clamp_len, DisplayList, Item, Overlay, Radii};
use crate::text::{block_inlines, item_boxes, Chain, TextPainter};

/// Chrome's colors for form controls with `appearance: auto`.
const ACCENT: Rgba = Rgba { r: 0, g: 117, b: 255, a: 255 };
const CONTROL_BORDER: Rgba = Rgba { r: 118, g: 118, b: 118, a: 255 };
const CONTROL_WHITE: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };
/// The round corners of a field or button that the page did not style.
const NATIVE_RADIUS: f32 = 2.0;
const CONTROL_TRACK: Rgba = Rgba { r: 230, g: 230, b: 230, a: 255 };
const CONTROL_DISABLED: Rgba = Rgba { r: 176, g: 176, b: 176, a: 255 };
const METER_GOOD: Rgba = Rgba { r: 16, g: 124, b: 16, a: 255 };
const METER_SUBOPTIMAL: Rgba = Rgba { r: 255, g: 185, b: 0, a: 255 };
const METER_BAD: Rgba = Rgba { r: 209, g: 52, b: 56, a: 255 };

/// The check mark of a checked checkbox, as a polygon inside `r`.
fn check_mark(r: Rect) -> Arc<[[f32; 2]]> {
    let p = |fx: f32, fy: f32| [r.x + r.width * fx, r.y + r.height * fy];
    [p(0.14, 0.44), p(0.42, 0.80), p(0.88, 0.22), p(0.80, 0.14), p(0.42, 0.60), p(0.22, 0.36)].into()
}

/// `r` shrunk by `by` on every side.
fn inset_rect(r: Rect, by: f32) -> Rect {
    Rect { x: r.x + by, y: r.y + by, width: (r.width - 2.0 * by).max(0.0), height: (r.height - 2.0 * by).max(0.0) }
}

/// The display list of `tree` (laid out) for `doc`. Paint order: the canvas; the backgrounds and borders of the
/// block boxes in tree order; the inline content in tree order, line by line, each fragment in turn (inline box
/// backgrounds and borders; underlines and overlines, text, line-throughs; atomic inlines and floats painted
/// whole); last the positioned boxes and those with `opacity` < 1 (also blocks in a translucent inline box) in tree
/// order, each whole. The root, boxes with `opacity` < 1 and positioned boxes with a `z-index` other than `auto` are
/// stacking contexts: their positioned descendants are painted in them. `fonts` are the ones `tree` was built with
/// (the faces of the text items).
pub fn build_display_list(doc: &Document, tree: &BoxTree, fonts: &Fonts) -> DisplayList {
    build_display_list_with(doc, tree, fonts, &NoImages)
}

/// Like [`build_display_list`], with the images `images` knows: background layers and `<img>` content become
/// [`Item::Image`]s.
pub fn build_display_list_with(doc: &Document, tree: &BoxTree, _fonts: &Fonts, images: &dyn ImageLookup) -> DisplayList {
    let mut list = DisplayList::new();
    let Some(root) = tree.root else { return list };
    // Growing them step by step copies everything over and over.
    list.items.reserve(tree.boxes.len() * 2);
    list.bounds.reserve(tree.boxes.len() * 2);
    let donor = canvas(doc, tree, root, &mut list);
    let mut text = TextPainter::default();
    let inline_decos = text.decos.of_inline_boxes(tree);
    let chain = text.decos.of_box(None, tree.get(root), tree, None);
    let inline_alpha = inline_alpha(tree);
    let block_inlines = block_inlines(tree);
    let mut b = Builder {
        doc,
        tree,
        images,
        list,
        donor,
        alpha: box_alpha(tree, &inline_alpha, &block_inlines),
        inline_alpha,
        inline_decos,
        item_boxes: item_boxes(tree),
        block_inlines,
        text,
        text_bottom: 0.0,
        work: Vec::new(),
        contexts: Vec::new(),
        outer: Vec::new(),
        parents: clip::parents(tree),
        clip_bottoms: Vec::new(),
    };
    b.work.push(Task::Context(root, chain));
    b.run();
    let mut list = b.list;
    list.extent = extent(tree, root, &list, b.text_bottom);
    list
}

/// A step of painting. A [`Chain`] holds the text decorations of a box: its own and those it gets from outside.
enum Task {
    /// Paints a stacking context whole: its boxes, then the positioned boxes in it (in an opacity group if its
    /// `opacity` is below 1).
    Context(BoxId, Chain),
    /// The background and border of a box, then those of its block descendants in flow, in tree order.
    Backgrounds(BoxId),
    /// The inline content of a box and of its block descendants in flow, in tree order.
    Content(BoxId, Chain),
    /// The fragments of inline formatting context `ifc` of `owner` (relative to its content box), from `next` on;
    /// `deco`: the decorations of `owner`. An atomic inline or a float is painted whole in between: the task stops
    /// there and goes on after it.
    Frags { owner: BoxId, ifc: u32, next: u32, deco: Chain },
    /// The next waiting positioned box of the innermost stacking context; ends the context when none is left.
    Deferred,
    /// Ends the overlay of an anchored box (see [`Builder::begin_overlay`]).
    EndOverlay,
    /// Ends the clip group started at this index of the list (see [`Builder::begin_clip`]).
    PopClip(usize),
    /// The backgrounds of the block descendants of a box (its own is already painted).
    BackgroundsOf(BoxId),
}

/// What a stacking context still has to paint.
enum Waiting {
    /// A positioned box (or one with `opacity` < 1) with its decorations.
    Box(BoxId, Chain),
    /// The context's own box content and its descendants in flow.
    Content,
}

/// A stacking context being painted.
struct Context {
    id: BoxId,
    chain: Chain,
    /// What is still to paint in order, the next one last: boxes with a negative `z-index`, the content, then the
    /// other positioned boxes in tree order, then those with a positive `z-index` by `z-index`.
    waiting: Vec<Waiting>,
    /// Index of its [`Item::PushOpacity`], if it is in an opacity group.
    group: Option<usize>,
    /// Index of its [`Item::PushTransform`] (inside the opacity group), if its box has a transform.
    transform: Option<usize>,
    /// The overlays begun in it (indexes into the page list's overlays): their rest ends with the context.
    overlays: Vec<usize>,
}

/// The `z-index` of a box that is painted late: its value if it is positioned (else 0).
pub(crate) fn z_of(b: &LayoutBox) -> i32 {
    match (positioned(b), b.style.reset.z_index) {
        (false, _) | (_, ZIndex::Auto) => 0,
        (_, ZIndex::Value(n)) => n,
    }
}

/// Sorts `boxes` (in tree order) by `z-index`, stable; returns how many have a negative one.
pub(crate) fn sort_by_z<T>(tree: &BoxTree, boxes: &mut [(BoxId, T)]) -> usize {
    boxes.sort_by_key(|(id, _)| z_of(tree.get(*id)));
    boxes.iter().take_while(|(id, _)| z_of(tree.get(*id)) < 0).count()
}

/// The local name of element `n`.
fn doc_name(doc: &Document, n: NodeId) -> Option<&str> {
    doc.local_name(n)
}

struct Builder<'a> {
    doc: &'a Document,
    tree: &'a BoxTree,
    images: &'a dyn ImageLookup,
    list: DisplayList,
    /// The box whose background became the canvas: it does not paint it again.
    donor: Option<BoxId>,
    /// Per box: its `opacity` times that of the inline boxes a block inside inline content is in. A block in a
    /// translucent inline box is painted as an opacity group like a block with its own `opacity` < 1.
    alpha: Vec<f32>,
    /// Per inline box: the product of its `opacity` and that of the inline boxes it is in. Inline boxes get no
    /// group: the alpha is multiplied into the colors of their fragments (and text).
    inline_alpha: Vec<f32>,
    /// Per inline box: its decorations and those of the inline boxes it is in.
    inline_decos: Vec<Chain>,
    /// Per inline formatting context and item: the innermost inline box the item is in.
    item_boxes: Vec<Vec<Option<u32>>>,
    /// Per box: the innermost inline box a block inside inline content is in.
    block_inlines: Vec<Option<u32>>,
    text: TextPainter,
    /// The lowest bottom of the line boxes, text fragments and underlines painted.
    text_bottom: f32,
    work: Vec<Task>,
    contexts: Vec<Context>,
    /// The page list, the anchor and the `text_bottom` of the page while an overlay is painted into `list`.
    outer: Vec<(DisplayList, nexus_layout::Anchor, f32, usize)>,
    /// Per box: the box it is in (`None` for the root).
    parents: Vec<Option<BoxId>>,
    /// The lowest bottom edge that is still visible inside the open clips, innermost last (for `text_bottom`).
    clip_bottoms: Vec<f32>,
}

impl Builder<'_> {
    fn run(&mut self) {
        while let Some(task) = self.work.pop() {
            match task {
                Task::Context(id, chain) => self.context(id, chain),
                Task::Backgrounds(id) => self.backgrounds(id),
                Task::Content(id, chain) => self.content(id, chain),
                Task::Frags { owner, ifc, next, deco } => self.frags(owner, ifc, next, deco),
                Task::Deferred => self.deferred(),
                Task::EndOverlay => self.end_overlay(),
                Task::PopClip(push) => self.end_clip(push),
                Task::BackgroundsOf(id) => self.backgrounds_inner(id),
            }
        }
    }

    /// Starts stacking context `id`; with `opacity: 0` it paints nothing, its positioned descendants included.
    fn context(&mut self, id: BoxId, chain: Chain) {
        let alpha = self.alpha(id);
        if alpha <= 0.0 {
            return;
        }
        let group = (alpha < 1.0).then(|| self.list.push_opacity(alpha));
        let transform = {
            let b = self.tree.get(id);
            has_matrix(b).then(|| {
                let r = b.geo.border_box();
                let m = transform_matrix(&b.style.reset.transform, b.style.reset.transform_origin, (r.x, r.y, r.width, r.height));
                self.list.push_group(m, effects_of(&b.style, r))
            })
        };
        let mut found = self.positioned(id, chain);
        let negative = sort_by_z(self.tree, &mut found);
        let mut waiting: Vec<Waiting> = found.drain(..negative).map(|(b, c)| Waiting::Box(b, c)).collect();
        waiting.push(Waiting::Content);
        waiting.extend(found.into_iter().map(|(b, c)| Waiting::Box(b, c)));
        waiting.reverse();
        // The box itself first; boxes below the content come right after it.
        let b = self.tree.get(id);
        self.block_box(id, b);
        self.contexts.push(Context { id, chain, waiting, group, transform, overlays: Vec::new() });
        self.work.push(Task::Deferred);
    }

    fn deferred(&mut self) {
        let Some(context) = self.contexts.last_mut() else { return };
        let (id, ctx_chain) = (context.id, context.chain);
        let Some(waiting) = context.waiting.pop() else {
            let Some(done) = self.contexts.pop() else { return };
            // What the context painted after an overlay of it goes over that overlay again.
            let until = self.list.items.len();
            for &k in &done.overlays {
                if let Some(ov) = self.list.overlays.get_mut(k) {
                    ov.until = until;
                }
            }
            // The context around it paints more after this one (a higher `z-index` elsewhere): that goes over
            // the overlay too, so the parent takes the overlay over and extends `until` when it ends.
            if let Some(parent) = self.contexts.last_mut() {
                parent.overlays.extend(done.overlays);
            }
            if let Some(push) = done.transform {
                self.list.pop_transform(push);
            }
            if let Some(push) = done.group {
                self.list.pop_opacity(push);
            }
            return;
        };
        self.work.push(Task::Deferred);
        let (next, chain) = match waiting {
            Waiting::Box(b, c) => (b, c),
            Waiting::Content => {
                self.work.extend([Task::Content(id, ctx_chain), Task::BackgroundsOf(id)]);
                return;
            }
        };
        if let Some(anchor) = self.tree.get(next).anchor {
            self.begin_overlay(anchor);
        }
        // A positioned box is cut by the boxes it is contained in, not by the ones it is painted in.
        let clips = if self.tree.get(next).anchor.is_some() { Vec::new() } else { containing_clips(self.tree, &self.parents, next) };
        for (rect, radii) in clips {
            let push = self.begin_clip(rect, radii);
            self.work.push(Task::PopClip(push));
        }
        if own_context(self.tree.get(next), self.alpha(next)) {
            self.work.push(Task::Context(next, chain));
            return;
        }
        // Positioned with `z-index: auto`: the positioned boxes in it are the context's, right after it.
        let found = self.positioned(next, chain);
        let tree = self.tree;
        if let Some(context) = self.contexts.last_mut() {
            // A positive `z-index` belongs to the stacking context around, not to the order of the box it is in:
            // such a box goes to its place among the boxes the context already waits to paint last.
            let mut near = Vec::new();
            for (b, c) in found {
                let z = z_of(tree.get(b));
                if z > 0 {
                    let at = context.waiting.iter().take_while(|w| matches!(w, Waiting::Box(x, _) if z_of(tree.get(*x)) > z)).count();
                    context.waiting.insert(at, Waiting::Box(b, c));
                } else {
                    near.push((b, c));
                }
            }
            context.waiting.extend(near.into_iter().rev().map(|(b, c)| Waiting::Box(b, c)));
        }
        self.work.extend([Task::Content(next, chain), Task::Backgrounds(next)]);
    }

    /// Starts a clip group in the list; the lowest visible bottom edge follows it.
    fn begin_clip(&mut self, rect: Rect, radii: Radii) -> usize {
        let cap = clamp_len(rect.y + rect.height);
        let cap = self.clip_bottoms.last().map_or(cap, |c| c.min(cap));
        self.clip_bottoms.push(cap);
        self.list.push_clip(rect, radii)
    }

    fn end_clip(&mut self, push: usize) {
        self.clip_bottoms.pop();
        self.list.pop_clip(push);
        // Most boxes with `overflow` other than `visible` hold their content: then the clip does nothing and costs
        // the rasterizer a layer. A clip over everything is skipped by it.
        if let Some(Item::PushClip { rect, radii, .. }) = self.list.items.get(push)
            && radii.0.iter().all(|r| r[0] <= 0.0 || r[1] <= 0.0)
            && let Some(inner) = self.content_extent(push)
            && inner.0 >= rect.x - 1.0
            && inner.1 >= rect.y - 1.0
            && inner.2 <= rect.x + rect.width + 1.0
            && inner.3 <= rect.y + rect.height + 1.0
        {
            let everywhere = Rect { x: -1e7, y: -1e7, width: 2e7, height: 2e7 };
            if let Some(Item::PushClip { rect, .. }) = self.list.items.get_mut(push) {
                *rect = everywhere;
            }
        }
    }

    /// The left, top, right and bottom edges of what the items inside the clip group at `push` paint, estimated
    /// without much margin (text: the glyph origins, a font size to the right, above and a little below the
    /// baseline). `None` if there is nothing.
    fn content_extent(&self, push: usize) -> Option<(f32, f32, f32, f32)> {
        let list = &self.list;
        let mut e: Option<(f32, f32, f32, f32)> = None;
        let mut add = |x0: f32, y0: f32, x1: f32, y1: f32| {
            e = Some(e.map_or((x0, y0, x1, y1), |e| (e.0.min(x0), e.1.min(y0), e.2.max(x1), e.3.max(y1))));
        };
        let mut skip_to = 0;
        for (k, item) in list.items.iter().enumerate().skip(push + 1) {
            if k < skip_to {
                continue;
            }
            match item {
                // A transformed group lies where its bounds say, not where its items are.
                Item::PushTransform { end, .. } => {
                    if let Some(r) = list.bounds.get(k) {
                        add(r.x, r.y, r.x + r.width, r.y + r.height);
                    }
                    skip_to = *end as usize + 1;
                }
                Item::Rect { rect, .. } | Item::Border { rect, .. } => add(rect.x, rect.y, rect.x + rect.width, rect.y + rect.height),
                Item::Image { clip, .. } | Item::Gradient { clip, .. } => add(clip.x, clip.y, clip.x + clip.width, clip.y + clip.height),
                Item::Decoration { x, width, baseline, ascent, font_size, thickness, offset, .. } => {
                    let pad = thickness.max(0.0) * 2.0 + offset.abs() + 2.0;
                    add(*x, baseline - ascent.max(*font_size) - pad, x + width, baseline + font_size * 0.2 + pad)
                }
                Item::Text { x, y, size, glyphs, .. } => {
                    let placed = list.glyphs.get(glyphs.start as usize..glyphs.end as usize).unwrap_or_default();
                    let (mut x0, mut x1) = (f32::MAX, f32::MIN);
                    for g in placed {
                        (x0, x1) = (x0.min(g.x), x1.max(g.x));
                    }
                    if x0 <= x1 {
                        add(x + x0, y - size, x + x1 + size, y + size * 0.4);
                    }
                }
                // A shadow is not content: it does not grow the extent of the group.
                Item::Shadow { .. } | Item::InsetShadow { .. } | Item::TextShadow { .. } | Item::Polygon { .. }
                | Item::PushOpacity { .. } | Item::PopOpacity | Item::PushClip { .. } | Item::PopClip | Item::PopTransform => {}
            }
        }
        e
    }

    /// `v` or the lowest bottom edge still visible inside the open clips, whichever is higher.
    fn capped(&self, v: f32) -> f32 {
        self.clip_bottoms.last().map_or(v, |c| v.min(*c))
    }

    /// Starts the clip of box `id` for what is painted next in it; its end follows the tasks pushed after this.
    fn clip_descendants(&mut self, id: BoxId) {
        if let Some((rect, radii)) = clip_of(self.tree, &self.parents, id) {
            let push = self.begin_clip(rect, radii);
            self.work.push(Task::PopClip(push));
        }
    }

    /// Paints the box that follows, with everything in it, into a list of its own: an [`Overlay`].
    fn begin_overlay(&mut self, anchor: nexus_layout::Anchor) {
        let mut inner = DisplayList::new();
        inner.canvas = self.list.canvas;
        let page = std::mem::replace(&mut self.list, inner);
        let at = page.items.len();
        self.outer.push((page, anchor, self.text_bottom, at));
        self.work.push(Task::EndOverlay);
    }

    fn end_overlay(&mut self) {
        let Some((page, anchor, text_bottom, at)) = self.outer.pop() else { return };
        let list = std::mem::replace(&mut self.list, page);
        self.text_bottom = text_bottom;
        self.list.overlays.push(Overlay { anchor, list, at, until: at });
        let k = self.list.overlays.len() - 1;
        if let Some(context) = self.contexts.last_mut() {
            context.overlays.push(k);
        }
    }

    /// The positioned descendants of `id` (with decorations `chain`) and those with `opacity` < 1, in tree order,
    /// with their decorations; not those inside such a box.
    fn positioned(&mut self, id: BoxId, chain: Chain) -> Vec<(BoxId, Chain)> {
        let mut found = Vec::new();
        let mut stack = Vec::new();
        children(self.tree, id, chain, &mut stack);
        while let Some((c, outer)) = stack.pop() {
            let chain = self.chain(outer, c);
            let b = self.tree.get(c);
            if screen_reader_only(b) {
                continue;
            }
            if deferred(b, self.alpha(c)) {
                found.push((c, chain));
            } else {
                children(self.tree, c, chain, &mut stack);
            }
        }
        found
    }

    fn backgrounds(&mut self, id: BoxId) {
        let b = self.tree.get(id);
        self.block_box(id, b);
        self.backgrounds_inner(id);
    }

    fn backgrounds_inner(&mut self, id: BoxId) {
        let b = self.tree.get(id);
        self.clip_descendants(id);
        if let Children::Blocks(list) = &b.children {
            let (tree, alpha) = (self.tree, &self.alpha);
            let late = |c: BoxId| deferred(tree.get(c), alpha.get(c.0 as usize).copied().unwrap_or(1.0));
            self.work.extend(list.iter().rev().filter(|&&c| !late(c)).map(|&c| Task::Backgrounds(c)));
        }
    }

    fn content(&mut self, id: BoxId, chain: Chain) {
        let tree = self.tree;
        let b = tree.get(id);
        self.clip_descendants(id);
        match &b.children {
            Children::Empty => {}
            Children::Blocks(list) => {
                for &c in list.iter().rev() {
                    let cb = tree.get(c);
                    if !deferred(cb, self.alpha(c)) {
                        let chain = self.chain(chain, c);
                        self.work.push(Task::Content(c, chain));
                    }
                }
            }
            Children::Inline(i) => {
                self.work.push(Task::Frags { owner: id, ifc: *i, next: 0, deco: chain });
                // Floats are painted over the backgrounds of the blocks and under the text of their container.
                for item in tree.inlines.get(*i as usize).map_or(&[][..], |c| &c.items[..]).iter().rev() {
                    if let ItemKind::Float(f) = item.kind
                        && !deferred(tree.get(f), self.alpha(f))
                    {
                        let chain = self.chain(chain, f);
                        self.work.extend([Task::Content(f, chain), Task::Backgrounds(f)]);
                    }
                }
            }
        }
        // An outside marker is painted with the box's inline content, before it, without decorations.
        if let Some(m) = b.marker
            && let Children::Inline(i) = tree.get(m).children
        {
            self.work.push(Task::Frags { owner: m, ifc: i, next: 0, deco: None });
        }
    }

    fn frags(&mut self, owner: BoxId, ifc: u32, next: u32, deco: Chain) {
        let tree = self.tree;
        let Some(content) = tree.inlines.get(ifc as usize) else { return };
        let origin = tree.get(owner).geo.content_box();
        if next == 0 {
            for l in &content.lines {
                self.text_bottom = self.text_bottom.max(self.capped(clamp_len(origin.y + l.y + l.height)));
            }
        }
        for (k, f) in content.frags.iter().enumerate().skip(next as usize) {
            match f.kind {
                FragKind::Box { ib, start, end } => {
                    let rect = Rect { x: origin.x + f.x, y: origin.y + f.y, width: f.width, height: f.height };
                    self.inline_box(ib, rect, start, end);
                }
                FragKind::Text { item, .. } => {
                    let ib = self.item_boxes.get(ifc as usize).and_then(|v| v.get(item as usize)).copied().flatten();
                    let inline = ib.and_then(|b| self.inline_decos.get(b as usize)).copied().flatten();
                    let alpha = ib.and_then(|b| self.inline_alpha.get(b as usize)).copied().unwrap_or(1.0);
                    let bottom = self.text.fragment(&mut self.list, content, origin, f, [deco, inline], alpha);
                    self.text_bottom = self.text_bottom.max(self.capped(bottom));
                }
                FragKind::Atomic(id) => {
                    let b = tree.get(id);
                    if deferred(b, self.alpha(id)) {
                        continue;
                    }
                    let next = u32::try_from(k + 1).unwrap_or(u32::MAX);
                    let chain = self.chain(deco, id);
                    let resume = Task::Frags { owner, ifc, next, deco };
                    self.work.extend([resume, Task::Content(id, chain), Task::Backgrounds(id)]);
                    return;
                }
            }
        }
    }

    /// See [`Builder::alpha`].
    fn alpha(&self, id: BoxId) -> f32 {
        self.alpha.get(id.0 as usize).copied().unwrap_or(1.0)
    }

    /// The decorations of box `id` in a box with decorations `outer`.
    fn chain(&mut self, outer: Chain, id: BoxId) -> Chain {
        let inline = self.block_inlines.get(id.0 as usize).copied().flatten();
        self.text.decos.of_box(outer, self.tree.get(id), self.tree, inline)
    }

    /// The background and border of block-level or atomic box `b`.
    fn block_box(&mut self, id: BoxId, b: &LayoutBox) {
        let style = &b.style;
        if style.inherited.visibility != Visibility::Visible {
            return;
        }
        let rect = b.geo.border_box();
        let radii = radii(style, rect.width, rect.height, [true; 4]);
        let masked = has_mask(style);
        for sh in style.reset.box_shadow.iter().rev().filter(|sh| !sh.inset) {
            self.list.push(Item::Shadow { rect, radii, dx: sh.x.0, dy: sh.y.0, blur: sh.blur.0, spread: sh.spread.0, color: sh.color });
        }
        // A field or button nobody styled is drawn with a thin, slightly round border, not with the inset one it has.
        let control = control_name(self.doc, b);
        let native = control.and_then(|name| self.native_control(b, name));
        let (radii, paper) = match native {
            Some(paper) => (Radii([[NATIVE_RADIUS; 2]; 4]), paper),
            None => (radii, style.reset.background_color),
        };
        if self.donor != Some(id) && !masked {
            self.list.push(Item::Rect { rect, color: paper, radii });
        }
        self.layers(style, rect, b.geo.border, radii, 1.0);
        if masked {
            self.mask_layers(style, rect, b.geo.border, radii, 1.0);
        }
        // `box-shadow: inset`: inside the padding box, over the background and under the border.
        if rect.width > 0.0 && rect.height > 0.0 && style.reset.box_shadow.iter().any(|sh| sh.inset) {
            let [t, r, bo, l] = b.geo.border.map(|w| clamp_len(w).max(0.0));
            let pad_rect = Rect {
                x: rect.x + l,
                y: rect.y + t,
                width: (rect.width - l - r).max(0.0),
                height: (rect.height - t - bo).max(0.0),
            };
            let pad_radii = inset(radii, b.geo.border);
            for sh in style.reset.box_shadow.iter().rev().filter(|sh| sh.inset) {
                let item = Item::InsetShadow {
                    rect: pad_rect,
                    radii: pad_radii,
                    dx: sh.x.0,
                    dy: sh.y.0,
                    blur: sh.blur.0,
                    spread: sh.spread.0,
                    color: sh.color,
                };
                self.list.push(item);
            }
        }
        if native.is_some() {
            self.list.push(Item::Border { rect, widths: [1.0; 4], styles: [BorderStyle::Solid; 4], colors: [CONTROL_BORDER; 4], radii });
        } else if b.geo.border.iter().any(|w| *w > 0.0) {
            let colors = std::array::from_fn(|s| style.border_color(s));
            self.list.push(Item::Border { rect, widths: b.geo.border, styles: style.reset.border_style, colors, radii });
        }
        // `outline`: a ring outside the border box, `outline-offset` away from it, over the box; it takes no space
        // and does not change the document size (a page cut short must still reach its box).
        let outline = outline_ring(style, rect, radii);
        if let Some(item) = outline {
            self.list.push(item);
        }
        // The browser's own look of a form control, unless the page turned it off.
        if let Some(name) = control {
            self.control(b, name, rect);
        }
        if let BoxKind::Replaced { natural_w, natural_h, image, .. } = &b.kind {
            let content = b.geo.content_box();
            let inner = inset(radii, std::array::from_fn(|s| b.geo.border[s] + b.geo.padding[s]));
            let media = match b.source {
                Source::Element(n) if matches!(doc_name(self.doc, n), Some("video" | "audio")) => Some(n),
                _ => None,
            };
            if let Some(key) = image {
                // A video is shown on black (the bars of `object-fit: contain`).
                if media.is_some() {
                    self.list.push(Item::Rect { rect: content, color: Rgba::BLACK, radii: inner });
                }
                // No natural size (an `<svg>` with a ratio only): the picture fills the box.
                let nat = if *natural_w > 0.0 && *natural_h > 0.0 { (*natural_w, *natural_h) } else { (content.width, content.height) };
                let (w, h) = object_size(style.reset.object_fit, nat, (content.width, content.height));
                let (x, y) = place(style.reset.object_position, (content.x, content.y, content.width, content.height), (w, h));
                let tile = Rect { x, y, width: w, height: h };
                let (key, clip) = (key.clone(), content);
                self.list.push(Item::Image { key, tile, repeat: [false; 2], clip, radii: inner, alpha: 1.0, mask: None });
            }
            if let Source::Element(n) = b.source
                && doc_name(self.doc, n) == Some("iframe")
                && let Some(picture) = self.images.frame(n)
            {
                let push = self.list.push_clip(content, inner);
                if b.style.inherited.color_scheme.is_dark() {
                    // A light page in a dark one does not show it through: its text is black. (A dark one has its own.)
                    self.list.push(Item::Rect { rect: content, color: CONTROL_WHITE, radii: Radii::default() });
                }
                self.list.append_moved(&picture, 0..picture.items.len(), content.x, content.y);
                self.list.pop_clip(push);
            }
            if let Some(n) = media.filter(|&n| self.doc.attr(n, "controls").is_some()) {
                crate::media::paint(&mut self.list, content, self.images.media(n).as_ref());
            }
        }
    }

    /// The background of form control `b` when the page left its border and background as they are.
    fn native_control(&self, b: &LayoutBox, name: &str) -> Option<Rgba> {
        let r = &b.style.reset;
        if !matches!(name, "input" | "button" | "select" | "textarea") {
            return None;
        }
        let dark = b.style.inherited.color_scheme.is_dark();
        let (field, edge) = control_colors(dark);
        let (face, button_edge) = if dark { (gray(0x6b), gray(255)) } else { (gray(239), Rgba::BLACK) };
        let (width, style, color) = match (name, r.border_style[0]) {
            ("input", BorderStyle::Inset) => (2.0, BorderStyle::Inset, edge),
            ("input" | "button", _) => (2.0, BorderStyle::Outset, button_edge),
            _ => (1.0, BorderStyle::Solid, edge),
        };
        let paper = if style == BorderStyle::Outset || (name == "select" && !dark) { face } else { field };
        let own = (0..4).all(|s| r.border_style[s] == style && b.geo.border[s] == width && b.style.border_color(s) == color)
            && r.background_color == paper
            && r.background_image.iter().all(Option::is_none)
            && r.background_gradient.iter().all(Option::is_none);
        own.then_some(if name == "select" { field } else { paper })
    }

    /// The browser's own look of a form control (`appearance: auto`): the box of a checkbox or radio, the arrow
    /// of a select, the bar of a progress or meter. Background, border and text are painted as usual.
    fn control(&mut self, b: &LayoutBox, name: &str, rect: Rect) {
        let Source::Element(node) = b.source else { return };
        let doc = self.doc;
        let accent = b.style.inherited.accent_color.unwrap_or(ACCENT);
        let disabled = doc.attr(node, "disabled").is_some();
        let fill = if disabled { CONTROL_DISABLED } else { accent };
        let number = |name: &str, default: f32| {
            doc.attr(node, name).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(default)
        };
        let (field, edge) = control_colors(b.style.inherited.color_scheme.is_dark());
        let ring = |list: &mut DisplayList, rect: Rect, radii: Radii| {
            list.push(Item::Rect { rect, color: field, radii });
            list.push(Item::Border {
                rect,
                widths: [1.0; 4],
                styles: [BorderStyle::Solid; 4],
                colors: [edge; 4],
                radii,
            });
        };
        match name {
            "input" => {
                let kind = doc.attr(node, "type").unwrap_or("text").to_ascii_lowercase();
                let checked = doc.attr(node, "checked").is_some();
                match kind.as_str() {
                    "checkbox" => {
                        let radii = Radii([[2.0, 2.0]; 4]);
                        if checked {
                            self.list.push(Item::Rect { rect, color: fill, radii });
                            self.list.push(Item::Polygon { points: check_mark(rect), color: CONTROL_WHITE });
                        } else {
                            ring(&mut self.list, rect, radii);
                        }
                    }
                    "radio" => {
                        let radii = Radii([[rect.height / 2.0, rect.height / 2.0]; 4]);
                        if checked {
                            self.list.push(Item::Rect { rect, color: fill, radii });
                            let dot = inset_rect(rect, rect.width.min(rect.height) * 0.3);
                            let dot_radii = Radii([[dot.height / 2.0, dot.height / 2.0]; 4]);
                            self.list.push(Item::Rect { rect: dot, color: CONTROL_WHITE, radii: dot_radii });
                        } else {
                            ring(&mut self.list, rect, radii);
                        }
                    }
                    // A thin track, filled up to the round thumb.
                    "range" => {
                        let (min, max) = (number("min", 0.0), number("max", 100.0));
                        let value = number("value", (min + max) / 2.0);
                        let at = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
                        let (track, thumb) = (6.0f32.min(rect.height), 16.0f32.min(rect.height));
                        let bar = Rect { y: rect.y + (rect.height - track) / 2.0, height: track, ..rect };
                        let round = |h: f32| Radii([[h / 2.0, h / 2.0]; 4]);
                        let x = (rect.width - thumb).max(0.0) * at;
                        self.list.push(Item::Rect { rect: bar, color: CONTROL_TRACK, radii: round(track) });
                        self.list.push(Item::Rect { rect: Rect { width: x + thumb / 2.0, ..bar }, color: fill, radii: round(track) });
                        let knob = Rect { x: rect.x + x, y: rect.y + (rect.height - thumb) / 2.0, width: thumb, height: thumb };
                        self.list.push(Item::Rect { rect: knob, color: fill, radii: round(thumb) });
                    }
                    "color" => {
                        let color = doc.attr(node, "value").and_then(hex_color).unwrap_or(Rgba::BLACK);
                        self.list.push(Item::Rect { rect: b.geo.content_box(), color, radii: Radii([[0.0; 2]; 4]) });
                    }
                    _ => {}
                }
            }
            // An open angle, two pixels thick.
            "select" => {
                let x = rect.x + rect.width - 16.0;
                let y = rect.y + (rect.height - 6.0) / 2.0;
                let points: Arc<[[f32; 2]]> =
                    [[x, y + 1.0], [x + 1.4, y - 0.4], [x + 5.0, y + 3.2], [x + 8.6, y - 0.4], [x + 10.0, y + 1.0], [x + 5.0, y + 6.0]].into();
                let color = if disabled { CONTROL_DISABLED } else { b.style.inherited.color };
                self.list.push(Item::Polygon { points, color });
            }
            "progress" => {
                let max = number("max", 1.0).max(0.0);
                let ratio = match doc.attr(node, "value") {
                    Some(_) => (number("value", 0.0) / max).clamp(0.0, 1.0),
                    // Without a value the bar is indeterminate: Chrome slides it; here it rests at a third.
                    None => 1.0 / 3.0,
                };
                let radii = Radii([[rect.height / 2.0, rect.height / 2.0]; 4]);
                self.list.push(Item::Rect { rect, color: CONTROL_TRACK, radii });
                self.list.push(Item::Rect { rect: Rect { width: rect.width * ratio, ..rect }, color: fill, radii });
            }
            "meter" => {
                let (min, max) = (number("min", 0.0), number("max", 1.0));
                let value = number("value", 0.0);
                let (low, high) = (number("low", min), number("high", max));
                let optimum = number("optimum", min);
                let good = if optimum < low {
                    value <= low
                } else if optimum > high {
                    value >= high
                } else {
                    value >= low && value <= high
                };
                let bad = if optimum < low {
                    value > high
                } else if optimum > high {
                    value < low
                } else {
                    value < low || value > high
                };
                let color = if good { METER_GOOD } else if bad { METER_BAD } else { METER_SUBOPTIMAL };
                let ratio = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
                let radii = Radii([[rect.height / 2.0, rect.height / 2.0]; 4]);
                self.list.push(Item::Rect { rect, color: CONTROL_TRACK, radii });
                self.list.push(Item::Rect { rect: Rect { width: rect.width * ratio, ..rect }, color, radii });
            }
            _ => {}
        }
    }

    /// The background image layers of a box with border box `rect`, border `widths` and `radii`: the last listed
    /// layer first. The origin is the padding box, the clip the border box; `alpha` is the opacity of inline boxes.
    fn layers(&mut self, style: &ComputedStyle, rect: Rect, widths: [f32; 4], radii: Radii, alpha: f32) {
        let reset = &style.reset;
        let [t, r, b, l] = widths.map(|w| clamp_len(w).max(0.0));
        let pad = (rect.x + l, rect.y + t, rect.width - l - r, rect.height - t - b);
        for (i, url) in reset.background_image.iter().enumerate().rev() {
            if let Some(Some(g)) = reset.background_gradient.get(i) {
                let size = bg_layer(&reset.background_size, i, BgSizeC::Explicit(None, None));
                let tile = tile_size(size, (pad.2, pad.3), (pad.2, pad.3));
                let pos = bg_layer(&reset.background_position, i, [LP::ZERO; 2]);
                let (x, y) = place(pos, pad, tile);
                let repeat = bg_layer(&reset.background_repeat, i, [true; 2]);
                let tile = Rect { x, y, width: tile.0, height: tile.1 };
                self.list.push(Item::Gradient { gradient: g.clone(), tile, repeat, clip: rect, radii, alpha });
                continue;
            }
            let Some((key, w, h)) = url.as_deref().and_then(|u| self.images.background(u)) else { continue };
            let size = bg_layer(&reset.background_size, i, BgSizeC::Explicit(None, None));
            let tile = tile_size(size, (w as f32, h as f32), (pad.2, pad.3));
            let pos = bg_layer(&reset.background_position, i, [LP::ZERO; 2]);
            let (x, y) = place(pos, pad, tile);
            let repeat = bg_layer(&reset.background_repeat, i, [true; 2]);
            let tile = Rect { x, y, width: tile.0, height: tile.1 };
            self.list.push(Item::Image { key, tile, repeat, clip: rect, radii, alpha, mask: None });
        }
    }

    /// The `mask-image` layers of a box: the background color painted through each loaded mask (nothing for a mask
    /// that is not loaded yet, so no solid square shows meanwhile).
    fn mask_layers(&mut self, style: &ComputedStyle, rect: Rect, widths: [f32; 4], radii: Radii, alpha: f32) {
        let reset = &style.reset;
        let color = fade(reset.background_color, alpha);
        if color.a == 0 {
            return;
        }
        let [t, r, b, l] = widths.map(|w| clamp_len(w).max(0.0));
        let pad = (rect.x + l, rect.y + t, rect.width - l - r, rect.height - t - b);
        for (i, url) in reset.mask_image.iter().enumerate().rev() {
            let Some((key, w, h)) = url.as_deref().and_then(|u| self.images.background(u)) else { continue };
            let size = bg_layer(&reset.mask_size, i, BgSizeC::Explicit(None, None));
            let tile = tile_size(size, (w as f32, h as f32), (pad.2, pad.3));
            let pos = bg_layer(&reset.mask_position, i, [LP::ZERO; 2]);
            let (x, y) = place(pos, pad, tile);
            let repeat = bg_layer(&reset.mask_repeat, i, [true; 2]);
            let tile = Rect { x, y, width: tile.0, height: tile.1 };
            self.list.push(Item::Image { key, tile, repeat, clip: rect, radii, alpha: 1.0, mask: Some(color) });
        }
    }

    /// The background and border of the part `rect` of inline box `ib` on a line, with radii like a box: the left
    /// border and corners only if it starts there, the right ones only if it ends there (Chrome's
    /// `box-decoration-break: slice`).
    fn inline_box(&mut self, ib: u32, rect: Rect, start: bool, end: bool) {
        let Some(b) = self.tree.inline_boxes.get(ib as usize) else { return };
        let style = &b.style;
        if style.inherited.visibility != Visibility::Visible {
            return;
        }
        let alpha = self.inline_alpha.get(ib as usize).copied().unwrap_or(1.0);
        let mut widths = style.reset.border_width.map(|w| clamp_len(w.0).max(0.0));
        if !start {
            widths[3] = 0.0;
        }
        if !end {
            widths[1] = 0.0;
        }
        let radii = radii(style, rect.width, rect.height, [start, end, end, start]);
        let masked = has_mask(style);
        if !masked {
            self.list.push(Item::Rect { rect, color: fade(style.reset.background_color, alpha), radii });
        }
        self.layers(style, rect, widths, radii, alpha);
        if masked {
            self.mask_layers(style, rect, widths, radii, alpha);
        }
        let colors = std::array::from_fn(|s| fade(style.border_color(s), alpha));
        self.list.push(Item::Border { rect, widths, styles: style.reset.border_style, colors, radii });
    }
}

/// The `outline` of a box with border box `rect` and radii `radii` as a border item around it: the ring from
/// `outline-offset` to `outline-offset + outline-width` outside `rect`. `None` without a visible outline.
fn outline_ring(style: &ComputedStyle, rect: Rect, radii: Radii) -> Option<Item> {
    let reset = &style.reset;
    let width = clamp_len(reset.outline_width.0).max(0.0);
    if width <= 0.0 || matches!(reset.outline_style, BorderStyle::None | BorderStyle::Hidden) {
        return None;
    }
    let color = style.outline_color();
    if color.a == 0 {
        return None;
    }
    let off = clamp_len(reset.outline_offset.0);
    let d = off + width;
    let outer = Rect { x: rect.x - d, y: rect.y - d, width: rect.width + 2.0 * d, height: rect.height + 2.0 * d };
    if outer.width <= 0.0 || outer.height <= 0.0 {
        return None;
    }
    // A rounded border box gives a rounded ring offset by the same amount.
    let grow = |[rx, ry]: [f32; 2]| if rx > 0.0 && ry > 0.0 { [rx + d, ry + d] } else { [0.0; 2] };
    let radii = Radii(radii.0.map(grow));
    Some(Item::Border { rect: outer, widths: [width; 4], styles: [reset.outline_style; 4], colors: [color; 4], radii })
}

/// The name of the element of `b` if it is a form control that keeps the browser's own look.
fn control_name<'d>(doc: &'d Document, b: &LayoutBox) -> Option<&'d str> {
    let Source::Element(node) = b.source else { return None };
    if b.style.reset.appearance == Appearance::None {
        return None;
    }
    let name = doc.local_name(node)?;
    matches!(name, "input" | "button" | "select" | "textarea" | "progress" | "meter").then_some(name)
}

/// The box has a `mask-image` (any layer other than `none`).
fn has_mask(style: &ComputedStyle) -> bool {
    style.reset.mask_image.iter().any(Option::is_some)
}

/// Painted at the end of its stacking context, whole: positioned or with `alpha` (see [`Builder::alpha`]) < 1.
pub(crate) fn deferred(b: &LayoutBox, alpha: f32) -> bool {
    b.level == Level::OutOfFlow || positioned(b) || alpha < 1.0 || has_matrix(b)
}

/// Painted like a positioned box: `position` is not `static`, or it is an item of a flex or grid container with a
/// `z-index` (which applies to items even without `position`, CSS Flexbox §4.3).
pub(crate) fn positioned(b: &LayoutBox) -> bool {
    b.style.reset.position != Position::Static || (b.item && b.style.reset.z_index != ZIndex::Auto)
}

/// A box with a `transform` that is more than translations, a `filter`, `backdrop-filter`, `mix-blend-mode` or
/// `clip-path`: it is painted as a group (put on the page through a matrix, with effects) and is a stacking context.
pub(crate) fn has_matrix(b: &LayoutBox) -> bool {
    let r = &b.style.reset;
    !r.transform.is_empty()
        || !r.filter.is_empty()
        || !r.backdrop_filter.is_empty()
        || r.mix_blend_mode != BlendMode::Normal
        || r.clip_shape().is_some()
}

/// The effects of a box with border box `r`, if it has any.
fn effects_of(style: &ComputedStyle, r: Rect) -> Option<crate::Effects> {
    let reset = &style.reset;
    if reset.filter.is_empty() && reset.backdrop_filter.is_empty() && reset.mix_blend_mode == BlendMode::Normal && reset.clip_shape().is_none() {
        return None;
    }
    let current = style.inherited.color;
    let resolve = |list: &[FilterOpC]| -> Vec<FilterOpC> {
        list.iter()
            .map(|f| match *f {
                FilterOpC::DropShadow { dx, dy, blur, color } => {
                    FilterOpC::DropShadow { dx, dy, blur, color: Color::Rgba(color.resolve(current)) }
                }
                other => other,
            })
            .collect()
    };
    let mut fx = crate::Effects::new(r);
    fx.filter = resolve(&reset.filter);
    fx.backdrop = resolve(&reset.backdrop_filter);
    fx.blend = reset.mix_blend_mode;
    fx.clip = reset.clip_shape().map(|c| clip_in(c, r));
    Some(fx)
}

/// A `clip-path` shape in document px for the border box `r`.
fn clip_in(shape: &ClipShapeC, r: Rect) -> crate::Clip {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let px = |v: &LP, basis: f32| v.px.0 + v.pct.0 * basis / 100.0;
    match shape {
        ClipShapeC::Inset { sides, radius } => {
            let (t, rt, b, l) = (px(&sides[0], h), px(&sides[1], w), px(&sides[2], h), px(&sides[3], w));
            crate::Clip::Inset {
                rect: Rect { x: x + l, y: y + t, width: (w - l - rt).max(0.0), height: (h - t - b).max(0.0) },
                radius: px(radius, w.min(h)).max(0.0),
            }
        }
        ClipShapeC::Circle { r: radius, at } => {
            let (cx, cy) = (x + px(&at[0], w), y + px(&at[1], h));
            let rr = match radius {
                Some(v) => px(v, ((w * w + h * h) / 2.0).sqrt()),
                None => (cx - x).min(x + w - cx).min(cy - y).min(y + h - cy),
            }
            .max(0.0);
            crate::Clip::Ellipse { cx, cy, rx: rr, ry: rr }
        }
        ClipShapeC::Ellipse { r: radii, at } => {
            let (cx, cy) = (x + px(&at[0], w), y + px(&at[1], h));
            let (rx, ry) = match radii {
                Some(v) => (px(&v[0], w), px(&v[1], h)),
                None => ((cx - x).min(x + w - cx), (cy - y).min(y + h - cy)),
            };
            crate::Clip::Ellipse { cx, cy, rx: rx.max(0.0), ry: ry.max(0.0) }
        }
        ClipShapeC::Polygon(p) => crate::Clip::Polygon(p.iter().map(|q| (x + px(&q[0], w), y + px(&q[1], h))).collect()),
    }
}

/// A box for screen readers only, neither painted nor hit, with its subtree: `absolute` or `fixed`, clipping
/// (`overflow` other than `visible` on either axis) and at most 1 × 1 px in size, or cut to nothing by `clip`.
pub(crate) fn screen_reader_only(b: &LayoutBox) -> bool {
    let reset = &b.style.reset;
    if !matches!(reset.position, Position::Absolute | Position::Fixed) {
        return false;
    }
    let rect = b.geo.border_box();
    let small = (reset.overflow_x != Overflow::Visible || reset.overflow_y != Overflow::Visible) && rect.width <= 1.0 && rect.height <= 1.0;
    small || reset.clip.as_deref().is_some_and(|c| matches!(clip_in(c, rect), crate::Clip::Inset { rect, .. } if rect.width <= 0.0 || rect.height <= 0.0))
}

/// A deferred box (see [`deferred`]) that is a stacking context of its own: `alpha` < 1 or positioned with a
/// `z-index` other than `auto`. Positioned boxes inside it are painted in it, not in the context around it.
pub(crate) fn own_context(b: &LayoutBox, alpha: f32) -> bool {
    let style = &b.style;
    alpha < 1.0 || has_matrix(b) || (positioned(b) && style.reset.z_index != ZIndex::Auto)
}

/// Pushes the child boxes of `id` onto `stack` with `chain` (the decorations of `id`, or what else goes with
/// them), the first one last: block children, then atomic inlines, floats and out-of-flow boxes of its inline
/// content.
pub(crate) fn children<T: Copy>(tree: &BoxTree, id: BoxId, chain: T, stack: &mut Vec<(BoxId, T)>) {
    let first = stack.len();
    match &tree.get(id).children {
        Children::Empty => {}
        Children::Blocks(list) => stack.extend(list.iter().map(|&c| (c, chain))),
        Children::Inline(i) => {
            let Some(ifc) = tree.inlines.get(*i as usize) else { return };
            stack.extend(ifc.items.iter().filter_map(|item| match item.kind {
                ItemKind::Atomic(c) | ItemKind::Float(c) | ItemKind::OutOfFlow(c) => Some((c, chain)),
                _ => None,
            }));
        }
    }
    stack[first..].reverse();
}

/// `opacity` in 0 ..= 1; NaN counts as 1.
fn opacity(style: &ComputedStyle) -> f32 {
    let a = style.reset.opacity.0;
    if a.is_nan() { 1.0 } else { a.clamp(0.0, 1.0) }
}

/// See [`Builder::inline_alpha`].
pub(crate) fn inline_alpha(tree: &BoxTree) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::with_capacity(tree.inline_boxes.len());
    for b in &tree.inline_boxes {
        // Inline boxes are made in tree order: a parent comes before its children.
        let outer = b.parent.and_then(|p| out.get(p as usize)).copied().unwrap_or(1.0);
        out.push(opacity(&b.style) * outer);
    }
    out
}

/// See [`Builder::alpha`].
pub(crate) fn box_alpha(tree: &BoxTree, inline_alpha: &[f32], block_inlines: &[Option<u32>]) -> Vec<f32> {
    let around = |i: usize| block_inlines.get(i).copied().flatten().and_then(|ib| inline_alpha.get(ib as usize));
    tree.boxes.iter().enumerate().map(|(i, b)| opacity(&b.style) * around(i).copied().unwrap_or(1.0)).collect()
}

/// `c` with its alpha times `alpha`.
pub(crate) fn fade(c: Rgba, alpha: f32) -> Rgba {
    if alpha >= 1.0 { c } else { Rgba { a: (c.a as f32 * alpha).round() as u8, ..c } }
}

/// The used corner radii of a `w` × `h` border box with `style` (percentages of the width for rx, of the height
/// for ry), round only at the corners in `keep` (top left, top right, bottom right, bottom left). A corner with an
/// axis ≤ 0 is square; then all radii shrink by the same factor until adjacent radii fit their side (CSS
/// Backgrounds 3 §5.5).
pub(crate) fn radii(style: &ComputedStyle, w: f32, h: f32, keep: [bool; 4]) -> Radii {
    // Most boxes have none.
    if style.reset.border_radius.iter().flatten().all(|r| r.px.0 == 0.0 && r.pct.0 == 0.0) {
        return Radii::default();
    }
    let (w, h) = (w.max(0.0) as f64, h.max(0.0) as f64);
    let mut c = [[0.0f64; 2]; 4];
    for (i, [rx, ry]) in style.reset.border_radius.iter().enumerate() {
        let (rx, ry) = (rx.px.0 as f64 + rx.pct.0 as f64 * w / 100.0, ry.px.0 as f64 + ry.pct.0 as f64 * h / 100.0);
        if keep[i] && rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite() {
            c[i] = [rx, ry];
        }
    }
    let mut f: f64 = 1.0;
    for (sum, len) in [(c[0][0] + c[1][0], w), (c[3][0] + c[2][0], w), (c[0][1] + c[3][1], h), (c[1][1] + c[2][1], h)] {
        if sum > len {
            f = f.min(len / sum);
        }
    }
    Radii(c.map(|r| r.map(|v| clamp_len((v * f) as f32).max(0.0))))
}

const fn gray(v: u8) -> Rgba {
    Rgba { r: v, g: v, b: v, a: 255 }
}

/// The inside and the border of a field, a checkbox or a radio button, as the default style sheet has them.
const fn control_colors(dark: bool) -> (Rgba, Rgba) {
    if dark { (gray(0x3b), gray(0x85)) } else { (CONTROL_WHITE, CONTROL_BORDER) }
}

/// Sets the canvas color: the root element's background, else the one of `body`, else the dark one of a page in the
/// dark scheme. Returns the box that gave it.
fn canvas(doc: &Document, tree: &BoxTree, root: BoxId, list: &mut DisplayList) -> Option<BoxId> {
    let r = tree.get(root);
    if r.style.inherited.color_scheme.is_dark() {
        list.canvas = nexus_css::DARK_CANVAS;
    }
    let mut id = root;
    if r.style.reset.background_color.a == 0 {
        let Source::Element(html) = r.source else { return None };
        if doc.local_name(html) != Some("html") {
            return None;
        }
        let body = doc.element_children(html).find(|&c| doc.local_name(c) == Some("body"))?;
        id = tree.box_of(body)?;
    }
    let bg = tree.get(id).style.reset.background_color;
    if bg.a == 0 {
        return None;
    }
    list.canvas = bg;
    Some(id)
}

/// The document size: as wide as the root's margin box (which is as wide as the viewport), down to the lowest of
/// the root's margin box, the rects and borders of `list` and `text_bottom` (line boxes, text fragments and
/// underlines). Not down to the bounds of text items: they reach about a font size below the glyphs.
fn extent(tree: &BoxTree, root: BoxId, list: &DisplayList, text_bottom: f32) -> Rect {
    let g = tree.get(root).geo;
    let bb = g.border_box();
    let width = clamp_len(g.margin[3] + bb.width + g.margin[1]).max(0.0);
    let mut bottom = clamp_len(bb.y + bb.height + g.margin[2]).max(clamp_len(text_bottom));
    // What is cut off by a clip does not count.
    let mut caps: Vec<f32> = Vec::new();
    for item in &list.items {
        match item {
            Item::PushClip { rect, .. } => {
                let cap = clamp_len(rect.y + rect.height);
                caps.push(caps.last().map_or(cap, |c| c.min(cap)));
            }
            Item::PopClip => {
                caps.pop();
            }
            Item::Rect { rect, .. } | Item::Border { rect, .. } => {
                let b = clamp_len(rect.y + rect.height);
                bottom = bottom.max(caps.last().map_or(b, |c| b.min(*c)));
            }
            _ => {}
        }
    }
    Rect { x: 0.0, y: 0.0, width, height: bottom.max(0.0) }
}

/// `#rrggbb`, the value of a color field.
fn hex_color(v: &str) -> Option<Rgba> {
    let v = u32::from_str_radix(v.trim().strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(Rgba { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 })
}

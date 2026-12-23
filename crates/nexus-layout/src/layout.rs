//! Layout entry point: lays the tree out on a thread with a large stack (layout recurses
//! over boxes), then turns positions relative to the parent's content box into absolute
//! ones and applies relative positioning.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use nexus_css::{Position, SizeC, LP};

use crate::block::size;
use crate::float::Exclusions;
use crate::layer::Anchor;
use crate::text::clamp_len;
use crate::tree::{BoxId, BoxTree, Children, FragKind, ItemKind, LayoutBox, Level, Rect};

/// Stack of the layout thread. Boxes nest at most 512 deep.
const LAYOUT_STACK: usize = 64 << 20;

static SURVIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on a mistake in the layout of a page leaves its boxes as far as they got instead of ending the program
/// (the message still goes to stderr). For the window; tests want to hear of it.
pub fn survive_panics() {
    SURVIVE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Lays out `tree` for a viewport of the given size. Afterwards every box's geometry is in
/// absolute coordinates.
pub fn layout(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32) {
    layout_with(tree, viewport_w, viewport_h, reuse_enabled());
}

/// [`layout`], with `reuse` saying whether a box asked twice for the same input keeps its geometry.
pub fn layout_with(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32, reuse: bool) {
    let vw = clamp_len(viewport_w).max(0.0);
    let vh = clamp_len(viewport_h).max(0.0);
    let cell = Mutex::new(tree);
    let run = |cell: &Mutex<&mut BoxTree>| {
        let mut tree = cell.lock().unwrap_or_else(PoisonError::into_inner);
        Layouter { tree: &mut tree, vw, vh, memo: HashMap::new(), cbs: Vec::new(), late: Vec::new(), bfcs: Vec::new(), at: (0.0, 0.0), origin: (0.0, 0.0), forced_width: None, forced_height: None, center_in: false, center_parent: false, parent: Vec::new(), reusable: Vec::new(), done: HashMap::new(), reuse }
            .run();
    };
    std::thread::scope(|s| {
        let spawned = std::thread::Builder::new()
            .name("nexus-layout".into())
            .stack_size(LAYOUT_STACK)
            .spawn_scoped(s, || run(&cell));
        match spawned {
            Ok(thread) if SURVIVE.load(std::sync::atomic::Ordering::Relaxed) => drop(thread.join()),
            Ok(_) => {}
            Err(_) => run(&cell),
        }
    });
}

/// Layout state; the parts of layout live in `block.rs`, `inline.rs` and `atomic.rs`.
pub(crate) struct Layouter<'t> {
    pub(crate) tree: &'t mut BoxTree,
    pub(crate) vw: f32,
    pub(crate) vh: f32,
    /// Min- and max-content widths of content boxes, filled during this run.
    pub(crate) memo: HashMap<BoxId, (f32, f32)>,
    /// Padding box width, definite height and whether the box is transformed, of the positioned or transformed
    /// boxes being laid out, innermost last. Transformed boxes are containing blocks for `fixed` too.
    pub(crate) cbs: Vec<(f32, Option<f32>, bool)>,
    /// Beside `cbs`: the `absolute` boxes laid out while their containing block's height was not definite yet but
    /// which need it (`top` and `bottom` with an `auto` height), with the room they were given. They are laid out
    /// again once that height is known.
    pub(crate) late: Vec<Vec<(BoxId, f32)>>,
    /// The floats of the block formatting contexts being laid out, innermost last.
    pub(crate) bfcs: Vec<Exclusions>,
    /// Origin of the content box of the box whose children are being laid out, in the coordinates of the innermost
    /// formatting context.
    pub(crate) at: (f32, f32),
    /// Where the parent expects the border box of the box about to be laid out to start (same coordinates); only
    /// read for boxes in normal flow.
    pub(crate) origin: (f32, f32),
    /// The border box width the next box laid out gets whatever its `width` says (table cells).
    pub(crate) forced_width: Option<f32>,
    /// The border box height the next box laid out gets (a stretched flex item): percentage heights inside resolve.
    pub(crate) forced_height: Option<f32>,
    /// Whether the box being laid out has `text-align: -webkit-center`, and whether its parent had it.
    pub(crate) center_in: bool,
    pub(crate) center_parent: bool,
    /// The box each box is a child of (`u32::MAX` for none), and whether a box may be laid out only once for the
    /// same input (see [`Layouter::layout_box`]).
    pub(crate) parent: Vec<u32>,
    pub(crate) reusable: Vec<bool>,
    /// The last layout of a box that is still in place: its input and result.
    pub(crate) done: HashMap<u32, (BoxKey, crate::block::Flow)>,
    pub(crate) reuse: bool,
}

/// What a layout of a box was asked for: the same input gives the same geometry.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct BoxKey {
    pub(crate) cb_w: u32,
    pub(crate) cb_h: Option<u32>,
    pub(crate) fit: (u8, u32),
    pub(crate) forced: (Option<u32>, Option<u32>),
    pub(crate) center: bool,
    pub(crate) origin: (u32, u32),
    pub(crate) at: (u32, u32),
}

/// `NEXUS_LAYOUT_REUSE=0` lays out every box each time it is asked (to compare against).
pub fn reuse_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NEXUS_LAYOUT_REUSE").map_or(true, |v| v != "0"))
}

impl Layouter<'_> {
    /// The children of box `id`: its blocks, its marker and the boxes inside its inline content.
    fn kids(&self, id: BoxId) -> Vec<BoxId> {
        let b = self.tree.get(id);
        let mut out: Vec<BoxId> = b.marker.into_iter().collect();
        match &b.children {
            Children::Empty => {}
            Children::Blocks(list) => out.extend(list.iter().copied()),
            Children::Inline(i) => out.extend(self.tree.inlines[*i as usize].items.iter().filter_map(|item| match item.kind {
                ItemKind::Atomic(k) | ItemKind::Float(k) | ItemKind::OutOfFlow(k) => Some(k),
                _ => None,
            })),
        }
        out
    }

    /// Finds the parents, and the boxes whose layout depends on nothing but their input: those that start a
    /// formatting context of their own (floats outside cannot reach them, nor theirs get out) and have no
    /// out-of-flow box below (those are placed against boxes further up).
    fn prepare(&mut self, root: BoxId) {
        let n = self.tree.boxes.len();
        self.parent = vec![u32::MAX; n];
        self.reusable = vec![false; n];
        let mut order = vec![root];
        let mut i = 0;
        while i < order.len() {
            let id = order[i];
            i += 1;
            for k in self.kids(id) {
                if self.parent[k.0 as usize] == u32::MAX && k != root {
                    self.parent[k.0 as usize] = id.0;
                    order.push(k);
                }
            }
        }
        // Children come after their parents in `order`: walk it backwards.
        let mut out_of_flow_below = vec![false; n];
        for &id in order.iter().rev() {
            let p = self.parent[id.0 as usize];
            if p != u32::MAX && (out_of_flow_below[id.0 as usize] || self.tree.get(id).level == Level::OutOfFlow) {
                out_of_flow_below[p as usize] = true;
            }
            self.reusable[id.0 as usize] = !out_of_flow_below[id.0 as usize] && self.is_bfc_root(id);
        }
    }

    fn run(&mut self) {
        let Some(root) = self.tree.root else { return };
        if self.reuse {
            self.prepare(root);
        }
        self.layout_block(root, self.vw, Some(self.vh));
        let g = &mut self.tree.get_mut(root).geo;
        g.x = g.margin[3];
        g.y = g.margin[0];
        self.absolutize(root);
        self.set_anchors(root);
    }

    /// Adds each parent's content box origin and relative offsets, parents first, and places out-of-flow
    /// boxes against their containing block `cb` (absolute padding box; `fixed_cb` for `fixed` boxes: the viewport
    /// or a transformed ancestor's padding box), which the stack carries along.
    fn absolutize(&mut self, root: BoxId) {
        let initial = Rect { x: 0.0, y: 0.0, width: self.vw, height: self.vh };
        let mut stack = vec![(root, 0.0f32, 0.0f32, self.vw, Some(self.vh), initial, initial)];
        let any_relative_inline = self.tree.inline_boxes.iter().any(|b| b.style.reset.position == Position::Relative);
        while let Some((id, ox, oy, cb_w, cb_h, cb, fixed_cb)) = stack.pop() {
            let b = self.tree.get_mut(id);
            let (dx, dy) = relative_offset(b, cb_w, cb_h);
            b.geo.x = clamp_len(b.geo.x + ox + dx);
            b.geo.y = clamp_len(b.geo.y + oy + dy);
            let out_of_flow = b.level == Level::OutOfFlow;
            let fixed = b.style.reset.position == Position::Fixed;
            let mut definite = size(b.style.reset.height, cb_h).is_some();
            if out_of_flow {
                let r = &b.style.reset;
                definite |= r.height != SizeC::Auto || (r.inset[0] != SizeC::Auto && r.inset[2] != SizeC::Auto);
                self.place_out_of_flow(id, if fixed { fixed_cb } else { cb });
            }
            let b = self.tree.get_mut(id);
            if matches!(b.level, Level::Block | Level::Atomic | Level::Float | Level::OutOfFlow) {
                // `transform: translate(…)`: moves the box and its subtree, not its siblings.
                let [tx, ty] = b.style.reset.translate;
                if tx != LP::ZERO || ty != LP::ZERO {
                    let bx = b.geo.border_box();
                    b.geo.x = clamp_len(b.geo.x + clamp_len(tx.resolve(bx.width)));
                    b.geo.y = clamp_len(b.geo.y + clamp_len(ty.resolve(bx.height)));
                }
            }
            let b = self.tree.get(id);
            let content = b.geo.content_box();
            let definite = definite.then_some(content.height);
            // `position: relative` on inline boxes moves their fragments (and the atomic inlines in them).
            let mut shifted = HashMap::new();
            if any_relative_inline && let Children::Inline(i) = &b.children {
                shifted = self.shift_inline(*i, content.width, definite);
            }
            let b = self.tree.get(id);
            let transformed = b.style.reset.transformed;
            let (cb, fixed_cb) = if b.style.reset.position == Position::Static && !transformed {
                (cb, fixed_cb)
            } else {
                let [bt, br, bb, bl] = b.geo.border;
                let bx = b.geo.border_box();
                let padding_box = Rect {
                    x: bx.x + bl,
                    y: bx.y + bt,
                    width: clamp_len(bx.width - bl - br),
                    height: clamp_len(bx.height - bt - bb),
                };
                (padding_box, if transformed { padding_box } else { fixed_cb })
            };
            let child = |k: BoxId| (k, content.x, content.y, content.width, definite, cb, fixed_cb);
            match &b.children {
                Children::Empty => {}
                Children::Blocks(list) => stack.extend(list.iter().map(|&k| child(k))),
                Children::Inline(i) => {
                    stack.extend(self.tree.inlines[*i as usize].items.iter().filter_map(|item| match item.kind {
                        ItemKind::Atomic(k) => {
                            let (sx, sy) = shifted.get(&k).copied().unwrap_or((0.0, 0.0));
                            Some((k, content.x + sx, content.y + sy, content.width, definite, cb, fixed_cb))
                        }
                        ItemKind::Float(k) | ItemKind::OutOfFlow(k) => Some(child(k)),
                        _ => None,
                    }))
                }
            }
            if let Some(m) = b.marker {
                stack.push(child(m));
            }
        }
    }
}

impl Layouter<'_> {
    /// Gives the `fixed` boxes and the `sticky` boxes with `top` or `bottom` their [`Anchor`], once the page is laid
    /// out (absolute coordinates). Boxes inside an anchored box belong to it; a `fixed` box inside a transformed box
    /// is positioned against that one and scrolls with the page.
    fn set_anchors(&mut self, root: BoxId) {
        let vh = self.vh;
        // (box, its parent, inside an anchored box, inside a transformed box)
        let mut stack = vec![(root, None::<BoxId>, false, false)];
        while let Some((id, parent, anchored, transformed)) = stack.pop() {
            let b = self.tree.get(id);
            let r = &b.style.reset;
            let mut anchor = None;
            if !anchored && matches!(b.level, Level::Block | Level::Atomic | Level::Float | Level::OutOfFlow) {
                anchor = match r.position {
                    Position::Fixed if !transformed => Some(Anchor::Fixed),
                    Position::Sticky => {
                        let top = size(r.inset[0], Some(vh)).map(clamp_len);
                        let bottom = size(r.inset[2], Some(vh)).map(clamp_len);
                        parent.filter(|_| top.is_some() || bottom.is_some()).map(|p| Anchor::Sticky {
                            top,
                            bottom,
                            flow: b.geo.border_box(),
                            limit: self.tree.get(p).geo.content_box(),
                        })
                    }
                    _ => None,
                };
            }
            let (anchored, transformed) = (anchored || anchor.is_some(), transformed || r.transformed);
            let kids: Vec<BoxId> = match &b.children {
                Children::Empty => Vec::new(),
                Children::Blocks(list) => list.clone(),
                Children::Inline(i) => self.tree.inlines[*i as usize]
                    .items
                    .iter()
                    .filter_map(|item| match item.kind {
                        ItemKind::Atomic(k) | ItemKind::Float(k) | ItemKind::OutOfFlow(k) => Some(k),
                        _ => None,
                    })
                    .collect(),
            };
            let marker = b.marker;
            self.tree.get_mut(id).anchor = anchor;
            stack.extend(kids.into_iter().chain(marker).map(|k| (k, Some(id), anchored, transformed)));
        }
    }

    /// Moves the fragments of the relatively positioned inline boxes of inline content `i` (and of the inline boxes
    /// in them) by their offsets; `cb_w` and `cb_h` are the width and the definite height of the container's
    /// content box. Returns the offsets of the atomic inlines in them.
    fn shift_inline(&mut self, i: u32, cb_w: f32, cb_h: Option<f32>) -> HashMap<BoxId, (f32, f32)> {
        let boxes = &self.tree.inline_boxes;
        let content = &self.tree.inlines[i as usize];
        // Per item: the innermost inline box it is in.
        let mut current = content.carried;
        let item_box: Vec<Option<u32>> = content
            .items
            .iter()
            .map(|item| {
                match item.kind {
                    ItemKind::Open(b) => current = Some(b),
                    ItemKind::Close(b) => current = boxes.get(b as usize).and_then(|b| b.parent),
                    _ => {}
                }
                current
            })
            .collect();
        // Offset of an inline box: its own and those of the boxes around it.
        let mut memo: HashMap<u32, (f32, f32)> = HashMap::new();
        let mut offset = |ib: Option<u32>| -> (f32, f32) {
            let (mut dx, mut dy) = (0.0f32, 0.0f32);
            let mut at = ib;
            for _ in 0..boxes.len() {
                let Some(b) = at else { break };
                let Some(bx) = boxes.get(b as usize) else { break };
                let (x, y) = *memo.entry(b).or_insert_with(|| {
                    let r = &bx.style.reset;
                    if r.position != Position::Relative {
                        return (0.0, 0.0);
                    }
                    let [top, right, bottom, left] = r.inset;
                    let x = size(left, Some(cb_w)).or_else(|| size(right, Some(cb_w)).map(|v| -v)).unwrap_or(0.0);
                    let y = size(top, cb_h).or_else(|| size(bottom, cb_h).map(|v| -v)).unwrap_or(0.0);
                    (clamp_len(x), clamp_len(y))
                });
                dx += x;
                dy += y;
                at = bx.parent;
            }
            (clamp_len(dx), clamp_len(dy))
        };
        let mut atomics = HashMap::new();
        for (item, &b) in content.items.iter().zip(&item_box) {
            if let ItemKind::Atomic(id) = item.kind {
                let o = offset(b);
                if o != (0.0, 0.0) {
                    atomics.insert(id, o);
                }
            }
        }
        let moves: Vec<(f32, f32)> = content
            .frags
            .iter()
            .map(|f| match f.kind {
                FragKind::Text { item, .. } => offset(item_box.get(item as usize).copied().flatten()),
                FragKind::Box { ib, .. } => offset(Some(ib)),
                FragKind::Atomic(id) => atomics.get(&id).copied().unwrap_or((0.0, 0.0)),
            })
            .collect();
        for (f, (dx, dy)) in self.tree.inlines[i as usize].frags.iter_mut().zip(moves) {
            f.x = clamp_len(f.x + dx);
            f.y = clamp_len(f.y + dy);
        }
        atomics
    }
}

/// Offset of a relatively positioned block-level or atomic box: `left`, else `-right`;
/// `top`, else `-bottom`. Percentages of `top`/`bottom` need a definite height.
fn relative_offset(b: &LayoutBox, cb_w: f32, cb_h: Option<f32>) -> (f32, f32) {
    let r = &b.style.reset;
    if r.position != Position::Relative || !matches!(b.level, Level::Block | Level::Atomic | Level::Float) {
        return (0.0, 0.0);
    }
    let [top, right, bottom, left] = r.inset;
    let dx = size(left, Some(cb_w)).or_else(|| size(right, Some(cb_w)).map(|v| -v)).unwrap_or(0.0);
    let dy = size(top, cb_h).or_else(|| size(bottom, cb_h).map(|v| -v)).unwrap_or(0.0);
    (dx, dy)
}

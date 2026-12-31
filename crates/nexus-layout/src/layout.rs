//! Layout entry point: lays the tree out on a thread with a large stack (layout recurses
//! over boxes), then turns positions relative to the parent's content box into absolute
//! ones and applies relative positioning.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, Sender};

use nexus_css::{Display, Position, SizeC, LP};

use crate::block::size;
use crate::build::MAX_DEPTH;
use crate::carry::{carry, Kept, Kin, Known, NONE};
use crate::float::Exclusions;
use crate::layer::Anchor;
use crate::renew::Before;
use crate::text::clamp_len;
use crate::tree::{BoxId, BoxTree, Children, FragKind, Fragment, Geometry, ItemKind, LayoutBox, Level, Rect};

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

/// [`layout`], with what is known from `old`, the tree of the page before it changed (for a tree that
/// [`crate::rebuild_box_tree`] made of the one before, `layout` knows).
/// The result is the same as without; what did not change is not laid out again.
pub fn layout_from(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32, old: Option<BoxTree>) {
    run(tree, viewport_w, viewport_h, reuse_enabled(), old);
}

/// [`layout`], with `reuse` saying whether a box asked twice for the same input keeps its geometry.
pub fn layout_with(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32, reuse: bool) {
    run(tree, viewport_w, viewport_h, reuse, None);
}

/// A layout to be made on the thread with the large stack.
struct Job {
    tree: BoxTree,
    old: Option<BoxTree>,
    viewport: (f32, f32),
    reuse: bool,
}

/// The tree laid out, and the panic that ended the layout early if one did.
type Done = (BoxTree, Option<Box<dyn Any + Send>>);

/// The layout thread of the thread that asks: a page is laid out many times a second, and starting a thread takes
/// longer than most of these layouts. It ends with the thread that asks.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

thread_local! {
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
}

impl Worker {
    fn start() -> Option<Worker> {
        let (jobs, todo) = channel::<Job>();
        let (out, done) = channel();
        std::thread::Builder::new()
            .name("nexus-layout".into())
            .stack_size(LAYOUT_STACK)
            .spawn(move || {
                for job in todo {
                    if out.send(job.run()).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Worker { jobs, done })
    }

    /// `Err` gives the job back if the thread is gone.
    fn run(&self, job: Job) -> Result<Done, Option<Job>> {
        self.jobs.send(job).map_err(|e| Some(e.0))?;
        self.done.recv().map_err(|_| None)
    }
}

impl Job {
    fn run(self) -> Done {
        let Job { mut tree, old, viewport: (vw, vh), reuse } = self;
        let made = catch_unwind(AssertUnwindSafe(|| {
            let memo = vec![None; tree.boxes.len()];
            let tree = &mut tree;
            Layouter { tree, vw, vh, memo, cbs: Vec::new(), late: Vec::new(), bfcs: Vec::new(), at: (0.0, 0.0), origin: (0.0, 0.0), forced_width: None, forced_height: None, center_in: false, center_parent: false, reusable: Vec::new(), known: Vec::new(), asked: Vec::new(), worked: Vec::new(), frags: HashMap::new(), reuse }
                .run(old);
        }));
        (tree, made.err())
    }
}

/// How much of its stack the current thread has left; 0 if that is not known.
#[cfg(windows)]
fn stack_left() -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    let (mut low, mut high) = (0, 0);
    // SAFETY: the function writes two addresses to where it is told.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    let here = std::ptr::from_ref(&low) as usize;
    here.saturating_sub(low)
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn stack_left() -> usize {
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_getattr_np(thread: usize, attr: *mut [u64; 16]) -> i32;
        fn pthread_attr_getstack(attr: *const [u64; 16], low: *mut usize, size: *mut usize) -> i32;
        fn pthread_attr_destroy(attr: *mut [u64; 16]) -> i32;
    }
    thread_local! {
        // For the main thread the first call reads a file.
        static LOW: usize = {
            let (mut attr, mut low, mut size) = ([0; 16], usize::MAX, 0);
            // SAFETY: a `pthread_attr_t` has 56 bytes, the functions write it and the two numbers.
            unsafe {
                if pthread_getattr_np(pthread_self(), &mut attr) == 0 {
                    if pthread_attr_getstack(&attr, &mut low, &mut size) != 0 {
                        low = usize::MAX;
                    }
                    pthread_attr_destroy(&mut attr);
                }
            }
            low
        };
    }
    let here = 0u8;
    std::ptr::from_ref(&here).addr().saturating_sub(LOW.try_with(|low| *low).unwrap_or(usize::MAX))
}

#[cfg(not(any(windows, all(target_os = "linux", target_pointer_width = "64"))))]
fn stack_left() -> usize {
    0
}

fn run(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32, reuse: bool, old: Option<BoxTree>) {
    let viewport = (clamp_len(viewport_w).max(0.0), clamp_len(viewport_h).max(0.0));
    // As much per level as the layout thread has for the deepest tree there is, and some for the boxes without elements.
    let deepest = tree.spans.iter().map(|s| s.depth).max().unwrap_or(0) as usize;
    let here = stack_left() > (deepest + 16) * (LAYOUT_STACK / MAX_DEPTH as usize);
    let job = Job { tree: std::mem::take(tree), old, viewport, reuse };
    let (laid_out, panic) = if here {
        job.run()
    } else {
        elsewhere(job)
    };
    *tree = laid_out;
    if let Some(panic) = panic
        && !SURVIVE.load(std::sync::atomic::Ordering::Relaxed)
    {
        resume_unwind(panic);
    }
}

/// Lays out on the thread with the large stack.
fn elsewhere(job: Job) -> Done {
    WORKER.with_borrow_mut(|worker| {
        if worker.is_none() {
            *worker = Worker::start();
        }
        match worker {
            Some(w) => w.run(job).unwrap_or_else(|job| {
                *worker = None;
                job.expect("the layout thread catches panics").run()
            }),
            // No thread to be had: with the stack there is.
            None => job.run(),
        }
    })
}

/// Layout state; the parts of layout live in `block.rs`, `inline.rs` and `atomic.rs`.
pub(crate) struct Layouter<'t> {
    pub(crate) tree: &'t mut BoxTree,
    pub(crate) vw: f32,
    pub(crate) vh: f32,
    /// Min- and max-content widths of content boxes, filled during this run.
    pub(crate) memo: Vec<Option<(f32, f32)>>,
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
    /// Whether the layout of a box depends on nothing but its input (see [`Layouter::layout_box`]), and what is known
    /// about those boxes.
    pub(crate) reusable: Vec<bool>,
    pub(crate) known: Vec<Known>,
    /// Whether a box was asked for in this run, and whether it was laid out (and so asked for its children).
    pub(crate) asked: Vec<bool>,
    pub(crate) worked: Vec<bool>,
    /// The fragments [`Layouter::shift_inline`] moved, as they were.
    frags: HashMap<u32, Vec<Fragment>>,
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
    /// Where the box starts across in its formatting context; 0 for a box that starts one of its own.
    pub(crate) x: u32,
}

/// `NEXUS_LAYOUT_REUSE=0` lays out every box each time it is asked (to compare against).
pub fn reuse_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NEXUS_LAYOUT_REUSE").map_or(true, |v| v != "0"))
}

impl Layouter<'_> {
    /// Finds the boxes whose layout depends on nothing but their input: no out-of-flow box below is placed against one
    /// further up, and no float reaches in or out (the box starts a formatting context, or there is none in the one it
    /// is in).
    fn prepare(&mut self, kin: &Kin) {
        let n = self.tree.boxes.len();
        // The formatting context each box is in, by the box that starts it, and whether there are floats in it.
        let mut context = vec![NONE; n];
        let mut floats = vec![false; n];
        for &id in &kin.order {
            let i = id.0 as usize;
            let p = kin.parent[i];
            if p != NONE {
                context[i] = if self.is_bfc_root(BoxId(p)) { p } else { context[p as usize] };
                if self.tree.get(id).level == Level::Float {
                    floats[context[i] as usize] = true;
                }
            }
        }
        self.reusable = vec![false; n];
        // Whether there is an absolute and a `fixed` box in a box whose containing block is not.
        let mut open = vec![(false, false); n];
        for &id in kin.order.iter().rev() {
            let i = id.0 as usize;
            let b = self.tree.get(id);
            let r = &b.style.reset;
            let (mut absolute, mut fixed) = open[i];
            if matches!(r.display, Display::TableRow | Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup) {
                // Placed by the table itself: what is in it is laid out against a box further up.
            } else if r.transformed {
                (absolute, fixed) = (false, false);
            } else if r.position != Position::Static {
                absolute = false;
            }
            self.reusable[i] = !absolute && !fixed && (self.is_bfc_root(id) || (context[i] != NONE && !floats[context[i] as usize]));
            let p = kin.parent[i];
            if p != NONE {
                if b.level == Level::OutOfFlow {
                    if r.position == Position::Fixed { fixed = true } else { absolute = true }
                }
                let up = &mut open[p as usize];
                *up = (up.0 || absolute, up.1 || fixed);
            }
        }
    }

    fn run(&mut self, old: Option<BoxTree>) {
        let Some(root) = self.tree.root else { return };
        // Before anything is measured: the borders of a table and its cells count for their widths.
        for i in 0..self.tree.boxes.len() {
            self.collapse_borders(BoxId(i as u32));
        }
        let mut kin = Kin::default();
        if self.reuse {
            let n = self.tree.boxes.len();
            kin = Kin::of(self.tree, root);
            self.prepare(&kin);
            self.asked = vec![false; n];
            self.worked = vec![false; n];
            let before = self.tree.before.take().map(|b| *b).or_else(|| old.and_then(Before::of));
            if let Some(found) = before.and_then(|old| carry(self.tree, &kin, &self.reusable, old)) {
                (self.known, self.memo) = (found.known, found.sizes);
            } else {
                self.known.resize_with(n, Known::default);
            }
        }
        self.layout_block(root, self.vw, Some(self.vh));
        let g = &mut self.tree.get_mut(root).geo;
        g.x = g.margin[3];
        g.y = g.margin[0];
        if self.reuse {
            // Parents first: laying out a box asks for the ones in it.
            for &id in &kin.order {
                self.settle(id);
            }
            self.forget_unasked(&kin);
        }
        let mut flow = vec![Geometry::default(); if self.reuse { self.tree.boxes.len() } else { 0 }];
        let held = self.absolutize(root, &mut flow);
        if held {
            self.set_anchors(root);
        }
        if self.reuse {
            let kept = Kept { kin, known: std::mem::take(&mut self.known), sizes: std::mem::take(&mut self.memo), flow, frags: std::mem::take(&mut self.frags) };
            self.tree.kept = Some(Box::new(kept));
        }
    }

    /// A parent need not lay out all its children (a table only knows rows and cells): what the layout before found for
    /// such a box does not count now.
    fn forget_unasked(&mut self, kin: &Kin) {
        for &id in &kin.order {
            let p = kin.parent[id.0 as usize];
            if p == NONE || self.asked[id.0 as usize] || !self.worked[p as usize] {
                continue;
            }
            let mut stack = vec![id];
            while let Some(id) = stack.pop() {
                stack.extend(kin.kids(id));
                self.known[id.0 as usize] = Known::default();
                let b = self.tree.get_mut(id);
                b.geo = Geometry::default();
                if let Children::Inline(i) = b.children {
                    let content = &mut self.tree.inlines[i as usize];
                    content.cut_ellipsis();
                    content.lines.clear();
                    content.frags.clear();
                }
            }
        }
    }

    /// Box `id` gets its geometry from something else than [`Layouter::layout_box`] (the rows of a table).
    pub(crate) fn placed_by_hand(&mut self, id: BoxId) {
        if self.reuse {
            (self.asked[id.0 as usize], self.worked[id.0 as usize]) = (true, true);
        }
    }

    /// Adds each parent's content box origin and relative offsets, parents first, and places out-of-flow
    /// boxes against their containing block `cb` (absolute padding box; `fixed_cb` for `fixed` boxes: the viewport
    /// or a transformed ancestor's padding box), which the stack carries along. `flow` gets the geometry of before,
    /// if there is room. Whether there is a `fixed` or `sticky` box.
    fn absolutize(&mut self, root: BoxId, flow: &mut [Geometry]) -> bool {
        let mut held = false;
        let initial = Rect { x: 0.0, y: 0.0, width: self.vw, height: self.vh };
        let mut stack = vec![(root, 0.0f32, 0.0f32, self.vw, Some(self.vh), initial, initial)];
        let any_relative_inline = self.tree.inline_boxes.iter().any(|b| b.style.reset.position == Position::Relative);
        while let Some((id, ox, oy, cb_w, cb_h, cb, fixed_cb)) = stack.pop() {
            let b = self.tree.get_mut(id);
            if let Some(before) = flow.get_mut(id.0 as usize) {
                *before = b.geo;
            }
            held |= matches!(b.style.reset.position, Position::Fixed | Position::Sticky);
            let (dx, dy) = relative_offset(b, cb_w, cb_h);
            b.geo.x = clamp_len(b.geo.x + ox + dx);
            b.geo.y = clamp_len(b.geo.y + oy + dy);
            let out_of_flow = b.level == Level::OutOfFlow;
            let fixed = b.style.reset.position == Position::Fixed;
            let mut definite = b.geo.definite || size(b.style.reset.height, cb_h).is_some();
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
            let shifted = match b.children {
                Children::Inline(i) if any_relative_inline => Some(self.shift_inline(i, content.width, definite)),
                _ => None,
            };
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
                            let (sx, sy) = shifted.as_ref().and_then(|s| s.get(&k).copied()).unwrap_or((0.0, 0.0));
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
        held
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
        if self.reuse && moves.iter().any(|&m| m != (0.0, 0.0)) {
            self.frags.insert(i, content.frags.clone());
        }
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

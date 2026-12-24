//! The box tree: boxes in one arena, inline content in another, linked by indices.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use nexus_css::ComputedStyle;
use crate::layer::Anchor;
use nexus_dom::{NodeId, NodeMap};
use nexus_text::{Glyph, ShapedRun};

/// Index of a box in [`BoxTree::boxes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoxId(pub u32);

/// All boxes of a document.
#[derive(Default)]
pub struct BoxTree {
    pub boxes: Vec<LayoutBox>,
    /// Inline formatting contexts, referenced by [`Children::Inline`].
    pub inlines: Vec<InlineContent>,
    /// Inline boxes, referenced by [`ItemKind::Open`] and [`ItemKind::Close`].
    pub inline_boxes: Vec<InlineBox>,
    /// The box of the root element; `None` if it is not rendered.
    pub root: Option<BoxId>,
    pub(crate) by_node: NodeMap<BoxId>,
    /// How often boxes were moved since the layout ([`BoxTree::shift_subtree`]).
    pub shifts: u32,
    /// See [`BoxTree::layout_work`].
    pub(crate) work: usize,
    /// What the next layout of the page can use of this one.
    pub(crate) kept: Option<Box<crate::carry::Kept>>,
    /// Beside `boxes`: what [`crate::rebuild_box_tree`] asks about them.
    pub(crate) spans: Vec<crate::renew::Span>,
    /// What the tree was made from.
    pub(crate) made: Option<Box<crate::renew::Made>>,
    /// What is left of the tree this one was made of, until the layout.
    pub(crate) before: Option<Box<crate::renew::Before>>,
}

impl BoxTree {
    /// How many boxes the layout went through; one that was laid out several times counts each time.
    pub fn layout_work(&self) -> usize {
        self.work
    }

    /// How many boxes [`crate::rebuild_box_tree`] took over from the tree before; for a tree that is not laid out yet.
    pub fn taken_over(&self) -> usize {
        self.before.as_ref().map_or(0, |b| b.moved.iter().map(|m| m.2 as usize).sum())
    }

    /// Whether every line `node`'s inline boxes are on has a fragment of them, so a background painted from now on
    /// shows everywhere. A culled box has one only on the lines where it starts and ends.
    pub fn inline_fragments_complete(&self, node: NodeId) -> bool {
        self.inline_boxes.iter().enumerate().filter(|(_, b)| b.culled && b.source == Source::Element(node)).all(|(i, _)| {
            let whole = |f: &Fragment| matches!(f.kind, FragKind::Box { ib, start: true, end: true } if ib as usize == i);
            self.inlines.iter().any(|c| c.frags.iter().any(whole))
        })
    }

    /// Gives the text of `node` another color, as a new layout would; the glyphs stay as they are.
    pub fn recolor_text(&mut self, changed: &HashMap<NodeId, nexus_css::Rgba>) {
        let recolor = |style: &mut ComputedStyle, node: Option<NodeId>| {
            if let Some(&color) = node.and_then(|n| changed.get(&n))
                && style.inherited.color != color
            {
                std::sync::Arc::make_mut(&mut style.inherited).color = color;
            }
        };
        for content in &mut self.inlines {
            for item in &mut content.items {
                if let ItemKind::Text { style, node, .. } = &mut item.kind {
                    recolor(style, *node);
                }
            }
            if let Some(e) = &mut content.ellipsis {
                recolor(&mut e.style, e.node);
            }
        }
    }

    /// The main box of an element (not its pseudo-elements); `None` for elements without
    /// one (inline elements, `display: none` or `contents`).
    pub fn box_of(&self, node: NodeId) -> Option<BoxId> {
        self.by_node.get(&node).copied()
    }

    /// Moves box `id` with everything in it by (`dx`, `dy`), as a changed `transform: translate` does (fragments and
    /// lines are relative to their box, so only boxes move). False, and nothing moved, if something in it is held
    /// against the window (`fixed`, `sticky`): that needs a layout.
    pub fn shift_subtree(&mut self, id: BoxId, dx: f32, dy: f32) -> bool {
        let mut all = Vec::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let b = &self.boxes[id.0 as usize];
            if b.anchor.is_some() {
                return false;
            }
            all.push(id);
            stack.extend(b.marker);
            match &b.children {
                Children::Empty => {}
                Children::Blocks(list) => stack.extend(list.iter().copied()),
                Children::Inline(i) => stack.extend(self.inlines[*i as usize].items.iter().filter_map(|item| match item.kind {
                    ItemKind::Atomic(k) | ItemKind::Float(k) | ItemKind::OutOfFlow(k) => Some(k),
                    _ => None,
                })),
            }
        }
        self.shifts += 1;
        for id in all {
            let geo = &mut self.boxes[id.0 as usize].geo;
            geo.x = (geo.x + dx).clamp(-1e9, 1e9);
            geo.y = (geo.y + dy).clamp(-1e9, 1e9);
        }
        true
    }

    /// Whether `node` generates a box or an inline box: it is rendered (not `display: none` and not inside such an
    /// element).
    pub fn is_rendered(&self, node: NodeId) -> bool {
        self.by_node.contains_key(&node) || self.inline_boxes.iter().any(|b| b.source == Source::Element(node))
    }

    /// Border boxes of all elements that have a main box, as `(node, rect)` in document coordinates.
    pub fn node_rects(&self) -> impl Iterator<Item = (NodeId, Rect)> + '_ {
        self.by_node.iter().map(|(n, b)| (*n, self.boxes[b.0 as usize].geo.border_box()))
    }

    pub fn get(&self, id: BoxId) -> &LayoutBox {
        &self.boxes[id.0 as usize]
    }

    /// The lengths of the three arenas.
    pub(crate) fn counts(&self) -> [u32; 3] {
        [self.boxes.len() as u32, self.inlines.len() as u32, self.inline_boxes.len() as u32]
    }

    pub(crate) fn get_mut(&mut self, id: BoxId) -> &mut LayoutBox {
        &mut self.boxes[id.0 as usize]
    }

    /// Inline box `inner` and the inline boxes it is in, outermost first.
    pub(crate) fn chain(&self, inner: Option<u32>) -> Vec<u32> {
        let mut chain: Vec<u32> =
            std::iter::successors(inner, |&b| self.inline_boxes.get(b as usize).and_then(|b| b.parent)).collect();
        chain.reverse();
        chain
    }

    /// Number of lines in all inline formatting contexts.
    pub fn line_count(&self) -> usize {
        self.inlines.iter().map(|i| i.lines.len()).sum()
    }

    /// Border box of the outside list marker of `node`'s box, if it has one.
    pub fn marker_rect(&self, node: NodeId) -> Option<Rect> {
        let marker = self.get(self.box_of(node)?).marker?;
        Some(self.get(marker).geo.border_box())
    }

    /// The lines of the inline content of `node`'s box; empty if it has none.
    pub fn lines(&self, node: NodeId) -> &[LineBox] {
        match self.box_of(node).map(|b| &self.get(b).children) {
            Some(Children::Inline(i)) => &self.inlines[*i as usize].lines,
            _ => &[],
        }
    }

    /// The text of line `line` of `node`'s inline content, without the spaces removed at
    /// its end.
    pub fn line_text(&self, node: NodeId, line: usize) -> String {
        let mut out = String::new();
        let Some(Children::Inline(i)) = self.box_of(node).map(|b| &self.get(b).children) else { return out };
        let ifc = &self.inlines[*i as usize];
        let Some(l) = ifc.lines.get(line) else { return out };
        for f in ifc.frags.get(l.frags.start as usize..l.frags.end as usize).unwrap_or_default() {
            let FragKind::Text { item, glyphs, .. } = &f.kind else { continue };
            let (Some(item), Some(first)) = (ifc.items.get(*item as usize), ifc.glyphs.get(glyphs.start as usize)) else {
                continue;
            };
            let end = ifc.glyphs.get(glyphs.end as usize).map_or(item.end, |g| g.cluster.min(item.end));
            out.push_str(ifc.text.get(first.cluster as usize..end as usize).unwrap_or_default());
        }
        out
    }
}

pub struct LayoutBox {
    pub source: Source,
    pub kind: BoxKind,
    pub level: Level,
    pub style: ComputedStyle,
    pub children: Children,
    /// The `::marker` box of a list item with `list-style-position: outside`.
    pub marker: Option<BoxId>,
    pub geo: Geometry,
    /// Set for a `fixed` or `sticky` box that is held against the window while the page scrolls (see [`Anchor`]).
    pub anchor: Option<Anchor>,
    /// `colspan` and `rowspan` of a table cell (1, 1 for other boxes); `rowspan` 0 means to the last row.
    pub span: (u32, u32),
    /// An item of a flex or grid container: it starts a formatting context of its own (and so contains its floats).
    pub item: bool,
    /// Whether the content sits in the middle of a taller box, as in form controls.
    pub control: Control,
}

/// How a box is a form control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Control {
    #[default]
    None,
    /// `<button>`: its content is in the middle, and its `auto` width that of the content.
    Button,
    /// The one line of an `<input>`, in the middle even when it is taller than the box.
    Line,
    /// `<select>`: a [`Control::Line`] with room for its arrow.
    Select,
}

/// What generated a box (or an inline box).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Element(NodeId),
    Before(NodeId),
    After(NodeId),
    Marker(NodeId),
    Anonymous,
}

/// What the page's image loading knows about an `<img>` element.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageState {
    /// Not decoded yet (or not requested): no natural size.
    Pending,
    /// Decoded: `key` names the picture, `width` x `height` are its pixels, `density` its
    /// pixel density (`2x` = 2.0).
    Ready { key: Arc<str>, width: u32, height: u32, density: f32 },
    /// Failed to load or decode.
    Broken,
}

/// Image states by `<img>` element, and those of the pictures in `content` by address.
#[derive(Clone, Debug, Default)]
pub struct ImageStates {
    nodes: NodeMap<ImageState>,
    pub contents: HashMap<Arc<str>, ImageState>,
}

impl ImageStates {
    pub fn new() -> ImageStates {
        ImageStates::default()
    }
}

impl std::ops::Deref for ImageStates {
    type Target = NodeMap<ImageState>;
    fn deref(&self) -> &Self::Target {
        &self.nodes
    }
}

impl std::ops::DerefMut for ImageStates {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.nodes
    }
}

impl FromIterator<(NodeId, ImageState)> for ImageStates {
    fn from_iter<I: IntoIterator<Item = (NodeId, ImageState)>>(states: I) -> Self {
        ImageStates { nodes: states.into_iter().collect(), contents: HashMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoxKind {
    Flow,
    /// Content from outside the document (images, form controls); natural size in px (a
    /// missing side is the default object size, 300×150) and natural aspect ratio
    /// (width / height), if the content has one. `image` names the decoded picture of a ready
    /// `img`.
    Replaced { natural_w: f32, natural_h: f32, ratio: Option<f32>, image: Option<Arc<str>> },
}

/// How a box takes part in its parent's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Block,
    /// Inline-level box laid out as one unit (inline-block, inline replaced, …).
    Atomic,
    Float,
    OutOfFlow,
    Marker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Children {
    Empty,
    Blocks(Vec<BoxId>),
    /// Index into [`BoxTree::inlines`].
    Inline(u32),
}

/// Position and box edges in px. `x`/`y` are the top left corner of the border box,
/// `width`/`height` the content box; edge arrays are top, right, bottom, left.
#[derive(Clone, Copy, Debug, Default)]
pub struct Geometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub margin: [f32; 4],
    pub border: [f32; 4],
    pub padding: [f32; 4],
    /// The height was known before the content was laid out: percentages of it count.
    pub definite: bool,
}

impl Geometry {
    pub fn border_box(&self) -> Rect {
        let [bt, br, bb, bl] = self.border;
        let [pt, pr, pb, pl] = self.padding;
        Rect { x: self.x, y: self.y, width: bl + pl + self.width + pr + br, height: bt + pt + self.height + pb + bb }
    }

    pub fn content_box(&self) -> Rect {
        let x = self.x + self.border[3] + self.padding[3];
        let y = self.y + self.border[0] + self.padding[0];
        Rect { x, y, width: self.width, height: self.height }
    }
}

/// An axis-aligned rectangle in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The box of an inline element or pseudo-element. A block inside splits its content into
/// several formatting contexts; it is the same box in all of them.
pub struct InlineBox {
    pub style: ComputedStyle,
    pub source: Source,
    pub metrics: LineMetrics,
    /// The inline box it is in, in the same block container.
    pub parent: Option<u32>,
    /// Its baseline relative to the line's root inline box, the same on every line; `None`
    /// if it or a box it is in has `vertical-align: top` or `bottom`.
    pub(crate) base: Option<f32>,
    /// It has no fragment on the lines it continues through (Blink culls such boxes): its
    /// `base` is known and it has no background, borders, padding or margins. Its part of
    /// such a line spans the line, as high as its font.
    pub(crate) culled: bool,
}

impl InlineBox {
    /// Whether it has no fragment on the lines it continues through.
    pub fn is_culled(&self) -> bool {
        self.culled
    }
}

/// One inline formatting context: the text of all its inline content, the items that
/// structure it, the shaped glyphs and (after layout) its lines.
pub struct InlineContent {
    /// The innermost inline box that continues into it from before a block; the boxes it
    /// is in continue too.
    pub carried: Option<u32>,
    pub text: String,
    pub items: Vec<InlineItem>,
    pub runs: Vec<ShapedRun>,
    pub glyphs: Vec<Glyph>,
    /// Metrics of the formatting context's own style.
    pub strut: LineMetrics,
    pub lines: Vec<LineBox>,
    pub frags: Vec<Fragment>,
    /// Its first line is the first formatted line of an element, which `text-indent`
    /// applies to; not for an anonymous block after a sibling (CSS Text 3 §8.1).
    pub(crate) first_line: bool,
    /// For `text-overflow: ellipsis`: the shaped "…" the layout puts at the end of a line that is too long.
    pub(crate) ellipsis: Option<Ellipsis>,
    /// For `hyphens: manual`: the shaped "-" the layout puts at the end of a line that breaks at U+00AD.
    pub(crate) hyphen: Option<Hyphen>,
}

/// The hyphen of a line that breaks at a soft hyphen, shaped with the content's font.
#[derive(Clone, Debug)]
pub(crate) struct Hyphen {
    /// The empty text item the hyphen belongs to.
    pub(crate) item: u32,
    pub(crate) glyphs: Range<u32>,
    pub(crate) metrics: LineMetrics,
    pub(crate) width: f32,
    /// Items, runs and glyphs of the content without the ellipsis the layout appends later.
    pub(crate) counts: (usize, usize, usize),
}

/// The "…" of a box with `text-overflow: ellipsis`, shaped with its font, and how much of the content it is not part
/// of (the layout appends it when a line is cut, and takes it off again before the next layout).
#[derive(Clone, Debug)]
pub(crate) struct Ellipsis {
    pub run: ShapedRun,
    pub glyphs: Vec<Glyph>,
    pub style: ComputedStyle,
    pub metrics: LineMetrics,
    pub width: f32,
    /// Items, runs and glyphs of the content without the ellipsis.
    pub counts: (usize, usize, usize),
    pub(crate) node: Option<NodeId>,
}

/// A piece of inline content covering the bytes `start..end` of the text.
#[derive(Clone, Debug)]
pub struct InlineItem {
    pub kind: ItemKind,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    /// Text with one style; `runs` indexes [`InlineContent::runs`]. `node` is the element whose style it has (`None`
    /// for generated text), so another color of that element can be painted without a new layout.
    Text { style: ComputedStyle, metrics: LineMetrics, runs: Range<u32>, node: Option<NodeId> },
    /// Start of inline box `.0` (an index into [`BoxTree::inline_boxes`]).
    Open(u32),
    /// End of inline box `.0`. Boxes still open at the end of the content continue after a
    /// block.
    Close(u32),
    /// An atomic inline (U+FFFC in the text).
    Atomic(BoxId),
    /// A float anchored at this place (U+FFFC in the text); the box itself is placed by the float rules.
    Float(BoxId),
    /// An absolutely positioned box at this place (no text).
    OutOfFlow(BoxId),
    /// A forced line break (`<br>` or a preserved newline; `\n` in the text).
    Break(LineMetrics),
}

/// Line metrics of a style in px: ascent and descent of the primary font rounded like
/// Blink, the used `line-height`, the x-height and the font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_height: f32,
    pub x_height: f32,
    pub font_size: f32,
}

/// A line of an inline formatting context, relative to the content box of its owner.
/// `x` is the offset from indentation and alignment, `width` the width of the content
/// without hanging spaces.
#[derive(Clone, Debug)]
pub struct LineBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub frags: Range<u32>,
    /// The innermost inline box that continues through the whole line, from the line
    /// before to the line after. Of it and the boxes it is in, the culled ones have no
    /// fragment on the line.
    pub through: Option<u32>,
}

/// A placed piece of a line, relative to the content box of the formatting context's owner.
#[derive(Clone, Debug)]
pub struct Fragment {
    pub kind: FragKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub enum FragKind {
    /// Glyphs of text item `item`; `spacing` is the extra width per space from `justify`.
    Text { item: u32, glyphs: Range<u32>, spacing: f32 },
    /// The part of inline box `ib` on this line; `start`: the box starts on this line (its left
    /// edge is here), `end`: it ends on it (its right edge is here).
    Box { ib: u32, start: bool, end: bool },
    Atomic(BoxId),
}

//! Box tree construction: one pre-order walk over the DOM with an explicit stack of
//! frames, so deep documents cannot overflow the call stack.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use nexus_css::{
    ComputedStyle, ContentC, ContentPart, Display, Float, InheritedStyle, ListStylePosition, Position, ResetStyle, SizeC, StyleMap,
    VerticalAlignC, WhiteSpace, F32, LP,
};
use nexus_dom::{Document, Flat, NodeData, NodeId, NodeSet};
use nexus_text::Fonts;

use crate::atomic::natural_size;
use crate::inline::{baseline_shift, half_leading};
use crate::marker::{marker_text, Counters};
use crate::renew::{stale_paths, Before, Made, Span, Stale};
use crate::text::{clamp_len, IfcBuilder, StyleFonts};
use crate::tree::{
    Control,
    BoxId, BoxKind, BoxTree, Children, Geometry, ImageState, ImageStates, InlineBox, InlineItem, ItemKind, LayoutBox, Level, Source,
};

/// Boxes nest at most this deep, inline boxes included (like Blink's limit on the depth of
/// the DOM); deeper elements are treated like `display: contents`.
pub(crate) const MAX_DEPTH: u32 = 512;

/// Elements whose content comes from outside the document. Their children are not boxes.
const REPLACED: [&str; 13] =
    ["img", "svg", "iframe", "video", "audio", "canvas", "embed", "object", "input", "textarea", "select", "meter", "progress"];

/// Elements that own the numbering of the list items inside them.
const LIST_OWNERS: [&str; 4] = ["ol", "ul", "menu", "dir"];

/// The text a form control shows inside its box: the value or placeholder of an `input`, the
/// text of a `textarea`, the chosen option of a `select`; the flag says it is a placeholder.
/// `None` for controls without text.
fn control_text(doc: &Document, node: NodeId) -> Option<(String, bool)> {
    let name = doc.local_name(node)?;
    let kind = doc.attr(node, "type").unwrap_or("text").to_ascii_lowercase();
    let text = match name {
        "input" => match kind.as_str() {
            "file" if doc.attr(node, "multiple").is_some() => ("Dateien auswählen".to_owned(), false),
            "file" => ("Datei auswählen".to_owned(), false),
            "checkbox" | "radio" | "image" | "range" | "color" | "hidden" => return None,
            "submit" | "reset" | "button" => {
                let fallback = match kind.as_str() {
                    "submit" => "Submit",
                    "reset" => "Reset",
                    _ => "",
                };
                (doc.attr(node, "value").unwrap_or(fallback).to_owned(), false)
            }
            _ => match doc.attr(node, "value").filter(|v| !v.is_empty()) {
                // A password shows one bullet per character and never its value, as in Chrome.
                Some(v) if kind == "password" => (v.chars().map(|_| '\u{2022}').collect(), false),
                Some(v) => (v.to_owned(), false),
                None => (doc.attr(node, "placeholder").unwrap_or("").to_owned(), true),
            },
        },
        "textarea" => {
            // The value has its first line break dropped and normalized line ends (HTML §4.10.11).
            let raw = doc.text_content(node);
            let raw = raw.strip_prefix("\r\n").or_else(|| raw.strip_prefix('\n')).unwrap_or(&raw);
            if raw.is_empty() {
                (doc.attr(node, "placeholder").unwrap_or("").to_owned(), true)
            } else {
                (raw.replace("\r\n", "\n"), false)
            }
        }
        "select" => {
            let options: Vec<NodeId> =
                doc.descendants(node).filter(|&n| doc.local_name(n) == Some("option")).collect();
            let chosen = options.iter().copied().find(|&n| doc.attr(n, "selected").is_some()).or_else(|| options.first().copied())?;
            let label = match doc.attr(chosen, "label") {
                Some(label) => label.to_owned(),
                None => doc.text_content(chosen).split_ascii_whitespace().collect::<Vec<_>>().join(" "),
            };
            (label, false)
        }
        _ => return None,
    };
    (!text.0.is_empty()).then_some(text)
}


/// How an element (or pseudo-element) takes part in the box tree.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Skip,
    Contents,
    Inline,
    Block,
    Atomic,
    Float,
    OutOfFlow,
}

fn role(style: &ComputedStyle) -> Role {
    let r = &style.reset;
    match r.display {
        Display::None | Display::TableColumn | Display::TableColumnGroup => Role::Skip,
        Display::Contents => Role::Contents,
        _ if matches!(r.position, Position::Absolute | Position::Fixed) => Role::OutOfFlow,
        _ if r.float != Float::None => Role::Float,
        Display::Inline => Role::Inline,
        Display::InlineBlock | Display::InlineTable | Display::InlineFlex | Display::InlineGrid => Role::Atomic,
        _ => Role::Block,
    }
}

/// The boxes that only a table or a part of one can have as children.
pub(crate) fn is_table_part(d: Display) -> bool {
    matches!(
        d,
        Display::TableCell | Display::TableRow | Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup | Display::TableCaption
    )
}

/// What a frame visits next.
enum Next {
    Before,
    Child(Option<NodeId>),
    /// The text of a pseudo-element.
    Text(String),
    /// What is left of the `content` of a pseudo-element that has a picture in it.
    Parts(VecDeque<ContentPart>),
    Done,
}

enum FrameKind {
    /// Owns the top entry of `Builder::containers`.
    Container,
    /// An open inline box: the top entry of the container's `open` list.
    Inline,
    Contents,
}

/// An element (or pseudo-element) whose children are being visited.
struct Frame<'a> {
    node: NodeId,
    /// Style for text directly inside.
    style: &'a ComputedStyle,
    kind: FrameKind,
    next: Next,
    /// The element is on `Builder::owners`.
    list_owner: bool,
}

/// A block container whose children are being built.
struct Container {
    id: BoxId,
    depth: u32,
    blocks: Vec<BoxId>,
    ifc: IfcBuilder,
    /// Inline boxes open at this point, outermost first.
    open: Vec<u32>,
}

enum Step<'a> {
    Node(NodeId),
    Pseudo(Source, &'a ComputedStyle),
    Text(String),
    Picture(Arc<str>),
    End,
}

struct Builder<'a, 'f> {
    doc: &'a Document,
    /// The document as it is shown: shadow trees in place, slots filled.
    flat: Flat<'a>,
    styles: &'a StyleMap,
    images: &'a ImageStates,
    fonts: &'f mut Fonts,
    cache: StyleFonts,
    tree: BoxTree,
    frames: Vec<Frame<'a>>,
    containers: Vec<Container>,
    /// Reset style of anonymous boxes (`display: block`).
    anon: Arc<ResetStyle>,
    /// The same with `display: table-cell`, `table-row` and `table`.
    anon_table: [Option<Arc<ResetStyle>>; 3],
    counters: Counters,
    /// Open `ol`/`ul`/`menu`/`dir` elements, innermost last.
    owners: Vec<NodeId>,
    /// Inherited styles with `white-space: pre` for outside markers, by the pointer of the
    /// style they derive from (kept alive, so the pointer is never reused).
    pre: HashMap<*const InheritedStyle, (Arc<InheritedStyle>, Arc<InheritedStyle>)>,
    /// The tree before with the nodes that something changed in or below: the others have the boxes they had.
    before: Option<(Box<Before>, NodeSet)>,
    /// Inline contents that get their glyphs at the end, all at once.
    unshaped: Vec<u32>,
}

/// Builds the box tree of `doc` from its computed styles.
pub fn build_box_tree(doc: &Document, styles: &StyleMap, fonts: &mut Fonts) -> BoxTree {
    build_box_tree_with(doc, styles, fonts, &ImageStates::new())
}

/// Like [`build_box_tree`], with the states of the page's images: natural sizes of ready
/// `img` elements, `alt` text for broken ones.
pub fn build_box_tree_with(doc: &Document, styles: &StyleMap, fonts: &mut Fonts, images: &ImageStates) -> BoxTree {
    build(doc, doc.flat(), styles, fonts, images, None)
}

/// Like [`build_box_tree_with`], from `old`, the tree of the same document that a layout went through, and `stale`, what
/// changed in the document since it was made. The tree is the same as without; what did not change is taken over, and
/// the next [`crate::layout`] knows it.
pub fn rebuild_box_tree(doc: &Document, styles: &StyleMap, fonts: &mut Fonts, images: &ImageStates, old: Option<BoxTree>, stale: &Stale) -> BoxTree {
    let flat = doc.flat();
    let mut rest = None;
    let mut known = None;
    if let Some(mut old) = old {
        let path = old.made.take().filter(|made| made.fonts == fonts.version()).and_then(|made| {
            stale_paths(doc, &flat, stale, styles.unlike(&made.styles), &made.images, images)
        });
        match (Before::of(old).map(Box::new), path) {
            (Some(before), Some(path)) => known = Some((before, path)),
            (before, _) => rest = before,
        }
    }
    let mut tree = build(doc, flat, styles, fonts, images, known);
    if rest.is_some() {
        tree.before = rest;
    }
    tree.made = Some(Box::new(Made { styles: styles.shot(), images: images.clone(), fonts: fonts.version() }));
    tree
}

fn build<'a>(doc: &'a Document, flat: Flat<'a>, styles: &'a StyleMap, fonts: &mut Fonts, images: &'a ImageStates, before: Option<(Box<Before>, NodeSet)>) -> BoxTree {
    // Initial values as computed: no border style, so no border width.
    let anon = ResetStyle { display: Display::Block, border_width: [F32(0.0); 4], ..ResetStyle::initial() };
    let mut b = Builder {
        doc,
        flat,
        styles,
        images,
        fonts,
        cache: StyleFonts::default(),
        tree: BoxTree::default(),
        frames: Vec::new(),
        containers: Vec::new(),
        anon: Arc::new(anon),
        anon_table: [None, None, None],
        counters: Counters::default(),
        owners: Vec::new(),
        pre: HashMap::new(),
        before,
        unshaped: Vec::new(),
    };
    if let Some((before, _)) = &b.before {
        b.tree.boxes.reserve(before.boxes.len() + 16);
        b.tree.spans.reserve(before.boxes.len() + 16);
        b.tree.inlines.reserve(before.inlines.len() + 16);
        // What is taken over where it was stays in it.
        b.tree.by_node = before.by_node.clone();
    }
    if let Some(root) = doc.element_children(doc.root()).next() {
        b.root(root);
        b.run();
        b.shape_rest();
    }
    b.tree.before = b.before.map(|(before, _)| before);
    if let Some(before) = b.tree.before.take() {
        before.forget_gone(&mut b.tree);
        b.tree.before = Some(before);
    }
    b.tree
}

impl<'a> Builder<'a, '_> {
    fn root(&mut self, n: NodeId) {
        let styles = self.styles;
        let Some(style) = styles.get(n) else { return };
        if style.reset.display == Display::None {
            return;
        }
        let id = self.new_box(Source::Element(n), BoxKind::Flow, Level::Block, style.clone());
        if style.reset.display == Display::ListItem {
            self.tree.spans[id.0 as usize].number = Some(self.number(n));
        }
        self.tree.root = Some(id);
        self.push_container(id, n, style, 0, Next::Before);
    }

    fn run(&mut self) {
        while let Some(frame) = self.frames.last_mut() {
            match advance(frame, self.doc, &self.flat, self.styles) {
                Step::Node(n) => self.node(n),
                Step::Pseudo(source, style) => self.pseudo(source, style),
                Step::Text(text) => {
                    if let Some(style) = self.frames.last().map(|f| f.style) {
                        self.text(&text, style, None);
                    }
                }
                Step::Picture(url) => self.picture(&url),
                Step::End => self.end(),
            }
        }
    }

    fn node(&mut self, n: NodeId) {
        let doc = self.doc;
        match &doc.node(n).data {
            NodeData::Text(t) => {
                if let Some((node, style)) = self.frames.last().map(|f| (f.node, f.style)) {
                    self.text(t, style, Some(node));
                }
            }
            NodeData::Element(_) => self.element(n),
            _ => {}
        }
    }

    fn element(&mut self, n: NodeId) {
        let (doc, styles) = (self.doc, self.styles);
        let Some(style) = styles.get(n) else { return };
        let name = doc.local_name(n).unwrap_or("");
        // An embed with neither `src` nor `type` represents nothing (HTML §4.8.6).
        if name == "embed" && doc.attr(n, "src").is_none() && doc.attr(n, "type").is_none() {
            return;
        }
        let replaced = REPLACED.contains(&name);
        match role(style) {
            Role::Skip => {}
            // `display: contents` on a replaced element (or `br`, `wbr`) acts like `none`.
            Role::Contents => {
                if !replaced {
                    self.push_frame(n, style, FrameKind::Contents, Next::Before);
                }
            }
            _ if name == "br" => {
                let (_, metrics) = self.cache.get(self.fonts, &style.inherited);
                if let Some(c) = self.containers.last_mut() {
                    c.ifc.line_break(metrics);
                }
            }
            _ if name == "wbr" => self.text("\u{200B}", style, Some(n)),
            // A broken image with `alt` text is its text, in a box of its own if it has a size.
            role if replaced && broken_alt(doc, self.images, n).is_some() => {
                let text = broken_alt(doc, self.images, n).unwrap_or_default();
                let sized = !matches!(style.reset.width, SizeC::Auto) && !matches!(style.reset.height, SizeC::Auto);
                let role = if role == Role::Inline && sized { Role::Atomic } else { role };
                self.generate(Source::Element(n), style, role, false, Next::Text(text));
            }
            // A form control paints a value or a label inside its box; a broken image its alt text.
            role if replaced => {
                let text = control_text(doc, n);
                let next = text.as_ref().map_or(Next::Done, |(t, _)| Next::Text(t.clone()));
                let open = self.frames.len();
                self.generate(Source::Element(n), style, role, true, next);
                // A placeholder is painted in its own `::placeholder` style.
                if let Some((_, true)) = text {
                    let ph = self.styles.placeholder(n);
                    if let (Some(frame), Some(ph)) = (self.frames.get_mut(open), ph) {
                        frame.style = ph;
                    }
                }
            }
            role => self.generate(Source::Element(n), style, role, false, Next::Before),
        }
    }

    fn pseudo(&mut self, source: Source, style: &'a ComputedStyle) {
        let ContentC::Items(items) = &style.reset.content else { return };
        let mut text = String::new();
        let only_text = items.iter().all(|part| match part.text() {
            Some(t) => {
                text.push_str(t);
                true
            }
            None => false,
        });
        let next = if only_text { Next::Text(text) } else { Next::Parts(items.iter().cloned().collect()) };
        let role = role(style);
        if role == Role::Contents {
            if let Source::Before(n) | Source::After(n) = source {
                self.push_frame(n, style, FrameKind::Contents, next);
            }
            return;
        }
        self.generate(source, style, role, false, next);
    }

    /// The picture at `url` in the `content` of the pseudo-element being visited: an anonymous replaced box in the
    /// picture's own size.
    fn picture(&mut self, url: &Arc<str>) {
        let (natural_w, natural_h, image) = match self.images.contents.get(url) {
            Some(&ImageState::Ready { ref key, width, height, density }) => {
                let d = if density.is_finite() && density > 0.0 { density } else { 1.0 };
                (width as f32 / d, height as f32 / d, Some(key.clone()))
            }
            _ => (0.0, 0.0, None),
        };
        let ratio = (natural_w > 0.0 && natural_h > 0.0).then(|| natural_w / natural_h);
        let Some(style) = self.frames.last().map(|f| self.anon_style(f.style)) else { return };
        let Some(c) = self.containers.last() else { return };
        let item = c.open.is_empty() && matches!(self.tree.get(c.id).style.reset.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
        if item {
            self.split_for_block();
        }
        let level = if item { Level::Block } else { Level::Atomic };
        let id = self.new_box(Source::Anonymous, BoxKind::Replaced { natural_w, natural_h, ratio, image }, level, style);
        self.tree.boxes[id.0 as usize].item = item;
        if let Some(c) = self.containers.last_mut() {
            if item { c.blocks.push(id) } else { c.ifc.atomic(id, false) }
        }
    }

    /// Creates what an element or pseudo-element with `role` generates and, unless it is
    /// replaced, starts visiting its content `next`.
    fn generate(&mut self, source: Source, style: &'a ComputedStyle, mut role: Role, replaced: bool, next: Next) {
        let (Source::Element(n) | Source::Before(n) | Source::After(n)) = source else { return };
        if replaced && role == Role::Inline {
            role = Role::Atomic;
        }
        // Replaced elements and buttons are no parts of a table, whatever their `display` says (CSS Tables 3 §2).
        let button = || matches!(source, Source::Element(_)) && self.doc.local_name(n) == Some("button");
        if role == Role::Block && is_table_part(style.reset.display) && (replaced || button()) {
            role = Role::Atomic;
        }
        // The children of a flex container are blockified: they are its items.
        let in_flex = self.containers.last().is_some_and(|c| {
            c.open.is_empty()
                && matches!(self.tree.get(c.id).style.reset.display, nexus_css::Display::Flex | nexus_css::Display::InlineFlex | nexus_css::Display::Grid | nexus_css::Display::InlineGrid)
        });
        let mut item = false;
        if in_flex && matches!(role, Role::Inline | Role::Atomic | Role::Float | Role::Block) {
            role = Role::Block;
            item = true;
        }
        // A part of a table may get a cell, a row and a table made around it.
        let levels = if is_table_part(style.reset.display) { 4 } else { 1 };
        let depth = self.containers.last().map_or(0, |c| c.depth + c.open.len() as u32) + levels;
        if depth >= MAX_DEPTH {
            if !replaced {
                self.push_frame(n, style, FrameKind::Contents, next);
            }
            return;
        }
        let level = match role {
            Role::Inline => Level::Atomic,
            Role::Block => Level::Block,
            Role::Atomic => Level::Atomic,
            Role::Float => Level::Float,
            Role::OutOfFlow => Level::OutOfFlow,
            Role::Skip | Role::Contents => return,
        };
        if role == Role::Inline {
            let kind = match self.inline_box(style, source) {
                Some(b) => {
                    if let Some(c) = self.containers.last_mut() {
                        c.ifc.open(b);
                        c.open.push(b);
                    }
                    FrameKind::Inline
                }
                None => FrameKind::Contents,
            };
            self.push_frame(n, style, kind, next);
            return;
        }
        if level == Level::Block {
            self.split_for_block();
        }
        // A replaced element with text of its own (a form control) gets an inline context for it.
        let container = !replaced || matches!(next, Next::Text(_));
        let main = matches!(source, Source::Element(_));
        let number = (container && main && style.reset.display == Display::ListItem).then(|| self.number(n));
        if main && let Some(id) = self.take_over(n, style, level, item, depth, number) {
            self.place(id, level);
            return;
        }
        let kind = if replaced {
            let (_, metrics) = self.cache.get(self.fonts, &style.inherited);
            let state = self.images.get(&n).filter(|_| matches!(self.doc.local_name(n), Some("img" | "svg" | "video" | "canvas")));
            let (natural_w, natural_h, ratio) = natural_size(self.doc, n, style, &metrics, self.fonts, state);
            let image = match state {
                Some(ImageState::Ready { key, .. }) => Some(key.clone()),
                _ => None,
            };
            BoxKind::Replaced { natural_w, natural_h, ratio, image }
        } else {
            BoxKind::Flow
        };
        let id = self.new_box(source, kind, level, style.clone());
        let span = &mut self.tree.spans[id.0 as usize];
        (span.depth, span.number) = (depth, number);
        let made = &mut self.tree.boxes[id.0 as usize];
        made.item = item;
        if matches!(source, Source::Element(_)) {
            made.control = match self.doc.local_name(n) {
                Some("button") if !replaced => Control::Button,
                Some("input") if replaced => match self.doc.attr(n, "type").unwrap_or("").to_ascii_lowercase().as_str() {
                    "checkbox" | "radio" | "range" | "color" | "image" => Control::None,
                    _ => Control::Line,
                },
                Some("select") if replaced => Control::Select,
                _ => Control::None,
            };
        }
        self.place(id, level);
        if container {
            self.push_container(id, n, style, depth, next);
        }
    }

    /// Box `id` comes next in the innermost container.
    fn place(&mut self, id: BoxId, level: Level) {
        if let Some(c) = self.containers.last_mut() {
            match level {
                Level::Block => c.blocks.push(id),
                Level::OutOfFlow if c.ifc.is_empty() && c.open.is_empty() => c.blocks.push(id),
                Level::OutOfFlow => c.ifc.out_of_flow(id),
                _ => c.ifc.atomic(id, level == Level::Float),
            }
        }
    }

    /// The box that element `n` had in the tree before with all that is in it, if it would be made the same again.
    fn take_over(&mut self, n: NodeId, style: &ComputedStyle, level: Level, item: bool, depth: u32, number: Option<i64>) -> Option<BoxId> {
        let (before, path) = self.before.as_mut()?;
        if path.contains(&n) {
            return None;
        }
        // The layout gives the parts of a table with collapsed borders other styles.
        if is_table_part(style.reset.display) {
            let mut around = self.containers.iter().rev().map(|c| &self.tree.get(c.id).style);
            if around.find(|s| !is_table_part(s.reset.display)).is_none_or(|s| s.inherited.border_collapse == nexus_css::BorderCollapse::Collapse) {
                return None;
            }
        }
        before.take_over(&mut self.tree, n, level, item, depth, number)
    }

    /// Ends the inline content before a block-level box; the open inline boxes continue in
    /// the inline content after it.
    fn split_for_block(&mut self) {
        let Some(c) = self.containers.last_mut() else { return };
        let ifc = std::mem::replace(&mut c.ifc, IfcBuilder::continuing(c.open.last().copied()));
        let owner = c.id;
        if let Some(inline) = self.finish_ifc(ifc, owner) {
            let anon = self.anon_box(owner, inline);
            if let Some(c) = self.containers.last_mut() {
                self.tree.inlines[inline as usize].first_line = c.blocks.is_empty();
                c.blocks.push(anon);
            }
        }
    }

    /// A new inline box in the innermost container, inside its innermost open inline box.
    fn inline_box(&mut self, style: &ComputedStyle, source: Source) -> Option<u32> {
        let c = self.containers.last()?;
        let parent = c.open.last().copied();
        let (_, metrics) = self.cache.get(self.fonts, &style.inherited);
        let (parent_base, parent_metrics) = match parent.and_then(|p| self.tree.inline_boxes.get(p as usize)) {
            Some(p) => (p.base, p.metrics),
            None => {
                let owner = self.tree.get(c.id).style.inherited.clone();
                (Some(0.0), self.cache.get(self.fonts, &owner).1)
            }
        };
        // Like the line layout aligns it: the shift from the parent's baseline depends only
        // on styles, unless a box is aligned with the line's top or bottom.
        let va = style.reset.vertical_align;
        let base = parent_base.filter(|_| !matches!(va, VerticalAlignC::Top | VerticalAlignC::Bottom)).map(|pb| {
            let (above, below) = half_leading(&metrics);
            clamp_len(pb + baseline_shift(va, above, below, metrics.line_height, &parent_metrics))
        });
        let culled = base.is_some() && !decorated(style);
        self.tree.inline_boxes.push(InlineBox { style: style.clone(), source, metrics, parent, base, culled });
        Some(self.tree.inline_boxes.len() as u32 - 1)
    }

    fn push_frame(&mut self, n: NodeId, style: &'a ComputedStyle, kind: FrameKind, next: Next) {
        let list_owner = matches!(next, Next::Before) && LIST_OWNERS.contains(&self.doc.local_name(n).unwrap_or(""));
        if list_owner {
            self.owners.push(n);
        }
        self.frames.push(Frame { node: n, style, kind, next, list_owner });
    }

    fn push_container(&mut self, id: BoxId, n: NodeId, style: &'a ComputedStyle, depth: u32, next: Next) {
        let mut ifc = IfcBuilder::new();
        if let Some(number) = self.tree.spans[id.0 as usize].number {
            self.list_marker(id, n, style, number, &mut ifc);
        }
        self.containers.push(Container { id, depth, blocks: Vec::new(), ifc, open: Vec::new() });
        self.push_frame(n, style, FrameKind::Container, next);
    }

    /// The number of list item `n`, the next one in the innermost container.
    fn number(&mut self, n: NodeId) -> i64 {
        let doc = self.doc;
        let owner = match self.owners.last() {
            Some(&o) if doc.local_name(n) == Some("li") => Some(o),
            _ => doc.parent_element(n),
        };
        let Some(owner) = owner else { return 1 };
        // What is between the list and the item is not the same if the items before it are not.
        for c in self.containers.iter().rev() {
            if matches!(self.tree.get(c.id).source, Source::Element(m) if doc.is_inclusive_descendant(owner, m)) {
                break;
            }
            self.tree.spans[c.id.0 as usize].numbered = true;
        }
        self.counters.value(doc, owner, n)
    }

    /// Creates the marker of list item `n` with number `value`: text at the start of `ifc` when
    /// inside, a marker box of box `id` when outside.
    fn list_marker(&mut self, id: BoxId, n: NodeId, style: &ComputedStyle, value: i64, ifc: &mut IfcBuilder) {
        let Some(text) = marker_text(style.inherited.list_style_type, value) else { return };
        let (_, metrics) = self.cache.get(self.fonts, &style.inherited);
        if style.inherited.list_style_position == ListStylePosition::Inside {
            ifc.node = Some(n);
            ifc.marker(&text, style, metrics);
            return;
        }
        let marker_style = self.pre_style(style);
        let mut marker_ifc = IfcBuilder::new();
        marker_ifc.marker(&text, &marker_style, metrics);
        let marker = self.new_box(Source::Marker(n), BoxKind::Flow, Level::Marker, marker_style);
        if let Some(mut content) = marker_ifc.finish(metrics) {
            content.shape(self.fonts, &mut self.cache);
            self.tree.inlines.push(content);
            self.tree.get_mut(marker).children = Children::Inline(self.tree.inlines.len() as u32 - 1);
        }
        self.tree.get_mut(id).marker = Some(marker);
    }

    fn text(&mut self, s: &str, style: &ComputedStyle, node: Option<NodeId>) {
        let (_, metrics) = self.cache.get(self.fonts, &style.inherited);
        if let Some(c) = self.containers.last_mut() {
            c.ifc.node = node;
            c.ifc.text(s, style, metrics);
        }
    }

    fn end(&mut self) {
        let Some(frame) = self.frames.pop() else { return };
        if frame.list_owner {
            self.owners.pop();
        }
        match frame.kind {
            FrameKind::Contents => {}
            FrameKind::Inline => {
                if let Some(c) = self.containers.last_mut()
                    && let Some(b) = c.open.pop()
                {
                    c.ifc.close(b);
                }
            }
            FrameKind::Container => self.finish_container(),
        }
    }

    fn finish_container(&mut self) {
        let Some(mut c) = self.containers.pop() else { return };
        let ifc = std::mem::replace(&mut c.ifc, IfcBuilder::new());
        let inline = self.finish_ifc(ifc, c.id);
        // Text alone in a flex or grid container is an item too.
        let items = {
            let b = self.tree.get(c.id);
            matches!(b.style.reset.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid) && matches!(b.kind, BoxKind::Flow)
        };
        let children = if c.blocks.is_empty() && !items {
            inline.map_or(Children::Empty, Children::Inline)
        } else {
            if let Some(inline) = inline {
                let anon = self.anon_box(c.id, inline);
                self.tree.inlines[inline as usize].first_line = c.blocks.is_empty();
                c.blocks.push(anon);
            }
            if c.blocks.is_empty() { Children::Empty } else { Children::Blocks(c.blocks) }
        };
        let children = self.complete_table(c.id, children);
        self.tree.get_mut(c.id).children = children;
        self.tree.spans[c.id.0 as usize].end = self.tree.counts();
    }

    /// The part of a table that box `id` is, or `Block`: what floats, is positioned or is a flex item is no part.
    fn table_part(&self, id: BoxId) -> Display {
        let b = self.tree.get(id);
        let d = b.style.reset.display;
        if is_table_part(d) && b.level == Level::Block && !b.item && matches!(b.kind, BoxKind::Flow) { d } else { Display::Block }
    }

    /// The `children` of box `id` with the anonymous boxes that are missing between a table and its cells
    /// (CSS 2.1 §17.2.1).
    fn complete_table(&mut self, id: BoxId, children: Children) -> Children {
        let b = self.tree.get(id);
        let display = match b.style.reset.display {
            _ if !matches!(b.kind, BoxKind::Flow) => return children,
            // Their children are items.
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid => return children,
            d @ (Display::Table | Display::InlineTable) => d,
            _ => self.table_part(id),
        };
        let is_row = |d: Display| d == Display::TableRow;
        let is_group = |d: Display| matches!(d, Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup);
        // Which children stay as they are, and what is made for the others.
        type Fits = fn(Display) -> bool;
        let (fits, wrapper): (Fits, Display) = match display {
            Display::Table | Display::InlineTable => (|d| is_table_part(d) && d != Display::TableCell, Display::TableRow),
            d if is_group(d) => (is_row, Display::TableRow),
            d if is_row(d) => (|d| d == Display::TableCell, Display::TableCell),
            _ => (|d| !is_table_part(d), Display::Table),
        };
        let list = match children {
            Children::Blocks(list) => list,
            Children::Inline(inline) if wrapper != Display::Table => vec![self.anon_box(id, inline)],
            children => return children,
        };
        if list.iter().all(|&c| fits(self.table_part(c))) {
            return Children::Blocks(list);
        }
        let mut out = Vec::with_capacity(list.len());
        let mut run = Vec::new();
        for c in list {
            if fits(self.table_part(c)) {
                if !run.is_empty() {
                    out.push(self.table_wrapper(id, wrapper, std::mem::take(&mut run)));
                }
                out.push(c);
            } else {
                run.push(c);
            }
        }
        if !run.is_empty() {
            out.push(self.table_wrapper(id, wrapper, run));
        }
        Children::Blocks(out)
    }

    /// An anonymous `display` box in `parent` around `boxes`.
    fn table_wrapper(&mut self, parent: BoxId, display: Display, boxes: Vec<BoxId>) -> BoxId {
        let mut style = self.anon_style(&self.tree.get(parent).style);
        let k = match display {
            Display::TableCell => 0,
            Display::TableRow => 1,
            _ => 2,
        };
        style.reset = self.anon_table[k].get_or_insert_with(|| Arc::new(ResetStyle { display, ..(*self.anon).clone() })).clone();
        let id = self.new_box(Source::Anonymous, BoxKind::Flow, Level::Block, style);
        let children = self.complete_table(id, Children::Blocks(boxes));
        self.tree.get_mut(id).children = children;
        id
    }

    /// Shapes what [`Builder::finish_ifc`] left.
    fn shape_rest(&mut self) {
        let unshaped = std::mem::take(&mut self.unshaped);
        let mut rest = &unshaped[..];
        while !rest.is_empty() {
            let (mut texts, mut ends, mut bytes) = (Vec::new(), Vec::new(), 0);
            for &i in rest {
                if bytes > 500_000 {
                    break;
                }
                bytes += self.tree.inlines[i as usize].text.len();
                self.tree.inlines[i as usize].texts(self.fonts, &mut self.cache, &mut texts);
                ends.push(texts.len());
            }
            let ready = self.fonts.prepare(&texts);
            // One at least, or a very long one would never have its turn.
            let (now, later) = rest.split_at(ends.iter().take_while(|&&end| end <= ready).count().max(1));
            for &i in now {
                self.tree.inlines[i as usize].shape(self.fonts, &mut self.cache);
            }
            rest = later;
        }
    }

    /// Makes the formatting context of box `owner`; its index in `tree.inlines`.
    fn finish_ifc(&mut self, ifc: IfcBuilder, owner: BoxId) -> Option<u32> {
        let inherited = self.tree.get(owner).style.inherited.clone();
        let node = match self.tree.get(owner).source {
            Source::Element(n) => Some(n),
            _ => None,
        };
        let (_, strut) = self.cache.get(self.fonts, &inherited);
        let mut content = ifc.finish(strut)?;
        let owner_style = &self.tree.get(owner).style;
        let r = &owner_style.reset;
        let cut = r.line_clamp > 0 || (r.text_overflow == nexus_css::TextOverflow::Ellipsis
            && r.overflow_x != nexus_css::Overflow::Visible
            && !matches!(r.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
            && inherited.white_space == WhiteSpace::Nowrap);
        // A hyphen and an ellipsis come after the glyphs of the text; other texts can wait for each other.
        if !cut && !content.text.contains('\u{AD}') {
            self.unshaped.push(self.tree.inlines.len() as u32);
            self.tree.inlines.push(content);
            return Some(self.tree.inlines.len() as u32 - 1);
        }
        content.shape(self.fonts, &mut self.cache);
        // A soft hyphen is invisible; a line that breaks there gets a shaped hyphen at its end.
        if content.text.contains('\u{AD}') {
            let (group, _) = self.cache.get(self.fonts, &inherited);
            let shape = crate::text::shape_style(&inherited, group);
            let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
            self.fonts.shape("\u{2010}", content.text.len() as u32, &shape, &mut runs, &mut glyphs);
            if let Some(run) = runs.pop() {
                let first = content.glyphs.len() as u32;
                content.glyphs.extend(glyphs);
                let mut run = run;
                run.glyphs = first..content.glyphs.len() as u32;
                let ri = content.runs.len() as u32;
                content.runs.push(run);
                let at = content.text.len() as u32;
                let item = content.items.len() as u32;
                content.items.push(InlineItem {
                    kind: ItemKind::Text { style: owner_style.clone(), metrics: strut, runs: ri..ri + 1, node },
                    start: at,
                    end: at,
                });
                let width = clamp_len(content.glyphs[first as usize..].iter().map(|g| g.advance).sum());
                let counts = (content.items.len(), content.runs.len(), content.glyphs.len());
                content.hyphen = Some(crate::tree::Hyphen { item, glyphs: first..content.glyphs.len() as u32, metrics: strut, width, counts });
            }
        }
        if cut {
            let (group, _) = self.cache.get(self.fonts, &inherited);
            let shape = crate::text::shape_style(&inherited, group);
            let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
            self.fonts.shape("\u{2026}", content.text.len() as u32, &shape, &mut runs, &mut glyphs);
            if let Some(run) = runs.pop() {
                let width = clamp_len(glyphs.iter().map(|g| g.advance).sum());
                let counts = (content.items.len(), content.runs.len(), content.glyphs.len());
                content.ellipsis = Some(crate::tree::Ellipsis { run, glyphs, node, style: owner_style.clone(), metrics: strut, width, counts });
            }
        }
        self.tree.inlines.push(content);
        Some(self.tree.inlines.len() as u32 - 1)
    }

    fn anon_style(&self, parent: &ComputedStyle) -> ComputedStyle {
        ComputedStyle { inherited: parent.inherited.clone(), reset: self.anon.clone(), custom: None }
    }

    /// Style of an outside marker of a list item with `style`: like an anonymous box, with
    /// `white-space: pre`, so the space at the end of the marker text keeps its width.
    fn pre_style(&mut self, style: &ComputedStyle) -> ComputedStyle {
        let (_, pre) = self.pre.entry(Arc::as_ptr(&style.inherited)).or_insert_with(|| {
            let pre = InheritedStyle { white_space: WhiteSpace::Pre, ..(*style.inherited).clone() };
            (style.inherited.clone(), Arc::new(pre))
        });
        ComputedStyle { inherited: pre.clone(), reset: self.anon.clone(), custom: None }
    }

    /// An anonymous block box in `parent` holding inline content `inline`.
    fn anon_box(&mut self, parent: BoxId, inline: u32) -> BoxId {
        let style = self.anon_style(&self.tree.get(parent).style);
        let id = self.new_box(Source::Anonymous, BoxKind::Flow, Level::Block, style);
        self.tree.get_mut(id).children = Children::Inline(inline);
        id
    }

    fn new_box(&mut self, source: Source, kind: BoxKind, level: Level, style: ComputedStyle) -> BoxId {
        let start = self.tree.counts();
        let id = BoxId(start[0]);
        let children = Children::Empty;
        self.tree.spans.push(Span { start, end: [start[0] + 1, start[1], start[2]], ..Span::default() });
        self.tree.boxes.push(LayoutBox { source, kind, level, style, children, marker: None, geo: Geometry::default(), anchor: None, span: (1, 1), item: false, control: Control::None });
        if let Source::Element(n) = source {
            if self.tree.boxes[id.0 as usize].style.reset.display == nexus_css::Display::TableCell {
                let span = |name: &str, max: u32| {
                    self.doc.attr(n, name).and_then(|v| v.trim().parse::<u32>().ok()).map_or(1, |v| v.min(max))
                };
                self.tree.boxes[id.0 as usize].span = (span("colspan", 1000).max(1), span("rowspan", 65534));
            }
            self.tree.by_node.insert(n, id);
        }
        id
    }
}

/// Whether an inline box with `style` has something of its own on every line: a background,
/// borders, padding or margins.
fn decorated(style: &ComputedStyle) -> bool {
    let r = &style.reset;
    let nonzero = |lp: &LP| lp.px.0 != 0.0 || lp.pct.0 != 0.0;
    r.background_color.a != 0
        || r.border_width.iter().any(|w| w.0 != 0.0)
        || r.padding.iter().any(nonzero)
        || r.margin.iter().any(|m| matches!(m, SizeC::Lp(lp) if nonzero(lp)))
}

/// The trimmed `alt` text of `img` element `n` if its image is broken and the text is not empty.
fn broken_alt(doc: &Document, images: &ImageStates, n: NodeId) -> Option<String> {
    if doc.local_name(n) != Some("img") || images.get(&n) != Some(&ImageState::Broken) {
        return None;
    }
    let alt = doc.attr(n, "alt")?.trim();
    (!alt.is_empty()).then(|| alt.to_owned())
}

/// A `details` element without `open`.
fn closed_details(doc: &Document, n: NodeId) -> bool {
    doc.local_name(n) == Some("details") && doc.attr(n, "open").is_none()
}

/// The first child node that is built: for a closed `details` its first `summary` child, if any.
fn first_child(doc: &Document, flat: &Flat<'_>, n: NodeId) -> Option<NodeId> {
    let first = flat.first_child(n);
    if !closed_details(doc, n) {
        return first;
    }
    let mut c = first;
    while let Some(id) = c {
        if doc.local_name(id) == Some("summary") {
            return Some(id);
        }
        c = flat.next_sibling(id);
    }
    None
}

/// The next thing `frame` visits.
fn advance<'a>(frame: &mut Frame<'a>, doc: &Document, flat: &Flat<'_>, styles: &'a StyleMap) -> Step<'a> {
    loop {
        match std::mem::replace(&mut frame.next, Next::Done) {
            Next::Before => {
                frame.next = Next::Child(first_child(doc, flat, frame.node));
                if let Some(style) = styles.before(frame.node) {
                    return Step::Pseudo(Source::Before(frame.node), style);
                }
            }
            Next::Child(Some(child)) => {
                // A closed `details` builds only its first `summary`.
                let more = if closed_details(doc, frame.node) { None } else { flat.next_sibling(child) };
                frame.next = Next::Child(more);
                return Step::Node(child);
            }
            Next::Child(None) => {
                if let Some(style) = styles.after(frame.node) {
                    return Step::Pseudo(Source::After(frame.node), style);
                }
            }
            Next::Text(text) => return Step::Text(text),
            Next::Parts(mut parts) => {
                let Some(part) = parts.pop_front() else { return Step::End };
                frame.next = Next::Parts(parts);
                return match part {
                    ContentPart::Text(text) | ContentPart::Counter { text, .. } => Step::Text(text.to_string()),
                    ContentPart::Image(url) => Step::Picture(url),
                };
            }
            Next::Done => return Step::End,
        }
    }
}

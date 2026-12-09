//! Text dumps of the box tree for tests and `nexus-shot`.

use std::collections::HashMap;
use std::fmt::Write;

use nexus_dom::{Document, NodeId};

use crate::text::clamp_len;
use crate::tree::{BoxKind, BoxTree, Children, FragKind, ItemKind, LayoutBox, Level, Rect, Source};

impl BoxTree {
    /// The boxes from the main box of `node` down: one line per box, indented two spaces
    /// per level; empty if `node` has no box. See the M3 plan for the format.
    pub fn dump_boxes(&self, doc: &Document, node: NodeId) -> String {
        self.dump_tree(doc, node, false)
    }

    /// Like [`BoxTree::dump_boxes`], with each box's border box (` x,y wxh`) after its name.
    pub fn dump(&self, doc: &Document, node: NodeId) -> String {
        self.dump_tree(doc, node, true)
    }

    /// Border boxes of all elements with a box of their own, and of inline elements: the
    /// union of the border boxes of their parts on all lines.
    pub fn element_rects(&self) -> HashMap<NodeId, Rect> {
        let mut rects: HashMap<NodeId, Rect> =
            self.by_node.iter().map(|(&node, &id)| (node, self.get(id).geo.border_box())).collect();
        let mut add = |b: u32, r: Rect| {
            if let Some(Source::Element(n)) = self.inline_boxes.get(b as usize).map(|b| b.source) {
                rects.entry(n).and_modify(|u| *u = union(*u, r)).or_insert(r);
            }
        };
        for b in &self.boxes {
            let Children::Inline(i) = b.children else { continue };
            let ifc = &self.inlines[i as usize];
            let origin = b.geo.content_box();
            for f in &ifc.frags {
                if let FragKind::Box { ib: b, .. } = f.kind {
                    add(b, Rect { x: origin.x + f.x, y: origin.y + f.y, width: f.width, height: f.height });
                }
            }
            // A culled box on a line it continues through spans the line, as high as its
            // font around its baseline: what its fragment would be.
            for l in &ifc.lines {
                let mut next = l.through;
                while let Some(b) = next {
                    let Some(ib) = self.inline_boxes.get(b as usize) else { break };
                    if ib.culled
                        && let Some(base) = ib.base
                    {
                        let m = ib.metrics;
                        let (x, y) = (clamp_len(l.x), clamp_len(l.baseline + (base - m.ascent)));
                        let r = Rect { x: origin.x + x, y: origin.y + y, width: l.width, height: clamp_len(m.ascent + m.descent) };
                        add(b, r);
                    }
                    next = ib.parent;
                }
            }
        }
        rects
    }

    fn dump_tree(&self, doc: &Document, node: NodeId, geometry: bool) -> String {
        let Some(start) = self.box_of(node) else { return String::new() };
        let mut out = String::new();
        let mut stack = vec![(start, 0usize)];
        while let Some((id, depth)) = stack.pop() {
            if !out.is_empty() {
                out.push('\n');
            }
            for _ in 0..depth {
                out.push_str("  ");
            }
            let b = self.get(id);
            self.box_line(doc, b, geometry, &mut out);
            let first = stack.len();
            match &b.children {
                Children::Empty => {}
                Children::Blocks(children) => stack.extend(children.iter().map(|&c| (c, depth + 1))),
                Children::Inline(i) => stack.extend(self.inlines[*i as usize].items.iter().filter_map(|item| match item.kind {
                    ItemKind::Atomic(c) | ItemKind::Float(c) | ItemKind::OutOfFlow(c) => Some((c, depth + 1)),
                    _ => None,
                })),
            }
            stack[first..].reverse();
        }
        out
    }

    fn box_line(&self, doc: &Document, b: &LayoutBox, geometry: bool, out: &mut String) {
        if b.source == Source::Anonymous {
            out.push_str("anon");
        } else {
            out.push_str(match b.level {
                Level::Block => "block",
                Level::Atomic => "atomic",
                Level::Float => "float",
                Level::OutOfFlow => "oof",
                Level::Marker => "marker",
            });
            if matches!(b.kind, BoxKind::Replaced { .. }) {
                out.push_str(" replaced");
            }
            out.push(' ');
            out.push_str(&source_name(doc, b.source));
        }
        if geometry {
            // `+ 0.0` turns -0 into 0.
            let r = b.geo.border_box();
            let _ = write!(out, " {},{} {}x{}", r.x + 0.0, r.y + 0.0, r.width + 0.0, r.height + 0.0);
        }
        if let Some(Children::Inline(i)) = b.marker.map(|m| &self.get(m).children) {
            out.push_str(" marker=\"");
            self.inline_line(doc, *i, out);
            out.push('"');
        }
        if let Children::Inline(i) = b.children {
            out.push_str(" \"");
            self.inline_line(doc, i, out);
            out.push('"');
        }
    }

    /// The inline content `i` in one line: inline boxes that continue from before a block
    /// as `[~name]`, those that continue after it as `[/name~]`.
    fn inline_line(&self, doc: &Document, i: u32, out: &mut String) {
        let ifc = &self.inlines[i as usize];
        let name = |b: u32| source_name(doc, self.inline_boxes.get(b as usize).map_or(Source::Anonymous, |b| b.source));
        let mut open = self.chain(ifc.carried);
        for &b in &open {
            out.push_str("[~");
            out.push_str(&name(b));
            out.push(']');
        }
        for item in &ifc.items {
            match &item.kind {
                ItemKind::Text { .. } => {
                    for c in ifc.text[item.start as usize..item.end as usize].chars() {
                        match c {
                            '\u{200B}' => out.push_str("\\u{200b}"),
                            '\u{AD}' => out.push_str("\\u{ad}"),
                            c => out.push(c),
                        }
                    }
                }
                ItemKind::Open(b) => {
                    out.push('[');
                    out.push_str(&name(*b));
                    out.push(']');
                    open.push(*b);
                }
                ItemKind::Close(b) => {
                    out.push_str("[/");
                    out.push_str(&name(*b));
                    out.push(']');
                    open.pop();
                }
                ItemKind::Atomic(c) | ItemKind::Float(c) => {
                    out.push('<');
                    out.push_str(&source_name(doc, self.get(*c).source));
                    out.push('>');
                }
                ItemKind::OutOfFlow(c) => {
                    out.push_str("<oof ");
                    out.push_str(&source_name(doc, self.get(*c).source));
                    out.push('>');
                }
                ItemKind::Break(_) => out.push('⏎'),
            }
        }
        for &b in open.iter().rev() {
            out.push_str("[/");
            out.push_str(&name(b));
            out.push_str("~]");
        }
    }
}

/// Tag name of what generated a box, with `::before`, `::after` or `::marker`.
fn source_name(doc: &Document, source: Source) -> String {
    let tag = |n: NodeId| doc.local_name(n).unwrap_or("?").to_owned();
    match source {
        Source::Element(n) => tag(n),
        Source::Before(n) => tag(n) + "::before",
        Source::After(n) => tag(n) + "::after",
        Source::Marker(n) => tag(n) + "::marker",
        Source::Anonymous => "anon".to_owned(),
    }
}

/// The smallest rectangle around `a` and `b`.
fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    Rect { x, y, width: right - x, height: bottom - y }
}

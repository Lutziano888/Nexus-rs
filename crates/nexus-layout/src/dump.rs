//! Text dumps of the box tree for tests and `nexus-shot`.

use std::collections::HashMap;
use std::fmt::Write;

use nexus_dom::{Document, NodeId};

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
    /// union of the border boxes of their fragments.
    pub fn element_rects(&self) -> HashMap<NodeId, Rect> {
        let mut rects: HashMap<NodeId, Rect> =
            self.by_node.iter().map(|(&node, &id)| (node, self.get(id).geo.border_box())).collect();
        for b in &self.boxes {
            let Children::Inline(i) = b.children else { continue };
            let ifc = &self.inlines[i as usize];
            let origin = b.geo.content_box();
            for f in &ifc.frags {
                let FragKind::Box { item } = f.kind else { continue };
                let Some(ItemKind::Open { source: Source::Element(n), .. }) = ifc.items.get(item as usize).map(|i| &i.kind)
                else {
                    continue;
                };
                let r = Rect { x: origin.x + f.x, y: origin.y + f.y, width: f.width, height: f.height };
                rects.entry(*n).and_modify(|u| *u = union(*u, r)).or_insert(r);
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
                    ItemKind::Atomic(c) | ItemKind::OutOfFlow(c) => Some((c, depth + 1)),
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

    fn inline_line(&self, doc: &Document, i: u32, out: &mut String) {
        let ifc = &self.inlines[i as usize];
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
                ItemKind::Open { source, cont, .. } => {
                    out.push_str(if *cont { "[~" } else { "[" });
                    out.push_str(&source_name(doc, *source));
                    out.push(']');
                }
                ItemKind::Close { open, cont } => {
                    let source = match ifc.items.get(*open as usize).map(|o| &o.kind) {
                        Some(ItemKind::Open { source, .. }) => *source,
                        _ => Source::Anonymous,
                    };
                    out.push_str("[/");
                    out.push_str(&source_name(doc, source));
                    out.push_str(if *cont { "~]" } else { "]" });
                }
                ItemKind::Atomic(c) => {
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

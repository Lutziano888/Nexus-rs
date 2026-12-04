//! Text dump of a document, one line per node (used by tests and `nexus-shot --dump`).

use std::fmt::Write;

use crate::arena::{Document, NodeData, NodeId};

impl Document {
    /// Renders the tree with two spaces of indentation per level. Iterative, so
    /// arbitrarily deep documents cannot overflow the stack.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        let mut stack: Vec<(NodeId, usize)> = vec![(self.root(), 0)];
        let mut kids: Vec<NodeId> = Vec::new();
        while let Some((id, depth)) = stack.pop() {
            if !out.is_empty() {
                out.push('\n');
            }
            for _ in 0..depth {
                out.push_str("  ");
            }
            self.dump_line(id, &mut out);
            kids.clear();
            kids.extend(self.children(id));
            stack.extend(kids.iter().rev().map(|&c| (c, depth + 1)));
        }
        out
    }

    fn dump_line(&self, id: NodeId, out: &mut String) {
        match &self.node(id).data {
            NodeData::Document => out.push_str("#document"),
            NodeData::Doctype { name } => {
                let _ = write!(out, "<!DOCTYPE {name}>");
            }
            NodeData::Element(e) => {
                let _ = write!(out, "<{}", e.name.local);
                for a in &e.attrs {
                    let _ = write!(out, " {}=\"{}\"", a.name.local, a.value);
                }
                out.push('>');
            }
            NodeData::Text(t) => {
                out.push('"');
                for ch in t.chars() {
                    match ch {
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            NodeData::Comment(c) => {
                let _ = write!(out, "<!--{c}-->");
            }
        }
    }
}

//! Fragment parsing, HTML serialization and node copying for script-driven DOM changes.

use html5ever::tendril::TendrilSink;
use html5ever::{ns, LocalName, QualName};

use crate::arena::{Document, ElementData, NodeData, NodeId};
use crate::sink::DomSink;

/// Parses `html` as the content of a `context` element (e.g. `div`). The fragment's nodes are the children of the
/// first element child of the returned document's root.
pub fn parse_fragment(html: &str, context: &str) -> Document {
    let opts = html5ever::ParseOpts {
        tree_builder: html5ever::tree_builder::TreeBuilderOpts { scripting_enabled: false, ..Default::default() },
        ..Default::default()
    };
    let name = QualName::new(None, ns!(html), LocalName::from(context));
    html5ever::parse_fragment(DomSink::default(), opts, name, Vec::new(), false).one(html)
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];
const RAW: &[&str] = &["script", "style", "xmp", "iframe", "noembed", "noframes", "plaintext"];

fn escape(s: &str, attr: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attr => out.push_str("&quot;"),
            '<' if !attr => out.push_str("&lt;"),
            '>' if !attr => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

fn copy_data(d: &NodeData) -> NodeData {
    match d {
        NodeData::Document => NodeData::Document,
        NodeData::Doctype { name } => NodeData::Doctype { name: name.clone() },
        NodeData::Text(t) => NodeData::Text(t.clone()),
        NodeData::Comment(t) => NodeData::Comment(t.clone()),
        NodeData::Element(e) => NodeData::Element(Box::new(ElementData {
            name: e.name.clone(),
            attrs: e.attrs.iter().map(|a| crate::arena::Attr { name: a.name.clone(), value: a.value.clone() }).collect(),
            template_contents: None,
        })),
    }
}

impl Document {
    /// Serializes the children of `id` (the `innerHTML`).
    pub fn inner_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        let raw = self.element(id).is_some_and(|e| RAW.contains(&&*e.name.local));
        for c in self.held(id).chain(self.children(id)) {
            self.serialize(c, raw, &|_| None, &mut out);
        }
        out
    }

    /// The nodes in the content of a `<template>`.
    fn held(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.element(id).and_then(|e| e.template_contents).into_iter().flat_map(|c| self.children(c))
    }

    /// Serializes `id` itself (the `outerHTML`).
    pub fn outer_html(&self, id: NodeId) -> String {
        self.outer_html_styled(id, &|_| None)
    }

    /// Like [`Document::outer_html`], with the declarations `style` gives for an element at the end of its `style`
    /// attribute.
    pub fn outer_html_styled(&self, id: NodeId, style: &dyn Fn(NodeId) -> Option<String>) -> String {
        let mut out = String::new();
        self.serialize(id, false, style, &mut out);
        out
    }

    fn serialize(&self, id: NodeId, raw_parent: bool, style: &dyn Fn(NodeId) -> Option<String>, out: &mut String) {
        match &self.node(id).data {
            NodeData::Text(t) if raw_parent => out.push_str(t),
            NodeData::Text(t) => escape(t, false, out),
            NodeData::Comment(t) => {
                out.push_str("<!--");
                out.push_str(t);
                out.push_str("-->");
            }
            NodeData::Doctype { name } => {
                out.push_str("<!DOCTYPE ");
                out.push_str(name);
                out.push('>');
            }
            NodeData::Document => {
                for c in self.children(id) {
                    self.serialize(c, false, style, out);
                }
            }
            NodeData::Element(e) => {
                let tag = &*e.name.local;
                out.push('<');
                out.push_str(tag);
                let mut more = style(id);
                for a in &e.attrs {
                    out.push(' ');
                    out.push_str(&a.name.local);
                    out.push_str("=\"");
                    escape(&a.value, true, out);
                    if &*a.name.local == "style"
                        && let Some(more) = more.take()
                    {
                        out.push(';');
                        escape(&more, true, out);
                    }
                    out.push('"');
                }
                if let Some(more) = more {
                    out.push_str(" style=\"");
                    escape(&more, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&tag) {
                    return;
                }
                let raw = RAW.contains(&tag);
                for c in self.held(id).chain(self.children(id)) {
                    self.serialize(c, raw, style, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }

    /// Copies `id` (and its subtree when `deep`) into a new detached node of this document.
    pub fn clone_node(&mut self, id: NodeId, deep: bool) -> NodeId {
        let copy = self.create(copy_data(&self.node(id).data));
        // The not yet adopted content of a `<template>` (see the scripting layer's `template.content`) goes along.
        if deep && let Some(c) = self.element(id).and_then(|e| e.template_contents) {
            let new = self.create(NodeData::Document);
            let kids: Vec<NodeId> = self.children(c).collect();
            for k in kids {
                let k2 = self.clone_node(k, true);
                self.append(new, k2);
            }
            if let Some(NodeData::Element(e)) = Some(self.node_data_mut(copy)) {
                e.template_contents = Some(new);
            }
        }
        if deep {
            let kids: Vec<NodeId> = self.children(id).collect();
            for k in kids {
                let c = self.clone_node(k, true);
                self.append(copy, c);
            }
        }
        copy
    }

    /// Copies the children of `from_parent` in `from` to the end of `into`.
    pub fn import_children(&mut self, from: &Document, from_parent: NodeId, into: NodeId) {
        for k in from.children(from_parent) {
            let c = self.import_node(from, k);
            self.append(into, c);
        }
    }

    /// A copy of `id` of the document `from` with all that is below it, attached to nothing yet.
    pub fn import_node(&mut self, from: &Document, id: NodeId) -> NodeId {
        let copy = self.create(copy_data(&from.node(id).data));
        if let Some(c) = from.element(id).and_then(|e| e.template_contents) {
            let new = self.create(NodeData::Document);
            self.import_children(from, c, new);
            if let Some(NodeData::Element(e)) = Some(self.node_data_mut(copy)) {
                e.template_contents = Some(new);
            }
        }
        self.import_children(from, id, copy);
        copy
    }
}

impl Document {
    /// Makes what the page's HTML says about shadow trees (`<template shadowrootmode>`) true: the template goes, what is
    /// in it is the shadow tree of its parent. Returns how many there were.
    pub fn adopt_shadow_roots(&mut self) -> usize {
        let mut count = 0;
        let mut todo = vec![self.root()];
        while let Some(from) = todo.pop() {
            let found: Vec<(NodeId, NodeId, NodeId)> = self
                .descendants(from)
                .filter_map(|t| {
                    let e = self.element(t).filter(|e| &*e.name.local == "template")?;
                    let mode = self.attr(t, "shadowrootmode")?;
                    let host = self.node(t).parent.filter(|&p| self.element(p).is_some())?;
                    (mode.eq_ignore_ascii_case("open") || mode.eq_ignore_ascii_case("closed")).then_some((host, t, e.template_contents?))
                })
                .collect();
            for (host, template, root) in found {
                // The first one counts; any other stays a template.
                if self.shadow_root(host).is_some() {
                    continue;
                }
                self.detach(template);
                self.attach_shadow(host, root);
                self.declare_shadow(host, template);
                todo.push(root);
                count += 1;
            }
        }
        count
    }
}

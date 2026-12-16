//! Arena DOM: every node lives in one `Vec<Node>`, linked by 4-byte `NodeId`s.

use std::num::NonZeroU32;

use html5ever::tree_builder::QuirksMode;
use html5ever::{ns, LocalName, QualName};

/// Handle to a node in a [`Document`]: index + 1, so `Option<NodeId>` is 4 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NodeId(NonZeroU32);

impl NodeId {
    /// The id of the node at arena position `i` (the inverse of [`NodeId::index`]).
    pub fn from_index(i: usize) -> Self {
        let raw = u32::try_from(i + 1).expect("document exceeds u32::MAX nodes");
        NodeId(NonZeroU32::new(raw).expect("index + 1 is never zero"))
    }

    /// Position in the arena; use it to index side tables (styles, layout boxes).
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

/// What a node is. Elements are boxed to keep every node small.
#[derive(Debug)]
pub enum NodeData {
    Document,
    Doctype { name: String },
    Element(Box<ElementData>),
    Text(String),
    Comment(String),
}

/// One attribute with an owned value (html5ever's tendrils are not `Send`).
#[derive(Debug, Clone)]
pub struct Attr {
    pub name: QualName,
    pub value: Box<str>,
}

#[derive(Debug)]
pub struct ElementData {
    pub name: QualName,
    pub attrs: Vec<Attr>,
    /// For `<template>`: the document fragment holding its contents.
    pub template_contents: Option<NodeId>,
}

#[derive(Debug)]
pub struct Node {
    pub data: NodeData,
    pub parent: Option<NodeId>,
    pub first_child: Option<NodeId>,
    pub last_child: Option<NodeId>,
    pub prev_sibling: Option<NodeId>,
    pub next_sibling: Option<NodeId>,
}

#[derive(Debug)]
pub struct Document {
    pub quirks_mode: QuirksMode,
    nodes: Vec<Node>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// Creates a document containing only the root `Document` node.
    pub fn new() -> Self {
        let mut doc = Document { quirks_mode: QuirksMode::NoQuirks, nodes: Vec::new() };
        doc.create(NodeData::Document);
        doc
    }

    pub fn root(&self) -> NodeId {
        NodeId::from_index(0)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.index()]
    }

    pub(crate) fn node_data_mut(&mut self, id: NodeId) -> &mut NodeData {
        &mut self.node_mut(id).data
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Creates a detached node.
    pub fn create(&mut self, data: NodeData) -> NodeId {
        let id = NodeId::from_index(self.nodes.len());
        self.nodes.push(Node {
            data,
            parent: None,
            first_child: None,
            last_child: None,
            prev_sibling: None,
            next_sibling: None,
        });
        id
    }

    /// Appends `child` as last child of `parent`, detaching it first if needed.
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        let last = self.node(parent).last_child;
        {
            let c = self.node_mut(child);
            c.parent = Some(parent);
            c.prev_sibling = last;
        }
        match last {
            Some(l) => self.node_mut(l).next_sibling = Some(child),
            None => self.node_mut(parent).first_child = Some(child),
        }
        self.node_mut(parent).last_child = Some(child);
    }

    /// Inserts `new` directly before `sibling`, detaching it first if needed.
    pub fn insert_before(&mut self, sibling: NodeId, new: NodeId) {
        self.detach(new);
        let parent = self.node(sibling).parent;
        let prev = self.node(sibling).prev_sibling;
        {
            let n = self.node_mut(new);
            n.parent = parent;
            n.prev_sibling = prev;
            n.next_sibling = Some(sibling);
        }
        self.node_mut(sibling).prev_sibling = Some(new);
        match prev {
            Some(p) => self.node_mut(p).next_sibling = Some(new),
            None => {
                if let Some(p) = parent {
                    self.node_mut(p).first_child = Some(new);
                }
            }
        }
    }

    /// Sets attribute `name` of element `id` (added when missing); false when `id` is no element.
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) -> bool {
        let NodeData::Element(e) = self.node_data_mut(id) else { return false };
        match e.attrs.iter_mut().find(|a| &*a.name.local == name) {
            Some(a) => a.value = value.into(),
            None => e.attrs.push(Attr { name: QualName::new(None, ns!(), LocalName::from(name)), value: value.into() }),
        }
        true
    }

    /// Removes attribute `name` of element `id`.
    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        if let NodeData::Element(e) = self.node_data_mut(id) {
            e.attrs.retain(|a| &*a.name.local != name);
        }
    }

    /// Creates a detached HTML element.
    pub fn create_element(&mut self, local: &str) -> NodeId {
        let name = QualName::new(None, ns!(html), LocalName::from(local));
        self.create(NodeData::Element(Box::new(ElementData { name, attrs: Vec::new(), template_contents: None })))
    }

    /// Replaces the content of `id`: a text node or comment gets `text`; an element loses its children and gets
    /// one text node (none for an empty string).
    pub fn set_text_content(&mut self, id: NodeId, text: &str) {
        match self.node_data_mut(id) {
            NodeData::Text(t) | NodeData::Comment(t) => {
                *t = text.to_string();
                return;
            }
            NodeData::Element(_) | NodeData::Document => {}
            NodeData::Doctype { .. } => return,
        }
        while let Some(c) = self.node(id).first_child {
            self.detach(c);
        }
        if !text.is_empty() {
            let t = self.create(NodeData::Text(text.to_string()));
            self.append(id, t);
        }
    }

    /// Unlinks a node from its parent and siblings. Its own children stay attached.
    pub fn detach(&mut self, id: NodeId) {
        let (parent, prev, next) = {
            let n = self.node(id);
            (n.parent, n.prev_sibling, n.next_sibling)
        };
        match prev {
            Some(p) => self.node_mut(p).next_sibling = next,
            None => {
                if let Some(par) = parent {
                    self.node_mut(par).first_child = next;
                }
            }
        }
        match next {
            Some(n) => self.node_mut(n).prev_sibling = prev,
            None => {
                if let Some(par) = parent {
                    self.node_mut(par).last_child = prev;
                }
            }
        }
        let n = self.node_mut(id);
        n.parent = None;
        n.prev_sibling = None;
        n.next_sibling = None;
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.node(id).first_child, move |&c| self.node(c).next_sibling)
    }

    /// Nearest ancestor that is an element (the document root is not).
    pub fn parent_element(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).parent.filter(|&p| self.element(p).is_some())
    }

    pub fn element_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.children(id).filter(|&c| self.element(c).is_some())
    }

    pub fn element(&self, id: NodeId) -> Option<&ElementData> {
        match &self.node(id).data {
            NodeData::Element(e) => Some(e),
            _ => None,
        }
    }

    pub fn local_name(&self, id: NodeId) -> Option<&str> {
        self.element(id).map(|e| &*e.name.local)
    }

    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        self.element(id)?
            .attrs
            .iter()
            .find(|a| &*a.name.local == name)
            .map(|a| &*a.value)
    }

    /// Pre-order iteration over `id` and all its descendants, without recursion.
    pub fn descendants(&self, id: NodeId) -> Descendants<'_> {
        Descendants { doc: self, root: id, next: Some(id) }
    }

    /// First element (pre-order from the root) with the given local name.
    pub fn find_first(&self, local_name: &str) -> Option<NodeId> {
        self.descendants(self.root()).find(|&n| self.local_name(n) == Some(local_name))
    }

    /// Concatenated text of all descendant text nodes.
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        for n in self.descendants(id) {
            if let NodeData::Text(t) = &self.node(n).data {
                out.push_str(t);
            }
        }
        out
    }
}

/// Iterative pre-order traversal (no stack growth on deep trees).
pub struct Descendants<'a> {
    doc: &'a Document,
    root: NodeId,
    next: Option<NodeId>,
}

impl Iterator for Descendants<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let cur = self.next?;
        let node = self.doc.node(cur);
        self.next = if let Some(c) = node.first_child {
            Some(c)
        } else {
            let mut n = cur;
            loop {
                if n == self.root {
                    break None;
                }
                let nn = self.doc.node(n);
                if let Some(s) = nn.next_sibling {
                    break Some(s);
                }
                match nn.parent {
                    Some(p) => n = p,
                    None => break None,
                }
            }
        };
        Some(cur)
    }
}

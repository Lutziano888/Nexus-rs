//! Arena DOM: every node lives in one `Vec<Node>`, linked by 4-byte `NodeId`s.

use std::num::NonZeroU32;

use html5ever::tree_builder::QuirksMode;
use html5ever::{local_name, ns, LocalName, QualName};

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

/// Hashes a [`NodeId`]: it is a small number, no text a stranger chose, so one multiplication spreads it well enough.
#[derive(Clone, Copy, Debug, Default)]
pub struct NodeHasher(u64);

impl std::hash::Hasher for NodeHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u32(u32::from(b));
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(n)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

pub type NodeMap<V> = std::collections::HashMap<NodeId, V, std::hash::BuildHasherDefault<NodeHasher>>;
pub type NodeSet = std::collections::HashSet<NodeId, std::hash::BuildHasherDefault<NodeHasher>>;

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

impl ElementData {
    /// The value of the attribute `name`.
    #[inline]
    pub fn value_of(&self, name: &LocalName) -> Option<&str> {
        self.attrs.iter().find(|a| a.name.local == *name).map(|a| &*a.value)
    }

    /// The name as selectors ask for it: in lower case. (That of an HTML element is, only SVG has others.)
    #[inline]
    pub fn tag(&self) -> std::borrow::Cow<'_, LocalName> {
        let name = &self.name.local;
        if self.name.ns == ns!(html) || !name.bytes().any(|b| b.is_ascii_uppercase()) {
            std::borrow::Cow::Borrowed(name)
        } else {
            std::borrow::Cow::Owned(LocalName::from(name.to_ascii_lowercase()))
        }
    }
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

/// The mark of an element with the attribute `name` (see [`Document::may_have`]).
pub fn mark_of_attr(name: &LocalName) -> u64 {
    mark(name.as_bytes(), 1)
}

/// The mark of an element with the class `class`.
pub fn mark_of_class(class: &str) -> u64 {
    mark(class.as_bytes(), 2)
}

/// The mark of an element whose attribute `name` is `value`; none (0) for an attribute whose values have no marks: pages look
/// for one of many by its `data-…`.
pub fn mark_of_value(name: &LocalName, value: &str) -> u64 {
    if name.starts_with("data-") { mark(value.as_bytes(), 3) } else { 0 }
}

fn mark(word: &[u8], kind: u64) -> u64 {
    let hash = word.iter().fold(kind, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23));
    1 << (hash.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58)
}

fn marks_of(data: &NodeData) -> u64 {
    let NodeData::Element(e) = data else { return 0 };
    e.attrs.iter().fold(0, |m, a| m | mark_of_attr(&a.name.local) | mark_of_value(&a.name.local, &a.value) | if a.name.local == local_name!("class") { marks_of_classes(&a.value) } else { 0 })
}

fn marks_of_classes(value: &str) -> u64 {
    value.split_ascii_whitespace().fold(0, |m, c| m | mark_of_class(c))
}

#[derive(Debug)]
pub struct Document {
    pub quirks_mode: QuirksMode,
    nodes: Vec<Node>,
    /// For every node, see [`Document::may_have`].
    marks: Vec<u64>,
    tracking: bool,
    overflowed: bool,
    changes: Vec<Change>,
    /// Elements taken out of a tree that is itself not in the document (see [`Document::take_loose`]).
    loose: Vec<NodeId>,
    /// The nodes that came into the document since the changes are listed, with the place of that in `changes`.
    fresh: NodeMap<u32>,
    /// The nodes that a listed [`Change::Removed`] names as the sibling after.
    after_gap: NodeSet,
    /// Goes up with every change of a link between nodes.
    tree_version: u64,
    /// Goes up with every change of an `id` or `name` attribute.
    name_version: u64,
    /// Every `id` and `name` an element was ever given (see [`Document::ever_named`]).
    names: std::collections::HashSet<Box<str>>,
    /// See [`Document::class_version`].
    class_version: u64,
    /// Every `<iframe>` ever made here, in the document or not.
    frames: Vec<NodeId>,
    /// Goes up when one of them may show something else.
    frames_version: u64,
    /// See [`Document::ever_pictured`].
    pictured: bool,
    /// The shadow roots (see `shadow.rs`).
    pub(crate) shadows: crate::shadow::Shadows,
    /// The custom elements scripts have made theirs (`:defined`).
    pub(crate) defined: std::collections::HashSet<NodeId>,
    /// See `sheets.rs`.
    pub(crate) sheets: crate::sheets::Sheets,
    /// See `values.rs`.
    pub(crate) values: crate::values::Values,
}

/// A change to the part of the tree that is in the document, as far as styles can depend on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The attribute of this name of this element was set, changed or removed.
    Attr(NodeId, LocalName),
    /// This node (with what is below it) was put into the document.
    Added(NodeId),
    /// `node` was taken out of the children of `parent`; `next` was the sibling after it then.
    Removed { parent: NodeId, next: Option<NodeId>, node: NodeId },
    /// The text of this text node (or comment) changed.
    Text(NodeId),
    /// This element got a shadow root: its children are shown elsewhere or not at all.
    Shadow(NodeId),
}

/// More changes than this are not listed: the next restyle looks at everything.
const MAX_CHANGES: usize = 2048;

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// Creates a document containing only the root `Document` node.
    pub fn new() -> Self {
        let mut doc = Document { quirks_mode: QuirksMode::NoQuirks, nodes: Vec::new(), marks: Vec::new(), tracking: false, overflowed: false, changes: Vec::new(), loose: Vec::new(), fresh: Default::default(), after_gap: Default::default(), tree_version: 0, name_version: 0, names: Default::default(), class_version: 0, frames: Vec::new(), frames_version: 0, pictured: false, shadows: Default::default(), defined: Default::default(), sheets: Default::default(), values: Default::default() };
        doc.create(NodeData::Document);
        doc
    }

    pub fn root(&self) -> NodeId {
        NodeId::from_index(0)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    /// Raw access to a node: what is changed through it is not recorded (see [`Document::take_changes`]), so the
    /// next restyle has to look at the whole document.
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.untracked(id);
        self.tree_version += 1;
        self.sheets_unknown(id);
        self.marks[id.index()] = u64::MAX;
        if self.element(id).is_some() {
            self.values.forget();
        }
        &mut self.nodes[id.index()]
    }

    /// A change to `id` that is not recorded: it matters only if `id` is in the document (a detached tree is
    /// listed as added when it is attached).
    fn untracked(&mut self, id: NodeId) {
        if self.tracking && !self.overflowed && self.is_connected(id) {
            self.overflowed = true;
        }
    }

    fn raw_mut(&mut self, id: NodeId) -> &mut Node {
        self.tree_version += 1;
        &mut self.nodes[id.index()]
    }

    /// Raw access for the parser, which builds a document before anything is tracked; a change made later is not
    /// recorded either.
    pub(crate) fn node_data_mut(&mut self, id: NodeId) -> &mut NodeData {
        self.name_version += 1;
        self.class_version += 1;
        self.sheets_unknown(id);
        self.untracked(id);
        // Whatever it gets now.
        self.marks[id.index()] = u64::MAX;
        if self.element(id).is_some() {
            self.values.forget();
        }
        &mut self.nodes[id.index()].data
    }

    /// Changes whenever any node gets other neighbours: the children listed at one value are still the same while
    /// it stands.
    pub fn tree_version(&self) -> u64 {
        self.tree_version
    }

    /// Changes whenever an element may have got another `id`, `name` or `slot`: with [`Document::tree_version`] it tells
    /// whether an element found by one of them is still the right one.
    pub fn name_version(&self) -> u64 {
        self.name_version
    }

    /// Whether any element ever had `name` as its `id` or `name`. Scripts ask for names no element has all the time
    /// (every global a page looks for in vain is one): then nobody has to walk over the document.
    pub fn ever_named(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub(crate) fn note_name(&mut self, name: &str) {
        if !self.names.contains(name) {
            self.names.insert(name.into());
        }
    }

    /// Changes whenever an element may have got other classes.
    pub fn class_version(&self) -> u64 {
        self.class_version
    }

    /// The `<iframe>`s of this document, those outside the tree included.
    pub fn frames(&self) -> &[NodeId] {
        &self.frames
    }

    /// Changes whenever another set of frames, or other contents for one, may be due (the tree aside).
    pub fn frames_version(&self) -> u64 {
        self.frames_version
    }

    /// Whether an `<img>` or an `<svg>` was ever made here, in the document or not.
    pub fn ever_pictured(&self) -> bool {
        self.pictured
    }

    /// Whether `node` is `ancestor` or somewhere below it.
    pub fn is_inclusive_descendant(&self, node: NodeId, ancestor: NodeId) -> bool {
        std::iter::successors(Some(node), |&n| self.node(n).parent).any(|n| n == ancestor)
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
        if matches!(&data, NodeData::Element(e) if &*e.name.local == "iframe") {
            self.frames.push(id);
            self.frames_version += 1;
        }
        self.pictured |= matches!(&data, NodeData::Element(e) if matches!(&*e.name.local, "img" | "svg"));
        if matches!(&data, NodeData::Element(e) if &*e.name.local == "link") {
            self.sheets.links.push(id);
        }
        if let NodeData::Element(e) = &data {
            for a in e.attrs.iter().filter(|a| matches!(&*a.name.local, "id" | "name")) {
                self.note_name(&a.value);
            }
        }
        self.sheets.holds.push(matches!(&data, NodeData::Element(e) if matches!(&*e.name.local, "style" | "link")));
        self.marks.push(marks_of(&data));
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

    /// [`Document::create`] as the last child of `parent`, whose last child so far is `last`: for a tree that is made from
    /// nothing, is not in the document and has no style sheets in it.
    pub(crate) fn create_in(&mut self, data: NodeData, parent: NodeId, last: Option<NodeId>) -> NodeId {
        let id = self.create(data);
        let node = &mut self.nodes[id.index()];
        (node.parent, node.prev_sibling) = (Some(parent), last);
        if let Some(last) = last {
            self.nodes[last.index()].next_sibling = Some(id);
        }
        let parent = &mut self.nodes[parent.index()];
        parent.first_child = parent.first_child.or(Some(id));
        parent.last_child = Some(id);
        id
    }

    /// Takes back the nodes made since there were `len`. Nobody has seen them, none of them was ever in the document, and
    /// no frame or style sheet is among them.
    pub(crate) fn forget_new(&mut self, len: usize) {
        self.nodes.truncate(len);
        self.marks.truncate(len);
        self.sheets.holds.truncate(len);
    }

    /// Whether node `id` may have all the attributes and classes that `marks` stands for: when not, it lacks one of
    /// them. This is much quicker to say than to look at them.
    #[inline]
    pub fn may_have(&self, id: NodeId, marks: u64) -> bool {
        self.marks[id.index()] & marks == marks
    }

    /// Whether `id` is in the document or in a shadow tree of an element there: not part of a detached tree, a
    /// fragment or template contents.
    pub fn is_connected(&self, id: NodeId) -> bool {
        let mut cur = id;
        loop {
            match self.node(cur).parent.or_else(|| self.shadow_host(cur)) {
                Some(up) => cur = up,
                None => return cur == self.root(),
            }
        }
    }

    /// As if an attribute of that name had changed: only selectors ask for it.
    pub(crate) fn note_defined(&mut self, id: NodeId) {
        if self.tracking && self.is_connected(id) {
            self.note(Change::Attr(id, LocalName::from("defined")));
        }
    }

    /// `host` just got a shadow root.
    pub(crate) fn shadow_attached(&mut self, host: NodeId) {
        self.tree_version += 1;
        if self.tracking && self.is_connected(host) {
            self.note(Change::Shadow(host));
        }
    }

    /// Starts listing the changes to what is in the document from now on (and forgets the earlier ones). A page
    /// calls it once its styles are computed.
    pub fn track_changes(&mut self) {
        self.tracking = true;
        self.overflowed = false;
        self.forget_changes();
        self.loose.clear();
    }

    /// The changes since [`Document::track_changes`] or the last call, or `None` if they are not known (not
    /// tracking, raw access, too many). Starts a new list.
    pub fn take_changes(&mut self) -> Option<Vec<Change>> {
        let known = self.tracking && !self.overflowed;
        self.overflowed = false;
        let list = self.forget_changes();
        known.then_some(list)
    }

    /// Whether [`Document::take_changes`] has something to tell, or does not know.
    pub fn has_changes(&self) -> bool {
        !self.tracking || self.overflowed || !self.changes.is_empty()
    }

    fn forget_changes(&mut self) -> Vec<Change> {
        self.fresh.clear();
        self.after_gap.clear();
        std::mem::take(&mut self.changes)
    }

    /// `node` came into the document.
    fn note_added(&mut self, node: NodeId) {
        self.fresh.insert(node, self.changes.len() as u32);
        self.note(Change::Added(node));
    }

    /// `node` leaves `parent` in the document. What only came in since the changes are listed and goes again leaves
    /// nothing to list: scripts write the same list a hundred times before anybody looks.
    fn note_removed(&mut self, node: NodeId, parent: NodeId, next: Option<NodeId>) {
        if let Some(at) = self.fresh.remove(&node).map(|at| at as usize)
            && !self.after_gap.contains(&node)
            && matches!(self.changes.get(at), Some(Change::Added(n)) if *n == node)
        {
            self.changes.swap_remove(at);
            if let Some(Change::Added(n)) = self.changes.get(at) {
                self.fresh.insert(*n, at as u32);
            }
            return;
        }
        self.after_gap.extend(next);
        self.note(Change::Removed { parent, next, node });
    }

    /// Elements that were taken out of a tree which is not in the document, while [`Document::take_changes`] listed the
    /// changes to what is: what a script takes apart after removing it. Whatever has left the document in that time is
    /// below one of these or of the removed nodes. Ask before `take_changes`; starts a new list.
    pub fn take_loose(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.loose)
    }

    fn note(&mut self, change: Change) {
        if self.changes.len() >= MAX_CHANGES {
            self.overflowed = true;
        } else {
            self.changes.push(change);
        }
    }

    /// Appends `child` as last child of `parent`, detaching it first if needed.
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        if self.tracking && self.is_connected(parent) {
            self.note_added(child);
        }
        let last = self.node(parent).last_child;
        {
            let c = self.raw_mut(child);
            c.parent = Some(parent);
            c.prev_sibling = last;
        }
        match last {
            Some(l) => self.raw_mut(l).next_sibling = Some(child),
            None => self.raw_mut(parent).first_child = Some(child),
        }
        self.raw_mut(parent).last_child = Some(child);
        self.sheets_moved(parent, child);
    }

    /// Inserts `new` directly before `sibling`, detaching it first if needed.
    pub fn insert_before(&mut self, sibling: NodeId, new: NodeId) {
        self.detach(new);
        if self.tracking && self.is_connected(sibling) {
            self.note_added(new);
        }
        let parent = self.node(sibling).parent;
        let prev = self.node(sibling).prev_sibling;
        {
            let n = self.raw_mut(new);
            n.parent = parent;
            n.prev_sibling = prev;
            n.next_sibling = Some(sibling);
        }
        self.raw_mut(sibling).prev_sibling = Some(new);
        match prev {
            Some(p) => self.raw_mut(p).next_sibling = Some(new),
            None => {
                if let Some(p) = parent {
                    self.raw_mut(p).first_child = Some(new);
                }
            }
        }
        if let Some(p) = parent {
            self.sheets_moved(p, new);
        }
    }

    /// Sets attribute `name` of element `id` (added when missing); false when `id` is no element.
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) -> bool {
        if self.tracking && self.is_connected(id) && self.attr(id, name) != Some(value) {
            self.note(Change::Attr(id, LocalName::from(name)));
        }
        match name {
            "id" | "name" => {
                self.name_version += 1;
                self.note_name(value);
            }
            "slot" => self.name_version += 1,
            "class" => self.class_version += 1,
            _ => {}
        }
        if matches!(name, "src" | "srcdoc") && self.local_name(id) == Some("iframe") {
            self.frames_version += 1;
        }
        let (node, marks) = (&mut self.nodes[id.index()], &mut self.marks[id.index()]);
        let NodeData::Element(e) = &mut node.data else { return false };
        match e.attrs.iter_mut().find(|a| &*a.name.local == name) {
            Some(a) => a.value = value.into(),
            None => {
                let name = LocalName::from(name);
                *marks |= mark_of_attr(&name);
                e.attrs.push(Attr { name: QualName::new(None, ns!(), name), value: value.into() });
            }
        }
        if name == "class" || name.starts_with("data-") {
            *marks = marks_of(&node.data);
            self.values.changed(name, value, id);
        }
        self.sheet_changed(id);
        true
    }

    /// Gives element `id` another name, with its case, and namespace (`createElementNS`); no name for "none".
    pub fn rename(&mut self, id: NodeId, namespace: &str, local: &str) {
        self.tree_version += 1;
        if let NodeData::Element(e) = &mut self.nodes[id.index()].data {
            e.name = QualName::new(None, namespace.into(), LocalName::from(local));
        }
        self.sheets.version += 1;
        if matches!(local, "style" | "link") {
            self.holds_sheets(id);
        }
    }

    /// Removes attribute `name` of element `id`.
    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        if self.tracking && self.attr(id, name).is_some() && self.is_connected(id) {
            self.note(Change::Attr(id, LocalName::from(name)));
        }
        match name {
            "id" | "name" | "slot" => self.name_version += 1,
            "class" => self.class_version += 1,
            _ => {}
        }
        if matches!(name, "src" | "srcdoc") && self.local_name(id) == Some("iframe") {
            self.frames_version += 1;
        }
        if let NodeData::Element(e) = &mut self.nodes[id.index()].data {
            e.attrs.retain(|a| &*a.name.local != name);
        }
        self.sheet_changed(id);
    }

    /// Sets the text of a text node or comment; false for any other node. Whether it changed is up to the caller.
    pub fn set_text_data(&mut self, id: NodeId, text: &str) -> bool {
        match &mut self.nodes[id.index()].data {
            NodeData::Text(t) | NodeData::Comment(t) => {
                if *t != text {
                    *t = text.to_string();
                    if self.tracking && self.is_connected(id) {
                        self.note(Change::Text(id));
                    }
                    self.sheet_text_changed(id);
                }
                true
            }
            _ => false,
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
        match &mut self.nodes[id.index()].data {
            NodeData::Text(t) | NodeData::Comment(t) => {
                *t = text.to_string();
                if self.tracking && self.is_connected(id) {
                    self.note(Change::Text(id));
                }
                self.sheet_text_changed(id);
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
        if let Some(p) = self.node(id).parent {
            self.sheets_moved(p, id);
        }
        if self.tracking {
            if let Some(p) = self.nodes[id.index()].parent {
                if self.is_connected(p) {
                    let next = self.nodes[id.index()].next_sibling;
                    self.note_removed(id, p, next);
                } else if self.element(id).is_some() {
                    if self.loose.len() < MAX_CHANGES {
                        self.loose.push(id);
                    } else {
                        self.overflowed = true;
                    }
                }
            }
        }
        let (parent, prev, next) = {
            let n = self.node(id);
            (n.parent, n.prev_sibling, n.next_sibling)
        };
        match prev {
            Some(p) => self.raw_mut(p).next_sibling = next,
            None => {
                if let Some(par) = parent {
                    self.raw_mut(par).first_child = next;
                }
            }
        }
        match next {
            Some(n) => self.raw_mut(n).prev_sibling = prev,
            None => {
                if let Some(par) = parent {
                    self.raw_mut(par).last_child = prev;
                }
            }
        }
        let n = self.raw_mut(id);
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

    /// The name scripts mean when they ask element `id` for the attribute `name`: names of HTML elements are lower case,
    /// others keep their case (`viewBox`).
    pub fn attr_name(&self, id: NodeId, name: String) -> String {
        let html = self.element(id).is_none_or(|e| e.name.ns == ns!(html));
        if html && name.chars().any(char::is_uppercase) { name.to_lowercase() } else { name }
    }

    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        self.element(id)?
            .attrs
            .iter()
            .find(|a| &*a.name.local == name)
            .map(|a| &*a.value)
    }

    /// `attr(id, "class")`, without comparing any names letter by letter: styling asks for it more than for all else.
    #[inline]
    pub fn class_of(&self, id: NodeId) -> Option<&str> {
        self.element(id)?.value_of(&local_name!("class"))
    }

    /// `attr(id, "id")`; see [`Document::class_of`].
    #[inline]
    pub fn id_of(&self, id: NodeId) -> Option<&str> {
        self.element(id)?.value_of(&local_name!("id"))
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

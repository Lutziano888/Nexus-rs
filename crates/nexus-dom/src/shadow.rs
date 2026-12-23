//! Shadow trees and the flat tree: what a page shows is the document with each host's children replaced by its
//! shadow tree, and each `<slot>` there by the children of the host given to it.

use std::sync::{Arc, Mutex};

use crate::{Document, NodeId, NodeMap};

/// The shadow roots of a document and the slots in them.
#[derive(Debug, Default)]
pub(crate) struct Shadows {
    /// Host → root, and back.
    roots: NodeMap<NodeId>,
    hosts: NodeMap<NodeId>,
    /// The hosts in the order they came.
    order: Vec<NodeId>,
    /// Host → the `<template>` its shadow tree was written in.
    declared: NodeMap<NodeId>,
    /// The slotting last worked out, with the versions of the document it holds for.
    slots: Mutex<Option<((u64, u64), Arc<Slots>)>>,
}

/// Which children of the hosts are shown in which `<slot>`.
#[derive(Debug, Default)]
pub struct Slots {
    slot_of: NodeMap<NodeId>,
    /// Slot → the first node given to it.
    first: NodeMap<NodeId>,
    /// A given node → the one given to the same slot after it.
    next: NodeMap<NodeId>,
}

impl Slots {
    fn of(doc: &Document) -> Self {
        let mut out = Slots::default();
        for &host in &doc.shadows.order {
            // What is not in the document is not shown.
            if !doc.is_connected(host) {
                continue;
            }
            let root = doc.shadows.roots[&host];
            // The first slot of each name takes what asks for that name.
            let mut names: Vec<(&str, NodeId)> = Vec::new();
            for s in doc.descendants(root).filter(|&n| doc.local_name(n) == Some("slot")) {
                let name = doc.attr(s, "name").unwrap_or("");
                if !names.iter().any(|(n, _)| *n == name) {
                    names.push((name, s));
                }
            }
            if names.is_empty() {
                continue;
            }
            let mut last: NodeMap<NodeId> = NodeMap::default();
            for c in doc.children(host) {
                let name = match &doc.node(c).data {
                    crate::NodeData::Element(_) => doc.attr(c, "slot").unwrap_or(""),
                    crate::NodeData::Text(_) => "",
                    _ => continue,
                };
                let Some(&(_, slot)) = names.iter().find(|(n, _)| *n == name) else { continue };
                out.slot_of.insert(c, slot);
                match last.insert(slot, c) {
                    Some(before) => out.next.insert(before, c),
                    None => out.first.insert(slot, c),
                };
            }
        }
        out
    }
}

impl Document {
    /// Makes `root` (a detached fragment) the shadow root of `host`.
    pub fn attach_shadow(&mut self, host: NodeId, root: NodeId) {
        if self.shadows.roots.is_empty() {
            self.sheets.version += 1;
        }
        self.shadows.roots.insert(host, root);
        self.shadows.hosts.insert(root, host);
        self.shadows.order.push(host);
        // The children of the host are no longer shown where they were.
        self.shadow_attached(host);
        self.sheets_moved(host, root);
    }

    pub(crate) fn declare_shadow(&mut self, host: NodeId, template: NodeId) {
        self.shadows.declared.insert(host, template);
    }

    /// The hosts whose shadow tree came with the page's HTML, each with the `<template>` (now out of the tree) whose
    /// attributes describe it.
    pub fn declared_shadows(&self) -> Vec<(NodeId, NodeId)> {
        self.shadows.order.iter().filter_map(|h| Some((*h, *self.shadows.declared.get(h)?))).collect()
    }

    /// The shadow root of `host`, if it has one.
    pub fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        if self.shadows.roots.is_empty() {
            return None;
        }
        self.shadows.roots.get(&host).copied()
    }

    /// The host of the shadow root `root`; `None` for any other node.
    pub fn shadow_host(&self, root: NodeId) -> Option<NodeId> {
        if self.shadows.hosts.is_empty() {
            return None;
        }
        self.shadows.hosts.get(&root).copied()
    }

    /// Every host with its root, in the order the roots were attached.
    pub fn shadow_roots(&self) -> impl Iterator<Item = (NodeId, NodeId)> + '_ {
        self.shadows.order.iter().map(|h| (*h, self.shadows.roots[h]))
    }

    pub fn has_shadows(&self) -> bool {
        !self.shadows.roots.is_empty()
    }

    /// The shadow root `node` is in, or `None` in the document (and in detached trees).
    pub fn containing_shadow(&self, node: NodeId) -> Option<NodeId> {
        if self.shadows.hosts.is_empty() {
            return None;
        }
        std::iter::successors(Some(node), |&n| self.node(n).parent).last().filter(|r| self.shadows.hosts.contains_key(r))
    }

    /// The parent of `node`; for what is right in a shadow root, the root's host. The way an event goes up.
    pub fn parent_or_host(&self, node: NodeId) -> Option<NodeId> {
        let p = self.node(node).parent?;
        Some(self.shadow_host(p).unwrap_or(p))
    }

    /// `node` and the elements it is shown in, innermost first: where a click on it belongs.
    pub fn around(&self, node: NodeId) -> Vec<NodeId> {
        let flat = self.flat();
        std::iter::successors(Some(node), |&n| flat.parent_element(n)).collect()
    }

    /// `from` and everything below it in document order, the shadow trees included (each right after its host).
    pub fn descendants_deep(&self, from: NodeId) -> Deep<'_> {
        Deep { doc: self, from, stack: vec![from] }
    }

    /// The tree as it is shown, as of now.
    pub fn flat(&self) -> Flat<'_> {
        if !self.has_shadows() {
            return Flat { doc: self, slots: None };
        }
        let now = (self.tree_version(), self.name_version());
        let mut kept = self.shadows.slots.lock().unwrap_or_else(|e| e.into_inner());
        let slots = match &*kept {
            Some((at, s)) if *at == now => s.clone(),
            _ => {
                let s = Arc::new(Slots::of(self));
                *kept = Some((now, s.clone()));
                s
            }
        };
        Flat { doc: self, slots: Some(slots) }
    }

    /// The custom element `id` has become what a script defined (`:defined`).
    pub fn set_defined(&mut self, id: NodeId) {
        if self.defined.insert(id) {
            self.note_defined(id);
        }
    }

    /// Whether element `id` is one HTML knows or one a script has defined.
    pub fn is_defined(&self, id: NodeId) -> bool {
        self.local_name(id).is_some_and(|n| !n.contains('-') || self.defined.contains(&id))
    }
}

/// See [`Document::flat`].
#[derive(Clone, Debug)]
pub struct Flat<'d> {
    doc: &'d Document,
    slots: Option<Arc<Slots>>,
}

impl<'d> Flat<'d> {
    /// The node `n` is shown in; `None` for the document itself and for a node that is not shown (a child of a host
    /// without a slot for it, what a slot holds for the case that nothing is given to it).
    pub fn parent(&self, n: NodeId) -> Option<NodeId> {
        let p = self.doc.node(n).parent?;
        let Some(slots) = &self.slots else { return Some(p) };
        if self.doc.shadow_root(p).is_some() {
            return slots.slot_of.get(&n).copied();
        }
        if slots.first.contains_key(&p) {
            return None;
        }
        Some(self.doc.shadow_host(p).unwrap_or(p))
    }

    pub fn parent_element(&self, n: NodeId) -> Option<NodeId> {
        self.parent(n).filter(|&p| self.doc.element(p).is_some())
    }

    pub fn first_child(&self, n: NodeId) -> Option<NodeId> {
        if let Some(slots) = &self.slots {
            if let Some(root) = self.doc.shadow_root(n) {
                return self.doc.node(root).first_child;
            }
            if let Some(&first) = slots.first.get(&n) {
                return Some(first);
            }
        }
        self.doc.node(n).first_child
    }

    pub fn next_sibling(&self, n: NodeId) -> Option<NodeId> {
        if let Some(slots) = &self.slots {
            if slots.slot_of.contains_key(&n) {
                return slots.next.get(&n).copied();
            }
        }
        self.doc.node(n).next_sibling
    }

    /// The slot `n` is shown in.
    pub fn slot(&self, n: NodeId) -> Option<NodeId> {
        self.slots.as_ref()?.slot_of.get(&n).copied()
    }

    /// `from` and everything shown in it, in the order of the picture.
    pub fn descendants(&self, from: NodeId) -> FlatDescendants<'d> {
        FlatDescendants { flat: self.clone(), root: from, next: Some(from) }
    }
}

/// Pre-order traversal of the flat tree.
pub struct FlatDescendants<'d> {
    flat: Flat<'d>,
    root: NodeId,
    next: Option<NodeId>,
}

impl Iterator for FlatDescendants<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let cur = self.next?;
        self.next = self.flat.first_child(cur).or_else(|| {
            let mut n = cur;
            loop {
                if n == self.root {
                    return None;
                }
                if let Some(s) = self.flat.next_sibling(n) {
                    return Some(s);
                }
                n = self.flat.parent(n)?;
            }
        });
        Some(cur)
    }
}

/// See [`Document::descendants_deep`].
pub struct Deep<'d> {
    doc: &'d Document,
    from: NodeId,
    stack: Vec<NodeId>,
}

impl Iterator for Deep<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let cur = self.stack.pop()?;
        let node = self.doc.node(cur);
        if cur != self.from {
            self.stack.extend(node.next_sibling);
        }
        self.stack.extend(node.first_child);
        if let Some(root) = self.doc.shadow_root(cur) {
            // The root itself is no element of the page.
            self.stack.extend(self.doc.node(root).first_child);
        }
        Some(cur)
    }
}

#[cfg(test)]
mod tests {
    use crate::{parse_html, Change, Document, NodeId};

    fn by_id(doc: &Document, id: &str) -> NodeId {
        doc.descendants_deep(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap()
    }

    /// Moves the content of `#from` into a shadow root of `#host`.
    fn shadow(doc: &mut Document, host: &str, from: &str) -> NodeId {
        let (host, from) = (by_id(doc, host), by_id(doc, from));
        let root = doc.create(crate::NodeData::Document);
        while let Some(c) = doc.node(from).first_child {
            doc.append(root, c);
        }
        doc.attach_shadow(host, root);
        root
    }

    fn shown(doc: &Document) -> String {
        let body = doc.find_first("body").unwrap();
        let names: Vec<_> = doc.flat().descendants(body).filter_map(|n| doc.attr(n, "id")).collect();
        names.join(" ")
    }

    #[test]
    fn children_of_a_host_are_shown_in_the_slots_of_its_shadow_tree() {
        let mut doc = parse_html(
            "<div id=host><b id=b></b><i id=i slot=x></i><u id=u slot=nowhere></u><s id=s></s></div><p id=tpl><a id=a></a>\
             <slot id=x name=x><em id=unused></em></slot><slot id=rest></slot><slot id=empty name=e><q id=fallback></q></slot></p><p id=after></p>",
        );
        shadow(&mut doc, "host", "tpl");
        assert_eq!(shown(&doc), "host a x i rest b s empty fallback tpl after");
        let flat = doc.flat();
        let up = |id: &str| flat.parent_element(by_id(&doc, id)).and_then(|p| doc.attr(p, "id"));
        assert_eq!([up("b"), up("a"), up("u"), up("unused"), up("fallback")], [Some("rest"), Some("host"), None, None, Some("empty")]);
        // In document order the tree is as written, with the shadow tree after its host.
        let all: Vec<_> = doc.descendants_deep(by_id(&doc, "host")).filter_map(|n| doc.attr(n, "id")).collect();
        assert_eq!(all.join(" "), "host a x unused rest empty fallback b i u s");
        // Another slot, another place.
        let b = by_id(&doc, "b");
        doc.set_attr(b, "slot", "x");
        assert_eq!(shown(&doc), "host a x b i rest s empty fallback tpl after");
    }

    #[test]
    fn a_shadow_tree_is_in_the_document_with_its_host() {
        let mut doc = parse_html("<div id=host></div><p id=tpl><a id=a></a></p>");
        doc.track_changes();
        let root = shadow(&mut doc, "host", "tpl");
        let (host, a) = (by_id(&doc, "host"), by_id(&doc, "a"));
        assert!(doc.take_changes().unwrap().contains(&Change::Shadow(host)));
        assert!(doc.is_connected(a) && doc.containing_shadow(a) == Some(root) && doc.parent_or_host(a) == Some(host));
        doc.set_attr(a, "class", "x");
        assert_eq!(doc.take_changes().unwrap().len(), 1);
        doc.detach(host);
        assert!(!doc.is_connected(a));
    }
}

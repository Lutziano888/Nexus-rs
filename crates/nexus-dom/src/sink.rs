//! html5ever `TreeSink` that builds straight into the arena [`Document`].

use std::borrow::Cow;
use std::cell::{Ref, RefCell};

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName};

use crate::arena::{Attr, Document, ElementData, NodeData, NodeId};

#[derive(Default)]
pub(crate) struct DomSink {
    doc: RefCell<Document>,
}

/// Parses an HTML string into a [`Document`]. Never fails: broken HTML is repaired
/// the same way browsers do it. Scripting is off (no JS engine yet), so `<noscript>`
/// content is parsed as markup, like a browser with JavaScript disabled.
pub fn parse_html(html: &str) -> Document {
    let opts = html5ever::ParseOpts {
        tree_builder: html5ever::tree_builder::TreeBuilderOpts { scripting_enabled: false, ..Default::default() },
        ..Default::default()
    };
    html5ever::parse_document(DomSink::default(), opts).one(html)
}

fn to_attr(a: Attribute) -> Attr {
    Attr { name: a.name, value: Box::from(&*a.value) }
}

impl DomSink {
    /// Adds text to `prev` if it is a text node; returns false otherwise.
    fn merge_text(doc: &mut Document, prev: Option<NodeId>, text: &str) -> bool {
        if let Some(p) = prev {
            if let NodeData::Text(t) = &mut doc.node_data_mut(p) {
                t.push_str(text);
                return true;
            }
        }
        false
    }
}

impl TreeSink for DomSink {
    type Handle = NodeId;
    type Output = Document;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Document {
        self.doc.into_inner()
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> NodeId {
        self.doc.borrow().root()
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> Ref<'a, QualName> {
        Ref::map(self.doc.borrow(), |d| {
            &d.element(*target).expect("elem_name called on non-element").name
        })
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> NodeId {
        let attrs = attrs.into_iter().map(to_attr).collect();
        let mut doc = self.doc.borrow_mut();
        let template_contents = flags.template.then(|| doc.create(NodeData::Document));
        doc.create(NodeData::Element(Box::new(ElementData { name, attrs, template_contents })))
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        self.doc.borrow_mut().create(NodeData::Comment(text.to_string()))
    }

    fn create_pi(&self, _target: StrTendril, data: StrTendril) -> NodeId {
        // Processing instructions only occur in XML; keep them as comments.
        self.doc.borrow_mut().create(NodeData::Comment(data.to_string()))
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        let mut doc = self.doc.borrow_mut();
        match child {
            NodeOrText::AppendNode(n) => doc.append(*parent, n),
            NodeOrText::AppendText(text) => {
                let last = doc.node(*parent).last_child;
                if !Self::merge_text(&mut doc, last, &text) {
                    let t = doc.create(NodeData::Text(text.to_string()));
                    doc.append(*parent, t);
                }
            }
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let has_parent = self.doc.borrow().node(*element).parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {
        let mut doc = self.doc.borrow_mut();
        let root = doc.root();
        let d = doc.create(NodeData::Doctype { name: name.to_string() });
        doc.append(root, d);
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        self.doc
            .borrow()
            .element(*target)
            .and_then(|e| e.template_contents)
            .expect("get_template_contents called on non-template")
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.doc.borrow_mut().quirks_mode = mode;
    }

    fn append_before_sibling(&self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        let mut doc = self.doc.borrow_mut();
        match new_node {
            NodeOrText::AppendNode(n) => doc.insert_before(*sibling, n),
            NodeOrText::AppendText(text) => {
                let prev = doc.node(*sibling).prev_sibling;
                if !Self::merge_text(&mut doc, prev, &text) {
                    let t = doc.create(NodeData::Text(text.to_string()));
                    doc.insert_before(*sibling, t);
                }
            }
        }
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        let mut doc = self.doc.borrow_mut();
        for a in attrs.iter().filter(|a| matches!(&*a.name.local, "id" | "name")) {
            doc.note_name(&a.value);
        }
        if let NodeData::Element(e) = doc.node_data_mut(*target) {
            for a in attrs.into_iter().map(to_attr) {
                if !e.attrs.iter().any(|x| x.name == a.name) {
                    e.attrs.push(a);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.doc.borrow_mut().detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let mut doc = self.doc.borrow_mut();
        while let Some(c) = doc.node(*node).first_child {
            doc.append(*new_parent, c);
        }
    }
}

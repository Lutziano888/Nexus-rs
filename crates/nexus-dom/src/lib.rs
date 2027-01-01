//! Nexus DOM: compact arena-based document tree.

mod arena;
mod charset;
mod dump;
mod fragment;
mod quick;
mod shadow;
mod sheets;
mod sink;

pub use charset::{decode_html, parse_html_bytes, Decoded};
pub use encoding_rs;
pub use sink::parse_html;
pub use fragment::parse_fragment;
pub use quick::quick_fragment;
pub use sheets::LinkState;
pub use shadow::{Deep, Flat, FlatDescendants, Slots};
pub use arena::{mark_of_attr, mark_of_class, mark_of_value, Attr, Change, Descendants, Document, ElementData, Node, NodeData, NodeHasher, NodeId, NodeMap, NodeSet};
pub use html5ever::tree_builder::QuirksMode;
pub use html5ever::{local_name, ns, LocalName, QualName};

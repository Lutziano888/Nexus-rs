//! Nexus DOM: compact arena-based document tree.

mod arena;
mod charset;
mod dump;
mod fragment;
mod sink;

pub use charset::{decode_html, parse_html_bytes, Decoded};
pub use encoding_rs;
pub use sink::parse_html;
pub use fragment::parse_fragment;
pub use arena::{Attr, Change, Descendants, Document, ElementData, Node, NodeData, NodeId};
pub use html5ever::tree_builder::QuirksMode;
pub use html5ever::{local_name, ns, LocalName, QualName};

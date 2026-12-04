//! Nexus DOM: compact arena-based document tree.

mod arena;
mod dump;
mod sink;

pub use sink::parse_html;
pub use arena::{Descendants, Document, ElementData, Node, NodeData, NodeId};
pub use html5ever::tendril::StrTendril;
pub use html5ever::tree_builder::QuirksMode;
pub use html5ever::{local_name, ns, Attribute, LocalName, QualName};

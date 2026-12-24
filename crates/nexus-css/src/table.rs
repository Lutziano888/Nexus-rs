//! The styles of the elements of a document, by node. Copies share what is the same, in blocks: most restyles change a
//! few elements of thousands, and the numbers of nodes scripts threw away long ago stay taken.

use std::sync::Arc;

use nexus_dom::NodeId;

use crate::computed::ComputedStyle;

const BLOCK: usize = 32;

type Block = [Option<ComputedStyle>; BLOCK];

/// See the module.
#[derive(Clone, Default)]
pub struct StyleTable {
    blocks: Vec<Arc<Block>>,
    len: usize,
    /// How many nodes have a style.
    styled: usize,
}

impl StyleTable {
    /// Room for `len` nodes, if there is less.
    pub(crate) fn grow(&mut self, len: usize) {
        let blocks = len.div_ceil(BLOCK);
        if blocks > self.blocks.len() {
            self.blocks.resize(blocks, Arc::new(Block::default()));
        }
        self.len = self.len.max(len);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How many nodes have a style.
    pub(crate) fn styled(&self) -> usize {
        self.styled
    }

    pub fn get(&self, node: NodeId) -> Option<&ComputedStyle> {
        self.blocks.get(node.index() / BLOCK)?[node.index() % BLOCK].as_ref()
    }

    pub(crate) fn get_mut(&mut self, node: NodeId) -> Option<&mut ComputedStyle> {
        // Without a style there is nothing to have a copy of the block for.
        self.get(node)?;
        Arc::make_mut(&mut self.blocks[node.index() / BLOCK])[node.index() % BLOCK].as_mut()
    }

    /// There must be room for `node`.
    pub(crate) fn set(&mut self, node: NodeId, style: Option<ComputedStyle>) {
        let had = self.get(node).is_some();
        if !had && style.is_none() {
            return;
        }
        self.styled = self.styled + usize::from(style.is_some()) - usize::from(had);
        Arc::make_mut(&mut self.blocks[node.index() / BLOCK])[node.index() % BLOCK] = style;
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &ComputedStyle> {
        self.blocks.iter().flat_map(|b| b.iter().flatten())
    }

    /// The nodes with a style.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.blocks.iter().enumerate().flat_map(|(i, b)| b.iter().enumerate().filter(|(_, s)| s.is_some()).map(move |(k, _)| NodeId::from_index(i * BLOCK + k)))
    }

    /// The nodes whose style may be another one than in `other`; those left out have the same.
    pub fn unlike<'a>(&'a self, other: &'a StyleTable) -> impl Iterator<Item = NodeId> + 'a {
        let blocks = self.blocks.iter().enumerate().filter(|(i, b)| other.blocks.get(*i).is_none_or(|o| !Arc::ptr_eq(b, o)));
        blocks.flat_map(|(i, _)| i * BLOCK..((i + 1) * BLOCK).min(self.len)).map(NodeId::from_index)
    }
}

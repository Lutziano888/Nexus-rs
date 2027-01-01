//! Finding elements by the value of a `data-…` attribute. Scripts that keep a list look for one row of it again and
//! again (`[data-id="17"]`), and going through the whole document each time takes longer than what they do with it.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};

use crate::arena::{Document, NodeData, NodeId};

/// So often is asked before the list is worth making.
const ASKED: u32 = 4;

/// Which elements have, or once had, an attribute of this name and value.
#[derive(Debug, Default)]
pub(crate) struct Values {
    asked: u32,
    /// The nodes before this one are in `of`.
    upto: usize,
    of: HashMap<u64, Vec<NodeId>, BuildHasherDefault<DefaultHasher>>,
}

fn key(name: &str, value: &str) -> u64 {
    let mut h = DefaultHasher::new();
    (name, value).hash(&mut h);
    h.finish()
}

impl Values {
    fn add(&mut self, name: &str, value: &str, id: NodeId) {
        let all = self.of.entry(key(name, value)).or_default();
        if all.last() != Some(&id) && !all.contains(&id) {
            all.push(id);
        }
    }

    /// The element `id` was given a value.
    pub(crate) fn changed(&mut self, name: &str, value: &str, id: NodeId) {
        if id.index() < self.upto && name.starts_with("data-") {
            self.add(name, value, id);
        }
    }

    /// Any attribute may have any value now.
    pub(crate) fn forget(&mut self) {
        if self.upto > 0 {
            (self.upto, self.of) = (0, HashMap::default());
        }
    }
}

impl Document {
    /// The element below `root` whose attribute `name` is `value`: `Some(None)` if there is none. `None` if there are
    /// several, or if it takes a look at each element to say (always for a `name` that does not start with `data-`).
    pub fn one_with_value(&mut self, root: NodeId, name: &str, value: &str) -> Option<Option<NodeId>> {
        if !name.starts_with("data-") {
            return None;
        }
        self.values.asked = self.values.asked.saturating_add(1);
        if self.values.asked <= ASKED {
            return None;
        }
        let mut values = std::mem::take(&mut self.values);
        for id in (values.upto..self.len()).map(NodeId::from_index) {
            if let NodeData::Element(e) = &self.node(id).data {
                for a in e.attrs.iter().filter(|a| a.name.local.starts_with("data-")) {
                    values.add(&a.name.local, &a.value, id);
                }
            }
        }
        values.upto = self.len();
        let mut found = None;
        let mut several = false;
        for &id in values.of.get(&key(name, value)).into_iter().flatten() {
            // It may have another value by now, or be gone.
            if id != root && self.attr(id, name) == Some(value) && self.is_inclusive_descendant(id, root) {
                several |= found.is_some();
                found = Some(id);
            }
        }
        self.values = values;
        (!several).then_some(found)
    }
}

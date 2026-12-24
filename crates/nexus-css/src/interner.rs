//! Hash-consing of style structs: equal values share one `Arc`.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;

use crate::hash::FastBuild;

pub(crate) struct Interner<T: Eq + Hash> {
    set: HashSet<Arc<T>, FastBuild>,
}

impl<T: Eq + Hash> Interner<T> {
    pub(crate) fn new() -> Self {
        Interner { set: HashSet::default() }
    }

    pub(crate) fn len(&self) -> usize {
        self.set.len()
    }

    /// Returns the shared `Arc` for `v`, storing `v` if it is new.
    pub(crate) fn intern(&mut self, v: T) -> Arc<T> {
        if let Some(a) = self.set.get(&v) {
            return a.clone();
        }
        let a = Arc::new(v);
        self.set.insert(a.clone());
        a
    }
}

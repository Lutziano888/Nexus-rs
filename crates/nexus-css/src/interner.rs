//! Hash-consing of style structs: equal values share one `Arc`.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;

pub(crate) struct Interner<T: Eq + Hash> {
    set: HashSet<Arc<T>>,
}

impl<T: Eq + Hash> Interner<T> {
    pub(crate) fn new() -> Self {
        Interner { set: HashSet::new() }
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

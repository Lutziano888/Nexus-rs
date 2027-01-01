//! Parts of the tree before that the next one takes, a block at a time, without a move for each of them.

use std::mem::ManuallyDrop;
use std::ops::Range;

/// What was in a `Vec`, until it is taken.
pub(crate) struct Pool<T> {
    /// Those that are not `gone` are whole and belong to the pool.
    items: Vec<ManuallyDrop<T>>,
    gone: Vec<bool>,
}

impl<T> Pool<T> {
    pub(crate) fn new(items: Vec<T>) -> Pool<T> {
        let gone = vec![false; items.len()];
        let mut items = ManuallyDrop::new(items);
        // SAFETY: `ManuallyDrop<T>` is laid out as `T`, and nobody else has the memory of the `Vec` any more. (Mapping
        // one after the other would look at all of them.)
        let items = unsafe { Vec::from_raw_parts(items.as_mut_ptr().cast(), items.len(), items.capacity()) };
        Pool { items, gone }
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    /// The one at `i`, if it is still there.
    pub(crate) fn get(&self, i: u32) -> Option<&T> {
        let i = i as usize;
        (!*self.gone.get(i)?).then(|| &*self.items[i])
    }

    pub(crate) fn get_mut(&mut self, i: u32) -> Option<&mut T> {
        let i = i as usize;
        (!*self.gone.get(i)?).then(|| &mut *self.items[i])
    }

    /// The ones nobody took, with their places.
    pub(crate) fn left(&self) -> impl Iterator<Item = (u32, &T)> {
        self.items.iter().zip(&self.gone).enumerate().filter(|(_, (_, gone))| !**gone).map(|(i, (item, _))| (i as u32, &**item))
    }

    /// Moves those in `range` to the end of `to`; they must all be there.
    pub(crate) fn take(&mut self, range: Range<usize>, to: &mut Vec<T>) {
        let gone = &mut self.gone[range.clone()];
        assert!(!gone.contains(&true), "what did not change is all there");
        to.reserve(range.len());
        gone.fill(true);
        let from = &self.items[range];
        // SAFETY: `ManuallyDrop<T>` is laid out as `T`, there is room for all of them, and the pool gives those that
        // are `gone` to nobody else and does not drop them.
        unsafe {
            std::ptr::copy_nonoverlapping(from.as_ptr().cast::<T>(), to.as_mut_ptr().add(to.len()), from.len());
            to.set_len(to.len() + from.len());
        }
    }
}

impl<T> Drop for Pool<T> {
    fn drop(&mut self) {
        for (item, _) in self.items.iter_mut().zip(&self.gone).filter(|(_, gone)| !**gone) {
            // SAFETY: it is not gone, and nobody looks at it after this.
            unsafe { ManuallyDrop::drop(item) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pool;
    use std::rc::Rc;

    #[test]
    fn what_is_taken_is_moved_and_the_rest_dropped_once() {
        let all: Vec<Rc<u32>> = (0..6).map(Rc::new).collect();
        let mut pool = Pool::new(all.clone());
        let mut to = vec![Rc::new(9)];
        pool.take(1..3, &mut to);
        pool.take(5..6, &mut to);
        pool.take(2..2, &mut to);
        assert_eq!(to.iter().map(|n| **n).collect::<Vec<_>>(), [9, 1, 2, 5]);
        assert_eq!(pool.left().map(|(i, n)| (i, **n)).collect::<Vec<_>>(), [(0, 0), (3, 3), (4, 4)]);
        assert!(pool.get(1).is_none() && pool.get(6).is_none() && pool.get_mut(5).is_none());
        assert_eq!(pool.get(3).map(|n| **n), Some(3));
        drop(pool);
        assert_eq!(all.iter().map(Rc::strong_count).collect::<Vec<_>>(), [1, 2, 2, 1, 1, 2]);
        drop(to);
        assert!(all.iter().all(|n| Rc::strong_count(n) == 1));
    }

    #[test]
    #[should_panic(expected = "all there")]
    fn nothing_is_taken_twice() {
        let mut pool = Pool::new(vec![1, 2, 3]);
        pool.take(0..2, &mut Vec::new());
        pool.take(1..3, &mut Vec::new());
    }
}

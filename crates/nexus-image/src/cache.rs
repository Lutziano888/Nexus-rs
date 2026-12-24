use crate::Bitmap;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

pub const DECODED_BUDGET: usize = 48 << 20;
pub const PACKED_BUDGET: usize = 16 << 20;

#[derive(Clone)]
struct Entry<T> {
    value: T,
    bytes: usize,
    stamp: Cell<u64>,
}

/// Byte-budgeted map with least-recently-used eviction (linear scan; entry counts are small).
#[derive(Clone)]
struct Lru<T> {
    budget: usize,
    bytes: usize,
    clock: Cell<u64>,
    map: HashMap<Arc<str>, Entry<T>>,
}

impl<T> Lru<T> {
    fn new(budget: usize) -> Lru<T> {
        Lru { budget, bytes: 0, clock: Cell::new(0), map: HashMap::new() }
    }

    fn tick(&self) -> u64 {
        let t = self.clock.get() + 1;
        self.clock.set(t);
        t
    }

    fn insert(&mut self, key: Arc<str>, value: T, bytes: usize) {
        if let Some(old) = self.map.remove(&key) {
            self.bytes -= old.bytes;
        }
        if bytes > self.budget {
            return;
        }
        while self.bytes + bytes > self.budget {
            let oldest = self.map.iter().min_by_key(|(_, e)| e.stamp.get()).map(|(k, _)| k.clone());
            let Some(k) = oldest else { break };
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.bytes;
            }
        }
        let stamp = Cell::new(self.tick());
        self.bytes += bytes;
        self.map.insert(key, Entry { value, bytes, stamp });
    }

    fn get(&self, key: &str) -> Option<&T> {
        let e = self.map.get(key)?;
        e.stamp.set(self.tick());
        Some(&e.value)
    }

    fn peek(&self, key: &str) -> Option<&T> {
        self.map.get(key).map(|e| &e.value)
    }
}

/// Decoded bitmaps by key (URL without fragment), least recently used out first. Owned by one thread; a clone shares the
/// pixels.
#[derive(Clone)]
pub struct DecodedCache {
    inner: Lru<Bitmap>,
}

impl DecodedCache {
    pub fn new(budget: usize) -> DecodedCache {
        DecodedCache { inner: Lru::new(budget) }
    }

    /// Replaces an existing entry; evicts least recently used until `bytes() <= budget`.
    /// An entry larger than the budget is not kept.
    pub fn insert(&mut self, key: Arc<str>, bitmap: Bitmap) {
        let bytes = bitmap.bytes();
        self.inner.insert(key, bitmap, bytes);
    }

    /// Marks the entry as used.
    pub fn get(&self, key: &str) -> Option<&Bitmap> {
        self.inner.get(key)
    }

    /// Does not mark the entry as used.
    pub fn size_of(&self, key: &str) -> Option<(u32, u32)> {
        self.inner.peek(key).map(|b| (b.width(), b.height()))
    }

    pub fn bytes(&self) -> usize {
        self.inner.bytes
    }
}

/// Still-encoded image bytes by key, same policy as `DecodedCache`. `Send`, lives behind a Mutex.
pub struct PackedCache {
    inner: Lru<Arc<[u8]>>,
}

impl PackedCache {
    pub fn new(budget: usize) -> PackedCache {
        PackedCache { inner: Lru::new(budget) }
    }

    pub fn insert(&mut self, key: Arc<str>, bytes: Arc<[u8]>) {
        let n = bytes.len();
        self.inner.insert(key, bytes, n);
    }

    pub fn get(&mut self, key: &str) -> Option<Arc<[u8]>> {
        self.inner.get(key).cloned()
    }

    pub fn bytes(&self) -> usize {
        self.inner.bytes
    }
}

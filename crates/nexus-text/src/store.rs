//! Process-wide store of font file data. Each font file is memory-mapped at most once per
//! process and never unmapped, so parsed faces can borrow it for `'static`. The store only
//! grows with the number of distinct font files actually used, and mapped files are shared
//! with the OS file cache rather than copied into the process.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

type Shared = Arc<dyn AsRef<[u8]> + Send + Sync>;

fn store() -> &'static Mutex<HashMap<PathBuf, &'static [u8]>> {
    static STORE: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();
    STORE.get_or_init(Default::default)
}

/// Keeps `data` alive for the rest of the process and returns its bytes.
pub(crate) fn leak(data: Shared) -> &'static [u8] {
    let data: &'static Shared = Box::leak(Box::new(data));
    (**data).as_ref()
}

/// The bytes of the font file at `path`, mapping it with `map` the first time.
pub(crate) fn file(path: &Path, map: impl FnOnce() -> Option<Shared>) -> Option<&'static [u8]> {
    let mut store = store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&bytes) = store.get(path) {
        return Some(bytes);
    }
    let bytes = leak(map()?);
    store.insert(path.to_path_buf(), bytes);
    Some(bytes)
}

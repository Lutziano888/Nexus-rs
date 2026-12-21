//! The link between the media elements of a page (`vmdom.js`) and whoever plays them. The elements call one native,
//! `__media(element, op, arg)`; it lands here and goes to the host installed for the thread. Both script engines
//! of the window (the Nexus VM and V8) use this one entry.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// Answers the operations of media elements: `node` is the arena index of the element (`usize::MAX` for none).
/// The operations and their answers (strings) are those of `vmdom.js`: `state`, `load`, `unload`, `play`, `pause`,
/// `seek`, `volume`, `muted`, `loop`, `rate`, `can`.
pub trait MediaHost: Send {
    fn call(&mut self, node: usize, op: &str, arg: &str) -> String;
    /// The bytes of a `mse_append` whose buffer number is `arg`, for engines that can hand them over as they are
    /// (V8: `__mediaBytes`); the Nexus VM puts them in the argument of `call` as one char per byte.
    fn append(&mut self, _arg: &str, _bytes: Vec<u8>) {}
}

thread_local! {
    static HOST: RefCell<Option<Arc<Mutex<dyn MediaHost>>>> = const { RefCell::new(None) };
}

/// Installs the host for the scripts of this thread (`None`: media elements stay inert).
pub fn set_media_host(host: Option<Arc<Mutex<dyn MediaHost>>>) {
    HOST.with(|h| *h.borrow_mut() = host);
}

pub(crate) fn media_call(node: usize, op: &str, arg: &str) -> String {
    let Some(host) = HOST.with(|h| h.borrow().clone()) else { return String::new() };
    let mut g = host.lock().unwrap_or_else(|e| e.into_inner());
    g.call(node, op, arg)
}

#[cfg(feature = "v8")]
pub(crate) fn media_append(arg: &str, bytes: Vec<u8>) {
    let Some(host) = HOST.with(|h| h.borrow().clone()) else { return };
    let mut g = host.lock().unwrap_or_else(|e| e.into_inner());
    g.append(arg, bytes)
}

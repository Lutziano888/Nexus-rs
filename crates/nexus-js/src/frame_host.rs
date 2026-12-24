//! What the scripts of a page with frames need from the engine, and what the engine calls back (nothing without V8).

use nexus_dom::NodeId;

use crate::LayoutOut;

/// What the engine knows of the frames of the page that is shown.
/// What a frame's scripts are told of it.
#[derive(Default)]
pub struct About {
    pub name: String,
    pub referrer: String,
    /// What addresses in it are relative to when its own (`about:blank`) says nothing.
    pub base: String,
    /// Its document must not run any; the page around may still use its window.
    pub no_scripts: bool,
}

pub trait FrameHost {
    /// The frame of the `<iframe>` `node` in the document of frame `parent`, and the address it is on its way to; made
    /// when the element is in the document.
    fn frame_of(&self, parent: u32, node: NodeId) -> Option<(u32, Option<String>)>;
    /// The realm of the document frame `frame` shows; made when there is none yet.
    fn realm(&self, frame: u32) -> Option<u32>;
    /// The frame that holds `frame` and its `<iframe>` there.
    fn parent(&self, frame: u32) -> Option<(u32, NodeId)>;
    /// The frames in the document of `frame`, in document order.
    fn children(&self, frame: u32) -> Vec<u32>;
    fn navigate(&self, frame: u32, url: &str);
    /// Styles and lays the document of `frame` out if something changed.
    fn layout(&self, frame: u32) -> Option<LayoutOut>;
    /// Answers a question about the document of `frame`.
    fn answer(&self, frame: u32, ask: &crate::Ask) -> Option<crate::Answer>;
    fn run_timers(&self, budget: Option<std::time::Duration>) -> usize;
    /// When the next timer of a frame is due: one-shot ones only, or any.
    fn next_timer(&self, any: bool) -> Option<std::time::Instant>;
    fn about(&self, frame: u32) -> About;
    /// Whether `frame` may send the page around it somewhere (`sandbox`).
    fn may_leave(&self, frame: u32) -> bool;
}

#[cfg(feature = "v8")]
pub use crate::vmhost::v8host::{fire, set_frame_host, switches, with_lent, with_page};

/// Without V8 a frame runs no scripts.
#[cfg(not(feature = "v8"))]
mod none {
    use super::*;
    use nexus_dom::Document;

    pub fn set_frame_host(_: &'static dyn FrameHost) {}

    pub fn with_page<R>(_: &mut Document, f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn with_lent<R>(_: impl FnOnce(&Document) -> R) -> Option<R> {
        None
    }

    pub fn fire(_: u32, _: NodeId, _: &str) {}

    pub fn switches() -> u64 {
        0
    }
}
#[cfg(not(feature = "v8"))]
pub use none::{fire, set_frame_host, switches, with_lent, with_page};

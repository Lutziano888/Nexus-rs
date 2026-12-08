//! Absolutely positioned boxes: containing block and width (CSS 2.1 §10.3.7).

use nexus_css::Position;

use crate::block::{size, Fit};
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::BoxId;

impl Layouter<'_> {
    /// Lays out out-of-flow box `id` against its containing block: the padding box of the nearest
    /// positioned ancestor (the viewport for `fixed` or without one). `avail_w` is the width of its
    /// parent, the space it shrinks into without `left` and `right`.
    pub(crate) fn layout_out_of_flow(&mut self, id: BoxId, avail_w: f32) {
        let r = &self.tree.get(id).style.reset;
        let (cb_w, cb_h) = match self.cbs.last() {
            Some(&cb) if r.position != Position::Fixed => cb,
            _ => (self.vw, Some(self.vh)),
        };
        let left = size(r.inset[3], Some(cb_w));
        let right = size(r.inset[1], Some(cb_w));
        let fit = match (left, right) {
            (Some(l), Some(r)) => Fit::Fill(clamp_len(cb_w - l - r)),
            (Some(o), None) | (None, Some(o)) => Fit::Shrink(clamp_len(cb_w - o)),
            (None, None) => Fit::Shrink(avail_w),
        };
        self.layout_box(id, cb_w, cb_h, fit);
    }
}

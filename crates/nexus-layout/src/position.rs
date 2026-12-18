//! Absolutely positioned boxes: containing block and width (CSS 2.1 §10.3.7).

use nexus_css::{BoxSizing, Position, SizeC};

use crate::block::{border_box_height, max_size, size, Fit};
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::{BoxId, BoxKind, Rect};

impl Layouter<'_> {
    /// Lays out out-of-flow box `id` against its containing block: the padding box of the nearest
    /// positioned or transformed ancestor (for `fixed`: the nearest transformed one); else the viewport. `avail_w` is the width of its
    /// parent, the space it shrinks into without `left` and `right`.
    pub(crate) fn layout_out_of_flow(&mut self, id: BoxId, avail_w: f32) {
        let r = &self.tree.get(id).style.reset;
        let cb = if r.position == Position::Fixed {
            self.cbs.iter().rev().find(|c| c.2)
        } else {
            self.cbs.last()
        };
        let (cb_w, cb_h) = cb.map_or((self.vw, Some(self.vh)), |&(w, h, _)| (w, h));
        // The box needs the height: `top` and `bottom` with an `auto` height, or a percentage one.
        let wants_height = match r.height {
            SizeC::Auto => r.inset[0] != SizeC::Auto && r.inset[2] != SizeC::Auto,
            h => size(h, None).is_none(),
        };
        if cb_h.is_none() && r.position == Position::Absolute && wants_height {
            if let Some(late) = self.late.last_mut() {
                late.push((id, avail_w));
            }
        }
        let left = size(r.inset[3], Some(cb_w));
        let right = size(r.inset[1], Some(cb_w));
        let fit = match (left, right) {
            (Some(l), Some(r)) => Fit::Fill(clamp_len(cb_w - l - r)),
            (Some(o), None) | (None, Some(o)) => Fit::Shrink(clamp_len(cb_w - o)),
            (None, None) => Fit::Shrink(avail_w),
        };
        self.layout_box(id, cb_w, cb_h, fit);
    }

    /// Sets height and position of out-of-flow box `id`, whose `geo.x`/`geo.y` are its static position in
    /// absolute coordinates, against the containing block `cb` (CSS 2.1 §10.6.4). Height first, then x, then y;
    /// an axis without `left`/`right` or `top`/`bottom` keeps its static position.
    pub(crate) fn place_out_of_flow(&mut self, id: BoxId, cb: Rect) {
        let b = self.tree.get(id);
        let r = &b.style.reset;
        let [top, right, bottom, left] = r.inset;
        let top = size(top, Some(cb.height));
        let bottom = size(bottom, Some(cb.height));
        let left = size(left, Some(cb.width));
        let right = size(right, Some(cb.width));
        let border_box = r.box_sizing == BoxSizing::BorderBox;
        let g = b.geo;
        let v_edges = g.border[0] + g.border[2] + g.padding[0] + g.padding[2];
        let content = |v: f32| clamp_len(if border_box { (v - v_edges).max(0.0) } else { v.max(0.0) });
        let mut height = None;
        if !matches!(b.kind, BoxKind::Replaced { .. }) {
            let specified = size(r.height, Some(cb.height)).map(content);
            let stretched = match (r.height, top, bottom) {
                (SizeC::Auto, Some(t), Some(bt)) => {
                    Some(clamp_len(cb.height - t - bt - g.margin[0] - g.margin[2] - v_edges).max(0.0))
                }
                _ => None,
            };
            let min_h = size(r.min_height, Some(cb.height)).map_or(0.0, content);
            let max_h = max_size(r.max_height, Some(cb.height)).map(content);
            height = specified.or(stretched).or(Some(g.height)).map(|h| max_h.map_or(h, |m| h.min(m)).max(min_h));
        }
        let g = &mut self.tree.get_mut(id).geo;
        if let Some(h) = height {
            g.height = clamp_len(h);
        }
        let bb = g.border_box();
        let bbh = border_box_height(g);
        let m = g.margin;
        if let Some(l) = left {
            g.x = clamp_len(cb.x + l + m[3]);
        } else if let Some(rt) = right {
            g.x = clamp_len(cb.x + cb.width - rt - m[1] - bb.width);
        }
        if let Some(t) = top {
            g.y = clamp_len(cb.y + t + m[0]);
        } else if let Some(bt) = bottom {
            g.y = clamp_len(cb.y + cb.height - bt - m[2] - bbh);
        }
    }
}

//! Boxes that do not scroll with the page: `position: fixed` and `sticky` (M7a design §6.6). The layout gives them
//! an [`Anchor`]; with the scroll position it tells how far the box moves from its place in the page.

use crate::tree::Rect;

/// How a box is held against the window while the page scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// `position: fixed`: stays where it is in the window.
    Fixed,
    /// `position: sticky` with `top` and/or `bottom` (px from the window edge): sticks while it is inside `limit`.
    Sticky {
        top: Option<f32>,
        bottom: Option<f32>,
        /// The border box in the page and the content box of its parent: the box never leaves it.
        flow: Rect,
        limit: Rect,
    },
}

impl Anchor {
    /// How far the box is moved down from its place in the page for a window `view_h` px high scrolled by `scroll`
    /// px. Never NaN; for `sticky` never negative with `top`, never positive with only `bottom`.
    pub fn offset(&self, scroll: f32, view_h: f32) -> f32 {
        let scroll = if scroll.is_finite() { scroll.max(0.0) } else { 0.0 };
        let view_h = if view_h.is_finite() { view_h.max(0.0) } else { 0.0 };
        match *self {
            Anchor::Fixed => scroll,
            Anchor::Sticky { top, bottom, flow, limit } => {
                let (flow_top, flow_bottom) = (flow.y, flow.y + flow.height);
                let (limit_top, limit_bottom) = (limit.y, limit.y + limit.height);
                let v = if let Some(t) = top {
                    // Down to the top edge of the window plus `t`, but not out of the parent.
                    (scroll + t - flow_top).clamp(0.0, (limit_bottom - flow_bottom).max(0.0))
                } else if let Some(b) = bottom {
                    (scroll + view_h - b - flow_bottom).clamp((limit_top - flow_top).min(0.0), 0.0)
                } else {
                    0.0
                };
                if v.is_finite() { v } else { 0.0 }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(y: f32, h: f32) -> Rect {
        Rect { x: 0.0, y, width: 100.0, height: h }
    }

    #[test]
    fn fixed_offset_is_the_scroll() {
        assert_eq!(Anchor::Fixed.offset(0.0, 800.0), 0.0);
        assert_eq!(Anchor::Fixed.offset(500.0, 800.0), 500.0);
        assert_eq!(Anchor::Fixed.offset(f32::NAN, 800.0), 0.0);
        assert_eq!(Anchor::Fixed.offset(-5.0, 800.0), 0.0);
    }

    #[test]
    fn sticky_offset_is_clamped() {
        // A bar at y = 100, 20 high, in a parent from 50 to 400, sticking 10 px below the window top.
        let a = Anchor::Sticky { top: Some(10.0), bottom: None, flow: rect(100.0, 20.0), limit: rect(50.0, 350.0) };
        assert_eq!(a.offset(0.0, 800.0), 0.0);
        // Not yet stuck: its place is below the window top + 10.
        assert_eq!(a.offset(90.0, 800.0), 0.0);
        // Stuck: the window top + 10 is at y = 200 → moved down by 100.
        assert_eq!(a.offset(190.0, 800.0), 100.0);
        // At the bottom of the parent (400 - 120 = 280 at most), then it scrolls away.
        assert_eq!(a.offset(1000.0, 800.0), 280.0);
    }

    #[test]
    fn sticky_bottom() {
        // 20 high at y = 1000, sticking at the window bottom: the window shows 0..800 at scroll 0.
        let a = Anchor::Sticky { top: None, bottom: Some(0.0), flow: rect(1000.0, 20.0), limit: rect(500.0, 900.0) };
        assert_eq!(a.offset(0.0, 800.0), -220.0);
        assert_eq!(a.offset(220.0, 800.0), 0.0);
        assert_eq!(a.offset(500.0, 800.0), 0.0);
        // Not above the top of the parent.
        let a = Anchor::Sticky { top: None, bottom: Some(0.0), flow: rect(1000.0, 20.0), limit: rect(990.0, 100.0) };
        assert_eq!(a.offset(0.0, 800.0), -10.0);
    }

    #[test]
    fn sticky_top_wins_over_bottom_and_nan_is_zero() {
        let a = Anchor::Sticky { top: Some(0.0), bottom: Some(0.0), flow: rect(100.0, 20.0), limit: rect(0.0, 1000.0) };
        assert_eq!(a.offset(300.0, 800.0), 200.0);
        let a = Anchor::Sticky { top: Some(f32::NAN), bottom: None, flow: rect(100.0, 20.0), limit: rect(0.0, 1000.0) };
        assert_eq!(a.offset(300.0, 800.0), 0.0);
    }
}

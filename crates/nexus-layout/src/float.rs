//! The float exclusion space of one block formatting context (CSS 2.1 §9.5.1, simplified; M7a design §6.2).
//! All coordinates are px in the coordinates of the formatting context.

use nexus_css::{Clear, Float};

use crate::text::clamp_len;
use crate::tree::Rect;

/// Floats a formatting context keeps track of; more are laid out like inline blocks.
pub(crate) const MAX_FLOATS: usize = 1000;

/// A gap smaller than this counts as no height when asking which floats a line touches.
const EPS: f32 = 0.01;

/// The margin boxes of the floats of one block formatting context.
pub(crate) struct Exclusions {
    left: Vec<Rect>,
    right: Vec<Rect>,
    /// Top edge of the float placed last: a float is never higher than the one before it.
    last_top: f32,
}

fn bottom(r: &Rect) -> f32 {
    r.y + r.height
}

/// Whether `r` takes room somewhere in `[y, y + h)`.
fn touches(r: &Rect, y: f32, h: f32) -> bool {
    r.height > 0.0 && r.y < y + h.max(EPS) && bottom(r) > y
}

impl Exclusions {
    pub(crate) fn new() -> Exclusions {
        Exclusions { left: Vec::new(), right: Vec::new(), last_top: f32::NEG_INFINITY }
    }

    /// The number of floats.
    pub(crate) fn len(&self) -> usize {
        self.left.len() + self.right.len()
    }

    pub(crate) fn is_full(&self) -> bool {
        self.len() >= MAX_FLOATS
    }

    fn all(&self) -> impl Iterator<Item = &Rect> {
        self.left.iter().chain(&self.right)
    }

    /// The free span `(left, right)` within `[x0, x1)` for the rows `[y, y + h)`: right of the left floats and
    /// left of the right floats that touch them. Never narrower than 0 (`left <= right`).
    pub(crate) fn free(&self, y: f32, h: f32, x0: f32, x1: f32) -> (f32, f32) {
        let (y, h, x0, x1) = (clamp_len(y), clamp_len(h), clamp_len(x0), clamp_len(x1));
        let mut l = x0;
        let mut r = x1.max(x0);
        for f in self.left.iter().filter(|f| touches(f, y, h)) {
            l = l.max(f.x + f.width);
        }
        for f in self.right.iter().filter(|f| touches(f, y, h)) {
            r = r.min(f.x);
        }
        (l.min(r), r)
    }

    /// The lowest bottom edge of the floats that touch `[y, y + h)` and the smallest one below `y`: where a
    /// line that does not fit can try again.
    pub(crate) fn next_bottom(&self, y: f32, h: f32) -> Option<f32> {
        let (y, h) = (clamp_len(y), clamp_len(h));
        self.all().filter(|f| touches(f, y, h)).map(bottom).fold(None, |m, b| Some(m.map_or(b, |m: f32| m.min(b))))
    }

    /// Places a float of the margin box `w` × `h` on `side` in `[x0, x1)`, not higher than `min_y`; returns the
    /// top left corner of its margin box (design §6.2). A float that does not fit beside the others moves down to
    /// the next bottom edge; one wider than the container sits flush on its side and overflows.
    pub(crate) fn place(&mut self, side: Float, w: f32, h: f32, min_y: f32, x0: f32, x1: f32) -> (f32, f32) {
        let (w, h) = (clamp_len(w).max(0.0), clamp_len(h).max(0.0));
        let mut y = clamp_len(min_y);
        if self.is_full() {
            // Beyond the limit a float is not tracked: it sits at the top on its side.
            return (clamp_len(if side == Float::Right { x1 - w } else { x0 }), y);
        }
        if self.last_top.is_finite() {
            y = y.max(self.last_top);
        }
        // Every round moves `y` to a bottom edge below it: at most one round per float.
        for _ in 0..=self.len() {
            let (l, r) = self.free(y, h, x0, x1);
            if r - l + 0.01 >= w {
                break;
            }
            match self.next_bottom(y, h) {
                Some(b) if b > y => y = b,
                _ => break,
            }
        }
        let (l, r) = self.free(y, h, x0, x1);
        let x = match side {
            Float::Right => r - w,
            _ => l,
        };
        let rect = Rect { x: clamp_len(x), y, width: w, height: h };
        match side {
            Float::Right => self.right.push(rect),
            _ => self.left.push(rect),
        }
        self.last_top = y;
        (rect.x, y)
    }

    /// The y below which a block with `clear` may start: the lowest bottom edge of the floats it clears;
    /// negative infinity when it clears none.
    pub(crate) fn clear_y(&self, c: Clear) -> f32 {
        let low = |v: &[Rect]| v.iter().map(bottom).fold(f32::NEG_INFINITY, f32::max);
        match c {
            Clear::None => f32::NEG_INFINITY,
            Clear::Left => low(&self.left),
            Clear::Right => low(&self.right),
            Clear::Both => low(&self.left).max(low(&self.right)),
        }
    }

    /// The lowest bottom edge of all floats; negative infinity without floats.
    pub(crate) fn bottom(&self) -> f32 {
        self.all().map(bottom).fold(f32::NEG_INFINITY, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_floats_stack_side_by_side() {
        let mut e = Exclusions::new();
        assert_eq!(e.place(Float::Left, 30.0, 20.0, 0.0, 0.0, 200.0), (0.0, 0.0));
        assert_eq!(e.place(Float::Left, 50.0, 10.0, 0.0, 0.0, 200.0), (30.0, 0.0));
        assert_eq!(e.free(0.0, 5.0, 0.0, 200.0), (80.0, 200.0));
        // Below the shorter one only the first remains.
        assert_eq!(e.free(15.0, 5.0, 0.0, 200.0), (30.0, 200.0));
        assert_eq!(e.free(20.0, 5.0, 0.0, 200.0), (0.0, 200.0));
    }

    #[test]
    fn right_floats_mirror() {
        let mut e = Exclusions::new();
        assert_eq!(e.place(Float::Right, 30.0, 20.0, 0.0, 0.0, 200.0), (170.0, 0.0));
        assert_eq!(e.place(Float::Right, 50.0, 10.0, 0.0, 0.0, 200.0), (120.0, 0.0));
        assert_eq!(e.free(0.0, 5.0, 0.0, 200.0), (0.0, 120.0));
    }

    #[test]
    fn float_too_wide_moves_below() {
        let mut e = Exclusions::new();
        e.place(Float::Left, 120.0, 20.0, 0.0, 0.0, 200.0);
        assert_eq!(e.place(Float::Left, 100.0, 10.0, 0.0, 0.0, 200.0), (0.0, 20.0));
        // Opposite sides compete for the same width.
        let mut e = Exclusions::new();
        e.place(Float::Left, 120.0, 20.0, 0.0, 0.0, 200.0);
        assert_eq!(e.place(Float::Right, 100.0, 10.0, 0.0, 0.0, 200.0), (100.0, 20.0));
    }

    #[test]
    fn wider_than_container_sits_flush_and_overflows() {
        let mut e = Exclusions::new();
        assert_eq!(e.place(Float::Left, 300.0, 10.0, 0.0, 0.0, 200.0), (0.0, 0.0));
        let mut e = Exclusions::new();
        assert_eq!(e.place(Float::Right, 300.0, 10.0, 0.0, 0.0, 200.0), (-100.0, 0.0));
        // With a float in the way it still ends: below the other one, flush.
        let mut e = Exclusions::new();
        e.place(Float::Left, 50.0, 10.0, 0.0, 0.0, 200.0);
        assert_eq!(e.place(Float::Left, 300.0, 10.0, 0.0, 0.0, 200.0), (0.0, 10.0));
    }

    #[test]
    fn not_higher_than_previous_float() {
        let mut e = Exclusions::new();
        e.place(Float::Left, 190.0, 10.0, 0.0, 0.0, 200.0);
        e.place(Float::Left, 100.0, 10.0, 0.0, 0.0, 200.0); // moves to y = 10
        // Room beside the first float is gone, and a narrow one must not slip back up to y = 0.
        assert_eq!(e.place(Float::Right, 5.0, 5.0, 0.0, 0.0, 200.0), (195.0, 10.0));
    }

    #[test]
    fn free_width_between_left_and_right() {
        let mut e = Exclusions::new();
        e.place(Float::Left, 40.0, 30.0, 0.0, 10.0, 210.0);
        e.place(Float::Right, 60.0, 30.0, 0.0, 10.0, 210.0);
        assert_eq!(e.free(0.0, 10.0, 10.0, 210.0), (50.0, 150.0));
        assert_eq!(e.free(30.0, 10.0, 10.0, 210.0), (10.0, 210.0));
        // Floats wider together than the container: no negative span.
        let (l, r) = e.free(0.0, 10.0, 10.0, 60.0);
        assert!(l <= r);
    }

    #[test]
    fn next_bottom_finds_the_lowest_that_narrows() {
        let mut e = Exclusions::new();
        e.place(Float::Left, 10.0, 30.0, 0.0, 0.0, 100.0);
        e.place(Float::Right, 10.0, 20.0, 0.0, 0.0, 100.0);
        assert_eq!(e.next_bottom(0.0, 5.0), Some(20.0));
        assert_eq!(e.next_bottom(20.0, 5.0), Some(30.0));
        assert_eq!(e.next_bottom(30.0, 5.0), None);
    }

    #[test]
    fn clear_y_left_right_both() {
        let mut e = Exclusions::new();
        assert_eq!(e.clear_y(Clear::Both), f32::NEG_INFINITY);
        e.place(Float::Left, 10.0, 30.0, 5.0, 0.0, 100.0);
        e.place(Float::Right, 10.0, 50.0, 5.0, 0.0, 100.0);
        assert_eq!(e.clear_y(Clear::None), f32::NEG_INFINITY);
        assert_eq!(e.clear_y(Clear::Left), 35.0);
        assert_eq!(e.clear_y(Clear::Right), 55.0);
        assert_eq!(e.clear_y(Clear::Both), 55.0);
        assert_eq!(e.bottom(), 55.0);
    }

    #[test]
    fn nan_and_huge_inputs_are_clamped() {
        let mut e = Exclusions::new();
        let (x, y) = e.place(Float::Left, f32::NAN, f32::INFINITY, f32::NAN, f32::NAN, f32::INFINITY);
        assert!(x.is_finite() && y.is_finite());
        let (x, y) = e.place(Float::Right, 1e30, 1e30, 1e30, -1e30, 1e30);
        assert!(x.is_finite() && y.is_finite());
        let (l, r) = e.free(f32::NAN, 1e30, f32::NEG_INFINITY, f32::NAN);
        assert!(l.is_finite() && r.is_finite() && l <= r);
        assert!(e.bottom().is_finite());
    }

    #[test]
    fn thousands_of_floats_end() {
        let mut e = Exclusions::new();
        for _ in 0..MAX_FLOATS {
            e.place(Float::Left, 1.0, 1.0, 0.0, 0.0, 100.0);
        }
        assert!(e.is_full());
        assert_eq!(e.place(Float::Left, 1.0, 1.0, 7.0, 0.0, 100.0), (0.0, 7.0));
        assert_eq!(e.len(), MAX_FLOATS);
    }
}

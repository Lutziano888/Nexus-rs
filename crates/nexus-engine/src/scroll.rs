//! Vertical scroll position of a page, clamped to the content.

/// Scroll state: a position in CSS px within `0 ..= max(0, content - view)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    y: f32,
    content: f32,
    view: f32,
}

impl Scroll {
    /// CSS px per mouse wheel notch.
    pub const WHEEL: f32 = 100.0;
    /// CSS px per arrow key press.
    pub const LINE: f32 = 40.0;

    pub fn new() -> Scroll {
        Scroll::default()
    }

    /// Sets the content and view heights (non-finite values count as 0) and re-clamps.
    pub fn set_extent(&mut self, content: f32, view: f32) {
        self.content = if content.is_finite() { content.max(0.0) } else { 0.0 };
        self.view = if view.is_finite() { view.max(0.0) } else { 0.0 };
        self.y = self.y.clamp(0.0, self.max());
    }

    fn max(&self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    pub fn y(&self) -> f32 {
        self.y
    }

    /// Scrolls by `dy`; true if the position changed. Non-finite `dy` changes nothing.
    pub fn by(&mut self, dy: f32) -> bool {
        dy.is_finite() && self.to(self.y + dy)
    }

    /// Scrolls to `y` (clamped); true if the position changed. Non-finite `y` changes nothing.
    pub fn to(&mut self, y: f32) -> bool {
        if !y.is_finite() {
            return false;
        }
        let y = y.clamp(0.0, self.max());
        let changed = y != self.y;
        self.y = y;
        changed
    }

    /// One page step: 87.5% of the view height, at least [`Scroll::LINE`].
    pub fn page(&self) -> f32 {
        (self.view * 0.875).max(Scroll::LINE)
    }
}

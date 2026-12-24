//! Vertical scroll position of a page, clamped to the content.

/// Scroll state: a position in CSS px within `0 ..= max(0, content - view)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    y: f32,
    /// Where a glide (wheel) is heading; equal to `y` when at rest.
    target: f32,
    /// Where the glide started, how fast it was there (px per second), its age and how long it takes (seconds).
    from: f32,
    speed: f32,
    age: f32,
    takes: f32,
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
        let target = self.target.clamp(0.0, self.max());
        if target != self.target {
            self.head_for(target);
        }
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
        self.target = y;
        changed
    }

    /// How long a glide takes at most and at least, in seconds, and the distances (px) where that begins to hold; between
    /// them it is in proportion. As in Chrome: the wheel turned fast must not lag behind.
    const TAKES: (f32, f32) = (0.2, 0.1);
    const FAR: (f32, f32) = (120.0, 480.0);

    /// Starts a glide from here to `target` at the speed the page has now.
    fn head_for(&mut self, target: f32) {
        let speed = self.speed_now();
        let rest = target - self.y;
        let far = ((rest.abs() - Scroll::FAR.0) / (Scroll::FAR.1 - Scroll::FAR.0)).clamp(0.0, 1.0);
        self.takes = Scroll::TAKES.0 + (Scroll::TAKES.1 - Scroll::TAKES.0) * far;
        // Faster than three times the average and it would run past the end and come back.
        let most = 3.0 * rest.abs() / self.takes;
        self.speed = if speed * rest > 0.0 { speed.clamp(-most, most) } else { speed };
        self.from = self.y;
        self.age = 0.0;
        self.target = target;
    }

    /// The speed of the glide in px per second.
    fn speed_now(&self) -> f32 {
        if !self.gliding() {
            return 0.0;
        }
        let s = (self.age / self.takes).clamp(0.0, 1.0);
        self.speed * (1.0 - 4.0 * s + 3.0 * s * s) + (self.target - self.from) / self.takes * 6.0 * s * (1.0 - s)
    }

    /// Moves the glide target by `dy` (clamped); true if it moved. The position follows with [`Scroll::tick`].
    pub fn glide_by(&mut self, dy: f32) -> bool {
        if !dy.is_finite() {
            return false;
        }
        let t = (self.target + dy).clamp(0.0, self.max());
        let changed = t != self.target;
        if changed {
            self.head_for(t);
        }
        changed
    }

    /// Whether the position has not reached the glide target.
    pub fn gliding(&self) -> bool {
        self.y != self.target
    }

    /// Whether the glide target lies above the position.
    pub fn heads_up(&self) -> bool {
        self.target < self.y
    }

    /// Advances a glide by `dt` seconds; true if the position changed.
    pub fn tick(&mut self, dt: f32) -> bool {
        if !self.gliding() {
            return false;
        }
        self.age += dt.max(0.0);
        let s = self.age / self.takes;
        // A cubic from the start with its speed to the target at rest.
        self.y = if s.is_finite() && s < 1.0 {
            let way = (self.target - self.from) * s * s * (3.0 - 2.0 * s) + self.speed * self.takes * s * (1.0 - s) * (1.0 - s);
            (self.from + way).clamp(0.0, self.max())
        } else {
            self.target
        };
        true
    }

    /// One page step: 87.5% of the view height, at least [`Scroll::LINE`].
    pub fn page(&self) -> f32 {
        (self.view * 0.875).max(Scroll::LINE)
    }
}

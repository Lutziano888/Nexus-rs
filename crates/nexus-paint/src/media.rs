//! The controls of `<video controls>` and `<audio controls>`: a bar along the bottom of the box with a play/pause
//! button, the time, a progress bar and a mute button, drawn from the state of the media (see [`MediaView`]). The
//! window turns a click into an action with [`hit`], which uses the same geometry.

use std::sync::Arc;

use nexus_css::Rgba;
use nexus_layout::Rect;

use crate::list::{DisplayList, Item, Radii};

/// What the controls show of one media element.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MediaView {
    pub paused: bool,
    pub ended: bool,
    /// Seconds.
    pub time: f64,
    /// Seconds; `NaN` while unknown.
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    /// The file is on its way.
    pub loading: bool,
    /// The file cannot be played.
    pub failed: bool,
}

/// Height of the bar in CSS px.
pub const BAR_HEIGHT: f32 = 36.0;
const BUTTON: f32 = 36.0;
const DOT: f32 = 2.0;
const GLYPH_W: f32 = 4.0 * DOT;

const BAR: Rgba = Rgba { r: 20, g: 20, b: 20, a: 190 };
const WHITE: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };
const TRACK: Rgba = Rgba { r: 255, g: 255, b: 255, a: 80 };
const DIM: Rgba = Rgba { r: 255, g: 255, b: 255, a: 120 };
const FILL: Rgba = Rgba { r: 0, g: 117, b: 255, a: 255 };

/// The parts of the bar inside the content box `content`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub bar: Rect,
    pub play: Rect,
    /// Where the time is written (empty when the box is too narrow).
    pub time: Rect,
    pub track: Rect,
    pub mute: Rect,
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect { x, y, width: width.max(0.0), height: height.max(0.0) }
}

/// The bar of a box with content box `c`, or `None` when the box is too small for one.
pub fn bar(c: Rect) -> Option<Bar> {
    if c.width < BUTTON + 8.0 || c.height < BAR_HEIGHT {
        return None;
    }
    let bar = rect(c.x, c.y + c.height - BAR_HEIGHT, c.width, BAR_HEIGHT);
    let play = rect(bar.x, bar.y, BUTTON, BAR_HEIGHT);
    let mute = rect(bar.x + bar.width - BUTTON, bar.y, BUTTON, BAR_HEIGHT);
    // The time ("0:00 / 0:00" is 11 glyphs) only when it leaves room for a progress bar.
    let time_w = 11.0 * GLYPH_W;
    let room = bar.width - 2.0 * BUTTON - 24.0;
    let time = if room > time_w + 40.0 { rect(play.x + BUTTON + 4.0, bar.y, time_w, BAR_HEIGHT) } else { rect(0.0, 0.0, 0.0, 0.0) };
    let left = if time.width > 0.0 { time.x + time.width + 10.0 } else { play.x + BUTTON + 4.0 };
    let track = rect(left, bar.y, mute.x - left - 6.0, BAR_HEIGHT);
    Some(Bar { bar, play, time, track, mute })
}

/// What a click on the controls does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// Not on the bar (the click plays or pauses, as in browsers).
    Surface,
    Play,
    /// Seek to this fraction (0 to 1) of the duration.
    Seek(f32),
    Mute,
    /// On the bar, but on nothing.
    Bar,
}

/// What a click at (`x`, `y`) means in a box with content box `c` (the same document coordinates).
pub fn hit(c: Rect, controls: bool, x: f32, y: f32) -> Hit {
    let Some(b) = bar(c).filter(|_| controls) else { return Hit::Surface };
    let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
    if !inside(b.bar) {
        return Hit::Surface;
    }
    if inside(b.play) {
        Hit::Play
    } else if inside(b.mute) {
        Hit::Mute
    } else if x >= b.track.x && x < b.track.x + b.track.width && b.track.width > 0.0 {
        Hit::Seek(((x - b.track.x) / b.track.width).clamp(0.0, 1.0))
    } else {
        Hit::Bar
    }
}

/// Rows of a 3×5 glyph, top first, bit 2 the left column.
fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        ':' => [0, 2, 0, 2, 0],
        '/' => [1, 1, 2, 4, 4],
        '-' => [0, 0, 7, 0, 0],
        _ => [0; 5],
    }
}

/// `m:ss`, or `h:mm:ss` from an hour on; `--:--` for what is not a time.
fn clock(t: f64) -> String {
    if !t.is_finite() || t < 0.0 {
        return "--:--".into();
    }
    let s = t as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn text(list: &mut DisplayList, s: &str, x: f32, y: f32, color: Rgba) {
    let mut x = x;
    for c in s.chars() {
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in 0..3 {
                if bits >> (2 - col) & 1 == 1 {
                    list.push(Item::Rect { rect: rect(x + col as f32 * DOT, y + row as f32 * DOT, DOT, DOT), color, radii: Radii::default() });
                }
            }
        }
        x += GLYPH_W;
    }
}

fn poly(list: &mut DisplayList, pts: &[[f32; 2]], color: Rgba) {
    list.push(Item::Polygon { points: Arc::from(pts), color });
}

fn round(r: f32) -> Radii {
    Radii([[r, r]; 4])
}

/// Paints the bar over the box `c`; without `view` the media is not started (paused, time 0).
pub(crate) fn paint(list: &mut DisplayList, c: Rect, view: Option<&MediaView>) {
    let Some(b) = bar(c) else { return };
    let v = view.copied().unwrap_or(MediaView { paused: true, duration: f64::NAN, volume: 1.0, loading: true, ..MediaView::default() });
    let ink = if v.failed { DIM } else { WHITE };
    list.push(Item::Rect { rect: b.bar, color: BAR, radii: Radii::default() });
    // Play or pause.
    let (cx, cy) = (b.play.x + b.play.width / 2.0, b.play.y + b.play.height / 2.0);
    if v.paused || v.ended {
        poly(list, &[[cx - 5.0, cy - 8.0], [cx - 5.0, cy + 8.0], [cx + 8.0, cy]], ink);
    } else {
        list.push(Item::Rect { rect: rect(cx - 6.0, cy - 8.0, 4.0, 16.0), color: ink, radii: Radii::default() });
        list.push(Item::Rect { rect: rect(cx + 2.0, cy - 8.0, 4.0, 16.0), color: ink, radii: Radii::default() });
    }
    // Time.
    if b.time.width > 0.0 {
        let label = if v.failed { "--:-- / --:--".to_owned() } else { format!("{} / {}", clock(v.time), clock(v.duration)) };
        text(list, &label, b.time.x, b.time.y + (BAR_HEIGHT - 5.0 * DOT) / 2.0, ink);
    }
    // Progress.
    if b.track.width > 4.0 {
        let ty = b.track.y + BAR_HEIGHT / 2.0 - 2.0;
        list.push(Item::Rect { rect: rect(b.track.x, ty, b.track.width, 4.0), color: TRACK, radii: round(2.0) });
        let frac = if v.duration.is_finite() && v.duration > 0.0 { (v.time / v.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
        if frac > 0.0 {
            list.push(Item::Rect { rect: rect(b.track.x, ty, (b.track.width * frac).max(4.0), 4.0), color: FILL, radii: round(2.0) });
        }
        if !v.failed {
            list.push(Item::Rect { rect: rect(b.track.x + b.track.width * frac - 5.0, ty - 3.0, 10.0, 10.0), color: WHITE, radii: round(5.0) });
        }
    }
    // Loudspeaker: a box and a cone, crossed out when muted.
    let (mx, my) = (b.mute.x + b.mute.width / 2.0, b.mute.y + b.mute.height / 2.0);
    list.push(Item::Rect { rect: rect(mx - 9.0, my - 3.0, 5.0, 6.0), color: ink, radii: Radii::default() });
    poly(list, &[[mx - 4.0, my - 3.0], [mx + 2.0, my - 8.0], [mx + 2.0, my + 8.0], [mx - 4.0, my + 3.0]], ink);
    if v.muted || v.volume <= 0.0 {
        poly(list, &[[mx + 5.0, my - 4.0], [mx + 7.0, my - 6.0], [mx + 11.0, my + 4.0], [mx + 9.0, my + 6.0]], Rgba { r: 255, g: 90, b: 90, a: 255 });
    } else {
        list.push(Item::Rect { rect: rect(mx + 5.0, my - 3.0, 2.0, 6.0), color: ink, radii: Radii::default() });
        list.push(Item::Rect { rect: rect(mx + 9.0, my - 6.0, 2.0, 12.0), color: ink, radii: Radii::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Rect = Rect { x: 10.0, y: 20.0, width: 320.0, height: 180.0 };

    #[test]
    fn the_bar_lies_along_the_bottom() {
        let b = bar(C).unwrap();
        assert_eq!(b.bar, Rect { x: 10.0, y: 164.0, width: 320.0, height: 36.0 });
        assert!(b.play.x < b.time.x && b.time.x + b.time.width < b.track.x && b.track.x + b.track.width < b.mute.x);
        assert!(bar(Rect { height: 30.0, ..C }).is_none());
        assert!(bar(Rect { width: 30.0, ..C }).is_none());
        // Narrow: no time, the progress bar stays.
        let n = bar(Rect { width: 140.0, ..C }).unwrap();
        assert_eq!(n.time.width, 0.0);
        assert!(n.track.width > 20.0);
    }

    #[test]
    fn clicks_on_the_bar_pick_the_part() {
        let b = bar(C).unwrap();
        assert_eq!(hit(C, true, 20.0, 100.0), Hit::Surface);
        assert_eq!(hit(C, true, 20.0, 180.0), Hit::Play);
        assert_eq!(hit(C, true, 320.0, 180.0), Hit::Mute);
        let mid = b.track.x + b.track.width / 2.0;
        match hit(C, true, mid, 180.0) {
            Hit::Seek(f) => assert!((f - 0.5).abs() < 0.01),
            h => panic!("{h:?}"),
        }
        assert_eq!(hit(C, true, b.track.x - 1.0, 180.0), Hit::Bar);
        // Without controls everything is the surface.
        assert_eq!(hit(C, false, 20.0, 180.0), Hit::Surface);
    }

    #[test]
    fn clock_formats_times() {
        assert_eq!(clock(3.9), "0:03");
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(f64::NAN), "--:--");
    }

    #[test]
    fn painting_adds_items_for_every_part() {
        let mut list = DisplayList::default();
        paint(&mut list, C, Some(&MediaView { paused: true, time: 1.0, duration: 2.0, volume: 1.0, ..MediaView::default() }));
        assert!(list.items.len() > 20);
        let mut small = DisplayList::default();
        paint(&mut small, Rect { height: 20.0, ..C }, None);
        assert!(small.items.is_empty());
    }
}

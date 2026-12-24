//! Diagnostics: `NEXUS_DRIVE=<file>` drives the window without a mouse, for tests on a real desktop. One step per
//! line, `<seconds after start> <command>`: `click <x> <y>` (CSS px in the page's viewport), `move <x> <y>` (the mouse,
//! without a click), `right <x> <y>` (the right button), `down <x> <y>` and `up <x> <y>` (the button, for dragging), `scroll <dy>` (like the wheel), `tap <css selector>` (scrolls to the first shown element that
//! matches and clicks it like the mouse), `type <text>` and `key <name>` (`Enter`, `Tab`; like the keyboard),
//! `shot <file.png>`
//! (the page as it was last drawn), `window <file.png>` (the whole window with the bar), `eval <file.js>` (runs on the shown page, console printed)
//! or `quit`. Lines that do not parse are skipped; `#` starts a comment.
//!
//! A driven window does not take the focus and ignores the real mouse and keyboard: it may open over what someone
//! is doing, and their clicks and typing must not end up in the page under test.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nexus_engine::Page;

#[derive(Debug, PartialEq)]
pub enum Command {
    Click(f32, f32),
    /// The right button.
    Right(f32, f32),
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    /// Like the mouse wheel: CSS px, down is positive.
    Scroll(f32),
    Tap(String),
    /// Types the text where the keyboard is.
    Type(String),
    /// Presses a key by its name in scripts.
    Key(String),
    Shot(PathBuf),
    Window(PathBuf),
    Eval(PathBuf),
    Quit,
}

/// The steps still to run, soonest last.
#[derive(Default)]
pub struct Drive {
    steps: Vec<(Instant, Command)>,
    /// `NEXUS_DRIVE` is set: the window is driven, not used.
    pub on: bool,
}

impl Drive {
    pub fn from_env(start: Instant) -> Drive {
        let text = std::env::var_os("NEXUS_DRIVE").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        Drive { on: std::env::var_os("NEXUS_DRIVE").is_some(), ..Drive::parse(&text, start) }
    }

    fn parse(text: &str, start: Instant) -> Drive {
        let mut steps: Vec<(Instant, Command)> = text.lines().filter_map(|l| step(l, start)).collect();
        steps.sort_by_key(|s| std::cmp::Reverse(s.0));
        Drive { steps, on: false }
    }

    /// When the next step is due.
    pub fn next(&self) -> Option<Instant> {
        self.steps.last().map(|s| s.0)
    }

    /// The next step, if it is due at `now`.
    pub fn due(&mut self, now: Instant) -> Option<Command> {
        if self.next().is_none_or(|t| t > now) {
            return None;
        }
        self.steps.pop().map(|s| s.1)
    }
}

fn step(line: &str, start: Instant) -> Option<(Instant, Command)> {
    let (secs, rest) = line.trim().split_once(' ')?;
    let at = start + Duration::try_from_secs_f32(secs.parse().ok()?).ok()?;
    let (name, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
    let command = match name {
        "click" => {
            let (x, y) = arg.trim().split_once(' ')?;
            Command::Click(x.trim().parse().ok()?, y.trim().parse().ok()?)
        }
        "move" | "down" | "up" | "right" => {
            let (x, y) = arg.trim().split_once(' ')?;
            let (x, y) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
            match name {
                "move" => Command::Move(x, y),
                "down" => Command::Down(x, y),
                "right" => Command::Right(x, y),
                _ => Command::Up(x, y),
            }
        }
        "scroll" => Command::Scroll(arg.trim().parse().ok()?),
        "tap" if !arg.is_empty() => Command::Tap(arg.trim().to_string()),
        "type" if !arg.is_empty() => Command::Type(arg.to_string()),
        "key" if !arg.is_empty() => Command::Key(arg.trim().to_string()),
        "shot" if !arg.is_empty() => Command::Shot(PathBuf::from(arg.trim())),
        "window" if !arg.is_empty() => Command::Window(PathBuf::from(arg.trim())),
        "eval" if !arg.is_empty() => Command::Eval(PathBuf::from(arg.trim())),
        "quit" => Command::Quit,
        _ => return None,
    };
    Some((at, command))
}

/// Where `tap` clicks: the first element matching `selector` that the mouse can reach. Returns the scroll position that
/// shows it and the point in the window (CSS px).
pub fn tap_target(page: &Page, selector: &str, scroll: f32, view_h: f32) -> Option<(f32, f32, f32)> {
    let list = nexus_css::parse_selector_list(selector).ok()?;
    let rects: std::collections::HashMap<usize, [f32; 4]> = page.node_rects().into_iter().collect();
    let last = (page.content_height() - view_h).max(0.0);
    page.doc.descendants(page.doc.root()).filter(|&n| page.doc.element(n).is_some()).find_map(|n| {
        let [x, y, w, h] = *rects.get(&n.index())?;
        if w < 1.0 || h < 1.0 || !list.0.iter().any(|s| nexus_css::matches(s, &page.doc, n)) {
            return None;
        }
        let to = if y >= scroll && y + h <= scroll + view_h { scroll } else { (y + h / 2.0 - view_h / 2.0).clamp(0.0, last) };
        // A link broken over lines may have a gap in its middle.
        [(0.5, 0.5), (0.25, 0.25), (0.1, 0.2), (0.1, 0.8)].iter().find_map(|(fx, fy)| {
            let (px, py) = (x + w * fx, y + h * fy);
            let hit = page.element_at_scrolled(px, py, to, view_h)?;
            page.doc.is_inclusive_descendant(hit, n).then_some((to, px, py - to))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_finds_the_first_reachable_element_and_scrolls_to_it() {
        let mut fonts = crate::tests::test_fonts();
        let device = nexus_css::Device { width: 400.0, height: 300.0, scale: 1.0, dark: false };
        let html = "<body style='margin:0'><a class=x style='display:none'>a</a><div style='height:1000px'></div>\
                    <a class=x style='display:block;height:20px'>b</a><div style='height:1000px'></div>";
        let mut page = Page::load(html.as_bytes(), None, None, &nexus_engine::NoLoader, &device);
        page.layout(&mut fonts);
        page.paint(&fonts);
        assert_eq!(tap_target(&page, "a.x", 0.0, 300.0), Some((860.0, 200.0, 150.0)));
        assert_eq!(tap_target(&page, "a.y", 0.0, 300.0), None);
    }

    #[test]
    fn steps_run_in_time_order_and_only_when_due() {
        let start = Instant::now();
        let mut d = Drive::parse("2 quit\n# note\n1 click 3 4.5\nbad line\n1.5 shot a b.png\n", start);
        assert_eq!(d.due(start), None);
        let later = start + Duration::from_secs(3);
        assert_eq!(d.due(later), Some(Command::Click(3.0, 4.5)));
        assert_eq!(d.due(later), Some(Command::Shot("a b.png".into())));
        assert_eq!(d.due(later), Some(Command::Quit));
        assert_eq!(d.due(later), None);
    }
}

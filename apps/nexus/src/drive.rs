//! Diagnostics: `NEXUS_DRIVE=<file>` drives the window without a mouse, for tests on a real desktop. One step per
//! line, `<seconds after start> <command>`: `click <x> <y>` (CSS px in the page's viewport), `move <x> <y>` (the mouse,
//! without a click), `scroll <dy>` (like the wheel), `shot <file.png>`
//! (the page as it was last drawn), `eval <file.js>` (runs on the shown page, console printed)
//! or `quit`. Lines that do not parse are skipped; `#` starts a comment.
//!
//! A driven window does not take the focus and ignores the real mouse and keyboard: it may open over what someone
//! is doing, and their clicks and typing must not end up in the page under test.

use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Command {
    Click(f32, f32),
    Move(f32, f32),
    /// Like the mouse wheel: CSS px, down is positive.
    Scroll(f32),
    Shot(PathBuf),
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
        "move" => {
            let (x, y) = arg.trim().split_once(' ')?;
            Command::Move(x.trim().parse().ok()?, y.trim().parse().ok()?)
        }
        "scroll" => Command::Scroll(arg.trim().parse().ok()?),
        "shot" if !arg.is_empty() =>Command::Shot(PathBuf::from(arg.trim())),
        "eval" if !arg.is_empty() => Command::Eval(PathBuf::from(arg.trim())),
        "quit" => Command::Quit,
        _ => return None,
    };
    Some((at, command))
}

#[cfg(test)]
mod tests {
    use super::*;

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

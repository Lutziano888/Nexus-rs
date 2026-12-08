//! Pure decisions of the window's input handling: which history step a key or button stands for, the mouse cursor
//! icon, and where the mouse is on the page. No window, no session.

use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use crate::bar::BarPart;

/// A step in the history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Back,
    Forward,
}

/// Alt+← and Alt+→. AltGr arrives as Ctrl+Alt, so Ctrl rules it out.
pub fn history_key(key: &Key, alt: bool, ctrl: bool) -> Option<Step> {
    if !alt || ctrl {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(Step::Back),
        Key::Named(NamedKey::ArrowRight) => Some(Step::Forward),
        _ => None,
    }
}

/// Whether the repeats of a held key are ignored: Enter and Alt+←/→ start one load, not one per repeat.
pub fn ignores_repeat(key: &Key, alt: bool, ctrl: bool) -> bool {
    matches!(key, Key::Named(NamedKey::Enter)) || history_key(key, alt, ctrl).is_some()
}

/// The step a click on `part` of the bar stands for: only an active button steps.
pub fn button_step(part: BarPart, can_back: bool, can_forward: bool) -> Option<Step> {
    match part {
        BarPart::Back if can_back => Some(Step::Back),
        BarPart::Forward if can_forward => Some(Step::Forward),
        _ => None,
    }
}

/// The cursor over `part` of the bar: a hand over an active button, the text cursor over the field.
pub fn bar_cursor(part: BarPart, can_back: bool, can_forward: bool) -> CursorIcon {
    match part {
        BarPart::Field => CursorIcon::Text,
        BarPart::Back | BarPart::Forward if button_step(part, can_back, can_forward).is_some() => CursorIcon::Pointer,
        _ => CursorIcon::Default,
    }
}

/// The cursor over the page: a hand over a link.
pub fn page_cursor(over_link: bool) -> CursorIcon {
    if over_link { CursorIcon::Pointer } else { CursorIcon::Default }
}

/// The mouse position (device px, window) as a point of the page in CSS px: below the bar, plus the scroll.
pub fn page_point(x: f64, y: f64, scale: f32, bar_px: u32, scroll_y: f32) -> (f32, f32) {
    (x as f32 / scale, (y - bar_px as f64) as f32 / scale + scroll_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_arrows_step_through_the_history() {
        let left = Key::Named(NamedKey::ArrowLeft);
        let right = Key::Named(NamedKey::ArrowRight);
        assert_eq!(history_key(&left, true, false), Some(Step::Back));
        assert_eq!(history_key(&right, true, false), Some(Step::Forward));
        // Plain arrows edit the field or scroll; AltGr (Ctrl+Alt) and Ctrl alone are not Alt.
        assert_eq!(history_key(&left, false, false), None);
        assert_eq!(history_key(&left, true, true), None);
        assert_eq!(history_key(&right, false, true), None);
        assert_eq!(history_key(&Key::Named(NamedKey::ArrowUp), true, false), None);
        assert_eq!(history_key(&Key::Character("a".into()), true, false), None);
    }

    #[test]
    fn held_enter_and_history_keys_act_once() {
        let left = Key::Named(NamedKey::ArrowLeft);
        assert!(ignores_repeat(&Key::Named(NamedKey::Enter), false, false));
        assert!(ignores_repeat(&left, true, false));
        assert!(ignores_repeat(&Key::Named(NamedKey::ArrowRight), true, false));
        // Held arrows move the caret or scroll, held letters type, AltGr+arrow is no history key.
        assert!(!ignores_repeat(&left, false, false));
        assert!(!ignores_repeat(&left, true, true));
        assert!(!ignores_repeat(&Key::Named(NamedKey::ArrowDown), true, false));
        assert!(!ignores_repeat(&Key::Named(NamedKey::Backspace), false, false));
        assert!(!ignores_repeat(&Key::Character("a".into()), false, false));
    }

    #[test]
    fn only_active_buttons_step() {
        assert_eq!(button_step(BarPart::Back, true, false), Some(Step::Back));
        assert_eq!(button_step(BarPart::Back, false, true), None);
        assert_eq!(button_step(BarPart::Forward, false, true), Some(Step::Forward));
        assert_eq!(button_step(BarPart::Forward, true, false), None);
        assert_eq!(button_step(BarPart::Field, true, true), None);
        assert_eq!(button_step(BarPart::None, true, true), None);
    }

    #[test]
    fn cursor_icons() {
        assert_eq!(bar_cursor(BarPart::Back, true, false), CursorIcon::Pointer);
        assert_eq!(bar_cursor(BarPart::Back, false, true), CursorIcon::Default);
        assert_eq!(bar_cursor(BarPart::Forward, false, true), CursorIcon::Pointer);
        assert_eq!(bar_cursor(BarPart::Forward, true, false), CursorIcon::Default);
        assert_eq!(bar_cursor(BarPart::Field, false, false), CursorIcon::Text);
        assert_eq!(bar_cursor(BarPart::None, true, true), CursorIcon::Default);
        assert_eq!(page_cursor(true), CursorIcon::Pointer);
        assert_eq!(page_cursor(false), CursorIcon::Default);
    }

    #[test]
    fn page_points_lie_below_the_bar_and_move_with_the_scroll() {
        assert_eq!(page_point(100.0, 40.0, 1.0, 40, 0.0), (100.0, 0.0));
        assert_eq!(page_point(100.0, 90.0, 1.0, 40, 300.0), (100.0, 350.0));
        // At 125% the bar is 50 device px: 50 device px below it are 40 CSS px, plus the scroll of 10.
        assert_eq!(page_point(125.0, 100.0, 1.25, 50, 10.0), (100.0, 50.0));
    }
}

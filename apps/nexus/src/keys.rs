//! Key presses, and what the scripts of a page read of them.

use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

/// A key going down: what of winit's event the browser uses (that one can only come from a real keyboard).
#[derive(Clone, Debug)]
pub struct Press {
    pub logical_key: Key,
    pub code: Option<KeyCode>,
    pub text: Option<String>,
    pub repeat: bool,
}

impl From<&KeyEvent> for Press {
    fn from(e: &KeyEvent) -> Press {
        let code = match e.physical_key {
            PhysicalKey::Code(c) => Some(c),
            PhysicalKey::Unidentified(_) => None,
        };
        Press { logical_key: e.logical_key.clone(), code, text: e.text.as_ref().map(|t| t.to_string()), repeat: e.repeat }
    }
}

impl Press {
    /// The presses that type `text`.
    pub fn typing(text: &str) -> Vec<Press> {
        text.chars()
            .map(|c| {
                let logical_key = if c == ' ' { Key::Named(NamedKey::Space) } else { Key::Character(c.to_string().into()) };
                Press { logical_key, code: code_of(c), text: Some(c.to_string()), repeat: false }
            })
            .collect()
    }

    /// The press of a key by its name in scripts (`Enter`, `Tab`, `ArrowDown`).
    pub fn named(name: &str) -> Option<Press> {
        let (key, code) = NAMED.iter().find(|(k, ..)| format!("{k:?}") == name).map(|&(k, c, _)| (k, c))?;
        Some(Press { logical_key: Key::Named(key), code: Some(code), text: None, repeat: false })
    }

    /// `key`: the character, or the name of the key. `None` for keys scripts hear nothing of.
    pub fn name(&self) -> Option<String> {
        Some(match &self.logical_key {
            Key::Character(c) => c.to_string(),
            Key::Named(NamedKey::Space) => " ".to_owned(),
            Key::Named(NamedKey::Super) => "Meta".to_owned(),
            Key::Named(n) => format!("{n:?}"),
            Key::Dead(_) => "Dead".to_owned(),
            Key::Unidentified(_) => return None,
        })
    }

    /// `code`: the place of the key, named after what a US keyboard has there.
    pub fn code_name(&self) -> String {
        match self.code {
            Some(KeyCode::SuperLeft) => "MetaLeft".to_owned(),
            Some(KeyCode::SuperRight) => "MetaRight".to_owned(),
            Some(c) => format!("{c:?}"),
            None => String::new(),
        }
    }

    /// The old `keyCode` of `keydown` and `keyup`, which many pages still ask for; 0 if there is none.
    pub fn key_code(&self) -> u32 {
        if let Key::Named(n) = &self.logical_key {
            return NAMED.iter().find(|(k, ..)| k == n).map_or(0, |k| k.2);
        }
        if let Key::Character(c) = &self.logical_key
            && let Some(c @ 'A'..='Z') = c.chars().next().map(|c| c.to_ascii_uppercase())
        {
            return c as u32;
        }
        let Some(code) = self.code else { return 0 };
        let name = format!("{code:?}");
        let digit = |prefix: &str| name.strip_prefix(prefix).and_then(|d| d.parse::<u32>().ok()).filter(|d| *d < 10);
        if let Some(d) = digit("Digit") {
            return 48 + d;
        }
        if let Some(d) = digit("Numpad") {
            return 96 + d;
        }
        PLACES.iter().find(|p| p.0 == code).map_or(0, |p| p.1)
    }

    /// `charCode` (and `keyCode`) of `keypress`.
    pub fn char_code(&self) -> u32 {
        match &self.logical_key {
            Key::Character(c) => c.chars().next().map_or(0, u32::from),
            Key::Named(NamedKey::Enter) => 13,
            Key::Named(NamedKey::Space) => 32,
            _ => 0,
        }
    }
}

const NAMED: [(NamedKey, KeyCode, u32); 35] = [
    (NamedKey::Backspace, KeyCode::Backspace, 8),
    (NamedKey::Tab, KeyCode::Tab, 9),
    (NamedKey::Enter, KeyCode::Enter, 13),
    (NamedKey::Shift, KeyCode::ShiftLeft, 16),
    (NamedKey::Control, KeyCode::ControlLeft, 17),
    (NamedKey::Alt, KeyCode::AltLeft, 18),
    (NamedKey::AltGraph, KeyCode::AltRight, 225),
    (NamedKey::Pause, KeyCode::Pause, 19),
    (NamedKey::CapsLock, KeyCode::CapsLock, 20),
    (NamedKey::Escape, KeyCode::Escape, 27),
    (NamedKey::Space, KeyCode::Space, 32),
    (NamedKey::PageUp, KeyCode::PageUp, 33),
    (NamedKey::PageDown, KeyCode::PageDown, 34),
    (NamedKey::End, KeyCode::End, 35),
    (NamedKey::Home, KeyCode::Home, 36),
    (NamedKey::ArrowLeft, KeyCode::ArrowLeft, 37),
    (NamedKey::ArrowUp, KeyCode::ArrowUp, 38),
    (NamedKey::ArrowRight, KeyCode::ArrowRight, 39),
    (NamedKey::ArrowDown, KeyCode::ArrowDown, 40),
    (NamedKey::Insert, KeyCode::Insert, 45),
    (NamedKey::Delete, KeyCode::Delete, 46),
    (NamedKey::Super, KeyCode::SuperLeft, 91),
    (NamedKey::ContextMenu, KeyCode::ContextMenu, 93),
    (NamedKey::F1, KeyCode::F1, 112),
    (NamedKey::F2, KeyCode::F2, 113),
    (NamedKey::F3, KeyCode::F3, 114),
    (NamedKey::F4, KeyCode::F4, 115),
    (NamedKey::F5, KeyCode::F5, 116),
    (NamedKey::F6, KeyCode::F6, 117),
    (NamedKey::F7, KeyCode::F7, 118),
    (NamedKey::F8, KeyCode::F8, 119),
    (NamedKey::F9, KeyCode::F9, 120),
    (NamedKey::F10, KeyCode::F10, 121),
    (NamedKey::F11, KeyCode::F11, 122),
    (NamedKey::F12, KeyCode::F12, 123),
];

const PLACES: [(KeyCode, u32); 16] = [
    (KeyCode::NumpadMultiply, 106),
    (KeyCode::NumpadAdd, 107),
    (KeyCode::NumpadSubtract, 109),
    (KeyCode::NumpadDecimal, 110),
    (KeyCode::NumpadDivide, 111),
    (KeyCode::Semicolon, 186),
    (KeyCode::Equal, 187),
    (KeyCode::Comma, 188),
    (KeyCode::Minus, 189),
    (KeyCode::Period, 190),
    (KeyCode::Slash, 191),
    (KeyCode::Backquote, 192),
    (KeyCode::BracketLeft, 219),
    (KeyCode::Backslash, 220),
    (KeyCode::BracketRight, 221),
    (KeyCode::Quote, 222),
];

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF, KeyCode::KeyG, KeyCode::KeyH, KeyCode::KeyI,
    KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL, KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR,
    KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU, KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX, KeyCode::KeyY, KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7,
    KeyCode::Digit8, KeyCode::Digit9,
];

fn code_of(c: char) -> Option<KeyCode> {
    match c.to_ascii_lowercase() {
        ' ' => Some(KeyCode::Space),
        l @ 'a'..='z' => Some(LETTERS[(l as u8 - b'a') as usize]),
        d @ '0'..='9' => Some(DIGITS[(d as u8 - b'0') as usize]),
        '.' => Some(KeyCode::Period),
        ',' => Some(KeyCode::Comma),
        '-' => Some(KeyCode::Minus),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Chrome reports them on a German keyboard.
    #[test]
    fn scripts_read_the_usual_names_and_numbers() {
        let of = |p: &Press| (p.name().unwrap(), p.code_name(), p.key_code(), p.char_code());
        let typed = Press::typing("aZ1 .");
        let want = [("a", "KeyA", 65, 97), ("Z", "KeyZ", 90, 90), ("1", "Digit1", 49, 49), (" ", "Space", 32, 32), (".", "Period", 190, 46)];
        for (p, (k, c, down, ch)) in typed.iter().zip(want) {
            assert_eq!(of(p), (k.to_owned(), c.to_owned(), down, ch));
        }
        // Where a US keyboard has the Z.
        let z = Press { logical_key: Key::Character("y".into()), code: Some(KeyCode::KeyZ), text: None, repeat: false };
        assert_eq!(of(&z), ("y".to_owned(), "KeyZ".to_owned(), 89, 121));
        assert_eq!(of(&Press::named("Enter").unwrap()), ("Enter".to_owned(), "Enter".to_owned(), 13, 13));
        assert_eq!(of(&Press::named("ArrowDown").unwrap()), ("ArrowDown".to_owned(), "ArrowDown".to_owned(), 40, 0));
        let pad = Press { logical_key: Key::Character("7".into()), code: Some(KeyCode::Numpad7), text: None, repeat: false };
        assert_eq!(pad.key_code(), 103);
        assert!(Press::named("Nothing").is_none());
    }
}

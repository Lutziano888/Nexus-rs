//! The built-in user-agent stylesheet (`ua.css`), parsed once on first use.

use std::sync::OnceLock;

use crate::stylesheet::{parse_stylesheet, Origin, Stylesheet};

const UA_CSS: &str = include_str!("ua.css");

/// What quirks mode changes (a subset of Blink's `quirks.css`): tables do not inherit the text properties of what is
/// around them. Put it after [`ua_stylesheet`] for a document in (limited) quirks mode.
const QUIRKS_CSS: &str = "table { font-size: initial; font-weight: initial; font-style: initial; line-height: initial; \
                          white-space: initial; text-align: initial; }";

pub fn ua_quirks_stylesheet() -> &'static Stylesheet {
    static SHEET: OnceLock<Stylesheet> = OnceLock::new();
    SHEET.get_or_init(|| parse_stylesheet(QUIRKS_CSS, Origin::UserAgent))
}

/// The user-agent stylesheet; put it first in the sheet list passed to the cascade.
pub fn ua_stylesheet() -> &'static Stylesheet {
    static SHEET: OnceLock<Stylesheet> = OnceLock::new();
    SHEET.get_or_init(|| parse_stylesheet(UA_CSS, Origin::UserAgent))
}

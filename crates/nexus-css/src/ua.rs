//! The built-in user-agent stylesheet (`ua.css`), parsed once on first use.

use std::sync::OnceLock;

use crate::stylesheet::{parse_stylesheet, Origin, Stylesheet};

const UA_CSS: &str = include_str!("ua.css");

/// The user-agent stylesheet; put it first in the sheet list passed to the cascade.
pub fn ua_stylesheet() -> &'static Stylesheet {
    static SHEET: OnceLock<Stylesheet> = OnceLock::new();
    SHEET.get_or_init(|| parse_stylesheet(UA_CSS, Origin::UserAgent))
}

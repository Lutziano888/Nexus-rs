//! Nexus text: font lookup with Chrome's default families, font metrics, shaping.

mod fonts;
mod store;
pub mod testfont;

pub use fonts::{FaceId, Family, FontMetrics, Fonts, GroupId, MAX_FONT_SIZE};

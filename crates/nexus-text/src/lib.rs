//! Nexus text: font lookup with Chrome's default families, font metrics, shaping with
//! per-character font fallback.

mod fonts;
mod shape;
mod store;
pub mod testfont;

pub use fonts::{FaceId, Family, FontMetrics, Fonts, GroupId, MAX_FONT_SIZE};
pub use shape::{Glyph, ShapeStyle, ShapedRun};

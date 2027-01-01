//! Nexus text: font lookup with Chrome's default families, font metrics, shaping with
//! per-character font fallback.

mod fonts;
mod glyphs;
mod shape;
mod store;
pub mod testfont;

pub use fonts::{face_rank, webfont_sfnt, FaceId, Family, FontMetrics, Fonts, GroupId, MAX_DEVICE_FONT_SIZE, MAX_FONT_SIZE};
pub use glyphs::{GlyphCache, GlyphImage, PathCmd, DEFAULT_GLYPH_BUDGET, MAX_MASK_SIZE};
pub use shape::{Glyph, ShapeStyle, ShapedRun};

/// Line break opportunities of `text` (UAX #14), appended to `out` as (byte offset,
/// mandatory): a line may break before that byte. The mandatory break at the end of the
/// text is left out.
pub fn break_opportunities(text: &str, out: &mut Vec<(u32, bool)>) {
    use unicode_linebreak::{linebreaks, BreakOpportunity};
    out.extend(
        linebreaks(text)
            .filter(|&(i, _)| i < text.len())
            .map(|(i, o)| (i as u32, o == BreakOpportunity::Mandatory)),
    );
}

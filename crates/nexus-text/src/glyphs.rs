//! Glyph cache: rasterized glyph masks (A8, or premultiplied RGBA for color glyphs) with
//! quarter-pixel horizontal offsets, kept under a byte budget with least-recently-used
//! eviction, and glyph outlines for sizes too large to cache.

use std::collections::HashMap;

use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Command, Format, PathData, Vector};
use swash::FontRef;

use crate::fonts::{sanitize_device_size, FaceId, Fonts};

/// Default byte budget of a [`GlyphCache`].
pub const DEFAULT_GLYPH_BUDGET: usize = 4 << 20;
/// Largest size (device px) that is rasterized to a mask; larger glyphs use [`GlyphCache::outline`].
pub const MAX_MASK_SIZE: f32 = 512.0;

/// Bookkeeping bytes counted per cached image on top of its data.
const ENTRY_OVERHEAD: usize = 64;
/// Largest glyph image (bytes) accepted from the rasterizer; anything bigger is treated as empty.
const MAX_IMAGE_BYTES: usize = 16 << 20;

/// A rasterized glyph. `left` is the distance from the pen origin to the left edge, `top` the
/// distance from the baseline up to the top edge (positive up). `data` is `width * height` A8
/// coverage bytes, or premultiplied RGBA (`color`), row by row. An empty glyph has `width == 0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphImage {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub color: bool,
    pub data: Vec<u8>,
}

impl GlyphImage {
    fn empty() -> GlyphImage {
        GlyphImage { left: 0, top: 0, width: 0, height: 0, color: false, data: Vec::new() }
    }

    fn cost(&self) -> usize {
        self.data.len() + ENTRY_OVERHEAD
    }
}

/// One path segment of a glyph outline, in px with the origin on the baseline and y pointing down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// (face, glyph, size in 1/64 px, quarter-pixel offset)
type Key = (FaceId, u16, u32, u8);

struct Entry {
    image: GlyphImage,
    stamp: u64,
}

/// Glyph masks by (face, glyph, size, subpixel offset) under a byte budget.
///
/// A [`FaceId`] indexes the [`Fonts`] that gave it out, so the entries (and the parsed fonts) belong to one `Fonts`.
/// The cache remembers [`Fonts::id`]; asked with another `Fonts` it drops everything and starts over, so a stale
/// glyph of the wrong font is never returned. Use one cache per `Fonts` anyway: alternating between two evicts
/// everything each time.
pub struct GlyphCache {
    /// [`Fonts::id`] of the fonts the entries are for; 0 before the first request.
    fonts_id: u64,
    budget: usize,
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
    misses: u64,
    context: ScaleContext,
    /// One swash font per face, built once: `FontRef::from_index` makes a new cache key every
    /// time, so rebuilding it per call would make swash parse the font again every time.
    refs: HashMap<FaceId, Option<FontRef<'static>>>,
    /// An image larger than the whole budget: returned, but not kept.
    spare: GlyphImage,
}

impl GlyphCache {
    pub fn new(budget_bytes: usize) -> GlyphCache {
        GlyphCache {
            fonts_id: 0,
            budget: budget_bytes,
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
            misses: 0,
            context: ScaleContext::new(),
            refs: HashMap::new(),
            spare: GlyphImage::empty(),
        }
    }

    /// Starts over if `fonts` is not the instance the entries are for.
    fn bind(&mut self, fonts: &Fonts) {
        if self.fonts_id != fonts.id() {
            self.entries.clear();
            self.refs.clear();
            self.bytes = 0;
            self.spare = GlyphImage::empty();
            self.fonts_id = fonts.id();
        }
    }

    /// Bytes held: image data plus 64 per entry.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Number of cached images.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of glyphs rasterized so far (cache misses).
    pub fn misses(&self) -> u64 {
        self.misses
    }

    /// The mask of `glyph` at `size` device px, shifted right by `subpx / 4` px (`subpx` above 3
    /// counts as 3). `None` if `size` is not finite, not positive or above [`MAX_MASK_SIZE`]
    /// (use [`GlyphCache::outline`]). A glyph that is empty or cannot be rasterized (including
    /// ids the font does not have) gives `Some` with `width == 0`, and that result is cached too.
    /// The size is quantized to 1/64 px.
    pub fn get(&mut self, fonts: &Fonts, face: FaceId, glyph: u16, size: f32, subpx: u8) -> Option<&GlyphImage> {
        if !(size.is_finite() && size > 0.0 && size <= MAX_MASK_SIZE) {
            return None;
        }
        let q = (size * 64.0).round() as u32;
        if q == 0 {
            return None;
        }
        self.bind(fonts);
        let key = (face, glyph, q, subpx.min(3));
        self.clock += 1;
        let stamp = self.clock;
        if let Some(e) = self.entries.get_mut(&key) {
            e.stamp = stamp;
            return self.entries.get(&key).map(|e| &e.image);
        }
        self.misses += 1;
        let image = self.rasterize(fonts, face, glyph, q as f32 / 64.0, key.3);
        let cost = image.cost();
        if cost > self.budget {
            self.spare = image;
            return Some(&self.spare);
        }
        self.bytes += cost;
        self.entries.insert(key, Entry { image, stamp });
        if self.bytes > self.budget {
            self.evict(key);
        }
        self.entries.get(&key).map(|e| &e.image)
    }

    /// Drops the oldest entries (never `keep`) until at most 3/4 of the budget is used.
    fn evict(&mut self, keep: Key) {
        let target = self.budget / 4 * 3;
        let mut order: Vec<(u64, Key)> =
            self.entries.iter().filter(|(k, _)| **k != keep).map(|(k, e)| (e.stamp, *k)).collect();
        order.sort_unstable_by_key(|&(stamp, _)| stamp);
        for (_, k) in order {
            if self.bytes <= target {
                break;
            }
            if let Some(e) = self.entries.remove(&k) {
                self.bytes -= e.image.cost();
            }
        }
    }

    fn font(&mut self, fonts: &Fonts, face: FaceId) -> Option<FontRef<'static>> {
        *self.refs.entry(face).or_insert_with(|| {
            let (data, index) = fonts.face_data(face)?;
            FontRef::from_index(data, index as usize)
        })
    }

    fn rasterize(&mut self, fonts: &Fonts, face: FaceId, glyph: u16, size: f32, subpx: u8) -> GlyphImage {
        let Some(font) = self.font(fonts, face) else { return GlyphImage::empty() };
        let mut scaler = self.context.builder(font).size(size).hint(true).build();
        let sources = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let Some(image) = Render::new(&sources)
            .format(Format::Alpha)
            .offset(Vector::new(f32::from(subpx) / 4.0, 0.0))
            .render(&mut scaler, glyph)
        else {
            return GlyphImage::empty();
        };
        let p = image.placement;
        let (color, per_pixel) = match image.content {
            Content::Mask => (false, 1),
            Content::Color => (true, 4),
            Content::SubpixelMask => return GlyphImage::empty(),
        };
        let expected = (p.width as usize).checked_mul(p.height as usize).and_then(|n| n.checked_mul(per_pixel));
        if p.width == 0 || p.height == 0 || expected != Some(image.data.len()) || image.data.len() > MAX_IMAGE_BYTES {
            return GlyphImage::empty();
        }
        let mut data = image.data;
        // Color outlines are composited premultiplied by swash (blit onto a transparent target);
        // color bitmaps come from decoded PNGs and are straight alpha.
        if color && matches!(image.source, Source::ColorBitmap(_)) {
            for px in data.chunks_exact_mut(4) {
                let a = u32::from(px[3]);
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
        GlyphImage { left: p.left, top: p.top, width: p.width, height: p.height, color, data }
    }

    /// The outline of `glyph` at `size` px, for glyphs too large for a mask: `out` is cleared and
    /// filled with path segments (origin on the baseline, y down). Returns false, leaving `out`
    /// empty, if `size` is not finite or not positive (`size` is in device px, capped at `MAX_DEVICE_FONT_SIZE`) or the
    /// outline has non-finite coordinates. A glyph without outline (space) gives true and an
    /// empty `out`. Outlines are not cached.
    pub fn outline(&mut self, fonts: &Fonts, face: FaceId, glyph: u16, size: f32, out: &mut Vec<PathCmd>) -> bool {
        out.clear();
        let size = sanitize_device_size(size);
        if size <= 0.0 {
            return false;
        }
        self.bind(fonts);
        let Some(font) = self.font(fonts, face) else { return true };
        let mut scaler = self.context.builder(font).size(size).hint(false).build();
        let Some(outline) = scaler.scale_outline(glyph) else { return true };
        let p = |v: Vector| (v.x, -v.y);
        for cmd in outline.path().commands() {
            out.push(match cmd {
                Command::MoveTo(a) => PathCmd::Move(p(a).0, p(a).1),
                Command::LineTo(a) => PathCmd::Line(p(a).0, p(a).1),
                Command::QuadTo(a, b) => PathCmd::Quad(p(a).0, p(a).1, p(b).0, p(b).1),
                Command::CurveTo(a, b, c) => PathCmd::Cubic(p(a).0, p(a).1, p(b).0, p(b).1, p(c).0, p(c).1),
                Command::Close => PathCmd::Close,
            });
        }
        let finite = out.iter().all(|c| match *c {
            PathCmd::Move(a, b) | PathCmd::Line(a, b) => a.is_finite() && b.is_finite(),
            PathCmd::Quad(a, b, c, d) => [a, b, c, d].iter().all(|v| v.is_finite()),
            PathCmd::Cubic(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
            PathCmd::Close => true,
        });
        if !finite {
            out.clear();
        }
        finite
    }
}

impl Default for GlyphCache {
    fn default() -> GlyphCache {
        GlyphCache::new(DEFAULT_GLYPH_BUDGET)
    }
}

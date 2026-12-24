use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use image::imageops::{FilterType, resize};
use image::{ImageReader, Limits};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    /// An icon file with one or more pictures (`favicon.ico`): the largest counts.
    Ico,
    /// Vector image: rasterized at the size asked for (no text, no embedded raster images).
    Svg,
}

/// Premultiplied RGBA8, row-major, `width * height * 4` bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    data: Arc<[u8]>,
    opaque: bool,
}

impl Bitmap {
    /// `None` for an empty bitmap or when `data` is not exactly `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, data: Arc<[u8]>) -> Option<Bitmap> {
        let len = (width as u64).checked_mul(height as u64)?.checked_mul(4)?;
        if width == 0 || height == 0 || len != data.len() as u64 {
            return None;
        }
        let opaque = data.chunks_exact(4).all(|p| p[3] == 255);
        Some(Bitmap { width, height, data, opaque })
    }

    /// Like [`Bitmap::new`] for pixels the caller knows to be opaque (decoded video), without looking at them.
    pub fn new_opaque(width: u32, height: u32, data: Arc<[u8]>) -> Option<Bitmap> {
        let len = (width as u64).checked_mul(height as u64)?.checked_mul(4)?;
        if width == 0 || height == 0 || len != data.len() as u64 {
            return None;
        }
        Some(Bitmap { width, height, data, opaque: true })
    }

    /// Every pixel has alpha 255.
    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }
}

pub const MAX_FILE: usize = 16 << 20;
pub const MAX_PIXELS: u64 = 100_000_000;
pub const MAX_SIDE: u32 = 32_768;
pub const MAX_BITMAP: usize = 16 << 20;

/// Detects the format from the magic bytes alone.
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(Format::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::Webp)
    } else if bytes.len() > 6 && bytes[..4] == [0, 0, 1, 0] && bytes[4..6] != [0, 0] {
        Some(Format::Ico)
    } else if looks_like_svg(bytes) {
        Some(Format::Svg)
    } else {
        None
    }
}

/// `<svg` (after an optional BOM, XML declaration, doctype or comments) within the first 2 KiB.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let start = head.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(head.len());
    head[start..].starts_with(b"<") && head.windows(4).any(|w| w == b"<svg")
}

fn svg_tree(bytes: &[u8]) -> Option<resvg::usvg::Tree> {
    let opt = resvg::usvg::Options::default();
    resvg::usvg::Tree::from_data(bytes, &opt, &resvg::usvg::Resolvers::default()).ok()
}

fn to_image_format(f: Format) -> image::ImageFormat {
    match f {
        Format::Png => image::ImageFormat::Png,
        Format::Jpeg => image::ImageFormat::Jpeg,
        Format::Gif => image::ImageFormat::Gif,
        Format::Webp => image::ImageFormat::WebP,
        Format::Ico => image::ImageFormat::Ico,
        Format::Svg => unreachable!("SVG is not decoded by the image crate"),
    }
}

fn reader(bytes: &[u8], format: Format) -> ImageReader<Cursor<&[u8]>> {
    let mut r = ImageReader::with_format(Cursor::new(bytes), to_image_format(format));
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 4);
    r.limits(limits);
    r
}

fn within_limits(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && (w as u64) * (h as u64) <= MAX_PIXELS
}

fn probe_inner(bytes: &[u8]) -> Option<(Format, u32, u32)> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let format = sniff(bytes)?;
    if format == Format::Svg {
        let size = svg_tree(bytes)?.size();
        let (w, h) = ((size.width().ceil() as u32).max(1), (size.height().ceil() as u32).max(1));
        return within_limits(w, h).then_some((format, w, h));
    }
    let (w, h) = reader(bytes, format).into_dimensions().ok()?;
    within_limits(w, h).then_some((format, w, h))
}

/// Format and natural size from the header only; `None` when unknown, broken or over the limits.
pub fn probe(bytes: &[u8]) -> Option<(Format, u32, u32)> {
    catch_unwind(AssertUnwindSafe(|| probe_inner(bytes))).ok().flatten()
}

/// Shrinks (w, h) keeping the aspect ratio until `w * h * 4 <= MAX_BITMAP`, at least 1 x 1.
pub fn cap_bitmap(w: u32, h: u32) -> (u32, u32) {
    let fits = |w: u32, h: u32| (w as u64) * (h as u64) * 4 <= MAX_BITMAP as u64;
    if fits(w, h) {
        return (w, h);
    }
    let s = (MAX_BITMAP as f64 / 4.0 / (w as f64 * h as f64)).sqrt();
    let mut nw = ((w as f64 * s) as u32).clamp(1, w);
    let mut nh = ((h as f64 * s) as u32).clamp(1, h);
    while !fits(nw, nh) && (nw > 1 || nh > 1) {
        nw = (nw - 1).max(1);
        nh = (nh - 1).max(1);
    }
    (nw, nh)
}

fn decode_inner(bytes: &[u8], width: u32, height: u32) -> Option<Bitmap> {
    if width == 0 || height == 0 {
        return None;
    }
    let (format, nw, nh) = probe_inner(bytes)?;
    if format == Format::Svg {
        return render_svg(bytes, width, height, (nw, nh));
    }
    let mut img = reader(bytes, format).decode().ok()?.into_rgba8();
    if img.width() != nw || img.height() != nh {
        return None;
    }
    let (tw, th) = cap_bitmap(width.min(nw), height.min(nh));
    // premultiply before resizing, so transparent pixels do not bleed their colour into the average
    for px in img.pixels_mut() {
        let a = px.0[3] as u32;
        if a != 255 {
            for c in &mut px.0[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let img = if (tw, th) != (nw, nh) { resize(&img, tw, th, FilterType::Triangle) } else { img };
    let (w, h) = (img.width(), img.height());
    Bitmap::new(w, h, Arc::from(img.into_raw()))
}

/// Rasterizes an SVG to `width` x `height` (capped to `MAX_BITMAP` bytes), stretching it to that box.
fn render_svg(bytes: &[u8], width: u32, height: u32, natural: (u32, u32)) -> Option<Bitmap> {
    let tree = svg_tree(bytes)?;
    let (tw, th) = cap_bitmap(width.min(MAX_SIDE), height.min(MAX_SIDE));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(tw, th)?;
    let size = tree.size();
    let _ = natural;
    let (sx, sy) = (tw as f32 / size.width(), th as f32 / size.height());
    // Like `preserveAspectRatio="xMidYMid meet"` (the default): the picture keeps its shape and is centered in a
    // box of another shape; only an explicit `none` stretches it.
    let stretch = String::from_utf8_lossy(bytes).to_ascii_lowercase().contains("preserveaspectratio=\"none\"");
    let transform = if stretch || (sx - sy).abs() < 1e-4 {
        resvg::tiny_skia::Transform::from_scale(sx, sy)
    } else {
        let k = sx.min(sy);
        resvg::tiny_skia::Transform::from_translate((tw as f32 - size.width() * k) / 2.0, (th as f32 - size.height() * k) / 2.0)
            .pre_scale(k, k)
    };
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Bitmap::new(tw, th, Arc::from(pixmap.take()))
}

/// Decodes the first image, premultiplies, then shrinks it to at most `width` x `height` (never grows) and to
/// at most `MAX_BITMAP` bytes. Any failure, limit or panic gives `None`.
pub fn decode(bytes: &[u8], width: u32, height: u32) -> Option<Bitmap> {
    catch_unwind(AssertUnwindSafe(|| decode_inner(bytes, width, height))).ok().flatten()
}

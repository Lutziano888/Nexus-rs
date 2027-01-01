//! The display list: what to paint, in CSS px and document coordinates, in paint order.

use std::fmt::{self, Write};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use nexus_css::{BlendMode, BorderStyle, FilterOpC, Rgba};
use nexus_layout::{Anchor, Rect};
use nexus_text::{FaceId, Fonts};

/// Largest coordinate in the list, as in layout: f32 still has a fraction step below 4 there.
pub(crate) const MAX_LEN: f32 = 33_554_428.0;

/// A coordinate the list can hold: finite and within ±[`MAX_LEN`]; not finite → 0.
pub(crate) fn clamp_len(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-MAX_LEN, MAX_LEN) } else { 0.0 }
}

/// Corner radii: top left, top right, bottom right, bottom left; each (rx, ry) in px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii(pub [[f32; 2]; 4]);

/// A glyph of a text item, relative to the item's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedGlyph {
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// A text decoration line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deco {
    Underline,
    Overline,
    LineThrough,
}

/// The line style of a text decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoStyle {
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

impl DecoStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            DecoStyle::Solid => "solid",
            DecoStyle::Double => "double",
            DecoStyle::Dotted => "dotted",
            DecoStyle::Dashed => "dashed",
            DecoStyle::Wavy => "wavy",
        }
    }
}

/// What a group does to its picture besides the matrix: `filter`, `backdrop-filter`, `mix-blend-mode`, `clip-path`.
#[derive(Clone, Debug, PartialEq)]
pub struct Effects {
    pub filter: Vec<FilterOpC>,
    /// Applied to what is on the page behind `border_box` before the group is put there.
    pub backdrop: Vec<FilterOpC>,
    pub blend: BlendMode,
    pub clip: Option<Clip>,
    /// The border box of the element in document px (the reference of `backdrop-filter`).
    pub border_box: Rect,
}

impl Effects {
    pub fn new(border_box: Rect) -> Effects {
        Effects { filter: Vec::new(), backdrop: Vec::new(), blend: BlendMode::Normal, clip: None, border_box }
    }

    /// How far the filters paint beyond the items (blur and drop shadow), in px.
    pub(crate) fn reach(&self) -> f32 {
        let mut r = 0.0f32;
        for f in &self.filter {
            match f {
                FilterOpC::Blur(s) => r += 3.0 * s.0.max(0.0),
                FilterOpC::DropShadow { dx, dy, blur, .. } => r += dx.0.abs().max(dy.0.abs()) + 3.0 * blur.0.max(0.0),
                _ => {}
            }
        }
        if r.is_finite() { r.min(2000.0) } else { 0.0 }
    }

    /// How far around `border_box` the backdrop filters read, in px.
    pub(crate) fn backdrop_reach(&self) -> f64 {
        self.backdrop.iter().map(|f| if let FilterOpC::Blur(v) = f { 3.0 * v.0.max(0.0) as f64 } else { 0.0 }).sum()
    }
}

/// A `clip-path` shape in document px.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Inset { rect: Rect, radius: f32 },
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32 },
    Polygon(Vec<(f32, f32)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A filled border box, clipped to its radii.
    Rect { rect: Rect, color: Rgba, radii: Radii },
    /// The outer shadow of the border box `rect` (rounded by `radii`): the box shape moved by (`dx`, `dy`), grown by
    /// `spread`, blurred with a Gaussian of deviation `blur / 2`, painted only outside the box itself.
    Shadow { rect: Rect, radii: Radii, dx: f32, dy: f32, blur: f32, spread: f32, color: Rgba },
    /// The inset shadow of the padding box `rect` (rounded by `radii`): the box shape moved by (`dx`, `dy`), shrunk
    /// by `spread` and blurred like [`Item::Shadow`], painted in `color` only inside `rect`.
    InsetShadow { rect: Rect, radii: Radii, dx: f32, dy: f32, blur: f32, spread: f32, color: Rgba },
    /// The border of `rect`: widths, styles and colors per side (top, right, bottom, left).
    Border { rect: Rect, widths: [f32; 4], styles: [BorderStyle; 4], colors: [Rgba; 4], radii: Radii },
    /// A filled polygon `points` (document px, at least three): the check mark of a checkbox, the arrow of a
    /// select.
    Polygon { points: Arc<[[f32; 2]]>, color: Rgba },
    /// Glyphs `glyphs` of [`DisplayList::glyphs`]; (x, y) is the origin on the baseline.
    Text { x: f32, y: f32, face: FaceId, size: f32, color: Rgba, glyphs: Range<u32> },
    /// A blurred shadow of the text run `glyphs` (see [`Item::Text`]), `blur` as in [`Item::Shadow`]; sharp ones are
    /// plain [`Item::Text`] items moved by the offset.
    TextShadow { x: f32, y: f32, face: FaceId, size: f32, color: Rgba, glyphs: Range<u32>, blur: f32 },
    /// A decoration line of a text run from x to x + width.
    Decoration {
        kind: Deco,
        style: DecoStyle,
        x: f32,
        width: f32,
        baseline: f32,
        ascent: f32,
        font_size: f32,
        /// Line thickness in px; `offset` moves an underline down and an overline up.
        thickness: f32,
        offset: f32,
        color: Rgba,
    },
    /// An image: tile `tile` (document px; its size is one copy of the image), repeated per `repeat` (x, y) over
    /// `clip`, painted only inside `clip` rounded by `radii`, with its alpha times `alpha` (the opacity of the
    /// inline boxes it belongs to; 1 for block boxes and `<img>`). With `mask` the image is only a mask: it
    /// paints that color where it is opaque (`mask-image`).
    Image { key: Arc<str>, tile: Rect, repeat: [bool; 2], clip: Rect, radii: Radii, alpha: f32, mask: Option<Rgba> },
    /// A gradient drawn like an [`Item::Image`] whose tile is `tile` (repeated per `repeat` over `clip`, rounded by
    /// `radii`, times `alpha`).
    Gradient { gradient: Arc<nexus_css::Gradient>, tile: Rect, repeat: [bool; 2], clip: Rect, radii: Radii, alpha: f32 },
    /// Start of a group composited with `alpha`; `end` is the index of its [`Item::PopOpacity`].
    PushOpacity { alpha: f32, end: u32 },
    PopOpacity,
    /// Start of a group painted as it is, then put on the page through the matrix `m` = (a, b, c, d, e, f):
    /// (x, y) → (a·x + c·y + e, b·x + d·y + f). `src` is where the group paints before the transformation (the
    /// union of its items' bounds); `end` is the index of its [`Item::PopTransform`]. The bounds of the group are
    /// those of `src` after the matrix.
    PushTransform { m: [f32; 6], src: Rect, fx: Option<Arc<Effects>>, end: u32 },
    PopTransform,
    /// Start of a group whose items are painted only inside `rect` rounded by `radii` (the padding box of a box
    /// with `overflow` other than `visible`); `end` is the index of its [`Item::PopClip`]. Clips nest.
    PushClip { rect: Rect, radii: Radii, end: u32 },
    PopClip,
}

/// The last generation handed out; 0 is never used.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed) + 1
}

/// What to paint. Build it with the methods ([`DisplayList::push`] and the others): they change the generation.
/// The faces of its text items are [`FaceId`]s, indexes into one [`Fonts`]: render the list only with the `Fonts`
/// it was built with, and with a [`nexus_text::GlyphCache`] used with only that `Fonts`.
#[derive(Clone)]
pub struct DisplayList {
    /// Changes with every method that changes the list, and is different for every list: a frame compares it to
    /// know that it must paint again. Changing the public fields directly does not change it.
    generation: u64,
    /// The canvas color; the rasterizer's caller paints it under everything.
    pub canvas: Rgba,
    pub items: Vec<Item>,
    /// `bounds[i]`: where `items[i]` may paint, in px. Contract: every pixel the rasterizer paints for the item
    /// lies inside, at any scale up to 4 (to within the 2 px margin of a group's layer). Band culling skips items
    /// whose bounds miss the band, and a group copies out of its layer, and clears, only the union of its items'
    /// bounds: a pixel outside them vanishes or is left behind for a later group. A group's bounds are the union of
    /// its items'; push and pop markers are everywhere.
    pub bounds: Vec<Rect>,
    pub glyphs: Vec<PlacedGlyph>,
    /// The document size.
    pub extent: Rect,
    /// The `fixed` and `sticky` subtrees, painted over the page in order: each moves by its [`Anchor`] with the
    /// scroll position. The page list has none of their items.
    pub overlays: Vec<Overlay>,
}

/// A subtree held against the window while the page scrolls.
#[derive(Clone)]
pub struct Overlay {
    pub anchor: Anchor,
    /// Its items, in document coordinates at scroll 0 (the canvas of this list is not used).
    pub list: DisplayList,
    /// The items `at..until` of the page list were painted after it, in the same stacking context (other positioned
    /// boxes, higher `z-index`): they are painted over it again. `at == until` when nothing was.
    pub at: usize,
    pub until: usize,
}

impl DisplayList {
    /// A group reads what is on the page around it (`backdrop-filter`): parts of the page cannot be painted alone.
    pub(crate) fn reads_back(&self) -> bool {
        self.items.iter().any(|i| matches!(i, Item::PushTransform { fx: Some(fx), .. } if !fx.backdrop.is_empty()))
    }

    /// The stretches of rows (from, end; counted from document device row `top`) that must be painted in one piece: what
    /// the groups with a `backdrop-filter` cover and read.
    pub(crate) fn whole_rows(&self, top: i32, scale: f32) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        // The outermost transformed group around the current item: its end, its push and whether it is in `out`.
        // Inside one only its own bounds say where on the page something is.
        let mut outer: Option<(usize, usize)> = None;
        for (i, item) in self.items.iter().enumerate() {
            if outer.is_some_and(|(end, _)| i >= end) {
                outer = None;
            }
            let Item::PushTransform { fx, end, .. } = item else { continue };
            let (_, push) = *outer.get_or_insert((*end as usize, i));
            let Some(fx) = fx.as_ref().filter(|fx| !fx.backdrop.is_empty()) else { continue };
            let Some(b) = self.bounds.get(push).filter(|b| b.height.is_finite()) else { return vec![(-(1 << 40), 1 << 40)] };
            // The blur reads around the border box where the element would be without its own transform.
            let (mut y0, mut y1) = (b.y, b.y + b.height);
            if push == i {
                (y0, y1) = (y0.min(fx.border_box.y), y1.max(fx.border_box.y + fx.border_box.height));
            }
            let pad = (fx.backdrop_reach() * scale as f64).ceil() + 4.0;
            let row = |y: f32| y as f64 * scale as f64 - top as f64;
            out.push(((row(y0) - pad).floor() as i64, (row(y1) + pad).ceil() as i64));
        }
        out
    }

    /// The rows (document px, from and to; apart from each other, from top to bottom) in which the page paints differently
    /// than `before` did: none when the items of the page are the same, `None` when that cannot be told apart from
    /// everything (another canvas, say). Overlays are not looked at: a frame paints them every time.
    pub fn changed_rows(&self, before: &DisplayList) -> Option<Vec<(f32, f32)>> {
        // What `backdrop-filter` blurs changes beyond the rows of what changed below it.
        if self.canvas != before.canvas || self.reads_back() || before.reads_back() {
            return None;
        }
        crate::changes::rows(before, self)
    }
}

impl Default for DisplayList {
    fn default() -> DisplayList {
        DisplayList::new()
    }
}

/// Bounds that are never culled.
const EVERYWHERE: Rect = Rect { x: -MAX_LEN, y: -MAX_LEN, width: 2.0 * MAX_LEN, height: 2.0 * MAX_LEN };

fn clamp_rect(r: Rect) -> Rect {
    Rect { x: clamp_len(r.x), y: clamp_len(r.y), width: clamp_len(r.width), height: clamp_len(r.height) }
}

/// The rect from (x0, y0) to (x1, y1).
fn ltrb(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

fn is_empty(r: Rect) -> bool {
    r.width <= 0.0 || r.height <= 0.0
}

fn union(a: Rect, b: Rect) -> Rect {
    ltrb(a.x.min(b.x), a.y.min(b.y), (a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height))
}

/// The box around `r` after the matrix `m`, with a margin of 1 px for the smoothing at its edges.
fn transformed_bounds(m: &[f32; 6], r: Rect) -> Rect {
    let corners = [(r.x, r.y), (r.x + r.width, r.y), (r.x, r.y + r.height), (r.x + r.width, r.y + r.height)];
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in corners {
        let (px, py) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
    }
    clamp_rect(ltrb(b[0] - 1.0, b[1] - 1.0, b[2] + 1.0, b[3] + 1.0))
}

fn clamp_radii(r: Radii) -> Radii {
    Radii(r.0.map(|c| c.map(|v| clamp_len(v).max(0.0))))
}

fn visible_side(width: f32, style: BorderStyle, color: Rgba) -> bool {
    width > 0.0 && color.a > 0 && !matches!(style, BorderStyle::None | BorderStyle::Hidden)
}

impl DisplayList {
    pub fn new() -> DisplayList {
        DisplayList {
            generation: next_generation(),
            canvas: Rgba::TRANSPARENT,
            items: Vec::new(),
            bounds: Vec::new(),
            glyphs: Vec::new(),
            extent: Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 },
            overlays: Vec::new(),
        }
    }

    /// Identifies this content: another list or a change by one of the methods gives another value.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Appends `item` with its coordinates clamped. Leaves out rects and borders without area,
    /// borders without a visible side, fully transparent colors and text without glyphs.
    pub fn push(&mut self, item: Item) {
        let (item, bounds) = match item {
            Item::Rect { rect, color, radii } => {
                let rect = clamp_rect(rect);
                if rect.width <= 0.0 || rect.height <= 0.0 || color.a == 0 {
                    return;
                }
                (Item::Rect { rect, color, radii: clamp_radii(radii) }, rect)
            }
            Item::Shadow { rect, radii, dx, dy, blur, spread, color } => {
                let rect = clamp_rect(rect);
                if rect.width <= 0.0 || rect.height <= 0.0 || color.a == 0 {
                    return;
                }
                let fin = |v: f32| if v.is_finite() { v.clamp(-1e5, 1e5) } else { 0.0 };
                let (dx, dy, blur, spread) = (fin(dx), fin(dy), fin(blur).clamp(0.0, 500.0), fin(spread));
                let reach = blur * 1.5 + spread.abs() + 2.0;
                let b = clamp_rect(Rect { x: rect.x + dx - reach, y: rect.y + dy - reach, width: rect.width + 2.0 * reach, height: rect.height + 2.0 * reach });
                (Item::Shadow { rect, radii: clamp_radii(radii), dx, dy, blur, spread, color }, b)
            }
            Item::InsetShadow { rect, radii, dx, dy, blur, spread, color } => {
                let rect = clamp_rect(rect);
                if rect.width <= 0.0 || rect.height <= 0.0 || color.a == 0 {
                    return;
                }
                let fin = |v: f32| if v.is_finite() { v.clamp(-1e5, 1e5) } else { 0.0 };
                let (dx, dy, blur, spread) = (fin(dx), fin(dy), fin(blur).clamp(0.0, 500.0), fin(spread));
                // An inset shadow paints only inside its box.
                (Item::InsetShadow { rect, radii: clamp_radii(radii), dx, dy, blur, spread, color }, rect)
            }
            Item::Border { rect, widths, styles, colors, radii } => {
                let rect = clamp_rect(rect);
                let widths = widths.map(|w| clamp_len(w).max(0.0));
                let visible = (0..4).any(|s| visible_side(widths[s], styles[s], colors[s]));
                if rect.width <= 0.0 || rect.height <= 0.0 || !visible {
                    return;
                }
                (Item::Border { rect, widths, styles, colors, radii: clamp_radii(radii) }, rect)
            }
            Item::Polygon { points, color } => {
                if points.len() < 3 || color.a == 0 {
                    return;
                }
                let points: Arc<[[f32; 2]]> = points.iter().map(|p| [clamp_len(p[0]), clamp_len(p[1])]).collect();
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in points.iter() {
                    (x0, y0) = (x0.min(p[0]), y0.min(p[1]));
                    (x1, y1) = (x1.max(p[0]), y1.max(p[1]));
                }
                (Item::Polygon { points, color }, clamp_rect(ltrb(x0, y0, x1, y1)))
            }
            Item::Text { x, y, face, size, color, glyphs } => {
                let Some(placed) = self.glyphs.get(glyphs.start as usize..glyphs.end as usize) else { return };
                if placed.is_empty() || color.a == 0 {
                    return;
                }
                let (x, y, size) = (clamp_len(x), clamp_len(y), clamp_len(size).max(0.0));
                let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for g in placed {
                    (x0, x1) = (x0.min(g.x), x1.max(g.x));
                    (y0, y1) = (y0.min(g.y), y1.max(g.y));
                }
                // The margins of `Raster::text`'s `near` test: a glyph it paints is inside.
                let b = ltrb(x + x0 - 2.0 * size, y + y0 - 2.0 * size, x + x1 + 2.0 * size, y + y1 + size);
                (Item::Text { x, y, face, size, color, glyphs }, clamp_rect(b))
            }
            Item::TextShadow { x, y, face, size, color, glyphs, blur } => {
                let Some(placed) = self.glyphs.get(glyphs.start as usize..glyphs.end as usize) else { return };
                if placed.is_empty() || color.a == 0 {
                    return;
                }
                let (x, y, size) = (clamp_len(x), clamp_len(y), clamp_len(size).max(0.0));
                let blur = if blur.is_finite() { blur.clamp(0.0, 500.0) } else { 0.0 };
                let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for g in placed {
                    (x0, x1) = (x0.min(g.x), x1.max(g.x));
                    (y0, y1) = (y0.min(g.y), y1.max(g.y));
                }
                let reach = 2.0 * size + blur * 1.5;
                let b = ltrb(x + x0 - reach, y + y0 - reach, x + x1 + reach, y + y1 + reach);
                (Item::TextShadow { x, y, face, size, color, glyphs, blur }, clamp_rect(b))
            }
            Item::Decoration { kind, style, x, width, baseline, ascent, font_size, thickness, offset, color } => {
                let (x, width, baseline) = (clamp_len(x), clamp_len(width), clamp_len(baseline));
                let (ascent, font_size) = (clamp_len(ascent), clamp_len(font_size).max(0.0));
                let thickness = clamp_len(thickness).max(0.0);
                let offset = clamp_len(offset);
                if width <= 0.0 || color.a == 0 {
                    return;
                }
                // Room for the line, its thickness and its offset above and below the baseline.
                let pad = thickness.max(1.0) * 2.0 + offset.abs() + 4.0;
                let top = baseline - (font_size.max(ascent) + font_size / 10.0 + pad);
                let b = clamp_rect(ltrb(x, top, x + width, baseline + font_size + pad));
                let item = Item::Decoration { kind, style, x, width, baseline, ascent, font_size, thickness, offset, color };
                (item, b)
            }
            Item::Image { key, tile, repeat, clip, radii, alpha, mask } => {
                let (clip, tile) = (clamp_rect(clip), clamp_rect(tile));
                // Not finite → 0, then 0 ..= 1; nothing to paint at 0.
                let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 0.0 };
                if clip.width <= 0.0 || clip.height <= 0.0 || tile.width <= 0.0 || tile.height <= 0.0 || alpha <= 0.0 {
                    return;
                }
                (Item::Image { key, tile, repeat, clip, radii: clamp_radii(radii), alpha, mask }, clip)
            }
            Item::Gradient { gradient, tile, repeat, clip, radii, alpha } => {
                let (clip, tile) = (clamp_rect(clip), clamp_rect(tile));
                let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 0.0 };
                if clip.width <= 0.0 || clip.height <= 0.0 || tile.width <= 0.0 || tile.height <= 0.0 || alpha <= 0.0 {
                    return;
                }
                (Item::Gradient { gradient, tile, repeat, clip, radii: clamp_radii(radii), alpha }, clip)
            }
            Item::PushOpacity { alpha, end } => (Item::PushOpacity { alpha: clamp_alpha(alpha), end }, EVERYWHERE),
            Item::PopOpacity => (Item::PopOpacity, EVERYWHERE),
            Item::PushTransform { m, src, fx, end } => {
                let m = if m.iter().all(|v| v.is_finite()) { m } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
                (Item::PushTransform { m, src: clamp_rect(src), fx, end }, EVERYWHERE)
            }
            Item::PopTransform => (Item::PopTransform, EVERYWHERE),
            Item::PushClip { rect, radii, end } => {
                (Item::PushClip { rect: clamp_rect(rect), radii: clamp_radii(radii), end }, EVERYWHERE)
            }
            Item::PopClip => (Item::PopClip, EVERYWHERE),
        };
        self.items.push(item);
        self.bounds.push(bounds);
        self.generation = next_generation();
    }

    /// Appends the items of `other` over this list's (its canvas and extent are not used), with its text pointing
    /// at this list's glyphs. For layers built apart, like the list of an open select.
    pub fn append(&mut self, other: DisplayList) {
        let base = self.glyphs.len() as u32;
        self.glyphs.extend(other.glyphs);
        let shift = |r: Range<u32>| (r.start + base)..(r.end + base);
        self.items.extend(other.items.into_iter().map(|item| match item {
            Item::Text { x, y, face, size, color, glyphs } => {
                Item::Text { x, y, face, size, color, glyphs: shift(glyphs) }
            }
            Item::TextShadow { x, y, face, size, color, glyphs, blur } => {
                Item::TextShadow { x, y, face, size, color, glyphs: shift(glyphs), blur }
            }
            item => item,
        }));
        self.bounds.extend(other.bounds);
        self.generation = next_generation();
    }

    /// Appends the items `which` of `other`, moved by (`dx`, `dy`): the picture of a frame inside that of its page. A
    /// range must not cut a group in two.
    pub fn append_moved(&mut self, other: &DisplayList, which: Range<usize>, dx: f32, dy: f32) {
        self.append_seen(other, which, dx, dy, None);
    }

    /// Like [`DisplayList::append_moved`], without what paints nothing inside `view` (px of this list): of a long page in
    /// a frame most is out of sight.
    fn append_seen(&mut self, other: &DisplayList, which: Range<usize>, dx: f32, dy: f32, view: Option<Rect>) {
        let which = which.start.min(other.items.len())..which.end.min(other.items.len());
        let (dx, dy) = (clamp_len(dx), clamp_len(dy));
        // Only the glyphs these items use come along.
        let used = other.items[which.clone()].iter().filter_map(|i| match i {
            Item::Text { glyphs, .. } | Item::TextShadow { glyphs, .. } => Some(glyphs.clone()),
            _ => None,
        });
        let (from, to) = used.fold((u32::MAX, 0), |(a, b), r| (a.min(r.start), b.max(r.end)));
        let base = self.glyphs.len() as u32;
        // With a view they are copied one by one below.
        if from < to && view.is_none() {
            self.glyphs.extend_from_slice(&other.glyphs[from as usize..to as usize]);
        }
        if view.is_none() {
            self.items.reserve(which.len());
            self.bounds.reserve(which.len());
        }
        let first = self.items.len() as i64 - which.start as i64;
        let r = |r: Rect| clamp_rect(Rect { x: r.x + dx, y: r.y + dy, ..r });
        let g = |r: Range<u32>| (r.start - from + base)..(r.end - from + base);
        let e = |end: u32| (i64::from(end) + first).max(0) as u32;
        // The groups that are open (where they start here), and the item before which nothing is seen.
        let (mut open, mut skip_to, mut whole_to) = (Vec::new(), 0, 0);
        for (k, (item, bounds)) in which.clone().zip(other.items[which.clone()].iter().zip(&other.bounds[which])) {
            if k < skip_to {
                continue;
            }
            // Inside a transformed group the bounds do not say where on the page something is.
            if let Some(v) = view
                && k >= whole_to
                && *bounds != EVERYWHERE
            {
                // The margin is for the smoothing at the edges.
                let b = r(*bounds);
                let seen = b.x < v.x + v.width + 4.0 && b.x + b.width > v.x - 4.0 && b.y < v.y + v.height + 4.0 && b.y + b.height > v.y - 4.0;
                if !seen {
                    if let Item::PushOpacity { end, .. } | Item::PushTransform { end, .. } | Item::PushClip { end, .. } = item {
                        skip_to = *end as usize + 1;
                    }
                    // The end of a group that is seen has the bounds of the group: it is not here.
                    continue;
                }
                if let Item::PushTransform { end, .. } = item {
                    whole_to = *end as usize;
                }
            }
            let mut g = |r: Range<u32>| {
                if view.is_none() {
                    return g(r);
                }
                let start = self.glyphs.len() as u32;
                self.glyphs.extend_from_slice(&other.glyphs[r.start as usize..r.end as usize]);
                start..self.glyphs.len() as u32
            };
            match item {
                Item::PushOpacity { .. } | Item::PushTransform { .. } | Item::PushClip { .. } => open.push(self.items.len()),
                Item::PopOpacity | Item::PopTransform | Item::PopClip => {
                    let at = self.items.len() as u32;
                    if let Some(Item::PushOpacity { end, .. } | Item::PushTransform { end, .. } | Item::PushClip { end, .. }) =
                        open.pop().and_then(|k: usize| self.items.get_mut(k))
                    {
                        *end = at;
                    }
                }
                _ => {}
            }
            let item = match item.clone() {
                Item::Rect { rect, color, radii } => Item::Rect { rect: r(rect), color, radii },
                Item::Shadow { rect, radii, dx, dy, blur, spread, color } => Item::Shadow { rect: r(rect), radii, dx, dy, blur, spread, color },
                Item::InsetShadow { rect, radii, dx, dy, blur, spread, color } => Item::InsetShadow { rect: r(rect), radii, dx, dy, blur, spread, color },
                Item::Border { rect, widths, styles, colors, radii } => Item::Border { rect: r(rect), widths, styles, colors, radii },
                Item::Polygon { points, color } => Item::Polygon { points: points.iter().map(|p| [clamp_len(p[0] + dx), clamp_len(p[1] + dy)]).collect(), color },
                Item::Text { x, y, face, size, color, glyphs } => Item::Text { x: x + dx, y: y + dy, face, size, color, glyphs: g(glyphs) },
                Item::TextShadow { x, y, face, size, color, glyphs, blur } => Item::TextShadow { x: x + dx, y: y + dy, face, size, color, glyphs: g(glyphs), blur },
                Item::Decoration { kind, style, x, width, baseline, ascent, font_size, thickness, offset, color } => {
                    Item::Decoration { kind, style, x: x + dx, width, baseline: baseline + dy, ascent, font_size, thickness, offset, color }
                }
                Item::Image { key, tile, repeat, clip, radii, alpha, mask } => Item::Image { key, tile: r(tile), repeat, clip: r(clip), radii, alpha, mask },
                Item::Gradient { gradient, tile, repeat, clip, radii, alpha } => Item::Gradient { gradient, tile: r(tile), repeat, clip: r(clip), radii, alpha },
                Item::PushOpacity { alpha, end } => Item::PushOpacity { alpha, end: e(end) },
                Item::PushTransform { m, src, fx, end } => {
                    // First back to where the frame painted it, then through the matrix, then to its new place.
                    let [a, b, c, d, x, y] = m;
                    let m = [a, b, c, d, x + dx - a * dx - c * dy, y + dy - b * dx - d * dy];
                    let fx = fx.map(|fx| {
                        let mut fx = (*fx).clone();
                        fx.border_box = r(fx.border_box);
                        fx.clip = fx.clip.map(|c| match c {
                            Clip::Inset { rect, radius } => Clip::Inset { rect: r(rect), radius },
                            Clip::Ellipse { cx, cy, rx, ry } => Clip::Ellipse { cx: cx + dx, cy: cy + dy, rx, ry },
                            Clip::Polygon(points) => Clip::Polygon(points.into_iter().map(|(x, y)| (x + dx, y + dy)).collect()),
                        });
                        Arc::new(fx)
                    });
                    Item::PushTransform { m, src: r(src), fx, end: e(end) }
                }
                Item::PushClip { rect, radii, end } => Item::PushClip { rect: r(rect), radii, end: e(end) },
                item @ (Item::PopOpacity | Item::PopTransform | Item::PopClip) => item,
            };
            self.items.push(item);
            self.bounds.push(if *bounds == EVERYWHERE { EVERYWHERE } else { r(*bounds) });
        }
        self.generation = next_generation();
    }

    /// The list as a window `width` × `height` px scrolled by `scroll` shows it: one list without overlays, the
    /// canvas colour painted, with its top left corner at the origin.
    pub fn flattened(&self, width: f32, height: f32, scroll: f32) -> DisplayList {
        let mut out = DisplayList::new();
        out.extent = Rect { x: 0.0, y: 0.0, width, height };
        out.push(Item::Rect { rect: out.extent, color: self.canvas, radii: Radii::default() });
        let view = Some(out.extent);
        out.append_seen(self, 0..self.items.len(), 0.0, -scroll, view);
        for o in &self.overlays {
            out.append_moved(&o.list, 0..o.list.items.len(), 0.0, o.anchor.offset(scroll, height) - scroll);
            out.append_seen(self, o.at..o.until, 0.0, -scroll, view);
        }
        out
    }

    /// Appends a text item with `glyphs` (relative to (x, y), the origin on the baseline).
    pub fn push_text(&mut self, x: f32, y: f32, face: FaceId, size: f32, color: Rgba, glyphs: &[PlacedGlyph]) {
        let start = self.glyphs.len();
        if glyphs.is_empty() || color.a == 0 || start + glyphs.len() > u32::MAX as usize {
            return;
        }
        self.glyphs.extend(glyphs.iter().map(|g| PlacedGlyph { id: g.id, x: clamp_len(g.x), y: clamp_len(g.y) }));
        let range = start as u32..self.glyphs.len() as u32;
        let n = self.items.len();
        self.push(Item::Text { x, y, face, size, color, glyphs: range });
        if self.items.len() == n {
            self.glyphs.truncate(start);
        }
    }

    /// Appends a blurred text shadow of `glyphs` (see [`Item::TextShadow`]).
    #[allow(clippy::too_many_arguments)]
    pub fn push_text_shadow(&mut self, x: f32, y: f32, face: FaceId, size: f32, color: Rgba, blur: f32, glyphs: &[PlacedGlyph]) {
        let start = self.glyphs.len();
        if glyphs.is_empty() || color.a == 0 || start + glyphs.len() > u32::MAX as usize {
            return;
        }
        self.glyphs.extend(glyphs.iter().map(|g| PlacedGlyph { id: g.id, x: clamp_len(g.x), y: clamp_len(g.y) }));
        let range = start as u32..self.glyphs.len() as u32;
        let n = self.items.len();
        self.push(Item::TextShadow { x, y, face, size, color, glyphs: range, blur });
        if self.items.len() == n {
            self.glyphs.truncate(start);
        }
    }

    /// Starts a group painted with `alpha`; returns the index to pass to [`DisplayList::pop_opacity`].
    pub fn push_opacity(&mut self, alpha: f32) -> usize {
        self.items.push(Item::PushOpacity { alpha: clamp_alpha(alpha), end: 0 });
        self.bounds.push(EVERYWHERE);
        self.generation = next_generation();
        self.items.len() - 1
    }

    /// Starts a group put on the page through the matrix `m` (see [`Item::PushTransform`]); returns the index to pass to
    /// [`DisplayList::pop_transform`].
    pub fn push_transform(&mut self, m: [f32; 6]) -> usize {
        self.push_group(m, None)
    }

    /// Like [`DisplayList::push_transform`], with effects (`filter` …) applied to the group.
    pub fn push_group(&mut self, m: [f32; 6], fx: Option<Effects>) -> usize {
        let src = Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
        self.push(Item::PushTransform { m, src, fx: fx.map(Arc::new), end: 0 });
        self.items.len() - 1
    }

    /// Ends the group started at index `push` by [`DisplayList::push_transform`].
    pub fn pop_transform(&mut self, push: usize) {
        if !matches!(self.items.get(push), Some(Item::PushTransform { .. })) {
            return;
        }
        self.close_group(push);
    }

    /// Starts a group painted only inside `rect` rounded by `radii`; returns the index to pass to
    /// [`DisplayList::pop_clip`].
    pub fn push_clip(&mut self, rect: Rect, radii: Radii) -> usize {
        self.items.push(Item::PushClip { rect: clamp_rect(rect), radii: clamp_radii(radii), end: 0 });
        self.bounds.push(EVERYWHERE);
        self.generation = next_generation();
        self.items.len() - 1
    }

    /// Ends the group started at index `push` by [`DisplayList::push_clip`]. Its bounds are the union of its items'
    /// (a superset of what is painted: the rasterizer clips).
    pub fn pop_clip(&mut self, push: usize) {
        if !matches!(self.items.get(push), Some(Item::PushClip { .. })) {
            return;
        }
        self.close_group(push);
    }

    /// Ends the group started at index `push`: the group's bounds are the union of its items'.
    /// Does nothing if `push` is not a group start.
    pub fn pop_opacity(&mut self, push: usize) {
        if !matches!(self.items.get(push), Some(Item::PushOpacity { .. })) {
            return;
        }
        self.close_group(push);
    }

    fn close_group(&mut self, push: usize) {
        if self.bounds.len() != self.items.len() {
            return;
        }
        let end = self.items.len();
        let Ok(end32) = u32::try_from(end) else { return };
        // Inner groups already hold the union of their items: jump over them.
        let mut b: Option<Rect> = None;
        let mut i = push + 1;
        while i < end {
            // What paints nothing (an empty group) has no place: its zero rect must not stretch this one to the corner.
            if !is_empty(self.bounds[i]) {
                b = Some(b.map_or(self.bounds[i], |b| union(b, self.bounds[i])));
            }
            i = match self.items[i] {
                Item::PushOpacity { end: e, .. } | Item::PushClip { end: e, .. } | Item::PushTransform { end: e, .. }
                    if e as usize > i && (e as usize) < end => {
                    e as usize + 1
                }
                _ => i + 1,
            };
        }
        let empty = b.is_none();
        let mut b = b.unwrap_or(Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 });
        let pop = match &mut self.items[push] {
            Item::PushOpacity { end, .. } => {
                *end = end32;
                Item::PopOpacity
            }
            Item::PushTransform { m, src, fx, end } => {
                *end = end32;
                if let Some(fx) = fx.as_ref().filter(|fx| !empty || !fx.backdrop.is_empty()) {
                    // Blur and shadows paint around the items; a backdrop filter paints over the whole border box.
                    let r = fx.reach();
                    b = ltrb(b.x - r, b.y - r, b.x + b.width + r, b.y + b.height + r);
                    if !fx.backdrop.is_empty() {
                        b = if empty { fx.border_box } else { union(b, fx.border_box) };
                    }
                    b = clamp_rect(b);
                }
                *src = b;
                if !is_empty(b) {
                    b = transformed_bounds(m, b);
                }
                Item::PopTransform
            }
            Item::PushClip { end, .. } => {
                *end = end32;
                Item::PopClip
            }
            _ => return,
        };
        self.bounds[push] = b;
        self.items.push(pop);
        self.bounds.push(b);
        self.generation = next_generation();
    }

    /// One line per item, the canvas first.
    pub fn dump(&self, fonts: &Fonts) -> String {
        let mut out = format!("canvas {}", Hex(self.canvas));
        for item in &self.items {
            out.push('\n');
            let _ = self.dump_item(&mut out, item, fonts);
        }
        out
    }

    fn dump_item(&self, out: &mut String, item: &Item, fonts: &Fonts) -> fmt::Result {
        match item {
            Item::Rect { rect, color, radii } => {
                write!(out, "rect {} {}{}", Geo(rect), Hex(*color), Rad(radii))
            }
            Item::Shadow { rect, radii, dx, dy, blur, spread, color } => {
                write!(out, "shadow {} {},{} blur={} spread={} {}{}", Geo(rect), N(*dx), N(*dy), N(*blur), N(*spread), Hex(*color), Rad(radii))
            }
            Item::InsetShadow { rect, radii, dx, dy, blur, spread, color } => {
                write!(out, "insetshadow {} {},{} blur={} spread={} {}{}", Geo(rect), N(*dx), N(*dy), N(*blur), N(*spread), Hex(*color), Rad(radii))
            }
            Item::Border { rect, widths, styles, colors, radii } => {
                write!(out, "border {} ", Geo(rect))?;
                let same = (1..4).all(|s| widths[s] == widths[0] && styles[s] == styles[0] && colors[s] == colors[0]);
                if same {
                    write!(out, "{} {} {}", N(widths[0]), styles[0].as_str(), Hex(colors[0]))?;
                } else {
                    let [t, r, b, l] = *widths;
                    write!(out, "{},{},{},{} ", N(t), N(r), N(b), N(l))?;
                    let [s0, s1, s2, s3] = styles.map(|s| s.as_str());
                    write!(out, "{s0},{s1},{s2},{s3} ")?;
                    let [c0, c1, c2, c3] = colors.map(Hex);
                    write!(out, "{c0},{c1},{c2},{c3}")?;
                }
                write!(out, "{}", Rad(radii))
            }
            Item::Polygon { points, color } => write!(out, "polygon n={} {}", points.len(), Hex(*color)),
            Item::TextShadow { x, y, face, size, color, glyphs, blur } => {
                write!(out, "textshadow {},{} {} {} blur={} {} [{} glyphs]", N(*x), N(*y), fonts.face_name(*face), N(*size), N(*blur), Hex(*color), glyphs.len())
            }
            Item::Text { x, y, face, size, color, glyphs } => {
                write!(out, "text {},{} {} {} {} [", N(*x), N(*y), fonts.face_name(*face), N(*size), Hex(*color))?;
                let placed = self.glyphs.get(glyphs.start as usize..glyphs.end as usize).unwrap_or_default();
                for (i, g) in placed.iter().enumerate() {
                    let sep = if i == 0 { "" } else { " " };
                    write!(out, "{sep}{}@{}", g.id, N(g.x))?;
                    if g.y != 0.0 {
                        write!(out, ":{}", N(g.y))?;
                    }
                }
                out.push(']');
                Ok(())
            }
            Item::Decoration { kind, style, x, width, baseline, ascent, font_size, thickness, offset, color } => {
                let name = match kind {
                    Deco::Underline => "underline",
                    Deco::Overline => "overline",
                    Deco::LineThrough => "line-through",
                };
                let (x, b, w, a, fs) = (N(*x), N(*baseline), N(*width), N(*ascent), N(*font_size));
                write!(out, "{name} {x},{b} {w} asc={a} fs={fs} {}", Hex(*color))?;
                // Only what differs from the defaults, so the common line stays short.
                let mut extra = String::new();
                if *style != DecoStyle::Solid {
                    extra.push_str(&format!(" style={}", style.as_str()));
                }
                if (*thickness - (*font_size / 10.0).max(1.0)).abs() > 0.5 {
                    extra.push_str(&format!(" t={}", N(*thickness)));
                }
                if *offset != 0.0 {
                    extra.push_str(&format!(" o={}", N(*offset)));
                }
                write!(out, "{extra}")?;
                Ok(())
            }
            Item::Gradient { gradient, tile, repeat, clip, radii, alpha } => {
                let kind = match gradient.kind {
                    nexus_css::GradientKind::Linear(_) => "linear",
                    nexus_css::GradientKind::Radial { .. } => "radial",
                    nexus_css::GradientKind::Conic { .. } => "conic",
                };
                let rep = match repeat {
                    [true, true] => "repeat",
                    [true, false] => "repeat-x",
                    [false, true] => "repeat-y",
                    [false, false] => "no-repeat",
                };
                write!(out, "gradient {kind} {} stops {} {rep} clip {}{}", Geo(tile), gradient.stops.len(), Geo(clip), Rad(radii))?;
                if *alpha < 1.0 {
                    write!(out, " alpha={}", N(*alpha))?;
                }
                Ok(())
            }
            Item::Image { key, tile, repeat, clip, radii, alpha, mask } => {
                let rep = match repeat {
                    [true, true] => "repeat",
                    [true, false] => "repeat-x",
                    [false, true] => "repeat-y",
                    [false, false] => "no-repeat",
                };
                write!(out, "image {key} {} {rep} clip {}{}", Geo(tile), Geo(clip), Rad(radii))?;
                if *alpha < 1.0 {
                    write!(out, " alpha={}", N(*alpha))?;
                }
                if let Some(c) = mask {
                    write!(out, " mask={}", Hex(*c))?;
                }
                Ok(())
            }
            Item::PushOpacity { alpha, .. } => write!(out, "push {}", N(*alpha)),
            Item::PopOpacity => write!(out, "pop"),
            Item::PushTransform { m, fx, .. } => {
                write!(out, "transform {} {} {} {} {} {}", N(m[0]), N(m[1]), N(m[2]), N(m[3]), N(m[4]), N(m[5]))?;
                if let Some(fx) = fx {
                    write!(out, " fx filters={} backdrop={} blend={:?} clip={}", fx.filter.len(), fx.backdrop.len(), fx.blend, fx.clip.is_some())?;
                }
                Ok(())
            }
            Item::PopTransform => write!(out, "endtransform"),
            Item::PushClip { rect, radii, .. } => write!(out, "clip {}{}", Geo(rect), Rad(radii)),
            Item::PopClip => write!(out, "endclip"),
        }
    }
}

/// Group alpha in 0 ..= 1; NaN → 0.
fn clamp_alpha(a: f32) -> f32 {
    if a.is_nan() { 0.0 } else { a.clamp(0.0, 1.0) }
}

/// A number in `{}` format without "-0".
struct N(f32);

impl fmt::Display for N {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0 + 0.0)
    }
}

/// `#rrggbbaa`.
struct Hex(Rgba);

impl fmt::Display for Hex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let c = self.0;
        write!(f, "#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
    }
}

/// `x,y wxh`.
struct Geo<'a>(&'a Rect);

impl fmt::Display for Geo<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let r = self.0;
        write!(f, "{},{} {}x{}", N(r.x), N(r.y), N(r.width), N(r.height))
    }
}

/// ` r=10` if all corners are the same circle, ` r=tlx:tly,…` otherwise, nothing without radii.
struct Rad<'a>(&'a Radii);

impl fmt::Display for Rad<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let c = &self.0.0;
        if c.iter().all(|r| r[0] == 0.0 && r[1] == 0.0) {
            return Ok(());
        }
        if c.iter().all(|r| *r == c[0]) && c[0][0] == c[0][1] {
            return write!(f, " r={}", N(c[0][0]));
        }
        write!(f, " r=")?;
        for (i, r) in c.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            write!(f, "{sep}{}:{}", N(r[0]), N(r[1]))?;
        }
        Ok(())
    }
}

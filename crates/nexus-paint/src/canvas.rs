//! The bitmap of a `<canvas>` with a 2D context, and what draws into it (HTML §4.12.5.1). The script side keeps the
//! attributes and sends what is drawn as a list of numbers ([`Canvas::run`]).

use std::sync::Arc;

use nexus_css::{apply_declarations, parse_declaration_block, ComputedStyle, Device, PropertyDeclaration, Rgba};
use nexus_layout::{shape_style, style_font};
use nexus_text::{Fonts, GlyphCache, PathCmd};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pattern, Pixmap, PixmapPaint, PixmapRef, Point, PremultipliedColorU8, RadialGradient, Rect, Shader, SpreadMode, Stroke, StrokeDash,
    SweepGradient, Transform,
};

use crate::effects::blur;

/// A side longer than this, or more pixels than this, gives a canvas that draws nothing (as in Chrome).
const MAX_SIDE: u32 = 32_767;
const MAX_AREA: u64 = 100_000_000;
/// Coordinates beyond this are cut: the rasterizer's math does not hold there.
const FAR: f64 = 1_000_000.0;

/// The operations of [`Canvas::run`], each followed by its numbers.
pub mod op {
    pub const SAVE: u32 = 1;
    pub const RESTORE: u32 = 2;
    /// a b c d e f
    pub const TRANSFORM: u32 = 3;
    pub const ALPHA: u32 = 4;
    /// Index into the list of `globalCompositeOperation` values.
    pub const COMPOSITE: u32 = 5;
    pub const LINE_WIDTH: u32 = 6;
    pub const LINE_CAP: u32 = 7;
    pub const LINE_JOIN: u32 = 8;
    pub const MITER: u32 = 9;
    /// offset, count, lengths
    pub const DASH: u32 = 10;
    /// color blur x y
    pub const SHADOW: u32 = 11;
    pub const SMOOTHING: u32 = 12;
    /// target (0 fill, 1 stroke), color
    pub const COLOR: u32 = 13;
    /// target, kind (0 linear, 1 radial, 2 conic), 6 numbers, count, (offset, color)…
    pub const GRADIENT: u32 = 14;
    /// target, picture, repeat (1 across, 2 down, 3 both), matrix
    pub const PATTERN: u32 = 15;
    /// font (text), align, baseline, rtl, letter spacing, word spacing
    pub const FONT: u32 = 16;
    pub const BEGIN: u32 = 20;
    pub const MOVE: u32 = 21;
    pub const LINE: u32 = 22;
    pub const QUAD: u32 = 23;
    pub const CUBIC: u32 = 24;
    pub const CLOSE: u32 = 25;
    /// x y rx ry rotation start end counterclockwise
    pub const ELLIPSE: u32 = 26;
    /// x1 y1 x2 y2 radius
    pub const ARC_TO: u32 = 27;
    pub const RECT: u32 = 28;
    /// Sets the current path aside for that of a `Path2D`.
    pub const SUB: u32 = 29;
    pub const SUB_END: u32 = 30;
    /// A matrix for the path operations up to `UNMAP`.
    pub const MAP: u32 = 31;
    pub const UNMAP: u32 = 32;
    pub const FILL: u32 = 40;
    pub const STROKE: u32 = 41;
    pub const CLIP: u32 = 42;
    pub const CLEAR_RECT: u32 = 43;
    pub const FILL_RECT: u32 = 44;
    pub const STROKE_RECT: u32 = 45;
    /// text x y max-width (below 0: none)
    pub const FILL_TEXT: u32 = 46;
    pub const STROKE_TEXT: u32 = 47;
    /// picture, sx sy sw sh, dx dy dw dh
    pub const IMAGE: u32 = 48;

    /// How many of the numbers in `rest` belong to the operation `what` before them; `None` for one there is not, or if
    /// some are missing.
    pub(super) fn len(what: u32, rest: &[f64]) -> Option<usize> {
        let n = match what {
            SAVE | RESTORE | BEGIN | CLOSE | SUB | SUB_END | UNMAP | STROKE => 0,
            ALPHA | COMPOSITE | LINE_WIDTH | LINE_CAP | LINE_JOIN | MITER | SMOOTHING | FILL | CLIP => 1,
            COLOR | MOVE | LINE => 2,
            SHADOW | QUAD | RECT | CLEAR_RECT | FILL_RECT | STROKE_RECT | FILL_TEXT | STROKE_TEXT => 4,
            ARC_TO => 5,
            TRANSFORM | FONT | CUBIC | MAP => 6,
            ELLIPSE => 8,
            PATTERN | IMAGE => 9,
            DASH => (*rest.get(1)? as usize).saturating_add(2),
            GRADIENT => (*rest.get(8)? as usize).saturating_mul(2).saturating_add(9),
            _ => return None,
        };
        (n <= rest.len()).then_some(n)
    }
}

/// The fonts a list of operations sets. The texts are laid out before anything is drawn: that needs the fonts of the
/// page, which stay with its thread, while the drawing may happen on another one.
pub struct Letters {
    font: Arc<ComputedStyle>,
    stack: Vec<Arc<ComputedStyle>>,
}

/// What [`Canvas::run`] needs to know of a list of operations beforehand.
#[derive(Default)]
pub struct Prepared {
    /// For each text that is drawn, in order; `None` for one that is missing.
    texts: Vec<Option<Laid>>,
    /// The numbers of the pictures it draws.
    pub pictures: Vec<i64>,
}

impl Default for Letters {
    fn default() -> Letters {
        Letters { font: Arc::new(font_style("10px sans-serif", 16.0).unwrap_or_else(ComputedStyle::initial)), stack: Vec::new() }
    }
}

impl Letters {
    /// Goes through `ops` as [`Canvas::run`] will do; texts among them are places in `texts`.
    pub fn prepare(&mut self, ops: &[f64], texts: &[String], fonts: &mut Fonts) -> Prepared {
        let mut out = Prepared::default();
        let mut i = 0;
        while let Some((&what, rest)) = ops.get(i..).and_then(<[f64]>::split_first) {
            let what = what as u32;
            let Some(n) = op::len(what, rest) else { break };
            i += 1 + n;
            match what {
                op::SAVE => self.stack.push(self.font.clone()),
                op::RESTORE => self.font = self.stack.pop().unwrap_or_else(|| self.font.clone()),
                op::FONT => {
                    if let Some(mut style) = texts.get(rest[0] as usize).and_then(|t| font_style(t, 16.0)) {
                        spaced(&mut style, rest[4] as f32, rest[5] as f32);
                        self.font = Arc::new(style);
                    }
                }
                op::FILL_TEXT | op::STROKE_TEXT => out.texts.push(texts.get(rest[0] as usize).map(|t| lay_text(fonts, &self.font, t))),
                op::PATTERN => out.pictures.push(rest[1] as i64),
                op::IMAGE => out.pictures.push(rest[0] as i64),
                _ => {}
            }
        }
        out
    }
}

/// Premultiplied pixels to draw from, shared with whoever holds them.
#[derive(Clone)]
pub struct Picture {
    pixmap: Arc<Pixmap>,
    /// It comes from another origin that did not allow reading it.
    pub tainted: bool,
}

impl Picture {
    pub fn new(width: u32, height: u32, data: Vec<u8>, tainted: bool) -> Option<Picture> {
        let pixmap = Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(width, height)?)?;
        Some(Picture { pixmap: Arc::new(pixmap), tainted })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }

    /// Straight (not premultiplied) RGBA.
    pub fn rgba(&self) -> Vec<u8> {
        (*self.pixmap).clone().take_demultiplied()
    }
}

/// What a text measures at the origin, in px: its advance and the box of its ink around the alphabetic baseline
/// (left, ascent, right, descent), and of its font ascent, descent and those of the em box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub width: f32,
    pub ink: [f32; 4],
    pub font: [f32; 2],
    pub em: [f32; 2],
}

/// What pictures the numbers in the operations mean, and what text is drawn with ([`Fonts::for_painting`] will do).
pub struct Tools<'a> {
    pub fonts: &'a Fonts,
    pub glyphs: &'a mut GlyphCache,
    pub picture: &'a mut dyn FnMut(i64) -> Option<Picture>,
}

#[derive(Clone)]
enum Style {
    Color(Color),
    Gradient(Arc<Gradient>),
    Pattern { picture: Picture, repeat: u32, matrix: Transform },
}

struct Gradient {
    kind: u32,
    at: [f32; 6],
    stops: Vec<GradientStop>,
}

#[derive(Clone)]
struct Shadow {
    color: Rgba,
    blur: f32,
    x: f32,
    y: f32,
}

#[derive(Clone)]
struct State {
    ctm: Transform,
    /// What drawing is limited to; `None`: the whole bitmap.
    clip: Option<Arc<Mask>>,
    fill: Style,
    stroke: Style,
    alpha: f32,
    composite: BlendMode,
    /// `copy` and those that also change pixels outside of what is drawn.
    whole: bool,
    line: Stroke,
    /// The lengths and offset of `line.dash`, which does not give them back.
    dash: (Vec<f32>, f32),
    shadow: Shadow,
    smoothing: bool,
    align: u32,
    baseline: u32,
    rtl: bool,
}

impl State {
    fn new() -> State {
        State {
            ctm: Transform::identity(),
            clip: None,
            fill: Style::Color(Color::BLACK),
            stroke: Style::Color(Color::BLACK),
            alpha: 1.0,
            composite: BlendMode::SourceOver,
            whole: false,
            line: Stroke { miter_limit: 10.0, ..Stroke::default() },
            dash: (Vec::new(), 0.0),
            shadow: Shadow { color: Rgba::TRANSPARENT, blur: 0.0, x: 0.0, y: 0.0 },
            smoothing: true,
            align: 0,
            baseline: 3,
            rtl: false,
        }
    }
}

/// The current path, in pixels of the bitmap (the matrix applies when a point is added).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seg {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// What is drawn at once.
enum Shape<'a> {
    Path { path: &'a Path, rule: FillRule, style: &'a Style },
    /// A line thinner than a pixel, with its stroke in pixels.
    Thin { path: &'a Path, stroke: &'a Stroke, style: &'a Style },
    /// `matrix` takes pixels of the picture to pixels of the bitmap; `path` is where it goes.
    Picture { path: &'a Path, pixels: PixmapRef<'a>, matrix: Transform, quality: FilterQuality },
}

pub struct Canvas {
    /// `None`: no area, or too large. Shared with the pictures made of it until one of them changes.
    pixels: Option<Arc<Pixmap>>,
    width: u32,
    height: u32,
    /// `{alpha: false}`: starts black, and no pixel is ever transparent.
    opaque: bool,
    state: State,
    stack: Vec<State>,
    path: Vec<Seg>,
    aside: Vec<Vec<Seg>>,
    maps: Vec<Transform>,
    /// The pixels cannot be read: a picture of another origin was drawn.
    pub tainted: bool,
    /// Something was drawn since the last [`Canvas::take_changed`].
    changed: bool,
    /// What is drawn now will be cleared before anybody sees it: only what stays of an operation is done.
    idle: bool,
}

/// Looks for the last time everything drawn so far is cleared, without drawing (see [`Canvas::wipes`]).
pub struct Wipes {
    size: (f32, f32),
    ctm: Transform,
    clipped: bool,
    maps: usize,
    stack: Vec<(Transform, bool)>,
}

impl Wipes {
    /// Where in `ops`, the next to be carried out, the last operation is that clears the whole canvas.
    pub fn last_in(&mut self, ops: &[f64]) -> Option<usize> {
        let (mut last, mut i) = (None, 0);
        while i < ops.len() {
            let (what, rest) = (ops[i] as u32, &ops[i + 1..]);
            let Some(n) = op::len(what, rest) else { break };
            match (what, &rest[..n]) {
                (op::SAVE, _) => self.stack.push((self.ctm, self.clipped)),
                (op::RESTORE, _) => (self.ctm, self.clipped) = self.stack.pop().unwrap_or((self.ctm, self.clipped)),
                (op::TRANSFORM, &[a, b, c, d, e, f]) => self.ctm = matrix([a, b, c, d, e, f]),
                (op::CLIP, _) => self.clipped = true,
                (op::MAP, _) => self.maps += 1,
                (op::UNMAP, _) => self.maps = self.maps.saturating_sub(1),
                (op::CLEAR_RECT, &[x, y, w, h]) if !self.clipped && self.maps == 0 => {
                    if build(&rectangle(self.ctm, [x, y, w, h])).is_some_and(|p| covers(self.ctm, p.bounds(), self.size)) {
                        last = Some(i);
                    }
                }
                _ => {}
            }
            i += 1 + n;
        }
        last
    }
}

/// Whether a rectangle under `ctm` with these bounds is all of a canvas.
fn covers(ctm: Transform, b: Rect, (w, h): (f32, f32)) -> bool {
    !ctm.has_skew() && b.left() <= 0.0 && b.top() <= 0.0 && b.right() >= w && b.bottom() >= h
}

/// The point `x`, `y` under `m`.
fn place(m: Transform, x: f64, y: f64) -> Point {
    let (a, b, c, d, e, f) = (f64::from(m.sx), f64::from(m.ky), f64::from(m.kx), f64::from(m.sy), f64::from(m.tx), f64::from(m.ty));
    point(a * x + c * y + e, b * x + d * y + f)
}

fn rectangle(m: Transform, [x, y, w, h]: [f64; 4]) -> [Seg; 5] {
    let line = |x, y| Seg::Line(place(m, x, y));
    [Seg::Move(place(m, x, y)), line(x + w, y), line(x + w, y + h), line(x, y + h), Seg::Close]
}

fn color(packed: f64) -> Rgba {
    let v = packed as u32;
    Rgba { r: (v >> 24) as u8, g: (v >> 16) as u8, b: (v >> 8) as u8, a: v as u8 }
}

fn skia_color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// The color CSS `text` stands for, as 0xRRGGBBAA.
pub fn parse_canvas_color(text: &str) -> Option<u32> {
    let block = parse_declaration_block(&format!("color:{}", text.trim()));
    let [d] = block.decls.as_slice() else { return None };
    let PropertyDeclaration::Color(c) = &d.decl else { return None };
    let c = c.resolve(Rgba::BLACK);
    (!d.important).then_some(u32::from_be_bytes([c.r, c.g, c.b, c.a]))
}

/// The style of the CSS `font` value `text`, with `em` as the size its `em`s mean; `None` if it is no such value.
fn font_style(text: &str, em: f32) -> Option<ComputedStyle> {
    let block = parse_declaration_block(&format!("font:{text}"));
    if block.decls.is_empty() || block.decls.iter().any(|d| d.important || matches!(d.decl, PropertyDeclaration::CssWide(..) | PropertyDeclaration::Unparsed(..) | PropertyDeclaration::Custom(..))) {
        return None;
    }
    let mut base = ComputedStyle::initial();
    Arc::make_mut(&mut base.inherited).font_size = nexus_css::F32(em);
    let decls: Vec<_> = block.decls.iter().map(|d| &d.decl).collect();
    Some(apply_declarations(&base, &decls, &Device::DESKTOP))
}

/// The CSS `font` value `text` as `ctx.font` gives it back; `None` if it is none.
pub fn canvas_font(text: &str, em: f32) -> Option<String> {
    let style = font_style(text, em)?;
    let get = |name| style.property(name).unwrap_or_default();
    let mut out = String::new();
    for (name, plain) in [("font-style", "normal"), ("font-weight", "400"), ("font-variant-caps", "normal")] {
        let v = get(name);
        if v != plain {
            out.push_str(if v == "700" { "bold" } else { &v });
            out.push(' ');
        }
    }
    Some(format!("{out}{} {}", get("font-size"), get("font-family")))
}

fn mul(a: Transform, b: Transform) -> Transform {
    a.pre_concat(b)
}

fn point(x: f64, y: f64) -> Point {
    let cut = |v: f64| if v.is_finite() { v.clamp(-FAR, FAR) as f32 } else { 0.0 };
    Point::from_xy(cut(x), cut(y))
}

fn build(segs: &[Seg]) -> Option<Path> {
    let mut b = PathBuilder::with_capacity(segs.len(), segs.len() * 2);
    for s in segs {
        match *s {
            Seg::Move(p) => b.move_to(p.x, p.y),
            Seg::Line(p) => b.line_to(p.x, p.y),
            Seg::Quad(c, p) => b.quad_to(c.x, c.y, p.x, p.y),
            Seg::Cubic(c, d, p) => b.cubic_to(c.x, c.y, d.x, d.y, p.x, p.y),
            Seg::Close => b.close(),
        }
    }
    b.finish()
}

/// Half as large in the directions asked for, each pixel the mean of those it stands for.
fn halved(src: PixmapRef<'_>, across: bool, down: bool) -> Option<Pixmap> {
    let (w, h) = (src.width(), src.height());
    let (dx, dy) = (if across { 2 } else { 1 }, if down { 2 } else { 1 });
    let mut out = Pixmap::new(w.div_ceil(dx), h.div_ceil(dy))?;
    let (px, ow) = (src.pixels(), out.width());
    for (i, o) in out.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as u32 % ow * dx, i as u32 / ow * dy);
        let mut sum = [0u32; 4];
        for (ox, oy) in [(0, 0), (dx - 1, 0), (0, dy - 1), (dx - 1, dy - 1)] {
            let p = px[((y + oy).min(h - 1) * w + (x + ox).min(w - 1)) as usize];
            for (s, v) in sum.iter_mut().zip([p.red(), p.green(), p.blue(), p.alpha()]) {
                *s += u32::from(v);
            }
        }
        let [r, g, b, a] = sum.map(|s| ((s + 2) / 4) as u8);
        *o = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)?;
    }
    Some(out)
}

fn premultiply(p: &[u8]) -> PremultipliedColorU8 {
    tiny_skia::ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply()
}

impl Canvas {
    pub fn new(width: u32, height: u32, opaque: bool) -> Canvas {
        let mut c = Canvas {
            pixels: None,
            width: 0,
            height: 0,
            opaque,
            state: State::new(),
            stack: Vec::new(),
            path: Vec::new(),
            aside: Vec::new(),
            maps: Vec::new(),
            tainted: false,
            changed: false,
            idle: false,
        };
        c.reset(width, height);
        c
    }

    /// Empty, with everything as at the start, `width` x `height` large.
    pub fn reset(&mut self, width: u32, height: u32) {
        let fits = width <= MAX_SIDE && height <= MAX_SIDE && u64::from(width) * u64::from(height) <= MAX_AREA;
        if self.pixels.as_ref().is_none_or(|p| (p.width(), p.height()) != (width, height)) {
            self.pixels = if fits { Pixmap::new(width, height).map(Arc::new) } else { None };
        }
        if let Some(p) = &mut self.pixels {
            Arc::make_mut(p).fill(if self.opaque { Color::BLACK } else { Color::TRANSPARENT });
        }
        (self.width, self.height) = (width, height);
        self.state = State::new();
        self.stack.clear();
        self.path.clear();
        self.aside.clear();
        self.maps.clear();
        self.tainted = false;
        self.changed = true;
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Premultiplied RGBA; `None` for a canvas without pixels.
    pub fn data(&self) -> Option<&[u8]> {
        self.pixels.as_ref().map(|p| p.data())
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// The canvas as it is now, to draw from.
    pub fn picture(&self) -> Option<Picture> {
        Some(Picture { pixmap: self.pixels.clone()?, tainted: self.tainted })
    }

    pub fn png(&self) -> Option<Vec<u8>> {
        self.pixels.as_ref()?.encode_png().ok()
    }

    /// Straight RGBA of the rectangle; transparent black outside of the bitmap.
    pub fn read(&self, x: i64, y: i64, w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0; w as usize * h as usize * 4];
        let Some(pm) = &self.pixels else { return out };
        let (pw, ph, px) = (i64::from(pm.width()), i64::from(pm.height()), pm.pixels());
        for (row, line) in out.chunks_exact_mut((w as usize * 4).max(1)).enumerate() {
            let sy = y + row as i64;
            if sy < 0 || sy >= ph {
                continue;
            }
            for sx in x.max(0)..(x + i64::from(w)).min(pw) {
                let p = px[(sy * pw + sx) as usize].demultiply();
                let at = (sx - x) as usize * 4;
                line[at..at + 4].copy_from_slice(&[p.red(), p.green(), p.blue(), p.alpha()]);
            }
        }
        out
    }

    /// Puts the part `dirty` (x, y, width, height) of the straight RGBA picture `data`, `w` wide, with its origin
    /// at `x`, `y`: as they are, without matrix, clip or alpha.
    pub fn write(&mut self, data: &[u8], w: u32, x: i64, y: i64, dirty: [i64; 4]) {
        let opaque = self.opaque;
        let Some(pm) = self.pixels.as_mut().map(Arc::make_mut) else { return };
        let h = data.len() as i64 / 4 / i64::from(w.max(1));
        let (pw, ph) = (i64::from(pm.width()), i64::from(pm.height()));
        let [dx, dy, dw, dh] = dirty;
        let px = pm.pixels_mut();
        for sy in dy.max(0).max(-y)..(dy + dh).min(h).min(ph - y) {
            for sx in dx.max(0).max(-x)..(dx + dw).min(i64::from(w)).min(pw - x) {
                let at = (sy * i64::from(w) + sx) as usize * 4;
                let mut p = premultiply(&data[at..at + 4]);
                if opaque {
                    p = PremultipliedColorU8::from_rgba(p.red(), p.green(), p.blue(), 255).unwrap_or(p);
                }
                px[((y + sy) * pw + x + sx) as usize] = p;
            }
        }
        self.changed = true;
    }

    /// Whether the point (in pixels of the bitmap) is in the current path, or on its stroke.
    pub fn hit(&self, x: f64, y: f64, even_odd: bool, stroke: bool) -> bool {
        let Some(path) = build(&self.path) else { return false };
        let path = if stroke { self.stroked(&path) } else { Some(path) };
        // One pixel around the point, without anti-aliasing: covered if its middle is inside.
        let at = Transform::from_translate(0.5 - point(x, y).x, 0.5 - point(x, y).y);
        let (Some(path), Some(mut m)) = (path.and_then(|p| p.transform(at)), Mask::new(1, 1)) else { return false };
        m.fill_path(&path, if even_odd && !stroke { FillRule::EvenOdd } else { FillRule::Winding }, false, Transform::identity());
        m.data()[0] > 0
    }

    // ---- paths ----

    fn matrix(&self) -> Transform {
        self.maps.last().map_or(self.state.ctm, |m| mul(self.state.ctm, *m))
    }

    fn at(&self, x: f64, y: f64) -> Point {
        place(self.matrix(), x, y)
    }

    /// Where the path is now, in its own units; `None` without one.
    fn here(&self) -> Option<(f64, f64)> {
        let end = match *self.path.last()? {
            Seg::Move(p) | Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => p,
            Seg::Close => self.path.iter().rev().find_map(|s| if let Seg::Move(p) = s { Some(*p) } else { None })?,
        };
        let mut p = [end];
        self.matrix().invert()?.map_points(&mut p);
        Some((f64::from(p[0].x), f64::from(p[0].y)))
    }

    /// A subpath to go on with: after closing one the next starts where it did.
    fn go_on(&mut self, x: f64, y: f64) {
        match self.path.last() {
            None => self.path.push(Seg::Move(self.at(x, y))),
            Some(Seg::Close) => {
                if let Some(start) = self.path.iter().rev().find_map(|s| if let Seg::Move(p) = s { Some(*p) } else { None }) {
                    self.path.push(Seg::Move(start));
                }
            }
            _ => {}
        }
    }

    fn line_to(&mut self, x: f64, y: f64) {
        if self.path.is_empty() {
            return self.path.push(Seg::Move(self.at(x, y)));
        }
        self.go_on(x, y);
        self.path.push(Seg::Line(self.at(x, y)));
    }

    #[allow(clippy::too_many_arguments)]
    fn ellipse(&mut self, x: f64, y: f64, rx: f64, ry: f64, rotation: f64, start: f64, end: f64, back: bool) {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let full = if back { start - end >= TAU } else { end - start >= TAU };
        let sweep = if full {
            if back { -TAU } else { TAU }
        } else {
            let turn = (end - start).rem_euclid(TAU);
            if back && turn > 0.0 { turn - TAU } else { turn }
        };
        let (sin, cos) = rotation.sin_cos();
        let place = |c: &Canvas, a: f64, da: f64| {
            // The point at angle `a`, and moved along the tangent by `da`.
            let (px, py) = (rx * (a.cos() - da * a.sin()), ry * (a.sin() + da * a.cos()));
            c.at(x + px * cos - py * sin, y + px * sin + py * cos)
        };
        let first = place(self, start, 0.0);
        if self.path.is_empty() {
            self.path.push(Seg::Move(first));
        } else {
            self.go_on(0.0, 0.0);
            self.path.push(Seg::Line(first));
        }
        let n = (sweep.abs() / FRAC_PI_2).ceil().max(1.0);
        let step = sweep / n;
        if step == 0.0 {
            return;
        }
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..n as u32 {
            let (a, b) = (start + step * f64::from(i), start + step * f64::from(i + 1));
            self.path.push(Seg::Cubic(place(self, a, k), place(self, b, -k), place(self, b, 0.0)));
        }
    }

    fn arc_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, r: f64) {
        let Some((x0, y0)) = self.here() else { return self.line_to(x1, y1) };
        let (ax, ay, bx, by) = (x0 - x1, y0 - y1, x2 - x1, y2 - y1);
        let (la, lb) = (ax.hypot(ay), bx.hypot(by));
        let cross = ax * by - ay * bx;
        if la == 0.0 || lb == 0.0 || r == 0.0 || cross.abs() < 1e-9 * la * lb {
            return self.line_to(x1, y1);
        }
        let (ux, uy, vx, vy) = (ax / la, ay / la, bx / lb, by / lb);
        let half = (ux * vx + uy * vy).clamp(-1.0, 1.0).acos() / 2.0;
        let (t, far) = (r / half.tan(), r / half.sin());
        let (mx, my) = (ux + vx, uy + vy);
        let lm = mx.hypot(my);
        let (cx, cy) = (x1 + mx / lm * far, y1 + my / lm * far);
        let from = (y1 + uy * t - cy).atan2(x1 + ux * t - cx);
        let to = (y1 + vy * t - cy).atan2(x1 + vx * t - cx);
        self.line_to(x1 + ux * t, y1 + uy * t);
        self.ellipse(cx, cy, r, r, 0.0, from, to, cross > 0.0);
    }

    fn rect(&mut self, [x, y, w, h]: [f64; 4]) {
        let p = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| self.at(x, y));
        self.path.extend([Seg::Move(p[0]), Seg::Line(p[1]), Seg::Line(p[2]), Seg::Line(p[3]), Seg::Close, Seg::Move(p[0])]);
    }

    /// The outline of the stroke of `path` (in pixels of the bitmap).
    fn stroked(&self, path: &Path) -> Option<Path> {
        let ctm = self.state.ctm;
        // The pen is moved by the matrix too: stroked in its units.
        let back = ctm.invert()?;
        let own = path.clone().transform(back)?;
        let scale = tiny_skia::PathStroker::compute_resolution_scale(&ctm);
        let dashed = self.state.line.dash.as_ref().map(|d| own.dash(d, scale));
        let own = match dashed {
            Some(d) => d?,
            None => own,
        };
        own.stroke(&self.state.line, scale)?.transform(ctm)
    }

    // ---- drawing ----

    fn paint(&self, style: &Style, alpha: f32, blend: BlendMode) -> Option<Paint<'static>> {
        let ctm = self.state.ctm;
        let mut shader = match style {
            Style::Color(c) => Shader::SolidColor(*c),
            Style::Gradient(g) => {
                let [x0, y0, a, b, c, d] = g.at;
                let stops = g.stops.clone();
                match g.kind {
                    0 if (x0, y0) != (a, b) => LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(a, b), stops, SpreadMode::Pad, ctm)?,
                    // x0 y0 r0 x1 y1 r1
                    1 if (x0, y0, a) != (b, c, d) => RadialGradient::new(Point::from_xy(x0, y0), a, Point::from_xy(b, c), d, stops, SpreadMode::Pad, ctm)?,
                    // x y angle
                    2 => {
                        let turned = ctm.pre_translate(x0, y0).pre_rotate(a.to_degrees());
                        SweepGradient::new(Point::from_xy(0.0, 0.0), 0.0, 360.0, stops, SpreadMode::Pad, turned)?
                    }
                    _ => return None,
                }
            }
            Style::Pattern { .. } => return None,
        };
        shader.apply_opacity(alpha);
        Some(Paint { shader, blend_mode: blend, anti_alias: true, ..Paint::default() })
    }

    /// Draws `shape` into `to`, whose top left corner is at `off` of the bitmap.
    fn emit(&self, to: &mut Pixmap, off: (i32, i32), shape: &Shape<'_>, blend: BlendMode, mask: Option<&Mask>) {
        let shift = Transform::from_translate(-off.0 as f32, -off.1 as f32);
        let alpha = self.state.alpha;
        match *shape {
            Shape::Path { path, rule, style: Style::Pattern { picture, repeat, matrix } } => {
                let at = mul(self.state.ctm, *matrix);
                let quality = if self.state.smoothing { FilterQuality::Bilinear } else { FilterQuality::Nearest };
                let shader = Pattern::new((*picture.pixmap).as_ref(), SpreadMode::Repeat, quality, alpha, at);
                let paint = Paint { shader, blend_mode: blend, anti_alias: true, ..Paint::default() };
                if *repeat == 3 {
                    return to.fill_path(path, &paint, rule, shift, mask);
                }
                // One copy only in a direction: the rest of the plane is empty.
                let (w, h) = (picture.pixmap.width() as f32, picture.pixmap.height() as f32);
                let (x, w) = if repeat & 1 == 0 { (0.0, w) } else { (-FAR as f32, 2.0 * FAR as f32) };
                let (y, h) = if repeat & 2 == 0 { (0.0, h) } else { (-FAR as f32, 2.0 * FAR as f32) };
                let tile = Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect).and_then(|p| p.transform(at.post_concat(shift)));
                let (Some(tile), Some(mut only)) = (tile, mask.cloned().or_else(|| all(to.width(), to.height()))) else { return };
                only.intersect_path(&tile, FillRule::Winding, true, Transform::identity());
                to.fill_path(path, &paint, rule, shift, Some(&only));
            }
            Shape::Path { path, rule, style } => {
                if let Some(paint) = self.paint(style, alpha, blend) {
                    to.fill_path(path, &paint, rule, shift, mask);
                }
            }
            Shape::Thin { path, stroke, style } => {
                if let Some(paint) = self.paint(style, alpha, blend) {
                    to.stroke_path(path, &paint, stroke, shift, mask);
                }
            }
            Shape::Picture { path, pixels, matrix, quality } => {
                let shader = Pattern::new(pixels, SpreadMode::Pad, quality, alpha, matrix);
                to.fill_path(path, &Paint { shader, blend_mode: blend, anti_alias: true, ..Paint::default() }, FillRule::Winding, shift, mask);
            }
        }
    }

    /// Whether nothing at all is left of what is drawn now. (Not so for a pattern: its picture may be of another origin.)
    fn skips(&self, stroke: bool) -> bool {
        self.idle && !matches!(if stroke { &self.state.stroke } else { &self.state.fill }, Style::Pattern { .. })
    }

    fn draw(&mut self, shape: &Shape<'_>) {
        if self.idle {
            return;
        }
        let Some(mut pm) = self.pixels.take() else { return };
        let to = Arc::make_mut(&mut pm);
        self.draw_on(to, shape);
        if self.opaque && self.state.composite != BlendMode::SourceOver {
            // Whatever the operation left transparent is black.
            for p in to.pixels_mut().iter_mut().filter(|p| p.alpha() != 255) {
                *p = PremultipliedColorU8::from_rgba(p.red(), p.green(), p.blue(), 255).unwrap_or(*p);
            }
        }
        self.pixels = Some(pm);
        self.changed = true;
    }

    fn draw_on(&self, pm: &mut Pixmap, shape: &Shape<'_>) {
        let st = &self.state;
        let mask = st.clip.as_deref();
        let layer_paint = |blend| PixmapPaint { blend_mode: blend, opacity: 1.0, quality: FilterQuality::Nearest };
        let sh = &st.shadow;
        if sh.color.a > 0 && (sh.blur > 0.0 || sh.x != 0.0 || sh.y != 0.0) && !st.whole {
            let sigma = sh.blur / 2.0;
            let edge = (sigma * 3.0).ceil() as i32 + 1;
            let path = match shape {
                Shape::Path { path, .. } | Shape::Thin { path, .. } | Shape::Picture { path, .. } => path,
            };
            // The part whose shadow can be seen.
            let b = path.bounds();
            let (ox, oy) = (sh.x.round() as i32, sh.y.round() as i32);
            let left = (b.left().floor() as i32 - edge).max(-ox - edge);
            let top = (b.top().floor() as i32 - edge).max(-oy - edge);
            let right = (b.right().ceil() as i32 + edge).min(pm.width() as i32 - ox + edge);
            let bottom = (b.bottom().ceil() as i32 + edge).min(pm.height() as i32 - oy + edge);
            if right > left && bottom > top
                && let Some(mut layer) = Pixmap::new((right - left) as u32, (bottom - top) as u32)
            {
                self.emit(&mut layer, (left, top), shape, BlendMode::SourceOver, None);
                for p in layer.pixels_mut() {
                    let a = (u32::from(p.alpha()) * u32::from(sh.color.a) + 127) / 255;
                    let of = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
                    *p = PremultipliedColorU8::from_rgba(of(sh.color.r), of(sh.color.g), of(sh.color.b), a as u8).unwrap_or(PremultipliedColorU8::TRANSPARENT);
                }
                if sigma > 0.0 {
                    let (w, h) = (layer.width() as usize, layer.height() as usize);
                    blur(layer.data_mut(), w, h, sigma);
                }
                pm.draw_pixmap(left + ox, top + oy, layer.as_ref(), &layer_paint(st.composite), Transform::identity(), mask);
            }
        }
        if st.whole {
            // Pixels outside of the shape change too: as if the whole bitmap was drawn with it.
            let Some(mut layer) = Pixmap::new(pm.width(), pm.height()) else { return };
            self.emit(&mut layer, (0, 0), shape, BlendMode::SourceOver, None);
            return pm.draw_pixmap(0, 0, layer.as_ref(), &layer_paint(st.composite), Transform::identity(), mask);
        }
        self.emit(pm, (0, 0), shape, st.composite, mask);
    }

    /// Draws `path` (in pixels of the bitmap) with the fill or stroke style.
    fn draw_path(&mut self, path: &Path, rule: FillRule, stroke: bool) {
        // A matrix without area draws nothing.
        if self.skips(stroke) || self.state.ctm.invert().is_none() {
            return;
        }
        let style = if stroke { self.state.stroke.clone() } else { self.state.fill.clone() };
        if let Style::Pattern { picture, .. } = &style {
            self.tainted |= picture.tainted;
        }
        if stroke {
            let scale = tiny_skia::PathStroker::compute_resolution_scale(&self.state.ctm);
            let line = &self.state.line;
            if line.width * scale < 1.0 && !matches!(style, Style::Pattern { .. }) {
                let dash = line.dash.is_some().then(|| self.state.dash.0.iter().map(|v| v * scale).collect());
                let thin = Stroke {
                    width: line.width * scale,
                    dash: dash.and_then(|d| StrokeDash::new(d, self.state.dash.1 * scale)),
                    ..line.clone()
                };
                return self.draw(&Shape::Thin { path, stroke: &thin, style: &style });
            }
            if let Some(outline) = self.stroked(path) {
                self.draw(&Shape::Path { path: &outline, rule: FillRule::Winding, style: &style });
            }
        } else {
            self.draw(&Shape::Path { path, rule, style: &style });
        }
    }

    fn own_rect(&self, r: [f64; 4]) -> Option<Path> {
        build(&rectangle(self.matrix(), r))
    }

    fn clear_rect(&mut self, r: [f64; 4]) {
        if self.idle {
            return;
        }
        let Some(path) = self.own_rect(r) else { return };
        let Some(pm) = self.pixels.as_mut().map(Arc::make_mut) else { return };
        let b = path.bounds();
        let st = &self.state;
        let clear = if self.opaque { Color::BLACK } else { Color::TRANSPARENT };
        if st.clip.is_none() && covers(st.ctm, b, (self.width as f32, self.height as f32)) {
            pm.fill(clear);
        } else {
            let blend = if self.opaque { BlendMode::SourceOver } else { BlendMode::Clear };
            let paint = Paint { shader: Shader::SolidColor(Color::BLACK), blend_mode: blend, anti_alias: true, ..Paint::default() };
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), st.clip.as_deref());
        }
        self.changed = true;
    }

    fn clip(&mut self, even_odd: bool) {
        let Some((w, h)) = self.pixels.as_ref().map(|p| (p.width(), p.height())) else { return };
        let rule = if even_odd { FillRule::EvenOdd } else { FillRule::Winding };
        let path = build(&self.path);
        let mask = match (self.state.clip.take(), path) {
            (_, None) => Mask::new(w, h),
            (None, Some(path)) => Mask::new(w, h).map(|mut m| {
                m.fill_path(&path, rule, true, Transform::identity());
                m
            }),
            (Some(old), Some(path)) => {
                let mut m = Arc::unwrap_or_clone(old);
                m.intersect_path(&path, rule, true, Transform::identity());
                Some(m)
            }
        };
        self.state.clip = mask.map(Arc::new);
    }

    fn image(&mut self, picture: &Picture, s: [f64; 4], d: [f64; 4]) {
        let (pw, ph) = (f64::from(picture.pixmap.width()), f64::from(picture.pixmap.height()));
        let ([mut sx, mut sy, mut sw, mut sh], [mut dx, mut dy, mut dw, mut dh]) = (s, d);
        // Sides below 0 mean the same rectangles from the other corner.
        for (at, len) in [(&mut sx, &mut sw), (&mut sy, &mut sh), (&mut dx, &mut dw), (&mut dy, &mut dh)] {
            if *len < 0.0 {
                *at += *len;
                *len = -*len;
            }
        }
        if sw == 0.0 || sh == 0.0 {
            return;
        }
        // Only what the picture has, and the part of the target it takes.
        let (kx, ky) = (dw / sw, dh / sh);
        let (x0, y0, x1, y1) = (sx.max(0.0), sy.max(0.0), (sx + sw).min(pw), (sy + sh).min(ph));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let place = [dx + (x0 - sx) * kx, dy + (y0 - sy) * ky, (x1 - x0) * kx, (y1 - y0) * ky];
        let Some(path) = self.own_rect(place) else { return };
        self.tainted |= picture.tainted;
        if self.idle {
            return;
        }
        let mut at = mul(self.state.ctm, Transform::from_row(kx as f32, 0.0, 0.0, ky as f32, (dx - sx * kx) as f32, (dy - sy * ky) as f32));
        let plain = at.sx == 1.0 && at.sy == 1.0 && !at.has_skew() && at.tx.fract() == 0.0 && at.ty.fract() == 0.0;
        let mut quality = if self.state.smoothing && !plain { FilterQuality::Bilinear } else { FilterQuality::Nearest };
        let mut own: Option<Pixmap> = None;
        if !plain && (x0, y0, x1, y1) != (0.0, 0.0, pw, ph) {
            // Pixels beside the part asked for do not bleed into it.
            let (l, t) = (x0.floor(), y0.floor());
            let cut = tiny_skia::IntRect::from_ltrb(l as i32, t as i32, x1.ceil() as i32, y1.ceil() as i32).and_then(|r| picture.pixmap.clone_rect(r));
            if let Some(cut) = cut {
                own = Some(cut);
                at = at.pre_translate(l as f32, t as f32);
            }
        }
        if self.state.smoothing && !plain {
            // Much smaller: every pixel of the picture counts, not only those next to a sample.
            loop {
                let (across, down) = (at.sx.hypot(at.ky) <= 0.5, at.kx.hypot(at.sy) <= 0.5);
                let from = own.as_ref().unwrap_or(&picture.pixmap).as_ref();
                let (across, down) = (across && from.width() > 1, down && from.height() > 1);
                if !across && !down {
                    break;
                }
                let Some(half) = halved(from, across, down) else { break };
                at = at.pre_scale(if across { 2.0 } else { 1.0 }, if down { 2.0 } else { 1.0 });
                own = Some(half);
            }
            if at.sx == 1.0 && at.sy == 1.0 && !at.has_skew() && at.tx.fract() == 0.0 && at.ty.fract() == 0.0 {
                quality = FilterQuality::Nearest;
            }
        }
        let pixels = own.as_ref().unwrap_or(&picture.pixmap).as_ref();
        self.draw(&Shape::Picture { path: &path, pixels, matrix: at, quality });
    }

    fn text(&mut self, tools: &mut Tools<'_>, laid: &Laid, x: f64, y: f64, max: f64, stroke: bool) {
        if self.skips(stroke) || self.state.ctm.invert().is_none() || self.pixels.is_none() {
            return;
        }
        let st = &self.state;
        if !(laid.width > 0.0) || max == 0.0 {
            return;
        }
        let squeeze = if max > 0.0 && f64::from(laid.width) > max { max as f32 / laid.width } else { 1.0 };
        let [em_up, em_down] = laid.em;
        let dy = match st.baseline {
            0 => em_up,
            1 => laid.font[0] * 0.8,
            2 => (em_up - em_down) / 2.0,
            4 => -laid.font[1],
            5 => -em_down,
            _ => 0.0,
        };
        let shown = laid.width * squeeze;
        let dx = match (st.align, st.rtl) {
            (2, _) => -shown / 2.0,
            (4, _) | (1, false) | (0, true) => -shown,
            _ => 0.0,
        };
        let at = st.ctm.pre_translate(x as f32 + dx, y as f32 + dy).pre_scale(squeeze, 1.0);
        let mut b = PathBuilder::new();
        let mut colored = Vec::new();
        laid.outlines(tools, &mut b, &mut |image, left, top, scale| colored.push((image, left, top, scale)));
        if let Some(path) = b.finish().and_then(|p| p.transform(at)) {
            self.draw_path(&path, FillRule::Winding, stroke);
        }
        for (pixels, left, top, scale) in colored {
            let matrix = at.pre_translate(left, top).pre_scale(scale, scale);
            let area = Rect::from_xywh(0.0, 0.0, pixels.width() as f32, pixels.height() as f32).map(PathBuilder::from_rect).and_then(|p| p.transform(matrix));
            if let Some(path) = area {
                self.draw(&Shape::Picture { path: &path, pixels: pixels.as_ref(), matrix, quality: FilterQuality::Bilinear });
            }
        }
    }

    /// Carries out `ops`: operations (see [`op`]) with their numbers, for which [`Letters`] `prepared` the texts. What
    /// is not finite was dropped by the caller.
    pub fn run(&mut self, ops: &[f64], prepared: &Prepared, tools: &mut Tools<'_>) {
        self.run_wiped(ops, prepared, tools, 0);
    }

    /// From here on, where everything is cleared.
    pub fn wipes(&self) -> Wipes {
        let of = |s: &State| (s.ctm, s.clip.is_some());
        let (ctm, clipped) = of(&self.state);
        Wipes { size: (self.width as f32, self.height as f32), ctm, clipped, maps: self.maps.len(), stack: self.stack.iter().map(of).collect() }
    }

    /// Like [`Canvas::run`], when what `ops` draws before the place `wiped` is cleared before anybody sees it: no pixel
    /// is drawn for it.
    pub fn run_wiped(&mut self, ops: &[f64], prepared: &Prepared, tools: &mut Tools<'_>, wiped: usize) {
        self.carry_out(ops, prepared, tools, wiped);
        self.idle = false;
    }

    fn carry_out(&mut self, ops: &[f64], prepared: &Prepared, tools: &mut Tools<'_>, wiped: usize) {
        let mut i = 0;
        let mut texts = prepared.texts.iter();
        while i < ops.len() {
            self.idle = i < wiped;
            let what = ops[i] as u32;
            i += 1;
            let rest = &ops[i..];
            // Too short a list ends the work.
            macro_rules! take {
                ($n:literal) => {{
                    let Some(v) = rest.first_chunk::<$n>() else { return };
                    i += $n;
                    *v
                }};
            }
            match what {
                op::SAVE => self.stack.push(self.state.clone()),
                op::RESTORE => {
                    if let Some(st) = self.stack.pop() {
                        self.state = st;
                    }
                }
                op::TRANSFORM => self.state.ctm = matrix(take!(6)),
                op::ALPHA => self.state.alpha = take!(1)[0] as f32,
                op::COMPOSITE => (self.state.composite, self.state.whole) = composite(take!(1)[0] as u32),
                op::LINE_WIDTH => self.state.line.width = take!(1)[0] as f32,
                op::LINE_CAP => {
                    self.state.line.line_cap = match take!(1)[0] as u32 {
                        1 => LineCap::Round,
                        2 => LineCap::Square,
                        _ => LineCap::Butt,
                    }
                }
                op::LINE_JOIN => {
                    self.state.line.line_join = match take!(1)[0] as u32 {
                        1 => LineJoin::Round,
                        2 => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    }
                }
                op::MITER => self.state.line.miter_limit = take!(1)[0] as f32,
                op::DASH => {
                    let [offset, n] = take!(2);
                    let Some(list) = rest.get(2..2 + n as usize) else { return };
                    i += n as usize;
                    self.state.dash = (list.iter().map(|&v| v as f32).collect(), offset as f32);
                    self.state.line.dash = if n > 0.0 { StrokeDash::new(self.state.dash.0.clone(), offset as f32) } else { None };
                }
                op::SHADOW => {
                    let [c, blur, x, y] = take!(4);
                    let cut = |v: f64| v.clamp(-FAR, FAR) as f32;
                    self.state.shadow = Shadow { color: color(c), blur: blur.min(1000.0) as f32, x: cut(x), y: cut(y) };
                }
                op::SMOOTHING => self.state.smoothing = take!(1)[0] != 0.0,
                op::COLOR => {
                    let [target, c] = take!(2);
                    self.set_style(target, Style::Color(skia_color(color(c))));
                }
                op::GRADIENT => {
                    let [target, kind, a, b, c, d, e, f, n] = take!(9);
                    let Some(list) = rest.get(9..9 + n as usize * 2) else { return };
                    i += n as usize * 2;
                    let mut stops: Vec<(f64, f64)> = list.chunks_exact(2).map(|s| (s[0], s[1])).collect();
                    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let stops = stops.into_iter().map(|(at, c)| GradientStop::new(at as f32, skia_color(color(c)))).collect();
                    self.set_style(target, Style::Gradient(Arc::new(Gradient { kind: kind as u32, at: [a, b, c, d, e, f].map(|v| v as f32), stops })));
                }
                op::PATTERN => {
                    let [target, id, repeat, a, b, c, d, e, f] = take!(9);
                    let style = match (tools.picture)(id as i64) {
                        Some(picture) => Style::Pattern { picture, repeat: repeat as u32, matrix: matrix([a, b, c, d, e, f]) },
                        None => Style::Color(Color::TRANSPARENT),
                    };
                    self.set_style(target, style);
                }
                op::FONT => {
                    // The font itself is in the texts that were prepared.
                    let [_, align, baseline, rtl, ..] = take!(6);
                    (self.state.align, self.state.baseline, self.state.rtl) = (align as u32, baseline as u32, rtl != 0.0);
                }
                op::BEGIN => self.path.clear(),
                op::MOVE => {
                    let [x, y] = take!(2);
                    self.path.push(Seg::Move(self.at(x, y)));
                }
                op::LINE => {
                    let [x, y] = take!(2);
                    self.line_to(x, y);
                }
                op::QUAD => {
                    let [a, b, x, y] = take!(4);
                    self.go_on(a, b);
                    self.path.push(Seg::Quad(self.at(a, b), self.at(x, y)));
                }
                op::CUBIC => {
                    let [a, b, c, d, x, y] = take!(6);
                    self.go_on(a, b);
                    self.path.push(Seg::Cubic(self.at(a, b), self.at(c, d), self.at(x, y)));
                }
                op::CLOSE => {
                    if !matches!(self.path.last(), None | Some(Seg::Close)) {
                        self.path.push(Seg::Close);
                    }
                }
                op::ELLIPSE => {
                    let [x, y, rx, ry, rotation, start, end, back] = take!(8);
                    self.ellipse(x, y, rx, ry, rotation, start, end, back != 0.0);
                }
                op::ARC_TO => {
                    let [x1, y1, x2, y2, r] = take!(5);
                    self.arc_to(x1, y1, x2, y2, r);
                }
                op::RECT => self.rect(take!(4)),
                op::SUB => self.aside.push(std::mem::take(&mut self.path)),
                op::SUB_END => self.path = self.aside.pop().unwrap_or_default(),
                op::MAP => {
                    let m = matrix(take!(6));
                    self.maps.push(self.maps.last().map_or(m, |o| mul(*o, m)));
                }
                op::UNMAP => {
                    self.maps.pop();
                }
                op::FILL => {
                    let rule = if take!(1)[0] != 0.0 { FillRule::EvenOdd } else { FillRule::Winding };
                    if !self.skips(false) && let Some(path) = build(&self.path) {
                        self.draw_path(&path, rule, false);
                    }
                }
                op::STROKE => {
                    if !self.skips(true) && let Some(path) = build(&self.path) {
                        self.draw_path(&path, FillRule::Winding, true);
                    }
                }
                op::CLIP => self.clip(take!(1)[0] != 0.0),
                op::CLEAR_RECT => self.clear_rect(take!(4)),
                op::FILL_RECT | op::STROKE_RECT => {
                    let r = take!(4);
                    if let Some(path) = self.own_rect(r) {
                        self.draw_path(&path, FillRule::Winding, what == op::STROKE_RECT);
                    }
                }
                op::FILL_TEXT | op::STROKE_TEXT => {
                    let [_, x, y, max] = take!(4);
                    if let Some(Some(t)) = texts.next() {
                        self.text(tools, t, x, y, max, what == op::STROKE_TEXT);
                    }
                }
                op::IMAGE => {
                    let [id, sx, sy, sw, sh, dx, dy, dw, dh] = take!(9);
                    if let Some(p) = (tools.picture)(id as i64) {
                        self.image(&p, [sx, sy, sw, sh], [dx, dy, dw, dh]);
                    }
                }
                _ => return,
            }
        }
    }

    fn set_style(&mut self, target: f64, style: Style) {
        if target == 0.0 {
            self.state.fill = style;
        } else {
            self.state.stroke = style;
        }
    }
}

/// A mask that lets everything through.
fn all(w: u32, h: u32) -> Option<Mask> {
    let mut m = Mask::new(w, h)?;
    m.data_mut().fill(255);
    Some(m)
}

fn matrix(m: [f64; 6]) -> Transform {
    let [a, b, c, d, e, f] = m.map(|v| if v.is_finite() { v as f32 } else { 0.0 });
    Transform::from_row(a, b, c, d, e, f)
}

/// The blending of a `globalCompositeOperation`, and whether it changes pixels where nothing is drawn.
fn composite(i: u32) -> (BlendMode, bool) {
    use BlendMode as B;
    match i {
        1 => (B::SourceIn, true),
        2 => (B::SourceOut, true),
        3 => (B::SourceAtop, false),
        4 => (B::DestinationOver, false),
        5 => (B::DestinationIn, true),
        6 => (B::DestinationOut, false),
        7 => (B::DestinationAtop, true),
        8 => (B::Plus, false),
        9 => (B::Source, true),
        10 => (B::Xor, false),
        11 => (B::Multiply, false),
        12 => (B::Screen, false),
        13 => (B::Overlay, false),
        14 => (B::Darken, false),
        15 => (B::Lighten, false),
        16 => (B::ColorDodge, false),
        17 => (B::ColorBurn, false),
        18 => (B::HardLight, false),
        19 => (B::SoftLight, false),
        20 => (B::Difference, false),
        21 => (B::Exclusion, false),
        22 => (B::Hue, false),
        23 => (B::Saturation, false),
        24 => (B::Color, false),
        25 => (B::Luminosity, false),
        _ => (B::SourceOver, false),
    }
}

fn spaced(style: &mut ComputedStyle, letter: f32, word: f32) {
    let i = Arc::make_mut(&mut style.inherited);
    (i.letter_spacing, i.word_spacing) = (nexus_css::F32(letter), nexus_css::F32(word));
}

struct Laid {
    text: String,
    runs: Vec<nexus_text::ShapedRun>,
    glyphs: Vec<nexus_text::Glyph>,
    size: f32,
    width: f32,
    font: [f32; 2],
    em: [f32; 2],
}

fn lay_text(fonts: &mut Fonts, style: &ComputedStyle, text: &str) -> Laid {
    let (group, line) = style_font(fonts, &style.inherited);
    let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
    fonts.shape(text, 0, &shape_style(&style.inherited, group), &mut runs, &mut glyphs);
    let size = style.inherited.font_size.0;
    let width = glyphs.iter().map(|g| g.advance).sum();
    let em = fonts.em_box(fonts.primary(group), size);
    Laid { text: text.to_owned(), runs, glyphs, size, width, font: [line.ascent, line.descent], em: [em.0, em.1] }
}

impl Laid {
    /// Adds the outlines, from the start of the baseline; glyphs that are pictures (emoji) go to `colored` with their
    /// place and size.
    fn outlines(&self, tools: &mut Tools<'_>, b: &mut PathBuilder, colored: &mut dyn FnMut(Pixmap, f32, f32, f32)) {
        let mut pen = 0.0;
        let mut cmds = Vec::new();
        for run in &self.runs {
            for g in &self.glyphs[run.glyphs.start as usize..run.glyphs.end as usize] {
                let (x, y) = (pen + g.x_offset, -g.y_offset);
                pen += g.advance;
                let ch = self.text.get(g.cluster as usize..).and_then(|t| t.chars().next()).unwrap_or(' ');
                if ch as u32 >= 0x2000 {
                    // As large as the cache takes, for a sharp picture.
                    let big = self.size.clamp(1.0, 128.0);
                    if let Some(image) = tools.glyphs.get(tools.fonts, run.face, g.id, big, 0)
                        && image.color
                        && let Some(pm) = tiny_skia::IntSize::from_wh(image.width, image.height).and_then(|s| Pixmap::from_vec(image.data.clone(), s))
                    {
                        let k = self.size / big;
                        colored(pm, x + image.left as f32 * k, y - image.top as f32 * k, k);
                        continue;
                    }
                }
                if !tools.glyphs.outline(tools.fonts, run.face, g.id, self.size, &mut cmds) {
                    continue;
                }
                for c in &cmds {
                    match *c {
                        PathCmd::Move(px, py) => b.move_to(x + px, y + py),
                        PathCmd::Line(px, py) => b.line_to(x + px, y + py),
                        PathCmd::Quad(ax, ay, px, py) => b.quad_to(x + ax, y + ay, x + px, y + py),
                        PathCmd::Cubic(ax, ay, bx, by, px, py) => b.cubic_to(x + ax, y + ay, x + bx, y + by, x + px, y + py),
                        PathCmd::Close => b.close(),
                    }
                }
            }
        }
    }
}

/// What `text` measures in the CSS `font` (as [`canvas_font`] gave it); the ink only if asked for.
pub fn measure_text(fonts: &mut Fonts, glyphs: &mut GlyphCache, font: &str, text: &str, letter: f32, word: f32, ink: bool) -> Measured {
    let Some(mut style) = font_style(font, 16.0) else { return Measured::default() };
    spaced(&mut style, letter, word);
    let laid = lay_text(fonts, &style, text);
    let mut out = Measured { width: laid.width, ink: [0.0; 4], font: laid.font, em: laid.em };
    if ink {
        let mut b = PathBuilder::new();
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        let tools = &mut Tools { fonts, glyphs, picture: &mut |_| None };
        laid.outlines(tools, &mut b, &mut |pm, x, y, k| boxes.push([x, y, x + pm.width() as f32 * k, y + pm.height() as f32 * k]));
        boxes.extend(b.finish().and_then(|p| p.compute_tight_bounds()).map(|r| [r.left(), r.top(), r.right(), r.bottom()]));
        if let Some(all) = boxes.into_iter().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]) {
            out.ink = all;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever prepares a list goes through it as whoever draws it: after each operation a text is found where it is.
    #[test]
    fn every_operation_is_as_long_for_the_letters_as_for_the_canvas() {
        let mut fonts = Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        let texts = vec!["Test".to_owned(), "20px Test".to_owned()];
        let mut seen = 0;
        for what in 0..64u32 {
            for extra in [0.0, 1.0, 3.0] {
                let mut ops = vec![f64::from(what)];
                // Places of the counts of a dash and of a gradient.
                let mut rest = vec![1.0; 40];
                (rest[1], rest[8]) = (extra, extra);
                let Some(n) = op::len(what, &rest) else { continue };
                ops.extend(&rest[..n]);
                ops.extend([op::UNMAP, op::TRANSFORM, 1, 0, 0, 1, 0, 0, op::COMPOSITE, 0, op::ALPHA, 1, op::COLOR, 0].map(f64::from));
                ops.push(f64::from(0xFF00_00FFu32));
                ops.extend([op::FILL_RECT, 2, 2, 4, 4].map(f64::from));
                let mut letters = Letters::default();
                let prepared = letters.prepare(&ops, &texts, &mut fonts);
                let mut canvas = Canvas::new(8, 8, false);
                let mut glyphs = GlyphCache::default();
                canvas.run(&ops, &prepared, &mut Tools { fonts: &fonts, glyphs: &mut glyphs, picture: &mut |_| None });
                // Clipping leaves nothing to see: the path is empty.
                if what != op::CLIP {
                    let at = (4 * 8 + 4) * 4;
                    assert_ne!(canvas.data().unwrap()[at + 3], 0, "operation {what} with {extra}");
                }
                assert_eq!(letters.prepare(&ops[..n], &texts, &mut fonts).texts.len(), 0, "operation {what} cut short");
                seen += 1;
            }
        }
        assert_eq!(seen, 3 * 38);
    }

    /// Whatever is drawn, leaving out what [`Wipes`] says is cleared again changes no pixel of the end.
    #[test]
    fn leaving_out_what_is_cleared_changes_nothing() {
        let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
        let mut fonts = Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        let strange = Picture::new(4, 4, [200, 100, 50, 255].repeat(16), true).unwrap();
        let known = Picture::new(4, 4, [20, 200, 90, 128].repeat(16), false).unwrap();
        let mut wiped = 0;
        for seed in 1..=seeds {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = |n: u32| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % u64::from(n)) as u32
            };
            let mut ops: Vec<f64> = Vec::new();
            for _ in 0..4 + next(40) {
                let mut one = |list: &[f64]| ops.extend(list);
                let (x, y, w, h) = (f64::from(next(30)) - 5.0, f64::from(next(30)) - 5.0, f64::from(next(40)), f64::from(next(40)));
                let o = f64::from;
                match next(24) {
                    0..=2 => one(&[o(op::SAVE)]),
                    3..=5 => one(&[o(op::RESTORE)]),
                    6 => one(&[o(op::TRANSFORM), 1.0 + o(next(3)) / 2.0, 0.0, 0.0, 1.0, x / 4.0, y / 4.0]),
                    7 => one(&[o(op::TRANSFORM), 1.0, o(next(2)) / 5.0, 0.0, 1.0, 0.0, 0.0]),
                    8 => one(&[o(op::BEGIN), o(op::RECT), x, y, w, h, o(op::CLIP), o(next(2))]),
                    9 => one(&[o(op::ALPHA), o(next(3)) / 2.0]),
                    10 => one(&[o(op::COMPOSITE), o(next(9))]),
                    11 => one(&[o(op::COLOR), o(next(2)), o(next(u32::MAX))]),
                    12 => one(&[o(op::PATTERN), o(next(2)), o(1 + next(2)), 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                    13 => one(&[o(op::SHADOW), o(next(u32::MAX)), o(next(4)), 2.0, 1.0]),
                    14 => one(&[o(op::BEGIN), o(op::MOVE), x, y, o(op::LINE), w, h, o(op::STROKE)]),
                    15 => one(&[o(op::LINE), x, y, o(op::LINE), w, y, o(op::FILL), 0.0]),
                    16 => one(&[o(op::STROKE_RECT), x, y, w, h]),
                    17 => one(&[o(op::IMAGE), o(1 + next(2)), 0.0, 0.0, 4.0, 4.0, x, y, w, h]),
                    18 => one(&[o(op::MAP), 1.0, 0.0, 0.0, 1.0, x, y]),
                    19 => one(&[o(op::UNMAP)]),
                    20 => one(&[o(op::CLEAR_RECT), x, y, w, h]),
                    21 | 22 => one(&[o(op::CLEAR_RECT), 0.0, 0.0, 24.0, 24.0]),
                    _ => one(&[o(op::FILL_RECT), x, y, w, h]),
                }
            }
            let prepared = Letters::default().prepare(&ops, &[], &mut fonts);
            let opaque = next(3) == 0;
            let mut end = |cuts: &[usize], leave_out: bool| {
                let mut c = Canvas::new(24, 24, opaque);
                let mut glyphs = GlyphCache::default();
                let mut picture = |id: i64| Some(if id == 1 { known.clone() } else { strange.clone() });
                let mut tools = Tools { fonts: &fonts, glyphs: &mut glyphs, picture: &mut picture };
                let mut from = 0;
                for &to in cuts.iter().chain([&ops.len()]) {
                    let part = &ops[from..to];
                    let place = c.wipes().last_in(part).filter(|_| leave_out);
                    wiped += usize::from(place.is_some_and(|p| p > 0));
                    c.run_wiped(part, &prepared, &mut tools, place.unwrap_or(0));
                    from = to;
                }
                // What stays beyond the pixels shows in what is drawn next.
                let after = [op::FILL_RECT, 3, 3, 9, 9, op::LINE, 20, 20, op::LINE, 2, 20, op::STROKE, op::RESTORE, op::FILL_RECT, 0, 0, 5, 24].map(f64::from);
                let pixels = c.data().unwrap().to_vec();
                c.run(&after, &prepared, &mut tools);
                (pixels, c.tainted, c.data().unwrap().to_vec())
            };
            // A cut only between two operations.
            let mut starts = Vec::new();
            let mut i = 0;
            while i < ops.len() {
                starts.push(i);
                i += 1 + op::len(ops[i] as u32, &ops[i + 1..]).unwrap();
            }
            let cut = starts[starts.len() / 2];
            let want = end(&[], false);
            assert!(end(&[], true) == want, "seed {seed}");
            assert!(end(&[cut], true) == want, "seed {seed} in two");
        }
        assert!(wiped as u64 > seeds / 4, "only {wiped}");
    }
}

//! How Lazuli looks: its colors, light and dark, its shapes of clay as CSS boxes, its icons and its font. Pure, no window.

use std::sync::{Arc, OnceLock};

use nexus_css::{Gradient, Rgba};
use nexus_image::Bitmap;
use nexus_layout::Rect;
use nexus_paint::{Bitmaps, DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::{Family, Fonts, Glyph, GroupId, ShapeStyle, ShapedRun};

/// The one blue, only for what is alive.
pub const BLUE: Rgba = rgb(0x1d10ff);

pub struct Colors {
    /// The ground of the window and of cards.
    pub clay: Rgba,
    pub ink: Rgba,
    pub ink3: Rgba,
    /// The blue as text and as the ring of the focus.
    pub blue_text: Rgba,
    /// Under the mouse.
    pub hover: Rgba,
    pub selection: Rgba,
}

const LIGHT: Colors = Colors {
    clay: rgb(0xeceae8),
    ink: rgb(0x0e0e10),
    ink3: rgb(0x4a4a50),
    blue_text: BLUE,
    hover: rgba(0x0e0e10, 16),
    selection: rgba(0x1d10ff, 56),
};

const DARK: Colors = Colors {
    clay: rgb(0x232326),
    ink: rgb(0xf2f1f0),
    ink3: rgb(0xa9a7ad),
    blue_text: rgb(0x9a95ff),
    hover: rgba(0xffffff, 18),
    selection: rgba(0x1d10ff, 166),
};

pub const fn colors(dark: bool) -> &'static Colors {
    if dark { &DARK } else { &LIGHT }
}

pub const fn rgb(hex: u32) -> Rgba {
    rgba(hex, 255)
}

pub const fn rgba(hex: u32, a: u8) -> Rgba {
    Rgba { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a }
}

/// `c` with `share` of its opacity.
pub fn faded(c: Rgba, share: f32) -> Rgba {
    Rgba { a: (f32::from(c.a) * share).round() as u8, ..c }
}

/// The shapes the window is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A raised card: menus.
    Card,
    /// The active tab.
    Tab,
    /// A round button.
    Orb,
    /// The hollow of the address field.
    Well,
}

/// A `box-shadow`: inset or not, dx, dy, blur, spread, color.
type Shadow = (bool, [f32; 4], Rgba);

const WHITE: u32 = 0xffffff;

/// Fill and shadows of `shape`, the first shadow on top as in CSS.
fn clay(shape: Shape, dark: bool) -> (Rgba, &'static [Shadow]) {
    match (shape, dark) {
        (Shape::Card, false) => (LIGHT.clay, const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 230)),
            (true, [0.0, -12.0, 24.0, -14.0], rgba(0x282846, 36)),
            (false, [0.0, 1.0, 2.0, 0.0], rgba(0x1e1e3c, 15)),
            (false, [0.0, 16.0, 30.0, -16.0], rgba(0x1e1e46, 71)),
            (false, [0.0, 44.0, 70.0, -44.0], rgba(0x1d10ff, 51)),
        ] }),
        (Shape::Card, true) => (DARK.clay, const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 18)),
            (true, [0.0, -12.0, 24.0, -14.0], rgba(0, 128)),
            (false, [0.0, 1.0, 2.0, 0.0], rgba(0, 102)),
            (false, [0.0, 18.0, 34.0, -16.0], rgba(0, 191)),
        ] }),
        (Shape::Tab, false) => (rgb(0xf7f6f5), const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 255)),
            (false, [0.0, 1.0, 2.0, 0.0], rgba(0x1e1e3c, 20)),
            (false, [0.0, 6.0, 12.0, -6.0], rgba(0x1e1e46, 89)),
        ] }),
        (Shape::Tab, true) => (rgb(0x34343a), const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 23)),
            (false, [0.0, 1.0, 2.0, 0.0], rgba(0, 77)),
            (false, [0.0, 6.0, 12.0, -6.0], rgba(0, 179)),
        ] }),
        (Shape::Orb, false) => (LIGHT.clay, const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 255)),
            (false, [0.0, 1.0, 2.0, 0.0], rgba(0x1e1e3c, 20)),
            (false, [0.0, 10.0, 20.0, -10.0], rgba(0x1e1e46, 97)),
        ] }),
        (Shape::Orb, true) => (rgb(0x2e2e32), const { &[
            (true, [0.0, 1.0, 0.0, 0.0], rgba(WHITE, 20)),
            (false, [0.0, 10.0, 20.0, -10.0], rgba(0, 179)),
        ] }),
        (Shape::Well, false) => (rgb(0xdcd9d6), const { &[
            (true, [0.0, 2.0, 5.0, 0.0], rgba(0x1e1e3c, 41)),
            (true, [0.0, -1.0, 0.0, 0.0], rgba(WHITE, 204)),
        ] }),
        (Shape::Well, true) => (rgb(0x141416), const { &[
            (true, [0.0, 2.0, 5.0, 0.0], rgba(0, 153)),
            (true, [0.0, -1.0, 0.0, 0.0], rgba(WHITE, 13)),
        ] }),
    }
}

pub fn round(r: f32) -> Radii {
    Radii([[r; 2]; 4])
}

/// Paints `shape` as `rect` with corners of radius `r`.
pub fn shape(list: &mut DisplayList, shape: Shape, rect: Rect, r: f32, dark: bool) {
    let (color, shadows) = clay(shape, dark);
    let radii = round(r);
    for &(_, [dx, dy, blur, spread], color) in shadows.iter().rev().filter(|s| !s.0) {
        list.push(Item::Shadow { rect, radii, dx, dy, blur, spread, color });
    }
    list.push(Item::Rect { rect, color, radii });
    for &(_, [dx, dy, blur, spread], color) in shadows.iter().rev().filter(|s| s.0) {
        list.push(Item::InsetShadow { rect, radii, dx, dy, blur, spread, color });
    }
}

pub fn fill(list: &mut DisplayList, rect: Rect, r: f32, color: Rgba) {
    list.push(Item::Rect { rect, color, radii: round(r) });
}

/// The box of `width` × `height` around (x, y).
pub fn around(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect { x: x - width / 2.0, y: y - height / 2.0, width, height }
}

/// `rect` grown to `k` times its size around its middle.
pub fn grown(rect: Rect, k: f32) -> Rect {
    around(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0, rect.width * k, rect.height * k)
}

pub fn holds(rect: &Rect, x: f32, y: f32) -> bool {
    (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y)
}

/// The little sign before the title of a tab in the background: 0 a glass bubble, 1 a pebble, 2 a dot.
pub fn sign(list: &mut DisplayList, x: f32, y: f32, kind: u64, dark: bool) {
    static GRADIENTS: OnceLock<[Arc<Gradient>; 4]> = OnceLock::new();
    let [glint, back, glass, stone] = GRADIENTS.get_or_init(|| {
        let ctx = nexus_css::Context { font_size: 16.0, root_font_size: 16.0, viewport_w: 0.0, viewport_h: 0.0, ch: 0.5, ex: 0.5 };
        [
            "radial-gradient(circle at 32% 27%, rgba(255,255,255,.95) 5%, rgba(255,255,255,0) 13%)",
            "radial-gradient(circle at 68% 76%, rgba(255,255,255,.55) 7%, rgba(255,255,255,0) 18%)",
            "radial-gradient(circle, rgba(255,255,255,.04) 52%, rgba(255,255,255,.42) 72%, rgba(110,110,140,.35))",
            "radial-gradient(120% 95% at 30% 18%, #fbfaf9, #e6e3e0 34%, #bdb9b6 70%, #8f8b88)",
        ]
        .map(|g| Arc::new(nexus_css::parse_gradient_text(g, &ctx, BLUE).expect("constant gradient")))
    });
    let paint = |list: &mut DisplayList, g: &Arc<Gradient>, rect: Rect, radii| {
        list.push(Item::Gradient { gradient: g.clone(), tile: rect, repeat: [false; 2], clip: rect, radii, alpha: 1.0 });
    };
    match kind {
        0 => {
            let rect = around(x + 1.0, y, 12.0, 12.0);
            if !dark {
                fill(list, around(x + 1.0, y, 11.0, 11.0), 5.5, rgb(0xd0cfd4));
            }
            for g in [glass, back, glint] {
                paint(list, g, rect, round(6.0));
            }
            list.push(Item::InsetShadow { rect, radii: round(6.0), dx: 0.0, dy: 0.0, blur: 0.0, spread: 0.86, color: rgba(WHITE, 153) });
        }
        1 => {
            let rect = around(x + 1.0, y, 12.0, 11.0);
            let (h, v) = ([0.58, 0.42, 0.47, 0.53], [0.55, 0.48, 0.52, 0.45]);
            let radii = Radii(std::array::from_fn(|i| [h[i] * rect.width, v[i] * rect.height]));
            paint(list, stone, rect, radii);
        }
        _ => fill(list, around(x, y, 10.0, 10.0), 5.0, colors(dark).ink),
    }
}

/// The icons as SVG paths in a square of 24, with the size they are shown at.
const ICONS: &[(&str, f32, &str)] = &[
    ("back", 16.0, "M19 12H5M11 6l-6 6 6 6"),
    ("forward", 16.0, "M5 12h14M13 6l6 6-6 6"),
    ("reload", 16.0, "M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"),
    ("stop", 16.0, "M7 7l10 10M17 7L7 17"),
    ("plus", 16.0, "M12 5v14M5 12h14"),
    ("close", 14.0, "M7 7l10 10M17 7L7 17"),
    ("sun", 16.0, "M16 12A4 4 0 0 1 8 12A4 4 0 0 1 16 12M12 2.5v2M12 19.5v2M4.6 4.6l1.4 1.4M18 18l1.4 1.4M2.5 12h2M19.5 12h2M4.6 19.4L6 18M18 6l1.4-1.4"),
    ("moon", 16.0, "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"),
    ("star", 16.0, "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.2-4.1 5.8-.8z"),
    ("starred", 16.0, "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.2-4.1 5.8-.8z"),
    ("folder", 16.0, "M3.5 7a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"),
    ("globe", 16.0, "M20.5 12A8.5 8.5 0 0 1 3.5 12A8.5 8.5 0 0 1 20.5 12M3.5 12h17M12 3.5c5 5 5 12 0 17M12 3.5c-5 5-5 12 0 17"),
    ("chevrons", 16.0, "M6 6l6 6-6 6M13 6l6 6-6 6"),
    ("right", 14.0, "M9 6l6 6-6 6"),
    ("more", 16.0, "M6 12h.01M12 12h.01M18 12h.01"),
    // Their lines lie in the middle of a pixel, not between two, which would blur them.
    ("minimize", 16.0, "M5.25 12.75h13.5"),
    ("maximize", 16.0, "M7.25 5.25h9.5a2 2 0 0 1 2 2v9.5a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-9.5a2 2 0 0 1 2-2z"),
    ("restore", 16.0, "M7.25 8.25h6.5a2 2 0 0 1 2 2v6.5a2 2 0 0 1-2 2h-6.5a2 2 0 0 1-2-2v-6.5a2 2 0 0 1 2-2zM8.75 5.25h6.5a3.5 3.5 0 0 1 3.5 3.5v6.5"),
    ("quit", 16.0, "M5.25 5.25l13.5 13.5M18.75 5.25L5.25 18.75"),
];

/// The icons as pictures for one scale of the window.
#[derive(Default)]
pub struct Icons {
    scale: f32,
    pictures: Vec<Option<Bitmap>>,
}

impl Icons {
    /// Draws them for a window of this scale, unless they are.
    pub fn fit(&mut self, scale: f32) {
        if self.scale == scale {
            return;
        }
        self.scale = scale;
        let draw = |&(name, size, path): &(&str, f32, &str)| {
            let side = (size * scale).round().max(1.0) as u32;
            let stroke = match name {
                "more" => 3.0,
                // As thin as those of the system.
                "minimize" | "maximize" | "restore" | "quit" => 1.5,
                "star" | "starred" | "folder" | "globe" => 1.7,
                _ => 2.1,
            };
            let filling = if name == "starred" { "#000" } else { "none" };
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 24 24"><path d="{path}" fill="{filling}" stroke="#000" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
            );
            nexus_image::decode(svg.as_bytes(), side, side)
        };
        self.pictures = ICONS.iter().map(draw).collect();
    }
}

impl Bitmaps for Icons {
    fn bitmap(&self, key: &str) -> Option<&Bitmap> {
        let i = ICONS.iter().position(|(name, ..)| *name == key)?;
        self.pictures.get(i)?.as_ref()
    }
}

/// Paints the icon `name` in `color` with its middle at (x, y), `k` times its size.
pub fn icon(list: &mut DisplayList, name: &str, x: f32, y: f32, k: f32, color: Rgba) {
    let Some(&(_, size, _)) = ICONS.iter().find(|i| i.0 == name) else { return };
    let tile = around(x, y, size * k, size * k);
    list.push(Item::Image { key: name.into(), tile, repeat: [false; 2], clip: tile, radii: Radii::default(), alpha: 1.0, mask: Some(color) });
}

/// Gives `fonts` the font of the window and of the start page, Archivo (SIL Open Font License, see assets/fonts/OFL.txt).
/// It has names of its own, so that no page gets it by asking for Archivo.
pub fn add_fonts(fonts: &mut Fonts) {
    fonts.add_built_in("Lazuli", 400, include_bytes!("../assets/fonts/Archivo-Regular.ttf"));
    fonts.add_built_in("Lazuli", 500, include_bytes!("../assets/fonts/Archivo-Medium.ttf"));
    fonts.add_built_in("Lazuli", 700, include_bytes!("../assets/fonts/Archivo-Bold.ttf"));
    fonts.add_built_in("Lazuli Label", 600, include_bytes!("../assets/fonts/Archivo-Label.ttf"));
}

pub fn group(fonts: &mut Fonts, weight: u16) -> GroupId {
    fonts.group(&[Family::Name("Lazuli"), Family::SansSerif], weight, false)
}

/// Text shaped on one line: glyphs in order with the pen position of each.
pub struct Line {
    pub runs: Vec<ShapedRun>,
    pub glyphs: Vec<Glyph>,
    /// `pens[i]`: x of the left edge of `glyphs[i]`.
    pub pens: Vec<f32>,
    pub width: f32,
    size: f32,
    /// Length of the text in bytes.
    len: usize,
}

impl Line {
    pub fn shape(fonts: &mut Fonts, group: GroupId, size: f32, text: &str) -> Line {
        let style = ShapeStyle { group, size, letter_spacing: 0.0, word_spacing: 0.0, features: [0; 16], n_features: 0 };
        let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
        fonts.shape(text, 0, &style, &mut runs, &mut glyphs);
        let mut pen = 0.0f32;
        let pens = glyphs
            .iter()
            .map(|g| {
                let at = pen;
                pen += g.advance;
                at
            })
            .collect();
        Line { runs, glyphs, pens, width: pen, size, len: text.len() }
    }

    /// Puts the glyphs that fit into `room` px on `list`, the first at `x`; returns where the last of them ends.
    pub fn push(&self, list: &mut DisplayList, x: f32, baseline: f32, room: f32, color: Rgba) -> f32 {
        let mut end = 0.0f32;
        for run in &self.runs {
            let (first, last) = (run.glyphs.start as usize, run.glyphs.end as usize);
            let Some(start_pen) = self.pens.get(first) else { continue };
            let placed: Vec<PlacedGlyph> = (first..last)
                .filter(|&i| self.glyphs[i].id != 0 && self.pens[i] + self.glyphs[i].advance <= room)
                .map(|i| {
                    end = end.max(self.pens[i] + self.glyphs[i].advance);
                    PlacedGlyph { id: self.glyphs[i].id, x: self.pens[i] - start_pen, y: -self.glyphs[i].y_offset }
                })
                .collect();
            list.push_text(x + start_pen, baseline, run.face, self.size, color, &placed);
        }
        x + end
    }

    /// x of the boundary before byte `offset`; inside a cluster, the start of that cluster.
    pub fn x_of(&self, offset: usize) -> f32 {
        if offset >= self.len {
            return self.width;
        }
        let mut best: Option<(u32, f32)> = None;
        for (g, &x) in self.glyphs.iter().zip(&self.pens) {
            if g.cluster as usize <= offset && best.is_none_or(|(c, _)| g.cluster > c) {
                best = Some((g.cluster, x));
            }
        }
        best.map_or(0.0, |(_, x)| x)
    }
}

/// The baseline of a line of `size` px whose middle is at `y`.
pub fn baseline(fonts: &mut Fonts, group: GroupId, size: f32, y: f32) -> f32 {
    let face = fonts.primary(group);
    let m = fonts.metrics(face, size);
    (y - (m.ascent + m.descent) / 2.0).round() + m.ascent.round()
}

/// Paints `text` from `x`, its middle at `y`; what does not fit into `room` ends in "…". Returns where it ends.
#[allow(clippy::too_many_arguments)]
pub fn text(list: &mut DisplayList, fonts: &mut Fonts, weight: u16, size: f32, text: &str, x: f32, y: f32, room: f32, color: Rgba) -> f32 {
    let group = group(fonts, weight);
    text_in(list, fonts, group, size, text, x, y, room, color)
}

/// Like [`text`] in the font `group`.
#[allow(clippy::too_many_arguments)]
pub fn text_in(list: &mut DisplayList, fonts: &mut Fonts, group: GroupId, size: f32, text: &str, x: f32, y: f32, room: f32, color: Rgba) -> f32 {
    let base = baseline(fonts, group, size, y);
    let line = Line::shape(fonts, group, size, text);
    if line.width <= room {
        return line.push(list, x, base, room, color);
    }
    let dots = Line::shape(fonts, group, size, "…");
    if dots.width > room {
        return x;
    }
    let end = line.push(list, x, base, room - dots.width, color);
    dots.push(list, end, base, dots.width, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_in_the_scale_of_the_window() {
        let mut icons = Icons::default();
        icons.fit(1.5);
        for (name, size, _) in ICONS {
            let b = icons.bitmap(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(b.width(), (size * 1.5).round() as u32, "{name}");
            assert!(b.data().chunks_exact(4).any(|p| p[3] > 200), "{name} is empty");
        }
        for name in ["star", "starred", "folder", "globe", "chevrons", "right"] {
            assert!(icons.bitmap(name).is_some(), "{name}");
        }
        // The star of a page that is remembered is filled.
        let ink = |name: &str| icons.bitmap(name).unwrap().data().chunks_exact(4).filter(|p| p[3] > 200).count();
        assert!(ink("starred") > ink("star"));
        assert!(icons.bitmap("nothing").is_none());
    }

    #[test]
    fn the_font_of_the_window_is_built_in() {
        let mut fonts = Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        add_fonts(&mut fonts);
        for (weight, name) in [(400, "Lazuli 400"), (500, "Lazuli 500"), (700, "Lazuli 700"), (900, "Lazuli 700")] {
            let g = group(&mut fonts, weight);
            let face = fonts.primary(g);
            assert_eq!(fonts.face_name(face), name);
        }
        let page = fonts.group(&[Family::Name("Archivo"), Family::SansSerif], 400, false);
        let face = fonts.primary(page);
        assert_eq!(fonts.face_name(face), "Test-Regular", "a page does not get it by its real name");
    }

    #[test]
    fn a_text_that_is_too_long_ends_in_dots() {
        let mut fonts = Fonts::from_static(&[nexus_text::testfont::test()], "Test");
        add_fonts(&mut fonts);
        let mut list = DisplayList::new();
        let whole = text(&mut list, &mut fonts, 500, 13.0, "Ein ruhiger Morgen", 10.0, 20.0, 500.0, BLUE);
        let n = list.glyphs.len();
        assert_eq!(n, 18);
        let mut list = DisplayList::new();
        let cut = text(&mut list, &mut fonts, 500, 13.0, "Ein ruhiger Morgen", 10.0, 20.0, 60.0, BLUE);
        assert!(cut <= 70.0 && cut > 50.0 && cut < whole, "{cut}");
        assert!(list.glyphs.len() < n);
        assert_eq!(text(&mut DisplayList::new(), &mut fonts, 500, 13.0, "Ein", 10.0, 20.0, 1.0, BLUE), 10.0);
    }
}

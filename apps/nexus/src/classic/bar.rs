//! The address bar of the classic design: its display list in CSS px (rastered into a frame of its own), the regions a click can hit and the
//! caret position for a click in the field. Pure, no window.

use nexus_css::{BorderStyle, Rgba};
use nexus_layout::Rect;
use nexus_paint::{DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::{Family, Fonts, Glyph, GroupId, ShapeStyle, ShapedRun};

use crate::bar::BarPart;
use crate::field::TextField;
use crate::look;

/// Height of the bar in CSS px: the row with the buttons and the field, then the strip with the tabs.
pub const BAR_HEIGHT: f32 = ROW_HEIGHT + STRIP_HEIGHT;
/// Height of the row with the buttons and the field.
const ROW_HEIGHT: f32 = 40.0;
/// Height of the tab strip below it.
const STRIP_HEIGHT: f32 = 30.0;
const TAB_MAX: f32 = 200.0;
const TAB_MIN: f32 = 60.0;
/// Width of the "new tab" button after the last tab, and of the close box at the right end of a tab.
const NEW_W: f32 = 30.0;
const CLOSE_W: f32 = 22.0;

/// Top and bottom of the buttons and the field.
const TOP: f32 = 6.0;
const BOTTOM: f32 = 34.0;
const BACK: (f32, f32) = (8.0, 36.0);
const FORWARD: (f32, f32) = (40.0, 68.0);
const RELOAD: (f32, f32) = (72.0, 100.0);
/// The three dots, and where the menu they open begins.
const MENU: (f32, f32) = (104.0, 132.0);
pub(crate) const MENU_LEFT: f32 = MENU.0;
pub(crate) const MENU_TOP: f32 = ROW_HEIGHT - 2.0;
const FIELD_LEFT: f32 = 144.0;
/// Distance of the field from the right edge.
const MARGIN: f32 = 8.0;
/// Distance of the text from the field's edges.
const PAD: f32 = 10.0;
const STAR: f32 = 30.0;
pub(crate) const FONT_SIZE: f32 = 14.0;

/// The colors of the bar.
pub(crate) struct Palette {
    pub background: Rgba,
    pub line: Rgba,
    /// The field and the active tab.
    pub paper: Rgba,
    pub accent: Rgba,
    pub text: Rgba,
    pub arrow: Rgba,
    pub arrow_off: Rgba,
    pub tab_idle: Rgba,
    pub selection: Rgba,
}

const LIGHT: Palette = Palette {
    background: rgb(0xf1, 0xf3, 0xf4),
    line: rgb(0xda, 0xdc, 0xe0),
    paper: rgb(0xff, 0xff, 0xff),
    accent: rgb(0x1a, 0x73, 0xe8),
    text: rgb(0x20, 0x21, 0x24),
    arrow: rgb(0x5f, 0x63, 0x68),
    arrow_off: rgb(0xbd, 0xc1, 0xc6),
    tab_idle: rgb(0xe3, 0xe5, 0xe8),
    selection: rgb(0xc2, 0xdb, 0xff),
};

const DARK: Palette = Palette {
    background: rgb(0x2b, 0x2b, 0x2e),
    line: rgb(0x3f, 0x3f, 0x44),
    paper: rgb(0x17, 0x17, 0x19),
    accent: rgb(0x8a, 0xb4, 0xf8),
    text: rgb(0xe8, 0xea, 0xed),
    arrow: rgb(0xc4, 0xc7, 0xcc),
    arrow_off: rgb(0x5f, 0x63, 0x68),
    tab_idle: rgb(0x23, 0x23, 0x26),
    selection: rgb(0x2f, 0x54, 0x8c),
};

pub(crate) const fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r, g, b, a: 255 }
}

/// Width of one of `n` tabs in a bar `width` px wide.
fn tab_width(n: usize, width: f32) -> f32 {
    ((sane(width) - NEW_W) / n.max(1) as f32).clamp(TAB_MIN, TAB_MAX)
}

/// The part of the tab strip at (x, y) (y counted from the top of the bar) for `n` tabs.
pub fn tab_hit(x: f32, y: f32, width: f32, n: usize) -> BarPart {
    if !(ROW_HEIGHT..BAR_HEIGHT).contains(&y) || !x.is_finite() || x < 0.0 {
        return BarPart::None;
    }
    let w = tab_width(n, width);
    let end = w * n as f32;
    if x < end {
        let i = (x / w) as usize;
        let right = (i + 1) as f32 * w;
        if x >= right - CLOSE_W { BarPart::CloseTab(i) } else { BarPart::Tab(i) }
    } else if x < end + NEW_W {
        BarPart::NewTab
    } else {
        BarPart::None
    }
}

/// What a click at (x, y) in the bar hits, tabs included.
pub fn hit(x: f32, y: f32, width: f32, tabs: usize) -> BarPart {
    if y >= ROW_HEIGHT { tab_hit(x, y, width, tabs) } else { bar_hit(x, y, width) }
}

/// The part of the bar at (x, y) in CSS px for a bar `width` px wide. Ranges are half-open.
pub fn bar_hit(x: f32, y: f32, width: f32) -> BarPart {
    if !(TOP..BOTTOM).contains(&y) {
        return BarPart::None;
    }
    if (BACK.0..BACK.1).contains(&x) {
        BarPart::Back
    } else if (FORWARD.0..FORWARD.1).contains(&x) {
        BarPart::Forward
    } else if (RELOAD.0..RELOAD.1).contains(&x) {
        BarPart::Reload
    } else if (MENU.0..MENU.1).contains(&x) {
        BarPart::Menu
    } else if (FIELD_LEFT..width - MARGIN).contains(&x) {
        BarPart::Field
    } else {
        BarPart::None
    }
}

/// The star at the right end of the field.
pub fn star(width: f32) -> Option<Rect> {
    let x = width - MARGIN - STAR;
    (x > FIELD_LEFT + PAD).then_some(Rect { x, y: TOP, width: STAR, height: BOTTOM - TOP })
}

/// What the bar shows.
pub struct BarView<'a> {
    /// The user prefers dark windows.
    pub dark: bool,
    pub field: &'a TextField,
    pub focused: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
    /// Title and whether it is the active tab, for each tab.
    pub tabs: &'a [(String, bool)],
    /// The star in the field, and whether it is filled: the page is remembered.
    pub star: Option<bool>,
}

/// The bar's state that outlives a frame: how far the text is scrolled to keep the caret in view.
#[derive(Default)]
pub struct Bar {
    scroll_x: f32,
}

/// Text shaped on one line: glyphs in order with the pen position of each.
pub(crate) struct Line {
    runs: Vec<ShapedRun>,
    glyphs: Vec<Glyph>,
    /// `pens[i]`: x of the left edge of `glyphs[i]`.
    pens: Vec<f32>,
    width: f32,
    /// Length of the text in bytes.
    len: usize,
}

impl Line {
    pub(crate) fn shape(fonts: &mut Fonts, group: GroupId, text: &str) -> Line {
        let style = ShapeStyle { group, size: FONT_SIZE, letter_spacing: 0.0, word_spacing: 0.0, features: [0; 16], n_features: 0 };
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
        Line { runs, glyphs, pens, width: pen, len: text.len() }
    }

    /// Puts the glyphs that fit into `room` px on `list`, the first at `x`.
    pub(crate) fn push(&self, list: &mut DisplayList, x: f32, baseline: f32, room: f32, color: Rgba) {
        for run in &self.runs {
            let (first, end) = (run.glyphs.start as usize, run.glyphs.end as usize);
            let Some(start_pen) = self.pens.get(first) else { continue };
            let placed: Vec<PlacedGlyph> = (first..end)
                .filter(|&i| self.glyphs[i].id != 0 && self.pens[i] + self.glyphs[i].advance <= room)
                .map(|i| PlacedGlyph { id: self.glyphs[i].id, x: self.pens[i] - start_pen, y: -self.glyphs[i].y_offset })
                .collect();
            list.push_text(x + start_pen, baseline, run.face, FONT_SIZE, color, &placed);
        }
    }

    /// x of the boundary before byte `offset`; inside a cluster, the start of that cluster.
    fn x_of(&self, offset: usize) -> f32 {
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

/// A coordinate that is finite and not negative; anything else gives 0.
fn sane(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

pub(crate) fn fill(list: &mut DisplayList, x: f32, y: f32, width: f32, height: f32, color: Rgba) {
    list.push(Item::Rect { rect: Rect { x, y, width, height }, color, radii: Radii::default() });
}

impl Bar {
    #[cfg(test)]
    pub fn new() -> Bar {
        Bar { scroll_x: 0.0 }
    }

    /// The display list of the bar `width` px wide and [`BAR_HEIGHT`] high. Keeps the caret in view (adjusts the
    /// scroll) and leaves out the glyphs that do not fit the field: the rasterizer does not clip.
    pub fn build(&mut self, view: &BarView, width: f32, fonts: &mut Fonts) -> DisplayList {
        let colors = palette(view.dark);
        let width = sane(width);
        let mut list = DisplayList::new();
        list.canvas = colors.background;
        list.extent = Rect { x: 0.0, y: 0.0, width, height: BAR_HEIGHT };
        let group = fonts.group(&[Family::SansSerif], 400, false);
        let face = fonts.primary(group);
        let m = fonts.metrics(face, FONT_SIZE);
        let line_h = m.ascent + m.descent;
        let line_top = ((TOP + BOTTOM) / 2.0 - line_h / 2.0).round();
        let baseline = line_top + m.ascent.round();

        let buttons = [(BACK, view.can_back, "\u{2190}"), (FORWARD, view.can_forward, "\u{2192}"), (RELOAD, true, "\u{21bb}")];
        for (part, enabled, glyph) in buttons {
            let arrow = Line::shape(fonts, group, glyph);
            // A character no font has would show as .notdef: draw nothing.
            if let (Some(run), Some(g)) = (arrow.runs.first(), arrow.glyphs.first()) {
                if g.id != 0 {
                    let x = (part.0 + part.1 - arrow.width) / 2.0;
                    let placed = [PlacedGlyph { id: g.id, x: 0.0, y: 0.0 }];
                    list.push_text(x, baseline, run.face, FONT_SIZE, if enabled { colors.arrow } else { colors.arrow_off }, &placed);
                }
            }
        }

        let right = width - MARGIN;
        if right > FIELD_LEFT {
            let field = Rect { x: FIELD_LEFT, y: TOP, width: right - FIELD_LEFT, height: BOTTOM - TOP };
            list.push(Item::Rect { rect: field, color: colors.paper, radii: Radii::default() });
            let (border, color) = if view.focused { (2.0, colors.accent) } else { (1.0, colors.line) };
            list.push(Item::Border {
                rect: field,
                widths: [border; 4],
                styles: [BorderStyle::Solid; 4],
                colors: [color; 4],
                radii: Radii::default(),
            });
            let star = view.star.zip(star(width));
            if let Some((kept, at)) = star {
                let (name, color) = if kept { ("starred", colors.accent) } else { ("star", colors.arrow) };
                look::icon(&mut list, name, at.x + at.width / 2.0, at.y + at.height / 2.0, 1.0, color);
            }
            let end = star.map_or(right - PAD, |(_, at)| at.x);
            self.build_text(&mut list, view, fonts, group, (end, line_top, line_h, baseline));
        } else {
            self.scroll_x = 0.0;
        }

        for i in 0..3 {
            let (x, y) = ((MENU.0 + MENU.1) / 2.0 - 1.5, (TOP + BOTTOM) / 2.0 - 6.5 + 5.0 * i as f32);
            list.push(Item::Rect { rect: Rect { x, y, width: 3.0, height: 3.0 }, color: colors.arrow, radii: Radii([[1.5; 2]; 4]) });
        }
        fill(&mut list, 0.0, ROW_HEIGHT - 1.0, width, 1.0, colors.line);
        if view.loading {
            fill(&mut list, 0.0, ROW_HEIGHT - 2.0, width, 2.0, colors.accent);
        }
        self.build_tabs(&mut list, view, fonts, group, width);
        list
    }

    /// The tab strip: one box per tab with its title and a close box, then the "new tab" button.
    fn build_tabs(&self, list: &mut DisplayList, view: &BarView, fonts: &mut Fonts, group: GroupId, width: f32) {
        let colors = palette(view.dark);
        let n = view.tabs.len();
        let w = tab_width(n, width);
        let face = fonts.primary(group);
        let m = fonts.metrics(face, FONT_SIZE);
        let baseline = (ROW_HEIGHT + (STRIP_HEIGHT - (m.ascent + m.descent)) / 2.0).round() + m.ascent.round();
        let glyph_at = |list: &mut DisplayList, fonts: &mut Fonts, text: &str, x: f32, room: f32, color: Rgba| {
            Line::shape(fonts, group, text).push(list, x, baseline, room, color);
        };
        for (i, (title, active)) in view.tabs.iter().enumerate() {
            let x = i as f32 * w;
            fill(list, x, ROW_HEIGHT, w, STRIP_HEIGHT - 1.0, if *active { colors.paper } else { colors.tab_idle });
            fill(list, x + w - 1.0, ROW_HEIGHT, 1.0, STRIP_HEIGHT - 1.0, colors.line);
            glyph_at(list, fonts, title, x + 8.0, w - CLOSE_W - 12.0, colors.text);
            glyph_at(list, fonts, "\u{d7}", x + w - CLOSE_W + 5.0, CLOSE_W, colors.arrow);
        }
        glyph_at(list, fonts, "+", n as f32 * w + 10.0, NEW_W, colors.arrow);
        fill(list, 0.0, BAR_HEIGHT - 1.0, width, 1.0, colors.line);
    }

    /// Selection, text and caret. `(area_right, line_top, line_height, baseline)` place the line.
    fn build_text(&mut self, list: &mut DisplayList, view: &BarView, fonts: &mut Fonts, group: GroupId, at: (f32, f32, f32, f32)) {
        let colors = palette(view.dark);
        let (area_right, line_top, line_h, baseline) = at;
        let area_left = FIELD_LEFT + PAD;
        let area_right = area_right.max(area_left);
        let area_w = area_right - area_left;
        let text = view.field.text();
        let line = Line::shape(fonts, group, text);
        let caret_x = line.x_of(view.field.caret().min(text.len()));

        self.scroll_x = if view.focused && area_w > 1.0 {
            let most = (line.width + 1.0 - area_w).max(0.0);
            let mut s = sane(self.scroll_x).min(most);
            if caret_x - s > area_w - 1.0 {
                s = caret_x - (area_w - 1.0);
            }
            if caret_x < s {
                s = caret_x;
            }
            s.clamp(0.0, most)
        } else {
            0.0
        };
        let origin = area_left - self.scroll_x;

        if view.focused {
            if let Some(sel) = view.field.selection() {
                let x0 = (origin + line.x_of(sel.start)).clamp(area_left, area_right);
                let x1 = (origin + line.x_of(sel.end)).clamp(area_left, area_right);
                fill(list, x0, line_top, x1 - x0, line_h, colors.selection);
            }
        }

        for run in &line.runs {
            let (first, end) = (run.glyphs.start as usize, run.glyphs.end as usize);
            let Some(start_pen) = line.pens.get(first) else { continue };
            let placed: Vec<PlacedGlyph> = (first..end)
                .filter(|&i| {
                    let left = origin + line.pens[i];
                    left >= area_left && left + line.glyphs[i].advance <= area_right
                })
                .map(|i| PlacedGlyph { id: line.glyphs[i].id, x: line.pens[i] - start_pen, y: -line.glyphs[i].y_offset })
                .collect();
            // The item's origin is the run's first glyph, wherever the visible part starts.
            list.push_text(origin + start_pen, baseline, run.face, FONT_SIZE, colors.text, &placed);
        }

        if view.focused && area_w > 1.0 {
            fill(list, origin + caret_x, line_top, 1.0, line_h, colors.text);
        }
    }

    /// The char boundary of the field's text nearest to the click at `x` (CSS px in the bar), with the scroll of the
    /// last [`Bar::build`].
    pub fn caret_at(&self, x: f32, field: &TextField, fonts: &mut Fonts) -> usize {
        let text = field.text();
        let group = fonts.group(&[Family::SansSerif], 400, false);
        let line = Line::shape(fonts, group, text);
        let target = if x.is_finite() { x - (FIELD_LEFT + PAD) + self.scroll_x } else { 0.0 };
        let mut best = (0usize, f32::MAX);
        for offset in text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())) {
            let d = (line.x_of(offset) - target).abs();
            if d < best.1 {
                best = (offset, d);
            }
        }
        best.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::TextField;
    use nexus_text::{testfont, Fonts};

    /// The test font plus a font with only the two arrows (1 em wide): the arrows come from the fallback.
    fn fonts() -> Fonts {
        let arrows: &'static [u8] =
            Box::leak(testfont::build("Arrows", "Arrows-Regular", 400, false, &[(0x2190, 0x2190), (0x2192, 0x2192)], 1.0).into_boxed_slice());
        Fonts::from_static(&[testfont::test(), arrows], "Test")
    }

    fn view(field: &TextField) -> BarView<'_> {
        BarView { dark: false, field, focused: false, can_back: true, can_forward: true, loading: false, tabs: &[], star: None }
    }

    #[test]
    fn the_bar_is_dark_when_the_user_prefers_that() {
        let mut fonts = Fonts::system();
        let field = TextField::new();
        let light = Bar::new().build(&view(&field), 400.0, &mut fonts);
        let dark = Bar::new().build(&BarView { dark: true, ..view(&field) }, 400.0, &mut fonts);
        let bright = |c: Rgba| u32::from(c.r) + u32::from(c.g) + u32::from(c.b);
        assert!(bright(light.canvas) > 600 && bright(dark.canvas) < 200);
        let field = |l: &DisplayList| l.items.iter().find_map(|i| match i {
            Item::Rect { color, .. } => Some(*color),
            _ => None,
        });
        assert!(bright(field(&light).unwrap()) > 600 && bright(field(&dark).unwrap()) < 200);
    }

    #[test]
    fn tab_strip_hits_and_drawing() {
        // Two tabs in 800 px: 200 px each (the maximum); close box = the last 22 px.
        assert_eq!(hit(10.0, 50.0, 800.0, 2), BarPart::Tab(0));
        assert_eq!(hit(177.9, 50.0, 800.0, 2), BarPart::Tab(0));
        assert_eq!(hit(178.0, 50.0, 800.0, 2), BarPart::CloseTab(0));
        assert_eq!(hit(250.0, 69.9, 800.0, 2), BarPart::Tab(1));
        assert_eq!(hit(399.0, 50.0, 800.0, 2), BarPart::CloseTab(1));
        assert_eq!(hit(410.0, 50.0, 800.0, 2), BarPart::NewTab);
        assert_eq!(hit(430.0, 50.0, 800.0, 2), BarPart::None);
        assert_eq!(hit(10.0, 70.0, 800.0, 2), BarPart::None);
        assert_eq!(hit(400.0, 20.0, 800.0, 2), BarPart::Field, "the row above is unchanged");
        // Many tabs shrink down to the minimum and never panic.
        assert_eq!(hit(30.0, 50.0, 400.0, 10), BarPart::Tab(0));
        assert_eq!(hit(f32::NAN, 50.0, 800.0, 2), BarPart::None);
        assert_eq!(hit(5.0, 50.0, 0.0, 0), BarPart::NewTab);
        let mut fonts = fonts();
        let field = TextField::new();
        let tabs = vec![("A".to_owned(), true), ("B".to_owned(), false)];
        let mut v = view(&field);
        v.tabs = &tabs;
        let dump = Bar::new().build(&v, 800.0, &mut fonts).dump(&fonts);
        assert!(dump.contains("rect 0,40 200x29 #ffffffff"), "{dump}");
        assert!(dump.contains("rect 200,40 200x29 #e3e5e8ff"), "{dump}");
        assert!(dump.contains("rect 0,69 800x1 #dadce0ff"), "{dump}");
        assert!(dump.contains("text 8,"), "{dump}");
    }

    #[test]
    fn hit_regions() {
        assert_eq!(bar_hit(20.0, 20.0, 800.0), BarPart::Back);
        assert_eq!(bar_hit(50.0, 20.0, 800.0), BarPart::Forward);
        assert_eq!(bar_hit(400.0, 20.0, 800.0), BarPart::Field);
        assert_eq!(bar_hit(72.0, 20.0, 800.0), BarPart::Reload);
        assert_eq!(bar_hit(99.9, 20.0, 800.0), BarPart::Reload);
        assert_eq!(bar_hit(104.0, 20.0, 800.0), BarPart::Menu);
        assert_eq!(bar_hit(131.9, 20.0, 800.0), BarPart::Menu);
        assert_eq!(bar_hit(144.0, 20.0, 800.0), BarPart::Field);
        for gap in [70.0, 102.0, 140.0] {
            assert_eq!(bar_hit(gap, 20.0, 800.0), BarPart::None);
        }
        assert_eq!(bar_hit(400.0, 3.0, 800.0), BarPart::None);
        // Half-open edges.
        assert_eq!(bar_hit(8.0, 6.0, 800.0), BarPart::Back);
        assert_eq!(bar_hit(36.0, 20.0, 800.0), BarPart::None);
        assert_eq!(bar_hit(792.0, 20.0, 800.0), BarPart::None);
        assert_eq!(bar_hit(791.9, 33.9, 800.0), BarPart::Field);
        assert_eq!(bar_hit(400.0, 34.0, 800.0), BarPart::None);
        // Narrow or odd widths: no field, no panic.
        assert_eq!(bar_hit(150.0, 20.0, 50.0), BarPart::None);
        assert_eq!(bar_hit(20.0, 20.0, 0.0), BarPart::Back);
        assert_eq!(bar_hit(f32::NAN, 20.0, 800.0), BarPart::None);
    }

    #[test]
    fn buttons_grey_out_without_history() {
        let mut fonts = fonts();
        let field = TextField::new();
        let mut v = view(&field);
        v.can_back = false;
        let dump = Bar::new().build(&v, 800.0, &mut fonts).dump(&fonts);
        // Glyph 1 is ← and 2 is → in the arrow font; each is centred in its 28 px button (14 px wide).
        assert!(dump.contains("text 15,24 Arrows-Regular 14 #bdc1c6ff [1@0]"), "{dump}");
        assert!(dump.contains("text 47,24 Arrows-Regular 14 #5f6368ff [2@0]"), "{dump}");
        assert!(dump.starts_with("canvas #f1f3f4ff"), "{dump}");
        assert!(dump.contains("rect 0,39 800x1 #dadce0ff"), "{dump}");
    }

    #[test]
    fn the_menu_button_is_three_dots() {
        let mut fonts = fonts();
        let field = TextField::new();
        let list = Bar::new().build(&view(&field), 800.0, &mut fonts);
        let dots: Vec<_> = list.items.iter().filter_map(|i| match i {
            Item::Rect { rect, radii, .. } if *radii != Radii::default() => Some((rect.x, rect.y)),
            _ => None,
        }).collect();
        assert_eq!(dots, [(116.5, 13.5), (116.5, 18.5), (116.5, 23.5)]);
    }

    #[test]
    fn missing_arrow_glyph_draws_nothing() {
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        let field = TextField::new();
        let dump = Bar::new().build(&view(&field), 800.0, &mut fonts).dump(&fonts);
        // Only the "+" of the tab strip is text.
        assert!(lines(&dump, "text ").iter().all(|l| l.contains(",59 ")), "{dump}");
    }

    #[test]
    fn focus_ring_and_loading_bar() {
        let mut fonts = fonts();
        let field = TextField::new();
        let mut bar = Bar::new();
        let plain = bar.build(&view(&field), 800.0, &mut fonts).dump(&fonts);
        assert!(plain.contains("border 144,6 648x28 1 solid #dadce0ff"), "{plain}");
        assert!(plain.contains("rect 144,6 648x28 #ffffffff"), "{plain}");
        assert!(!plain.contains("0,38 800x2"), "{plain}");
        let mut v = view(&field);
        v.focused = true;
        v.loading = true;
        let dump = bar.build(&v, 800.0, &mut fonts).dump(&fonts);
        assert!(dump.contains("border 144,6 648x28 2 solid #1a73e8ff"), "{dump}");
        assert!(dump.contains("rect 0,38 800x2 #1a73e8ff"), "{dump}");
    }

    /// The lines of the dump that start with `prefix`.
    fn lines<'a>(dump: &'a str, prefix: &str) -> Vec<&'a str> {
        dump.lines().filter(|l| l.starts_with(prefix)).collect()
    }

    #[test]
    fn caret_stays_visible_in_long_text() {
        let mut fonts = fonts();
        let mut field = TextField::new();
        field.set(&"a".repeat(300)); // 14 px per glyph, 4200 px
        let mut bar = Bar::new();
        let mut v = view(&field);
        v.focused = true;
        let list = bar.build(&v, 400.0, &mut fonts);
        let dump = list.dump(&fonts);
        // Text area 154 ..= 382. The last glyph ends inside it.
        let text = lines(&dump, "text ").into_iter().find(|l| l.contains(" Test-Regular ")).expect("text item");
        let x: f32 = text["text ".len()..].split(',').next().unwrap().parse().unwrap();
        let last = list.glyphs.last().unwrap();
        assert!(x + last.x + 14.0 <= 392.0 - 10.0, "{text}");
        assert!(x + list.glyphs.iter().filter(|g| g.id == 66).next().unwrap().x >= 154.0, "{text}");
        // Every glyph lies entirely inside the area.
        for g in list.glyphs.iter().filter(|g| g.id == 66) {
            assert!(x + g.x >= 154.0 && x + g.x + 14.0 <= 382.0, "{text}");
        }
        // The caret: a 1 px wide #202124 rect inside the field.
        let caret = lines(&dump, "rect ").into_iter().find(|l| l.contains(" #202124ff")).expect("caret");
        let (pos, size) = caret["rect ".len()..].split_once(' ').unwrap();
        let cx: f32 = pos.split(',').next().unwrap().parse().unwrap();
        assert!(size.starts_with("1x"), "{caret}");
        assert!(cx >= 144.0 && cx + 1.0 <= 392.0, "{caret}");
        // Without focus: no caret, text from x 154.
        v.focused = false;
        let dump = bar.build(&v, 400.0, &mut fonts).dump(&fonts);
        assert!(dump.contains("text 154,"), "{dump}");
        assert!(!dump.contains("#202124ff\n") && lines(&dump, "rect ").iter().all(|l| !l.contains(" #202124ff")), "{dump}");
    }

    #[test]
    fn selection_is_clamped_to_the_text_area() {
        let mut fonts = fonts();
        let mut field = TextField::new();
        field.set(&"a".repeat(300));
        field.select_all();
        let mut v = view(&field);
        v.focused = true;
        let dump = Bar::new().build(&v, 400.0, &mut fonts).dump(&fonts);
        let sel = lines(&dump, "rect ").into_iter().find(|l| l.contains(" #c2dbffff")).expect("selection");
        let (pos, size) = sel["rect ".len()..].split_once(' ').unwrap();
        let x: f32 = pos.split(',').next().unwrap().parse().unwrap();
        let w: f32 = size.split('x').next().unwrap().parse().unwrap();
        assert!(x >= 154.0 && x + w <= 382.0, "{sel}");
    }

    #[test]
    fn click_places_caret() {
        let mut fonts = fonts();
        let mut field = TextField::new();
        field.set("abcd");
        let bar = Bar::new();
        let w = 14.0; // every character of the test font is 1 em wide
        assert_eq!(bar.caret_at(154.0 + w + 1.0, &field, &mut fonts), 1);
        assert_eq!(bar.caret_at(154.0 + w - 1.0, &field, &mut fonts), 1);
        assert_eq!(bar.caret_at(154.0 + 6.0, &field, &mut fonts), 0);
        assert_eq!(bar.caret_at(0.0, &field, &mut fonts), 0);
        assert_eq!(bar.caret_at(10_000.0, &field, &mut fonts), 4);
        assert_eq!(bar.caret_at(f32::NAN, &field, &mut fonts), 0);
        field.set("ä€x"); // multi-byte characters: only char boundaries come back
        assert_eq!(bar.caret_at(10_000.0, &field, &mut fonts), field.text().len());
        assert!(field.text().is_char_boundary(bar.caret_at(100.0, &field, &mut fonts)));
    }

    #[test]
    fn click_uses_the_scroll_of_the_last_build() {
        let mut fonts = fonts();
        let mut field = TextField::new();
        field.set(&"a".repeat(300));
        let mut bar = Bar::new();
        let mut v = view(&field);
        v.focused = true;
        bar.build(&v, 400.0, &mut fonts);
        // Scrolled so the end is at the right edge: clicking there gives (about) the end.
        assert_eq!(bar.caret_at(381.0, &field, &mut fonts), 300);
    }

    #[test]
    fn tiny_widths_do_not_panic() {
        let mut fonts = fonts();
        let mut field = TextField::new();
        field.set("hello");
        field.select_all();
        let mut v = view(&field);
        v.focused = true;
        v.loading = true;
        for w in [0.0, 1.0, 50.0, 80.0, 144.0, 152.0, 164.0, 172.0, 184.0, f32::NAN, f32::INFINITY, -5.0] {
            let mut bar = Bar::new();
            let dump = bar.build(&v, w, &mut fonts).dump(&fonts);
            assert!(!dump.contains("NaN") && !dump.contains("inf"), "{w}: {dump}");
            let _ = bar.caret_at(100.0, &field, &mut fonts);
        }
    }
}

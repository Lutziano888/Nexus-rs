//! The bar of the window: the tabs in a strip at the top, below it the round buttons and the address field. Its display
//! list in CSS px (rastered into a frame of its own), the parts a click can hit, the springs that make the buttons give
//! way, and the caret position for a click in the field. Pure, no window.

use std::collections::HashMap;

use nexus_css::BorderStyle;
use nexus_layout::Rect;
use nexus_paint::{DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::Fonts;

use crate::field::TextField;
use crate::look::{self, around, colors, faded, fill, grown, holds, icon, round, Line, Shape, BLUE};

/// Height of the bar in CSS px: the strip with the tabs, then the row with the buttons and the field.
pub const BAR_HEIGHT: f32 = STRIP_HEIGHT + 64.0;
const STRIP_HEIGHT: f32 = 44.0;
/// Top, height and distance of the tabs.
const TAB_TOP: f32 = 10.0;
const TAB_HEIGHT: f32 = 34.0;
const TAB_GAP: f32 = 6.0;
const TAB_MAX: f32 = 242.0;
const TAB_MIN: f32 = 40.0;
/// The active tab keeps a title one can read.
const TAB_ACTIVE_MIN: f32 = 150.0;
/// A tab wider than this shows its title.
const TAB_WIDE: f32 = 100.0;

/// The round buttons: their size, their distance, and that from the edges of the window.
const ORB: f32 = 40.0;
const GAP: f32 = 10.0;
const PAD: f32 = 16.0;
const ORB_TOP: f32 = STRIP_HEIGHT + 10.0;
const FIELD_LEFT: f32 = PAD + 3.0 * (ORB + GAP);
/// Distance of the text from the left and the right end of the field.
const TEXT_LEFT: f32 = 18.0;
const TEXT_RIGHT: f32 = 16.0;
const FONT_SIZE: f32 = 14.0;
const TAB_FONT: f32 = 13.0;
const CARET: f32 = 2.0;

const HINT: &str = "Suchen oder Adresse eingeben";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarPart {
    Back,
    Forward,
    /// Loads the page again; while one loads, stops that.
    Reload,
    /// The three dots.
    Menu,
    /// The moon or the sun: dark or light.
    Mode,
    Field,
    /// A tab, its close box, the "new tab" button after the tabs and the round one beside the field.
    Tab(usize),
    CloseTab(usize),
    NewTab,
    Add,
    None,
}

/// A button of the strip, the `k`th from the right edge (from 1).
fn slot(k: f32, width: f32) -> Rect {
    Rect { x: width - 12.0 - 34.0 * k, y: 7.0, width: 32.0, height: 32.0 }
}

fn mode_rect(width: f32) -> Rect {
    slot(1.0, width)
}

/// The three dots, where the menu hangs.
pub fn menu_rect(width: f32) -> Rect {
    slot(2.0, width)
}

/// A round button: the `k`th from the left.
fn orb(k: f32) -> Rect {
    Rect { x: PAD + k * (ORB + GAP), y: ORB_TOP, width: ORB, height: ORB }
}

fn add_rect(width: f32) -> Rect {
    Rect { x: width - PAD - ORB, ..orb(0.0) }
}

/// The address field; `None` where there is no room for it.
fn field_rect(width: f32) -> Option<Rect> {
    let right = add_rect(width).x - GAP;
    (right > FIELD_LEFT + ORB).then_some(Rect { x: FIELD_LEFT, y: ORB_TOP, width: right - FIELD_LEFT, height: ORB })
}

/// Where the tabs are.
struct Tabs {
    /// The tabs are seen from here to there.
    view: (f32, f32),
    rects: Vec<Rect>,
    plus: Rect,
}

/// `n` tabs share the strip of a bar `width` px wide up to the width they would like; where that is too narrow they are
/// moved so that the `active` one is seen.
fn tabs(n: usize, active: usize, width: f32) -> Tabs {
    let from = 12.0;
    let room = (menu_rect(width).x - 12.0 - TAB_HEIGHT - TAB_GAP - from).max(80.0);
    let gaps = n.saturating_sub(1) as f32;
    let slim = ((room - gaps * TAB_GAP) / n.max(1) as f32).clamp(TAB_MIN, TAB_MAX);
    let wide = slim.max(TAB_ACTIVE_MIN.min(room));
    let total = slim * gaps + wide + TAB_GAP * gaps;
    let shift = (active as f32 * (slim + TAB_GAP) + wide / 2.0 - room / 2.0).clamp(0.0, (total - room).max(0.0));
    let mut x = from - shift;
    let rects = (0..n)
        .map(|i| {
            let rect = Rect { x, y: TAB_TOP, width: if i == active { wide } else { slim }, height: TAB_HEIGHT };
            x += rect.width + TAB_GAP;
            rect
        })
        .collect();
    let plus = Rect { x: x.min(from + room + TAB_GAP), y: TAB_TOP, width: TAB_HEIGHT, height: TAB_HEIGHT };
    Tabs { view: (0.0, from + room + 3.0), rects, plus }
}

/// The close box of a tab; a narrow one in the background has none, that of a narrow active one is in its middle.
fn close_rect(tab: &Rect, active: bool) -> Option<Rect> {
    let y = tab.y + tab.height / 2.0;
    match tab.width > TAB_WIDE {
        true => Some(around(tab.x + tab.width - 17.0, y, 24.0, 24.0)),
        false => active.then(|| around(tab.x + tab.width / 2.0, y, 24.0, 24.0)),
    }
}

/// What the point (x, y) of a bar `width` px wide hits, with `n` tabs of which `active` is the active one. The ranges are
/// half-open.
pub fn hit(x: f32, y: f32, width: f32, n: usize, active: usize) -> BarPart {
    let width = sane(width);
    let on = |rect: Rect| holds(&rect, x, y);
    if y >= STRIP_HEIGHT {
        return match () {
            _ if on(orb(0.0)) => BarPart::Back,
            _ if on(orb(1.0)) => BarPart::Forward,
            _ if on(orb(2.0)) => BarPart::Reload,
            _ if field_rect(width).is_some_and(on) => BarPart::Field,
            _ if on(add_rect(width)) => BarPart::Add,
            _ => BarPart::None,
        };
    }
    if on(mode_rect(width)) {
        return BarPart::Mode;
    }
    if on(menu_rect(width)) {
        return BarPart::Menu;
    }
    let tabs = tabs(n, active, width);
    if on(tabs.plus) {
        return BarPart::NewTab;
    }
    if !(tabs.view.0..tabs.view.1).contains(&x) {
        return BarPart::None;
    }
    match tabs.rects.iter().position(|r| holds(r, x, y)) {
        Some(i) if close_rect(&tabs.rects[i], i == active).is_some_and(on) => BarPart::CloseTab(i),
        Some(i) => BarPart::Tab(i),
        None => BarPart::None,
    }
}

/// The place of `part` in the bar, which its tip hangs below.
pub fn place(part: BarPart, width: f32, n: usize, active: usize) -> Option<Rect> {
    let width = sane(width);
    Some(match part {
        BarPart::Back => orb(0.0),
        BarPart::Forward => orb(1.0),
        BarPart::Reload => orb(2.0),
        BarPart::Menu => menu_rect(width),
        BarPart::Mode => mode_rect(width),
        BarPart::Add => add_rect(width),
        BarPart::NewTab => tabs(n, active, width).plus,
        BarPart::Tab(i) => *tabs(n, active, width).rects.get(i)?,
        BarPart::Field => field_rect(width)?,
        BarPart::CloseTab(_) | BarPart::None => return None,
    })
}

/// Height of the line at the lower edge of the bar while a page loads.
pub const LOAD_LINE: f32 = 3.0;

/// How much of the width that line has `time` seconds after the load began. How far a load is nobody knows: it gets slower
/// and never arrives by itself. It is not in the display list, which would be painted again as a whole for it.
pub fn load_share(time: f64) -> f32 {
    0.92 * (1.0 - (-time.max(0.0) / 1.2).exp()) as f32
}

/// What the tip of `part` says: what it is, and fainter a key for it.
pub fn tip(part: BarPart, dark: bool, loading: bool) -> Option<(&'static str, &'static str)> {
    Some(match part {
        BarPart::Back => ("Zurück", "Alt+Links"),
        BarPart::Forward => ("Vorwärts", "Alt+Rechts"),
        BarPart::Reload if loading => ("Stopp", "Laden abbrechen"),
        BarPart::Reload => ("Neu laden", "Strg+R"),
        BarPart::Menu => ("Menü", "Updates"),
        BarPart::Mode => (if dark { "Hell" } else { "Dunkel" }, "Strg+Umschalt+D"),
        BarPart::Add | BarPart::NewTab => ("Neuer Tab", "Strg+T"),
        _ => return None,
    })
}

/// An address as one reads it: `https://www.example.com/` is `example.com`. That a page came unprotected (`http://`)
/// stays to be seen.
pub fn pretty(address: &str) -> &str {
    let Some(rest) = address.strip_prefix("https://") else { return address };
    rest.strip_prefix("www.").unwrap_or(rest).trim_end_matches('/')
}

/// What the strip shows of a tab.
#[derive(Clone, Debug, PartialEq)]
pub struct TabLabel {
    pub title: String,
    pub active: bool,
    /// Chooses the little sign before the title.
    pub sign: u64,
}

/// What the bar shows.
pub struct BarView<'a> {
    /// The window is dark.
    pub dark: bool,
    pub field: &'a TextField,
    pub focused: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
    pub tabs: &'a [TabLabel],
    /// The part under the mouse, and whether the button went down on it and is down still.
    pub hover: BarPart,
    pub down: bool,
    /// Seconds since the load began: the ball of the tab jumps by them.
    pub time: f64,
}

impl BarView<'_> {
    fn active(&self) -> usize {
        self.tabs.iter().position(|t| t.active).unwrap_or(0)
    }

    fn enabled(&self, part: BarPart) -> bool {
        match part {
            BarPart::Back => self.can_back,
            BarPart::Forward => self.can_forward,
            _ => true,
        }
    }

    /// The size the button `part` goes to: larger under the mouse, smaller while it is pressed.
    fn target(&self, part: BarPart) -> f32 {
        let round = matches!(part, BarPart::Back | BarPart::Forward | BarPart::Reload | BarPart::Add);
        let quiet = matches!(part, BarPart::Mode | BarPart::Menu | BarPart::NewTab);
        match () {
            _ if part != self.hover || !self.enabled(part) || !(round || quiet) => 1.0,
            _ if self.down => if round { 0.88 } else { 0.86 },
            _ if round => 1.08,
            _ => 1.0,
        }
    }
}

/// The bar's state that outlives a frame: how far the text is scrolled to keep the caret in view, and the size and speed
/// of the buttons that are moving.
#[derive(Default)]
pub struct Bar {
    scroll_x: f32,
    springs: HashMap<BarPart, (f32, f32)>,
}

/// A coordinate that is finite and not negative; anything else gives 0.
fn sane(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

impl Bar {
    #[cfg(test)]
    pub fn new() -> Bar {
        Bar::default()
    }

    /// Moves the buttons on by `dt` seconds: damped springs that swing a little beyond where they go. True while the bar
    /// moves.
    pub fn step(&mut self, view: &BarView, dt: f32) -> bool {
        if view.target(view.hover) != 1.0 {
            self.springs.entry(view.hover).or_insert((1.0, 0.0));
        }
        let h = dt.clamp(0.0, 0.05) / 8.0;
        let mut moving = false;
        self.springs.retain(|&part, (x, v)| {
            let target = view.target(part);
            for _ in 0..8 {
                *v += ((target - *x) * 420.0 - *v * 22.0) * h;
                *x += *v * h;
            }
            if (target - *x).abs() < 0.001 && v.abs() < 0.01 {
                (*x, *v) = (target, 0.0);
                return target != 1.0;
            }
            moving = true;
            true
        });
        moving || view.loading
    }

    fn size(&self, part: BarPart) -> f32 {
        self.springs.get(&part).map_or(1.0, |s| s.0)
    }

    /// The display list of the bar `width` px wide and [`BAR_HEIGHT`] high. Keeps the caret in view (adjusts the
    /// scroll) and leaves out the glyphs that do not fit the field.
    pub fn build(&mut self, view: &BarView, width: f32, fonts: &mut Fonts) -> DisplayList {
        let c = colors(view.dark);
        let width = sane(width);
        let mut list = DisplayList::new();
        list.canvas = c.clay;
        list.extent = Rect { x: 0.0, y: 0.0, width, height: BAR_HEIGHT };
        fill(&mut list, Rect { x: 0.0, y: 0.0, width, height: STRIP_HEIGHT }, 0.0, c.strip);
        fill(&mut list, Rect { x: 0.0, y: 0.0, width, height: 1.0 }, 0.0, c.edge);
        self.build_tabs(&mut list, view, fonts, width);
        self.quiet(&mut list, view, BarPart::Menu, menu_rect(width), "more");
        self.quiet(&mut list, view, BarPart::Mode, mode_rect(width), if view.dark { "sun" } else { "moon" });

        let reload = if view.loading { "stop" } else { "reload" };
        for (part, name, rect) in [
            (BarPart::Back, "back", orb(0.0)),
            (BarPart::Forward, "forward", orb(1.0)),
            (BarPart::Reload, reload, orb(2.0)),
            (BarPart::Add, "plus", add_rect(width)),
        ] {
            let k = self.size(part);
            let button = grown(rect, k);
            look::shape(&mut list, Shape::Orb, button, button.width / 2.0, view.dark);
            let color = if view.enabled(part) { c.ink } else { faded(c.ink3, 0.45) };
            icon(&mut list, name, rect.x + ORB / 2.0, rect.y + ORB / 2.0, k, color);
        }

        match field_rect(width) {
            Some(well) => {
                look::shape(&mut list, Shape::Well, well, ORB / 2.0, view.dark);
                if view.focused {
                    list.push(Item::Border {
                        rect: around(well.x + well.width / 2.0, well.y + ORB / 2.0, well.width + 4.0, ORB + 4.0),
                        widths: [2.0; 4],
                        styles: [BorderStyle::Solid; 4],
                        colors: [c.blue_text; 4],
                        radii: round(ORB / 2.0 + 2.0),
                    });
                }
                self.build_text(&mut list, view, fonts, well);
            }
            None => self.scroll_x = 0.0,
        }
        list
    }

    /// A button without a face of its own: only under the mouse there is one.
    fn quiet(&self, list: &mut DisplayList, view: &BarView, part: BarPart, rect: Rect, name: &str) {
        let c = colors(view.dark);
        let (over, k) = (view.hover == part, self.size(part));
        if over {
            let face = grown(rect, k);
            fill(list, face, face.width / 2.0, c.hover);
        }
        icon(list, name, rect.x + rect.width / 2.0, rect.y + rect.height / 2.0, k, if over { c.ink } else { c.ink3 });
    }

    /// The tabs: pills with a sign, the title and a close box; the active one is raised and its sign is the blue ball.
    fn build_tabs(&self, list: &mut DisplayList, view: &BarView, fonts: &mut Fonts, width: f32) {
        let c = colors(view.dark);
        let tabs = tabs(view.tabs.len(), view.active(), width);
        let seen = Rect { x: tabs.view.0, y: 0.0, width: tabs.view.1 - tabs.view.0, height: BAR_HEIGHT };
        let clip = list.push_clip(seen, Radii::default());
        for (i, (tab, rect)) in view.tabs.iter().zip(&tabs.rects).enumerate() {
            if rect.x + rect.width < tabs.view.0 || rect.x > tabs.view.1 {
                continue;
            }
            let (wide, over_close) = (rect.width > TAB_WIDE, view.hover == BarPart::CloseTab(i));
            if tab.active {
                look::shape(list, Shape::Tab, *rect, TAB_HEIGHT / 2.0, view.dark);
            } else if over_close || view.hover == BarPart::Tab(i) {
                fill(list, *rect, TAB_HEIGHT / 2.0, c.hover);
            }
            let y = rect.y + TAB_HEIGHT / 2.0;
            let x = if wide { rect.x + 17.0 } else { rect.x + rect.width / 2.0 };
            if tab.active && view.loading {
                ball(list, x, y, view.time);
            } else if !tab.active {
                look::sign(list, x, y, tab.sign % 3, view.dark);
            } else if wide {
                fill(list, around(x, y, 10.0, 10.0), 5.0, BLUE);
            }
            if wide {
                let (weight, color) = if tab.active { (700, c.ink) } else { (500, c.ink3) };
                look::text(list, fonts, weight, TAB_FONT, &tab.title, rect.x + 30.0, y, rect.width - 62.0, color);
            }
            if let Some(close) = close_rect(rect, tab.active).filter(|_| wide || !view.loading) {
                let (x, y) = (close.x + close.width / 2.0, close.y + close.height / 2.0);
                if over_close {
                    fill(list, around(x, y, 22.0, 22.0), 11.0, c.hover);
                }
                let color = if tab.active { c.ink } else { faded(c.ink3, if over_close { 1.0 } else { 0.6 }) };
                icon(list, "close", x, y, 1.0, color);
            }
        }
        list.pop_clip(clip);
        self.quiet(list, view, BarPart::NewTab, tabs.plus, "plus");
    }

    /// Selection, text and caret of the field `well`.
    fn build_text(&mut self, list: &mut DisplayList, view: &BarView, fonts: &mut Fonts, well: Rect) {
        let c = colors(view.dark);
        let area_left = well.x + TEXT_LEFT;
        let area_right = (well.x + well.width - TEXT_RIGHT).max(area_left);
        let area_w = area_right - area_left;
        let middle = well.y + ORB / 2.0;
        let text = view.field.text();
        if !view.focused || text.is_empty() {
            let shown = if text.is_empty() { HINT } else { pretty(text) };
            look::text(list, fonts, 400, FONT_SIZE, shown, area_left, middle, area_w, c.ink3);
        }
        if !view.focused {
            self.scroll_x = 0.0;
            return;
        }
        let group = look::group(fonts, 400);
        let baseline = look::baseline(fonts, group, FONT_SIZE, middle);
        let (line_top, line_h) = (middle - 9.0, 18.0);
        let line = Line::shape(fonts, group, FONT_SIZE, text);
        let caret_x = line.x_of(view.field.caret().min(text.len()));

        self.scroll_x = if area_w > CARET {
            let most = (line.width + CARET - area_w).max(0.0);
            let mut s = sane(self.scroll_x).min(most);
            if caret_x - s > area_w - CARET {
                s = caret_x - (area_w - CARET);
            }
            if caret_x < s {
                s = caret_x;
            }
            s.clamp(0.0, most)
        } else {
            0.0
        };
        let origin = area_left - self.scroll_x;

        if let Some(sel) = view.field.selection() {
            let x0 = (origin + line.x_of(sel.start)).clamp(area_left, area_right);
            let x1 = (origin + line.x_of(sel.end)).clamp(area_left, area_right);
            fill(list, Rect { x: x0, y: line_top, width: x1 - x0, height: line_h }, 0.0, c.selection);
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
            list.push_text(origin + start_pen, baseline, run.face, FONT_SIZE, c.ink, &placed);
        }

        if area_w > CARET {
            fill(list, Rect { x: origin + caret_x, y: line_top, width: CARET, height: line_h }, 0.0, c.blue_text);
        }
    }

    /// The char boundary of the field's text nearest to the click at `x` (CSS px in the bar), with the scroll of the
    /// last [`Bar::build`].
    pub fn caret_at(&self, x: f32, field: &TextField, fonts: &mut Fonts) -> usize {
        let text = field.text();
        let group = look::group(fonts, 400);
        let line = Line::shape(fonts, group, FONT_SIZE, text);
        let target = if x.is_finite() { x - (FIELD_LEFT + TEXT_LEFT) + self.scroll_x } else { 0.0 };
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

/// The ball of the tab that loads: it jumps, and gives way where it lands.
fn ball(list: &mut DisplayList, x: f32, y: f32, time: f64) {
    let at = (time * 1.7).fract() as f32;
    let hop = 4.0 * at * (1.0 - at);
    let squash = (1.0 - hop * 3.0).max(0.0) * 0.22;
    let (w, h) = (10.0 * (1.0 + squash), 10.0 * (1.0 - squash));
    let rect = around(x, y + 6.0 - h / 2.0 - hop * 7.0, w, h);
    list.push(Item::Rect { rect, color: BLUE, radii: Radii([[w / 2.0, h / 2.0]; 4]) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_css::Rgba;
    use nexus_text::testfont;

    /// Without the font of the window: every character of the test font is 1 em wide.
    fn fonts() -> Fonts {
        Fonts::from_static(&[testfont::test()], "Test")
    }

    fn view(field: &TextField) -> BarView<'_> {
        BarView { dark: false, field, focused: false, can_back: true, can_forward: true, loading: false, tabs: &[], hover: BarPart::None, down: false, time: 0.0 }
    }

    fn labels(titles: &[&str], active: usize) -> Vec<TabLabel> {
        titles.iter().enumerate().map(|(i, t)| TabLabel { title: (*t).to_owned(), active: i == active, sign: i as u64 }).collect()
    }

    /// The boxes painted in `color`.
    fn boxes(list: &DisplayList, color: Rgba) -> Vec<Rect> {
        let of = |i: &Item| match i {
            Item::Rect { rect, color: c, .. } if *c == color => Some(*rect),
            _ => None,
        };
        list.items.iter().filter_map(of).collect()
    }

    /// Name, middle and color of the icons.
    fn icons(list: &DisplayList) -> Vec<(String, f32, f32, Rgba)> {
        let of = |i: &Item| match i {
            Item::Image { key, tile, mask, .. } => Some((key.to_string(), tile.x + tile.width / 2.0, tile.y + tile.height / 2.0, (*mask)?)),
            _ => None,
        };
        list.items.iter().filter_map(of).collect()
    }

    #[test]
    fn the_bar_is_light_or_dark() {
        let (mut fonts, field) = (fonts(), TextField::new());
        let light = Bar::new().build(&view(&field), 800.0, &mut fonts);
        let dark = Bar::new().build(&BarView { dark: true, ..view(&field) }, 800.0, &mut fonts);
        assert_eq!((light.canvas, dark.canvas), (look::rgb(0xeceae8), look::rgb(0x232326)));
        assert!(icons(&light).iter().any(|i| i.0 == "moon") && icons(&dark).iter().any(|i| i.0 == "sun"));
    }

    #[test]
    fn hits_in_the_row_of_the_field() {
        let on = |x: f32, y: f32| hit(x, y, 800.0, 1, 0);
        assert_eq!(on(16.0, 54.0), BarPart::Back);
        assert_eq!(on(55.9, 93.9), BarPart::Back);
        assert_eq!(on(56.0, 70.0), BarPart::None);
        assert_eq!(on(80.0, 70.0), BarPart::Forward);
        assert_eq!(on(130.0, 70.0), BarPart::Reload);
        assert_eq!(on(166.0, 70.0), BarPart::Field);
        assert_eq!(on(733.9, 70.0), BarPart::Field);
        assert_eq!(on(734.0, 70.0), BarPart::None);
        assert_eq!(on(744.0, 70.0), BarPart::Add);
        assert_eq!(on(784.0, 70.0), BarPart::None);
        assert_eq!(on(400.0, 50.0), BarPart::None);
        assert_eq!(on(400.0, 94.0), BarPart::None);
        // Narrow or odd widths: no field, no panic.
        assert_eq!(hit(170.0, 70.0, 240.0, 1, 0), BarPart::None);
        assert_eq!(hit(20.0, 70.0, 0.0, 0, 0), BarPart::Back);
        assert_eq!(hit(f32::NAN, 70.0, 800.0, 1, 0), BarPart::None);
    }

    #[test]
    fn hits_in_the_strip() {
        // Two tabs of 242 px, 6 px apart, then the button.
        let on = |x: f32| hit(x, 25.0, 1280.0, 2, 0);
        assert_eq!(on(11.9), BarPart::None);
        assert_eq!(on(12.0), BarPart::Tab(0));
        assert_eq!(on(224.9), BarPart::Tab(0));
        assert_eq!(on(225.0), BarPart::CloseTab(0));
        assert_eq!(on(249.5), BarPart::Tab(0));
        assert_eq!(on(254.0), BarPart::None);
        assert_eq!(on(260.0), BarPart::Tab(1));
        assert_eq!(on(490.0), BarPart::CloseTab(1));
        assert_eq!(on(508.0), BarPart::NewTab);
        assert_eq!(on(542.0), BarPart::None);
        // At the right the dots, then the moon.
        assert_eq!(on(1200.0), BarPart::Menu);
        assert_eq!(on(1240.0), BarPart::Mode);
        assert_eq!(on(1266.0), BarPart::None);
        assert_eq!(hit(20.0, 9.9, 1280.0, 2, 0), BarPart::None);
    }

    #[test]
    fn many_tabs_get_narrow_and_the_active_one_stays_in_view() {
        for active in [0, 20, 39] {
            let t = tabs(40, active, 800.0);
            assert!(t.rects.iter().enumerate().all(|(i, r)| r.width == if i == active { 150.0 } else { 40.0 }));
            let r = t.rects[active];
            assert!(r.x >= t.view.0 && r.x + r.width <= t.view.1, "{active}: {}..{}", r.x, r.x + r.width);
            let middle = r.x + 20.0;
            assert_eq!(hit(middle, 25.0, 800.0, 40, active), BarPart::Tab(active));
            assert_eq!(hit(t.plus.x + 5.0, 25.0, 800.0, 40, active), BarPart::NewTab);
        }
        // What is moved out of view is not hit below the buttons.
        assert_eq!(hit(menu_rect(800.0).x + 1.0, 25.0, 800.0, 40, 0), BarPart::Menu);
        for (n, width) in [(0, 0.0), (1, 0.0), (3, 50.0), (0, 800.0)] {
            hit(20.0, 25.0, width, n, 0);
        }
    }

    #[test]
    fn tabs_show_their_titles_and_signs() {
        let (mut fonts, field) = (fonts(), TextField::new());
        let tabs = labels(&["Eins", "Zwei", "Drei"], 1);
        let list = Bar::new().build(&BarView { tabs: &tabs, ..view(&field) }, 1280.0, &mut fonts);
        // The active one is a raised pill with the blue ball.
        assert_eq!(boxes(&list, look::rgb(0xf7f6f5)), [Rect { x: 260.0, y: 10.0, width: 242.0, height: 34.0 }]);
        assert_eq!(boxes(&list, BLUE), [Rect { x: 272.0, y: 22.0, width: 10.0, height: 10.0 }]);
        assert_eq!(icons(&list).iter().filter(|i| i.0 == "close").count(), 3);
        let dump = list.dump(&fonts);
        for x in ["text 42,", "text 290,", "text 538,"] {
            assert!(dump.contains(x), "{x}: {dump}");
        }
        // A title that does not fit ends inside its tab.
        let long = labels(&[&"a".repeat(100)], 0);
        let list = Bar::new().build(&BarView { tabs: &long, ..view(&field) }, 1280.0, &mut fonts);
        let title = list.items.iter().find_map(|i| if let Item::Text { glyphs, .. } = i { Some(glyphs.start as usize..glyphs.end as usize) } else { None });
        let title = &list.glyphs[title.expect("a title")];
        assert!(title.len() > 5 && title.iter().all(|g| 42.0 + g.x + 13.0 < 12.0 + 242.0 - 30.0));
    }

    #[test]
    fn buttons_grey_out_without_history() {
        let (mut fonts, field) = (fonts(), TextField::new());
        let list = Bar::new().build(&BarView { can_back: false, ..view(&field) }, 800.0, &mut fonts);
        let all = icons(&list);
        let of = |name: &str| all.iter().find(|i| i.0 == name).cloned().unwrap();
        assert_eq!(of("back"), ("back".to_owned(), 36.0, 74.0, faded(colors(false).ink3, 0.45)));
        assert_eq!(of("forward"), ("forward".to_owned(), 86.0, 74.0, colors(false).ink));
    }

    #[test]
    fn a_running_load_can_be_stopped_and_its_ball_jumps() {
        let (mut fonts, field) = (fonts(), TextField::new());
        let tabs = labels(&["Eins"], 0);
        let mut v = BarView { tabs: &tabs, loading: true, ..view(&field) };
        let mut bar = Bar::new();
        let list = bar.build(&v, 800.0, &mut fonts);
        assert!(icons(&list).iter().any(|i| i.0 == "stop") && !icons(&list).iter().any(|i| i.0 == "reload"));
        let low = boxes(&list, BLUE)[0];
        v.time = 0.5 / 1.7;
        let high = boxes(&bar.build(&v, 800.0, &mut fonts), BLUE)[0];
        assert!(load_share(0.0) == 0.0 && load_share(1.0) > 0.4 && load_share(2.0) > load_share(1.0) && load_share(1e9) < 1.0);
        assert!(high.y < low.y - 5.0 && low.width > low.height && high.width == high.height, "{low:?} {high:?}");
        assert!(bar.step(&v, 0.016), "it goes on moving");
        v.loading = false;
        assert!(!bar.step(&v, 0.016));
    }

    #[test]
    fn buttons_give_way_and_come_to_rest() {
        let field = TextField::new();
        let mut bar = Bar::new();
        let settle = |bar: &mut Bar, v: &BarView| (0..200).take_while(|_| bar.step(v, 0.016)).count();
        let over = BarView { hover: BarPart::Reload, ..view(&field) };
        assert!((1..100).contains(&settle(&mut bar, &over)));
        assert_eq!(bar.size(BarPart::Reload), 1.08);
        assert!((1..100).contains(&settle(&mut bar, &BarView { down: true, hover: BarPart::Reload, ..view(&field) })));
        assert_eq!(bar.size(BarPart::Reload), 0.88);
        assert!((1..100).contains(&settle(&mut bar, &view(&field))));
        assert_eq!(bar.size(BarPart::Reload), 1.0);
        assert!(bar.springs.is_empty());
        // One that can do nothing does not move.
        assert!(!bar.step(&BarView { can_back: false, hover: BarPart::Back, ..view(&field) }, 0.016));
    }

    #[test]
    fn addresses_are_shown_short_until_they_are_edited() {
        assert_eq!(pretty("https://www.example.com/"), "example.com");
        assert_eq!(pretty("https://example.com/a/?b"), "example.com/a/?b");
        assert_eq!(pretty("http://example.com/"), "http://example.com/");
        assert_eq!(pretty("file:///C:/a.html"), "file:///C:/a.html");
        let (mut fonts, mut field) = (fonts(), TextField::new());
        let hint = Bar::new().build(&view(&field), 800.0, &mut fonts);
        assert_eq!(hint.glyphs.len(), HINT.chars().count());
        field.set("https://www.a.de/");
        assert_eq!(Bar::new().build(&view(&field), 800.0, &mut fonts).glyphs.len(), 4);
        let list = Bar::new().build(&BarView { focused: true, ..view(&field) }, 800.0, &mut fonts);
        assert_eq!(list.glyphs.len(), 17);
        assert!(list.dump(&fonts).contains("border 164,52 572x44 2 solid #1d10ffff"), "{}", list.dump(&fonts));
    }

    #[test]
    fn caret_stays_visible_in_long_text() {
        let (mut fonts, mut field) = (fonts(), TextField::new());
        field.set(&"a".repeat(300)); // 14 px per glyph, 4200 px
        let mut bar = Bar::new();
        // Field 166 ..= 434, text 184 ..= 418.
        let list = bar.build(&BarView { focused: true, ..view(&field) }, 500.0, &mut fonts);
        let texts: Vec<(f32, Vec<f32>)> = list.items.iter().filter_map(|i| match i {
            Item::Text { x, glyphs, .. } => Some((*x, list.glyphs[glyphs.start as usize..glyphs.end as usize].iter().map(|g| g.x).collect())),
            _ => None,
        }).collect();
        let [(x, glyphs)] = &texts[..] else { panic!("{texts:?}") };
        assert!(glyphs.len() >= 15 && glyphs.iter().all(|g| x + g >= 184.0 && x + g + 14.0 <= 418.0), "{texts:?}");
        let caret = boxes(&list, colors(false).blue_text);
        assert!(caret.len() == 1 && caret[0].width == 2.0 && caret[0].x >= 184.0 && caret[0].x + 2.0 <= 418.0, "{caret:?}");
        // Without focus: no caret, the text from its start.
        let list = bar.build(&view(&field), 500.0, &mut fonts);
        assert!(list.dump(&fonts).contains("text 184,") && boxes(&list, colors(false).blue_text).is_empty());
    }

    #[test]
    fn selection_is_clamped_to_the_text_area() {
        let (mut fonts, mut field) = (fonts(), TextField::new());
        field.set(&"a".repeat(300));
        field.select_all();
        let list = Bar::new().build(&BarView { focused: true, ..view(&field) }, 500.0, &mut fonts);
        assert_eq!(boxes(&list, colors(false).selection), [Rect { x: 184.0, y: 65.0, width: 232.0, height: 18.0 }]);
    }

    #[test]
    fn click_places_caret() {
        let (mut fonts, mut field) = (fonts(), TextField::new());
        field.set("abcd");
        let bar = Bar::new();
        assert_eq!(bar.caret_at(184.0 + 15.0, &field, &mut fonts), 1);
        assert_eq!(bar.caret_at(184.0 + 13.0, &field, &mut fonts), 1);
        assert_eq!(bar.caret_at(184.0 + 6.0, &field, &mut fonts), 0);
        assert_eq!(bar.caret_at(0.0, &field, &mut fonts), 0);
        assert_eq!(bar.caret_at(10_000.0, &field, &mut fonts), 4);
        assert_eq!(bar.caret_at(f32::NAN, &field, &mut fonts), 0);
        field.set("ä€x"); // multi-byte characters: only char boundaries come back
        assert_eq!(bar.caret_at(10_000.0, &field, &mut fonts), field.text().len());
        assert!(field.text().is_char_boundary(bar.caret_at(190.0, &field, &mut fonts)));
    }

    #[test]
    fn click_uses_the_scroll_of_the_last_build() {
        let (mut fonts, mut field) = (fonts(), TextField::new());
        field.set(&"a".repeat(300));
        let mut bar = Bar::new();
        bar.build(&BarView { focused: true, ..view(&field) }, 500.0, &mut fonts);
        // Scrolled so the end is at the right edge: clicking there gives (about) the end.
        assert_eq!(bar.caret_at(417.0, &field, &mut fonts), 300);
    }

    #[test]
    fn odd_widths_do_not_panic() {
        let (mut fonts, mut field) = (fonts(), TextField::new());
        field.set("hello");
        field.select_all();
        let tabs = labels(&["a", "b", "c"], 2);
        for w in [0.0, 1.0, 50.0, 80.0, 166.0, 230.0, 272.0, 273.0, 300.0, f32::NAN, f32::INFINITY, -5.0] {
            for focused in [false, true] {
                let mut bar = Bar::new();
                let dump = bar.build(&BarView { focused, loading: true, tabs: &tabs, ..view(&field) }, w, &mut fonts).dump(&fonts);
                assert!(!dump.contains("NaN") && !dump.contains("inf"), "{w}: {dump}");
                bar.caret_at(100.0, &field, &mut fonts);
            }
        }
    }
}

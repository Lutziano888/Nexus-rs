//! The bookmarks bar below the bar of the window, in both designs, and the menus that open from it: folders, what does not
//! fit, all bookmarks, and what can be done with one. Laid out as in other browsers: the picture of the site and its title,
//! folders among them. Coordinates are CSS px, on the bar from its own upper edge, in menus those of the window. Pure, no
//! window.

use nexus_css::{BorderStyle, Rgba};
use nexus_layout::Rect;
use nexus_paint::{DisplayList, Item};
use nexus_text::{Family, Fonts, GroupId};

use crate::bookmarks::{Bookmark, Entry};
use crate::classic::bar::palette;
use crate::design::Design;
use crate::look::{self, fill, Line, Shape};
use crate::sites::SIDE;

/// Height of the bar.
pub const HEIGHT: f32 = 32.0;

/// Something on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A page or a folder, from the left.
    Entry(usize),
    /// What did not fit.
    More,
    /// At the right end: everything.
    All,
}

/// The bar laid out for one width of the window.
pub struct Shelf {
    entries: Vec<Entry>,
    /// The places of those that fit.
    places: Vec<Rect>,
    more: Option<Rect>,
    all: Rect,
}

/// What a row of a menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// It only says something.
    Nothing,
    Open(String),
    OpenBehind(String),
    /// Opens the menu of this folder beside it.
    Folder(String),
    Pin(String, bool),
    Rename(String),
    Remove(String),
    /// Shows the page with the bookmarks.
    Manage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub does: Does,
}

/// How to paint: which design, dark or light, and the name of the picture of an address if there is one.
#[derive(Clone, Copy)]
pub struct Paint<'a> {
    pub design: Design,
    pub dark: bool,
    pub picture: &'a dyn Fn(&str) -> Option<String>,
}

const FONT_SIZE: f32 = 13.0;
/// Height and top of what can be clicked on the bar.
const ITEM: f32 = 26.0;
const TOP: f32 = 2.0;
/// Room in it before the picture and after the title, and between the two.
const INSIDE: f32 = 8.0;
const GAP: f32 = 6.0;
/// The longest title on the bar; what is longer ends in dots.
const TITLE: f32 = 130.0;
const BETWEEN: f32 = 2.0;
const ARROW: f32 = 28.0;
const ALL: &str = "Alle Lesezeichen";
/// In a window less wide than this the button at the right end has no text.
const NARROW: f32 = 420.0;

/// The colors and shapes the two designs differ in.
struct Style {
    group: GroupId,
    ink: Rgba,
    faint: Rgba,
    hover: Rgba,
    line: Option<Rgba>,
    /// Radius of what is under the mouse.
    round: f32,
}

fn group(design: Design, fonts: &mut Fonts) -> GroupId {
    match design {
        Design::Classic => fonts.group(&[Family::SansSerif], 400, false),
        Design::Lazuli => look::group(fonts, 500),
    }
}

fn style(design: Design, dark: bool, fonts: &mut Fonts) -> Style {
    let group = group(design, fonts);
    match design {
        Design::Classic => {
            let c = palette(dark);
            Style { group, ink: c.text, faint: c.arrow, hover: c.tab_idle, line: Some(c.line), round: 4.0 }
        }
        Design::Lazuli => {
            let c = look::colors(dark);
            Style { group, ink: c.ink, faint: c.ink3, hover: c.hover, line: None, round: ITEM / 2.0 }
        }
    }
}

fn width_of(fonts: &mut Fonts, group: GroupId, text: &str) -> f32 {
    // No title needs all of its letters to be too long.
    let end = text.char_indices().nth(200).map_or(text.len(), |c| c.0);
    Line::shape(fonts, group, FONT_SIZE, &text[..end]).width.ceil()
}

/// The picture of the page at `url` or, in `color`, a globe.
fn picture(list: &mut DisplayList, url: &str, x: f32, y: f32, paint: Paint, color: Rgba) {
    let Some(name) = (paint.picture)(url) else { return look::icon(list, "globe", x, y, 1.0, color) };
    let tile = look::around(x, y, SIDE, SIDE);
    list.push(Item::Image { key: name.into(), tile, repeat: [false; 2], clip: tile, radii: look::round(2.0), alpha: 1.0, mask: None });
}

fn title(entry: &Entry) -> &str {
    match entry {
        Entry::Page(b) => &b.title,
        Entry::Folder { name, .. } => name,
    }
}

impl Shelf {
    /// Lays out `entries` in a window `width` px wide.
    pub fn new(entries: Vec<Entry>, width: f32, design: Design, fonts: &mut Fonts) -> Shelf {
        let group = group(design, fonts);
        let edge = if design == Design::Classic { 6.0 } else { 10.0 };
        let wide = |fonts: &mut Fonts, text: &str| INSIDE + SIDE + GAP + width_of(fonts, group, text).min(TITLE) + INSIDE;
        let all_w = if width < NARROW { ARROW } else { wide(fonts, ALL) };
        let place = |x: f32, width: f32| Rect { x, y: TOP, width, height: ITEM };
        let all = place((width - edge - all_w).max(0.0), all_w);
        let end = all.x - 2.0 * GAP;
        let mut places: Vec<Rect> = Vec::new();
        let mut x = edge;
        for entry in &entries {
            let w = wide(fonts, title(entry));
            if x + w > end {
                break;
            }
            places.push(place(x, w));
            x += w + BETWEEN;
        }
        let mut more = None;
        if places.len() < entries.len() {
            // The arrow needs room too.
            while places.last().is_some_and(|p| p.x + p.width + BETWEEN + ARROW > end) {
                places.pop();
            }
            more = (end - ARROW >= edge).then(|| place(end - ARROW, ARROW));
        }
        Shelf { entries, places, more, all }
    }

    pub fn place(&self, part: Part) -> Option<Rect> {
        match part {
            Part::Entry(i) => self.places.get(i).copied(),
            Part::More => self.more,
            Part::All => Some(self.all),
        }
    }

    /// What the point (x, y) of the bar hits.
    pub fn hit(&self, x: f32, y: f32) -> Option<Part> {
        let on = |r: &Rect| look::holds(r, x, y);
        if let Some(i) = self.places.iter().position(on) {
            return Some(Part::Entry(i));
        }
        if self.more.as_ref().is_some_and(on) {
            return Some(Part::More);
        }
        on(&self.all).then_some(Part::All)
    }

    pub fn entry(&self, i: usize) -> Option<&Entry> {
        self.entries.get(i)
    }

    /// What did not fit.
    pub fn hidden(&self) -> &[Entry] {
        &self.entries[self.places.len()..]
    }

    /// Paints the bar with its upper edge at `top`; `lit` is under the mouse or has its menu open.
    pub fn paint(&self, list: &mut DisplayList, top: f32, lit: Option<Part>, paint: Paint, fonts: &mut Fonts) {
        let s = style(paint.design, paint.dark, fonts);
        let down = |r: Rect| Rect { y: r.y + top, ..r };
        if let Some(r) = lit.and_then(|part| self.place(part)) {
            fill(list, down(r), s.round, s.hover);
        }
        let y = top + TOP + ITEM / 2.0;
        let mut one = |list: &mut DisplayList, r: &Rect, text: &str, url: Option<&str>| {
            let x = r.x + INSIDE + SIDE / 2.0;
            match url {
                Some(url) => picture(list, url, x, y, paint, s.faint),
                None => look::icon(list, "folder", x, y, 1.0, s.faint),
            }
            let x = r.x + INSIDE + SIDE + GAP;
            look::text_in(list, fonts, s.group, FONT_SIZE, text, x, y, r.x + r.width - INSIDE - x, s.ink);
        };
        for (r, entry) in self.places.iter().zip(&self.entries) {
            match entry {
                Entry::Page(b) => one(list, r, &b.title, Some(&b.url)),
                Entry::Folder { name, .. } => one(list, r, name, None),
            }
        }
        if let Some(r) = self.more {
            look::icon(list, "chevrons", r.x + r.width / 2.0, y, 1.0, s.faint);
        }
        if self.all.width > ARROW {
            one(list, &self.all, ALL, None);
        } else {
            look::icon(list, "folder", self.all.x + self.all.width / 2.0, y, 1.0, s.faint);
        }
        if let Some(line) = s.line {
            fill(list, Rect { x: self.all.x - GAP, y: top + 8.0, width: 1.0, height: 14.0 }, 0.0, line);
            fill(list, Rect { x: 0.0, y: top + HEIGHT - 1.0, width: list.extent.width, height: 1.0 }, 0.0, line);
        }
    }
}

/// The rows for what stands in a folder.
pub fn rows(entries: &[Entry]) -> Vec<Row> {
    if entries.is_empty() {
        return vec![Row { text: "(leer)".to_owned(), does: Does::Nothing }];
    }
    let row = |e: &Entry| match e {
        Entry::Page(b) => Row { text: b.title.clone(), does: Does::Open(b.url.clone()) },
        Entry::Folder { name, path } => Row { text: name.clone(), does: Does::Folder(path.clone()) },
    };
    entries.iter().map(row).collect()
}

/// The rows for what can be done with a bookmark.
pub fn actions(b: &Bookmark) -> Vec<Row> {
    let url = || b.url.clone();
    let row = |text: &str, does| Row { text: text.to_owned(), does };
    vec![
        row("In neuem Tab öffnen", Does::OpenBehind(url())),
        row(if b.pinned { "Vorn in der Leiste lösen" } else { "Vorn in der Leiste anpinnen" }, Does::Pin(url(), !b.pinned)),
        row("Umbenennen", Does::Rename(url())),
        row("Entfernen", Does::Remove(url())),
    ]
}

/// Width of a menu, its distance from the edges of the window, and how far the one of a folder reaches over that before it.
const MENU: (f32, f32) = (170.0, 340.0);
const MARGIN: f32 = 8.0;
const OVER: f32 = 4.0;

/// One menu of a [`Popup`].
struct Level {
    rows: Vec<Row>,
    place: Rect,
    /// How far it is scrolled.
    y: f32,
    /// The row under the mouse, or whose folder is open.
    lit: Option<usize>,
}

/// An open menu, with those of the folders opened from it.
pub struct Popup {
    levels: Vec<Level>,
    window: (f32, f32),
    design: Design,
}

/// Height of a row, and room above the first and below the last.
fn sizes(design: Design) -> (f32, f32) {
    if design == Design::Classic { (28.0, 5.0) } else { (32.0, 8.0) }
}

/// Whether the rows have pictures before them.
fn pictures(rows: &[Row]) -> bool {
    rows.iter().any(|r| matches!(r.does, Does::Open(_) | Does::Folder(_)))
}

/// Where the text of the rows begins in a menu.
fn text_left(rows: &[Row]) -> f32 {
    if pictures(rows) { 14.0 + SIDE + GAP + 2.0 } else { 16.0 }
}

impl Level {
    fn row_at(&self, x: f32, y: f32, design: Design) -> Option<usize> {
        let (row, pad) = sizes(design);
        let inner = Rect { y: self.place.y + pad, height: self.place.height - 2.0 * pad, ..self.place };
        look::holds(&inner, x, y).then(|| ((y - inner.y + self.y) / row) as usize).filter(|&i| i < self.rows.len())
    }
}

impl Popup {
    /// Opens a menu with `rows` below `anchor` in a window of this size.
    pub fn new(anchor: Rect, rows: Vec<Row>, window: (f32, f32), design: Design, fonts: &mut Fonts) -> Popup {
        let (width, height) = Popup::size(&rows, design, fonts);
        let x = anchor.x.min(window.0 - width - MARGIN).max(0.0);
        let y = anchor.y + anchor.height + 2.0;
        let place = Rect { x, y, width, height: height.min(window.1 - y - MARGIN).max(2.0 * sizes(design).0) };
        Popup { levels: vec![Level { rows, place, y: 0.0, lit: None }], window, design }
    }

    /// What `rows` would like.
    fn size(rows: &[Row], design: Design, fonts: &mut Fonts) -> (f32, f32) {
        let group = group(design, fonts);
        let text = rows.iter().take(300).map(|r| width_of(fonts, group, &r.text)).fold(0.0, f32::max);
        let (row, pad) = sizes(design);
        ((text_left(rows) + text + 30.0).clamp(MENU.0, MENU.1), row * rows.len() as f32 + 2.0 * pad)
    }

    /// Where the `i`th menu is.
    #[cfg(test)]
    pub fn level(&self, i: usize) -> Option<Rect> {
        self.levels.get(i).map(|l| l.place)
    }

    /// The menu at the point (x, y) of the window; the last one opened is on top.
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.levels.iter().rposition(|l| look::holds(&l.place, x, y))
    }

    pub fn covers(&self, x: f32, y: f32) -> bool {
        self.at(x, y).is_some()
    }

    /// What a click at the point (x, y) of the window asks for.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Does> {
        let level = &self.levels[self.at(x, y)?];
        level.row_at(x, y, self.design).map(|i| &level.rows[i].does).filter(|d| **d != Does::Nothing)
    }

    /// The mouse is at (x, y): marks the row there and opens its folder, whose rows `inside` knows. True if that changed
    /// something. Beside the menus everything stays.
    pub fn hover(&mut self, x: f32, y: f32, inside: &dyn Fn(&str) -> Vec<Row>, fonts: &mut Fonts) -> bool {
        let Some(k) = self.at(x, y) else { return false };
        let does = self.hit(x, y).cloned();
        let level = &mut self.levels[k];
        let row = level.row_at(x, y, self.design).filter(|_| does.is_some());
        if row == level.lit {
            // Back from the menu of a folder to its row.
            return self.levels.get_mut(k + 1).is_some_and(|next| next.lit.take().is_some());
        }
        level.lit = row;
        let (from, scrolled) = (level.place, level.y);
        self.levels.truncate(k + 1);
        if let (Some(i), Some(Does::Folder(path))) = (row, does) {
            let rows = inside(&path);
            let (width, height) = Popup::size(&rows, self.design, fonts);
            let (row, _) = sizes(self.design);
            let right = from.x + from.width - OVER;
            let x = if right + width + MARGIN <= self.window.0 { right } else { (from.x - width + OVER).max(0.0) };
            let height = height.min(self.window.1 - 2.0 * MARGIN).max(row);
            let y = (from.y + i as f32 * row - scrolled).min(self.window.1 - MARGIN - height).max(0.0);
            self.levels.push(Level { rows, place: Rect { x, y, width, height }, y: 0.0, lit: None });
        }
        true
    }

    /// The wheel over the menu at (x, y); true if it moved.
    pub fn scroll(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let Some(k) = self.at(x, y) else { return false };
        let (row, pad) = sizes(self.design);
        let level = &mut self.levels[k];
        let most = (row * level.rows.len() as f32 + 2.0 * pad - level.place.height).max(0.0);
        let to = (level.y + dy).clamp(0.0, most);
        if to == level.y {
            return false;
        }
        (level.y, level.lit) = (to, None);
        self.levels.truncate(k + 1);
        true
    }

    /// The menus and the part of the window they paint in, shadows included.
    pub fn build(&self, paint: Paint, fonts: &mut Fonts) -> (DisplayList, Rect) {
        let s = style(self.design, paint.dark, fonts);
        let (row_h, pad) = sizes(self.design);
        let mut list = DisplayList::new();
        for level in &self.levels {
            let card = level.place;
            match self.design {
                Design::Classic => {
                    list.push(Item::Shadow { rect: card, radii: look::round(0.0), dx: 0.0, dy: 2.0, blur: 10.0, spread: 0.0, color: look::rgba(0, 60) });
                    fill(&mut list, card, 0.0, palette(paint.dark).paper);
                    list.push(Item::Border { rect: card, widths: [1.0; 4], styles: [BorderStyle::Solid; 4], colors: [palette(paint.dark).line; 4], radii: look::round(0.0) });
                }
                Design::Lazuli => look::shape(&mut list, Shape::Card, card, 16.0, paint.dark),
            }
            let clip = list.push_clip(Rect { y: card.y + pad, height: card.height - 2.0 * pad, ..card }, look::round(0.0));
            let first = (level.y / row_h) as usize;
            let seen = (card.height / row_h).ceil() as usize + 1;
            let (left, right) = (card.x + text_left(&level.rows), card.x + card.width);
            for (i, r) in level.rows.iter().enumerate().skip(first).take(seen) {
                let top = card.y + pad + i as f32 * row_h - level.y;
                let y = top + row_h / 2.0;
                if level.lit == Some(i) {
                    let side = if self.design == Design::Classic { 1.0 } else { pad };
                    fill(&mut list, Rect { x: card.x + side, y: top, width: card.width - 2.0 * side, height: row_h }, s.round.min(12.0), s.hover);
                }
                let x = card.x + 14.0 + SIDE / 2.0;
                match &r.does {
                    Does::Open(url) => picture(&mut list, url, x, y, paint, s.faint),
                    Does::Folder(_) => {
                        look::icon(&mut list, "folder", x, y, 1.0, s.faint);
                        look::icon(&mut list, "right", right - 15.0, y, 1.0, s.faint);
                    }
                    _ => {}
                }
                let color = if r.does == Does::Nothing { s.faint } else { s.ink };
                let room = right - if matches!(r.does, Does::Folder(_)) { 26.0 } else { 14.0 } - left;
                look::text_in(&mut list, fonts, s.group, FONT_SIZE, &r.text, left, y, room, color);
            }
            list.pop_clip(clip);
        }
        let mut edge = [f32::MAX, f32::MAX, 0.0f32, 0.0f32];
        for r in self.levels.iter().map(|l| l.place) {
            edge = [edge[0].min(r.x), edge[1].min(r.y), edge[2].max(r.x + r.width), edge[3].max(r.y + r.height)];
        }
        let [x0, y0, x1, y1] = edge;
        (list, Rect { x: x0 - 40.0, y: y0 - 10.0, width: x1 - x0 + 80.0, height: y1 - y0 + 100.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_text::testfont;

    const BOTH: [Design; 2] = [Design::Classic, Design::Lazuli];

    /// Without the font of the window: every character of the test font is 1 em wide.
    fn fonts() -> Fonts {
        Fonts::from_static(&[testfont::test()], "Test")
    }

    fn page(title: &str) -> Entry {
        Entry::Page(Bookmark { title: title.into(), url: format!("https://{title}.de/"), ..Bookmark::default() })
    }

    fn folder(name: &str) -> Entry {
        Entry::Folder { name: name.into(), path: name.into() }
    }

    fn icons(list: &DisplayList) -> Vec<String> {
        let of = |i: &Item| match i {
            Item::Image { key, .. } => Some(key.to_string()),
            _ => None,
        };
        list.items.iter().filter_map(of).collect()
    }

    fn middle(r: Rect) -> (f32, f32) {
        (r.x + r.width / 2.0, r.y + r.height / 2.0)
    }

    #[test]
    fn pages_and_folders_stand_side_by_side_and_can_be_hit() {
        for design in BOTH {
            let shelf = Shelf::new(vec![page("a"), folder("bc"), page("d")], 1000.0, design, &mut fonts());
            let at: Vec<Rect> = (0..3).map(|i| shelf.place(Part::Entry(i)).unwrap()).collect();
            assert!(at[0].x >= 0.0 && at[0].x + at[0].width <= at[1].x && at[1].x + at[1].width <= at[2].x);
            assert!(at[1].width > at[0].width, "as wide as its title");
            for (i, r) in at.iter().enumerate() {
                assert!(r.y >= 0.0 && r.y + r.height <= HEIGHT);
                assert_eq!(shelf.hit(middle(*r).0, middle(*r).1), Some(Part::Entry(i)));
            }
            let all = shelf.place(Part::All).unwrap();
            assert!(all.x > at[2].x + 200.0 && all.x + all.width <= 1000.0, "at the right end");
            assert_eq!(shelf.hit(middle(all).0, middle(all).1), Some(Part::All));
            assert_eq!((shelf.hit(600.0, 16.0), shelf.hit(f32::NAN, 16.0), shelf.place(Part::More)), (None, None, None));
            assert_eq!(shelf.entry(1), Some(&folder("bc")));
        }
    }

    #[test]
    fn a_long_title_does_not_take_the_whole_bar() {
        let shelf = Shelf::new(vec![page(&"a".repeat(100)), page("b")], 1000.0, Design::Classic, &mut fonts());
        assert!(shelf.place(Part::Entry(0)).unwrap().width <= 180.0);
        assert!(shelf.place(Part::Entry(1)).is_some());
    }

    #[test]
    fn what_does_not_fit_is_behind_an_arrow() {
        let entries: Vec<Entry> = (0..40).map(|i| page(&format!("p{i}"))).collect();
        for design in BOTH {
            let shelf = Shelf::new(entries.clone(), 600.0, design, &mut fonts());
            let more = shelf.place(Part::More).expect("an arrow");
            let n = shelf.places.len();
            assert!((1..40).contains(&n));
            assert!(shelf.places[n - 1].x + shelf.places[n - 1].width <= more.x && more.x + more.width <= shelf.place(Part::All).unwrap().x);
            // As in Brave it stands at the right, whatever the width of the last title leaves free.
            assert_eq!(more.x + more.width, shelf.place(Part::All).unwrap().x - 2.0 * GAP);
            assert_eq!(shelf.hidden(), &entries[n..]);
            assert_eq!(shelf.hit(middle(more).0, 16.0), Some(Part::More));
        }
        // The narrowest window: nothing overlaps, nothing panics.
        let shelf = Shelf::new(entries.clone(), 40.0, Design::Lazuli, &mut fonts());
        assert_eq!((shelf.places.len(), shelf.hidden().len()), (0, 40));
        assert!(shelf.place(Part::All).unwrap().x >= 0.0);
    }

    #[test]
    fn the_bar_shows_the_picture_of_a_site_or_a_globe_and_marks_what_is_under_the_mouse() {
        let shelf = Shelf::new(vec![page("a"), folder("f"), page("b")], 1000.0, Design::Classic, &mut fonts());
        let picture = |url: &str| (url == "https://a.de/").then(|| "site:a.de".to_owned());
        let draw = |lit| {
            let mut list = DisplayList::new();
            shelf.paint(&mut list, 70.0, lit, Paint { design: Design::Classic, dark: false, picture: &picture }, &mut fonts());
            list
        };
        let list = draw(None);
        assert_eq!(icons(&list), ["site:a.de", "folder", "globe", "folder"]);
        for (item, b) in list.items.iter().zip(&list.bounds) {
            match item {
                Item::Text { y, .. } => assert!((80.0..98.0).contains(y)),
                _ => assert!(b.y >= 70.0 && b.y + b.height <= 70.0 + HEIGHT, "{b:?}"),
            }
        }
        assert_eq!(draw(Some(Part::Entry(1))).items.len(), list.items.len() + 1);
    }

    const WINDOW: (f32, f32) = (1000.0, 600.0);

    fn anchor() -> Rect {
        Rect { x: 100.0, y: 70.0, width: 80.0, height: 28.0 }
    }

    /// Opens a menu with these entries, whose folders hold a page and a folder each.
    fn popup(entries: &[Entry], design: Design) -> Popup {
        Popup::new(anchor(), rows(entries), WINDOW, design, &mut fonts())
    }

    fn sub(_: &str) -> Vec<Row> {
        rows(&[page("in"), folder("deeper")])
    }

    #[test]
    fn a_menu_opens_below_what_was_clicked_and_its_rows_do_what_they_say() {
        for design in BOTH {
            let menu = popup(&[page("a"), folder("f")], design);
            let r = menu.level(0).unwrap();
            assert!(r.x >= 90.0 && r.x <= 110.0 && r.y >= 98.0 && r.y < 110.0, "{r:?}");
            let does: Vec<Does> = (0..400).filter_map(|y| menu.hit(r.x + 20.0, r.y + y as f32)).cloned().collect();
            assert_eq!(does.first(), Some(&Does::Open("https://a.de/".into())));
            assert_eq!(does.last(), Some(&Does::Folder("f".into())));
            assert!(menu.covers(r.x + 1.0, r.y + 1.0) && !menu.covers(r.x - 5.0, r.y));
        }
        assert_eq!(rows(&[]), [Row { text: "(leer)".into(), does: Does::Nothing }]);
        let empty = popup(&[], Design::Classic);
        let r = empty.level(0).unwrap();
        assert!((0..60).all(|y| empty.hit(r.x + 20.0, r.y + y as f32).is_none()));
    }

    #[test]
    fn a_folder_in_a_menu_opens_beside_it_and_closes_when_the_mouse_goes_elsewhere() {
        let mut menu = popup(&[page("a"), folder("f"), page("b")], Design::Classic);
        let first = menu.level(0).unwrap();
        let row = |k: f32| first.y + first.height * (k + 0.5) / 3.0;
        assert!(menu.hover(first.x + 20.0, row(1.0), &sub, &mut fonts()));
        let second = menu.level(1).expect("the folder");
        assert!(second.x >= first.x + first.width - 6.0 && second.y <= row(1.0) && second.y + second.height > row(1.0));
        assert!(!menu.hover(first.x + 21.0, row(1.0), &sub, &mut fonts()), "nothing new");
        // Into it, and further; what led there stays.
        menu.hover(second.x + 20.0, second.y + second.height * 0.75, &sub, &mut fonts());
        assert!(menu.level(2).is_some());
        // Beside all of them nothing changes; on another row of the first the others close.
        assert!(!menu.hover(5.0, 500.0, &sub, &mut fonts()) && menu.level(2).is_some());
        menu.hover(first.x + 20.0, row(2.0), &sub, &mut fonts());
        assert!(menu.level(1).is_none());
    }

    #[test]
    fn a_menu_stays_in_the_window_and_a_long_one_scrolls() {
        let entries: Vec<Entry> = (0..100).map(|i| page(&format!("p{i}"))).collect();
        for design in BOTH {
            let right = Rect { x: 950.0, ..anchor() };
            let mut menu = Popup::new(right, rows(&entries), WINDOW, design, &mut fonts());
            let r = menu.level(0).unwrap();
            assert!(r.x >= 0.0 && r.x + r.width <= 1000.0 && r.y + r.height <= 600.0 && r.height > 300.0, "{r:?}");
            let last = |menu: &Popup| (0..600).rev().find_map(|y| menu.hit(r.x + 20.0, y as f32)).cloned();
            assert_ne!(last(&menu), Some(Does::Open("https://p99.de/".into())));
            assert!(menu.scroll(r.x + 20.0, r.y + 20.0, 1e6));
            assert_eq!(last(&menu), Some(Does::Open("https://p99.de/".into())));
            assert!(!menu.scroll(r.x + 20.0, r.y + 20.0, 10.0) && !menu.scroll(1.0, 1.0, -50.0));
            assert!(menu.scroll(r.x + 20.0, r.y + 20.0, -1e6));
            // A folder at the right edge opens to the left.
            let mut menu = Popup::new(right, rows(&[folder("f")]), WINDOW, design, &mut fonts());
            let first = menu.level(0).unwrap();
            menu.hover(middle(first).0, middle(first).1, &sub, &mut fonts());
            let second = menu.level(1).unwrap();
            assert!(second.x >= 0.0 && second.x + second.width <= first.x + 6.0, "{first:?} {second:?}");
        }
    }

    #[test]
    fn a_menu_is_painted_inside_its_card_even_when_it_is_long() {
        let entries: Vec<Entry> = (0..100).map(|i| page(&"x".repeat(i + 1))).collect();
        for design in BOTH {
            for dark in [false, true] {
                let mut menu = popup(&entries, design);
                let r = menu.level(0).unwrap();
                menu.scroll(r.x + 20.0, r.y + 20.0, 33.0);
                let (list, region) = menu.build(Paint { design, dark, picture: &|_| None }, &mut fonts());
                assert!(icons(&list).len() < 40, "only the rows one sees");
                assert!(region.x <= r.x && region.y <= r.y && region.x + region.width >= r.x + r.width && region.y + region.height >= r.y + r.height);
                for (item, b) in list.items.iter().zip(&list.bounds) {
                    if matches!(item, Item::Text { .. }) {
                        assert!(b.x >= r.x && b.x + b.width <= r.x + r.width, "{b:?} in {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn what_can_be_done_with_a_bookmark() {
        let b = Bookmark { title: "A".into(), url: "https://a.de/".into(), pinned: true, ..Bookmark::default() };
        let url = || b.url.clone();
        let does: Vec<Does> = actions(&b).into_iter().map(|r| r.does).collect();
        assert_eq!(does, [Does::OpenBehind(url()), Does::Pin(url(), false), Does::Rename(url()), Does::Remove(url())]);
    }
}

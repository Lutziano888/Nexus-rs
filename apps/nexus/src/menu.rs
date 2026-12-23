//! What floats above the window: the menu under the three dots of the bar and the tips that say what a button does. Their
//! display lists have the coordinates of the window (CSS px). Pure, no window.

use nexus_layout::Rect;
use nexus_paint::{DisplayList, Item};
use nexus_text::Fonts;

use crate::bar::menu_rect;
use crate::look::{self, colors, faded, fill, holds, rgb, rgba, Line, Shape, BLUE};

const WIDTH: f32 = 340.0;
const ROW: f32 = 44.0;
/// Room around the rows.
const PAD: f32 = 10.0;
const TEXT_LEFT: f32 = 38.0;
const FONT_SIZE: f32 = 14.0;
/// Distance of the menu from the edges of the window.
const MARGIN: f32 = 12.0;

/// A line of the menu: its text and whether a click on it does something.
pub type Row = (String, bool);

/// Where a menu of `rows` rows lies in a window `width` px wide.
pub fn place(rows: usize, width: f32) -> Rect {
    let dots = menu_rect(width);
    let x = (dots.x - 6.0).min(width - WIDTH - MARGIN).max(0.0);
    Rect { x, y: dots.y + dots.height + MARGIN, width: WIDTH, height: 2.0 * PAD + ROW * rows as f32 }
}

/// Whether the point (x, y) of the window lies in the menu.
pub fn covers(x: f32, y: f32, rows: usize, width: f32) -> bool {
    holds(&place(rows, width), x, y)
}

/// The row at the point (x, y) of the window that a click would act on.
pub fn hit(x: f32, y: f32, rows: &[Row], width: f32) -> Option<usize> {
    if !covers(x, y, rows.len(), width) {
        return None;
    }
    let i = ((y - place(rows.len(), width).y - PAD) / ROW).floor();
    (i >= 0.0).then_some(i as usize).filter(|&i| rows.get(i).is_some_and(|r| r.1))
}

/// The menu and the part of the window it paints in, shadow included. `hover` is the row under the mouse.
pub fn build(rows: &[Row], hover: Option<usize>, dark: bool, width: f32, fonts: &mut Fonts) -> (DisplayList, Rect) {
    let c = colors(dark);
    let mut list = DisplayList::new();
    let card = place(rows.len(), width);
    look::shape(&mut list, Shape::Card, card, 24.0, dark);
    for (i, (text, active)) in rows.iter().enumerate() {
        let row = Rect { x: card.x + PAD, y: card.y + PAD + i as f32 * ROW, width: WIDTH - 2.0 * PAD, height: ROW };
        if hover == Some(i) {
            fill(&mut list, row, 16.0, c.hover);
        }
        let y = row.y + ROW / 2.0;
        fill(&mut list, look::around(row.x + 18.0, y, 10.0, 10.0), 5.0, if *active { BLUE } else { faded(c.ink3, 0.35) });
        let (weight, color) = if *active { (500, c.ink) } else { (400, c.ink3) };
        look::text(&mut list, fonts, weight, FONT_SIZE, text, row.x + TEXT_LEFT, y, row.width - TEXT_LEFT - 14.0, color);
    }
    let region = Rect { x: card.x - 40.0, y: card.y - 10.0, width: WIDTH + 80.0, height: card.height + 100.0 };
    (list, region)
}

/// A tip below `at`: what it is and, fainter, a key for it. A black pill in light and dark.
pub fn tip(title: &str, key: &str, at: Rect, width: f32, fonts: &mut Fonts) -> (DisplayList, Rect) {
    const SIZE: f32 = 13.0;
    const HEIGHT: f32 = 32.0;
    let group = |fonts: &mut Fonts, weight| look::group(fonts, weight);
    let (bold, plain) = (group(fonts, 700), group(fonts, 400));
    let room = (width - 48.0).clamp(0.0, 420.0);
    let first = Line::shape(fonts, bold, SIZE, title).width.min(room);
    let second = Line::shape(fonts, plain, SIZE, key).width;
    let gap = if key.is_empty() { 0.0 } else { 8.0 };
    let w = first + gap + second + 28.0;
    let x = (at.x + at.width / 2.0 - w / 2.0).min(width - w - 10.0).max(10.0);
    let pill = Rect { x, y: at.y + at.height + 9.0, width: w, height: HEIGHT };
    let mut list = DisplayList::new();
    let radii = look::round(HEIGHT / 2.0);
    list.push(Item::Shadow { rect: pill, radii, dx: 0.0, dy: 10.0, blur: 20.0, spread: 0.0, color: rgba(0, 60) });
    list.push(Item::Rect { rect: pill, color: rgb(0x0e0e10), radii });
    let y = pill.y + HEIGHT / 2.0;
    look::text(&mut list, fonts, 700, SIZE, title, x + 14.0, y, first + 0.5, rgb(0xffffff));
    look::text(&mut list, fonts, 400, SIZE, key, x + 14.0 + first + gap, y, second + 0.5, rgb(0xb4b2b8));
    (list, Rect { x: x - 24.0, y: pill.y - 14.0, width: w + 48.0, height: HEIGHT + 48.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_text::testfont;

    fn rows() -> Vec<Row> {
        vec![("ab".to_owned(), true), ("cd".to_owned(), false)]
    }

    fn texts(list: &DisplayList) -> Vec<(f32, usize)> {
        let of = |i: &Item| match i {
            Item::Text { x, glyphs, .. } => Some((*x, glyphs.len())),
            _ => None,
        };
        list.items.iter().filter_map(of).collect()
    }

    #[test]
    fn a_click_hits_only_rows_that_do_something() {
        // 800 px: the menu is 448 ..= 788, from y 51; its first row is 61 ..= 105, the second up to 149, the end 159.
        let rows = rows();
        let m = place(2, 800.0);
        assert_eq!((m.x, m.y, m.width, m.height), (448.0, 51.0, 340.0, 108.0));
        assert_eq!(hit(460.0, 61.0, &rows, 800.0), Some(0));
        assert_eq!(hit(787.0, 104.9, &rows, 800.0), Some(0));
        assert_eq!(hit(460.0, 105.0, &rows, 800.0), None);
        assert_eq!(hit(460.0, 55.0, &rows, 800.0), None);
        assert_eq!(hit(447.0, 70.0, &rows, 800.0), None);
        assert_eq!(hit(f32::NAN, 70.0, &rows, 800.0), None);
        assert!(covers(460.0, 158.9, 2, 800.0) && !covers(460.0, 159.0, 2, 800.0));
        // A narrow window does not push it out at the left.
        assert_eq!(place(2, 100.0).x, 0.0);
    }

    #[test]
    fn the_menu_shows_its_rows_and_the_one_under_the_mouse() {
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        let row = |list: &DisplayList| list.items.iter().any(|i| matches!(i, Item::Rect { rect, .. } if rect.width == 320.0 && rect.y == 61.0));
        let (plain, region) = build(&rows(), None, false, 800.0, &mut fonts);
        assert_eq!(texts(&plain), [(496.0, 2), (496.0, 2)]);
        assert!(!row(&plain));
        let m = place(2, 800.0);
        assert!(region.x < m.x && region.y < m.y && region.y + region.height > m.y + m.height);
        assert!(row(&build(&rows(), Some(0), false, 800.0, &mut fonts).0));
        // A text that is too long ends inside the menu.
        let (list, _) = build(&[("a".repeat(100), true)], None, false, 800.0, &mut fonts);
        assert!(list.glyphs.iter().all(|g| 496.0 + g.x + 14.0 <= 788.0) && !list.glyphs.is_empty());
    }

    #[test]
    fn a_tip_stays_in_the_window() {
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        for x in [0.0, 400.0, 780.0] {
            let at = Rect { x, y: 54.0, width: 20.0, height: 40.0 };
            let (list, _) = tip("Zurück", "Alt+x", at, 800.0, &mut fonts);
            let Some(Item::Rect { rect, .. }) = list.items.get(1) else { panic!() };
            assert!(rect.x >= 10.0 && rect.x + rect.width <= 790.0 && rect.y == 103.0, "{x}: {rect:?}");
            assert_eq!(texts(&list).iter().map(|t| t.1).collect::<Vec<_>>(), [6, 5]);
        }
        tip(&"a".repeat(500), "", Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }, 60.0, &mut fonts);
    }
}

//! The menu under the three dots of the bar: its display list in CSS px, what a click hits and where it lies in the
//! window. Pure, no window.

use nexus_css::BorderStyle;
use nexus_layout::Rect;
use nexus_paint::{DisplayList, Item, Radii};
use nexus_text::{Family, Fonts};

use crate::bar::{fill, palette, Line, FONT_SIZE, MENU_LEFT, MENU_TOP};

const WIDTH: f32 = 340.0;
const ROW: f32 = 32.0;
/// Room above the first and below the last row, and beside the text.
const PAD: f32 = 6.0;
const TEXT_LEFT: f32 = 16.0;

/// A line of the menu: its text and whether a click on it does something.
pub type Row = (String, bool);

/// Where a menu of `rows` rows lies in a window `width` px wide.
pub fn place(rows: usize, width: f32) -> Rect {
    let x = MENU_LEFT.min(width - WIDTH).max(0.0);
    Rect { x, y: MENU_TOP, width: WIDTH, height: 2.0 * PAD + ROW * rows as f32 }
}

/// Whether the point (x, y) of the window lies in the menu.
pub fn covers(x: f32, y: f32, rows: usize, width: f32) -> bool {
    let r = place(rows, width);
    (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y)
}

/// The row at the point (x, y) of the window that a click would act on.
pub fn hit(x: f32, y: f32, rows: &[Row], width: f32) -> Option<usize> {
    if !covers(x, y, rows.len(), width) {
        return None;
    }
    let i = ((y - MENU_TOP - PAD) / ROW).floor();
    (i >= 0.0).then_some(i as usize).filter(|&i| rows.get(i).is_some_and(|r| r.1))
}

/// The display list of the menu, from its own top left corner. `hover` is the row under the mouse.
pub fn build(rows: &[Row], hover: Option<usize>, dark: bool, fonts: &mut Fonts) -> DisplayList {
    let colors = palette(dark);
    let mut list = DisplayList::new();
    let rect = Rect { x: 0.0, y: 0.0, ..place(rows.len(), WIDTH) };
    list.canvas = colors.paper;
    list.extent = rect;
    let group = fonts.group(&[Family::SansSerif], 400, false);
    let face = fonts.primary(group);
    let m = fonts.metrics(face, FONT_SIZE);
    let down = ((ROW - m.ascent - m.descent) / 2.0).round() + m.ascent.round();
    for (i, (text, active)) in rows.iter().enumerate() {
        let y = PAD + i as f32 * ROW;
        if hover == Some(i) {
            fill(&mut list, 1.0, y, WIDTH - 2.0, ROW, colors.tab_idle);
        }
        let color = if *active { colors.text } else { colors.arrow };
        Line::shape(fonts, group, text).push(&mut list, TEXT_LEFT, y + down, WIDTH - 2.0 * TEXT_LEFT, color);
    }
    list.push(Item::Border {
        rect,
        widths: [1.0; 4],
        styles: [BorderStyle::Solid; 4],
        colors: [colors.line; 4],
        radii: Radii::default(),
    });
    list
}

/// Puts the `part_w` px wide picture `part` on `window` (`window_w` px wide) with its corner at (x, y); what reaches
/// beyond the window is left out.
pub fn put(window: &mut [u32], window_w: usize, part: &[u32], part_w: usize, x: usize, y: usize) {
    if part_w == 0 || x >= window_w {
        return;
    }
    let n = part_w.min(window_w - x);
    for (to, from) in window.chunks_exact_mut(window_w).skip(y).zip(part.chunks_exact(part_w)) {
        to[x..x + n].copy_from_slice(&from[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_text::testfont;

    fn rows() -> Vec<Row> {
        vec![("ab".to_owned(), true), ("cd".to_owned(), false)]
    }

    #[test]
    fn a_click_hits_only_rows_that_do_something() {
        // Below the button at x 104; the first row is y 44 ..= 76, the second up to 108, the menu ends at 114.
        let rows = rows();
        assert_eq!(hit(110.0, 44.0, &rows, 800.0), Some(0));
        assert_eq!(hit(443.0, 75.9, &rows, 800.0), Some(0));
        assert_eq!(hit(110.0, 76.0, &rows, 800.0), None);
        assert_eq!(hit(110.0, 40.0, &rows, 800.0), None);
        assert_eq!(hit(103.0, 50.0, &rows, 800.0), None);
        assert_eq!(hit(f32::NAN, 50.0, &rows, 800.0), None);
        assert!(covers(110.0, 113.9, 2, 800.0) && !covers(110.0, 114.0, 2, 800.0));
        // A narrow window moves it to the left, but not out of the window.
        assert_eq!(place(2, 400.0).x, 60.0);
        assert_eq!(place(2, 100.0).x, 0.0);
    }

    #[test]
    fn the_menu_shows_its_rows_and_the_one_under_the_mouse() {
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        let plain = build(&rows(), None, false, &mut fonts).dump(&fonts);
        assert_eq!(plain.lines().filter(|l| l.starts_with("text 16,")).count(), 2, "{plain}");
        assert!(plain.contains("#202124ff") && plain.contains("#5f6368ff"), "active and inactive: {plain}");
        assert!(!plain.contains("rect 1,6"), "{plain}");
        let over = build(&rows(), Some(0), false, &mut fonts).dump(&fonts);
        assert!(over.contains("rect 1,6 338x32 #e3e5e8ff"), "{over}");
        // A text that is too long ends inside the menu.
        let long = vec![("a".repeat(100), true)];
        let list = build(&long, None, false, &mut fonts);
        assert!(list.glyphs.iter().all(|g| TEXT_LEFT + g.x + 14.0 <= WIDTH - TEXT_LEFT) && !list.glyphs.is_empty());
    }

    #[test]
    fn a_picture_is_cut_at_the_edges_of_the_window() {
        let mut window = vec![0; 12];
        put(&mut window, 4, &[1, 2, 3, 4], 2, 1, 1);
        assert_eq!(window, [0, 0, 0, 0, 0, 1, 2, 0, 0, 3, 4, 0]);
        let mut window = vec![0; 12];
        put(&mut window, 4, &[1, 2, 3, 4], 2, 3, 2);
        assert_eq!(window, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        put(&mut window, 4, &[9; 4], 2, 4, 0);
        put(&mut window, 4, &[9; 4], 2, 0, 3);
        assert_eq!(window[..11], [0; 11]);
    }
}

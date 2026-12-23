//! Which design the window has: the classic one (`classic`), or the new one (`bar`, `menu`, `look`), which is a beta the
//! user turns on in the menu. Everything that differs between the two is asked here.

use nexus_engine::{HOME, START};
use nexus_layout::Rect;
use nexus_paint::DisplayList;
use nexus_text::Fonts;

use crate::bar::{self, BarPart, BarView};
use crate::classic;
use crate::field::TextField;
use crate::menu::{self, Row};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Design {
    #[default]
    Classic,
    Lazuli,
}

impl Design {
    /// The design that `text`, the content of the file remembering the choice, names.
    pub fn named(text: &str) -> Design {
        if text.trim() == Design::Lazuli.name() { Design::Lazuli } else { Design::Classic }
    }

    pub fn name(self) -> &'static str {
        match self {
            Design::Classic => "classic",
            Design::Lazuli => "lazuli",
        }
    }

    pub fn other(self) -> Design {
        match self {
            Design::Classic => Design::Lazuli,
            Design::Lazuli => Design::Classic,
        }
    }

    /// The row of the menu that changes to the other design.
    pub fn switch_label(self) -> &'static str {
        match self {
            Design::Classic => "Neues Design ausprobieren (Beta)",
            Design::Lazuli => "Zurück zum alten Design",
        }
    }

    /// What a window and a new tab show before anything is opened.
    pub fn home(self) -> &'static str {
        match self {
            Design::Classic => HOME,
            Design::Lazuli => START,
        }
    }

    /// Height of the bar in CSS px.
    pub fn bar_height(self) -> f32 {
        match self {
            Design::Classic => classic::bar::BAR_HEIGHT,
            Design::Lazuli => bar::BAR_HEIGHT,
        }
    }

    /// What the point (x, y) of a bar `width` px wide hits, with `n` tabs of which `active` is the active one.
    pub fn hit(self, x: f32, y: f32, width: f32, n: usize, active: usize) -> BarPart {
        match self {
            Design::Classic => classic::bar::hit(x, y, width, n),
            Design::Lazuli => bar::hit(x, y, width, n, active),
        }
    }

    /// Whether the bar is the title bar of the window too.
    pub fn own_caption(self) -> bool {
        self == Design::Lazuli && bar::OWN_CAPTION
    }

    /// Whether `part` has a tip.
    pub fn has_tip(self, part: BarPart) -> bool {
        self == Design::Lazuli && bar::tip(part, false, false).is_some()
    }

    pub fn menu_covers(self, x: f32, y: f32, rows: usize, width: f32) -> bool {
        match self {
            Design::Classic => classic::menu::covers(x, y, rows, width),
            Design::Lazuli => menu::covers(x, y, rows, width),
        }
    }

    pub fn menu_hit(self, x: f32, y: f32, rows: &[Row], width: f32) -> Option<usize> {
        match self {
            Design::Classic => classic::menu::hit(x, y, rows, width),
            Design::Lazuli => menu::hit(x, y, rows, width),
        }
    }
}

/// The bar of both designs.
#[derive(Default)]
pub struct Bar {
    pub design: Design,
    classic: classic::bar::Bar,
    lazuli: bar::Bar,
}

impl Bar {
    pub fn new(design: Design) -> Bar {
        Bar { design, ..Bar::default() }
    }

    /// Moves the buttons on by `dt` seconds; true while the bar moves. The classic one never does.
    pub fn step(&mut self, view: &BarView, dt: f32) -> bool {
        self.design == Design::Lazuli && self.lazuli.step(view, dt)
    }

    /// The display list of the bar `width` px wide.
    pub fn build(&mut self, view: &BarView, width: f32, fonts: &mut Fonts) -> DisplayList {
        match self.design {
            Design::Classic => {
                let tabs: Vec<_> = view.tabs.iter().map(|t| (t.title.clone(), t.active)).collect();
                let &BarView { dark, field, focused, can_back, can_forward, loading, .. } = view;
                self.classic.build(&classic::bar::BarView { dark, field, focused, can_back, can_forward, loading, tabs: &tabs }, width, fonts)
            }
            Design::Lazuli => self.lazuli.build(view, width, fonts),
        }
    }

    /// The char boundary of the field's text nearest to the click at `x`.
    pub fn caret_at(&self, x: f32, field: &TextField, fonts: &mut Fonts) -> usize {
        match self.design {
            Design::Classic => self.classic.caret_at(x, field, fonts),
            Design::Lazuli => self.lazuli.caret_at(x, field, fonts),
        }
    }
}

/// The tip of `part` in the new design, and the part of the window it paints in.
pub fn tip(part: BarPart, dark: bool, loading: bool, width: f32, n: usize, active: usize, fonts: &mut Fonts) -> Option<(DisplayList, Rect)> {
    let (title, key) = bar::tip(part, dark, loading)?;
    Some(menu::tip(title, key, bar::place(part, width, n, active)?, width, fonts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_classic_design_is_the_default_and_a_choice_is_read_back() {
        assert_eq!((Design::default(), Design::named(""), Design::named("blue")), (Design::Classic, Design::Classic, Design::Classic));
        for d in [Design::Classic, Design::Lazuli] {
            assert_eq!(Design::named(&format!("{}\n", d.name())), d);
            assert!(d.other() != d && d.other().other() == d);
        }
    }

    #[test]
    fn each_design_has_its_own_bar_menu_and_start_page() {
        let (old, new) = (Design::Classic, Design::Lazuli);
        assert_eq!((old.bar_height(), new.bar_height()), (70.0, 80.0));
        assert_eq!((old.home(), new.home()), (HOME, START));
        // The tabs are below the buttons in the one, above them in the other.
        assert_eq!((old.hit(20.0, 55.0, 800.0, 1, 0), new.hit(20.0, 25.0, 800.0, 1, 0)), (BarPart::Tab(0), BarPart::Tab(0)));
        // The three dots open a menu that hangs below them, and its rows can be hit.
        let rows = vec![("a".to_owned(), true), ("b".to_owned(), true), ("c".to_owned(), false)];
        for d in [old, new] {
            let width = 800.0;
            let dots = (0..800).map(|x| x as f32).find(|&x| d.hit(x, 18.0, width, 1, 0) == BarPart::Menu).expect("the three dots");
            let hits: Vec<_> = (0..400).filter_map(|y| d.menu_hit(dots + 10.0, y as f32, &rows, width)).collect();
            assert!(hits.contains(&0) && hits.contains(&1) && !hits.contains(&2), "{d:?}");
            assert!((0..400).any(|y| d.menu_covers(dots + 10.0, y as f32, 3, width)));
        }
        assert!(new.has_tip(BarPart::Back) && !old.has_tip(BarPart::Back) && !new.has_tip(BarPart::Field));
    }
}

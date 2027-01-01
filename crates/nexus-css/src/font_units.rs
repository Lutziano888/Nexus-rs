//! `ch` and `ex` depend on the font an element uses. The styles are computed without fonts: what they ask for is
//! noted here, the page measures it and computes them again.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use nexus_dom::NodeId;

use crate::computed::InheritedStyle;
use crate::properties::{FontFamily, FontStyle};

/// What a font is chosen by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FontKey {
    family: Arc<[FontFamily]>,
    weight: u16,
    style: FontStyle,
}

impl FontKey {
    fn of(style: &InheritedStyle) -> FontKey {
        FontKey { family: style.font_family.clone(), weight: style.font_weight, style: style.font_style }
    }
}

/// The advance of "0" and the x-height of a font for a font size of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMeasure {
    pub ch: f32,
    pub ex: f32,
}

impl FontMeasure {
    /// For a font not measured yet (CSS Values 4 §6.1.1).
    pub const UNKNOWN: FontMeasure = FontMeasure { ch: 0.5, ex: 0.5 };
}

type Known = HashMap<FontKey, FontMeasure>;

/// The measures of the fonts that the styles of a page use in `ch` and `ex`.
#[derive(Default)]
pub struct FontUnits {
    known: Mutex<Arc<Known>>,
    /// One style for each font that was asked for and is not known.
    asked: Mutex<HashMap<FontKey, Arc<InheritedStyle>>>,
    /// The elements whose styles were computed without such a measure.
    users: Mutex<Vec<NodeId>>,
    /// One style for each font that is known.
    styles: Mutex<HashMap<FontKey, Arc<InheritedStyle>>>,
}

impl FontUnits {
    /// Measures what was asked for since the last call. True if something was: the styles are to be computed again.
    pub fn learn(&self, mut measure: impl FnMut(&InheritedStyle) -> FontMeasure) -> bool {
        let asked = std::mem::take(&mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner));
        if asked.is_empty() {
            return false;
        }
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let table = Arc::make_mut(&mut known);
        let mut styles = self.styles.lock().unwrap_or_else(PoisonError::into_inner);
        for (key, style) in asked {
            table.insert(key.clone(), measure(&style));
            styles.insert(key, style);
        }
        true
    }

    /// The fonts changed: measures them again. True if one is another than before, then all styles are out of date.
    pub fn measure_again(&self, mut measure: impl FnMut(&InheritedStyle) -> FontMeasure) -> bool {
        let styles = self.styles.lock().unwrap_or_else(PoisonError::into_inner);
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let mut changed = false;
        for (key, style) in styles.iter() {
            let new = measure(style);
            if known.get(key) != Some(&new) {
                Arc::make_mut(&mut known).insert(key.clone(), new);
                changed = true;
            }
        }
        changed
    }

    /// The elements whose styles lacked a measure since the last call (some may be named twice).
    pub fn take_users(&self) -> Vec<NodeId> {
        std::mem::take(&mut *self.users.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn lookup(&self) -> KnownFonts {
        KnownFonts { known: self.known.lock().unwrap_or_else(PoisonError::into_inner).clone(), missing: HashSet::new() }
    }

    fn ask(&self, style: &Arc<InheritedStyle>) {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).entry(FontKey::of(style)).or_insert_with(|| style.clone());
    }
}

/// The measures known when a computation of styles began, and what it lacked.
pub(crate) struct KnownFonts {
    known: Arc<Known>,
    missing: HashSet<FontKey>,
}

impl KnownFonts {
    /// Whether no font is known: then nothing needs to be looked up.
    pub(crate) fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub(crate) fn get(&self, style: &InheritedStyle) -> FontMeasure {
        if self.known.is_empty() {
            return FontMeasure::UNKNOWN;
        }
        self.known.get(&FontKey::of(style)).copied().unwrap_or(FontMeasure::UNKNOWN)
    }

    /// `style`, that of `el` or its parent, used `ch` or `ex` for `el`: asks for its font if that is not known.
    pub(crate) fn used(&mut self, el: NodeId, style: &Arc<InheritedStyle>, units: &FontUnits) {
        let key = FontKey::of(style);
        if self.known.contains_key(&key) {
            return;
        }
        units.users.lock().unwrap_or_else(PoisonError::into_inner).push(el);
        if self.missing.insert(key) {
            units.ask(style);
        }
    }
}

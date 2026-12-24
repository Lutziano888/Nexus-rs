//! Building one inline formatting context: white-space processing (CSS Text 3 phase I)
//! across element boundaries, `text-transform`, line metrics, and shaping at the end.

use std::collections::HashMap;
use std::sync::Arc;

use nexus_css::{ComputedStyle, FontFamily, FontStyle, GenericFamily, InheritedStyle, LineHeightC, TextTransform, WhiteSpace, F32};
use nexus_dom::NodeId;
use nexus_text::{Family, Fonts, GroupId, ShapeStyle, MAX_FONT_SIZE};

use crate::tree::{BoxId, BoxTree, InlineContent, InlineItem, ItemKind, LineMetrics};

/// Largest length layout uses, in px (Blink's `LayoutUnit` range).
pub(crate) const MAX_LEN: f32 = 33_554_428.0;

/// A length layout can use: finite and within ±[`MAX_LEN`]; not finite → 0.
pub(crate) fn clamp_len(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-MAX_LEN, MAX_LEN) } else { 0.0 }
}

/// A usable font size: not finite or not positive → 0, at most [`MAX_FONT_SIZE`].
fn font_size(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v.min(MAX_FONT_SIZE) } else { 0.0 }
}

/// Font group and line metrics per inherited style. Styles are shared, so the pointer is
/// the key; the map keeps each style alive so a pointer is never reused for another one.
#[derive(Default)]
pub(crate) struct StyleFonts {
    map: HashMap<*const InheritedStyle, (Arc<InheritedStyle>, GroupId, LineMetrics)>,
    /// The group of each `font-family` list (by its pointer; the styles in `map` keep it alive), weight and style:
    /// asking the fonts by the names takes far longer.
    groups: HashMap<(*const FontFamily, u16, FontStyle), GroupId>,
}

impl StyleFonts {
    pub(crate) fn get(&mut self, fonts: &mut Fonts, style: &Arc<InheritedStyle>) -> (GroupId, LineMetrics) {
        let (_, group, metrics) = self.map.entry(Arc::as_ptr(style)).or_insert_with(|| {
            let key = (style.font_family.as_ptr(), style.font_weight, style.font_style);
            let group = *self.groups.entry(key).or_insert_with(|| group_of(fonts, style));
            (style.clone(), group, metrics_of(fonts, style, group))
        });
        (*group, *metrics)
    }
}

fn font_of(fonts: &mut Fonts, s: &InheritedStyle) -> (GroupId, LineMetrics) {
    let group = group_of(fonts, s);
    (group, metrics_of(fonts, s, group))
}

fn group_of(fonts: &mut Fonts, s: &InheritedStyle) -> GroupId {
    let families: Vec<Family<'_>> = s
        .font_family
        .iter()
        .map(|f| match f {
            FontFamily::Named(name) => Family::Name(name),
            FontFamily::Generic(GenericFamily::Serif) => Family::Serif,
            FontFamily::Generic(GenericFamily::SansSerif) => Family::SansSerif,
            FontFamily::Generic(GenericFamily::Monospace) => Family::Monospace,
            FontFamily::Generic(GenericFamily::Cursive) => Family::Cursive,
            FontFamily::Generic(GenericFamily::Fantasy) => Family::Fantasy,
            FontFamily::Generic(GenericFamily::SystemUi) => Family::SystemUi,
        })
        .collect();
    fonts.group(&families, s.font_weight, s.font_style == FontStyle::Italic)
}

fn metrics_of(fonts: &Fonts, s: &InheritedStyle, group: GroupId) -> LineMetrics {
    let size = font_size(s.font_size.0);
    let m = fonts.metrics(fonts.primary(group), size);
    // Blink rounds ascent, descent and line gap separately.
    let (ascent, descent, gap) = (m.ascent.round(), m.descent.round(), m.line_gap.round());
    let line_height = match s.line_height {
        LineHeightC::Normal => ascent + descent + gap,
        LineHeightC::Number(n) => clamp_len(n.0 * size),
        LineHeightC::Px(v) => clamp_len(v.0),
    };
    LineMetrics { ascent, descent, line_height: line_height.max(0.0), x_height: m.x_height, font_size: size }
}

impl BoxTree {
    /// Gives the text of element `node` (its only child) the characters of `text` without a new layout, when that
    /// cannot move anything: as long as before, different only in digits, and every glyph as wide. False, with the
    /// tree as it was, otherwise.
    pub fn retext(&mut self, node: NodeId, text: &str, fonts: &mut Fonts) -> bool {
        let mut found = None;
        for (c, content) in self.inlines.iter().enumerate() {
            for (i, item) in content.items.iter().enumerate() {
                if matches!(item.kind, ItemKind::Text { node: n, .. } if n == Some(node)) && item.end > item.start {
                    if found.replace((c, i)).is_some() {
                        return false;
                    }
                }
            }
        }
        let Some((c, i)) = found else { return false };
        let content = &mut self.inlines[c];
        let item = &content.items[i];
        let ItemKind::Text { style, runs: range, .. } = &item.kind else { return false };
        let span = item.start as usize..item.end as usize;
        let Some(old) = content.text.get(span.clone()) else { return false };
        // What may differ in digits only breaks into lines as before, and needs no white-space processing.
        let alike = |(a, b): (u8, u8)| a == b || (a.is_ascii_digit() && b.is_ascii_digit());
        if old.len() != text.len() || !old.bytes().zip(text.bytes()).all(alike) {
            return false;
        }
        let (group, _) = font_of(fonts, &style.inherited);
        let shape = shape_style(&style.inherited, group);
        let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
        fonts.shape(text, item.start, &shape, &mut runs, &mut glyphs);
        let was = &content.runs[range.start as usize..range.end as usize];
        let fits = runs.len() == was.len()
            && runs.iter().zip(was).all(|(new, old)| {
                let (a, b) = (&glyphs[new.glyphs.start as usize..new.glyphs.end as usize], &content.glyphs[old.glyphs.start as usize..old.glyphs.end as usize]);
                (new.face, new.rtl, new.start, new.end) == (old.face, old.rtl, old.start, old.end)
                    && a.len() == b.len()
                    && a.iter().zip(b).all(|(a, b)| a.cluster == b.cluster && a.advance == b.advance)
            });
        if !fits {
            return false;
        }
        for (new, old) in runs.iter().zip(was) {
            content.glyphs[old.glyphs.start as usize..old.glyphs.end as usize].copy_from_slice(&glyphs[new.glyphs.start as usize..new.glyphs.end as usize]);
        }
        content.text.replace_range(span, text);
        true
    }
}

/// What text of `style` is shaped with: font group, size, spacing and OpenType features.
pub fn shape_style(inherited: &InheritedStyle, group: GroupId) -> ShapeStyle {
    let (features, n_features) = nexus_css::font_features(inherited);
    ShapeStyle {
        group,
        size: inherited.font_size.0,
        letter_spacing: inherited.letter_spacing.0,
        word_spacing: inherited.word_spacing.0,
        features,
        n_features,
    }
}

/// Width in px of `text` shaped with the font, size and spacing of `style`.
pub fn text_width(fonts: &mut Fonts, style: &InheritedStyle, text: &str) -> f32 {
    let (group, _) = font_of(fonts, style);
    let shape = shape_style(style, group);
    let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
    fonts.shape(text, 0, &shape, &mut runs, &mut glyphs);
    clamp_len(glyphs.iter().map(|g| g.advance).sum())
}

/// The advance of "0" and the x-height of the font of `style`, for a font size of 1.
pub fn font_measure(fonts: &mut Fonts, style: &InheritedStyle) -> nexus_css::FontMeasure {
    const SIZE: f32 = 100.0;
    let style = InheritedStyle { font_size: F32(SIZE), letter_spacing: F32(0.0), ..style.clone() };
    let (group, _) = font_of(fonts, &style);
    let ch = text_width(fonts, &style, "0") / SIZE;
    let ex = fonts.metrics(fonts.primary(group), SIZE).x_height / SIZE;
    let or = |v: f32, unknown: f32| if v > 0.0 && v.is_finite() { v } else { unknown };
    let unknown = nexus_css::FontMeasure::UNKNOWN;
    nexus_css::FontMeasure { ch: or(ch, unknown.ch), ex: or(ex, unknown.ex) }
}

/// Ascent, descent and line height of `style`, as layout uses them.
pub fn line_metrics(fonts: &mut Fonts, style: &InheritedStyle) -> LineMetrics {
    font_of(fonts, style).1
}

/// Font group and line metrics of `style`: what shapes its text.
pub fn style_font(fonts: &mut Fonts, style: &InheritedStyle) -> (GroupId, LineMetrics) {
    font_of(fonts, style)
}

fn same_style(a: &ComputedStyle, b: &ComputedStyle) -> bool {
    Arc::ptr_eq(&a.inherited, &b.inherited) && Arc::ptr_eq(&a.reset, &b.reset)
}

/// Collects the text and items of one inline formatting context.
pub(crate) struct IfcBuilder {
    /// The element whose style the next text has (see [`ItemKind::Text`]).
    pub(crate) node: Option<NodeId>,
    /// The innermost inline box that continues into it from before a block.
    carried: Option<u32>,
    text: String,
    items: Vec<InlineItem>,
    /// Drop the next collapsible white space: at a line start or after a collapsible space.
    collapse: bool,
    /// Byte offset of a collapsible space at the end of the text that may still go.
    trim: Option<u32>,
    /// Characters since the last line break, for tab stops.
    col: u32,
    /// The last character, for `text-transform: capitalize`.
    prev: Option<char>,
}

impl IfcBuilder {
    pub(crate) fn new() -> IfcBuilder {
        IfcBuilder::continuing(None)
    }

    /// Inline content after a block inside inline box `carried` (and the boxes it is in).
    pub(crate) fn continuing(carried: Option<u32>) -> IfcBuilder {
        IfcBuilder { node: None, carried, text: String::new(), items: Vec::new(), collapse: true, trim: None, col: 0, prev: None }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn pos(&self) -> u32 {
        self.text.len() as u32
    }

    fn item(&mut self, kind: ItemKind, text: &str) -> u32 {
        let start = self.pos();
        self.text.push_str(text);
        self.items.push(InlineItem { kind, start, end: self.pos() });
        self.items.len() as u32 - 1
    }

    /// Appends DOM text with the white-space processing and `text-transform` of `style`.
    pub(crate) fn text(&mut self, s: &str, style: &ComputedStyle, metrics: LineMetrics) {
        let (collapse_spaces, keep_newlines) = match style.inherited.white_space {
            WhiteSpace::Normal | WhiteSpace::Nowrap => (true, false),
            WhiteSpace::PreLine => (true, true),
            WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces => (false, true),
        };
        let transform = style.inherited.text_transform;
        let mut chars = s.chars().peekable();
        while let Some(mut c) = chars.next() {
            if c == '\r' {
                if chars.peek() == Some(&'\n') {
                    continue;
                }
                c = ' ';
            }
            if c == '\n' && keep_newlines {
                if collapse_spaces {
                    self.trim_space();
                }
                self.line_break(metrics);
            } else if collapse_spaces && matches!(c, ' ' | '\t' | '\n') {
                if !self.collapse {
                    let at = self.pos();
                    self.put(' ', style, metrics);
                    self.trim = Some(at);
                    self.collapse = true;
                }
            } else {
                if c == '\t' {
                    let stop = style.inherited.tab_size.0;
                    let n = if stop <= 0.0 { 0 } else { (stop - (self.col as f32 % stop)).ceil() as u32 };
                    for _ in 0..n.min(1000) {
                        self.put(' ', style, metrics);
                    }
                } else {
                    self.put_transformed(c, transform, style, metrics);
                }
                self.collapse = false;
                self.trim = None;
            }
        }
    }

    /// Appends list marker text as it is, like `white-space: pre`.
    pub(crate) fn marker(&mut self, s: &str, style: &ComputedStyle, metrics: LineMetrics) {
        for c in s.chars() {
            self.put(c, style, metrics);
        }
        self.collapse = false;
        self.trim = None;
    }

    fn put_transformed(&mut self, c: char, transform: TextTransform, style: &ComputedStyle, metrics: LineMetrics) {
        let upper = match transform {
            TextTransform::None => false,
            TextTransform::Uppercase => true,
            TextTransform::Lowercase => {
                for l in c.to_lowercase() {
                    self.put(l, style, metrics);
                }
                return;
            }
            TextTransform::Capitalize => c.is_alphabetic() && !self.prev.is_some_and(char::is_alphanumeric),
        };
        if upper {
            for u in c.to_uppercase() {
                self.put(u, style, metrics);
            }
        } else {
            self.put(c, style, metrics);
        }
    }

    /// Appends one character to the text item of `style` at the end, or starts one.
    fn put(&mut self, c: char, style: &ComputedStyle, metrics: LineMetrics) {
        let pos = self.pos();
        let extend = matches!(
            self.items.last(),
            Some(InlineItem { kind: ItemKind::Text { style: s, node, .. }, end, .. }) if *end == pos && *node == self.node && same_style(s, style)
        );
        if !extend {
            let kind = ItemKind::Text { style: style.clone(), metrics, runs: 0..0, node: self.node };
            self.items.push(InlineItem { kind, start: pos, end: pos });
        }
        self.text.push(c);
        let end = self.pos();
        if let Some(last) = self.items.last_mut() {
            last.end = end;
        }
        self.col += 1;
        self.prev = Some(c);
    }

    /// A forced line break; collapsible space after it goes.
    pub(crate) fn line_break(&mut self, metrics: LineMetrics) {
        self.trim = None;
        self.item(ItemKind::Break(metrics), "\n");
        self.col = 0;
        self.collapse = true;
        self.prev = Some('\n');
    }

    /// An atomic inline or a float. A float is not inline content: white space collapses
    /// across it as if it were not there.
    pub(crate) fn atomic(&mut self, id: BoxId, float: bool) {
        self.trim = None;
        self.item(if float { ItemKind::Float(id) } else { ItemKind::Atomic(id) }, "\u{FFFC}");
        if !float {
            self.collapse = false;
            self.col += 1;
            self.prev = Some('\u{FFFC}');
        }
    }

    /// An absolutely positioned box: no text, and white space collapses across it.
    pub(crate) fn out_of_flow(&mut self, id: BoxId) {
        self.item(ItemKind::OutOfFlow(id), "");
    }

    /// Starts inline box `b`.
    pub(crate) fn open(&mut self, b: u32) {
        self.item(ItemKind::Open(b), "");
    }

    /// Ends inline box `b`, the innermost open one.
    pub(crate) fn close(&mut self, b: u32) {
        self.item(ItemKind::Close(b), "");
    }

    /// Removes a collapsible space at the end of the text; empty items after it move back.
    fn trim_space(&mut self) {
        let Some(at) = self.trim.take() else { return };
        self.text.truncate(at as usize);
        for item in self.items.iter_mut().rev() {
            if item.end <= at {
                break;
            }
            item.start = item.start.min(at);
            item.end = at;
        }
        self.col = self.col.saturating_sub(1);
    }

    /// Ends the formatting context: drops trailing collapsible space and shapes the text
    /// items. `None` if nothing is left but empty text (inline boxes that only continue
    /// through it, between two blocks, have no items in it).
    pub(crate) fn finish(mut self, strut: LineMetrics) -> Option<InlineContent> {
        self.trim_space();
        let empty = self.items.iter().all(|item| matches!(item.kind, ItemKind::Text { .. }) && item.start == item.end);
        if empty {
            return None;
        }
        Some(InlineContent {
            carried: self.carried,
            text: self.text,
            items: self.items,
            runs: Vec::new(),
            glyphs: Vec::new(),
            strut,
            lines: Vec::new(),
            frags: Vec::new(),
            first_line: true,
            ellipsis: None,
            hyphen: None,
        })
    }
}

impl InlineContent {
    /// Its texts with what they are shaped with.
    pub(crate) fn texts<'c>(&'c self, fonts: &mut Fonts, cache: &mut StyleFonts, out: &mut Vec<(&'c str, ShapeStyle)>) {
        for item in &self.items {
            if let ItemKind::Text { style, .. } = &item.kind {
                let (group, _) = cache.get(fonts, &style.inherited);
                out.push((&self.text[item.start as usize..item.end as usize], shape_style(&style.inherited, group)));
            }
        }
    }

    /// Gives a new content its glyphs.
    pub(crate) fn shape(&mut self, fonts: &mut Fonts, cache: &mut StyleFonts) {
        for item in &mut self.items {
            if let ItemKind::Text { style, runs, .. } = &mut item.kind {
                let (group, _) = cache.get(fonts, &style.inherited);
                let shape = shape_style(&style.inherited, group);
                let first = self.runs.len() as u32;
                fonts.shape(&self.text[item.start as usize..item.end as usize], item.start, &shape, &mut self.runs, &mut self.glyphs);
                *runs = first..self.runs.len() as u32;
            }
        }
    }
}

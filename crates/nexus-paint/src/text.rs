//! Text in the display list: one text item per shaped run a fragment touches, and the text decorations that apply
//! to it, which come from the element that declares them and go to its descendants in flow.

use nexus_css::{text_decoration, ComputedStyle, DecoThicknessC, Rgba, TextDecorationStyle, UnderlineOffsetC, Visibility};
use nexus_layout::{BoxTree, Children, FragKind, Fragment, InlineContent, ItemKind, LayoutBox, Level, Rect, Source};
use nexus_text::{Glyph, MAX_FONT_SIZE};

use crate::build::fade;
use crate::list::{clamp_len, Deco, DecoStyle, DisplayList, Item, PlacedGlyph};

/// At most this many decoration lines on one chain; lines declared further in are left out. Nested elements with
/// many different colors would otherwise give every fragment hundreds of lines.
const MAX_LINES: u16 = 16;

/// A chain of decoration lines: the index of its innermost line in [`Decorations`], `None` without lines.
pub(crate) type Chain = Option<u32>;

/// A decoration line: kind, style, thickness and offset for an underline or overline, and its color.
#[derive(Clone, Copy, PartialEq)]
struct DecoLine {
    kind: Deco,
    style: DecoStyle,
    thickness: f32,
    offset: f32,
    color: Rgba,
}

/// A decoration line and the lines declared further out.
struct Line {
    line: DecoLine,
    outer: Chain,
    /// Number of lines on the chain up to this one.
    len: u16,
}

/// All decoration chains of a display list, sharing their outer parts.
#[derive(Default)]
pub(crate) struct Decorations {
    lines: Vec<Line>,
    /// Reused by [`Decorations::of_box`]: the inline boxes a block is in, innermost first.
    open: Vec<u32>,
}

impl Decorations {
    /// `chain` plus the lines `style` declares, in its color; a line already on the chain with that color is not
    /// added again.
    pub(crate) fn add(&mut self, mut chain: Chain, style: &ComputedStyle) -> Chain {
        let bits = style.reset.text_decoration_line;
        if bits == 0 {
            return chain;
        }
        let color = style.reset.text_decoration_color.resolve(style.inherited.color);
        let fs = style.inherited.font_size.0;
        let thickness = match style.reset.text_decoration_thickness {
            DecoThicknessC::Auto => (fs / 10.0).max(1.0),
            DecoThicknessC::FromFont => (fs / 14.0).max(1.0),
            DecoThicknessC::Lp(l) => (l.px.0 + l.pct.0 / 100.0 * fs).max(1.0),
        };
        let offset = match style.reset.text_underline_offset {
            UnderlineOffsetC::Auto => 0.0,
            UnderlineOffsetC::Lp(l) => l.px.0 + l.pct.0 / 100.0 * fs,
        };
        let style_kind = match style.reset.text_decoration_style {
            TextDecorationStyle::Solid => DecoStyle::Solid,
            TextDecorationStyle::Double => DecoStyle::Double,
            TextDecorationStyle::Dotted => DecoStyle::Dotted,
            TextDecorationStyle::Dashed => DecoStyle::Dashed,
            TextDecorationStyle::Wavy => DecoStyle::Wavy,
        };
        let kinds = [
            (text_decoration::UNDERLINE, Deco::Underline),
            (text_decoration::OVERLINE, Deco::Overline),
            (text_decoration::LINE_THROUGH, Deco::LineThrough),
        ];
        for (bit, kind) in kinds {
            if bits & bit == 0 || self.iter(chain).any(|l| l.line.kind == kind && l.line.color == color) {
                continue;
            }
            let len = chain.and_then(|i| self.lines.get(i as usize)).map_or(0, |l| l.len);
            let Ok(index) = u32::try_from(self.lines.len()) else { break };
            if len >= MAX_LINES {
                break;
            }
            let line = DecoLine { kind, style: style_kind, thickness, offset, color };
            self.lines.push(Line { line, outer: chain, len: len + 1 });
            chain = Some(index);
        }
        chain
    }

    /// The chain of box `b` of `tree` in a box with chain `outer`. Atomic inlines, floats, out-of-flow boxes and
    /// markers get no decorations from outside: theirs start with their own. A block in inline box `inline` (see
    /// [`block_inlines`]) gets the lines of that box and of the inline boxes it is in, outermost first, between
    /// those of `outer` and its own.
    pub(crate) fn of_box(&mut self, outer: Chain, b: &LayoutBox, tree: &BoxTree, inline: Option<u32>) -> Chain {
        if matches!(b.level, Level::Atomic | Level::Float | Level::OutOfFlow | Level::Marker) {
            return self.add(None, &b.style);
        }
        let mut open = std::mem::take(&mut self.open);
        open.clear();
        open.extend(std::iter::successors(inline, |&i| tree.inline_boxes.get(i as usize).and_then(|b| b.parent)));
        let mut chain = outer;
        for &i in open.iter().rev() {
            if let Some(ib) = tree.inline_boxes.get(i as usize) {
                chain = self.add(chain, &ib.style);
            }
        }
        self.open = open;
        self.add(chain, &b.style)
    }

    /// The chain of every inline box (its lines and those of the inline boxes it is in, not of block boxes).
    pub(crate) fn of_inline_boxes(&mut self, tree: &BoxTree) -> Vec<Chain> {
        let mut out: Vec<Chain> = Vec::with_capacity(tree.inline_boxes.len());
        for b in &tree.inline_boxes {
            // Inline boxes are made in tree order: a parent comes before its children.
            let outer = b.parent.and_then(|p| out.get(p as usize)).copied().flatten();
            out.push(self.add(outer, &b.style));
        }
        out
    }

    /// The lines of `chain`, innermost first.
    fn iter(&self, chain: Chain) -> impl Iterator<Item = &Line> + '_ {
        // `outer` always points to an earlier line: the walk ends.
        std::iter::successors(chain.and_then(|i| self.lines.get(i as usize)), |l| {
            l.outer.and_then(|i| self.lines.get(i as usize))
        })
    }
}

/// Per inline formatting context and item: the innermost inline box the item is in (nothing for a context without any).
pub(crate) fn item_boxes(tree: &BoxTree) -> Vec<Vec<Option<u32>>> {
    let any = |ifc: &InlineContent| ifc.carried.is_some() || ifc.items.iter().any(|i| matches!(i.kind, ItemKind::Open(_)));
    tree.inlines.iter().map(|ifc| if any(ifc) { ifc_item_boxes(tree, ifc) } else { Vec::new() }).collect()
}

/// Per item of `ifc`: the innermost inline box the item is in.
pub(crate) fn ifc_item_boxes(tree: &BoxTree, ifc: &InlineContent) -> Vec<Option<u32>> {
    let mut current = ifc.carried;
    ifc.items
        .iter()
        .map(|item| {
            match item.kind {
                ItemKind::Open(b) => current = Some(b),
                ItemKind::Close(b) => current = tree.inline_boxes.get(b as usize).and_then(|b| b.parent),
                _ => {}
            }
            current
        })
        .collect()
}

/// Per box: the innermost inline box it is in, for a block box inside inline content; `None` for other boxes.
/// Such a block splits the inline boxes around it: the inline content before and after it are anonymous blocks
/// beside it, and the one after it carries that box ([`InlineContent::carried`]). Between two blocks the inline
/// boxes have no items and there is no inline content: the next one after a block carries the box it is in.
pub(crate) fn block_inlines(tree: &BoxTree) -> Vec<Option<u32>> {
    let mut out = vec![None; tree.boxes.len()];
    for b in &tree.boxes {
        let Children::Blocks(list) = &b.children else { continue };
        let mut carried = None;
        for &c in list.iter().rev() {
            let cb = tree.get(c);
            match cb.children {
                Children::Inline(i) if cb.source == Source::Anonymous => {
                    carried = tree.inlines.get(i as usize).and_then(|ifc| ifc.carried);
                }
                _ => {
                    if let Some(slot) = out.get_mut(c.0 as usize) {
                        *slot = carried;
                    }
                }
            }
        }
    }
    out
}

/// Builds text items and decorations; holds the decoration chains and buffers reused between fragments.
#[derive(Default)]
pub(crate) struct TextPainter {
    pub(crate) decos: Decorations,
    glyphs: Vec<PlacedGlyph>,
    lines: Vec<DecoLine>,
}

impl TextPainter {
    /// Paints text fragment `f` of `content`, whose owner's content box is `origin`: underlines and overlines, the
    /// text, line-throughs. `chains` are the decorations of the owner (block part) and of the innermost inline box
    /// around the text (inline part); `alpha` is the opacity of the inline boxes around it. Returns the bottom of
    /// the fragment and of what was painted for it.
    pub(crate) fn fragment(
        &mut self,
        list: &mut DisplayList,
        content: &InlineContent,
        origin: Rect,
        f: &Fragment,
        chains: [Chain; 2],
        alpha: f32,
    ) -> f32 {
        let (x, top) = (clamp_len(origin.x + f.x), clamp_len(origin.y + f.y));
        let mut bottom = clamp_len(top + f.height);
        let FragKind::Text { item, ref glyphs, spacing } = f.kind else { return bottom };
        let Some(ItemKind::Text { style, metrics, runs, .. }) = content.items.get(item as usize).map(|i| &i.kind) else {
            return bottom;
        };
        let size = font_size(style.inherited.font_size.0);
        if style.inherited.visibility != Visibility::Visible || size <= 0.0 {
            return bottom;
        }
        let (baseline, ascent) = (clamp_len(top + metrics.ascent), metrics.ascent);
        let deco = |d: &DecoLine| Item::Decoration {
            kind: d.kind,
            style: d.style,
            x,
            width: f.width,
            baseline,
            ascent,
            font_size: size,
            thickness: d.thickness,
            offset: d.offset,
            color: fade(d.color, alpha),
        };
        self.collect(chains);
        for d in self.lines.iter().filter(|d| d.kind != Deco::LineThrough) {
            let n = list.items.len();
            list.push(deco(d));
            if d.kind == Deco::Underline && list.items.len() > n {
                bottom = bottom.max(clamp_len(baseline + d.offset + 2.0 * d.thickness + 1.0));
            }
        }

        let color = fade(style.inherited.color, alpha);
        let all = content.runs.get(runs.start as usize..runs.end as usize).unwrap_or_default();
        // The pen from the fragment's start; each run it touches becomes an item of its own.
        let mut pen = 0.0f32;
        let first = all.partition_point(|r| r.glyphs.end <= glyphs.start);
        for run in &all[first..] {
            let (lo, hi) = (run.glyphs.start.max(glyphs.start), run.glyphs.end.min(glyphs.end));
            if lo >= glyphs.end {
                break;
            }
            let Some(section) = content.glyphs.get(lo as usize..hi as usize) else { continue };
            let width = self.place(&content.text, section, run.rtl, spacing);
            for sh in style.inherited.text_shadow.iter().rev() {
                let (sx, sy, sc) = (clamp_len(x + pen + sh.x.0), clamp_len(baseline + sh.y.0), fade(sh.color, alpha));
                if sh.blur.0 > 0.0 {
                    list.push_text_shadow(sx, sy, run.face, size, sc, sh.blur.0, &self.glyphs);
                } else {
                    list.push_text(sx, sy, run.face, size, sc, &self.glyphs);
                }
            }
            list.push_text(clamp_len(x + pen), baseline, run.face, size, color, &self.glyphs);
            pen = clamp_len(pen + width);
        }

        for d in self.lines.iter().filter(|d| d.kind == Deco::LineThrough) {
            list.push(deco(d));
        }
        bottom
    }

    /// Fills `self.glyphs` with `section` placed from 0, in visual order (reversed for right-to-left); `spacing` is
    /// added after every space. Returns the section's width.
    fn place(&mut self, text: &str, section: &[Glyph], rtl: bool, spacing: f32) -> f32 {
        self.glyphs.clear();
        let mut pen = 0.0f32;
        // The same count as the line layout's for `text-align: justify`.
        let space = |g: &Glyph| {
            matches!(text.get(g.cluster as usize..).and_then(|s| s.chars().next()), Some(' ' | '\u{A0}'))
        };
        let mut step = |g: &Glyph| {
            self.glyphs.push(PlacedGlyph { id: g.id, x: clamp_len(pen + g.x_offset), y: clamp_len(-g.y_offset) });
            let extra = if spacing != 0.0 && space(g) { spacing } else { 0.0 };
            pen = clamp_len(pen + g.advance + extra);
        };
        if rtl {
            section.iter().rev().for_each(&mut step);
        } else {
            section.iter().for_each(&mut step);
        }
        pen
    }

    /// Sets `self.lines` to the lines of `chains`, each chain outermost first, every line once.
    fn collect(&mut self, chains: [Chain; 2]) {
        self.lines.clear();
        for chain in chains {
            let start = self.lines.len();
            self.lines.extend(self.decos.iter(chain).map(|l| l.line));
            self.lines[start..].reverse();
        }
        let mut i = 0;
        while i < self.lines.len() {
            if self.lines[..i].contains(&self.lines[i]) {
                self.lines.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// A usable font size, as in nexus-text: not finite or not positive → 0, at most [`MAX_FONT_SIZE`].
fn font_size(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v.min(MAX_FONT_SIZE) } else { 0.0 }
}


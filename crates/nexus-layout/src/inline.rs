//! Inline layout (CSS 2.1 §9.4.2, §10.8; CSS Text 3): greedy line breaking at UAX #14
//! opportunities, line boxes with `vertical-align`, `text-align` and `text-indent`.
//!
//! Two passes over the items of a formatting context: the first finds where lines end,
//! the second places the pieces of each line. Inline boxes nest on explicit stacks, so
//! any depth of nesting is fine.

use std::ops::Range;

use nexus_css::{ComputedStyle, Float, LineHeightC, OverflowWrap, TextAlign, TextWrap, VerticalAlignC, WhiteSpace, WordBreak};

use crate::block::{edges, floor64, len};
use crate::float::Exclusions;
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::{BoxId, BoxTree, FragKind, Fragment, InlineBox, InlineContent, InlineItem, ItemKind, Level, LineBox, LineMetrics};

/// A place in the inline content: item `item`, byte `byte` of the text.
#[derive(Clone, Copy, Debug)]
struct Pos {
    item: u32,
    byte: u32,
}

/// The items of one line: from `start` up to `end`. A text item that `end` falls inside
/// continues on the next line; empty items at `end` start the next line.
#[derive(Clone, Copy)]
struct Span {
    start: Pos,
    end: Pos,
    /// Ends with a forced break.
    forced: bool,
    /// Ends at a soft hyphen, which shows a hyphen at the end of the line.
    shy: bool,
}

impl Layouter<'_> {
    /// Lays out inline content `ifc` of box `container` in a width of `avail_w`; `cb_h` is
    /// the definite height percentages of its atomic inlines refer to. Returns its height.
    /// Lines and fragments are relative to the container's content box.
    pub(crate) fn layout_inline(&mut self, ifc: u32, container: BoxId, avail_w: f32, cb_h: Option<f32>) -> f32 {
        // `text-wrap: balance`: lines of about the same width, without changing the line count.
        let (text_wrap, clamp, align, ws, indent) = {
            let s = &self.tree.get(container).style;
            (s.inherited.text_wrap, s.reset.line_clamp, s.inherited.text_align, s.inherited.white_space, s.inherited.text_indent)
        };
        let first_line = self.tree.inlines[ifc as usize].first_line;
        if text_wrap == TextWrap::Balance
            && clamp == 0
            && matches!(align, TextAlign::Start | TextAlign::Left | TextAlign::Justify)
            && let Some(w) = balanced_width(&self.tree.inlines[ifc as usize], &self.tree.inline_boxes, ws, avail_w, if first_line { len(indent, avail_w) } else { 0.0 })
        {
            return self.layout_inline_at(ifc, container, w, cb_h);
        }
        self.layout_inline_at(ifc, container, avail_w, cb_h)
    }

    fn layout_inline_at(&mut self, ifc: u32, container: BoxId, avail_w: f32, cb_h: Option<f32>) -> f32 {
        let i = ifc as usize;
        // An ellipsis of an earlier layout is not content.
        let counts = {
            let c = &self.tree.inlines[i];
            c.ellipsis.as_ref().map(|e| e.counts).or_else(|| c.hyphen.as_ref().map(|h| h.counts))
        };
        if let Some(counts) = counts {
            let c = &mut self.tree.inlines[i];
            c.items.truncate(counts.0);
            c.runs.truncate(counts.1);
            c.glyphs.truncate(counts.2);
        }
        // Line breaking needs the sizes of atomic inlines: lay them out first.
        let ids: Vec<BoxId> = self.tree.inlines[i]
            .items
            .iter()
            .filter_map(|item| match item.kind {
                ItemKind::Atomic(id) | ItemKind::Float(id) | ItemKind::OutOfFlow(id) => Some(id),
                _ => None,
            })
            .collect();
        let sizes: Vec<[f32; 3]> = ids
            .iter()
            .map(|&id| {
                let (w, h, baseline) = self.layout_atomic(id, avail_w, cb_h);
                [w, h, baseline]
            })
            .collect();

        let tree: &BoxTree = self.tree;
        let content = &tree.inlines[i];
        let style = &tree.get(container).style.inherited;
        let indent = if content.first_line { len(style.text_indent, avail_w) } else { 0.0 };
        let mut spare = Exclusions::new();
        let ex = self.bfcs.last_mut().unwrap_or(&mut spare);
        let mut b = Builder::new(tree, content, &sizes, avail_w, indent, style.text_align);
        b.carry = tree.chain(content.carried);
        let mut live = Live {
            b,
            ex,
            at: self.at,
            width: avail_w,
            lh: content.strut.line_height,
            tree,
            ids: &ids,
            sizes: &sizes,
            cur: (0.0, avail_w),
            lines: 0,
            deferred: Vec::new(),
            floats: Vec::new(),
        };
        break_lines_with(content, &tree.inline_boxes, style.white_space, avail_w, indent, &sizes, &mut live);
        let Live { b, floats, .. } = live;
        let Builder { lines, frags, placed, y, .. } = b;

        let clamp = self.tree.get(container).style.reset.line_clamp as usize;
        let content = &mut self.tree.inlines[i];
        content.lines = lines;
        content.frags = frags;
        ellipsize(content, avail_w);
        let mut y = y;
        if clamp > 0 {
            if let Some(bottom) = clamp_lines(content, avail_w, clamp) {
                y = bottom;
            }
        }
        for (id, x, top) in placed.into_iter().chain(floats) {
            let g = &mut self.tree.get_mut(id).geo;
            g.x = x;
            g.y = top;
        }
        y
    }
}

/// Where the lines of a formatting context go: the breaker asks it for the width of each line and tells it about
/// the lines and floats it finds, so that lines can be built, and floats placed, while the breaking goes on.
trait LineSource {
    /// Whether floats are out of line (placed by the source) instead of inline blocks.
    fn floats_out(&self) -> bool;
    /// The width of the line that starts now.
    fn width(&mut self) -> f32;
    /// Float number `atom` is anchored here; `top`: nothing is on the current line yet. The new width of the
    /// current line, if the float changes it.
    fn float(&mut self, atom: usize, top: bool) -> Option<f32>;
    /// The empty current line does not fit its content: moves it below the next float that narrows it. The new
    /// width, or `None` when no float is in the way.
    fn move_down(&mut self) -> Option<f32>;
    /// A line has ended (`last`: the content has). The width of the next line.
    fn line(&mut self, span: &Span, last: bool) -> f32;
}

/// Lines of one fixed width, floats as inline blocks (min- and max-content sizes).
struct Fixed(f32);

impl LineSource for Fixed {
    fn floats_out(&self) -> bool {
        false
    }
    fn width(&mut self) -> f32 {
        self.0
    }
    fn float(&mut self, _: usize, _: bool) -> Option<f32> {
        None
    }
    fn move_down(&mut self) -> Option<f32> {
        None
    }
    fn line(&mut self, _: &Span, _: bool) -> f32 {
        self.0
    }
}

/// Builds the lines as the breaker finds them and places the floats, in the exclusion space of the formatting
/// context the content is in.
struct Live<'a, 'e> {
    b: Builder<'a>,
    ex: &'e mut Exclusions,
    /// The content box of the container, in the coordinates of the formatting context.
    at: (f32, f32),
    width: f32,
    /// The height lines are probed with.
    lh: f32,
    tree: &'a BoxTree,
    /// The atomic, float and out-of-flow boxes of the content, in order.
    ids: &'a [BoxId],
    sizes: &'a [[f32; 3]],
    /// Offset and width of the line being broken, relative to the container's content box.
    cur: (f32, f32),
    lines: usize,
    /// Floats that wait for the end of their line.
    deferred: Vec<usize>,
    /// Border box positions of the floats, relative to the container's content box.
    floats: Vec<(BoxId, f32, f32)>,
}

impl Live<'_, '_> {
    /// Offset and width of a line at the current `y`; the width.
    fn room(&mut self) -> f32 {
        let (l, r) = self.ex.free(self.at.1 + self.b.y, self.lh, self.at.0, self.at.0 + self.width);
        self.cur = (l - self.at.0, r - l);
        r - l
    }

    /// Places float `atom` at `y` (formatting context coordinates) or below.
    fn place(&mut self, atom: usize, y: f32) {
        let Some(&id) = self.ids.get(atom) else { return };
        let [w, h, _] = self.sizes.get(atom).copied().unwrap_or_default();
        let b = self.tree.get(id);
        let m = b.geo.margin;
        let side = match b.style.reset.float {
            Float::Right => Float::Right,
            _ => Float::Left,
        };
        // A float that clears sits below the floats it clears.
        let below = self.ex.clear_y(b.style.reset.clear);
        let y = if below.is_finite() { y.max(below) } else { y };
        let (x, y) = self.ex.place(side, w, h, y, self.at.0, self.at.0 + self.width);
        self.floats.push((id, clamp_len(x + m[3] - self.at.0), clamp_len(y + m[0] - self.at.1)));
    }
}

impl LineSource for Live<'_, '_> {
    fn floats_out(&self) -> bool {
        true
    }

    fn width(&mut self) -> f32 {
        self.room()
    }

    fn float(&mut self, atom: usize, top: bool) -> Option<f32> {
        if !top {
            self.deferred.push(atom);
            return None;
        }
        self.place(atom, self.at.1 + self.b.y);
        Some(self.room())
    }

    fn move_down(&mut self) -> Option<f32> {
        let y = self.at.1 + self.b.y;
        match self.ex.next_bottom(y, self.lh) {
            Some(bottom) if bottom > y => {
                self.b.y = clamp_len(bottom - self.at.1);
                Some(self.room())
            }
            _ => None,
        }
    }

    fn line(&mut self, span: &Span, last: bool) -> f32 {
        self.b.off = self.cur.0;
        self.b.width = self.cur.1;
        self.b.line(span, self.lines == 0, last);
        self.lines += 1;
        // Floats met in the middle of the line start below it.
        for atom in std::mem::take(&mut self.deferred) {
            self.place(atom, self.at.1 + self.b.y);
        }
        self.room()
    }
}

/// The narrowest width that keeps the line count of `avail` (`text-wrap: balance`); `None` for short or long
/// content and for content with atomic boxes, which need their own layout.
fn balanced_width(content: &InlineContent, boxes: &[InlineBox], ws: WhiteSpace, avail: f32, indent: f32) -> Option<f32> {
    let atomic = content.items.iter().any(|i| matches!(i.kind, ItemKind::Atomic(_) | ItemKind::Float(_) | ItemKind::OutOfFlow(_)));
    if atomic || content.text.chars().count() > 300 {
        return None;
    }
    let count = |w: f32| break_lines(content, boxes, ws, w, avail, indent, &[]).lines;
    let n = count(avail);
    if !(2..=6).contains(&n) {
        return None;
    }
    let (mut lo, mut hi) = (0.0f32, avail);
    for _ in 0..14 {
        let mid = (lo + hi) / 2.0;
        if count(mid) <= n {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(hi)
}

/// Cuts the only line of `content` to `avail` px and ends it with the ellipsis if it is wider (`text-overflow`).
fn ellipsize(content: &mut InlineContent, avail: f32) {
    if content.lines.len() == 1 {
        ellipsize_line(content, 0, avail, false);
    }
}

/// Keeps the first `count` lines of `content` and ends the last one with the ellipsis (`line-clamp`).
/// Returns the bottom of the last kept line.
fn clamp_lines(content: &mut InlineContent, avail: f32, count: usize) -> Option<f32> {
    if count == 0 || content.lines.len() <= count {
        return None;
    }
    content.lines.truncate(count);
    ellipsize_line(content, count - 1, avail, true);
    let line = &content.lines[count - 1];
    Some(line.y + line.height)
}

/// Cuts line `index` to `avail` px and ends it with the ellipsis; with `always`, also when the line fits.
fn ellipsize_line(content: &mut InlineContent, index: usize, avail: f32, always: bool) -> bool {
    let Some(e) = content.ellipsis.clone() else { return false };
    let line = content.lines[index].clone();
    // Each text fragment is rounded up to 1/64 px, the width a box shrinks to is not: that much
    // may stick out without anything being too long.
    let texts = content.frags[line.frags.start as usize..line.frags.end as usize]
        .iter()
        .filter(|f| matches!(f.kind, FragKind::Text { .. }))
        .count();
    if !always && line.x + line.width <= avail + SLACK + texts as f32 / 64.0 {
        return false;
    }
    let limit = (avail - e.width).max(0.0);
    let start = line.frags.start as usize;
    let mut kept: Vec<Fragment> = content.frags[..start].to_vec();
    let mut end_x = line.x;
    for f in &content.frags[start..line.frags.end as usize] {
        if f.x >= limit {
            break;
        }
        let mut f = f.clone();
        let right = f.x + f.width;
        if right > limit {
            match &mut f.kind {
                FragKind::Text { glyphs, .. } => {
                    let (mut x, mut n) = (f.x, glyphs.start);
                    while n < glyphs.end {
                        let adv = content.glyphs.get(n as usize).map_or(0.0, |g| g.advance);
                        if x + adv > limit {
                            break;
                        }
                        x += adv;
                        n += 1;
                    }
                    if n == glyphs.start {
                        break;
                    }
                    glyphs.end = n;
                    f.width = x - f.x;
                }
                // The box of an inline element comes before its content, which is still to be cut.
                FragKind::Box { end, .. } => {
                    f.width = (limit - f.x).max(0.0);
                    *end = false;
                    end_x = limit;
                    kept.push(f);
                    continue;
                }
                FragKind::Atomic(_) => break,
            }
            end_x = f.x + f.width;
            kept.push(f);
            break;
        }
        end_x = right;
        kept.push(f);
    }
    // The ellipsis as an item of its own after the text.
    let first = content.glyphs.len() as u32;
    content.glyphs.extend(e.glyphs.iter().copied());
    let mut run = e.run.clone();
    run.glyphs = first..content.glyphs.len() as u32;
    let r = content.runs.len() as u32;
    content.runs.push(run);
    let at = content.text.len() as u32;
    content.items.push(InlineItem {
        kind: ItemKind::Text { style: e.style.clone(), metrics: e.metrics, runs: r..r + 1 },
        start: at,
        end: at,
    });
    kept.push(Fragment {
        kind: FragKind::Text { item: content.items.len() as u32 - 1, glyphs: first..content.glyphs.len() as u32, spacing: 0.0 },
        x: end_x,
        y: line.baseline - e.metrics.ascent,
        width: e.width,
        height: e.metrics.ascent + e.metrics.descent,
    });
    content.lines[index].frags = start as u32..kept.len() as u32;
    content.lines[index].width = end_x - line.x + e.width;
    content.frags = kept;
    true
}

/// Whether text with this `white-space` may wrap after a character.
fn wraps(ws: WhiteSpace) -> bool {
    !matches!(ws, WhiteSpace::Nowrap | WhiteSpace::Pre)
}

/// Whether spaces with this `white-space` go at the end of a line (CSS Text 3 §4.1.3).
fn hangs(ws: WhiteSpace) -> bool {
    matches!(ws, WhiteSpace::Normal | WhiteSpace::Nowrap | WhiteSpace::PreLine | WhiteSpace::PreWrap)
}

/// Rounds up to 1/64 px, like Blink's text widths.
fn ceil64(v: f32) -> f32 {
    (v * 64.0).ceil() / 64.0
}

/// Indices into [`InlineContent::glyphs`] of the glyphs of a text item.
fn glyph_range(ifc: &InlineContent, runs: &Range<u32>) -> Range<usize> {
    if runs.start >= runs.end {
        return 0..0;
    }
    match (ifc.runs.get(runs.start as usize), ifc.runs.get(runs.end as usize - 1)) {
        (Some(first), Some(last)) => first.glyphs.start as usize..last.glyphs.end as usize,
        _ => 0..0,
    }
}

/// Indices of the glyphs of a text item whose clusters lie in `lo..hi`.
fn glyphs_in(ifc: &InlineContent, runs: &Range<u32>, lo: u32, hi: u32) -> Range<usize> {
    let all = glyph_range(ifc, runs);
    let slice = &ifc.glyphs[all.clone()];
    let a = all.start + slice.partition_point(|g| g.cluster < lo);
    let b = all.start + slice.partition_point(|g| g.cluster < hi);
    a..b.max(a)
}

/// Margin, border and padding on the left (start) or right (end) side of an inline box.
fn side_edges(style: &ComputedStyle, cb_w: f32, right: bool) -> [f32; 3] {
    let e = edges(style, cb_w);
    let s = if right { 1 } else { 3 };
    [e.margin[s].unwrap_or(0.0), e.border[s], e.padding[s]]
}

/// Space above and below the baseline of an inline box with metrics `m`: the content
/// area plus half the leading, split like Blink.
pub(crate) fn half_leading(m: &LineMetrics) -> (f32, f32) {
    let leading = m.line_height - (m.ascent + m.descent);
    let top = (leading / 2.0).floor();
    (m.ascent + top, m.descent + leading - top)
}

/// The baseline of a box relative to its parent's (down is positive), for every
/// `vertical-align` but `top` and `bottom`. `above`/`below` extend from the box's own
/// baseline; `own_lh` is its `line-height`.
pub(crate) fn baseline_shift(va: VerticalAlignC, above: f32, below: f32, own_lh: f32, parent: &LineMetrics) -> f32 {
    match va {
        VerticalAlignC::Baseline | VerticalAlignC::Top | VerticalAlignC::Bottom => 0.0,
        VerticalAlignC::Sub => floor64(parent.font_size / 5.0 + 1.0),
        VerticalAlignC::Super => -floor64(parent.font_size / 3.0 + 1.0),
        VerticalAlignC::TextTop => above - parent.ascent,
        VerticalAlignC::TextBottom => parent.descent - below,
        VerticalAlignC::Middle => {
            let half = (above - below) / 2.0;
            (half * 64.0).trunc() / 64.0 - (parent.x_height / 2.0 * 64.0).round() / 64.0
        }
        VerticalAlignC::Lp(lp) => -clamp_len(lp.resolve(own_lh)),
    }
}

/// `line-height` of an atomic box, for percentages of `vertical-align` (`normal` taken
/// as 1.2).
fn own_line_height(style: &ComputedStyle) -> f32 {
    let s = &style.inherited;
    let size = s.font_size.0;
    clamp_len(match s.line_height {
        LineHeightC::Normal => size * 1.2,
        LineHeightC::Number(n) => n.0 * size,
        LineHeightC::Px(v) => v.0,
    })
}

/// Lines found by [`break_lines`].
pub(crate) struct Breaks {
    /// Width of the widest line without its hanging spaces, the first line with its indent.
    pub(crate) widest: f32,
    /// Number of lines.
    pub(crate) lines: usize,
}

/// Greedy line breaking: the lines of `ifc` in a width of `avail` (the first one
/// `indent` narrower). Breaks at UAX #14 opportunities whose character before allows
/// wrapping, and at forced breaks. `boxes` are the tree's inline boxes; percentage edges
/// of inline boxes are of `cb_w`; the margin box widths of atomic inlines are in `sizes`.
/// Linear in the length of the content. With `avail` 0 the widest line is the min-content
/// width, with an endless `avail` the max-content width.
pub(crate) fn break_lines(
    ifc: &InlineContent,
    boxes: &[InlineBox],
    base_ws: WhiteSpace,
    avail: f32,
    cb_w: f32,
    indent: f32,
    sizes: &[[f32; 3]],
) -> Breaks {
    break_lines_with(ifc, boxes, base_ws, cb_w, indent, sizes, &mut Fixed(avail))
}

/// [`break_lines`] with lines of any width: `src` tells the width of each line and builds them as they end.
fn break_lines_with(
    ifc: &InlineContent,
    boxes: &[InlineBox],
    base_ws: WhiteSpace,
    cb_w: f32,
    indent: f32,
    sizes: &[[f32; 3]],
    src: &mut dyn LineSource,
) -> Breaks {
    let text = ifc.text.as_bytes();
    let mut opps = Vec::new();
    nexus_text::break_opportunities(&ifc.text, &mut opps);
    let start = Pos { item: 0, byte: 0 };
    let avail = src.width();
    let mut b = Breaker {
        src,
        items: ifc.items.len() as u32,
        text_len: text.len() as u32,
        spans: Vec::new(),
        avail,
        indent,
        start,
        cand: start,
        line_w: 0.0,
        line_hang: 0.0,
        empty: true,
        seg_w: 0.0,
        seg_hang: 0.0,
        seg_glyphs: Vec::new(),
        break_word: false,
        shy_w: ifc.hyphen.as_ref().map_or(0.0, |h| h.width),
        cand_shy: false,
        widest: 0.0,
    };
    let mut next = 0usize;
    // The innermost inline box open around the current item, and its white space.
    let mut open = ifc.carried;
    let ws = |open: Option<u32>| open.and_then(|o| boxes.get(o as usize)).map_or(base_ws, |o| o.style.inherited.white_space);
    let base_tw = ifc
        .items
        .iter()
        .find_map(|i| match &i.kind {
            ItemKind::Text { style, .. } => Some(style.inherited.text_wrap),
            _ => None,
        })
        .unwrap_or(TextWrap::Wrap);
    let tw = |open: Option<u32>| open.and_then(|o| boxes.get(o as usize)).map_or(base_tw, |o| o.style.inherited.text_wrap);
    // An opportunity at the end of the previous item; it is taken before the next item
    // that is not the end of an inline box (those stay on the line).
    let mut pending: Option<u32> = None;
    let mut forced: Option<u32> = None;
    let mut atom = 0usize;
    for (k, item) in ifc.items.iter().enumerate() {
        let k = k as u32;
        let close = matches!(item.kind, ItemKind::Close(_)) && item.start == item.end;
        if !close {
            if let Some(p) = forced.take() {
                b.forced(Pos { item: k, byte: p });
            }
            if let Some(p) = pending.take() {
                b.opportunity(Pos { item: k, byte: p }, false);
            }
        }
        match &item.kind {
            ItemKind::Text { style, runs, .. } => {
                let w = style.inherited.white_space;
                let (wrap, hang) = (wraps(w) && style.inherited.text_wrap != TextWrap::Nowrap, hangs(w));
                let break_all = style.inherited.word_break == WordBreak::BreakAll;
                b.break_word = matches!(style.inherited.overflow_wrap, OverflowWrap::BreakWord | OverflowWrap::Anywhere);
                let mut last = item.start;
                for g in &ifc.glyphs[glyph_range(ifc, runs)] {
                    while let Some(&(p, _)) = opps.get(next) {
                        if p > g.cluster {
                            break;
                        }
                        next += 1;
                        if wrap && p > item.start {
                            // `hyphens: none` has no break at a soft hyphen; `manual` and `auto` do.
                            let shy = ifc.text[..g.cluster as usize].ends_with('\u{AD}');
                            if !shy || style.inherited.hyphens != nexus_css::Hyphens::None {
                                b.opportunity(Pos { item: k, byte: g.cluster }, shy);
                            }
                        }
                    }
                    // `word-break: break-all`: every character boundary may end
                    // the line (not before a space).
                    if wrap && break_all && g.cluster > last && text.get(g.cluster as usize) != Some(&b' ') {
                        b.opportunity(Pos { item: k, byte: g.cluster }, false);
                    }
                    last = g.cluster;
                    b.seg_w += g.advance;
                    b.seg_glyphs.push((Pos { item: k, byte: g.cluster }, g.advance));
                    b.seg_hang = if hang && text.get(g.cluster as usize) == Some(&b' ') { b.seg_hang + g.advance } else { 0.0 };
                }
                while let Some(&(p, _)) = opps.get(next) {
                    if p > item.end {
                        break;
                    }
                    next += 1;
                    if wrap && p > item.start {
                        pending = Some(item.end);
                    }
                }
            }
            ItemKind::Atomic(_) | ItemKind::Float(_) => {
                if matches!(item.kind, ItemKind::Float(_)) && b.src.floats_out() {
                    // Out of the line: it narrows the lines beside it, not this one.
                    let top = b.line_w == 0.0 && b.seg_w == 0.0;
                    if let Some(w) = b.src.float(atom, top) {
                        b.avail = w;
                    }
                } else {
                    b.seg_w += sizes.get(atom).map_or(0.0, |s| s[0]);
                    b.seg_hang = 0.0;
                }
                atom += 1;
                let wrap = wraps(ws(open)) && tw(open) != TextWrap::Nowrap;
                while let Some(&(p, _)) = opps.get(next) {
                    if p > item.end {
                        break;
                    }
                    next += 1;
                    if wrap && p > item.start {
                        pending = Some(item.end);
                    }
                }
            }
            ItemKind::OutOfFlow(_) => atom += 1,
            ItemKind::Open(o) => {
                open = Some(*o);
                if let Some(o) = boxes.get(*o as usize) {
                    b.seg_w += side_edges(&o.style, cb_w, false).iter().sum::<f32>();
                }
            }
            ItemKind::Close(o) => {
                let o = boxes.get(*o as usize);
                open = o.and_then(|o| o.parent);
                if let Some(o) = o {
                    b.seg_w += side_edges(&o.style, cb_w, true).iter().sum::<f32>();
                }
            }
            ItemKind::Break(_) => {
                while opps.get(next).is_some_and(|&(p, _)| p <= item.end) {
                    next += 1;
                }
                pending = None;
                forced = Some(item.end);
            }
        }
    }
    let end = Pos { item: ifc.items.len() as u32, byte: text.len() as u32 };
    if let Some(p) = forced {
        b.forced(Pos { item: end.item, byte: p });
    }
    b.opportunity(end, false);
    if b.start.item < end.item {
        b.push(end, false);
    }
    Breaks { widest: b.widest, lines: b.spans.len() }
}

/// How far content may stick out of a line and still fit: widths are sums of floats, and
/// a shrink-to-fit width computed by one breaking must hold the same content when it is
/// broken again, whatever the rounding. Half of Blink's layout unit (1/64 px).
const SLACK: f32 = 1.0 / 128.0;

/// State of the line breaker. Content since the last opportunity is the segment; it
/// goes on the current line if it fits (its hanging spaces need not), else it starts the
/// next one. A line takes at least one segment, so breaking always moves on.
struct Breaker<'s> {
    src: &'s mut dyn LineSource,
    /// Number of items and bytes of the content.
    items: u32,
    text_len: u32,
    spans: Vec<Span>,
    avail: f32,
    indent: f32,
    start: Pos,
    /// End of the content on the current line.
    cand: Pos,
    line_w: f32,
    /// Width of the hanging spaces at the end of the current line.
    line_hang: f32,
    empty: bool,
    seg_w: f32,
    seg_hang: f32,
    /// The glyphs since the last opportunity, with their start and advance, so a segment wider than a line
    /// can be split for `overflow-wrap: break-word`.
    seg_glyphs: Vec<(Pos, f32)>,
    /// Whether the current text allows a break inside a word that does not fit.
    break_word: bool,
    /// Width of the hyphen a line ending at a soft hyphen shows.
    shy_w: f32,
    /// The current break candidate ends at a soft hyphen.
    cand_shy: bool,
    widest: f32,
}

impl Breaker<'_> {
    fn room(&self) -> f32 {
        if self.spans.is_empty() { self.avail - self.indent } else { self.avail }
    }

    /// Ends the current line at `end`.
    fn push(&mut self, end: Pos, forced: bool) {
        let indent = if self.spans.is_empty() { self.indent } else { 0.0 };
        let hyphen = if self.cand_shy { self.shy_w } else { 0.0 };
        self.widest = self.widest.max(self.line_w - self.line_hang + indent + hyphen);
        let span = Span { start: self.start, end, forced, shy: self.cand_shy && !forced };
        self.spans.push(span);
        self.start = end;
        self.line_w = 0.0;
        self.line_hang = 0.0;
        let last = end.item >= self.items && end.byte >= self.text_len;
        self.avail = self.src.line(&span, last);
    }

    /// The line may end at `at` (`shy`: at a soft hyphen, which shows a hyphen): the segment before it goes on
    /// this line or the next.
    fn opportunity(&mut self, at: Pos, shy: bool) {
        if at.byte <= self.cand.byte {
            return;
        }
        let width = self.seg_w - self.seg_hang;
        let hyphen = if shy { self.shy_w } else { 0.0 };
        if !self.empty && width > 0.0 && self.line_w + width + hyphen > self.room() + SLACK {
            self.push(self.cand, false);
        }
        // A line without content that is too narrow for the segment moves below the floats that narrow it.
        while self.line_w == 0.0 && width > self.room() + SLACK {
            let Some(w) = self.src.move_down() else { break };
            self.avail = w;
        }
        // A word that is wider than a whole line may break inside (`overflow-wrap: break-word`).
        if self.break_word && self.seg_w > self.room() + SLACK {
            self.split();
        }
        // A segment of nothing but hanging spaces adds to the spaces before it.
        self.line_hang = if self.seg_w == self.seg_hang { self.line_hang + self.seg_hang } else { self.seg_hang };
        self.line_w += self.seg_w;
        self.empty = false;
        self.seg_w = 0.0;
        self.seg_hang = 0.0;
        self.seg_glyphs.clear();
        self.cand = at;
        self.cand_shy = shy;
    }

    /// Splits the current segment at the glyph boundaries that fit: each line takes as many glyphs as its room
    /// holds, the rest stays the segment. Does nothing when an atomic box inflates the segment's width.
    fn split(&mut self) {
        let glyphs = std::mem::take(&mut self.seg_glyphs);
        let total: f32 = glyphs.iter().map(|g| g.1).sum();
        if (total - self.seg_w).abs() > 0.01 {
            self.seg_glyphs = glyphs;
            return;
        }
        let (mut acc, mut line) = (0.0f32, Vec::new());
        for (pos, advance) in glyphs {
            if acc > 0.0 && acc + advance > self.room() + SLACK {
                self.line_w = acc;
                self.line_hang = 0.0;
                self.empty = false;
                self.push(pos, false);
                acc = 0.0;
                line.clear();
            }
            acc += advance;
            line.push((pos, advance));
        }
        self.seg_w = acc;
        self.seg_hang = 0.0;
        self.seg_glyphs = line;
    }

    /// The line ends at `at`.
    fn forced(&mut self, at: Pos) {
        self.opportunity(at, false);
        self.push(at, true);
        self.cand = at;
        self.cand_shy = false;
        self.empty = true;
    }
}

/// Layout data of a fragment of the current line, applied when the line is done.
struct Side {
    /// The box whose baseline `rel_y` is relative to: 0 is the line's root box, others
    /// are boxes with `vertical-align: top` or `bottom`.
    anchor: u32,
    rel_y: f32,
    /// Spaces before the fragment and inside it, for `text-align: justify`.
    before: u32,
    inside: u32,
}

/// An inline box open on the current line.
#[derive(Clone, Copy)]
struct OpenBox {
    /// Index into [`BoxTree::inline_boxes`].
    b: u32,
    /// Its fragment; `None` for a culled box continuing from the line before, until it
    /// ends on this line.
    frag: Option<u32>,
    anchor: u32,
    /// Its baseline relative to the anchor's.
    base: f32,
    m: LineMetrics,
    spaces: u32,
}

/// Extent of the boxes aligned with the line's root box, or with a box with
/// `vertical-align: top` (`bottom: false`) or `bottom`, around that box's baseline.
#[derive(Clone, Copy)]
struct Anchor {
    bottom: bool,
    above: f32,
    below: f32,
}

/// Places the lines of one formatting context.
struct Builder<'a> {
    tree: &'a BoxTree,
    ifc: &'a InlineContent,
    sizes: &'a [[f32; 3]],
    cb_w: f32,
    /// Offset and width of the line being built, from the content box of the container.
    off: f32,
    width: f32,
    indent: f32,
    align: TextAlign,
    lines: Vec<LineBox>,
    frags: Vec<Fragment>,
    /// Border box positions of atomic and out-of-flow boxes.
    placed: Vec<(BoxId, f32, f32)>,
    y: f32,
    atom: usize,
    /// Inline boxes that continue from the previous line, outermost first.
    carry: Vec<u32>,
    /// How many of the boxes at the bottom of `boxes` continue from the previous line.
    carried: usize,
    // The current line.
    f0: usize,
    side: Vec<Side>,
    boxes: Vec<OpenBox>,
    anchors: Vec<Anchor>,
    x: f32,
    spaces: u32,
    /// Holds something that makes it a line (CSS 2.1 §9.4.2).
    content: bool,
    atomics: Vec<(BoxId, u32)>,
    oofs: Vec<(BoxId, f32, u32)>,
}

impl<'a> Builder<'a> {
    fn new(
        tree: &'a BoxTree,
        ifc: &'a InlineContent,
        sizes: &'a [[f32; 3]],
        cb_w: f32,
        indent: f32,
        align: TextAlign,
    ) -> Builder<'a> {
        Builder {
            tree,
            ifc,
            sizes,
            cb_w,
            off: 0.0,
            width: cb_w,
            indent,
            align,
            lines: Vec::new(),
            frags: Vec::new(),
            placed: Vec::new(),
            y: 0.0,
            atom: 0,
            carry: Vec::new(),
            carried: 0,
            f0: 0,
            side: Vec::new(),
            boxes: Vec::new(),
            anchors: Vec::new(),
            x: 0.0,
            spaces: 0,
            content: false,
            atomics: Vec::new(),
            oofs: Vec::new(),
        }
    }

    fn line(&mut self, span: &Span, first: bool, last: bool) {
        self.f0 = self.frags.len();
        self.side.clear();
        self.boxes.clear();
        self.atomics.clear();
        self.oofs.clear();
        let (above, below) = half_leading(&self.ifc.strut);
        self.anchors.clear();
        self.anchors.push(Anchor { bottom: false, above, below });
        self.x = 0.0;
        self.spaces = 0;
        self.content = false;

        for b in std::mem::take(&mut self.carry) {
            self.open(b, false);
        }
        self.carried = self.boxes.len();
        let ifc = self.ifc;
        let items = &ifc.items;
        let end = if items.get(span.end.item as usize).is_some_and(|i| i.start < span.end.byte) {
            span.end.item + 1
        } else {
            span.end.item
        };
        let cut = self.trailing_spaces(span, end);
        for k in span.start.item..end {
            let item = &items[k as usize];
            let lo = item.start.max(span.start.byte);
            let hi = item.end.min(span.end.byte).min(cut);
            match &item.kind {
                ItemKind::Text { metrics, runs, .. } => self.text(k, metrics, runs, lo, hi),
                ItemKind::Open(b) => self.open(*b, true),
                ItemKind::Close(_) => self.close(true),
                ItemKind::Atomic(id) => self.atomic(*id),
                // Placed by the line source.
                ItemKind::Float(_) => self.atom += 1,
                ItemKind::OutOfFlow(id) => {
                    self.atom += 1;
                    self.oofs.push((*id, self.x, self.spaces));
                }
                ItemKind::Break(_) => self.content = true,
            }
        }
        // Boxes that go on to the next line end at the end of this one.
        // A line that breaks at a soft hyphen shows the hyphen.
        let hyphen = self.ifc.hyphen.clone();
        if span.shy && self.content && let Some(h) = &hyphen {
            let frag = Fragment {
                kind: FragKind::Text { item: h.item, glyphs: h.glyphs.clone(), spacing: 0.0 },
                x: self.x,
                y: 0.0,
                width: h.width,
                height: clamp_len(h.metrics.ascent + h.metrics.descent),
            };
            self.push(frag, Side { anchor: 0, rel_y: -h.metrics.ascent, before: self.spaces, inside: 0 });
            self.x = clamp_len(self.x + h.width);
        }
        let through = self.carried.checked_sub(1).and_then(|i| self.boxes.get(i)).map(|b| b.b);
        for b in std::mem::take(&mut self.boxes) {
            self.end_box(&b);
            self.carry.push(b.b);
        }
        self.finish(span, first, last, through);
    }

    /// Start of the spaces at the end of the line that are removed (CSS Text 3 §4.1.3;
    /// preserved spaces of `pre-wrap` too).
    fn trailing_spaces(&self, span: &Span, end: u32) -> u32 {
        let text = self.ifc.text.as_bytes();
        let mut cut = span.end.byte;
        for k in (span.start.item..end).rev() {
            let item = &self.ifc.items[k as usize];
            match &item.kind {
                ItemKind::Text { style, runs, .. } => {
                    if !hangs(style.inherited.white_space) {
                        return cut;
                    }
                    let lo = item.start.max(span.start.byte);
                    let hi = item.end.min(span.end.byte);
                    for g in self.ifc.glyphs[glyphs_in(self.ifc, runs, lo, hi)].iter().rev() {
                        if text.get(g.cluster as usize) != Some(&b' ') {
                            return cut;
                        }
                        cut = g.cluster;
                    }
                }
                ItemKind::Atomic(_) | ItemKind::Float(_) => return cut,
                _ => {}
            }
        }
        cut
    }

    fn push(&mut self, frag: Fragment, side: Side) -> u32 {
        self.frags.push(frag);
        self.side.push(side);
        self.frags.len() as u32 - 1
    }

    /// Anchor and baseline of the innermost open box (or the root box).
    fn parent(&self) -> (u32, f32, LineMetrics) {
        self.boxes.last().map_or((0, 0.0, self.ifc.strut), |b| (b.anchor, b.base, b.m))
    }

    /// Aligns a box extending `above`/`below` its baseline in its parent; returns its
    /// anchor and its baseline relative to the anchor's.
    fn align(&mut self, va: VerticalAlignC, above: f32, below: f32, own_lh: f32) -> (u32, f32) {
        if matches!(va, VerticalAlignC::Top | VerticalAlignC::Bottom) {
            self.anchors.push(Anchor { bottom: matches!(va, VerticalAlignC::Bottom), above, below });
            return (self.anchors.len() as u32 - 1, 0.0);
        }
        let (anchor, parent_base, pm) = self.parent();
        let base = clamp_len(parent_base + baseline_shift(va, above, below, own_lh, &pm));
        if let Some(a) = self.anchors.get_mut(anchor as usize) {
            a.above = a.above.max(above - base);
            a.below = a.below.max(below + base);
        }
        (anchor, base)
    }

    fn text(&mut self, k: u32, m: &LineMetrics, runs: &Range<u32>, lo: u32, hi: u32) {
        let range = glyphs_in(self.ifc, runs, lo, hi);
        if range.is_empty() {
            return;
        }
        let ifc = self.ifc;
        let glyphs = &ifc.glyphs[range.clone()];
        let text = &ifc.text;
        let char_at = |g: &nexus_text::Glyph| text.get(g.cluster as usize..).and_then(|s| s.chars().next());
        if !self.content {
            self.content = glyphs.iter().any(|g| {
                !matches!(char_at(g), Some('\u{200B}' | '\u{AD}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'))
            });
        }
        let inside = if self.align == TextAlign::Justify {
            glyphs.iter().filter(|g| matches!(char_at(g), Some(' ' | '\u{A0}'))).count() as u32
        } else {
            0
        };
        let width = clamp_len(ceil64(glyphs.iter().map(|g| g.advance).sum()));
        let (anchor, base, _) = self.parent();
        let kind = FragKind::Text { item: k, glyphs: range.start as u32..range.end as u32, spacing: 0.0 };
        let frag = Fragment { kind, x: self.x, y: 0.0, width, height: clamp_len(m.ascent + m.descent) };
        self.push(frag, Side { anchor, rel_y: base - m.ascent, before: self.spaces, inside });
        self.x = clamp_len(self.x + width);
        self.spaces += inside;
    }

    /// Starts inline box `b` on this line; `edge`: its start edge is here.
    fn open(&mut self, b: u32, edge: bool) {
        let tree = self.tree;
        let Some(ib) = tree.inline_boxes.get(b as usize) else { return };
        let (style, metrics) = (&ib.style, &ib.metrics);
        let e = edges(style, self.cb_w);
        let [ml, bl, pl] = if edge { [e.margin[3].unwrap_or(0.0), e.border[3], e.padding[3]] } else { [0.0; 3] };
        if ml != 0.0 || bl != 0.0 || pl != 0.0 {
            self.content = true;
        }
        self.x = clamp_len(self.x + ml);
        let (above, below) = half_leading(metrics);
        let (anchor, base) = self.align(style.reset.vertical_align, above, below, metrics.line_height);
        // A culled box from the line before gets a fragment only if it ends on this line.
        let frag = (edge || !ib.culled).then(|| {
            let rel_y = base - metrics.ascent - e.padding[0] - e.border[0];
            let height = e.border[0] + e.padding[0] + metrics.ascent + metrics.descent + e.padding[2] + e.border[2];
            let kind = FragKind::Box { ib: b, start: edge, end: false };
            let frag = Fragment { kind, x: self.x, y: 0.0, width: 0.0, height: clamp_len(height) };
            self.push(frag, Side { anchor, rel_y, before: self.spaces, inside: 0 })
        });
        self.x = clamp_len(self.x + bl + pl);
        self.boxes.push(OpenBox { b, frag, anchor, base, m: *metrics, spaces: self.spaces });
    }

    /// Ends the innermost inline box; `edge`: its end edge is here.
    fn close(&mut self, edge: bool) {
        let Some(mut b) = self.boxes.pop() else { return };
        self.carried = self.carried.min(self.boxes.len());
        let [mr, br, pr] = match self.tree.inline_boxes.get(b.b as usize) {
            Some(ib) if edge => side_edges(&ib.style, self.cb_w, true),
            _ => [0.0; 3],
        };
        if mr != 0.0 || br != 0.0 || pr != 0.0 {
            self.content = true;
        }
        self.x = clamp_len(self.x + pr + br);
        if b.frag.is_none() {
            // Culled and from the line before: its part starts at the start of the line,
            // where it opened without edges.
            let m = b.m;
            let kind = FragKind::Box { ib: b.b, start: false, end: false };
            let frag = Fragment { kind, x: 0.0, y: 0.0, width: 0.0, height: clamp_len(m.ascent + m.descent) };
            b.frag = Some(self.push(frag, Side { anchor: b.anchor, rel_y: b.base - m.ascent, before: 0, inside: 0 }));
        }
        let kind = b.frag.and_then(|f| self.frags.get_mut(f as usize)).map(|f| &mut f.kind);
        if let Some(FragKind::Box { end, .. }) = kind {
            *end = edge;
        }
        self.end_box(&b);
        self.x = clamp_len(self.x + mr);
    }

    fn end_box(&mut self, b: &OpenBox) {
        let Some(frag) = b.frag else { return };
        if let Some(f) = self.frags.get_mut(frag as usize) {
            f.width = clamp_len(self.x - f.x);
        }
        if let Some(s) = (frag as usize).checked_sub(self.f0).and_then(|i| self.side.get_mut(i)) {
            s.inside = self.spaces.saturating_sub(b.spaces);
        }
    }

    fn atomic(&mut self, id: BoxId) {
        let [w, h, baseline] = self.sizes.get(self.atom).copied().unwrap_or_default();
        self.atom += 1;
        let b = self.tree.get(id);
        // Floats are placed like inline-blocks at the top of the line (M3).
        let va = if b.level == Level::Float { VerticalAlignC::Top } else { b.style.reset.vertical_align };
        let (anchor, base) = self.align(va, baseline, h - baseline, own_line_height(&b.style));
        self.content = true;
        let frag = Fragment { kind: FragKind::Atomic(id), x: self.x, y: 0.0, width: w, height: h };
        let frag = self.push(frag, Side { anchor, rel_y: base - baseline, before: self.spaces, inside: 0 });
        self.atomics.push((id, frag));
        self.x = clamp_len(self.x + w);
    }

    /// Height, alignment and final positions of the current line; `through`: see
    /// [`LineBox::through`].
    fn finish(&mut self, span: &Span, first: bool, last: bool, through: Option<u32>) {
        let indent = if first { self.indent } else { 0.0 };
        let rest = self.width - indent - self.x;
        let mut dx = self.off + indent;
        let mut spacing = 0.0;
        if rest > 0.0 {
            match self.align {
                TextAlign::Start | TextAlign::Left => {}
                TextAlign::End | TextAlign::Right => dx += rest,
                TextAlign::Center | TextAlign::WebkitCenter => dx += floor64(rest / 2.0),
                TextAlign::Justify => {
                    if !span.forced && !last && self.spaces > 0 {
                        spacing = rest / self.spaces as f32;
                    }
                }
            }
        }
        let margin = |id: BoxId| self.tree.get(id).geo.margin;
        if !self.content {
            // An empty line takes no space (CSS 2.1 §9.4.2).
            self.frags.truncate(self.f0);
            for &(id, x, _) in &self.oofs {
                let m = margin(id);
                self.placed.push((id, clamp_len(dx + x + m[3]), clamp_len(self.y + m[0])));
            }
            return;
        }

        let root = self.anchors[0];
        let (mut above, mut below) = (root.above, root.below);
        for a in &self.anchors[1..] {
            let h = a.above + a.below;
            if h > above + below {
                if a.bottom {
                    above = h - below;
                } else {
                    below = h - above;
                }
            }
        }
        let height = clamp_len(above + below).max(0.0);
        let baseline = clamp_len(self.y + above);
        // Baseline of each anchor relative to the line's.
        let shift = |a: &Anchor, n: usize| match n {
            0 => 0.0,
            _ if a.bottom => below - a.below,
            _ => a.above - above,
        };
        for (f, s) in self.frags[self.f0..].iter_mut().zip(&self.side) {
            let a = self.anchors.get(s.anchor as usize).map_or(0.0, |a| shift(a, s.anchor as usize));
            f.x = clamp_len(f.x + dx + spacing * s.before as f32);
            f.width = clamp_len(f.width + spacing * s.inside as f32);
            f.y = clamp_len(baseline + a + s.rel_y);
            if let FragKind::Text { spacing: sp, .. } = &mut f.kind {
                *sp = spacing;
            }
        }
        for &(id, frag) in &self.atomics {
            let (f, m) = (&self.frags[frag as usize], margin(id));
            self.placed.push((id, clamp_len(f.x + m[3]), clamp_len(f.y + m[0])));
        }
        for &(id, x, before) in &self.oofs {
            let m = margin(id);
            self.placed.push((id, clamp_len(dx + x + spacing * before as f32 + m[3]), clamp_len(self.y + m[0])));
        }
        self.lines.push(LineBox {
            x: dx,
            y: self.y,
            width: clamp_len(self.x + spacing * self.spaces as f32),
            height,
            baseline,
            frags: self.f0 as u32..self.frags.len() as u32,
            through,
        });
        self.y = clamp_len(self.y + height);
    }
}

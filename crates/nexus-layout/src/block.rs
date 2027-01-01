//! Block layout: widths and heights of block-level boxes (CSS 2.1 §10.3.3, §10.6.3) and
//! margin collapsing (§8.3.1).

use nexus_css::{BoxSizing, Clear, ComputedStyle, Display, MaxSizeC, Overflow, Position, Rgba, SizeC, TableLayout, LP};

use crate::atomic::fixed_margins;
use crate::atomic::SELECT_EDGE;
use crate::float::Exclusions;
use crate::carry::Seen;
use crate::layout::{BoxKey, Layouter};
use crate::text::clamp_len;
use crate::tree::{BoxTree, BoxId, BoxKind, Children, Control, Geometry, ItemKind, Level, Source};

/// How a box sizes an `auto` width (CSS 2.1 §10.3.3, §10.3.7).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fit {
    /// Block in normal flow: fills the containing block; auto margins center.
    Block,
    /// Shrinks to fit a margin box `avail` px wide; auto margins are 0.
    Shrink(f32),
    /// Like `Block`, but in a space `avail` px wide instead of the containing block (absolute box with
    /// `left` and `right`): `auto` width fills it, auto margins center a given width.
    Fill(f32),
}

/// Adjoining margins: the largest positive and the most negative one.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Strut {
    pos: f32,
    neg: f32,
}

impl Strut {
    fn add(&mut self, margin: f32) {
        if margin > 0.0 {
            self.pos = self.pos.max(margin);
        } else {
            self.neg = self.neg.min(margin);
        }
    }

    fn merge(&mut self, other: Strut) {
        self.pos = self.pos.max(other.pos);
        self.neg = self.neg.min(other.neg);
    }

    fn sum(self) -> f32 {
        self.pos + self.neg
    }
}

/// How a block-level box's margins meet its children's.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Flow {
    /// Children's margins that collapse with the box's top margin.
    top: Strut,
    /// Children's margins that collapse with the box's bottom margin.
    bottom: Strut,
    /// The box is empty and its top and bottom margins collapse together.
    through: bool,
}

/// `lp` resolved against `basis`, clamped.
pub(crate) fn len(lp: LP, basis: f32) -> f32 {
    clamp_len(lp.resolve(basis))
}

/// A `width`-like value in px; `None` for `auto` or a percentage of an indefinite basis.
pub(crate) fn size(s: SizeC, basis: Option<f32>) -> Option<f32> {
    match s {
        SizeC::Auto => None,
        SizeC::Lp(lp) if lp.pct.0 == 0.0 => Some(clamp_len(lp.px.0)),
        SizeC::Lp(lp) => basis.map(|b| len(lp, b)),
    }
}

/// A `max-width`-like value in px; `None` for `none` or an unresolvable percentage.
pub(crate) fn max_size(s: MaxSizeC, basis: Option<f32>) -> Option<f32> {
    match s {
        MaxSizeC::None => None,
        MaxSizeC::Lp(lp) => size(SizeC::Lp(lp), basis),
    }
}

/// Rounds down to 1/64 px, like Blink's layout units.
pub(crate) fn floor64(v: f32) -> f32 {
    (v * 64.0).floor() / 64.0
}

/// Used margins (`None` = auto), borders and paddings; percentages are of `cb_w`.
pub(crate) struct Edges {
    pub(crate) margin: [Option<f32>; 4],
    pub(crate) border: [f32; 4],
    pub(crate) padding: [f32; 4],
}

pub(crate) fn edges(style: &ComputedStyle, cb_w: f32) -> Edges {
    let r = &style.reset;
    Edges {
        margin: r.margin.map(|m| size(m, Some(cb_w))),
        border: r.border_width.map(|w| clamp_len(w.0).max(0.0)),
        padding: r.padding.map(|p| len(p, cb_w).max(0.0)),
    }
}

/// Height of the border box.
pub(crate) fn border_box_height(g: &Geometry) -> f32 {
    g.border[0] + g.padding[0] + g.height + g.padding[2] + g.border[2]
}

/// Left margin, right margin and content width of a block in normal flow (CSS 2.1
/// §10.3.3, with `min-width`/`max-width` from §10.4; `min` wins over `max`).
fn block_width(
    cb_w: f32,
    ml: Option<f32>,
    mr: Option<f32>,
    width: Option<f32>,
    edges: f32,
    min: f32,
    max: Option<f32>,
) -> (f32, f32, f32) {
    let solve = |width: Option<f32>| match width {
        None => {
            let left = ml.unwrap_or(0.0);
            let w = clamp_len((cb_w - left - mr.unwrap_or(0.0) - edges).max(0.0));
            (left, cb_w - left - edges - w, w)
        }
        Some(w) => {
            // Auto margins are 0 when the box does not fit; the right margin takes the rest.
            let rest = cb_w - w - edges;
            match (ml, mr) {
                (None, None) if rest > 0.0 => {
                    let left = floor64(rest / 2.0);
                    (left, rest - left, w)
                }
                (None, Some(right)) if rest - right > 0.0 => (rest - right, right, w),
                (None, _) => (0.0, rest, w),
                (Some(left), _) => (left, rest - left, w),
            }
        }
    };
    let (mut left, mut right, mut w) = solve(width);
    if let Some(max) = max {
        if w > max {
            (left, right, w) = solve(Some(max));
        }
    }
    if w < min {
        (left, right, w) = solve(Some(min));
    }
    (clamp_len(left), clamp_len(right), w)
}

/// `column-count`/`column-width` of `style` in a content box `w` wide: column count, column width and gap.
/// `None` when the box has no multi-column layout.
fn columns_of(style: &ComputedStyle, w: f32) -> Option<(usize, f32, f32)> {
    let r = &style.reset;
    let gap = len(r.column_gap, w);
    let mut n = if r.column_count > 0 {
        usize::from(r.column_count)
    } else if let Some(cw) = r.column_width {
        let cw = len(cw, w);
        if cw <= 0.0 {
            return None;
        }
        ((w + gap) / (cw + gap)).floor().max(1.0) as usize
    } else {
        return None;
    };
    n = n.min(16);
    if n < 2 {
        return None;
    }
    let cw = (w - gap * (n - 1) as f32) / n as f32;
    if cw <= 0.0 {
        return None;
    }
    Some((n, cw, gap))
}

/// One unbreakable piece of a multi-column flow: a block child kept whole, or one line.
struct ColUnit {
    /// The margin above it, collapsed with the one before; dropped at the top of a later column.
    gap: f32,
    h: f32,
}

/// What a block child of a multi-column box contributes to the columns.
enum ColChild {
    /// Nothing: it is out of flow or empty.
    None,
    Whole,
    /// The lines of this inline content, one unit each.
    Split(u32),
}

/// Column and top of each unit when no column may grow past `target`, using at most `n` columns.
fn fill_columns(units: &[ColUnit], target: f32, n: usize) -> Vec<(usize, f32)> {
    let (mut col, mut y, mut at_top) = (0usize, 0.0f32, true);
    units
        .iter()
        .enumerate()
        .map(|(i, u)| {
            if !at_top && y + u.gap + u.h > target + 0.01 && col + 1 < n {
                (col, y, at_top) = (col + 1, 0.0, true);
            }
            let top = if at_top && i > 0 { y } else { y + u.gap };
            (y, at_top) = (top + u.h, false);
            (col, top)
        })
        .collect()
}

/// The column height for `units` in `n` columns, like Blink's balancing: an equal share of the whole flow, raised
/// until the pieces fit.
fn balance_columns(units: &[ColUnit], n: usize) -> f32 {
    let total: f32 = units.iter().map(|u| u.gap + u.h).sum();
    let tallest = units.iter().enumerate().map(|(i, u)| if i == 0 { u.gap + u.h } else { u.h }).fold(0.0, f32::max);
    // With as many columns as it takes, a taller target never needs more of them, so it can be searched for.
    let fits = |t: f32| fill_columns(units, t, usize::MAX).last().is_none_or(|&(col, _)| col < n);
    let mut lo = (total / n as f32).max(tallest);
    if fits(lo) {
        return lo;
    }
    let mut hi = total.max(lo);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if fits(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    // The search only comes close; the smallest target that fits is exactly the height of the tallest column.
    fill_columns(units, hi, usize::MAX).iter().zip(units).fold(0.0, |max, (&(_, top), u)| max.max(top + u.h))
}

impl Layouter<'_> {
    /// Whether box `id` establishes a block formatting context: its margins never collapse
    /// with its children's.
    pub(crate) fn is_bfc_root(&self, id: BoxId) -> bool {
        is_bfc_root(self.tree, id)
    }

    /// Lays out block-level box `id` in a containing block `cb_w` wide whose height is
    /// `cb_h` when definite. Sets its size and edges; the caller places it.
    pub(crate) fn layout_block(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>) -> Flow {
        self.layout_box(id, cb_w, cb_h, Fit::Block)
    }

    /// Lays out box `id` like [`Layouter::layout_block`], sizing an `auto` width as `fit` says
    /// (atomic inlines, floats, out-of-flow boxes and markers shrink; tables in normal flow
    /// shrink to fit too, M3 has no table layout). A positioned box is the containing block of
    /// its out-of-flow descendants while its children are laid out.
    ///
    /// A box that was asked for the very same input before has its answer already: flex and grid containers measure
    /// their items several times (a watch page asks 7 times per box), and most of a page is as it was in the layout
    /// before (see [`crate::carry`]). If what is inside it is laid out for another input, that is made good when
    /// someone looks at it (see [`Layouter::settle`]).
    pub(crate) fn layout_box(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>, fit: Fit) -> Flow {
        let i = id.0 as usize;
        if !self.reuse || !self.reusable[i] {
            if self.reuse {
                self.asked[i] = true;
            }
            return self.layout_box_anew(id, cb_w, cb_h, fit);
        }
        self.asked[i] = true;
        let key = BoxKey {
            cb_w: cb_w.to_bits(),
            cb_h: cb_h.map(f32::to_bits),
            fit: match fit {
                Fit::Block => (0, 0),
                Fit::Shrink(a) => (1, a.to_bits()),
                Fit::Fill(a) => (2, a.to_bits()),
            },
            forced: (self.forced_width.map(f32::to_bits), self.forced_height.map(f32::to_bits)),
            center: self.center_in,
            x: if self.is_bfc_root(id) { 0 } else { self.origin.0.to_bits() },
        };
        if let Some(seen) = self.known[i].ask(&key) {
            self.forced_width = None;
            self.forced_height = None;
            // What its parent made of it since is undone, except for its place.
            let g = &mut self.tree.get_mut(id).geo;
            *g = Geometry { x: g.x, y: g.y, ..seen.geo };
            return seen.flow;
        }
        self.known[i].displaced();
        let flow = self.layout_box_anew(id, cb_w, cb_h, fit);
        let geo = self.tree.get(id).geo;
        self.known[i].learn(Seen { key, flow, geo });
        flow
    }

    fn layout_box_anew(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>, fit: Fit) -> Flow {
        let mine = self.tree.get(id).style.inherited.text_align == nexus_css::TextAlign::WebkitCenter;
        let parent = std::mem::replace(&mut self.center_in, mine);
        self.center_parent = parent;
        let flow = self.layout_box_in(id, cb_w, cb_h, fit);
        self.center_in = parent;
        flow
    }

    /// Lays out what is inside box `id` for the input it was asked for last, if it is not yet. The box itself stays as
    /// its parent has it.
    pub(crate) fn settle(&mut self, id: BoxId) {
        let i = id.0 as usize;
        let Some(key) = self.known.get_mut(i).and_then(|k| k.owed.take()) else { return };
        let geo = self.tree.get(id).geo;
        // The answer does not depend on what is around the box: there are no floats in its formatting context, and no
        // containing block further up counts.
        let around = (std::mem::take(&mut self.cbs), std::mem::take(&mut self.late), std::mem::take(&mut self.bfcs));
        let (at, origin, center) = (self.at, self.origin, self.center_in);
        let forced = (self.forced_width, self.forced_height);
        self.origin = (f32::from_bits(key.x), 0.0);
        self.center_in = key.center;
        (self.forced_width, self.forced_height) = (key.forced.0.map(f32::from_bits), key.forced.1.map(f32::from_bits));
        let fit = match key.fit {
            (0, _) => Fit::Block,
            (1, a) => Fit::Shrink(f32::from_bits(a)),
            (_, a) => Fit::Fill(f32::from_bits(a)),
        };
        self.known[i].displaced();
        let flow = self.layout_box_anew(id, f32::from_bits(key.cb_w), key.cb_h.map(f32::from_bits), fit);
        let own = std::mem::replace(&mut self.tree.get_mut(id).geo, geo);
        self.known[i].learn(Seen { key, flow, geo: own });
        (self.cbs, self.late, self.bfcs) = around;
        (self.at, self.origin, self.center_in) = (at, origin, center);
        (self.forced_width, self.forced_height) = forced;
    }

    /// The content width that `aspect-ratio` gives a box with the content height `h`: at least what its content needs,
    /// unless `min-width` or `overflow` say otherwise (CSS Sizing 4 §4.1, §5.1). `None` without a ratio.
    pub(crate) fn width_from_ratio(&mut self, id: BoxId, h: f32, h_edges: f32, v_edges: f32) -> Option<f32> {
        let style = self.tree.get(id).style.clone();
        let r = &style.reset;
        let ratio = r.aspect_ratio.map(|f| f.0).filter(|v| v.is_finite() && *v > 0.0)?;
        let w = if r.box_sizing == BoxSizing::BorderBox { ((h + v_edges) * ratio - h_edges).max(0.0) } else { h * ratio };
        let holds = size(r.min_width, Some(0.0)).is_none() && matches!(r.overflow_x, nexus_css::Overflow::Visible);
        let least = if holds { self.content_sizes(id).0 } else { 0.0 };
        Some(clamp_len(w.max(least)))
    }

    fn layout_box_in(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>, fit: Fit) -> Flow {
        self.tree.work += 1;
        if self.reuse {
            self.worked[id.0 as usize] = true;
        }
        let parent_centers = self.center_parent;
        let forced = self.forced_width.take();
        let forced_h = self.forced_height.take();
        let b = self.tree.get(id);
        let style = b.style.clone();
        let replaced = matches!(b.kind, BoxKind::Replaced { .. }).then(|| self.replaced_size(id, Some(cb_w), cb_h));
        let bfc_root = self.is_bfc_root(id);
        let control = self.tree.get(id).control;
        let r = &style.reset;
        let e = edges(&style, cb_w);
        let h_edges = e.border[1] + e.border[3] + e.padding[1] + e.padding[3];
        let v_edges = e.border[0] + e.border[2] + e.padding[0] + e.padding[2];
        let border_box = r.box_sizing == BoxSizing::BorderBox;
        let content = |v: f32, edges: f32| if border_box { (v - edges).max(0.0) } else { v.max(0.0) };

        let mut width = match replaced {
            Some((w, _)) => Some(w),
            None => match forced {
                Some(fw) => Some((fw - h_edges).max(0.0)),
                None => size(r.width, Some(cb_w)).map(|w| content(w, h_edges)),
            },
        };
        let min_w = size(r.min_width, Some(cb_w)).map_or(0.0, |w| content(w, h_edges));
        let max_w = max_size(r.max_width, Some(cb_w)).map(|w| content(w, h_edges));
        let shrink = match fit {
            Fit::Shrink(avail) => Some(avail),
            _ if r.display == Display::Table => Some(cb_w),
            _ => None,
        };
        // A table is never narrower than its columns need, whatever `width` says (unless its layout is fixed).
        if let (Some(w), true) = (width, forced.is_none() && r.display == Display::Table && r.table_layout != TableLayout::Fixed) {
            width = Some(w.max(self.content_sizes(id).0));
        }
        // The height between `top` and `bottom` (CSS 2.1 §10.6.4).
        let out_of_flow = matches!(r.position, nexus_css::Position::Absolute | nexus_css::Position::Fixed) && self.tree.get(id).level == Level::OutOfFlow;
        let between = cb_h.filter(|_| out_of_flow).and_then(|ch| {
            let (t, b) = (size(r.inset[0], Some(ch))?, size(r.inset[2], Some(ch))?);
            Some((ch - t - b - e.margin[0].unwrap_or(0.0) - e.margin[2].unwrap_or(0.0) - v_edges).max(0.0))
        });
        // `aspect-ratio` with an `auto` width and a height that is known: the width follows the height.
        let mut from_ratio = false;
        if width.is_none() && r.width_intrinsic == 0 && r.display != Display::Table {
            let h = forced_h.map(|h| (h - v_edges).max(0.0)).or_else(|| size(r.height, cb_h).map(|h| content(h, v_edges)));
            if let Some(h) = h.or(between.filter(|_| !matches!(fit, Fit::Fill(_)))) {
                let min_h = size(r.min_height, cb_h).map_or(0.0, |h| content(h, v_edges));
                let max_h = max_size(r.max_height, cb_h).map(|h| content(h, v_edges));
                width = self.width_from_ratio(id, max_h.map_or(h, |m| h.min(m)).max(min_h), h_edges, v_edges);
                from_ratio = width.is_some();
            }
        }
        // `width: min-content | max-content | fit-content`: shrink-to-fit with nothing, everything or the usual room.
        let shrink = match (width, r.width_intrinsic) {
            (None, 1) => Some(0.0),
            (None, 2) => Some(1e9),
            (None, 3) => shrink.or(Some(cb_w)),
            (None, _) if control == Control::Button && matches!(fit, Fit::Block) => shrink.or(Some(cb_w)),
            _ => shrink,
        };
        if let (None, Some(avail)) = (width, shrink) {
            let margins = e.margin[1].unwrap_or(0.0) + e.margin[3].unwrap_or(0.0);
            width = Some(self.shrink_to_fit(id, avail - margins - h_edges));
        }
        // `text-align: -webkit-center` (inherited, `<center>`): a block with a width of its own, its margins not set,
        // sits in the middle of its container.
        let webkit_center = parent_centers
            && matches!(fit, Fit::Block)
            && e.margin[1] == Some(0.0)
            && e.margin[3] == Some(0.0)
            && width.is_some();
        let (m_left, m_right) = if webkit_center { (None, None) } else { (e.margin[3], e.margin[1]) };
        let (ml, mr, w) = match fit {
            Fit::Shrink(_) => {
                let w = width.unwrap_or(0.0);
                let w = clamp_len(max_w.map_or(w, |m| w.min(m)).max(min_w));
                (e.margin[3].unwrap_or(0.0), e.margin[1].unwrap_or(0.0), w)
            }
            Fit::Block => block_width(cb_w, m_left, m_right, width, h_edges, min_w, max_w),
            Fit::Fill(avail) => block_width(avail, e.margin[3], e.margin[1], width, h_edges, min_w, max_w),
        };

        let height = match replaced {
            // A stretched field has the height it was given.
            Some((_, h)) => Some(forced_h.filter(|_| control != Control::None).map_or(h, |f| (f - v_edges).max(0.0))),
            None => forced_h.map(|h| (h - v_edges).max(0.0)).or_else(|| size(r.height, cb_h).map(|h| content(h, v_edges))),
        };
        // `aspect-ratio` with an `auto` height: the height follows the used width (of the border box with
        // `box-sizing: border-box`). `min-height` and `max-height` apply afterwards, as for any height.
        let height = match (height, r.aspect_ratio) {
            (None, Some(ratio)) if ratio.0.is_finite() && ratio.0 > 0.0 && !from_ratio => {
                let box_w = if border_box { w + h_edges } else { w };
                let h = box_w / ratio.0;
                Some(if border_box { (h - v_edges).max(0.0) } else { h })
            }
            _ => height,
        };
        // An out-of-flow box with `top` and `bottom` and an `auto` height fills its containing block (CSS 2.1 §10.6.4):
        // that height is definite for the percentage heights of its children.
        let height = height.or(between);
        let min_h = size(r.min_height, cb_h).map_or(0.0, |h| content(h, v_edges));
        let max_h = max_size(r.max_height, cb_h).map(|h| content(h, v_edges));
        let limit = |h: f32| max_h.map_or(h, |m| h.min(m)).max(min_h);
        let definite = height.map(limit);

        let g = &mut self.tree.get_mut(id).geo;
        g.width = w;
        g.definite = definite.is_some();
        g.margin = [e.margin[0].unwrap_or(0.0), mr, e.margin[2].unwrap_or(0.0), ml];
        g.border = e.border;
        g.padding = e.padding;
        if control == Control::Select && r.appearance != nexus_css::Appearance::None {
            g.padding[3] += SELECT_EDGE;
            g.width = (w - SELECT_EDGE).max(0.0);
        }

        // Where the content box starts, in the coordinates of the formatting context the children are in; a
        // formatting context root starts a context of its own.
        let (saved_at, origin) = (self.at, self.origin);
        let content_at = if bfc_root {
            (0.0, 0.0)
        } else {
            (origin.0 + ml + e.border[3] + e.padding[3], origin.1 + e.border[0] + e.padding[0])
        };
        if bfc_root {
            self.bfcs.push(Exclusions::new());
        }
        self.at = content_at;
        if bfc_root {
            // What does not say where its children start (a grid) must not pass on where this box is.
            self.origin = content_at;
        }

        let collapse_top = !bfc_root && e.border[0] == 0.0 && e.padding[0] == 0.0;
        let collapse_bottom = !bfc_root && height.is_none() && e.border[2] == 0.0 && e.padding[2] == 0.0;
        let transformed = r.transformed;
        let positioned = r.position != Position::Static || transformed;
        if positioned {
            let pw = clamp_len(w + e.padding[1] + e.padding[3]);
            let ph = definite.map(|h| clamp_len(h + e.padding[0] + e.padding[2]));
            self.cbs.push((pw, ph, transformed));
            self.late.push(Vec::new());
        }
        let is_table = self.is_table(id);
        let is_flex = self.is_flex(id);
        let is_grid = self.is_grid(id);
        let children = std::mem::replace(&mut self.tree.get_mut(id).children, Children::Empty);
        let placed = match &children {
            Children::Empty => Placed::default(),
            Children::Inline(i) => {
                // Percentages of atomic inlines skip an anonymous block (CSS 2.1 §9.2.1.1).
                let anonymous = self.tree.get(id).source == Source::Anonymous;
                let cb = if anonymous { cb_h } else { definite };
                let height = match columns_of(&style, w) {
                    Some((n, cw, gap)) => self.layout_columns_inline(*i, id, cw, gap, n, cb),
                    None => self.layout_inline(*i, id, w, cb),
                };
                let content = !self.tree.inlines[*i as usize].lines.is_empty();
                Placed { cursor: height, content, ..Placed::default() }
            }
            Children::Blocks(list) if is_table => {
                // The grid is read from the tree: put the children back while the table is laid out.
                self.tree.get_mut(id).children = Children::Blocks(list.clone());
                let height = self.layout_table(id, w);
                Placed { cursor: height, content: true, ..Placed::default() }
            }
            Children::Blocks(list) if is_grid => {
                self.tree.get_mut(id).children = Children::Blocks(list.clone());
                let mut height = self.layout_grid(id, w, definite);
                // The rows share out what `min-height` adds (CSS Grid 1 §12.1).
                if definite.is_none() && limit(height) > height {
                    height = self.layout_grid(id, w, Some(limit(height)));
                }
                Placed { cursor: height, content: true, ..Placed::default() }
            }
            Children::Blocks(list) if is_flex => {
                self.tree.get_mut(id).children = Children::Blocks(list.clone());
                let height = self.layout_flex(id, w, definite, (min_h, max_h.unwrap_or(f32::INFINITY).max(min_h)));
                Placed { cursor: height, content: true, ..Placed::default() }
            }
            Children::Blocks(list) => {
                if !is_table && !is_grid && !is_flex && let Some((n, cw, gap)) = columns_of(&style, w) {
                    let height = self.layout_columns(list, cw, gap, n, definite);
                    Placed { cursor: height, content: true, ..Placed::default() }
                } else {
                    self.layout_children(list, w, definite, collapse_top)
                }
            }
        };
        self.tree.get_mut(id).children = children;
        let late = if positioned {
            self.cbs.pop();
            self.late.pop().unwrap_or_default()
        } else {
            Vec::new()
        };
        let floats_bottom = if bfc_root { self.bfcs.pop().map_or(f32::NEG_INFINITY, |x| x.bottom()) } else { f32::NEG_INFINITY };
        self.at = saved_at;
        self.origin = origin;

        let through = !placed.content
            && collapse_top
            && e.border[2] == 0.0
            && e.padding[2] == 0.0
            && height.is_none_or(|h| h == 0.0)
            && min_h == 0.0;
        let (auto_h, flow) = if !placed.content && collapse_top {
            // All children's margins collapse into this box's top margin.
            let bottom = if through { placed.strut } else { Strut::default() };
            (0.0, Flow { top: placed.strut, bottom, through })
        } else if collapse_bottom {
            (placed.cursor, Flow { top: placed.top, bottom: placed.strut, through: false })
        } else {
            ((placed.cursor + placed.strut.sum()).max(0.0), Flow { top: placed.top, ..Flow::default() })
        };
        // A formatting context root contains its floats.
        let auto_h = if floats_bottom > auto_h { floats_bottom } else { auto_h };
        let used_h = clamp_len(limit(height.unwrap_or(auto_h)));
        let g = &mut self.tree.get_mut(id).geo;
        g.height = used_h;
        if control != Control::None && placed.content && !is_flex && !is_grid {
            let above = (used_h - auto_h) / 2.0;
            let above = if control == Control::Button { above.max(0.0) } else { above };
            // As room above the content, like in a table cell.
            g.padding[0] += above;
            g.height -= above;
        }
        if !late.is_empty() {
            // The height is known now: the boxes that wanted it are laid out again against the padding box.
            let ph = clamp_len(used_h + e.padding[0] + e.padding[2]);
            self.cbs.push((clamp_len(w + e.padding[1] + e.padding[3]), Some(ph), transformed));
            self.late.push(Vec::new());
            for (k, avail) in late {
                self.layout_out_of_flow(k, avail);
            }
            self.cbs.pop();
            self.late.pop();
        }
        if let Some(m) = self.tree.get(id).marker {
            self.place_marker(id, m, w);
        }
        flow
    }

    /// The top margins of the first descendants of block `c` that collapse with `c`'s own (a guess: only the first
    /// in-flow child is followed, and percentages refer to `w`). Lets a box know where it will start before it is
    /// laid out.
    fn peek_top(&self, c: BoxId, w: f32) -> Strut {
        let mut s = Strut::default();
        let mut at = c;
        for _ in 0..32 {
            let b = self.tree.get(at);
            let e = edges(&b.style, w);
            if self.is_bfc_root(at) || e.border[0] != 0.0 || e.padding[0] != 0.0 {
                break;
            }
            let Children::Blocks(list) = &b.children else { break };
            let Some(&first) = list.iter().find(|&&k| self.tree.get(k).level != Level::OutOfFlow) else { break };
            s.add(edges(&self.tree.get(first).style, w).margin[0].unwrap_or(0.0));
            at = first;
        }
        s
    }

    /// Lays out the block children of a multi-column box in `n` columns `cw` wide: about the same height in each.
    /// A plain paragraph is split between its lines. Returns the height of the columns.
    fn layout_columns(&mut self, list: &[BoxId], cw: f32, gap: f32, n: usize, cb_h: Option<f32>) -> f32 {
        let mut units: Vec<ColUnit> = Vec::new();
        // Per child: the unit it starts at, and what it contributes.
        let mut children = Vec::with_capacity(list.len());
        let mut strut = Strut::default();
        let saved = self.origin;
        for &c in list {
            let first = units.len();
            if self.tree.get(c).level == Level::OutOfFlow {
                self.layout_out_of_flow(c, cw);
                children.push((first, ColChild::None));
                continue;
            }
            self.origin = self.at;
            let flow = self.layout_block(c, cw, cb_h);
            let g = self.tree.get(c).geo;
            strut.add(g.margin[0]);
            strut.merge(flow.top);
            if flow.through {
                strut.add(g.margin[2]);
                strut.merge(flow.bottom);
                children.push((first, ColChild::None));
                continue;
            }
            self.settle(c);
            if let Some(ifc) = self.split_inline(c) {
                // Its lines are about to leave the places they have in the box.
                if let Some(known) = self.known.get_mut(c.0 as usize) {
                    known.displaced();
                }
                for (k, line) in self.tree.inlines[ifc as usize].lines.iter().enumerate() {
                    units.push(ColUnit { gap: if k == 0 { strut.sum() } else { 0.0 }, h: line.height });
                }
                children.push((first, ColChild::Split(ifc)));
            } else {
                units.push(ColUnit { gap: strut.sum(), h: border_box_height(&g) });
                children.push((first, ColChild::Whole));
            }
            strut = Strut::default();
            strut.add(g.margin[2]);
            strut.merge(flow.bottom);
        }
        self.origin = saved;
        // The margin after the last piece stays in its column.
        if let Some(last) = units.last_mut() {
            last.h += strut.sum();
        }
        let target = balance_columns(&units, n);
        let spots = fill_columns(&units, target, n);
        let dx = |col: usize| col as f32 * (cw + gap);
        for (&c, (first, child)) in list.iter().zip(children) {
            let (col, y) = match child {
                ColChild::None => {
                    let (col, y) = first.checked_sub(1).map_or((0, 0.0), |i| (spots[i].0, spots[i].1 + units[i].h));
                    (col, y + self.tree.get(c).geo.margin[0])
                }
                ColChild::Whole | ColChild::Split(_) => spots[first],
            };
            let g = &mut self.tree.get_mut(c).geo;
            g.x = clamp_len(g.margin[3] + dx(col));
            g.y = clamp_len(y);
            if let ColChild::Split(ifc) = child {
                let content = &mut self.tree.inlines[ifc as usize];
                for (line, &(line_col, top)) in content.lines.iter_mut().zip(&spots[first..]) {
                    // Lines are positioned relative to their box, which sits where its first line went.
                    let (move_x, move_y) = (dx(line_col) - dx(col), top - y - line.y);
                    for f in &mut content.frags[line.frags.start as usize..line.frags.end as usize] {
                        f.x = clamp_len(f.x + move_x);
                        f.y = clamp_len(f.y + move_y);
                    }
                    line.x = clamp_len(line.x + move_x);
                    line.y = clamp_len(line.y + move_y);
                }
            }
        }
        target
    }

    /// The inline content of `c` if the box may be split between its lines in columns: a plain block without
    /// background, border, padding, marker or clipping whose lines hold no atomic box.
    fn split_inline(&self, c: BoxId) -> Option<u32> {
        let b = self.tree.get(c);
        let g = b.geo;
        let r = &b.style.reset;
        if r.height != SizeC::Auto
            || r.line_clamp > 0
            || b.marker.is_some()
            || r.background_color != Rgba::TRANSPARENT
            || !r.background_image.is_empty()
            || !r.box_shadow.is_empty()
            || g.border != [0.0; 4]
            || g.padding != [0.0; 4]
            || r.overflow_x != Overflow::Visible
            || r.overflow_y != Overflow::Visible
        {
            return None;
        }
        let Children::Inline(i) = b.children else { return None };
        let content = &self.tree.inlines[i as usize];
        if content.lines.len() < 2 {
            return None;
        }
        if content.items.iter().any(|item| matches!(item.kind, ItemKind::Atomic(_) | ItemKind::Float(_) | ItemKind::OutOfFlow(_))) {
            return None;
        }
        Some(i)
    }

    /// Lays out the inline content of a multi-column box in `n` columns `cw` wide, line by line, and moves the lines
    /// into their columns. Returns the height of the columns.
    fn layout_columns_inline(&mut self, ifc: u32, container: BoxId, cw: f32, gap: f32, n: usize, cb_h: Option<f32>) -> f32 {
        self.layout_inline(ifc, container, cw, cb_h);
        let content = &mut self.tree.inlines[ifc as usize];
        let units: Vec<ColUnit> = content.lines.iter().map(|l| ColUnit { gap: 0.0, h: l.height }).collect();
        let target = balance_columns(&units, n);
        for (line, (col, y)) in content.lines.iter_mut().zip(fill_columns(&units, target, n)) {
            let dx = col as f32 * (cw + gap);
            let dy = y - line.y;
            for f in &mut content.frags[line.frags.start as usize..line.frags.end as usize] {
                f.x = clamp_len(f.x + dx);
                f.y = clamp_len(f.y + dy);
            }
            line.x = clamp_len(line.x + dx);
            line.y = y;
        }
        target
    }

    /// Places the block-level children of a box whose content box is `w` wide (positions
    /// relative to it).
    fn layout_children(&mut self, list: &[BoxId], w: f32, cb_h: Option<f32>, collapse_top: bool) -> Placed {
        let mut p = Placed::default();
        for &c in list {
            if self.tree.get(c).level == Level::OutOfFlow {
                // Sized against its containing block; at its static position, takes no space.
                self.layout_out_of_flow(c, w);
                let g = &mut self.tree.get_mut(c).geo;
                g.x = g.margin[3];
                g.y = clamp_len(p.cursor + p.strut.sum() + g.margin[0]);
                continue;
            }
            // Where the child will start, as far as it can be told before it is laid out: its own margin and the
            // ones of its first descendants collapse with the margins before it.
            let style = &self.tree.get(c).style;
            let clear = style.reset.clear;
            let mut est = p.strut;
            est.add(edges(style, w).margin[0].unwrap_or(0.0));
            est.merge(self.peek_top(c, w));
            let y_est = if !p.content && collapse_top { 0.0 } else { p.cursor + est.sum() };
            // Clearance: the border box starts below the floats it clears.
            let clearance = match self.bfcs.last() {
                Some(ex) if clear != Clear::None => {
                    let below = ex.clear_y(clear) - self.at.1;
                    (below.is_finite() && below > y_est).then_some(clamp_len(below))
                }
                _ => None,
            };
            let mut dx = 0.0;
            let mut fixed_y = clearance;
            let flow = if self.tree.get(c).level == Level::Block
                && self.is_bfc_root(c)
                && self.bfcs.last().is_some_and(|ex| ex.len() > 0)
            {
                // A formatting context root does not overlap the floats beside it.
                let y = clearance.unwrap_or(y_est);
                let (flow, y2, off) = self.layout_beside_floats(c, w, cb_h, y);
                dx = off;
                if y2 > y {
                    fixed_y = Some(y2);
                }
                flow
            } else {
                self.origin = (self.at.0, self.at.1 + clearance.unwrap_or(y_est));
                self.layout_block(c, w, cb_h)
            };
            let g = self.tree.get(c).geo;
            if let Some(y) = fixed_y {
                // The margins before a cleared box do not collapse with it (simplified, CSS 2.1 §9.5.2).
                p.content = true;
                p.cursor = y + border_box_height(&g);
                p.strut = Strut::default();
                p.strut.add(g.margin[2]);
                p.strut.merge(flow.bottom);
                let g = &mut self.tree.get_mut(c).geo;
                g.x = clamp_len(g.margin[3] + dx);
                g.y = clamp_len(y);
                continue;
            }
            p.strut.add(g.margin[0]);
            p.strut.merge(flow.top);
            // A child whose margins collapse with this box's top margin sits at its top.
            let y = if !p.content && collapse_top { 0.0 } else { p.cursor + p.strut.sum() };
            if flow.through {
                p.strut.add(g.margin[2]);
                p.strut.merge(flow.bottom);
            } else {
                if !p.content && collapse_top {
                    p.top = p.strut;
                }
                p.content = true;
                p.cursor = y + border_box_height(&g);
                p.strut = Strut::default();
                p.strut.add(g.margin[2]);
                p.strut.merge(flow.bottom);
            }
            let g = &mut self.tree.get_mut(c).geo;
            g.x = clamp_len(g.margin[3] + dx);
            g.y = clamp_len(y);
        }
        p
    }

    /// Lays out block-level formatting context root `c`, which does not overlap floats, starting at `y` (relative to
    /// the content box of the container, which is `w` wide): with an `auto` width it takes the room beside the
    /// floats, with another one it moves down until it fits. Returns the flow, the y it ended at and its offset
    /// from the left of the container.
    fn layout_beside_floats(&mut self, c: BoxId, w: f32, cb_h: Option<f32>, y: f32) -> (Flow, f32, f32) {
        let style = self.tree.get(c).style.clone();
        let replaced = matches!(self.tree.get(c).kind, BoxKind::Replaced { .. });
        let (x0, x1) = (self.at.0, self.at.0 + w);
        let top = self.at.1;
        let flow;
        let (end_y, left);
        if !replaced && size(style.reset.width, Some(w)).is_none() {
            // Room for at least its min-content width.
            let need = self.intrinsic(c).0 + fixed_margins(&style);
            let ex = self.bfcs.last();
            let (y2, l2, r2) = ex.map_or((top + y, x0, x1), |ex| fit_beside(ex, top + y, need, x0, x1));
            self.origin = (x0, y2);
            flow = self.layout_block(c, r2 - l2, cb_h);
            (end_y, left) = (y2 - top, l2);
        } else {
            self.origin = (x0, top + y);
            flow = self.layout_block(c, w, cb_h);
            let g = self.tree.get(c).geo;
            // Auto margins take what is left; they do not count.
            let need = g.border_box().width + fixed_margins(&style);
            let ex = self.bfcs.last();
            let (y2, l2, _) = ex.map_or((top + y, x0, x1), |ex| fit_beside(ex, top + y, need, x0, x1));
            (end_y, left) = (y2 - top, l2);
        }
        (flow, end_y, left - x0)
    }
}

/// Moves down from `y` (formatting context coordinates) until `need` px fit between the floats; returns the `y` and
/// the free span `(left, right)` there. Ends at the lowest float.
fn fit_beside(ex: &Exclusions, mut y: f32, need: f32, x0: f32, x1: f32) -> (f32, f32, f32) {
    for _ in 0..=ex.len() {
        let (l, r) = ex.free(y, 0.0, x0, x1);
        if r - l + 0.01 >= need {
            return (y, l, r);
        }
        match ex.next_bottom(y, 0.0) {
            Some(b) if b > y => y = b,
            _ => break,
        }
    }
    let (l, r) = ex.free(y, 0.0, x0, x1);
    (y, l, r)
}

/// Children placed in a block container.
#[derive(Default)]
struct Placed {
    /// Bottom of the last child that is not empty.
    cursor: f32,
    /// Margins after the cursor.
    strut: Strut,
    /// Margins that collapse with the container's top margin.
    top: Strut,
    /// Something other than margins was placed.
    content: bool,
}

/// See [`Layouter::is_bfc_root`].
pub(crate) fn is_bfc_root(tree: &BoxTree, id: BoxId) -> bool {
    let b = tree.get(id);
    let r = &b.style.reset;
    let clips = |o: Overflow| !matches!(o, Overflow::Visible | Overflow::Clip);
    Some(id) == tree.root
        || b.level != Level::Block
        || b.item
        || b.control != Control::None
        || matches!(b.kind, BoxKind::Replaced { .. })
        || !matches!(r.display, Display::Block | Display::ListItem)
        || clips(r.overflow_x)
        || clips(r.overflow_y)
}

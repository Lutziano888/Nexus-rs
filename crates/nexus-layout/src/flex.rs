//! Flexbox layout (CSS Flexbox §9, simplified; M8 design §3). The children of a flex container in the box tree are its
//! items (the layout builder blockifies them and wraps loose text in anonymous blocks).

use nexus_css::{AlignContent, AlignItems, AlignSelf, BoxSizing, Display, FlexDirection, FlexWrap, JustifyContent, Overflow, SizeC};

use crate::block::{border_box_height, edges, len, max_size, size, Fit};
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::{BoxId, Children, Control, Level};

/// Items per container that are flexed; later ones are not laid out (they keep their old place).
const MAX_ITEMS: usize = 1000;

/// An item of a flex line.
struct Item {
    id: BoxId,
    /// Margins in the order top, right, bottom, left; `None` is `auto`.
    margin: [Option<f32>; 4],
    grow: f32,
    shrink: f32,
    /// Flex base size, bounds and the clamped base size, all of the border box along the main axis.
    base: f32,
    min: f32,
    max: f32,
    hyp: f32,
    /// The final main size (border box) and the outer cross size (margin box).
    main: f32,
    cross: f32,
    /// Offsets of the margin box in the line: along the main axis and the cross axis.
    pos: f32,
    cross_pos: f32,
}

impl Item {
    /// The margins along the axis: (start, end); auto counts as 0.
    fn margins(&self, row: bool, main: bool) -> (f32, f32) {
        let [t, r, b, l] = self.margin.map(|m| m.unwrap_or(0.0));
        if row == main { (l, r) } else { (t, b) }
    }

    fn outer(&self, row: bool, size: f32) -> f32 {
        let (a, b) = self.margins(row, true);
        clamp_len(size + a + b)
    }
}

impl Layouter<'_> {
    pub(crate) fn is_flex(&self, id: BoxId) -> bool {
        matches!(self.tree.get(id).style.reset.display, Display::Flex | Display::InlineFlex)
            && matches!(self.tree.get(id).children, Children::Blocks(_))
    }

    /// The items of container `id`: in-flow children, ordered by `order` (stable), at most [`MAX_ITEMS`].
    pub(crate) fn flex_items(&self, id: BoxId) -> Vec<BoxId> {
        let Children::Blocks(list) = &self.tree.get(id).children else { return Vec::new() };
        let mut items: Vec<BoxId> = list.iter().copied().filter(|&c| self.tree.get(c).level != Level::OutOfFlow).collect();
        items.sort_by_key(|&c| self.tree.get(c).style.reset.order);
        items.truncate(MAX_ITEMS);
        items
    }

    pub(crate) fn gaps(&self, id: BoxId, w: f32) -> (f32, f32) {
        let r = &self.tree.get(id).style.reset;
        (clamp_len(len(r.column_gap, w)).max(0.0), clamp_len(len(r.row_gap, w)).max(0.0))
    }

    /// Min- and max-content width of the content box of flex container `id`.
    pub(crate) fn flex_sizes(&mut self, id: BoxId) -> (f32, f32) {
        let r = self.tree.get(id).style.reset.clone();
        let row = matches!(r.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let wrap = r.flex_wrap != FlexWrap::Nowrap;
        let (column_gap, _) = self.gaps(id, 0.0);
        let items = self.flex_items(id);
        let (mut sum_min, mut sum_max, mut max_min, mut max_max) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for &c in &items {
            let m = crate::atomic::fixed_margins(&self.tree.get(c).style);
            let (lo, hi) = self.intrinsic(c);
            let (lo, hi) = (lo + m, hi + m);
            sum_min += lo;
            sum_max += hi;
            max_min = max_min.max(lo);
            max_max = max_max.max(hi);
        }
        let gaps = column_gap * items.len().saturating_sub(1) as f32;
        let (min, max) = if row {
            (if wrap { max_min } else { sum_min + gaps }, sum_max + gaps)
        } else {
            (max_min, max_max)
        };
        (clamp_len(min), clamp_len(max.max(min)))
    }

    /// Lays out the items of flex container `id` in a content box `w` wide (`ch`: its definite height, `limits`: the
    /// least and greatest height of the content box); returns the height of the content.
    pub(crate) fn layout_flex(&mut self, id: BoxId, w: f32, ch: Option<f32>, limits: (f32, f32)) -> f32 {
        let style = self.tree.get(id).style.clone();
        let r = &style.reset;
        let row = matches!(r.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let reverse = matches!(r.flex_direction, FlexDirection::RowReverse | FlexDirection::ColumnReverse);
        let wrap = r.flex_wrap != FlexWrap::Nowrap;
        let (column_gap, row_gap) = self.gaps(id, w);
        let (main_gap, cross_gap) = if row { (column_gap, row_gap) } else { (row_gap, column_gap) };
        // The room along the main axis and across (`None`: not definite).
        let avail_main = if row { Some(w) } else { ch };
        let avail_cross = if row { ch } else { Some(w) };

        // Out-of-flow children sit at their static position.
        if let Children::Blocks(list) = &self.tree.get(id).children {
            for c in list.clone() {
                if self.tree.get(c).level == Level::OutOfFlow {
                    self.layout_out_of_flow(c, w);
                    let g = &mut self.tree.get_mut(c).geo;
                    g.x = g.margin[3];
                    g.y = g.margin[0];
                }
            }
        }

        let ids = self.flex_items(id);
        let mut items: Vec<Item> = Vec::with_capacity(ids.len());
        for &c in &ids {
            let st = self.tree.get(c).style.clone();
            let ir = &st.reset;
            let e = edges(&st, w);
            let (h_edges, v_edges) = (e.border[1] + e.border[3] + e.padding[1] + e.padding[3], e.border[0] + e.border[2] + e.padding[0] + e.padding[2]);
            let edge = if row { h_edges } else { v_edges };
            let border_box = ir.box_sizing == BoxSizing::BorderBox;
            let to_border = |v: f32| clamp_len(if border_box { v.max(edge) } else { v.max(0.0) + edge });
            let main_basis = if row { size(ir.width, Some(w)) } else { size(ir.height, avail_main) };
            let basis = match ir.flex_basis {
                SizeC::Auto => main_basis,
                // A percentage of nothing definite is `content` (CSS Flexbox §7.2.3).
                _ if ir.flex_basis_pct && avail_main.is_none() => None,
                b => size(b, avail_main),
            };
            // Min/max of the border box along the main axis.
            let (min_s, max_s) = if row {
                (size(ir.min_width, Some(w)), max_size(ir.max_width, Some(w)))
            } else {
                (size(ir.min_height, avail_main), max_size(ir.max_height, avail_main))
            };
            let mut item = Item {
                id: c,
                margin: e.margin,
                grow: ir.flex_grow.0.max(0.0),
                shrink: ir.flex_shrink.0.max(0.0),
                base: 0.0,
                min: 0.0,
                max: f32::INFINITY,
                hyp: 0.0,
                main: 0.0,
                cross: 0.0,
                pos: 0.0,
                cross_pos: 0.0,
            };
            let margins = item.margins(row, true);
            // The min-content width ignores a `width` (the automatic minimum is the smaller of the two), the
            // max-content width is the preferred one.
            let (lo_c, hi_c) = if row {
                let (lo, hi) = self.intrinsic(c);
                if matches!(self.tree.get(c).kind, crate::tree::BoxKind::Replaced { .. }) {
                    (lo, hi)
                } else {
                    (self.content_sizes(c).0 + h_edges, hi)
                }
            } else {
                (0.0, 0.0)
            };
            // Along a column the height of the content: it is the base size of an `auto` basis, and the automatic
            // minimum of a flexible item (`flex: 1` has a basis of 0, but the item does not get smaller than its content).
            let overflow_visible = matches!(ir.overflow_y, Overflow::Visible);
            let wants_min = !row && min_s.is_none() && overflow_visible && basis.is_some_and(|v| v <= 0.5 || avail_main.is_some() || limits.1.is_finite());
            let measured = if !row && (basis.is_none() || wants_min) {
                // Measure the height at the width the item will get.
                let cross_w = (w - item.margins(row, false).0 - item.margins(row, false).1).max(0.0);
                // As it is laid out later: a stretched item gets the full width (percentages inside resolve
                // against it), any other one its fit-content width.
                let align = match ir.align_self {
                    AlignSelf::Auto => r.align_items,
                    AlignSelf::Stretch => AlignItems::Stretch,
                    AlignSelf::FlexStart => AlignItems::FlexStart,
                    AlignSelf::FlexEnd => AlignItems::FlexEnd,
                    AlignSelf::Center => AlignItems::Center,
                };
                if align == AlignItems::Stretch && size(ir.width, Some(w)).is_none() {
                    self.forced_width = Some(cross_w);
                    self.layout_box(c, cross_w, None, Fit::Block);
                } else {
                    self.forced_width = None;
                    self.layout_box(c, cross_w, None, Fit::Shrink(cross_w));
                }
                self.forced_width = None;
                Some(border_box_height(&self.tree.get(c).geo))
            } else {
                None
            };
            item.base = match basis {
                Some(v) => to_border(v),
                None if row => hi_c,
                None => measured.unwrap_or(0.0),
            };
            let _ = margins;
            item.min = match min_s {
                Some(v) => to_border(v),
                None if row && !matches!(ir.overflow_x, Overflow::Visible) => 0.0,
                // The automatic minimum: the min-content width, but not more than a definite width.
                None if row => main_basis.map_or(lo_c, |v| lo_c.min(to_border(v))),
                // Column: the content height, but not more than a definite height.
                None if overflow_visible => measured.map_or(0.0, |m| main_basis.map_or(m, |v| m.min(to_border(v)))),
                None => 0.0,
            };
            item.max = max_s.map_or(f32::INFINITY, to_border);
            item.hyp = clamp_len(item.base.clamp(item.min.min(item.max), item.max));
            items.push(item);
        }

        // Lines.
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut cur: Vec<usize> = Vec::new();
        let mut used = 0.0f32;
        for (k, it) in items.iter().enumerate() {
            let outer = it.outer(row, it.hyp);
            let fits = match avail_main {
                Some(a) if wrap => cur.is_empty() || used + main_gap + outer <= a + 0.01,
                _ => true,
            };
            if !fits {
                lines.push(std::mem::take(&mut cur));
                used = 0.0;
            }
            used = if cur.is_empty() { outer } else { used + main_gap + outer };
            cur.push(k);
        }
        if !cur.is_empty() {
            lines.push(cur);
        }

        // A column as high as its content is as high as `min-height` and `max-height` let it, and its items share that
        // out (Flexbox §9.2 step 4, §9.3 step 5).
        let avail_main = avail_main.or_else(|| {
            let [line] = &lines[..] else { return None };
            let sum = line.iter().map(|&k| items[k].outer(row, items[k].hyp)).sum::<f32>() + main_gap * line.len().saturating_sub(1) as f32;
            let room = sum.min(limits.1).max(limits.0);
            (room != sum).then_some(room)
        });

        // Flexible lengths of each line (Flexbox §9.7).
        for line in &lines {
            self.resolve_flexible(&mut items, line, avail_main, main_gap, row);
        }

        // Lay out each item with its main size; its outer cross size follows.
        let container_align = r.align_items;
        for it in items.iter_mut() {
            let st = self.tree.get(it.id).style.clone();
            let align = match st.reset.align_self {
                AlignSelf::Auto => container_align,
                AlignSelf::Stretch => AlignItems::Stretch,
                AlignSelf::FlexStart => AlignItems::FlexStart,
                AlignSelf::FlexEnd => AlignItems::FlexEnd,
                AlignSelf::Center => AlignItems::Center,
            };
            let (cm0, cm1) = it.margins(row, false);
            if row {
                self.forced_width = Some(it.main);
                // A single-line container with a definite height stretches an `auto`-height item to it, and that
                // height is definite for what is inside (`height: 100%` of a stretched item).
                let it_cm = it.margin;
                if let (AlignItems::Stretch, false, Some(h), true) = (align, wrap, ch, matches!(st.reset.height, SizeC::Auto)) {
                    if let (Some(a), Some(b)) = (it_cm[0], it_cm[2]) {
                        self.forced_height = Some((h - a - b).max(0.0));
                    }
                }
                // A percentage height of the item refers to the container's content height when that is definite.
                self.layout_box(it.id, clamp_len(it.main + cm0 * 0.0), ch, Fit::Block);
                self.forced_width = None;
                self.forced_height = None;
                let g = &self.tree.get(it.id).geo;
                it.cross = clamp_len(border_box_height(g) + cm0 + cm1);
            } else {
                let cross_w = (w - cm0 - cm1).max(0.0);
                let stretch = align == AlignItems::Stretch && size(st.reset.width, Some(w)).is_none();
                if stretch {
                    self.forced_width = Some(cross_w);
                    self.layout_box(it.id, cross_w, None, Fit::Block);
                    self.forced_width = None;
                } else {
                    self.layout_box(it.id, cross_w, None, Fit::Shrink(cross_w));
                }
                self.give_height(it.id, it.main, cross_w);
                let g = &self.tree.get(it.id).geo;
                it.cross = clamp_len(g.border_box().width + cm0 + cm1);
            }
        }

        // Cross size of the lines.
        let mut line_cross: Vec<f32> = lines
            .iter()
            .map(|line| line.iter().map(|&k| items[k].cross).fold(0.0f32, f32::max))
            .collect();
        // Only the line of a container that cannot wrap is as high as the container (CSS Flexbox §9.4 step 8).
        if lines.len() == 1 && !wrap {
            if let Some(a) = avail_cross {
                line_cross[0] = a;
            } else if row {
                // The cross size of a single line is clamped to the container's min/max height (CSS Flexbox §9.4 step 8):
                // `min-height` on an `auto`-height container makes its items stretch to it.
                let e = crate::block::edges(&style, w);
                let v_edges = e.border[0] + e.border[2] + e.padding[0] + e.padding[2];
                let content = |v: f32| if r.box_sizing == BoxSizing::BorderBox { (v - v_edges).max(0.0) } else { v.max(0.0) };
                if let Some(m) = max_size(r.max_height, None) {
                    line_cross[0] = line_cross[0].min(content(m));
                }
                if let Some(m) = size(r.min_height, None) {
                    line_cross[0] = line_cross[0].max(content(m));
                }
            }
        }
        let total_cross_gaps = cross_gap * lines.len().saturating_sub(1) as f32;
        let used_cross: f32 = line_cross.iter().sum::<f32>() + total_cross_gaps;
        let cross_size = avail_cross.unwrap_or(used_cross);
        // `align-content` shares out what is left across lines (only with several lines or a wrap container).
        let free_cross = (cross_size - used_cross).max(0.0);
        let (mut cross_start, mut cross_extra) = (0.0f32, 0.0f32);
        let n_lines = lines.len().max(1) as f32;
        if lines.len() > 1 || wrap {
            match r.align_content {
                AlignContent::Stretch => {
                    for c in &mut line_cross {
                        *c += free_cross / n_lines;
                    }
                }
                AlignContent::FlexStart => {}
                AlignContent::FlexEnd => cross_start = free_cross,
                AlignContent::Center => cross_start = free_cross / 2.0,
                AlignContent::SpaceBetween => cross_extra = if n_lines > 1.0 { free_cross / (n_lines - 1.0) } else { 0.0 },
                AlignContent::SpaceAround => {
                    cross_extra = free_cross / n_lines;
                    cross_start = cross_extra / 2.0;
                }
                AlignContent::SpaceEvenly => {
                    cross_extra = free_cross / (n_lines + 1.0);
                    cross_start = cross_extra;
                }
            }
        }

        // Positions: main axis by `justify-content` and auto margins, cross axis by `align-self`.
        let mut y_cross = cross_start;
        for (li, line) in lines.iter().enumerate() {
            let lc = line_cross[li];
            let n = line.len();
            let outer_sum: f32 = line.iter().map(|&k| items[k].outer(row, items[k].main)).sum::<f32>() + main_gap * n.saturating_sub(1) as f32;
            let free_raw = avail_main.map_or(0.0, |a| a - outer_sum);
            let free = free_raw.max(0.0);
            let n_auto: usize = line
                .iter()
                .map(|&k| {
                    let m = items[k].margin;
                    if row { usize::from(m[3].is_none()) + usize::from(m[1].is_none()) } else { usize::from(m[0].is_none()) + usize::from(m[2].is_none()) }
                })
                .sum();
            let (mut start, mut between) = (0.0f32, 0.0f32);
            if n_auto == 0 {
                match r.justify_content {
                    JustifyContent::FlexStart => {}
                    // Overflowing items are centered / end-aligned too (the default is "unsafe" alignment).
                    JustifyContent::FlexEnd => start = free_raw,
                    JustifyContent::Center => start = free_raw / 2.0,
                    JustifyContent::SpaceBetween => between = if n > 1 { free / (n - 1) as f32 } else { 0.0 },
                    JustifyContent::SpaceAround => {
                        between = free / n as f32;
                        start = between / 2.0;
                    }
                    JustifyContent::SpaceEvenly => {
                        between = free / (n + 1) as f32;
                        start = between;
                    }
                }
            }
            let auto_share = if n_auto > 0 { free / n_auto as f32 } else { 0.0 };
            let mut at = start;
            for &k in line {
                let it = &mut items[k];
                // Resolve auto margins on the main axis.
                let m = it.margin;
                let (ms, me) = if row { (m[3], m[1]) } else { (m[0], m[2]) };
                let (ms, me) = (ms.unwrap_or(auto_share), me.unwrap_or(auto_share));
                it.pos = at + ms;
                at += ms + it.main + me + main_gap + between;
                // Cross axis.
                let st = self.tree.get(it.id).style.clone();
                let align = match st.reset.align_self {
                    AlignSelf::Auto => container_align,
                    AlignSelf::Stretch => AlignItems::Stretch,
                    AlignSelf::FlexStart => AlignItems::FlexStart,
                    AlignSelf::FlexEnd => AlignItems::FlexEnd,
                    AlignSelf::Center => AlignItems::Center,
                };
                let cm = if row { [m[0], m[2]] } else { [m[3], m[1]] };
                let cross_outer = it.cross;
                // Auto margins never take a negative share; `center` and `flex-end` do overflow on the start side.
                let raw_room = lc - cross_outer;
                let room = raw_room.max(0.0);
                let fixed = (cm[0].unwrap_or(0.0), cm[1].unwrap_or(0.0));
                let offset = match (cm[0], cm[1]) {
                    (None, None) => room / 2.0,
                    (None, Some(_)) => room,
                    (Some(_), None) => 0.0,
                    _ => match align {
                        AlignItems::Stretch | AlignItems::FlexStart => 0.0,
                        AlignItems::FlexEnd => raw_room,
                        AlignItems::Center => raw_room / 2.0,
                    },
                };
                it.cross_pos = y_cross + offset + fixed.0;
                // Stretch an item whose cross size is auto to the line.
                if row && align == AlignItems::Stretch && size(st.reset.height, ch).is_none() && cm[0].is_some() && cm[1].is_some() {
                    let want = lc - fixed.0 - fixed.1;
                    if want > border_box_height(&self.tree.get(it.id).geo) {
                        self.give_height(it.id, want, clamp_len(it.main));
                    }
                }
            }
            y_cross += lc + cross_gap + cross_extra;
        }

        // Geometry of the items (relative to the content box); reversed directions mirror the main axis.
        let main_total = if reverse { avail_main.unwrap_or_else(|| items.iter().map(|i| i.pos + i.main).fold(0.0, f32::max)) } else { 0.0 };
        for it in &items {
            let m = it.margin.map(|v| v.unwrap_or(0.0));
            let main_pos = if reverse { main_total - it.pos - it.main } else { it.pos };
            let g = &mut self.tree.get_mut(it.id).geo;
            if row {
                (g.x, g.y) = (clamp_len(main_pos), clamp_len(it.cross_pos));
            } else {
                (g.x, g.y) = (clamp_len(it.cross_pos), clamp_len(main_pos));
            }
            g.margin = m;
        }
        let height = if row { used_cross } else { avail_main.unwrap_or_else(|| lines.iter().map(|l| l.iter().map(|&k| items[k].outer(false, items[k].main)).sum::<f32>() + main_gap * l.len().saturating_sub(1) as f32).fold(0.0, f32::max)) };
        clamp_len(height)
    }

    /// Gives item `id`, laid out already in a container `cb_w` wide, the border box height `h` its container found for
    /// it. That height is definite for what is inside (CSS Flexbox §9.8): content that uses it is laid out again.
    pub(crate) fn give_height(&mut self, id: BoxId, h: f32, cb_w: f32) {
        let b = self.tree.get(id);
        let now = border_box_height(&b.geo);
        let width = b.geo.border_box().width;
        if (h - now).abs() > 0.01 && self.uses_height(id) {
            self.forced_width = Some(width);
            self.forced_height = Some(h);
            self.layout_box(id, cb_w, None, Fit::Block);
            self.forced_width = None;
            self.forced_height = None;
        }
        let g = &mut self.tree.get_mut(id).geo;
        let v_edges = border_box_height(g) - g.height;
        g.height = clamp_len((h - v_edges).max(0.0));
    }

    /// Whether what is inside `id` depends on its height.
    fn uses_height(&self, id: BoxId) -> bool {
        if self.is_flex(id) || self.is_grid(id) || self.tree.get(id).control != Control::None {
            return true;
        }
        let Children::Blocks(list) = &self.tree.get(id).children else { return false };
        list.iter().any(|&c| {
            let h = self.tree.get(c).style.reset.height;
            size(h, None).is_none() && size(h, Some(1.0)).is_some()
        })
    }

    /// Resolves the flexible lengths of the items `line` of a container with `avail` px along the main axis.
    fn resolve_flexible(&mut self, items: &mut [Item], line: &[usize], avail: Option<f32>, gap: f32, row: bool) {
        let gaps = gap * line.len().saturating_sub(1) as f32;
        let Some(avail) = avail else {
            for &k in line {
                items[k].main = items[k].hyp;
            }
            return;
        };
        let margins = |it: &Item| {
            let (a, b) = it.margins(row, true);
            a + b
        };
        let hyp_sum: f32 = line.iter().map(|&k| items[k].hyp + margins(&items[k])).sum::<f32>() + gaps;
        let grow = hyp_sum < avail;
        let mut frozen = vec![false; line.len()];
        for (i, &k) in line.iter().enumerate() {
            let it = &mut items[k];
            it.main = it.base;
            let factor = if grow { it.grow } else { it.shrink };
            if factor == 0.0 || (grow && it.base > it.hyp) || (!grow && it.base < it.hyp) {
                it.main = it.hyp;
                frozen[i] = true;
            }
        }
        for _ in 0..=line.len() {
            if frozen.iter().all(|f| *f) {
                break;
            }
            let used: f32 = line
                .iter()
                .enumerate()
                .map(|(i, &k)| if frozen[i] { items[k].main } else { items[k].base } + margins(&items[k]))
                .sum::<f32>()
                + gaps;
            let free = avail - used;
            let factor_sum: f32 = line.iter().enumerate().filter(|(i, _)| !frozen[*i]).map(|(_, &k)| if grow { items[k].grow } else { items[k].shrink * items[k].base }).sum();
            let mut violation = 0.0f32;
            let mut target = vec![0.0f32; line.len()];
            for (i, &k) in line.iter().enumerate() {
                if frozen[i] {
                    continue;
                }
                let it = &items[k];
                let share = if grow {
                    let f = if factor_sum < 1.0 { free * factor_sum } else { free };
                    if factor_sum > 0.0 { f * it.grow / factor_sum } else { 0.0 }
                } else if factor_sum > 0.0 {
                    free * it.shrink * it.base / factor_sum
                } else {
                    0.0
                };
                let t = clamp_len(it.base + share).max(0.0);
                let clamped = t.clamp(it.min.min(it.max), it.max);
                violation += clamped - t;
                target[i] = clamped;
            }
            for (i, &k) in line.iter().enumerate() {
                if frozen[i] {
                    continue;
                }
                let it = &mut items[k];
                let t = target[i];
                let unclamped_below = t > it.min.min(it.max) && t < it.max;
                it.main = t;
                // Freeze all when nothing is violated; else the ones on the violated side.
                let clamp_min = t <= it.min.min(it.max) + f32::EPSILON;
                let clamp_max = t >= it.max - f32::EPSILON;
                frozen[i] = violation == 0.0 || (violation > 0.0 && clamp_min) || (violation < 0.0 && clamp_max) || (!unclamped_below && false);
            }
        }
        for &k in line {
            items[k].main = clamp_len(items[k].main).max(0.0);
        }
    }
}

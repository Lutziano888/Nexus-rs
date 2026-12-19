//! Grid layout (CSS Grid, simplified; M9 design): explicit and implicit tracks (`px`, `%`, `fr`, `auto`, `min-content`,
//! `max-content`, `minmax()`, `repeat()` with a count or `auto-fill`/`auto-fit`), placement by line numbers and `span`
//! with automatic placement (`grid-auto-flow: row | column`), gaps, and `justify`/`align` for items and tracks.

use nexus_css::{AlignContent, AlignItems, AlignSelf, Display, GridAutoFlow, GridLine, JustifyContent, RepeatCount};
use nexus_css::{TrackBoundC, TrackEntryC, TrackSizeC};

use crate::block::{border_box_height, edges, size, Fit};
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::{BoxId, BoxKind, Children};

const MAX_TRACKS: usize = 1000;

/// A track bound with its percentage resolved.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Bound {
    Auto,
    Min,
    Max,
    Px(f32),
    Fr(f32),
}

/// A track while it is sized.
#[derive(Clone, Copy, Debug)]
struct Track {
    min: Bound,
    max: Bound,
    base: f32,
    limit: f32,
}

/// An item with its grid area (0-based track indexes, spans) and what it contributes to the tracks.
struct Item {
    id: BoxId,
    col: usize,
    cols: usize,
    row: usize,
    rows: usize,
    margin: [f32; 4],
    /// Min- and max-content contribution along the axis being sized.
    contrib: (f32, f32),
    /// Border box size after the layout.
    width: f32,
    height: f32,
}

fn resolve_bound(b: &TrackBoundC, avail: Option<f32>) -> Bound {
    match b {
        TrackBoundC::Auto => Bound::Auto,
        TrackBoundC::MinContent => Bound::Min,
        TrackBoundC::MaxContent => Bound::Max,
        TrackBoundC::Fr(f) => Bound::Fr(f.0.max(0.0)),
        TrackBoundC::Lp(lp) => match (lp.pct.0 != 0.0, avail) {
            (false, _) => Bound::Px(clamp_len(lp.px.0).max(0.0)),
            (true, Some(a)) => Bound::Px(clamp_len(lp.px.0 + lp.pct.0 * a / 100.0).max(0.0)),
            (true, None) => Bound::Auto,
        },
    }
}

fn track_of(t: &TrackSizeC, avail: Option<f32>) -> Track {
    Track { min: resolve_bound(&t.min, avail), max: resolve_bound(&t.max, avail), base: 0.0, limit: 0.0 }
}

/// Where the area `name` of the template is: first row, rows, first column, columns.
fn area_rect(areas: &[Vec<Option<std::sync::Arc<str>>>], name: &str) -> Option<(usize, usize, usize, usize)> {
    let (mut r0, mut r1, mut c0, mut c1) = (usize::MAX, 0, usize::MAX, 0);
    for (r, row) in areas.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.as_deref() == Some(name) {
                (r0, r1, c0, c1) = (r0.min(r), r1.max(r + 1), c0.min(c), c1.max(c + 1));
            }
        }
    }
    if r0 == usize::MAX { None } else { Some((r0, r1 - r0, c0, c1 - c0)) }
}

/// The 0-based line index of line number `n` (negative: from the end) in `count` explicit tracks.
fn line_index(n: i32, count: usize) -> i64 {
    if n > 0 { n as i64 - 1 } else { count as i64 + 1 + n as i64 }
}

/// Start (0-based, if definite) and span in one axis from the start and end lines.
fn span_of(start: GridLine, end: GridLine, count: usize) -> (Option<usize>, usize) {
    let idx = |n: i32| line_index(n, count).clamp(0, MAX_TRACKS as i64) as usize;
    match (start, end) {
        (GridLine::Line(a), GridLine::Line(b)) => {
            let (a, b) = (idx(a), idx(b));
            (Some(a.min(b)), a.abs_diff(b).max(1))
        }
        (GridLine::Line(a), GridLine::Span(n)) => (Some(idx(a)), n as usize),
        (GridLine::Line(a), GridLine::Auto) => (Some(idx(a)), 1),
        (GridLine::Span(n), GridLine::Line(b)) => (Some(idx(b).saturating_sub(n as usize)), n as usize),
        (GridLine::Auto, GridLine::Line(b)) => (Some(idx(b).saturating_sub(1)), 1),
        (GridLine::Span(n), _) | (_, GridLine::Span(n)) => (None, n as usize),
        (GridLine::Auto, GridLine::Auto) => (None, 1),
    }
}

impl Layouter<'_> {
    pub(crate) fn is_grid(&self, id: BoxId) -> bool {
        matches!(self.tree.get(id).style.reset.display, Display::Grid | Display::InlineGrid)
            && matches!(self.tree.get(id).children, Children::Blocks(_))
    }

    /// The tracks of a template: `repeat()` expanded, with the range of `auto-fit` tracks.
    fn explicit_tracks(&self, entries: &[TrackEntryC], avail: Option<f32>, gap: f32) -> (Vec<Track>, Option<std::ops::Range<usize>>) {
        let mut out: Vec<Track> = Vec::new();
        let mut fit = None;
        for e in entries {
            match e {
                TrackEntryC::Track(t) => out.push(track_of(t, avail)),
                TrackEntryC::Repeat(count, ts) => {
                    let one: Vec<Track> = ts.iter().map(|t| track_of(t, avail)).collect();
                    let n = match count {
                        RepeatCount::Count(n) => *n as usize,
                        RepeatCount::AutoFill | RepeatCount::AutoFit => {
                            // As many as fit with their definite sizes.
                            let size_of = |t: &Track| match (t.min, t.max) {
                                (Bound::Px(a), Bound::Px(b)) => Some(a.max(b)),
                                (Bound::Px(a), _) => Some(a),
                                (_, Bound::Px(b)) => Some(b),
                                _ => None,
                            };
                            let sizes: Option<Vec<f32>> = one.iter().map(size_of).collect();
                            match (avail, sizes) {
                                (Some(a), Some(s)) if !s.is_empty() => {
                                    let per = s.iter().sum::<f32>() + gap * s.len() as f32;
                                    ((a + gap) / per.max(1.0)).floor().max(1.0) as usize
                                }
                                _ => 1,
                            }
                        }
                    };
                    let start = out.len();
                    for _ in 0..n.min(MAX_TRACKS) {
                        out.extend(one.iter().copied());
                        if out.len() >= MAX_TRACKS {
                            break;
                        }
                    }
                    if *count == RepeatCount::AutoFit {
                        fit = Some(start..out.len());
                    }
                }
            }
            if out.len() >= MAX_TRACKS {
                out.truncate(MAX_TRACKS);
                break;
            }
        }
        (out, fit)
    }

    /// Places the items of grid container `id` (row-major flow; a column flow is placed transposed and swapped).
    /// Returns the items and the number of columns and rows (at least the explicit ones).
    fn grid_place(&self, id: BoxId, ncols: usize, nrows: usize) -> (Vec<Item>, usize, usize) {
        let r = &self.tree.get(id).style.reset;
        let column_flow = r.grid_auto_flow == GridAutoFlow::Column;
        let ids = self.flex_items(id);
        // Per item: (column start, column span, row start, row span) in the flow's own axes.
        let (flow_cols, _flow_rows) = if column_flow { (nrows, ncols) } else { (ncols, nrows) };
        let mut specs: Vec<(Option<usize>, usize, Option<usize>, usize)> = Vec::with_capacity(ids.len());
        for &c in &ids {
            let s = &self.tree.get(c).style.reset;
            let (mut cs, mut cn) = span_of(s.grid_column_start, s.grid_column_end, ncols);
            let (mut rs, mut rn) = span_of(s.grid_row_start, s.grid_row_end, nrows);
            // A named area of the container's `grid-template-areas`.
            if let Some(name) = &s.grid_area_name
                && let Some((r0, rcount, c0, ccount)) = area_rect(&r.grid_template_areas, name)
            {
                (cs, cn, rs, rn) = (Some(c0), ccount, Some(r0), rcount);
            }
            specs.push(if column_flow { (rs, rn, cs, cn) } else { (cs, cn, rs, rn) });
        }
        let mut width = flow_cols.max(1);
        for s in &specs {
            width = width.max(s.1.min(MAX_TRACKS));
            if let Some(c) = s.0 {
                width = width.max((c + s.1).min(MAX_TRACKS));
            }
        }
        let mut occ: Vec<Vec<bool>> = Vec::new();
        let free = |occ: &Vec<Vec<bool>>, r: usize, c: usize, rn: usize, cn: usize| {
            (r..r + rn).all(|y| (c..c + cn).all(|x| !occ.get(y).and_then(|row| row.get(x)).copied().unwrap_or(false)))
        };
        let mark = |occ: &mut Vec<Vec<bool>>, r: usize, c: usize, rn: usize, cn: usize| {
            for y in r..(r + rn).min(MAX_TRACKS) {
                if occ.len() <= y {
                    occ.resize(y + 1, Vec::new());
                }
                if occ[y].len() < (c + cn).min(MAX_TRACKS) {
                    occ[y].resize((c + cn).min(MAX_TRACKS), false);
                }
                for x in c..(c + cn).min(MAX_TRACKS) {
                    occ[y][x] = true;
                }
            }
        };
        let mut pos: Vec<Option<(usize, usize)>> = vec![None; specs.len()];
        // Items with both lines definite.
        for (k, &(cs, cn, rs, rn)) in specs.iter().enumerate() {
            if let (Some(c), Some(r)) = (cs, rs) {
                mark(&mut occ, r, c, rn, cn);
                pos[k] = Some((r, c));
            }
        }
        // The rest by the cursor (sparse).
        let (mut cur_r, mut cur_c) = (0usize, 0usize);
        for (k, &(cs, cn, rs, rn)) in specs.iter().enumerate() {
            if pos[k].is_some() {
                continue;
            }
            let found = if let Some(r) = rs {
                // A definite row: the first column where it fits.
                (0..MAX_TRACKS).find(|&c| c + cn <= width.max(cn) && free(&occ, r, c, rn, cn)).map(|c| (r, c))
            } else if let Some(c) = cs {
                if c < cur_c {
                    cur_r += 1;
                }
                (cur_r..cur_r + MAX_TRACKS).find(|&r| free(&occ, r, c, rn, cn)).map(|r| (r, c))
            } else {
                let mut at = None;
                'search: for r in cur_r..cur_r + MAX_TRACKS {
                    let from = if r == cur_r { cur_c } else { 0 };
                    for c in from..width {
                        if c + cn <= width && free(&occ, r, c, rn, cn) {
                            at = Some((r, c));
                            break 'search;
                        }
                    }
                }
                at
            };
            let Some((r, c)) = found else { continue };
            mark(&mut occ, r, c, rn, cn);
            pos[k] = Some((r, c));
            (cur_r, cur_c) = (r, c + cn);
        }
        let mut items = Vec::new();
        let (mut ncols_used, mut nrows_used) = (ncols, nrows);
        for (k, &c) in ids.iter().enumerate() {
            let Some((r, col)) = pos[k] else { continue };
            let (_, cn, _, rn) = specs[k];
            // Back to columns and rows.
            let (col, cols, row, rows) = if column_flow { (r, rn, col, cn) } else { (col, cn, r, rn) };
            let (col, row) = (col.min(MAX_TRACKS - 1), row.min(MAX_TRACKS - 1));
            let (cols, rows) = (cols.clamp(1, MAX_TRACKS - col), rows.clamp(1, MAX_TRACKS - row));
            ncols_used = ncols_used.max(col + cols);
            nrows_used = nrows_used.max(row + rows);
            items.push(Item { id: c, col, cols, row, rows, margin: [0.0; 4], contrib: (0.0, 0.0), width: 0.0, height: 0.0 });
        }
        (items, ncols_used.min(MAX_TRACKS), nrows_used.min(MAX_TRACKS))
    }

    /// Sizes the tracks of one axis (CSS Grid §12, simplified). `along` gives each item's track range and contribution;
    /// `avail`: the room (`None`: indefinite, tracks get their max-content size); `stretch`: auto tracks take what is left.
    fn size_tracks(tracks: &mut [Track], spans: &[(usize, usize, (f32, f32))], avail: Option<f32>, gap: f32, stretch: bool) -> f32 {
        for t in tracks.iter_mut() {
            t.base = if let Bound::Px(v) = t.min { v } else { 0.0 };
            t.limit = match t.max {
                Bound::Px(v) => v.max(t.base),
                _ => t.base,
            };
        }
        let flexible = |t: &Track| matches!(t.max, Bound::Fr(_));
        // Items with one track, then those that span several.
        for spanning in [false, true] {
            for &(start, n, (lo, hi)) in spans.iter().filter(|s| (s.1 > 1) == spanning) {
                let range = start..(start + n).min(tracks.len());
                let gaps = gap * (range.len().saturating_sub(1)) as f32;
                // Minimum contribution: tracks whose minimum is not a length.
                let growable: Vec<usize> = range.clone().filter(|&k| !matches!(tracks[k].min, Bound::Px(_))).collect();
                let want_min = |t: &Track| match t.min {
                    Bound::Max => hi,
                    _ => lo,
                };
                if !growable.is_empty() {
                    let have: f32 = range.clone().map(|k| tracks[k].base).sum::<f32>() + gaps;
                    let need = if n == 1 { want_min(&tracks[growable[0]]) } else { lo };
                    if need > have {
                        let add = (need - have) / growable.len() as f32;
                        for &k in &growable {
                            tracks[k].base = clamp_len(tracks[k].base + add);
                        }
                    }
                }
                // Maximum contribution: tracks whose maximum is content-based or flexible.
                let wide: Vec<usize> = range.clone().filter(|&k| !matches!(tracks[k].max, Bound::Px(_))).collect();
                if !wide.is_empty() {
                    let have: f32 = range.clone().map(|k| tracks[k].limit.max(tracks[k].base)).sum::<f32>() + gaps;
                    let need = if n == 1 && matches!(tracks[wide[0]].max, Bound::Min) { lo } else { hi };
                    if need > have {
                        let add = (need - have) / wide.len() as f32;
                        for &k in &wide {
                            tracks[k].limit = clamp_len(tracks[k].limit.max(tracks[k].base) + add);
                        }
                    }
                }
            }
        }
        for t in tracks.iter_mut() {
            t.limit = t.limit.max(t.base);
        }
        let gaps = gap * tracks.len().saturating_sub(1) as f32;
        let Some(avail) = avail else {
            // Indefinite: every track is as large as its content wants.
            for t in tracks.iter_mut() {
                t.base = t.limit;
            }
            return clamp_len(tracks.iter().map(|t| t.base).sum::<f32>() + gaps);
        };
        // Maximize the tracks that are not flexible up to their limits.
        let mut free = avail - tracks.iter().map(|t| t.base).sum::<f32>() - gaps;
        if free > 0.0 {
            let mut open: Vec<usize> = (0..tracks.len()).filter(|&k| !flexible(&tracks[k]) && tracks[k].limit > tracks[k].base).collect();
            for _ in 0..=tracks.len() {
                if open.is_empty() || free <= 0.0 {
                    break;
                }
                let share = free / open.len() as f32;
                let mut used = 0.0;
                for &k in &open {
                    let add = share.min(tracks[k].limit - tracks[k].base);
                    tracks[k].base += add;
                    used += add;
                }
                free -= used;
                open.retain(|&k| tracks[k].limit > tracks[k].base + 1e-3);
            }
        }
        // Flexible tracks share the rest by their factors, none below its content minimum.
        let fr_tracks: Vec<usize> = (0..tracks.len()).filter(|&k| flexible(&tracks[k])).collect();
        if !fr_tracks.is_empty() {
            let mut fixed = vec![false; tracks.len()];
            let mut fr_size = 0.0;
            for _ in 0..=fr_tracks.len() {
                let left = avail - gaps - (0..tracks.len()).filter(|&k| !flexible(&tracks[k]) || fixed[k]).map(|k| tracks[k].base).sum::<f32>();
                let sum: f32 = fr_tracks.iter().filter(|&&k| !fixed[k]).map(|&k| if let Bound::Fr(f) = tracks[k].max { f } else { 0.0 }).sum();
                if sum <= 0.0 {
                    break;
                }
                fr_size = (left / sum.max(1.0)).max(0.0);
                let mut changed = false;
                for &k in &fr_tracks {
                    if let Bound::Fr(f) = tracks[k].max {
                        if !fixed[k] && fr_size * f < tracks[k].base {
                            fixed[k] = true;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            for &k in &fr_tracks {
                if let Bound::Fr(f) = tracks[k].max {
                    if !fixed[k] {
                        tracks[k].base = clamp_len(fr_size * f).max(tracks[k].base);
                    }
                }
            }
        } else if stretch {
            // `auto` tracks take what is left.
            let free = avail - tracks.iter().map(|t| t.base).sum::<f32>() - gaps;
            let autos: Vec<usize> = (0..tracks.len()).filter(|&k| tracks[k].max == Bound::Auto).collect();
            if free > 0.0 && !autos.is_empty() {
                let add = free / autos.len() as f32;
                for &k in &autos {
                    tracks[k].base += add;
                }
            }
        }
        clamp_len(tracks.iter().map(|t| t.base).sum::<f32>() + gaps)
    }

    /// Min- and max-content width of the content box of grid container `id`.
    pub(crate) fn grid_sizes(&mut self, id: BoxId) -> (f32, f32) {
        let r = self.tree.get(id).style.reset.clone();
        let (cgap, _) = self.gaps(id, 0.0);
        let (mut cols, _) = self.explicit_tracks(&r.grid_template_columns, None, cgap);
        let (rows, _) = self.explicit_tracks(&r.grid_template_rows, None, 0.0);
        let area_cols = r.grid_template_areas.first().map_or(0, Vec::len);
        let (mut items, ncols, nrows) = self.grid_place(id, cols.len().max(area_cols), rows.len().max(r.grid_template_areas.len()));
        let _ = nrows;
        self.grow_tracks(&mut cols, &r.grid_auto_columns, ncols);
        for it in items.iter_mut() {
            let (lo, hi) = self.intrinsic(it.id);
            let m = crate::atomic::fixed_margins(&self.tree.get(it.id).style);
            it.contrib = (lo + m, hi + m);
        }
        let spans: Vec<(usize, usize, (f32, f32))> = items.iter().map(|i| (i.col, i.cols, i.contrib)).collect();
        // Max-content: indefinite. Min-content: no room at all.
        let mut max_tracks = cols.clone();
        let hi = Self::size_tracks(&mut max_tracks, &spans, None, cgap, false);
        let mut min_tracks = cols;
        let lo = Self::size_tracks(&mut min_tracks, &spans, Some(0.0), cgap, false);
        (clamp_len(lo), clamp_len(hi.max(lo)))
    }

    /// Adds implicit tracks up to `count`, sized by `auto` (cycled).
    fn grow_tracks(&self, tracks: &mut Vec<Track>, auto: &[TrackSizeC], count: usize) {
        let explicit = tracks.len();
        while tracks.len() < count && tracks.len() < MAX_TRACKS {
            let t = auto.get((tracks.len() - explicit) % auto.len().max(1)).map_or(Track { min: Bound::Auto, max: Bound::Auto, base: 0.0, limit: 0.0 }, |t| track_of(t, None));
            tracks.push(t);
        }
    }

    /// Lays out the items of grid container `id` in a content box `w` wide (`ch`: its definite height); returns the
    /// height of the content.
    pub(crate) fn layout_grid(&mut self, id: BoxId, w: f32, ch: Option<f32>) -> f32 {
        let style = self.tree.get(id).style.clone();
        let r = &style.reset;
        let (cgap, rgap) = self.gaps(id, w);
        let (mut cols, fit) = self.explicit_tracks(&r.grid_template_columns, Some(w), cgap);
        let (mut rows, _) = self.explicit_tracks(&r.grid_template_rows, ch, rgap);
        // The areas make the explicit grid at least as large as they are.
        let (area_rows, area_cols) = (r.grid_template_areas.len(), r.grid_template_areas.first().map_or(0, Vec::len));
        let (mut items, ncols, nrows) = self.grid_place(id, cols.len().max(area_cols), rows.len().max(area_rows));
        self.grow_tracks(&mut cols, &r.grid_auto_columns, ncols);
        self.grow_tracks(&mut rows, &r.grid_auto_rows, nrows);
        // Out-of-flow children sit at their static position.
        if let Children::Blocks(list) = &self.tree.get(id).children {
            for c in list.clone() {
                if self.tree.get(c).level == crate::tree::Level::OutOfFlow {
                    self.layout_out_of_flow(c, w);
                    let g = &mut self.tree.get_mut(c).geo;
                    g.x = g.margin[3];
                    g.y = g.margin[0];
                }
            }
        }
        // `auto-fit` tracks without an item collapse.
        if let Some(range) = fit {
            for k in range {
                if k < cols.len() && !items.iter().any(|i| i.col <= k && k < i.col + i.cols) {
                    cols[k] = Track { min: Bound::Px(0.0), max: Bound::Px(0.0), base: 0.0, limit: 0.0 };
                }
            }
        }
        for it in items.iter_mut() {
            let st = self.tree.get(it.id).style.clone();
            it.margin = edges(&st, w).margin.map(|m| m.unwrap_or(0.0));
            let (lo, hi) = self.intrinsic(it.id);
            let m = it.margin[1] + it.margin[3];
            it.contrib = (lo + m, hi + m);
        }
        // Columns.
        let spans: Vec<(usize, usize, (f32, f32))> = items.iter().map(|i| (i.col, i.cols, i.contrib)).collect();
        let stretch_cols = r.justify_content == JustifyContent::FlexStart;
        let used_w = Self::size_tracks(&mut cols, &spans, Some(w), cgap, stretch_cols);
        let col_x = self.track_offsets(&cols, cgap, w - used_w, r.justify_content, true);
        // Lay out the items at their column widths; their heights are the row contributions.
        let container_items = r.justify_items;
        for it in items.iter_mut() {
            let st = self.tree.get(it.id).style.clone();
            let area_w = clamp_len(cols[it.col..it.col + it.cols].iter().map(|t| t.base).sum::<f32>() + cgap * (it.cols - 1) as f32);
            let avail = (area_w - it.margin[1] - it.margin[3]).max(0.0);
            let justify = match st.reset.justify_self {
                AlignSelf::Auto => container_items,
                AlignSelf::Stretch => AlignItems::Stretch,
                AlignSelf::FlexStart => AlignItems::FlexStart,
                AlignSelf::FlexEnd => AlignItems::FlexEnd,
                AlignSelf::Center => AlignItems::Center,
            };
            let replaced = matches!(self.tree.get(it.id).kind, BoxKind::Replaced { .. });
            let stretch = justify == AlignItems::Stretch && size(st.reset.width, Some(w)).is_none() && !replaced;
            // A single row in a container of definite height is exactly that high: `height: 100%` of an item resolves.
            let item_h = ch.filter(|_| nrows == 1).map(|h| (h - it.margin[0] - it.margin[2]).max(0.0));
            if stretch {
                self.forced_width = Some(avail);
                self.layout_box(it.id, avail, item_h, Fit::Block);
                self.forced_width = None;
            } else {
                self.layout_box(it.id, avail, item_h, Fit::Shrink(avail));
            }
            let g = &self.tree.get(it.id).geo;
            it.width = g.border_box().width;
            it.height = border_box_height(g);
        }
        // Rows.
        let row_spans: Vec<(usize, usize, (f32, f32))> = items.iter().map(|i| (i.row, i.rows, (i.height + i.margin[0] + i.margin[2], i.height + i.margin[0] + i.margin[2]))).collect();
        let stretch_rows = r.align_content == AlignContent::Stretch;
        let used_h = Self::size_tracks(&mut rows, &row_spans, ch, rgap, stretch_rows && ch.is_some());
        let free_h = ch.map_or(0.0, |h| h - used_h);
        let align_content = if ch.is_some() { r.align_content } else { AlignContent::FlexStart };
        let row_y = self.track_offsets_rows(&rows, rgap, free_h, align_content);
        // Positions.
        let container_align = r.align_items;
        for it in &items {
            let st = self.tree.get(it.id).style.clone();
            let area_x = col_x[it.col];
            let area_w = clamp_len(cols[it.col..it.col + it.cols].iter().map(|t| t.base).sum::<f32>() + cgap * (it.cols - 1) as f32);
            let area_y = row_y[it.row];
            let area_h = clamp_len(rows[it.row..it.row + it.rows].iter().map(|t| t.base).sum::<f32>() + rgap * (it.rows - 1) as f32);
            let justify = match st.reset.justify_self {
                AlignSelf::Auto => container_items,
                AlignSelf::Stretch => AlignItems::Stretch,
                AlignSelf::FlexStart => AlignItems::FlexStart,
                AlignSelf::FlexEnd => AlignItems::FlexEnd,
                AlignSelf::Center => AlignItems::Center,
            };
            let align = match st.reset.align_self {
                AlignSelf::Auto => container_align,
                AlignSelf::Stretch => AlignItems::Stretch,
                AlignSelf::FlexStart => AlignItems::FlexStart,
                AlignSelf::FlexEnd => AlignItems::FlexEnd,
                AlignSelf::Center => AlignItems::Center,
            };
            let e = edges(&st, w);
            let v_edges = e.border[0] + e.border[2] + e.padding[0] + e.padding[2];
            let replaced = matches!(self.tree.get(it.id).kind, BoxKind::Replaced { .. });
            let mut height = it.height;
            if align == AlignItems::Stretch && size(st.reset.height, ch).is_none() && !replaced {
                let want = (area_h - it.margin[0] - it.margin[2]).max(0.0);
                if want > height {
                    height = want;
                    self.tree.get_mut(it.id).geo.height = clamp_len((want - v_edges).max(0.0));
                }
            }
            // Auto margins take the free space of the area (`margin: 0 auto` centers an item).
            let free_x = (area_w - it.width - it.margin[1] - it.margin[3]).max(0.0);
            let free_y = (area_h - height - it.margin[0] - it.margin[2]).max(0.0);
            let dx = match (e.margin[3].is_none(), e.margin[1].is_none()) {
                (true, true) => free_x / 2.0,
                (true, false) => free_x,
                (false, true) => 0.0,
                _ => match justify {
                AlignItems::FlexEnd => (area_w - it.width - it.margin[1] - it.margin[3]).max(0.0),
                AlignItems::Center => ((area_w - it.width - it.margin[1] - it.margin[3]) / 2.0).max(0.0),
                _ => 0.0,
                },
            };
            let dy = match (e.margin[0].is_none(), e.margin[2].is_none()) {
                (true, true) => free_y / 2.0,
                (true, false) => free_y,
                (false, true) => 0.0,
                _ => match align {
                AlignItems::FlexEnd => (area_h - height - it.margin[0] - it.margin[2]).max(0.0),
                AlignItems::Center => ((area_h - height - it.margin[0] - it.margin[2]) / 2.0).max(0.0),
                _ => 0.0,
                },
            };
            let g = &mut self.tree.get_mut(it.id).geo;
            g.margin = it.margin;
            (g.x, g.y) = (clamp_len(area_x + dx + it.margin[3]), clamp_len(area_y + dy + it.margin[0]));
        }
        clamp_len(rows.iter().map(|t| t.base).sum::<f32>() + rgap * rows.len().saturating_sub(1) as f32)
    }

    /// The start of each track along the columns, with the content distributed per `justify-content`.
    fn track_offsets(&self, tracks: &[Track], gap: f32, free: f32, jc: JustifyContent, _columns: bool) -> Vec<f32> {
        let free = free.max(0.0);
        let n = tracks.len().max(1) as f32;
        let (start, between) = match jc {
            // `normal` stretched the auto tracks already.
            JustifyContent::FlexStart => (0.0, 0.0),
            JustifyContent::FlexEnd => (free, 0.0),
            JustifyContent::Center => (free / 2.0, 0.0),
            JustifyContent::SpaceBetween => (0.0, if tracks.len() > 1 { free / (n - 1.0) } else { 0.0 }),
            JustifyContent::SpaceAround => (free / n / 2.0, free / n),
            JustifyContent::SpaceEvenly => (free / (n + 1.0), free / (n + 1.0)),
        };
        let mut x = start;
        tracks
            .iter()
            .map(|t| {
                let at = x;
                x += t.base + gap + between;
                at
            })
            .collect()
    }

    fn track_offsets_rows(&self, tracks: &[Track], gap: f32, free: f32, ac: AlignContent) -> Vec<f32> {
        let jc = match ac {
            AlignContent::Stretch | AlignContent::FlexStart => JustifyContent::FlexStart,
            AlignContent::FlexEnd => JustifyContent::FlexEnd,
            AlignContent::Center => JustifyContent::Center,
            AlignContent::SpaceBetween => JustifyContent::SpaceBetween,
            AlignContent::SpaceAround => JustifyContent::SpaceAround,
            AlignContent::SpaceEvenly => JustifyContent::SpaceEvenly,
        };
        self.track_offsets(tracks, gap, free, jc, false)
    }
}


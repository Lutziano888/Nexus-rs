//! Table layout (CSS 2.1 §17, automatic and fixed layout, simplified; M7b design §6.3–6.4). The box tree keeps the
//! structure of the document (table, row groups, rows, cells as blocks); this layouts it as a grid: columns from the
//! min- and max-content widths of the cells, rows from their heights, every cell a formatting context root as wide as
//! its columns.

use std::sync::Arc;

use nexus_css::{BorderCollapse, BorderStyle, Display, TableLayout, VerticalAlignC};

use crate::block::{border_box_height, size};
use crate::layout::Layouter;
use crate::text::clamp_len;
use crate::tree::{BoxId, Children};

/// Columns a table has at most; cells reaching beyond are cut.
const MAX_COLS: usize = 1000;
/// Rows a table has at most; more are not laid out.
const MAX_ROWS: usize = 65_000;
/// Grid fields (rows × columns) up to which borders are collapsed.
const MAX_GRID: usize = 4_000_000;

/// A cell and the fields of the grid it covers.
pub(crate) struct Cell {
    pub id: BoxId,
    pub row: usize,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
}

/// The grid of a table: its rows (header groups first, footer groups last), row groups with their first row and
/// number of rows, cells, the number of columns and the captions.
#[derive(Default)]
pub(crate) struct Grid {
    pub rows: Vec<BoxId>,
    pub groups: Vec<(BoxId, usize, usize)>,
    pub cells: Vec<Cell>,
    pub ncols: usize,
    pub captions: Vec<BoxId>,
}

/// The width a table would like when its percentages leave nothing for the other columns.
const WIDEST: f32 = 1_000_000.0;

/// Minimum, maximum and percentage widths of the columns (border boxes of the cells, no spacing).
struct Cols {
    min: Vec<f32>,
    max: Vec<f32>,
    pct: Vec<f32>,
    /// A cell of the column has a width of its own, not in percent.
    fixed: Vec<bool>,
}

impl Cols {
    fn new(n: usize) -> Cols {
        Cols { min: vec![0.0; n], max: vec![0.0; n], pct: vec![0.0; n], fixed: vec![false; n] }
    }

    /// The percentages, together 100 at most: the later ones get what is left.
    fn shares(&self) -> Vec<f32> {
        let mut left = 100.0f32;
        let take = |&p: &f32| {
            let p = p.clamp(0.0, left);
            left -= p;
            p
        };
        self.pct.iter().map(take).collect()
    }

    /// The widths of the columns that together are `avail` wide, if their minimum widths allow it (CSS Tables 3 §5).
    fn share_out(&self, avail: f32) -> Vec<f32> {
        let n = self.min.len();
        let shares = self.shares();
        let is_pct = |k: usize| self.pct[k] > 0.0;
        let guess = |of: &dyn Fn(usize) -> bool| -> Vec<f32> {
            let wide = |k: usize| if is_pct(k) { (shares[k] / 100.0 * avail).max(self.min[k]) } else { self.max[k].max(self.min[k]) };
            (0..n).map(|k| if of(k) { wide(k) } else { self.min[k] }).collect()
        };
        // First the percentages get what they want, then the fixed widths, then the others.
        let mut last = self.min.clone();
        let mut sum: f32 = last.iter().sum();
        if sum >= avail {
            return last;
        }
        for next in [guess(&is_pct), guess(&|k| is_pct(k) || self.fixed[k]), guess(&|_| true)] {
            let more: f32 = next.iter().sum();
            if more >= avail {
                let t = if more > sum { (avail - sum) / (more - sum) } else { 0.0 };
                return last.iter().zip(&next).map(|(a, b)| a + (b - a) * t).collect();
            }
            (last, sum) = (next, more);
        }
        // More room than all want: it goes to the columns without a width, else to the fixed ones, else to all.
        let free = |k: &usize| !is_pct(*k) && !self.fixed[*k];
        let (takers, by): (Vec<usize>, &[f32]) = if (0..n).any(|k| free(&k)) {
            ((0..n).filter(free).collect(), &self.max)
        } else if (0..n).any(|k| !is_pct(k)) {
            ((0..n).filter(|&k| !is_pct(k)).collect(), &self.max)
        } else {
            ((0..n).collect(), &shares)
        };
        let whole: f32 = takers.iter().map(|&k| by[k]).sum();
        for &k in &takers {
            last[k] += (avail - sum) * if whole > 0.0 { by[k] / whole } else { 1.0 / takers.len() as f32 };
        }
        last
    }
}

impl Layouter<'_> {
    fn display_of(&self, id: BoxId) -> Display {
        self.tree.get(id).style.reset.display
    }

    fn block_children(&self, id: BoxId) -> Vec<BoxId> {
        match &self.tree.get(id).children {
            Children::Blocks(list) => list.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn is_table(&self, id: BoxId) -> bool {
        matches!(self.display_of(id), Display::Table | Display::InlineTable)
            && matches!(self.tree.get(id).children, Children::Blocks(_))
    }

    /// The grid of `table`.
    pub(crate) fn table_grid(&self, table: BoxId) -> Grid {
        let mut g = Grid::default();
        let (mut head, mut body, mut foot): (Vec<(Option<BoxId>, Vec<BoxId>)>, Vec<_>, Vec<_>) = Default::default();
        let rows_of = |s: &Self, group: BoxId| -> Vec<BoxId> {
            s.block_children(group).into_iter().filter(|&r| s.display_of(r) == Display::TableRow).collect()
        };
        for c in self.block_children(table) {
            match self.display_of(c) {
                Display::TableCaption => g.captions.push(c),
                Display::TableHeaderGroup => head.push((Some(c), rows_of(self, c))),
                Display::TableFooterGroup => foot.push((Some(c), rows_of(self, c))),
                Display::TableRowGroup => body.push((Some(c), rows_of(self, c))),
                Display::TableRow => body.push((None, vec![c])),
                _ => {}
            }
        }
        for (group, rows) in head.into_iter().chain(body).chain(foot) {
            if g.rows.len() >= MAX_ROWS {
                break;
            }
            let first = g.rows.len();
            let take = rows.len().min(MAX_ROWS - first);
            g.rows.extend(&rows[..take]);
            if let Some(gid) = group {
                g.groups.push((gid, first, take));
            }
        }
        // Place the cells; `taken[r]` holds the columns of row `r` that spanning cells occupy.
        let nrows = g.rows.len();
        let mut taken: Vec<Vec<bool>> = vec![Vec::new(); nrows];
        for r in 0..nrows {
            let mut col = 0;
            for cell in self.block_children(g.rows[r]) {
                if self.display_of(cell) != Display::TableCell {
                    continue;
                }
                while taken[r].get(col).copied().unwrap_or(false) {
                    col += 1;
                }
                if col >= MAX_COLS {
                    break;
                }
                let (cs, rs) = self.tree.get(cell).span;
                let cols = (cs as usize).clamp(1, MAX_COLS - col);
                let rows = if rs == 0 { nrows - r } else { (rs as usize).min(nrows - r) }.max(1);
                for row in taken.iter_mut().skip(r).take(rows) {
                    if row.len() < col + cols {
                        row.resize(col + cols, false);
                    }
                    row[col..col + cols].fill(true);
                }
                g.cells.push(Cell { id: cell, row: r, col, cols, rows });
                g.ncols = g.ncols.max(col + cols);
                col += cols;
            }
        }
        g
    }

    /// Horizontal and vertical `border-spacing` of `table` in px (0 with collapsed borders).
    fn table_spacing(&self, table: BoxId) -> (f32, f32) {
        let i = &self.tree.get(table).style.inherited;
        if i.border_collapse == BorderCollapse::Collapse {
            return (0.0, 0.0);
        }
        (clamp_len(i.border_spacing[0].0).max(0.0), clamp_len(i.border_spacing[1].0).max(0.0))
    }

    /// The widths columns need: from the cells with one column first, then the ones that span.
    fn table_columns(&mut self, grid: &Grid, sx: f32) -> Cols {
        let n = grid.ncols;
        let mut c = Cols::new(n);
        for spanning in [false, true] {
            for cell in grid.cells.iter().filter(|cell| (cell.cols > 1) == spanning) {
                let (mn, mx) = self.intrinsic(cell.id);
                let gaps = (cell.cols - 1) as f32 * sx;
                let range = cell.col..cell.col + cell.cols;
                for (need, have) in [(mn, &mut c.min), (mx, &mut c.max)] {
                    let sum: f32 = have[range.clone()].iter().sum();
                    let need = (need - gaps).max(0.0);
                    if need > sum {
                        let add = (need - sum) / cell.cols as f32;
                        for k in range.clone() {
                            have[k] = clamp_len(have[k] + add);
                        }
                    }
                }
                if let nexus_css::SizeC::Lp(lp) = self.tree.get(cell.id).style.reset.width
                {
                    for k in range {
                        c.pct[k] = c.pct[k].max(lp.pct.0 / cell.cols as f32);
                        c.fixed[k] |= lp.pct.0 <= 0.0 && !spanning;
                    }
                }
            }
        }
        for k in 0..n {
            c.max[k] = c.max[k].max(c.min[k]);
        }
        c
    }

    /// Min- and max-content width of the content box of `table`.
    pub(crate) fn table_sizes(&mut self, table: BoxId) -> (f32, f32) {
        let grid = self.table_grid(table);
        let (sx, _) = self.table_spacing(table);
        let cols = self.table_columns(&grid, sx);
        let gaps = if grid.ncols == 0 { 0.0 } else { (grid.ncols + 1) as f32 * sx };
        let (mut lo, mut hi) = (cols.min.iter().sum::<f32>() + gaps, cols.max.iter().sum::<f32>() + gaps);
        // Percentage columns (automatic layout): the other columns get what is left of the table, so the table is
        // as wide as they need divided by that share, and as wide as a percentage column needs divided by its own.
        let shares = cols.shares();
        let total_pct: f32 = shares.iter().sum();
        if total_pct > 0.0 {
            let rest: f32 = (0..grid.ncols).filter(|&k| cols.pct[k] == 0.0).map(|k| cols.max[k]).sum();
            let left = (1.0 - total_pct / 100.0).max(0.0);
            let mut need = if rest == 0.0 {
                0.0
            } else if left < 0.0001 {
                // Nothing is left for them: as wide as there is room.
                WIDEST
            } else {
                rest / left
            };
            for k in (0..grid.ncols).filter(|&k| shares[k] > 0.0) {
                need = need.max((cols.max[k] / (shares[k] / 100.0)).min(WIDEST));
            }
            hi = hi.max(clamp_len(need + gaps));
        }
        for &cap in &grid.captions {
            let (cmin, cmax) = self.intrinsic(cap);
            lo = lo.max(cmin);
            hi = hi.max(cmax);
        }
        (clamp_len(lo), clamp_len(hi))
    }

    /// Lays out the rows and cells of `table` in a content box `w` wide; returns the height of its content box.
    pub(crate) fn layout_table(&mut self, table: BoxId, w: f32) -> f32 {
        let grid = self.table_grid(table);
        let (sx, sy) = self.table_spacing(table);
        let (n, nrows) = (grid.ncols, grid.rows.len());

        // Captions above the grid.
        let mut top = 0.0f32;
        for &cap in &grid.captions {
            self.layout_block(cap, w, None);
            let g = &mut self.tree.get_mut(cap).geo;
            g.x = g.margin[3];
            g.y = clamp_len(top + g.margin[0]);
            top = clamp_len(g.y + border_box_height(g) + g.margin[2]);
        }

        // Column widths.
        let cols = self.table_columns(&grid, sx);
        let avail = (w - if n == 0 { 0.0 } else { (n + 1) as f32 * sx }).max(0.0);
        let style = self.tree.get(table).style.clone();
        let fixed_layout = style.reset.table_layout == TableLayout::Fixed && size(style.reset.width, Some(w)).is_some();
        let mut width = if fixed_layout {
            // The first row decides; the columns it says nothing about share what is left.
            let mut c = Cols::new(n);
            for cell in grid.cells.iter().filter(|c| c.row == 0) {
                if let nexus_css::SizeC::Lp(lp) = self.tree.get(cell.id).style.reset.width {
                    let px = if lp.pct.0 > 0.0 { 0.0 } else { self.intrinsic(cell.id).1 };
                    for k in cell.col..cell.col + cell.cols {
                        c.pct[k] = lp.pct.0 / cell.cols as f32;
                        c.max[k] = px / cell.cols as f32;
                        c.fixed[k] = lp.pct.0 <= 0.0;
                    }
                }
            }
            c.share_out(avail)
        } else {
            cols.share_out(avail)
        };
        for v in &mut width {
            *v = clamp_len(*v).max(0.0);
        }
        let mut col_x = Vec::with_capacity(n);
        let mut x = sx;
        for &cw in &width {
            col_x.push(x);
            x = clamp_len(x + cw + sx);
        }
        let total_w = if n == 0 { 0.0 } else { x };

        // Cells.
        let mut cell_h = Vec::with_capacity(grid.cells.len());
        for cell in &grid.cells {
            let span_w = clamp_len(width[cell.col..cell.col + cell.cols].iter().sum::<f32>() + (cell.cols - 1) as f32 * sx);
            self.forced_width = Some(span_w);
            self.layout_block(cell.id, span_w, None);
            self.forced_width = None;
            let g = &mut self.tree.get_mut(cell.id).geo;
            g.margin = [0.0; 4];
            cell_h.push(border_box_height(g));
        }

        // Rows.
        let mut row_h = vec![0.0f32; nrows];
        for (cell, &h) in grid.cells.iter().zip(&cell_h).filter(|(c, _)| c.rows == 1) {
            row_h[cell.row] = row_h[cell.row].max(h);
        }
        for (r, &row) in grid.rows.iter().enumerate() {
            if let Some(h) = size(self.tree.get(row).style.reset.height, None) {
                row_h[r] = row_h[r].max(h);
            }
        }
        for (cell, &h) in grid.cells.iter().zip(&cell_h).filter(|(c, _)| c.rows > 1) {
            let range = cell.row..cell.row + cell.rows;
            let have: f32 = row_h[range.clone()].iter().sum::<f32>() + (cell.rows - 1) as f32 * sy;
            if h > have {
                let add = (h - have) / cell.rows as f32;
                for r in range {
                    row_h[r] += add;
                }
            }
        }
        let mut row_y = Vec::with_capacity(nrows);
        let mut y = top + sy;
        for &h in &row_h {
            row_y.push(y);
            y = clamp_len(y + h + sy);
        }
        let height = if nrows == 0 { top } else { y };

        // Boxes: groups, rows, then the cells in their rows.
        let zero = |g: &mut crate::tree::Geometry| {
            g.margin = [0.0; 4];
            g.border = [0.0; 4];
            g.padding = [0.0; 4];
        };
        let mut group_y = vec![0.0f32; nrows];
        for &(gid, first, count) in &grid.groups {
            // A group without rows lies where its first would.
            let y0 = row_y.get(first).copied().unwrap_or(height);
            let y1 = if count == 0 { y0 } else { row_y[first + count - 1] + row_h[first + count - 1] };
            self.placed_by_hand(gid);
            let g = &mut self.tree.get_mut(gid).geo;
            zero(g);
            (g.x, g.y, g.width, g.height) = (0.0, y0, total_w, clamp_len(y1 - y0));
            group_y[first..first + count].fill(y0);
        }
        for (r, &row) in grid.rows.iter().enumerate() {
            self.placed_by_hand(row);
            let g = &mut self.tree.get_mut(row).geo;
            zero(g);
            (g.x, g.y, g.width, g.height) = (sx, clamp_len(row_y[r] - group_y[r]), clamp_len(total_w - 2.0 * sx).max(0.0), row_h[r]);
        }
        for (cell, &h) in grid.cells.iter().zip(&cell_h) {
            let span_h = row_h[cell.row..cell.row + cell.rows].iter().sum::<f32>() + (cell.rows - 1) as f32 * sy;
            let extra = (span_h - h).max(0.0);
            let top_extra = match self.tree.get(cell.id).style.reset.vertical_align {
                VerticalAlignC::Middle => extra / 2.0,
                VerticalAlignC::Bottom => extra,
                _ => 0.0,
            };
            let g = &mut self.tree.get_mut(cell.id).geo;
            g.x = clamp_len(col_x[cell.col] - sx);
            g.y = 0.0;
            g.padding[0] = clamp_len(g.padding[0] + top_extra);
            g.padding[2] = clamp_len(g.padding[2] + extra - top_extra);
        }
        clamp_len(height)
    }

    /// With `border-collapse: collapse` the borders of neighboring cells (and of the table at the edge) are one:
    /// the wider wins and is kept by the cell before or above; the others lose theirs. Done on the styles, before
    /// the sizes are asked; doing it again changes nothing.
    pub(crate) fn collapse_borders(&mut self, table: BoxId) {
        if self.tree.get(table).style.inherited.border_collapse != BorderCollapse::Collapse || !self.is_table(table) {
            return;
        }
        let grid = self.table_grid(table);
        if grid.rows.len().saturating_mul(grid.ncols) > MAX_GRID || grid.cells.is_empty() {
            return;
        }
        // The cell that covers each field.
        let mut at: Vec<Option<usize>> = vec![None; grid.rows.len() * grid.ncols];
        for (i, c) in grid.cells.iter().enumerate() {
            for r in c.row..c.row + c.rows {
                at[r * grid.ncols + c.col..r * grid.ncols + c.col + c.cols].fill(Some(i));
            }
        }
        let width = |s: &Self, id: BoxId, side: usize| -> f32 {
            let r = &s.tree.get(id).style.reset;
            if matches!(r.border_style[side], BorderStyle::None | BorderStyle::Hidden) { 0.0 } else { r.border_width[side].0 }
        };
        // Gives `to` the border of `from` on side `side` (width, style and color) when it is wider than `to`'s.
        let take = |s: &mut Self, to: BoxId, to_side: usize, from: BoxId, from_side: usize| {
            let src = s.tree.get(from).style.reset.clone();
            let r = Arc::make_mut(&mut s.tree.get_mut(to).style.reset);
            r.border_width[to_side] = src.border_width[from_side];
            r.border_style[to_side] = src.border_style[from_side];
            r.border_color[to_side] = src.border_color[from_side];
        };
        let lose = |s: &mut Self, id: BoxId, side: usize| {
            Arc::make_mut(&mut s.tree.get_mut(id).style.reset).border_width[side] = nexus_css::F32(0.0);
        };
        // Sides: 0 top, 1 right, 2 bottom, 3 left.
        for (i, c) in grid.cells.iter().enumerate() {
            // Left: the cells before this one.
            let left: Vec<usize> = if c.col > 0 {
                (c.row..c.row + c.rows).filter_map(|r| at[r * grid.ncols + c.col - 1]).filter(|&j| j != i).collect()
            } else {
                Vec::new()
            };
            for j in left {
                let (a, b) = (grid.cells[j].id, c.id);
                if width(self, b, 3) > width(self, a, 1) {
                    take(self, a, 1, b, 3);
                }
                lose(self, b, 3);
            }
            // Top: the cells above.
            let up: Vec<usize> = if c.row > 0 {
                (c.col..c.col + c.cols).filter_map(|k| at[(c.row - 1) * grid.ncols + k]).filter(|&j| j != i).collect()
            } else {
                Vec::new()
            };
            for j in up {
                let (a, b) = (grid.cells[j].id, c.id);
                if width(self, b, 0) > width(self, a, 2) {
                    take(self, a, 2, b, 0);
                }
                lose(self, b, 0);
            }
        }
        // The table's own border goes to the cells at its edge when it is wider.
        let edges: [(usize, Box<dyn Fn(&Cell) -> bool>); 4] = [
            (0, Box::new(|c: &Cell| c.row == 0)),
            (1, Box::new(|c: &Cell| c.col + c.cols == grid.ncols)),
            (2, Box::new(|c: &Cell| c.row + c.rows == grid.rows.len())),
            (3, Box::new(|c: &Cell| c.col == 0)),
        ];
        for (side, on_edge) in &edges {
            if width(self, table, *side) > 0.0 {
                for c in grid.cells.iter().filter(|c| on_edge(c)) {
                    if width(self, table, *side) > width(self, c.id, *side) {
                        take(self, c.id, *side, table, *side);
                    }
                }
            }
        }
        let r = Arc::make_mut(&mut self.tree.get_mut(table).style.reset);
        r.border_width = [nexus_css::F32(0.0); 4];
    }
}

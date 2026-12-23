//! Boxes laid out as one unit (CSS 2.1 §10.3.2, §10.3.9, §10.6.2, §10.8.1): inline-blocks,
//! replaced elements, floats and out-of-flow boxes; shrink-to-fit widths from min- and
//! max-content sizes (CSS Sizing 3 §5); natural sizes of replaced elements; outside list
//! markers.

use nexus_css::{Appearance, BoxSizing, ComputedStyle, Display, MaxSizeC, Overflow, SizeC};
use nexus_dom::{Document, NodeId};
use nexus_text::Fonts;

use crate::block::{border_box_height, edges, len, max_size, size, Fit};
use crate::inline::break_lines;
use crate::layout::Layouter;
use crate::marker::parse_integer;
use crate::text::{clamp_len, text_width, MAX_LEN};
use crate::tree::{BoxId, BoxKind, Children, Control, ImageState, ItemKind, Level, LineMetrics};

/// Natural width, height and aspect ratio of replaced element `node` with `style` and its
/// line `metrics` (HTML §15.4–15.5, Chrome's form controls). Text-like controls use the
/// used `line-height`, which the UA sheet sets to `normal`. Only images, canvases and svg
/// with a valid `viewBox` have a ratio; svg, iframe, video, embed and object without one
/// take the default object size 300×150 for a missing side (CSS Images 3 §5.2).
pub(crate) fn natural_size(
    doc: &Document,
    node: NodeId,
    style: &ComputedStyle,
    metrics: &LineMetrics,
    fonts: &mut Fonts,
    image: Option<&ImageState>,
) -> (f32, f32, Option<f32>) {
    let em = metrics.font_size;
    let lh = metrics.line_height;
    // A positive integer attribute, else `default`.
    let count = |name: &str, default: i64| {
        doc.attr(node, name).and_then(parse_integer).filter(|&v| v > 0).unwrap_or(default) as f32
    };
    let name = doc.local_name(node).unwrap_or("");
    // A decoded image: its pixels over its density (a bad density counts as 1).
    let ready = match image {
        Some(&ImageState::Ready { width, height, density, .. }) if matches!(name, "img" | "video") && width > 0 && height > 0 => {
            let d = if density.is_finite() && density > 0.0 { density } else { 1.0 };
            Some((width as f32, height as f32, d))
        }
        _ => None,
    };
    let (w, h) = match name {
        "img" => ready.map_or((0.0, 0.0), |(w, h, d)| (w / d, h / d)),
        // The size of the picture once the video is known; before that (and with no picture) the default.
        "video" => ready.map_or((300.0, 150.0), |(w, h, d)| (w / d, h / d)),
        "svg" | "iframe" | "embed" | "object" => (300.0, 150.0),
        // The bar of `<audio controls>`.
        "audio" => (300.0, 54.0),
        // The bitmap size: non-negative integer attributes, else 300×150 (HTML §4.12.5).
        "canvas" => {
            let side = |name: &str, default: i64| {
                doc.attr(node, name).and_then(parse_integer).filter(|&v| v >= 0).unwrap_or(default) as f32
            };
            (side("width", 300), side("height", 150))
        }
        // As in Chrome: the mean width of a character of the font for each column, and room for a scroll bar.
        "textarea" => {
            let narrow = text_width(fonts, &style.inherited, "i");
            let wide = text_width(fonts, &style.inherited, "0");
            let column = if (narrow - wide).abs() < 0.01 { wide } else { MEAN_CHAR * em };
            (count("cols", 20) * column + 16.0, count("rows", 2) * lh)
        }
        "select" => {
            let widest = doc
                .descendants(node)
                .filter(|&n| doc.local_name(n) == Some("option"))
                .map(|n| {
                    let label = match doc.attr(n, "label") {
                        Some(label) => label.to_owned(),
                        None => doc.text_content(n).split_ascii_whitespace().collect::<Vec<_>>().join(" "),
                    };
                    text_width(fonts, &style.inherited, &label)
                })
                .fold(0.0, f32::max);
            if style.reset.appearance == Appearance::None { (widest, lh) } else { (widest + SELECT_EDGE + SELECT_ARROW, lh + 2.0) }
        }
        "meter" => (5.0 * em, em),
        "progress" => (10.0 * em, em),
        "input" => {
            let ty = doc.attr(node, "type").unwrap_or("").to_ascii_lowercase();
            match ty.as_str() {
                "image" => (0.0, 0.0),
                "checkbox" | "radio" => (13.0, 13.0),
                "submit" | "reset" | "button" => {
                    let fallback = match ty.as_str() {
                        "submit" => "Submit",
                        "reset" => "Reset",
                        _ => "",
                    };
                    let label = doc.attr(node, "value").unwrap_or(fallback);
                    (text_width(fonts, &style.inherited, label), lh)
                }
                "range" => (129.0, 16.0),
                "color" => (44.0, 23.0),
                "file" => (253.0, lh + 6.0),
                _ => ((count("size", 20) * MEAN_CHAR + 1.45) * em, lh),
            }
        }
        _ => (0.0, 0.0),
    };
    let (w, h) = (clamp_len(w).max(0.0), clamp_len(h).max(0.0));
    let ratio = match name {
        "video" => ready.map(|(pw, ph, _)| pw / ph),
        "img" => match ready {
            Some((pw, ph, _)) => Some(pw / ph),
            // Not decoded: the ratio of the `width` and `height` attributes, if both are positive.
            None => match (count("width", 0), count("height", 0)) {
                (aw, ah) if aw > 0.0 && ah > 0.0 => Some(aw / ah),
                _ => None,
            },
        },
        "canvas" => (w > 0.0 && h > 0.0).then(|| w / h),
        "svg" => doc.attr(node, "viewBox").or_else(|| doc.attr(node, "viewbox")).and_then(view_box_ratio),
        _ => None,
    };
    let ratio = ratio.filter(|r| r.is_finite() && *r > 0.0);
    // An `<svg>` with a `viewBox` but no size of its own has a ratio and no natural size: it fills the width it
    // gets (CSS 2.1 §10.3.2), the height follows from the ratio. 0 stands for "none" (see `replaced_size`).
    if name == "svg" {
        // `width`/`height` attributes of an `<svg>` give its size (SVG 2 §8.2, presentation attributes): plain numbers or `px`.
        let side = |name: &str| {
            let v = doc.attr(node, name)?.trim();
            let v = v.strip_suffix("px").unwrap_or(v).trim();
            v.parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0)
        };
        match (side("width"), side("height"), ratio) {
            (Some(aw), Some(ah), r) => return (aw, ah, r.or_else(|| (aw > 0.0 && ah > 0.0).then(|| aw / ah))),
            (Some(aw), None, Some(r)) => return (aw, aw / r, Some(r)),
            (None, Some(ah), Some(r)) => return (ah * r, ah, Some(r)),
            (Some(aw), None, None) => return (aw, h, None),
            (None, Some(ah), None) => return (w, ah, None),
            _ => {}
        }
        if ratio.is_some() {
            return (0.0, 0.0, ratio);
        }
    }
    (w, h, ratio)
}

/// Width / height of SVG `viewBox` value `v`: four numbers separated by whitespace and/or a
/// comma, width and height positive; `None` if invalid.
fn view_box_ratio(v: &str) -> Option<f32> {
    let mut parts = v
        .split([',', ' ', '\t', '\n', '\r', '\x0C'])
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<f32>().ok().filter(|n| n.is_finite()));
    let mut n = [0.0f32; 4];
    for slot in &mut n {
        *slot = parts.next()??;
    }
    if parts.next().is_some() || n[2] <= 0.0 || n[3] <= 0.0 {
        return None;
    }
    Some(n[2] / n[3])
}

/// The mean width of a character of Arial, in `em`.
const MEAN_CHAR: f32 = 0.5811;
/// Room inside a `<select>` before its text, and after it for the arrow.
pub(crate) const SELECT_EDGE: f32 = 4.0;
const SELECT_ARROW: f32 = 16.5;

impl Layouter<'_> {
    /// Lays out atomic inline, float or out-of-flow box `id` in a containing block `cb_w`
    /// wide whose height is `cb_h` when definite; returns the width and height of its margin box and its baseline from the top
    /// of the margin box: that of its last line (first line for inline tables, flex and
    /// grid boxes), else the bottom margin edge.
    pub(crate) fn layout_atomic(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>) -> (f32, f32, f32) {
        if self.tree.get(id).level == Level::OutOfFlow {
            self.layout_out_of_flow(id, cb_w);
        } else {
            self.layout_box(id, cb_w, cb_h, Fit::Shrink(cb_w));
        }
        let b = self.tree.get(id);
        let (g, r) = (b.geo, &b.style.reset);
        let w = clamp_len(g.margin[3] + g.border_box().width + g.margin[1]);
        let h = clamp_len(g.margin[0] + border_box_height(&g) + g.margin[2]);
        let clips = |o: Overflow| !matches!(o, Overflow::Visible | Overflow::Clip);
        // Form controls stand on the line of their text, whatever they clip.
        let own = b.control != Control::None || (!matches!(b.kind, BoxKind::Replaced { .. }) && !clips(r.overflow_x) && !clips(r.overflow_y));
        let first = matches!(r.display, Display::InlineTable | Display::InlineFlex | Display::InlineGrid);
        let line = if own { self.line_baseline(id, !first) } else { None };
        let b = self.tree.get(id);
        let baseline = match line {
            Some(l) => clamp_len(g.margin[0] + g.border[0] + g.padding[0] + l),
            // An empty field stands where its text would (for a font whose letters go 0.9 em up and 0.21 em down).
            None if matches!(b.control, Control::Line | Control::Select) => {
                clamp_len(g.margin[0] + g.border[0] + g.padding[0] + g.height / 2.0 + 0.345 * b.style.inherited.font_size.0)
            }
            None => h,
        };
        (w, h, baseline)
    }

    /// Baseline of the first (`last` false) or last line in box `id`, in its own inline
    /// content or in that of an in-flow block descendant; relative to its content box.
    pub(crate) fn line_baseline(&mut self, id: BoxId, last: bool) -> Option<f32> {
        self.settle(id);
        match &self.tree.get(id).children {
            Children::Empty => None,
            Children::Inline(i) => {
                let lines = &self.tree.inlines[*i as usize].lines;
                if last { lines.last() } else { lines.first() }.map(|l| l.baseline)
            }
            Children::Blocks(list) => {
                let n = list.len();
                (0..n).find_map(|k| {
                    let Children::Blocks(list) = &self.tree.get(id).children else { return None };
                    let c = list[if last { n - 1 - k } else { k }];
                    let child = self.tree.get(c);
                    // One that its parent does not lay out has no lines, whatever a layout before found.
                    let skipped = self.reuse && self.worked[id.0 as usize] && !self.asked[c.0 as usize];
                    if child.level == Level::OutOfFlow || skipped {
                        return None;
                    }
                    let g = child.geo;
                    self.line_baseline(c, last).map(|b| g.y + g.border[0] + g.padding[0] + b)
                })
            }
        }
    }

    /// Min- and max-content width of the border box of `id`. A fixed `width` wins;
    /// percentages count as 0. A replaced element with a percentage `width` or `max-width`
    /// is compressible: its min-content width resolves the percentage against 0 (CSS
    /// Sizing 3 §5.2.2), its max-content width is natural.
    pub(crate) fn intrinsic(&mut self, id: BoxId) -> (f32, f32) {
        let b = self.tree.get(id);
        let replaced = matches!(b.kind, BoxKind::Replaced { .. });
        let style = b.style.clone();
        let r = &style.reset;
        let e = edges(&style, 0.0);
        let h_edges = e.border[1] + e.border[3] + e.padding[1] + e.padding[3];
        let outer = |w: f32| if r.box_sizing == BoxSizing::BorderBox { w.max(h_edges) } else { w.max(0.0) + h_edges };
        let (min, max) = if let Some(w) = size(r.width, None) {
            (outer(w), outer(w))
        } else if replaced {
            let w = self.replaced_size(id, None, None).0 + h_edges;
            let mut min = match r.width {
                SizeC::Lp(lp) if lp.pct.0 != 0.0 => outer(len(lp, 0.0)),
                _ => w,
            };
            if let MaxSizeC::Lp(lp) = r.max_width
                && lp.pct.0 != 0.0
            {
                min = min.min(outer(len(lp, 0.0)));
            }
            (min, w)
        } else if let Some(w) = self.ratio_of_fixed_height(id, h_edges) {
            (w + h_edges, w + h_edges)
        } else {
            let (min, max) = self.content_sizes(id);
            (min + h_edges, max + h_edges)
        };
        let max_w = max_size(r.max_width, None).map(outer);
        let min_w = size(r.min_width, None).map_or(0.0, outer);
        let limit = |v: f32| clamp_len(max_w.map_or(v, |m| v.min(m)).max(min_w));
        (limit(min), limit(max))
    }

    /// The content width of a box with a height in px and an `aspect-ratio`.
    fn ratio_of_fixed_height(&mut self, id: BoxId, h_edges: f32) -> Option<f32> {
        let style = self.tree.get(id).style.clone();
        let r = &style.reset;
        if r.aspect_ratio.is_none() || r.width_intrinsic != 0 {
            return None;
        }
        let e = edges(&style, 0.0);
        let v_edges = e.border[0] + e.border[2] + e.padding[0] + e.padding[2];
        let content = |v: f32| if r.box_sizing == BoxSizing::BorderBox { (v - v_edges).max(0.0) } else { v.max(0.0) };
        let h = content(size(r.height, None)?);
        let h = max_size(r.max_height, None).map_or(h, |m| h.min(content(m))).max(size(r.min_height, None).map_or(0.0, content));
        self.width_from_ratio(id, h, h_edges, v_edges)
    }

    /// Min- and max-content width of the content box of `id`, once per layout run: the
    /// widest of its block children with their fixed margins, or of its inline content.
    pub(crate) fn content_sizes(&mut self, id: BoxId) -> (f32, f32) {
        if let Some(sizes) = self.memo[id.0 as usize] {
            return sizes;
        }
        if self.is_grid(id) {
            let sizes = self.grid_sizes(id);
            self.memo[id.0 as usize] = Some(sizes);
            return sizes;
        }
        if self.is_flex(id) {
            let sizes = self.flex_sizes(id);
            self.memo[id.0 as usize] = Some(sizes);
            return sizes;
        }
        if self.is_table(id) {
            let sizes = self.table_sizes(id);
            self.memo[id.0 as usize] = Some(sizes);
            return sizes;
        }
        let (min, max) = match &self.tree.get(id).children {
            Children::Empty => (0.0, 0.0),
            &Children::Inline(i) => self.inline_sizes(i, id),
            Children::Blocks(list) => {
                let (mut min, mut max) = (0.0f32, 0.0f32);
                for k in 0..list.len() {
                    let Children::Blocks(list) = &self.tree.get(id).children else { break };
                    let c = list[k];
                    let child = self.tree.get(c);
                    if child.level == Level::OutOfFlow {
                        continue;
                    }
                    let margins = fixed_margins(&child.style);
                    let (lo, hi) = self.intrinsic(c);
                    min = min.max(lo + margins);
                    max = max.max(hi + margins);
                }
                (min, max)
            }
        };
        let min = clamp_len(min).max(0.0);
        let sizes = (min, clamp_len(max).max(min));
        self.memo[id.0 as usize] = Some(sizes);
        sizes
    }

    /// Min- and max-content width of inline content `i` of box `container`: its widest
    /// line when it breaks at every opportunity, and when it breaks only where it must.
    fn inline_sizes(&mut self, i: u32, container: BoxId) -> (f32, f32) {
        let (mut mins, mut maxs) = (Vec::new(), Vec::new());
        // The ellipsis of a layout before is not content.
        let count = self.tree.inlines[i as usize].own_counts().0;
        for k in 0..count {
            let id = match self.tree.inlines[i as usize].items[k].kind {
                ItemKind::Atomic(id) | ItemKind::Float(id) => id,
                ItemKind::OutOfFlow(_) => {
                    mins.push([0.0; 3]);
                    maxs.push([0.0; 3]);
                    continue;
                }
                _ => continue,
            };
            let margins = fixed_margins(&self.tree.get(id).style);
            let (lo, hi) = self.intrinsic(id);
            mins.push([lo + margins, 0.0, 0.0]);
            maxs.push([hi + margins, 0.0, 0.0]);
        }
        let ellipsis = self.tree.inlines[i as usize].items.split_off(count);
        let content = &self.tree.inlines[i as usize];
        let style = &self.tree.get(container).style.inherited;
        let indent = if content.first_line { len(style.text_indent, 0.0) } else { 0.0 };
        let boxes = &self.tree.inline_boxes;
        let min = break_lines(content, boxes, style.white_space, 0.0, 0.0, indent, &mins).widest;
        let max = break_lines(content, boxes, style.white_space, MAX_LEN, 0.0, indent, &maxs).widest;
        self.tree.inlines[i as usize].items.extend(ellipsis);
        (min, max)
    }

    /// Shrink-to-fit width of the content box of `id` with `avail` px available for it
    /// (CSS 2.1 §10.3.5): min(max(min-content, available), max-content). A marker never
    /// wraps.
    pub(crate) fn shrink_to_fit(&mut self, id: BoxId, avail: f32) -> f32 {
        let (min, max) = self.content_sizes(id);
        if self.tree.get(id).level == Level::Marker {
            return max;
        }
        max.min(min.max(avail))
    }

    /// Used content box size of replaced box `id` (CSS 2.1 §10.3.2, §10.6.2, §10.4) in a
    /// containing block `cb_w` × `cb_h` (`None`: indefinite): an auto side follows the
    /// other through the natural aspect ratio if there is one, else it is natural; then
    /// min and max sizes, keeping the ratio of a derived side.
    pub(crate) fn replaced_size(&self, id: BoxId, cb_w: Option<f32>, cb_h: Option<f32>) -> (f32, f32) {
        let b = self.tree.get(id);
        let &BoxKind::Replaced { natural_w, natural_h, ratio, .. } = &b.kind else { return (0.0, 0.0) };
        let r = &b.style.reset;
        let e = edges(&b.style, cb_w.unwrap_or(0.0));
        let h_edges = e.border[1] + e.border[3] + e.padding[1] + e.padding[3];
        let v_edges = e.border[0] + e.border[2] + e.padding[0] + e.padding[2];
        let content = |v: f32, edges: f32| {
            if r.box_sizing == BoxSizing::BorderBox { (v - edges).max(0.0) } else { v.max(0.0) }
        };
        let width = size(r.width, cb_w).map(|w| content(w, h_edges));
        let height = size(r.height, cb_h).map(|h| content(h, v_edges));
        let min_w = size(r.min_width, cb_w).map_or(0.0, |w| content(w, h_edges));
        let max_w = max_size(r.max_width, cb_w).map(|w| content(w, h_edges));
        let min_h = size(r.min_height, cb_h).map_or(0.0, |h| content(h, v_edges));
        let max_h = max_size(r.max_height, cb_h).map(|h| content(h, v_edges));
        let limit_w = |w: f32| max_w.map_or(w, |m| w.min(m)).max(min_w);
        let limit_h = |h: f32| max_h.map_or(h, |m| h.min(m)).max(min_h);
        // A given `aspect-ratio` replaces the natural ratio; `auto` keeps the natural one.
        let ratio = r.aspect_ratio.map(|f| f.0).filter(|v| v.is_finite() && *v > 0.0).or(ratio);
        let (w, h) = match (width, height, ratio) {
            (Some(w), Some(h), _) => (limit_w(w), limit_h(h)),
            (_, None, Some(ratio)) => {
                let natural = if natural_w > 0.0 { natural_w } else { cb_w.unwrap_or(300.0) };
                let w = limit_w(width.unwrap_or(natural));
                (w, limit_h(w / ratio))
            }
            (None, Some(h), Some(ratio)) => {
                let h = limit_h(h);
                (limit_w(h * ratio), h)
            }
            (w, h, None) => (limit_w(w.unwrap_or(natural_w)), limit_h(h.unwrap_or(natural_h))),
        };
        (clamp_len(w).max(0.0), clamp_len(h).max(0.0))
    }

    /// Lays out outside marker `m` of list item `li`, whose content box is `cb_w` wide: its
    /// right margin edge at the start of the item's content box, its baseline on the first
    /// line of the item (also in a block descendant), else at the top of the content box.
    pub(crate) fn place_marker(&mut self, li: BoxId, m: BoxId, cb_w: f32) {
        self.layout_box(m, cb_w, None, Fit::Shrink(cb_w));
        let g = self.tree.get(m).geo;
        let own = self.line_baseline(m, false).map(|b| g.border[0] + g.padding[0] + b);
        let y = match (self.line_baseline(li, false), own) {
            (Some(first), Some(own)) => first - own,
            _ => g.margin[0],
        };
        let x = -g.border_box().width - g.margin[1];
        let g = &mut self.tree.get_mut(m).geo;
        g.x = clamp_len(x);
        g.y = clamp_len(y);
    }
}

/// Left plus right margin of a box without percentages and `auto`.
pub(crate) fn fixed_margins(style: &ComputedStyle) -> f32 {
    let m = &style.reset.margin;
    size(m[1], None).unwrap_or(0.0) + size(m[3], None).unwrap_or(0.0)
}

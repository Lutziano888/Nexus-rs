//! The list of an open `select` (M13): its rows, and the picture of the list over the page. The list is built with
//! the fonts of the last layout and painted with it; its rects are in document px.

use nexus_css::{BorderStyle, Rgba};
use nexus_dom::{Document, NodeId};
use nexus_layout::{BoxTree, Rect};
use nexus_paint::{DisplayList, Item, PlacedGlyph, Radii};
use nexus_text::{Fonts, ShapeStyle};


/// Chrome's colors for a select list.
const LIST_BACKGROUND: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };
const LIST_BORDER: Rgba = Rgba { r: 118, g: 118, b: 118, a: 255 };
const LIST_SELECTED: Rgba = Rgba { r: 0, g: 117, b: 255, a: 255 };
const LIST_TEXT_SELECTED: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };

/// The list of an open `select`.
pub struct OpenSelect {
    pub node: NodeId,
    /// The list box in document px.
    pub rect: Rect,
    /// Each option with its row in document px.
    pub options: Vec<(NodeId, Rect)>,
}

/// The label of `option`: its `label` attribute, else its text with white space collapsed.
fn label(doc: &Document, option: NodeId) -> String {
    match doc.attr(option, "label") {
        Some(label) => label.to_owned(),
        None => doc.text_content(option).split_ascii_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// Adds `text` to `list` with the font of `style`, starting at `x` on the baseline `baseline`.
fn push_label(list: &mut DisplayList, fonts: &mut Fonts, style: &nexus_css::InheritedStyle, text: &str, x: f32, baseline: f32, color: Rgba) {
    if text.is_empty() {
        return;
    }
    let (group, metrics) = nexus_layout::style_font(fonts, style);
    let (features, n_features) = nexus_css::font_features(style);
    let shape = ShapeStyle {
        group,
        size: style.font_size.0,
        letter_spacing: style.letter_spacing.0,
        word_spacing: style.word_spacing.0,
        features,
        n_features,
    };
    let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
    fonts.shape(text, 0, &shape, &mut runs, &mut glyphs);
    let mut advance = 0.0;
    for run in &runs {
        let slice = &glyphs[run.glyphs.start as usize..run.glyphs.end as usize];
        let mut placed = Vec::new();
        let mut pen = 0.0;
        for g in slice {
            placed.push(PlacedGlyph { id: g.id, x: pen + g.x_offset, y: g.y_offset });
            pen += g.advance;
        }
        list.push_text(x + advance, baseline, run.face, metrics.font_size, color, &placed);
        advance += pen;
    }
}

/// Builds the list of `select` (a `select` with a box) and its picture; `None` for other elements or before layout.
pub fn build(doc: &Document, tree: &BoxTree, select: NodeId, fonts: &mut Fonts) -> Option<(OpenSelect, DisplayList)> {
    if doc.local_name(select) != Some("select") {
        return None;
    }
    let b = tree.get(tree.box_of(select)?);
    let box_rect = b.geo.border_box();
    let style = &b.style.inherited;
    let (_, metrics) = nexus_layout::style_font(fonts, style);
    let text_height = (metrics.ascent + metrics.descent).max(metrics.font_size).max(1.0);
    let row_height = text_height + 8.0;
    let options: Vec<(NodeId, String)> = doc
        .descendants(select)
        .filter(|&n| doc.local_name(n) == Some("option"))
        .map(|n| (n, label(doc, n)))
        .collect();
    let widest = options.iter().map(|(_, l)| nexus_layout::text_width(fonts, style, l)).fold(0.0, f32::max);
    let rect = Rect {
        x: box_rect.x,
        y: box_rect.y + box_rect.height,
        width: box_rect.width.max(widest + 12.0),
        height: row_height * options.len() as f32 + 2.0,
    };
    let rows: Vec<(NodeId, Rect)> = options
        .iter()
        .enumerate()
        .map(|(i, (n, _))| {
            let y = rect.y + 1.0 + i as f32 * row_height;
            (*n, Rect { x: rect.x + 1.0, y, width: rect.width - 2.0, height: row_height })
        })
        .collect();
    let selected = options.iter().position(|(n, _)| doc.attr(*n, "selected").is_some()).unwrap_or(0);
    let mut list = DisplayList::new();
    list.push(Item::Rect { rect, color: LIST_BACKGROUND, radii: Radii::default() });
    list.push(Item::Border {
        rect,
        widths: [1.0; 4],
        styles: [BorderStyle::Solid; 4],
        colors: [LIST_BORDER; 4],
        radii: Radii::default(),
    });
    for (i, (_, text)) in options.iter().enumerate() {
        let row = rows[i].1;
        let color = if i == selected {
            list.push(Item::Rect { rect: row, color: LIST_SELECTED, radii: Radii::default() });
            LIST_TEXT_SELECTED
        } else {
            style.color
        };
        let baseline = row.y + (row_height - (metrics.ascent + metrics.descent)) / 2.0 + metrics.ascent;
        push_label(&mut list, fonts, style, text, row.x + 6.0, baseline, color);
    }
    Some((OpenSelect { node: select, rect, options: rows }, list))
}

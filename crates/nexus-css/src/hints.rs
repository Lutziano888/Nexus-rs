//! Presentational hints: HTML attributes that the HTML standard (§15 "Rendering") maps to
//! CSS properties, such as `bgcolor`, `width` or `align`. They take part in the cascade as
//! author declarations with specificity zero, placed before all author rules.
//!
//! Declarations are built as typed values, never as CSS text, so an attribute value can
//! never inject other properties.

use std::sync::Arc;

use cssparser::Parser;
use nexus_dom::{ns, Document, NodeId};

use crate::properties::{
    BorderStyle, Clear, Float, FontFamily, FontSize, GenericFamily, ListStyleType, PropertyDeclaration as P, Size,
    TextAlign, VerticalAlign, WhiteSpace,
};
use crate::values::{parse_length_percentage, AllowNegative, Color, Length, LengthPercentage, Rgba};

/// A value of the HTML "rules for parsing dimension values".
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dimension {
    Px(f32),
    Percent(f32),
}

impl Dimension {
    fn is_zero(self) -> bool {
        matches!(self, Dimension::Px(v) | Dimension::Percent(v) if v == 0.0)
    }

    fn size(self) -> Size {
        match self {
            Dimension::Px(v) => Size::Lp(LengthPercentage::Length(Length::Px(v))),
            Dimension::Percent(v) => Size::Lp(LengthPercentage::Percent(v)),
        }
    }
}

fn px_size(v: f32) -> Size {
    Size::Lp(LengthPercentage::Length(Length::Px(v)))
}

fn skip_ws(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_ascii_whitespace())
}

/// Leading ASCII digits of `s` and the rest.
fn split_digits(s: &str) -> (&str, &str) {
    let end = s.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// HTML "rules for parsing dimension values": `100`, `100px` → px, `50%` → percent.
fn parse_dimension(s: &str) -> Option<Dimension> {
    let s = skip_ws(s);
    let (int, rest) = split_digits(s);
    if int.is_empty() {
        return None;
    }
    let mut value: f64 = int.parse::<f64>().ok()?;
    let mut rest = rest;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let (frac, after) = split_digits(after_dot);
        if !frac.is_empty() {
            value += format!("0.{frac}").parse::<f64>().unwrap_or(0.0);
            rest = after;
        }
    }
    let value = value.min(f32::MAX as f64) as f32;
    if rest.starts_with('%') { Some(Dimension::Percent(value)) } else { Some(Dimension::Px(value)) }
}

/// HTML "rules for parsing non-negative integers".
fn parse_non_negative(s: &str) -> Option<f32> {
    let s = skip_ws(s);
    let s = s.strip_prefix('+').unwrap_or(s);
    let (digits, _) = split_digits(s);
    if digits.is_empty() {
        return None;
    }
    Some(digits.parse::<f64>().ok()?.min(f32::MAX as f64) as f32)
}

/// HTML "rules for parsing a legacy font size": 1–7, optionally relative to 3.
fn parse_legacy_font_size(s: &str) -> Option<u8> {
    let s = skip_ws(s);
    let (sign, s) = match s.as_bytes().first() {
        Some(b'+') => (1, &s[1..]),
        Some(b'-') => (-1, &s[1..]),
        _ => (0, s),
    };
    let (digits, _) = split_digits(s);
    if digits.is_empty() {
        return None;
    }
    let n: i64 = digits.parse::<i64>().unwrap_or(i64::MAX).min(1000);
    let value = match sign {
        1 => n + 3,
        -1 => 3 - n,
        _ => n,
    };
    Some(value.clamp(1, 7) as u8)
}

/// HTML "rules for parsing a legacy colour value", used by `bgcolor`, `color`, `text`.
pub fn parse_legacy_color(input: &str) -> Option<Rgba> {
    let input = input.trim_matches(|c: char| c.is_ascii_whitespace());
    if input.is_empty() || input.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Ok((r, g, b)) = cssparser::color::parse_named_color(&input.to_ascii_lowercase()) {
        return Some(Rgba { r, g, b, a: 255 });
    }
    let bytes = input.as_bytes();
    if bytes.len() == 4 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        let d = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8 * 17;
        return Some(Rgba { r: d(bytes[1]), g: d(bytes[2]), b: d(bytes[3]), a: 255 });
    }
    // Code points above U+FFFF count as "00"; then at most 128 characters.
    let mut chars: Vec<char> = Vec::with_capacity(input.len().min(256));
    for c in input.chars() {
        if c as u32 > 0xFFFF {
            chars.extend(['0', '0']);
        } else {
            chars.push(c);
        }
        if chars.len() >= 128 {
            break;
        }
    }
    chars.truncate(128);
    if chars.first() == Some(&'#') {
        chars.remove(0);
    }
    for c in &mut chars {
        if !c.is_ascii_hexdigit() {
            *c = '0';
        }
    }
    while chars.is_empty() || chars.len() % 3 != 0 {
        chars.push('0');
    }
    let len = chars.len() / 3;
    let mut parts: Vec<&[char]> = chars.chunks(len).collect();
    if len > 8 {
        for p in &mut parts {
            *p = &p[p.len() - 8..];
        }
    }
    while parts[0].len() > 2 && parts.iter().all(|p| p[0] == '0') {
        for p in &mut parts {
            *p = &p[1..];
        }
    }
    let channel = |p: &[char]| {
        p.iter().take(2).fold(0u8, |acc, c| acc.wrapping_mul(16).wrapping_add(c.to_digit(16).unwrap_or(0) as u8))
    };
    Some(Rgba { r: channel(parts[0]), g: channel(parts[1]), b: channel(parts[2]), a: 255 })
}

/// The `fill` attribute of an SVG element, in CSS syntax.
fn svg_fill(value: Option<&str>, out: &mut Vec<P>) {
    let Some(value) = value else { return };
    let _ = crate::properties::parse_property("fill", &mut Parser::new(value), out);
}

fn color_decl(value: &str, make: fn(Color) -> P, out: &mut Vec<P>) {
    if let Some(c) = parse_legacy_color(value) {
        out.push(make(Color::Rgba(c)));
    }
}

fn text_align(value: &str) -> Option<TextAlign> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("left") {
        Some(TextAlign::Left)
    } else if v.eq_ignore_ascii_case("right") {
        Some(TextAlign::Right)
    } else if v.eq_ignore_ascii_case("center") || v.eq_ignore_ascii_case("middle") {
        Some(TextAlign::Center)
    } else if v.eq_ignore_ascii_case("justify") {
        Some(TextAlign::Justify)
    } else {
        None
    }
}

fn valign(value: &str) -> Option<VerticalAlign> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("top") {
        Some(VerticalAlign::Top)
    } else if v.eq_ignore_ascii_case("middle") || v.eq_ignore_ascii_case("center") {
        Some(VerticalAlign::Middle)
    } else if v.eq_ignore_ascii_case("bottom") {
        Some(VerticalAlign::Bottom)
    } else if v.eq_ignore_ascii_case("baseline") {
        Some(VerticalAlign::Baseline)
    } else {
        None
    }
}

fn font_families(value: &str) -> Option<Arc<[FontFamily]>> {
    let list: Vec<FontFamily> = value
        .split(',')
        .map(|f| f.trim().trim_matches(|c| c == '"' || c == '\'').trim())
        .filter(|f| !f.is_empty())
        .map(|f| match GenericFamily::from_ident(f) {
            Some(g) => FontFamily::Generic(g),
            None => FontFamily::Named(Arc::from(f)),
        })
        .collect();
    (!list.is_empty()).then(|| list.into())
}

fn ordered_list_type(value: &str) -> Option<ListStyleType> {
    match value.trim() {
        "1" => Some(ListStyleType::Decimal),
        "a" => Some(ListStyleType::LowerAlpha),
        "A" => Some(ListStyleType::UpperAlpha),
        "i" => Some(ListStyleType::LowerRoman),
        "I" => Some(ListStyleType::UpperRoman),
        _ => None,
    }
}

fn unordered_list_type(value: &str) -> Option<ListStyleType> {
    let v = value.trim();
    [("disc", ListStyleType::Disc), ("circle", ListStyleType::Circle), ("square", ListStyleType::Square)]
        .into_iter()
        .find(|(name, _)| v.eq_ignore_ascii_case(name))
        .map(|(_, t)| t)
}

fn border_widths(width: f32, style: BorderStyle, out: &mut Vec<P>) {
    let w = || Length::Px(width);
    out.extend([P::BorderTopWidth(w()), P::BorderRightWidth(w()), P::BorderBottomWidth(w()), P::BorderLeftWidth(w())]);
    out.extend([P::BorderTopStyle(style), P::BorderRightStyle(style), P::BorderBottomStyle(style), P::BorderLeftStyle(style)]);
}

/// The hints a table gives its cells: `cellpadding` and, with a `border`, a border of 1px (HTML §15.3.8).
fn cell_hints_from_table(doc: &Document, el: NodeId, out: &mut Vec<P>) {
    let table = std::iter::successors(doc.parent_element(el), |&n| doc.parent_element(n))
        .take(4)
        .find(|&n| doc.local_name(n) == Some("table"));
    let Some(table) = table else { return };
    if let Some(v) = doc.attr(table, "cellpadding").and_then(parse_non_negative) {
        let p = || LengthPercentage::Length(Length::Px(v));
        out.extend([P::PaddingTop(p()), P::PaddingRight(p()), P::PaddingBottom(p()), P::PaddingLeft(p())]);
    }
    if let Some(v) = doc.attr(table, "border") {
        if parse_non_negative(v).unwrap_or(1.0) > 0.0 {
            border_widths(1.0, BorderStyle::Inset, out);
        }
    }
}

/// Appends the presentational hints of element `el` to `out`.
pub(crate) fn presentational_hints(doc: &Document, el: NodeId, out: &mut Vec<P>) {
    let Some(data) = doc.element(el) else { return };
    if matches!(&*data.name.local, "td" | "th") {
        cell_hints_from_table(doc, el, out);
    }
    if &*data.name.local == "html" && doc.parent_element(el).is_none() {
        // `<meta name="color-scheme" content="light dark">`: the first one that can be read counts.
        let head = doc.element_children(el).find(|&c| doc.local_name(c) == Some("head"));
        let metas = head.into_iter().flat_map(|h| doc.element_children(h)).filter(|&m| doc.local_name(m) == Some("meta"));
        let mut schemes = metas
            .filter(|&m| doc.attr(m, "name").is_some_and(|n| n.eq_ignore_ascii_case("color-scheme")))
            .filter_map(|m| crate::ColorScheme::from_text(doc.attr(m, "content")?));
        out.extend(schemes.next().map(P::ColorScheme));
    }
    if data.attrs.is_empty() {
        return;
    }
    let attr = |name: &str| doc.attr(el, name);
    let local: &str = &data.name.local;

    if data.name.ns == ns!(svg) {
        if local == "svg" {
            if let Some(w) = attr("width").and_then(svg_length) {
                out.push(P::Width(w));
            }
            if let Some(h) = attr("height").and_then(svg_length) {
                out.push(P::Height(h));
            }
        }
        svg_fill(attr("fill"), out);
        return;
    }
    if data.name.ns != ns!(html) {
        return;
    }

    if matches!(local, "body" | "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th") {
        if let Some(v) = attr("bgcolor") {
            color_decl(v, P::BackgroundColor, out);
        }
    }

    match local {
        "body" => {
            if let Some(v) = attr("text") {
                color_decl(v, P::Color, out);
            }
            let margin = |primary: &str, specific: &str| {
                attr(primary).and_then(parse_non_negative).or_else(|| attr(specific).and_then(parse_non_negative))
            };
            if let Some(v) = margin("marginheight", "topmargin") {
                out.push(P::MarginTop(px_size(v)));
            }
            if let Some(v) = margin("marginheight", "bottommargin") {
                out.push(P::MarginBottom(px_size(v)));
            }
            if let Some(v) = margin("marginwidth", "leftmargin") {
                out.push(P::MarginLeft(px_size(v)));
            }
            if let Some(v) = margin("marginwidth", "rightmargin") {
                out.push(P::MarginRight(px_size(v)));
            }
        }
        "font" => {
            if let Some(v) = attr("color") {
                color_decl(v, P::Color, out);
            }
            if let Some(f) = attr("face").and_then(font_families) {
                out.push(P::FontFamily(f));
            }
            if let Some(n) = attr("size").and_then(parse_legacy_font_size) {
                out.push(P::FontSize(FontSize::Keyword(n)));
            }
        }
        // Not canvas: its width and height are the bitmap size, its natural size (HTML §15.4.3).
        // `svg` takes its `width` and `height` as presentation attributes too.
        "svg" => {
            dimensions(attr("width"), attr("height"), false, out);
            svg_fill(attr("fill"), out);
        }
        "img" | "iframe" | "video" | "embed" | "object" => {
            dimensions(attr("width"), attr("height"), false, out);
            if local != "video" {
                if let Some(v) = attr("align") {
                    replaced_align(v, out);
                }
            }
            if local == "img" {
                if let Some(d) = attr("hspace").and_then(parse_dimension) {
                    out.extend([P::MarginLeft(d.size()), P::MarginRight(d.size())]);
                }
                if let Some(d) = attr("vspace").and_then(parse_dimension) {
                    out.extend([P::MarginTop(d.size()), P::MarginBottom(d.size())]);
                }
                if let Some(w) = attr("border").and_then(parse_non_negative) {
                    border_widths(w, BorderStyle::Solid, out);
                }
            }
        }
        "table" => {
            dimensions(attr("width"), attr("height"), true, out);
            if let Some(v) = attr("cellspacing").and_then(parse_non_negative) {
                out.push(P::BorderSpacing([Length::Px(v), Length::Px(v)]));
            }
            if let Some(v) = attr("align") {
                let v = v.trim();
                if v.eq_ignore_ascii_case("center") {
                    out.extend([P::MarginLeft(Size::Auto), P::MarginRight(Size::Auto)]);
                } else if v.eq_ignore_ascii_case("left") {
                    out.push(P::Float(Float::Left));
                } else if v.eq_ignore_ascii_case("right") {
                    out.push(P::Float(Float::Right));
                }
            }
            if let Some(v) = attr("border") {
                border_widths(parse_non_negative(v).unwrap_or(1.0), BorderStyle::Outset, out);
            }
        }
        "td" | "th" => {
            dimensions(attr("width"), attr("height"), true, out);
            cell_align(attr("align"), attr("valign"), out);
            if attr("nowrap").is_some() {
                out.push(P::WhiteSpace(WhiteSpace::Nowrap));
            }
        }
        "tr" => {
            dimensions(None, attr("height"), true, out);
            cell_align(attr("align"), attr("valign"), out);
        }
        "thead" | "tbody" | "tfoot" => cell_align(attr("align"), attr("valign"), out),
        "col" | "colgroup" => {
            dimensions(attr("width"), None, false, out);
            cell_align(None, attr("valign"), out);
        }
        "hr" => {
            dimensions(attr("width"), None, false, out);
            if let Some(v) = attr("align") {
                let v = v.trim();
                let zero = || px_size(0.0);
                if v.eq_ignore_ascii_case("left") {
                    out.extend([P::MarginLeft(zero()), P::MarginRight(Size::Auto)]);
                } else if v.eq_ignore_ascii_case("right") {
                    out.extend([P::MarginLeft(Size::Auto), P::MarginRight(zero())]);
                } else if v.eq_ignore_ascii_case("center") {
                    out.extend([P::MarginLeft(Size::Auto), P::MarginRight(Size::Auto)]);
                }
            }
        }
        "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "caption" | "legend" => {
            if let Some(a) = attr("align").and_then(text_align) {
                out.push(P::TextAlign(a));
            }
        }
        "ol" => {
            if let Some(t) = attr("type").and_then(ordered_list_type) {
                out.push(P::ListStyleType(t));
            }
        }
        "ul" => {
            if let Some(t) = attr("type").and_then(unordered_list_type) {
                out.push(P::ListStyleType(t));
            }
        }
        "li" => {
            if let Some(t) = attr("type").and_then(|v| ordered_list_type(v).or_else(|| unordered_list_type(v))) {
                out.push(P::ListStyleType(t));
            }
        }
        "br" => {
            if let Some(v) = attr("clear") {
                let v = v.trim();
                let clear = if v.eq_ignore_ascii_case("left") {
                    Some(Clear::Left)
                } else if v.eq_ignore_ascii_case("right") {
                    Some(Clear::Right)
                } else if v.eq_ignore_ascii_case("all") || v.eq_ignore_ascii_case("both") {
                    Some(Clear::Both)
                } else {
                    None
                };
                if let Some(c) = clear {
                    out.push(P::Clear(c));
                }
            }
        }
        _ => {}
    }
}

/// `width`/`height` mapped to the dimension properties; `ignore_zero` for tables and cells.
fn dimensions(width: Option<&str>, height: Option<&str>, ignore_zero: bool, out: &mut Vec<P>) {
    let keep = |d: &Dimension| !(ignore_zero && d.is_zero());
    if let Some(d) = width.and_then(parse_dimension).filter(keep) {
        out.push(P::Width(d.size()));
    }
    if let Some(d) = height.and_then(parse_dimension).filter(keep) {
        out.push(P::Height(d.size()));
    }
}

/// `width` or `height` of an svg element: a CSS `<length-percentage>`, a unitless number in
/// px; negative values are kept (layout uses them as 0). `None` if invalid.
fn svg_length(value: &str) -> Option<Size> {
    let mut parser = Parser::new(value);
    let lp = parser.parse_entirely(|p| {
        if let Ok(v) = p.try_parse(|p| p.expect_number()) {
            return Ok(LengthPercentage::Length(Length::Px(v)));
        }
        parse_length_percentage(p, AllowNegative::Yes)
    });
    lp.ok().map(Size::Lp)
}

fn cell_align(align: Option<&str>, valign_attr: Option<&str>, out: &mut Vec<P>) {
    if let Some(a) = align.and_then(text_align) {
        out.push(P::TextAlign(a));
    }
    if let Some(v) = valign_attr.and_then(valign) {
        out.push(P::VerticalAlign(v));
    }
}

/// `align` on img, object, iframe and embed.
fn replaced_align(value: &str, out: &mut Vec<P>) {
    let v = value.trim().to_ascii_lowercase();
    let decl = match v.as_str() {
        "left" => P::Float(Float::Left),
        "right" => P::Float(Float::Right),
        "top" => P::VerticalAlign(VerticalAlign::Top),
        "middle" | "absmiddle" | "center" => P::VerticalAlign(VerticalAlign::Middle),
        "bottom" | "baseline" => P::VerticalAlign(VerticalAlign::Baseline),
        "texttop" => P::VerticalAlign(VerticalAlign::TextTop),
        "absbottom" => P::VerticalAlign(VerticalAlign::Bottom),
        _ => return,
    };
    out.push(decl);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_rules() {
        assert_eq!(parse_dimension(" 12.5px"), Some(Dimension::Px(12.5)));
        assert_eq!(parse_dimension("5."), Some(Dimension::Px(5.0)));
        assert_eq!(parse_dimension("+5"), None);
        assert_eq!(parse_dimension("99999999999999999999999999999999999999999999"), Some(Dimension::Px(f32::MAX)));
    }

    #[test]
    fn legacy_font_sizes() {
        assert_eq!(parse_legacy_font_size(" +2"), Some(5));
        assert_eq!(parse_legacy_font_size("-9"), Some(1));
        assert_eq!(parse_legacy_font_size("99999999999999999999"), Some(7));
        assert_eq!(parse_legacy_font_size("+"), None);
    }
}

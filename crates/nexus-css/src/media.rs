//! Media queries (`@media`, `media=""`) and `@supports` conditions.

use cssparser::{Delimiter, Parser, Token};

use crate::selectors::parse_selector_list_from;
use crate::values::{err, PErr};

/// The viewport media queries are evaluated against (CSS pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    pub width: f32,
    pub height: f32,
    /// Device pixels per CSS pixel (`resolution`, `-webkit-device-pixel-ratio`).
    pub scale: f32,
    /// The user prefers dark pages (`prefers-color-scheme`).
    pub dark: bool,
}

impl Device {
    pub const DESKTOP: Device = Device { width: 1280.0, height: 800.0, scale: 1.0, dark: false };
}

/// Default font size used for `em` in media queries.
const MEDIA_EM: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub struct MediaQueryList(Vec<MediaQuery>);

#[derive(Clone, Debug, PartialEq)]
enum MediaQuery {
    /// Unparseable query: never matches.
    Invalid,
    Query { negated: bool, media_type: MediaType, condition: Option<Condition> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum MediaType {
    All,
    Screen,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
enum Condition {
    Not(Box<Condition>),
    And(Vec<Condition>),
    Or(Vec<Condition>),
    Feature(Feature),
    /// Syntactically valid but unknown: evaluates to "unknown" (false).
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
enum MValue {
    Len(f32),
    Num(f32),
    Ratio(f32),
    Res(f32),
    Ident(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmp {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
enum Feature {
    Boolean(String),
    /// name, comparison as "device <cmp> value"
    Compare(String, Cmp, MValue),
    /// `a < name < b`: both comparisons as "device <cmp> value".
    Range(String, Cmp, MValue, Cmp, MValue),
}

impl MediaQueryList {
    /// An empty list matches everything.
    pub fn evaluate(&self, d: &Device) -> bool {
        self.0.is_empty() || self.0.iter().any(|q| q.evaluate(d))
    }
}

impl MediaQuery {
    fn evaluate(&self, d: &Device) -> bool {
        match self {
            MediaQuery::Invalid => false,
            MediaQuery::Query { negated, media_type, condition } => {
                let type_ok = *media_type != MediaType::Other;
                let cond = condition.as_ref().map_or(Some(true), |c| c.eval(d));
                let result = match (type_ok, cond) {
                    (false, _) => Some(false),
                    (true, c) => c,
                };
                match (negated, result) {
                    (true, Some(r)) => !r,
                    (false, Some(r)) => r,
                    (_, None) => false,
                }
            }
        }
    }
}

impl Condition {
    /// Three-valued: `None` is "unknown".
    fn eval(&self, d: &Device) -> Option<bool> {
        match self {
            Condition::Not(c) => c.eval(d).map(|b| !b),
            Condition::And(v) => {
                let mut unknown = false;
                for c in v {
                    match c.eval(d) {
                        Some(false) => return Some(false),
                        None => unknown = true,
                        _ => {}
                    }
                }
                if unknown { None } else { Some(true) }
            }
            Condition::Or(v) => {
                let mut unknown = false;
                for c in v {
                    match c.eval(d) {
                        Some(true) => return Some(true),
                        None => unknown = true,
                        _ => {}
                    }
                }
                if unknown { None } else { Some(false) }
            }
            Condition::Feature(f) => f.eval(d),
            Condition::Unknown => None,
        }
    }
}

/// Device value of a numeric feature.
fn device_number(name: &str, d: &Device) -> Option<(f32, fn(&MValue) -> Option<f32>)> {
    fn len(v: &MValue) -> Option<f32> {
        match v {
            MValue::Len(x) => Some(*x),
            MValue::Num(x) if *x == 0.0 => Some(0.0),
            _ => None,
        }
    }
    fn ratio(v: &MValue) -> Option<f32> {
        match v {
            MValue::Ratio(x) | MValue::Num(x) => Some(*x),
            _ => None,
        }
    }
    fn res(v: &MValue) -> Option<f32> {
        match v {
            MValue::Res(x) => Some(*x),
            _ => None,
        }
    }
    fn num(v: &MValue) -> Option<f32> {
        match v {
            MValue::Num(x) => Some(*x),
            _ => None,
        }
    }
    Some(match name {
        "width" | "device-width" => (d.width, len),
        "height" | "device-height" => (d.height, len),
        "aspect-ratio" | "device-aspect-ratio" => (d.width / d.height, ratio),
        "resolution" => (d.scale, res),
        "-webkit-device-pixel-ratio" | "device-pixel-ratio" => (d.scale, num),
        "color" => (8.0, num),
        "monochrome" | "grid" | "color-index" => (0.0, num),
        _ => return None,
    })
}

fn device_ident(name: &str, d: &Device) -> Option<&'static str> {
    Some(match name {
        "orientation" => {
            if d.height >= d.width {
                "portrait"
            } else {
                "landscape"
            }
        }
        "prefers-color-scheme" => if d.dark { "dark" } else { "light" },
        "prefers-reduced-motion" | "prefers-reduced-transparency" | "prefers-contrast" | "prefers-reduced-data" => {
            "no-preference"
        }
        "hover" | "any-hover" => "hover",
        "pointer" | "any-pointer" => "fine",
        "scripting" => "none",
        "update" => "fast",
        "display-mode" => "browser",
        "forced-colors" | "inverted-colors" => "none",
        "color-gamut" => "srgb",
        "dynamic-range" | "video-dynamic-range" => "standard",
        "overflow-block" => "scroll",
        "overflow-inline" => "scroll",
        _ => return None,
    })
}

impl Feature {
    fn eval(&self, d: &Device) -> Option<bool> {
        match self {
            Feature::Boolean(name) => {
                if let Some((v, _)) = device_number(name, d) {
                    return Some(v != 0.0);
                }
                device_ident(name, d).map(|v| !matches!(v, "none" | "no-preference"))
            }
            Feature::Range(name, c1, v1, c2, v2) => {
                let a = Feature::Compare(name.clone(), *c1, v1.clone()).eval(d);
                let b = Feature::Compare(name.clone(), *c2, v2.clone()).eval(d);
                match (a, b) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
            Feature::Compare(name, cmp, value) => {
                if let Some((dv, conv)) = device_number(name, d) {
                    let v = conv(value)?;
                    return Some(match cmp {
                        Cmp::Eq => (dv - v).abs() < 1e-3,
                        Cmp::Lt => dv < v,
                        Cmp::Le => dv <= v + 1e-3,
                        Cmp::Gt => dv > v,
                        Cmp::Ge => dv + 1e-3 >= v,
                    });
                }
                let dv = device_ident(name, d)?;
                match (cmp, value) {
                    (Cmp::Eq, MValue::Ident(v)) => Some(dv.eq_ignore_ascii_case(v)),
                    _ => None,
                }
            }
        }
    }
}

pub fn parse_media_query_list(css: &str) -> MediaQueryList {
    let mut input = Parser::new(css);
    parse_media_query_list_from(&mut input)
}

pub(crate) fn parse_media_query_list_from(input: &mut Parser<'_>) -> MediaQueryList {
    let mut list = Vec::new();
    if input.is_exhausted() {
        return MediaQueryList(list);
    }
    loop {
        let q = input.parse_until_before(Delimiter::Comma, |i| {
            let q = parse_query(i)?;
            i.expect_exhausted()?;
            Ok::<_, PErr>(q)
        });
        list.push(q.unwrap_or(MediaQuery::Invalid));
        if input.next().is_err() {
            break;
        }
    }
    MediaQueryList(list)
}

fn parse_query<'i>(input: &mut Parser<'i>) -> Result<MediaQuery, PErr> {
    // Condition-only query: "(…)" or "not (…)".
    if let Ok(c) = input.try_parse(parse_condition) {
        return Ok(MediaQuery::Query { negated: false, media_type: MediaType::All, condition: Some(c) });
    }
    let mut negated = false;
    let mut ident = input.expect_ident()?.to_ascii_lowercase();
    if ident == "not" || ident == "only" {
        negated = ident == "not";
        ident = input.expect_ident()?.to_ascii_lowercase();
    }
    let media_type = match ident.as_str() {
        "all" => MediaType::All,
        "screen" => MediaType::Screen,
        "and" | "or" | "not" | "only" | "layer" => return Err(err(input)),
        _ => MediaType::Other,
    };
    let condition = if input.try_parse(|i| i.expect_ident_matching("and")).is_ok() {
        Some(parse_condition_without_or(input)?)
    } else {
        None
    };
    Ok(MediaQuery::Query { negated, media_type, condition })
}

/// After `<type> and`: only `and` chains are allowed.
fn parse_condition_without_or<'i>(input: &mut Parser<'i>) -> Result<Condition, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
        return Ok(Condition::Not(Box::new(parse_in_parens(input)?)));
    }
    let mut v = vec![parse_in_parens(input)?];
    while input.try_parse(|i| i.expect_ident_matching("and")).is_ok() {
        v.push(parse_in_parens(input)?);
    }
    Ok(if v.len() == 1 { v.remove(0) } else { Condition::And(v) })
}

fn parse_condition<'i>(input: &mut Parser<'i>) -> Result<Condition, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
        return Ok(Condition::Not(Box::new(parse_in_parens(input)?)));
    }
    let first = parse_in_parens(input)?;
    let mut v = vec![first];
    let mut op: Option<String> = None;
    loop {
        let next = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase()));
        match next {
            Ok(word) if word == "and" || word == "or" => {
                if op.as_ref().is_some_and(|o| *o != word) {
                    return Err(err(input));
                }
                op = Some(word);
                v.push(parse_in_parens(input)?);
            }
            Ok(_) => return Err(err(input)),
            Err(_) => break,
        }
    }
    Ok(match (v.len(), op.as_deref()) {
        (1, _) => v.remove(0),
        (_, Some("or")) => Condition::Or(v),
        _ => Condition::And(v),
    })
}

fn parse_in_parens<'i>(input: &mut Parser<'i>) -> Result<Condition, PErr> {
    match input.next()?.clone() {
        Token::ParenthesisBlock => input.parse_nested_block(|i| {
            if let Ok(c) = i.try_parse(|i| {
                let c = parse_condition(i)?;
                i.expect_exhausted()?;
                Ok::<_, PErr>(c)
            }) {
                return Ok(c);
            }
            if let Ok(f) = i.try_parse(|i| {
                let f = parse_feature(i)?;
                i.expect_exhausted()?;
                Ok::<_, PErr>(f)
            }) {
                return Ok(Condition::Feature(f));
            }
            while i.next().is_ok() {}
            Ok(Condition::Unknown)
        }),
        Token::Function(_) => {
            input.parse_nested_block(|i| {
                while i.next().is_ok() {}
                Ok::<_, PErr>(())
            })?;
            Ok(Condition::Unknown)
        }
        _ => Err(err(input)),
    }
}

fn parse_value<'i>(input: &mut Parser<'i>) -> Result<MValue, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => {
            if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                let den = input.expect_number()?;
                if den == 0.0 {
                    return Err(err(input));
                }
                return Ok(MValue::Ratio(value / den));
            }
            Ok(MValue::Num(value))
        }
        Token::Dimension { value, ref unit, .. } => {
            let u = unit.to_ascii_lowercase();
            Ok(match u.as_str() {
                "px" => MValue::Len(value),
                "em" | "rem" => MValue::Len(value * MEDIA_EM),
                "pt" => MValue::Len(value * 96.0 / 72.0),
                "in" => MValue::Len(value * 96.0),
                "cm" => MValue::Len(value * 96.0 / 2.54),
                "mm" => MValue::Len(value * 96.0 / 25.4),
                "dppx" | "x" => MValue::Res(value),
                "dpi" => MValue::Res(value / 96.0),
                "dpcm" => MValue::Res(value * 2.54 / 96.0),
                _ => return Err(err(input)),
            })
        }
        Token::Ident(ref id) => Ok(MValue::Ident(id.to_ascii_lowercase())),
        _ => Err(err(input)),
    }
}

fn parse_cmp<'i>(input: &mut Parser<'i>) -> Result<Cmp, PErr> {
    let first = match input.next()?.clone() {
        Token::Delim(c @ ('<' | '>' | '=')) => c,
        _ => return Err(err(input)),
    };
    let eq = first != '=' && input.try_parse(|i| i.expect_delim('=')).is_ok();
    Ok(match (first, eq) {
        ('=', _) => Cmp::Eq,
        ('<', false) => Cmp::Lt,
        ('<', true) => Cmp::Le,
        ('>', false) => Cmp::Gt,
        _ => Cmp::Ge,
    })
}

fn flip(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Gt,
        Cmp::Le => Cmp::Ge,
        Cmp::Gt => Cmp::Lt,
        Cmp::Ge => Cmp::Le,
        Cmp::Eq => Cmp::Eq,
    }
}

/// Strips vendor prefixes and min-/max- into a comparison.
fn normalize(name: &str) -> (String, Option<Cmp>) {
    let lower = name.to_ascii_lowercase();
    for (prefix, cmp) in [("-webkit-min-", Cmp::Ge), ("-webkit-max-", Cmp::Le), ("min--moz-", Cmp::Ge), ("min-", Cmp::Ge), ("max-", Cmp::Le)] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = if prefix.starts_with("-webkit") { format!("-webkit-{rest}") } else { rest.to_string() };
            return (rest, Some(cmp));
        }
    }
    (lower, None)
}

fn parse_feature<'i>(input: &mut Parser<'i>) -> Result<Feature, PErr> {
    // name [: value] | name op value
    if let Ok(name) = input.try_parse(|i| i.expect_ident().map(|s| s.to_string())) {
        if input.is_exhausted() {
            return Ok(Feature::Boolean(normalize(&name).0));
        }
        if input.try_parse(|i| i.expect_colon()).is_ok() {
            let value = parse_value(input)?;
            let (n, cmp) = normalize(&name);
            return Ok(Feature::Compare(n, cmp.unwrap_or(Cmp::Eq), value));
        }
        let cmp = parse_cmp(input)?;
        let value = parse_value(input)?;
        return Ok(Feature::Compare(name.to_ascii_lowercase(), cmp, value));
    }
    // value op name [op value]
    let v1 = parse_value(input)?;
    let c1 = parse_cmp(input)?;
    let name = input.expect_ident()?.to_ascii_lowercase();
    if input.is_exhausted() {
        return Ok(Feature::Compare(name, flip(c1), v1));
    }
    let c2 = parse_cmp(input)?;
    let v2 = parse_value(input)?;
    Ok(Feature::Range(name, flip(c1), v1, c2, v2))
}

// ---------- @supports ----------

/// Whether the `@supports` condition `text` holds (`CSS.supports`); false when it cannot be read.
pub fn supports_condition(text: &str) -> bool {
    let mut parser = Parser::new(text);
    eval_supports(&mut parser).unwrap_or(false) && parser.is_exhausted()
}

/// Evaluates an `@supports` prelude.
pub(crate) fn eval_supports<'i>(input: &mut Parser<'i>) -> Result<bool, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
        return Ok(!supports_in_parens(input)?);
    }
    let mut result = supports_in_parens(input)?;
    let mut op: Option<String> = None;
    while let Ok(word) = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
        if (word != "and" && word != "or") || op.as_ref().is_some_and(|o| *o != word) {
            return Err(err(input));
        }
        let rhs = supports_in_parens(input)?;
        result = if word == "and" { result && rhs } else { result || rhs };
        op = Some(word);
    }
    Ok(result)
}

fn supports_in_parens<'i>(input: &mut Parser<'i>) -> Result<bool, PErr> {
    match input.next()?.clone() {
        Token::ParenthesisBlock => input.parse_nested_block(|i| {
            if let Ok(b) = i.try_parse(|i| {
                let b = eval_supports(i)?;
                i.expect_exhausted()?;
                Ok::<_, PErr>(b)
            }) {
                return Ok(b);
            }
            let name = i.expect_ident()?.to_string();
            i.expect_colon()?;
            if name.starts_with("--") {
                while i.next().is_ok() {}
                return Ok(true);
            }
            // Holds when the declaration would be kept in a style sheet (`var()` always would, for a property we know).
            let start = i.position();
            while i.next_including_whitespace_and_comments().is_ok() {}
            let value = i.slice_from(start);
            Ok(!crate::declarations::parse_declaration_block(&format!("{name}:{value}")).decls.is_empty())
        }),
        Token::Function(ref f) if f.eq_ignore_ascii_case("selector") => {
            input.parse_nested_block(|i| Ok::<_, PErr>(parse_selector_list_from(i).is_ok() && i.is_exhausted()))
        }
        Token::Function(_) => {
            input.parse_nested_block(|i| {
                while i.next().is_ok() {}
                Ok::<_, PErr>(())
            })?;
            Ok(false)
        }
        _ => Err(err(input)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, scale: f32) -> bool {
        parse_media_query_list(query).evaluate(&Device { scale, ..Device::DESKTOP })
    }

    #[test]
    fn a_declaration_is_supported_when_a_style_sheet_would_keep_it() {
        for (condition, want) in [
            ("(color: red)", true),
            ("(color: var(--primary))", true),
            ("(margin: var(--a) 1px)", true),
            ("(margin-inline: 1px 2px)", true),
            ("(color: red !important)", true),
            ("(colour: var(--a))", false),
            ("(color: red blue)", false),
            ("(color: 12px)", false),
            ("(--x: anything at all)", true),
            ("(display: grid) and (not (display: nonsense))", true),
        ] {
            assert_eq!(supports_condition(condition), want, "{condition}");
        }
    }

    #[test]
    fn resolution_follows_the_scale() {
        assert!(!matches("(min-resolution: 2dppx)", 1.0));
        assert!(matches("(min-resolution: 2dppx)", 2.0));
        assert!(matches("(-webkit-min-device-pixel-ratio: 1.5)", 2.0));
        assert!(!matches("(-webkit-min-device-pixel-ratio: 1.5)", 1.0));
    }
}

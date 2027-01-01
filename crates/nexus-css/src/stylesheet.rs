//! Stylesheet parsing: style rules, `@media`, `@supports`, `@layer`, `@import`.

use std::sync::Arc;

use cssparser::{AtRuleParser, CowRcStr, Parser, ParserState, QualifiedRuleParser, StyleSheetParser, Token};

use crate::declarations::{parse_declarations_from, DeclarationBlock};
use crate::properties::{Content, ContentItem, PropertyDeclaration};
use crate::media::{eval_supports, parse_media_query_list_from, MediaQueryList};
use crate::selectors::{parse_selector_list_from, SelectorList};
use crate::values::{err, PErr};

/// Nesting deeper than this (`@media` inside `@media` …) is dropped.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Origin {
    UserAgent,
    Author,
}

#[derive(Clone, Debug)]
pub struct Stylesheet {
    pub origin: Origin,
    pub rules: Vec<CssRule>,
}

#[derive(Clone, Debug)]
pub enum CssRule {
    Style(StyleRule),
    Media(MediaQueryList, Vec<CssRule>),
    /// `@import url media`; resolved by the page loader.
    Import(Arc<str>, MediaQueryList),
    FontFace(FontFace),
    Keyframes(Arc<Keyframes>),
}

/// One `@keyframes` rule: the frames sorted by offset (0 ..= 1); a frame listed under several offsets is repeated.
#[derive(Clone, Debug)]
pub struct Keyframes {
    pub name: Arc<str>,
    pub frames: Vec<(f32, Arc<DeclarationBlock>)>,
}

#[derive(Clone, Debug)]
pub struct StyleRule {
    /// Shared with the [`crate::RuleIndex`], which is kept from one styling of a page to the next.
    pub selectors: Arc<SelectorList>,
    pub block: Arc<DeclarationBlock>,
}

/// One `@font-face` rule: a face the page brings itself.
#[derive(Clone, Debug)]
pub struct FontFace {
    pub family: Arc<str>,
    /// Usable sources in the order of the rule; a source without `url()` is dropped.
    pub sources: Vec<FontSource>,
    pub weight: u16,
    pub italic: bool,
    /// Inclusive code point ranges; empty means every code point.
    pub unicode_range: Vec<(u32, u32)>,
    pub display: FontDisplay,
    /// `font-stretch`: how wide the letters are, from and to, in percent.
    pub stretch: (f32, f32),
}

impl FontFace {
    /// How well it fits text of normal width, the least first: narrower faces come before wider ones (CSS Fonts 4 §5.2).
    pub fn stretch_rank(&self) -> (bool, f32) {
        let (from, to) = self.stretch;
        if from > 100.0 { (true, from - 100.0) } else { (false, (100.0 - to).max(0.0)) }
    }
}

#[derive(Clone, Debug)]
pub struct FontSource {
    pub url: Arc<str>,
    /// `format(...)` of the entry, lowercase (`woff2`, `woff`, `truetype`, ...).
    pub format: Option<Arc<str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FontDisplay {
    #[default]
    Auto,
    Block,
    Swap,
    Fallback,
    Optional,
}

impl Stylesheet {
    /// Number of style rules, including those nested in `@media`.
    pub fn style_rule_count(&self) -> usize {
        fn count(rules: &[CssRule]) -> usize {
            rules
                .iter()
                .map(|r| match r {
                    CssRule::Style(_) => 1,
                    CssRule::Media(_, inner) => count(inner),
                    CssRule::Import(..) | CssRule::FontFace(_) | CssRule::Keyframes(_) => 0,
                })
                .sum()
        }
        count(&self.rules)
    }

    /// Replaces every `url` of the `background-image` declarations (also inside `@media`) with `resolve(url)`;
    /// `None` empties that layer.
    pub fn resolve_urls(&mut self, resolve: &dyn Fn(&str) -> Option<Arc<str>>) {
        fn walk(rules: &mut [CssRule], resolve: &dyn Fn(&str) -> Option<Arc<str>>) {
            for rule in rules {
                match rule {
                    CssRule::Style(r) => {
                        let has_image = r.block.decls.iter().any(|d| {
                            matches!(d.decl, PropertyDeclaration::BackgroundImage(_) | PropertyDeclaration::MaskImage(_) | PropertyDeclaration::Content(_))
                        });
                        if !has_image {
                            continue;
                        }
                        for d in &mut Arc::make_mut(&mut r.block).decls {
                            if let PropertyDeclaration::BackgroundImage(list) | PropertyDeclaration::MaskImage(list) = &mut d.decl {
                                *list = list
                                    .iter()
                                    .map(|u| match u.as_deref() {
                                        Some(g) if g.starts_with(crate::GRADIENT_MARK) => u.clone(),
                                        other => other.and_then(resolve),
                                    })
                                    .collect();
                            }
                            if let PropertyDeclaration::Content(Content::Items(items)) = &mut d.decl
                                && items.iter().any(|i| matches!(i, ContentItem::Image(_)))
                            {
                                *items = items
                                    .iter()
                                    .map(|i| match i {
                                        ContentItem::Image(u) => ContentItem::Image(resolve(u).unwrap_or_else(|| u.clone())),
                                        other => other.clone(),
                                    })
                                    .collect();
                            }
                        }
                    }
                    CssRule::Media(_, inner) => walk(inner, resolve),
                    CssRule::FontFace(f) => {
                        f.sources = f.sources.iter().filter_map(|s| Some(FontSource { url: resolve(&s.url)?, format: s.format.clone() })).collect();
                    }
                    CssRule::Import(..) | CssRule::Keyframes(_) => {}
                }
            }
        }
        walk(&mut self.rules, resolve);
    }

    /// The `@keyframes` rule called `name` (the last one, also inside `@media`).
    pub fn keyframes(&self, name: &str) -> Option<&Arc<Keyframes>> {
        fn find<'a>(rules: &'a [CssRule], name: &str) -> Option<&'a Arc<Keyframes>> {
            rules.iter().rev().find_map(|r| match r {
                CssRule::Keyframes(k) if &*k.name == name => Some(k),
                CssRule::Media(_, inner) => find(inner, name),
                _ => None,
            })
        }
        find(&self.rules, name)
    }
}

pub fn parse_stylesheet(css: &str, origin: Origin) -> Stylesheet {
    let mut input = Parser::new(css);
    let rules = parse_rule_list(&mut input, 0, true);
    Stylesheet { origin, rules }
}

fn parse_rule_list(input: &mut Parser<'_>, depth: usize, top_level: bool) -> Vec<CssRule> {
    let mut parser = RuleParser { depth, imports_allowed: top_level };
    let mut rules = Vec::new();
    for result in StyleSheetParser::new(input, &mut parser) {
        if let Ok(mut chunk) = result {
            rules.append(&mut chunk);
        }
    }
    rules
}

struct RuleParser {
    depth: usize,
    imports_allowed: bool,
}

enum AtPrelude {
    Media(MediaQueryList),
    Supports(bool),
    Layer,
    Import(Arc<str>, MediaQueryList),
    LayerStatement,
    FontFace,
    Keyframes(Arc<str>),
}

/// Reads an `@font-face` block into a face; `None` when the family or every source is missing.
fn parse_font_face(input: &mut Parser<'_>) -> Result<Option<FontFace>, PErr> {
    let mut family: Option<Arc<str>> = None;
    let mut sources: Vec<FontSource> = Vec::new();
    let (mut weight, mut italic) = (400, false);
    let (mut unicode_range, mut display) = (Vec::new(), FontDisplay::Auto);
    let mut stretch = (100.0, 100.0);
    {
        loop {
            let name = match input.next() {
                Ok(Token::Ident(name)) => name.to_ascii_lowercase(),
                Ok(_) => return Err(err(input)),
                Err(_) => break,
            };
            input.expect_colon()?;
            let value = input.parse_until_before(cssparser::Delimiter::Semicolon, |i| {
                let start = i.position();
                while i.next_including_whitespace_and_comments().is_ok() {}
                Ok::<_, PErr>(i.slice_from(start).trim().to_owned())
            })?;
            input.expect_semicolon().ok();
            let lower = value.to_ascii_lowercase();
            match name.as_str() {
                "font-family" => family = Some(Arc::from(unquote(&value))),
                "src" => sources = parse_font_sources(&value),
                "font-weight" => weight = parse_font_weight(&lower),
                "font-style" => italic = lower.starts_with("italic") || lower.starts_with("oblique"),
                "font-stretch" => stretch = parse_font_stretch(&lower),
                "unicode-range" => unicode_range = parse_unicode_range(&value),
                "font-display" => {
                    display = match lower.as_str() {
                        "block" => FontDisplay::Block,
                        "swap" => FontDisplay::Swap,
                        "fallback" => FontDisplay::Fallback,
                        "optional" => FontDisplay::Optional,
                        _ => FontDisplay::Auto,
                    }
                }
                _ => {}
            }
        }
    }
    let Some(family) = family.filter(|f| !f.is_empty()) else { return Ok(None) };
    if sources.is_empty() {
        return Ok(None);
    }
    Ok(Some(FontFace { family, sources, weight, italic, unicode_range, display, stretch }))
}

/// One width or two, as keywords or percentages; what cannot be read is the normal width.
fn parse_font_stretch(value: &str) -> (f32, f32) {
    let one = |word: &str| match word {
        "ultra-condensed" => Some(50.0),
        "extra-condensed" => Some(62.5),
        "condensed" => Some(75.0),
        "semi-condensed" => Some(87.5),
        "normal" | "auto" => Some(100.0),
        "semi-expanded" => Some(112.5),
        "expanded" => Some(125.0),
        "extra-expanded" => Some(150.0),
        "ultra-expanded" => Some(200.0),
        _ => word.strip_suffix('%')?.parse().ok().filter(|v: &f32| v.is_finite() && *v >= 0.0),
    };
    let widths: Option<Vec<f32>> = value.split_ascii_whitespace().map(one).collect();
    match widths.as_deref() {
        Some(&[w]) => (w, w),
        Some(&[a, b]) => (a.min(b), a.max(b)),
        _ => (100.0, 100.0),
    }
}

/// The value without its pair of quotes.
fn unquote(value: &str) -> &str {
    let t = value.trim();
    let b = t.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] { &t[1..t.len() - 1] } else { t }
}

/// `url(a.woff2) format('woff2'), url("b.ttf")` → its sources.
fn parse_font_sources(value: &str) -> Vec<FontSource> {
    let mut out = Vec::new();
    for entry in value.split(',') {
        let mut lower = entry.to_owned();
        lower.make_ascii_lowercase();
        let Some(at) = lower.find("url(") else { continue };
        let rest = &entry[at + 4..];
        let Some(close) = rest.find(')') else { continue };
        let url = unquote(&rest[..close]);
        if url.is_empty() {
            continue;
        }
        let after = at + 4 + close;
        let format = lower[after..].find("format(").map(|f| {
            let r = &entry[after + f + 7..];
            let end = r.find(')').unwrap_or(r.len());
            Arc::from(unquote(&r[..end]).to_ascii_lowercase())
        });
        out.push(FontSource { url: Arc::from(url), format });
    }
    out
}

fn parse_font_weight(value: &str) -> u16 {
    match value.trim() {
        "normal" => 400,
        "bold" => 700,
        w => w.parse::<u16>().map_or(400, |w| w.clamp(1, 1000)),
    }
}

/// `U+0-7F, U+E000-E0FF, U+4??` → the inclusive ranges.
fn parse_unicode_range(value: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        let Some(hex) = part.strip_prefix("U+").or_else(|| part.strip_prefix("u+")) else { continue };
        let wild = |s: &str, fill: &str| u32::from_str_radix(&s.replace('?', fill), 16).ok();
        let range = match hex.split_once('-') {
            Some((a, b)) => wild(a, "0").zip(wild(b, "F")),
            None if hex.contains('?') => wild(hex, "0").zip(wild(hex, "F")),
            None => u32::from_str_radix(hex, 16).ok().map(|v| (v, v)),
        };
        if let Some((a, b)) = range {
            if a <= 0x10FFFF && b <= 0x10FFFF {
                out.push((a.min(b), a.max(b)));
            }
        }
    }
    out
}

impl<'i> QualifiedRuleParser<'i> for RuleParser {
    /// The selectors and their source text (nested rules are written relative to it).
    type Prelude = (SelectorList, String);
    type QualifiedRule = Vec<CssRule>;
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<(SelectorList, String), PErr> {
        self.imports_allowed = false;
        let start = input.position();
        let list = parse_selector_list_from(input).map_err(|_| err(input))?;
        Ok((list, input.slice_from(start).trim().to_owned()))
    }

    fn parse_block(&mut self, prelude: (SelectorList, String), _start: &ParserState, input: &mut Parser<'i>) -> Result<Vec<CssRule>, PErr> {
        let (selectors, text) = prelude;
        let start = input.position();
        while input.next_including_whitespace_and_comments().is_ok() {}
        let body = input.slice_from(start);
        if !body.contains('{') {
            let block = parse_declarations_from(&mut Parser::new(body));
            return Ok(vec![CssRule::Style(StyleRule { selectors: Arc::new(selectors), block: Arc::new(block) })]);
        }
        // CSS nesting: the declarations belong to this rule, each nested rule is written out with its full selector.
        let (decls, nested) = split_nested(body);
        let block = parse_declarations_from(&mut Parser::new(&decls));
        let mut rules = vec![CssRule::Style(StyleRule { selectors: Arc::new(selectors), block: Arc::new(block) })];
        if self.depth + 1 < MAX_DEPTH {
            for (prelude, inner) in nested {
                if let Some(css) = nest_css(&text, &prelude, &inner) {
                    rules.extend(parse_rule_list(&mut Parser::new(&css), self.depth + 1, false));
                }
            }
        }
        Ok(rules)
    }
}

/// Splits the body of a style rule into its declarations and its nested rules (`prelude`, `inner block`).
fn split_nested(body: &str) -> (String, Vec<(String, String)>) {
    let (mut decls, mut nested) = (String::new(), Vec::new());
    let (mut depth, mut stmt, mut block_start, mut prelude_end) = (0usize, 0usize, 0usize, 0usize);
    let mut quote: Option<char> = None;
    let bytes: Vec<(usize, char)> = body.char_indices().collect();
    let mut k = 0;
    while k < bytes.len() {
        let (i, c) = bytes[k];
        if let Some(q) = quote {
            if c == '\\' {
                k += 1;
            } else if c == q {
                quote = None;
            }
        } else if c == '/' && body[i..].starts_with("/*") {
            match body[i + 2..].find("*/") {
                Some(e) => {
                    let end = i + 2 + e + 2;
                    while k < bytes.len() && bytes[k].0 < end {
                        k += 1;
                    }
                    continue;
                }
                None => break,
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '{' {
            if depth == 0 {
                prelude_end = i;
                block_start = i + 1;
            }
            depth += 1;
        } else if c == '}' && depth > 0 {
            depth -= 1;
            if depth == 0 {
                let prelude = body[stmt..prelude_end].trim();
                if prelude.starts_with("--") {
                    decls.push_str(&body[stmt..=i]);
                } else {
                    nested.push((prelude.to_owned(), body[block_start..i].to_owned()));
                }
                stmt = i + 1;
            }
        } else if c == ';' && depth == 0 {
            decls.push_str(&body[stmt..=i]);
            stmt = i + 1;
        }
        k += 1;
    }
    if stmt < body.len() && depth == 0 {
        decls.push_str(&body[stmt..]);
    }
    (decls, nested)
}

/// Splits at top-level commas (not inside parentheses or brackets).
fn split_commas(list: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0i32, 0usize);
    for (i, c) in list.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(list[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(list[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// The stylesheet text of one nested rule: its selectors joined with the parent's (`&` is the parent; without it the
/// nested selector is a descendant), or the conditional group around a rule for the parent holding the declarations.
fn nest_css(parent: &str, prelude: &str, inner: &str) -> Option<String> {
    if let Some(at) = prelude.strip_prefix('@') {
        let name = at.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or("").to_ascii_lowercase();
        return matches!(name.as_str(), "media" | "supports" | "layer" | "container").then(|| format!("{prelude} {{ {parent} {{ {inner} }} }}"));
    }
    let (parents, kids) = (split_commas(parent), split_commas(prelude));
    if parents.is_empty() || kids.is_empty() || parents.len() * kids.len() > 64 {
        return None;
    }
    let mut joined = Vec::new();
    for k in &kids {
        for p in &parents {
            joined.push(if k.contains('&') { k.replace('&', p) } else { format!("{p} {k}") });
        }
    }
    Some(format!("{} {{ {inner} }}", joined.join(", ")))
}

impl<'i> AtRuleParser<'i> for RuleParser {
    type Prelude = AtPrelude;
    type AtRule = Vec<CssRule>;
    type Error = ();

    fn parse_prelude(&mut self, name: CowRcStr<'i>, input: &mut Parser<'i>) -> Result<AtPrelude, PErr> {
        let lower = name.to_ascii_lowercase();
        if lower == "import" {
            if !self.imports_allowed {
                return Err(err(input));
            }
            let url = match input.next()?.clone() {
                Token::UnquotedUrl(u) | Token::QuotedString(u) => u.to_string(),
                Token::Function(ref f) if f.eq_ignore_ascii_case("url") => {
                    input.parse_nested_block(|i| Ok::<_, PErr>(i.expect_string()?.to_string()))?
                }
                _ => return Err(err(input)),
            };
            let media = parse_media_query_list_from(input);
            return Ok(AtPrelude::Import(url.into(), media));
        }
        if lower == "charset" || lower == "namespace" {
            return Err(err(input));
        }
        self.imports_allowed = false;
        match lower.as_str() {
            "media" => Ok(AtPrelude::Media(parse_media_query_list_from(input))),
            "supports" => Ok(AtPrelude::Supports(eval_supports(input).unwrap_or(false))),
            "font-face" => Ok(AtPrelude::FontFace),
            "keyframes" | "-webkit-keyframes" => {
                let name = match input.next()?.clone() {
                    Token::Ident(n) | Token::QuotedString(n) => n.to_string(),
                    _ => return Err(err(input)),
                };
                input.expect_exhausted()?;
                Ok(AtPrelude::Keyframes(Arc::from(name.as_str())))
            }
            "layer" => {
                let mut names = 0;
                let _ = input.parse_comma_separated(|i| {
                    let id = i.expect_ident()?.clone();
                    let _ = id;
                    names += 1;
                    Ok::<_, PErr>(())
                });
                while input.next().is_ok() {}
                Ok(if names > 1 { AtPrelude::LayerStatement } else { AtPrelude::Layer })
            }
            _ => Err(err(input)),
        }
    }

    fn rule_without_block(&mut self, prelude: AtPrelude, _start: &ParserState) -> Result<Vec<CssRule>, ()> {
        match prelude {
            AtPrelude::Import(url, media) => Ok(vec![CssRule::Import(url, media)]),
            AtPrelude::Layer | AtPrelude::LayerStatement => Ok(Vec::new()),
            _ => Err(()),
        }
    }

    fn parse_block(&mut self, prelude: AtPrelude, _start: &ParserState, input: &mut Parser<'i>) -> Result<Vec<CssRule>, PErr> {
        if self.depth + 1 >= MAX_DEPTH {
            return Err(err(input));
        }
        match prelude {
            AtPrelude::Media(q) => Ok(vec![CssRule::Media(q, parse_rule_list(input, self.depth + 1, false))]),
            AtPrelude::FontFace => Ok(parse_font_face(input)?.map(CssRule::FontFace).into_iter().collect()),
            AtPrelude::Keyframes(name) => {
                let mut frames: Vec<(f32, Arc<DeclarationBlock>)> = Vec::new();
                let mut parser = KeyframeParser;
                for r in StyleSheetParser::new(input, &mut parser) {
                    if let Ok((offsets, block)) = r {
                        let block = Arc::new(block);
                        frames.extend(offsets.into_iter().map(|o| (o, block.clone())));
                    }
                }
                // Stable: of two frames at one offset the later one is applied last.
                frames.sort_by(|a, b| a.0.total_cmp(&b.0));
                Ok(vec![CssRule::Keyframes(Arc::new(Keyframes { name, frames }))])
            }
            AtPrelude::Supports(true) | AtPrelude::Layer => Ok(parse_rule_list(input, self.depth + 1, false)),
            _ => Err(err(input)),
        }
    }
}

/// The frames of an `@keyframes` block: `from`, `to` and percentages, comma separated, each with declarations.
struct KeyframeParser;

impl<'i> QualifiedRuleParser<'i> for KeyframeParser {
    type Prelude = Vec<f32>;
    type QualifiedRule = (Vec<f32>, DeclarationBlock);
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Vec<f32>, PErr> {
        input.parse_comma_separated(|i| match i.next()?.clone() {
            Token::Ident(id) if id.eq_ignore_ascii_case("from") => Ok(0.0),
            Token::Ident(id) if id.eq_ignore_ascii_case("to") => Ok(1.0),
            Token::Percentage { unit_value, .. } if (0.0..=1.0).contains(&unit_value) => Ok(unit_value),
            _ => Err(err(i)),
        })
    }

    fn parse_block(&mut self, offsets: Vec<f32>, _start: &ParserState, input: &mut Parser<'i>) -> Result<(Vec<f32>, DeclarationBlock), PErr> {
        Ok((offsets, parse_declarations_from(input)))
    }
}

impl<'i> AtRuleParser<'i> for KeyframeParser {
    type Prelude = ();
    type AtRule = (Vec<f32>, DeclarationBlock);
    type Error = ();
}

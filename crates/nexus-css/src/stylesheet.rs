//! Stylesheet parsing: style rules, `@media`, `@supports`, `@layer`, `@import`.

use std::sync::Arc;

use cssparser::{AtRuleParser, CowRcStr, Parser, ParserState, QualifiedRuleParser, StyleSheetParser, Token};

use crate::declarations::{parse_declarations_from, DeclarationBlock};
use crate::properties::PropertyDeclaration;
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
}

#[derive(Clone, Debug)]
pub struct StyleRule {
    pub selectors: SelectorList,
    pub block: Arc<DeclarationBlock>,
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
                    CssRule::Import(..) => 0,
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
                            matches!(d.decl, PropertyDeclaration::BackgroundImage(_) | PropertyDeclaration::MaskImage(_))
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
                        }
                    }
                    CssRule::Media(_, inner) => walk(inner, resolve),
                    CssRule::Import(..) => {}
                }
            }
        }
        walk(&mut self.rules, resolve);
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
}

impl<'i> QualifiedRuleParser<'i> for RuleParser {
    type Prelude = SelectorList;
    type QualifiedRule = Vec<CssRule>;
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<SelectorList, PErr> {
        self.imports_allowed = false;
        parse_selector_list_from(input).map_err(|_| err(input))
    }

    fn parse_block(&mut self, selectors: SelectorList, _start: &ParserState, input: &mut Parser<'i>) -> Result<Vec<CssRule>, PErr> {
        let block = parse_declarations_from(input);
        Ok(vec![CssRule::Style(StyleRule { selectors, block: Arc::new(block) })])
    }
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
            AtPrelude::Supports(true) | AtPrelude::Layer => Ok(parse_rule_list(input, self.depth + 1, false)),
            _ => Err(err(input)),
        }
    }
}

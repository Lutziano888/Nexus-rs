//! Declaration blocks: `{ prop: value; … }` and `style=""` attributes.

use std::sync::Arc;

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, ParseErrorKind, Parser, ParserState, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser,
};

use crate::properties::{parse_property, LonghandId, PropertyDeclaration, ShorthandId, UnparsedValue};
use crate::values::PErr;

#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub decl: PropertyDeclaration,
    pub important: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeclarationBlock {
    pub decls: Vec<Declaration>,
}

/// Parses the contents of a declaration block (without braces), e.g. a `style` attribute.
pub fn parse_declaration_block(css: &str) -> DeclarationBlock {
    let mut input = Parser::new(css);
    parse_declarations_from(&mut input)
}

pub(crate) fn parse_declarations_from(input: &mut Parser<'_>) -> DeclarationBlock {
    let mut collector = Collector { decls: Vec::new() };
    let iter = RuleBodyParser::new(input, &mut collector);
    for result in iter {
        // Invalid declarations are dropped, as CSS requires.
        let _ = result;
    }
    DeclarationBlock { decls: collector.decls }
}

struct Collector {
    decls: Vec<Declaration>,
}

fn custom_err() -> PErr {
    ParseError { kind: ParseErrorKind::Custom(()) }
}

/// Splits a trailing `!important` (case-insensitive, whitespace allowed) off a raw value.
fn split_important(raw: &str) -> (&str, bool) {
    let trimmed = raw.trim_end();
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("important") {
        let before = trimmed[..trimmed.len() - "important".len()].trim_end();
        if let Some(v) = before.strip_suffix('!') {
            return (v, true);
        }
    }
    (raw, false)
}

fn contains_var(value: &str) -> bool {
    value.to_ascii_lowercase().contains("var(")
}

impl<'i> DeclarationParser<'i> for Collector {
    type Declaration = ();
    type Error = ();

    fn parse_value(&mut self, name: CowRcStr<'i>, input: &mut Parser<'i>, _start: &ParserState) -> Result<(), PErr> {
        let state = input.state();
        let start = input.position();
        while input.next_including_whitespace_and_comments().is_ok() {}
        let raw = input.slice_from(start);
        let (value, important) = split_important(raw);

        if name.starts_with("--") {
            self.decls.push(Declaration {
                decl: PropertyDeclaration::Custom(Arc::from(&*name), Arc::from(value.trim())),
                important,
            });
            return Ok(());
        }

        if contains_var(value) {
            let unparsed = |shorthand| Arc::new(UnparsedValue { css: Arc::from(value.trim()), shorthand });
            if let Some(id) = LonghandId::from_name(&name) {
                self.decls.push(Declaration { decl: PropertyDeclaration::Unparsed(id, unparsed(None)), important });
            } else if let Some(s) = ShorthandId::from_name(&name) {
                let u = unparsed(Some(s));
                self.decls.extend(
                    s.longhands().iter().map(|&id| Declaration { decl: PropertyDeclaration::Unparsed(id, u.clone()), important }),
                );
            } else {
                return Err(custom_err());
            }
            return Ok(());
        }

        input.reset(&state);
        let mut out = Vec::new();
        parse_property(&name, input, &mut out).map_err(|_| custom_err())?;
        let _ = input.try_parse(cssparser::parse_important);
        input.expect_exhausted()?;
        self.decls.extend(out.into_iter().map(|decl| Declaration { decl, important }));
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for Collector {
    type Prelude = ();
    type AtRule = ();
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for Collector {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();
}

impl<'i> RuleBodyItemParser<'i, (), ()> for Collector {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

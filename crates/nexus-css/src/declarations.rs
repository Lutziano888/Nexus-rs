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
    // `env()` is filled in like a `var()`.
    let value = value.to_ascii_lowercase();
    value.contains("var(") || value.contains("env(")
}


/// How a logical (flow-relative) property maps onto physical ones, for horizontal left-to-right text.
enum Logical {
    /// Same value, one physical property.
    Rename(&'static str),
    /// One or two values: the first for the start side, the second (or the first again) for the end side.
    Pair(&'static str, &'static str),
    /// One value for both sides.
    Both(&'static str, &'static str),
}

fn logical(name: &str) -> Option<Logical> {
    use Logical::{Both, Pair, Rename};
    Some(match name {
        "margin-inline-start" => Rename("margin-left"),
        "margin-inline-end" => Rename("margin-right"),
        "margin-block-start" => Rename("margin-top"),
        "margin-block-end" => Rename("margin-bottom"),
        "padding-inline-start" => Rename("padding-left"),
        "padding-inline-end" => Rename("padding-right"),
        "padding-block-start" => Rename("padding-top"),
        "padding-block-end" => Rename("padding-bottom"),
        "inset-inline-start" => Rename("left"),
        "inset-inline-end" => Rename("right"),
        "inset-block-start" => Rename("top"),
        "inset-block-end" => Rename("bottom"),
        "margin-inline" => Pair("margin-left", "margin-right"),
        "margin-block" => Pair("margin-top", "margin-bottom"),
        "padding-inline" => Pair("padding-left", "padding-right"),
        "padding-block" => Pair("padding-top", "padding-bottom"),
        "inset-inline" => Pair("left", "right"),
        "inset-block" => Pair("top", "bottom"),
        "inline-size" => Rename("width"),
        "block-size" => Rename("height"),
        "min-inline-size" => Rename("min-width"),
        "max-inline-size" => Rename("max-width"),
        "min-block-size" => Rename("min-height"),
        "max-block-size" => Rename("max-height"),
        "border-inline-start" => Rename("border-left"),
        "border-inline-end" => Rename("border-right"),
        "border-block-start" => Rename("border-top"),
        "border-block-end" => Rename("border-bottom"),
        "border-inline" => Both("border-left", "border-right"),
        "border-block" => Both("border-top", "border-bottom"),
        "border-inline-start-width" => Rename("border-left-width"),
        "border-inline-start-style" => Rename("border-left-style"),
        "border-inline-start-color" => Rename("border-left-color"),
        "border-inline-end-width" => Rename("border-right-width"),
        "border-inline-end-style" => Rename("border-right-style"),
        "border-inline-end-color" => Rename("border-right-color"),
        "border-block-start-width" => Rename("border-top-width"),
        "border-block-start-style" => Rename("border-top-style"),
        "border-block-start-color" => Rename("border-top-color"),
        "border-block-end-width" => Rename("border-bottom-width"),
        "border-block-end-style" => Rename("border-bottom-style"),
        "border-block-end-color" => Rename("border-bottom-color"),
        "border-inline-width" => Pair("border-left-width", "border-right-width"),
        "border-inline-style" => Pair("border-left-style", "border-right-style"),
        "border-inline-color" => Pair("border-left-color", "border-right-color"),
        "border-block-width" => Pair("border-top-width", "border-bottom-width"),
        "border-block-style" => Pair("border-top-style", "border-bottom-style"),
        "border-block-color" => Pair("border-top-color", "border-bottom-color"),
        "border-start-start-radius" => Rename("border-top-left-radius"),
        "border-start-end-radius" => Rename("border-top-right-radius"),
        "border-end-start-radius" => Rename("border-bottom-left-radius"),
        "border-end-end-radius" => Rename("border-bottom-right-radius"),
        _ => return None,
    })
}

/// Splits a value at top-level whitespace (not inside parentheses or strings).
fn split_top_level(value: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start, mut quote) = (Vec::new(), 0i32, None, None::<char>);
    for (i, c) in value.char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                continue;
            }
            None => {}
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                start.get_or_insert(i);
            }
            '(' => {
                depth += 1;
                start.get_or_insert(i);
            }
            ')' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => {
                if let Some(st) = start.take() {
                    out.push(&value[st..i]);
                }
            }
            _ => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(st) = start {
        out.push(&value[st..]);
    }
    out
}

impl Collector {
    /// A declaration of physical property `name` with a value given as text (`var()` kept unresolved).
    fn push_text(&mut self, name: &str, value: &str, important: bool) -> Result<(), PErr> {
        if contains_var(value) {
            let unparsed = |shorthand| Arc::new(UnparsedValue { css: Arc::from(value.trim()), shorthand });
            if let Some(id) = LonghandId::from_name(name) {
                self.decls.push(Declaration { decl: PropertyDeclaration::Unparsed(id, unparsed(None)), important });
            } else if let Some(s) = ShorthandId::from_name(name) {
                let u = unparsed(Some(s));
                self.decls.extend(s.longhands().iter().map(|&id| Declaration { decl: PropertyDeclaration::Unparsed(id, u.clone()), important }));
            } else {
                return Err(custom_err());
            }
            return Ok(());
        }
        let mut p = Parser::new(value);
        let mut out = Vec::new();
        parse_property(name, &mut p, &mut out).map_err(|_| custom_err())?;
        p.expect_exhausted()?;
        self.decls.extend(out.into_iter().map(|decl| Declaration { decl, important }));
        Ok(())
    }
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

        // Flow-relative properties (`margin-inline-start`, `inset-inline`, `inline-size`, ...), for horizontal left-to-right text.
        if let Some(l) = logical(&name.to_ascii_lowercase()) {
            let value = value.trim();
            return match l {
                Logical::Rename(to) => self.push_text(to, value, important),
                Logical::Both(a, b) => self.push_text(a, value, important).and_then(|_| self.push_text(b, value, important)),
                Logical::Pair(a, b) => {
                    let toks = split_top_level(value);
                    match toks.as_slice() {
                        [x] => self.push_text(a, x, important).and_then(|_| self.push_text(b, x, important)),
                        [x, y] => self.push_text(a, x, important).and_then(|_| self.push_text(b, y, important)),
                        _ => Err(custom_err()),
                    }
                }
            };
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

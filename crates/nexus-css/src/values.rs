//! CSS value types: lengths, percentages, `calc()`, colors, and their computed forms.

use std::hash::{Hash, Hasher};

use cssparser::{ParseError, ParseErrorKind, Parser, Token};

/// Parse error type used throughout nexus-css (no custom error payload).
pub type PErr = ParseError<()>;

pub(crate) fn err(_input: &Parser<'_>) -> PErr {
    ParseError { kind: ParseErrorKind::Custom(()) }
}

/// `f32` with bitwise `Eq`/`Hash`, so computed styles can be hashed and deduplicated.
#[derive(Clone, Copy, Default, PartialOrd)]
pub struct F32(pub f32);

impl PartialEq for F32 {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}
impl Eq for F32 {}
impl Hash for F32 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}
impl std::fmt::Debug for F32 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Everything needed to turn relative lengths into pixels.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub font_size: f32,
    pub root_font_size: f32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    /// The advance of "0" and the x-height of the element's font, for a font size of 1.
    pub ch: f32,
    pub ex: f32,
}

thread_local! {
    /// Whether a length in `ch` or `ex` was turned into pixels on this thread (see [`take_font_units_used`]).
    static FONT_UNITS_USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `ch` or `ex` was used on this thread since the last call: only then does a style need its font measured.
pub(crate) fn take_font_units_used() -> bool {
    FONT_UNITS_USED.replace(false)
}

/// A specified length. Absolute units are converted to `Px` while parsing.
#[derive(Clone, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Em(f32),
    Rem(f32),
    Ex(f32),
    Ch(f32),
    Vw(f32),
    Vh(f32),
    Vmin(f32),
    Vmax(f32),
    /// `calc()`, `min()`, `max()`, `clamp()` without percentages.
    Calc(Box<Calc>),
}

impl Length {
    pub fn to_px(&self, ctx: &Context) -> f32 {
        match *self {
            Length::Px(v) => v,
            Length::Em(v) => v * ctx.font_size,
            Length::Rem(v) => v * ctx.root_font_size,
            Length::Ex(v) => {
                FONT_UNITS_USED.set(true);
                v * ctx.font_size * ctx.ex
            }
            Length::Ch(v) => {
                FONT_UNITS_USED.set(true);
                v * ctx.font_size * ctx.ch
            }
            Length::Vw(v) => v * ctx.viewport_w / 100.0,
            Length::Vh(v) => v * ctx.viewport_h / 100.0,
            Length::Vmin(v) => v * ctx.viewport_w.min(ctx.viewport_h) / 100.0,
            Length::Vmax(v) => v * ctx.viewport_w.max(ctx.viewport_h) / 100.0,
            Length::Calc(ref c) => c.compute(ctx).map_or(0.0, |(px, _)| px),
        }
    }

    fn value(&self) -> f32 {
        match *self {
            Length::Px(v) | Length::Em(v) | Length::Rem(v) | Length::Ex(v) | Length::Ch(v) | Length::Vw(v)
            | Length::Vh(v) | Length::Vmin(v) | Length::Vmax(v) => v,
            // Moved into the range allowed when it is computed.
            Length::Calc(_) => 0.0,
        }
    }

    fn from_unit(value: f32, unit: &str) -> Option<Length> {
        let u = unit.to_ascii_lowercase();
        Some(match u.as_str() {
            "px" => Length::Px(value),
            "em" => Length::Em(value),
            "rem" => Length::Rem(value),
            "ex" => Length::Ex(value),
            "ch" => Length::Ch(value),
            // Without the size of the container the units of container queries fall back to the window (CSS Containment 3 §6).
            "vw" | "svw" | "lvw" | "dvw" | "vi" | "cqw" | "cqi" => Length::Vw(value),
            "vh" | "svh" | "lvh" | "dvh" | "vb" | "cqh" | "cqb" => Length::Vh(value),
            "vmin" | "svmin" | "lvmin" | "dvmin" | "cqmin" => Length::Vmin(value),
            "vmax" | "svmax" | "lvmax" | "dvmax" | "cqmax" => Length::Vmax(value),
            "pt" => Length::Px(value * 96.0 / 72.0),
            "pc" => Length::Px(value * 16.0),
            "in" => Length::Px(value * 96.0),
            "cm" => Length::Px(value * 96.0 / 2.54),
            "mm" => Length::Px(value * 96.0 / 25.4),
            "q" => Length::Px(value * 96.0 / 101.6),
            _ => return None,
        })
    }
}

/// Linear combination of units inside `calc()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalcSum {
    pub px: f32,
    pub em: f32,
    pub ch: f32,
    pub ex: f32,
    pub rem: f32,
    pub vw: f32,
    pub vh: f32,
    pub vmin: f32,
    pub vmax: f32,
    pub percent: f32,
}

impl CalcSum {
    fn from_length(l: Length) -> Self {
        let mut s = CalcSum::default();
        match l {
            Length::Px(v) => s.px = v,
            Length::Em(v) => s.em = v,
            Length::Rem(v) => s.rem = v,
            Length::Ex(v) => s.ex = v,
            Length::Ch(v) => s.ch = v,
            Length::Vw(v) => s.vw = v,
            Length::Vh(v) => s.vh = v,
            Length::Vmin(v) => s.vmin = v,
            Length::Vmax(v) => s.vmax = v,
            // Only made from a number with a unit.
            Length::Calc(_) => {}
        }
        s
    }

    fn add(&mut self, o: &CalcSum, sign: f32) {
        self.px += sign * o.px;
        self.em += sign * o.em;
        self.ch += sign * o.ch;
        self.ex += sign * o.ex;
        self.rem += sign * o.rem;
        self.vw += sign * o.vw;
        self.vh += sign * o.vh;
        self.vmin += sign * o.vmin;
        self.vmax += sign * o.vmax;
        self.percent += sign * o.percent;
    }

    fn scale(&mut self, k: f32) {
        let zero = CalcSum::default();
        let copy = self.clone();
        *self = zero;
        self.add(&copy, k);
    }

    fn compute(&self, ctx: &Context) -> (f32, f32) {
        if self.ch != 0.0 || self.ex != 0.0 {
            FONT_UNITS_USED.set(true);
        }
        let px = self.px
            + (self.em + self.ch * ctx.ch + self.ex * ctx.ex) * ctx.font_size
            + self.rem * ctx.root_font_size
            + self.vw * ctx.viewport_w / 100.0
            + self.vh * ctx.viewport_h / 100.0
            + self.vmin * ctx.viewport_w.min(ctx.viewport_h) / 100.0
            + self.vmax * ctx.viewport_w.max(ctx.viewport_h) / 100.0;
        (px, self.percent)
    }
}

/// A `calc()`-family expression over lengths and percentages.
#[derive(Clone, Debug, PartialEq)]
pub enum Calc {
    Sum(Box<CalcSum>),
    Min(Vec<Calc>),
    Max(Vec<Calc>),
    Clamp(Box<[Calc; 3]>),
    /// Sum of terms that are not all linear (contain min/max/clamp).
    Add(Vec<Calc>),
    /// Non-linear term times a number.
    Mul(Box<Calc>, f32),
}

impl Calc {
    fn has_percent(&self) -> bool {
        match self {
            Calc::Sum(s) => s.percent != 0.0,
            Calc::Min(l) | Calc::Max(l) | Calc::Add(l) => l.iter().any(Calc::has_percent),
            Calc::Clamp(l) => l.iter().any(Calc::has_percent),
            Calc::Mul(c, _) => c.has_percent(),
        }
    }

    /// Evaluates to (px, percent). `None` if min/max/clamp would need a percentage basis.
    fn compute(&self, ctx: &Context) -> Option<(f32, f32)> {
        let px_only = |c: &Calc| c.compute(ctx).and_then(|(px, pct)| (pct == 0.0).then_some(px));
        match self {
            Calc::Sum(s) => Some(s.compute(ctx)),
            Calc::Min(v) => v.iter().map(px_only).try_fold(f32::INFINITY, |m, x| x.map(|x| m.min(x))).map(|m| (m, 0.0)),
            Calc::Max(v) => v.iter().map(px_only).try_fold(f32::NEG_INFINITY, |m, x| x.map(|x| m.max(x))).map(|m| (m, 0.0)),
            Calc::Clamp(c) => {
                let (lo, val, hi) = (px_only(&c[0])?, px_only(&c[1])?, px_only(&c[2])?);
                Some((val.min(hi).max(lo), 0.0))
            }
            Calc::Add(v) => v.iter().try_fold((0.0, 0.0), |(a, b), c| c.compute(ctx).map(|(x, y)| (a + x, b + y))),
            Calc::Mul(c, k) => c.compute(ctx).map(|(x, y)| (x * k, y * k)),
        }
    }

    fn add(self, other: Calc, sign: f32) -> Calc {
        match (self, other) {
            (Calc::Sum(mut a), Calc::Sum(b)) => {
                a.add(&b, sign);
                Calc::Sum(a)
            }
            (a, b) => {
                let b = if sign < 0.0 { b.mul(-1.0) } else { b };
                match a {
                    Calc::Add(mut v) => {
                        v.push(b);
                        Calc::Add(v)
                    }
                    a => Calc::Add(vec![a, b]),
                }
            }
        }
    }

    fn mul(self, k: f32) -> Calc {
        match self {
            Calc::Sum(mut s) => {
                s.scale(k);
                Calc::Sum(s)
            }
            other => Calc::Mul(Box::new(other), k),
        }
    }
}

/// A specified `<length-percentage>`.
#[derive(Clone, Debug, PartialEq)]
pub enum LengthPercentage {
    Length(Length),
    Percent(f32),
    Calc(Box<Calc>),
}

impl LengthPercentage {
    pub const ZERO: LengthPercentage = LengthPercentage::Length(Length::Px(0.0));

    /// Computed value; `None` if a min/max/clamp needs a percentage basis.
    pub fn compute(&self, ctx: &Context) -> Option<LP> {
        let (px, pct) = match self {
            LengthPercentage::Length(l) => (l.to_px(ctx), 0.0),
            LengthPercentage::Percent(p) => (0.0, *p),
            LengthPercentage::Calc(c) => c.compute(ctx)?,
        };
        Some(LP { px: F32(px), pct: F32(pct) })
    }
}

/// Computed `<length-percentage>`: `px + pct% of the basis` (resolved during layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LP {
    pub px: F32,
    pub pct: F32,
}

impl LP {
    pub const ZERO: LP = LP { px: F32(0.0), pct: F32(0.0) };

    pub fn px(v: f32) -> LP {
        LP { px: F32(v), pct: F32(0.0) }
    }

    pub fn resolve(&self, basis: f32) -> f32 {
        self.px.0 + self.pct.0 * basis / 100.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllowNegative {
    Yes,
    No,
}

/// `<length>`; a unitless `0` is allowed.
pub fn parse_length<'i>(input: &mut Parser<'i>) -> Result<Length, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Dimension { value, ref unit, .. } => Length::from_unit(value, unit).ok_or_else(|| err(input)),
        Token::Number { value, .. } if value == 0.0 => Ok(Length::Px(0.0)),
        Token::Function(ref name) if is_math_fn(name) => {
            let name = name.to_ascii_lowercase();
            let calc = input.parse_nested_block(|i| parse_math_fn(&name, i))?;
            if calc.has_percent() { Err(err(input)) } else { Ok(Length::Calc(Box::new(calc))) }
        }
        _ => Err(err(input)),
    }
}

/// `<length-percentage>` including `calc()`, `min()`, `max()` and `clamp()`.
pub fn parse_length_percentage<'i>(
    input: &mut Parser<'i>,
    neg: AllowNegative,
) -> Result<LengthPercentage, PErr> {
    let tok = input.next()?.clone();
    let v = match tok {
        Token::Dimension { value, ref unit, .. } => {
            LengthPercentage::Length(Length::from_unit(value, unit).ok_or_else(|| err(input))?)
        }
        Token::Percentage { unit_value, .. } => LengthPercentage::Percent(unit_value * 100.0),
        Token::Number { value, .. } if value == 0.0 => LengthPercentage::ZERO,
        Token::Function(ref name) if is_math_fn(name) => {
            let name = name.to_ascii_lowercase();
            let calc = input.parse_nested_block(|i| parse_math_fn(&name, i))?;
            return Ok(match calc {
                Calc::Sum(s) if *s == CalcSum::default() => LengthPercentage::ZERO,
                c => LengthPercentage::Calc(Box::new(c)),
            });
        }
        _ => return Err(err(input)),
    };
    let negative = match &v {
        LengthPercentage::Length(l) => l.value() < 0.0,
        LengthPercentage::Percent(p) => *p < 0.0,
        LengthPercentage::Calc(_) => false,
    };
    if negative && neg == AllowNegative::No {
        return Err(err(input));
    }
    Ok(v)
}

fn is_math_fn(name: &str) -> bool {
    ["calc", "-webkit-calc", "min", "max", "clamp"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Inside the parentheses of calc/min/max/clamp.
fn parse_math_fn<'i>(name: &str, input: &mut Parser<'i>) -> Result<Calc, PErr> {
    match name {
        "min" | "max" => {
            let args = input.parse_comma_separated(|i| parse_sum(i).and_then(|e| e.into_len(i)))?;
            Ok(if name == "min" { Calc::Min(args) } else { Calc::Max(args) })
        }
        "clamp" => {
            let mut args = input.parse_comma_separated(|i| parse_sum(i).and_then(|e| e.into_len(i)))?;
            if args.len() != 3 {
                return Err(err(input));
            }
            let hi = args.pop().unwrap_or(Calc::Sum(Box::default()));
            let val = args.pop().unwrap_or(Calc::Sum(Box::default()));
            let lo = args.pop().unwrap_or(Calc::Sum(Box::default()));
            Ok(Calc::Clamp(Box::new([lo, val, hi])))
        }
        _ => parse_sum(input)?.into_len(input),
    }
}

/// Intermediate calc value: a plain number or a length-ish expression.
enum Expr {
    Num(f32),
    Len(Calc),
}

impl Expr {
    fn into_len<'i>(self, input: &Parser<'i>) -> Result<Calc, PErr> {
        match self {
            Expr::Len(c) => Ok(c),
            Expr::Num(n) if n == 0.0 => Ok(Calc::Sum(Box::default())),
            Expr::Num(_) => Err(err(input)),
        }
    }
}

fn parse_sum<'i>(input: &mut Parser<'i>) -> Result<Expr, PErr> {
    let mut acc = parse_product(input)?;
    loop {
        let sign = match input.try_parse(|i| match i.next()? {
            Token::Delim('+') => Ok(1.0),
            Token::Delim('-') => Ok(-1.0),
            _ => Err(err(i)),
        }) {
            Ok(s) => s,
            Err(_) => break,
        };
        let rhs = parse_product(input)?;
        acc = match (acc, rhs) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a + sign * b),
            (Expr::Len(a), Expr::Len(b)) => Expr::Len(a.add(b, sign)),
            _ => return Err(err(input)),
        };
    }
    Ok(acc)
}

fn parse_product<'i>(input: &mut Parser<'i>) -> Result<Expr, PErr> {
    let mut acc = parse_calc_value(input)?;
    loop {
        let op = match input.try_parse(|i| match i.next()? {
            Token::Delim('*') => Ok('*'),
            Token::Delim('/') => Ok('/'),
            _ => Err(err(i)),
        }) {
            Ok(o) => o,
            Err(_) => break,
        };
        let rhs = parse_calc_value(input)?;
        acc = match (acc, rhs, op) {
            (Expr::Num(a), Expr::Num(b), '*') => Expr::Num(a * b),
            (Expr::Num(a), Expr::Num(b), _) if b != 0.0 => Expr::Num(a / b),
            (Expr::Len(a), Expr::Num(b), '*') | (Expr::Num(b), Expr::Len(a), '*') => Expr::Len(a.mul(b)),
            (Expr::Len(a), Expr::Num(b), '/') if b != 0.0 => Expr::Len(a.mul(1.0 / b)),
            _ => return Err(err(input)),
        };
    }
    Ok(acc)
}

fn parse_calc_value<'i>(input: &mut Parser<'i>) -> Result<Expr, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => Ok(Expr::Num(value)),
        Token::Dimension { value, ref unit, .. } => {
            let l = Length::from_unit(value, unit).ok_or_else(|| err(input))?;
            Ok(Expr::Len(Calc::Sum(Box::new(CalcSum::from_length(l)))))
        }
        Token::Percentage { unit_value, .. } => {
            Ok(Expr::Len(Calc::Sum(Box::new(CalcSum { percent: unit_value * 100.0, ..Default::default() }))))
        }
        Token::ParenthesisBlock => input.parse_nested_block(parse_sum),
        Token::Function(ref name) if is_math_fn(name) => {
            let name = name.to_ascii_lowercase();
            let name = if name == "-webkit-calc" { "calc".to_string() } else { name };
            input.parse_nested_block(|i| parse_math_fn(&name, i)).map(Expr::Len)
        }
        _ => Err(err(input)),
    }
}

/// A `<number>` that may be a `calc()`/`min()`/`max()`/`clamp()` of numbers (`font-weight: clamp(400, 700, 700)`).
/// Returns `None` (input untouched) when the next token is not a plain number or a math function.
pub fn parse_number_or_math<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => Ok(value),
        Token::Function(ref name) if is_math_fn(name) => {
            let name = name.to_ascii_lowercase();
            let name = if name == "-webkit-calc" { "calc".to_string() } else { name };
            input.parse_nested_block(|i| num_math(&name, i))
        }
        _ => Err(err(input)),
    }
}

fn num_math<'i>(name: &str, input: &mut Parser<'i>) -> Result<f32, PErr> {
    match name {
        "min" | "max" => {
            let args = input.parse_comma_separated(num_sum)?;
            let f = if name == "min" { f32::min } else { f32::max };
            args.into_iter().reduce(f).ok_or_else(|| err(input))
        }
        "clamp" => {
            let args = input.parse_comma_separated(num_sum)?;
            if args.len() != 3 {
                return Err(err(input));
            }
            Ok(args[1].min(args[2]).max(args[0]))
        }
        _ => num_sum(input),
    }
}

fn num_sum<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let mut acc = num_product(input)?;
    while let Ok(sign) = input.try_parse(|i| match i.next()? {
        Token::Delim('+') => Ok(1.0f32),
        Token::Delim('-') => Ok(-1.0f32),
        _ => Err(err(i)),
    }) {
        acc += sign * num_product(input)?;
    }
    Ok(acc)
}

fn num_product<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let mut acc = num_value(input)?;
    while let Ok(op) = input.try_parse(|i| match i.next()? {
        Token::Delim('*') => Ok('*'),
        Token::Delim('/') => Ok('/'),
        _ => Err(err(i)),
    }) {
        let rhs = num_value(input)?;
        if op == '*' {
            acc *= rhs;
        } else if rhs != 0.0 {
            acc /= rhs;
        } else {
            return Err(err(input));
        }
    }
    Ok(acc)
}

fn num_value<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => Ok(value),
        Token::ParenthesisBlock => input.parse_nested_block(num_sum),
        Token::Function(ref name) if is_math_fn(name) => {
            let name = name.to_ascii_lowercase();
            let name = if name == "-webkit-calc" { "calc".to_string() } else { name };
            input.parse_nested_block(|i| num_math(&name, i))
        }
        _ => Err(err(input)),
    }
}

/// An sRGB color with 8-bit channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 255 };
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Rgba(Rgba),
    CurrentColor,
    /// `part`/255 of the current color mixed with the rest of `other` (`color-mix(in oklab, currentcolor 50%, transparent)`).
    CurrentMix { other: Rgba, part: u8 },
    /// Another color in the dark scheme (`light-dark()`, system colors). No computed style holds one.
    Scheme { light: Rgba, dark: Rgba },
}

/// What a color can depend on: the current color, and whether the used color scheme is the dark one.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub color: Rgba,
    pub dark: bool,
}

impl From<Rgba> for Ink {
    fn from(color: Rgba) -> Ink {
        Ink { color, dark: false }
    }
}

impl Color {
    pub fn resolve(self, ink: impl Into<Ink>) -> Rgba {
        let ink = ink.into();
        match self.in_scheme(ink.dark) {
            Color::Rgba(c) => c,
            Color::CurrentColor => ink.color,
            Color::CurrentMix { other, part } => crate::color::mix_current(ink.color, other, part),
            Color::Scheme { light, .. } => light,
        }
    }

    /// The color in the dark or the light scheme.
    pub fn in_scheme(self, dark: bool) -> Color {
        match self {
            Color::Scheme { light, dark: other } => Color::Rgba(if dark { other } else { light }),
            c => c,
        }
    }
}

fn alpha_u8(a: f32) -> u8 {
    (a.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// `<color>`: hex, named, transparent, currentcolor, rgb[a](), hsl[a]().
pub fn parse_color<'i>(input: &mut Parser<'i>) -> Result<Color, PErr> {
    use crate::color::{in_pass, inside_a_color, Pass};
    if inside_a_color() {
        return parse_one_color(input);
    }
    let start = input.state();
    let (light, by_scheme) = in_pass(Pass::Light, || parse_one_color(input));
    let light = light?;
    if !by_scheme {
        return Ok(light);
    }
    // Something in it depends on the scheme: read it again for the dark one.
    input.reset(&start);
    match (light, in_pass(Pass::Dark, || parse_one_color(input)).0?) {
        (Color::Rgba(light), Color::Rgba(dark)) if light != dark => Ok(Color::Scheme { light, dark }),
        _ => Ok(light),
    }
}

fn parse_one_color<'i>(input: &mut Parser<'i>) -> Result<Color, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Hash(ref h) | Token::IDHash(ref h) => {
            let (r, g, b, a) = cssparser::color::parse_hash_color(h.as_bytes()).map_err(|_| err(input))?;
            Ok(Color::Rgba(Rgba { r, g, b, a: alpha_u8(a) }))
        }
        Token::Ident(ref name) => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "transparent" => Ok(Color::Rgba(Rgba::TRANSPARENT)),
                "currentcolor" => Ok(Color::CurrentColor),
                _ => match cssparser::color::parse_named_color(&lower) {
                    Ok((r, g, b)) => Ok(Color::Rgba(Rgba { r, g, b, a: 255 })),
                    Err(_) => crate::color::system_color(&lower).map(Color::Rgba).ok_or_else(|| err(input)),
                },
            }
        }
        Token::Function(ref name) => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "rgb" | "rgba" | "hsl" | "hsla" => input.parse_nested_block(|i| {
                    let plain = if lower.starts_with("rgb") { parse_rgb_args } else { parse_hsl_args };
                    // `rgb(from …)` and calculated channels.
                    let made = |i: &mut Parser<'i>| crate::color::parse_function(&lower, i);
                    let args = |i: &mut Parser<'i>| plain(i).and_then(|c| i.expect_exhausted().map(|()| c).map_err(Into::into));
                    i.try_parse(args).map(Color::Rgba).or_else(|_| made(i))
                }),
                _ => input.parse_nested_block(|i| crate::color::parse_function(&lower, i)),
            }
        }
        _ => Err(err(input)),
    }
}

/// Number (0–255) or percentage channel.
fn parse_channel<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    match *input.next()? {
        Token::Number { value, .. } => Ok(value.clamp(0.0, 255.0)),
        Token::Percentage { unit_value, .. } => Ok((unit_value * 255.0).clamp(0.0, 255.0)),
        _ => Err(err(input)),
    }
}

/// Number (0–1) or percentage alpha.
fn parse_alpha<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    match *input.next()? {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value),
        _ => Err(err(input)),
    }
}

/// Reads the separator after the first component; true for the legacy comma syntax.
fn is_comma_syntax(input: &mut Parser<'_>) -> bool {
    input.try_parse(|i| i.expect_comma()).is_ok()
}

/// Optional `, alpha` (comma syntax) or `/ alpha` (space syntax).
fn parse_optional_alpha<'i>(input: &mut Parser<'i>, commas: bool) -> Result<f32, PErr> {
    if input.is_exhausted() {
        return Ok(1.0);
    }
    if commas {
        input.expect_comma()?;
    } else {
        input.expect_delim('/')?;
    }
    parse_alpha(input)
}

fn parse_rgb_args<'i>(input: &mut Parser<'i>) -> Result<Rgba, PErr> {
    let r = parse_channel(input)?;
    let commas = is_comma_syntax(input);
    let g = parse_channel(input)?;
    if commas {
        input.expect_comma()?;
    }
    let b = parse_channel(input)?;
    let a = parse_optional_alpha(input, commas)?;
    Ok(Rgba { r: r.round() as u8, g: g.round() as u8, b: b.round() as u8, a: alpha_u8(a) })
}

fn parse_hue<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => Ok(value),
        Token::Dimension { value, ref unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => Ok(value),
            "grad" => Ok(value * 0.9),
            "rad" => Ok(value.to_degrees()),
            "turn" => Ok(value * 360.0),
            _ => Err(err(input)),
        },
        _ => Err(err(input)),
    }
}

/// Saturation/lightness: percentage (or number in the modern syntax), as 0–1.
fn parse_fraction<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    match *input.next()? {
        Token::Percentage { unit_value, .. } => Ok(unit_value.clamp(0.0, 1.0)),
        Token::Number { value, .. } => Ok((value / 100.0).clamp(0.0, 1.0)),
        _ => Err(err(input)),
    }
}

fn parse_hsl_args<'i>(input: &mut Parser<'i>) -> Result<Rgba, PErr> {
    let h = parse_hue(input)?;
    let commas = is_comma_syntax(input);
    let s = parse_fraction(input)?;
    if commas {
        input.expect_comma()?;
    }
    let l = parse_fraction(input)?;
    let a = parse_optional_alpha(input, commas)?;
    let (r, g, b) = hsl_to_rgb(h.rem_euclid(360.0) / 360.0, s, l);
    let to8 = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Ok(Rgba { r: to8(r), g: to8(g), b: to8(b), a: alpha_u8(a) })
}

pub(crate) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let t2 = if l <= 0.5 { l * (s + 1.0) } else { l + s - l * s };
    let t1 = l * 2.0 - t2;
    let hue = |mut h: f32| {
        if h < 0.0 {
            h += 1.0;
        }
        if h > 1.0 {
            h -= 1.0;
        }
        if h * 6.0 < 1.0 {
            t1 + (t2 - t1) * h * 6.0
        } else if h * 2.0 < 1.0 {
            t2
        } else if h * 3.0 < 2.0 {
            t1 + (t2 - t1) * (2.0 / 3.0 - h) * 6.0
        } else {
            t1
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

//! CSS gradients: `linear-gradient()`, `radial-gradient()`, `conic-gradient()` and their `repeating-` forms.

use cssparser::{Parser, Token};

use crate::values::{err, parse_color, parse_length_percentage, AllowNegative, Context, PErr, Rgba, F32, LP};

/// The direction of a linear gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinearDir {
    /// CSS angle in degrees: 0 is up, 90 is right.
    Angle(F32),
    /// `to <corner>`: (+1 right / -1 left, +1 bottom / -1 top) of the target corner.
    Corner(i8, i8),
}

/// How far a radial gradient reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadialSize {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
    /// One radius (circle) or two (ellipse).
    Explicit(LP, Option<LP>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GradientKind {
    Linear(LinearDir),
    Radial { circle: bool, size: RadialSize, at: [LP; 2] },
    /// `from` angle in degrees and the center.
    Conic { from: F32, at: [LP; 2] },
}

/// A color stop; `pos` is along the gradient line (conic: along the turn, 100% = 360°), `None` = spread evenly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stop {
    pub color: Rgba,
    pub pos: Option<LP>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Gradient {
    pub kind: GradientKind,
    pub repeating: bool,
    pub stops: Vec<Stop>,
}

/// Parses the text of a gradient function (e.g. `linear-gradient(red, blue)`); `current` is `currentcolor`.
pub fn parse_gradient_text(text: &str, ctx: &Context, current: impl Into<crate::Ink>) -> Option<Gradient> {
    let mut input = Parser::new(text);
    let tok = input.next().ok()?.clone();
    let Token::Function(name) = tok else { return None };
    let name = name.to_ascii_lowercase();
    let ink = current.into();
    input.parse_nested_block(|i| parse_args(&name, i, ctx, ink)).ok()
}

fn ident<'i>(input: &mut Parser<'i>, kw: &str) -> bool {
    input.try_parse(|i| i.expect_ident_matching(kw)).is_ok()
}

fn angle<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Dimension { value, ref unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => Ok(value),
            "grad" => Ok(value * 0.9),
            "rad" => Ok(value.to_degrees()),
            "turn" => Ok(value * 360.0),
            _ => Err(err(input)),
        },
        Token::Number { value, .. } if value == 0.0 => Ok(0.0),
        _ => Err(err(input)),
    }
}

fn lp<'i>(input: &mut Parser<'i>, ctx: &Context) -> Result<LP, PErr> {
    let v = parse_length_percentage(input, AllowNegative::Yes)?;
    v.compute(ctx).ok_or_else(|| err(input))
}

/// `[left|center|right|<lp>] [top|center|bottom|<lp>]` (one or two components).
fn position<'i>(input: &mut Parser<'i>, ctx: &Context) -> Result<[LP; 2], PErr> {
    let mut out = [LP { px: F32(0.0), pct: F32(50.0) }; 2];
    let mut got = 0;
    let mut x_set = false;
    while got < 2 {
        let kw = input.try_parse(|i| {
            let id = i.expect_ident()?.to_ascii_lowercase();
            match id.as_str() {
                "left" => Ok((0usize, 0.0)),
                "right" => Ok((0, 100.0)),
                "top" => Ok((1, 0.0)),
                "bottom" => Ok((1, 100.0)),
                "center" => Ok((2, 50.0)),
                _ => Err(err(i)),
            }
        });
        match kw {
            Ok((axis, pct)) => {
                let axis = if axis == 2 { usize::from(x_set) } else { axis };
                out[axis] = LP { px: F32(0.0), pct: F32(pct) };
                x_set |= axis == 0;
            }
            Err(_) => match input.try_parse(|i| lp(i, ctx)) {
                Ok(v) => {
                    out[usize::from(x_set)] = v;
                    x_set = true;
                }
                Err(_) => break,
            },
        }
        got += 1;
    }
    if got == 0 { Err(err(input)) } else { Ok(out) }
}

fn parse_args<'i>(name: &str, input: &mut Parser<'i>, ctx: &Context, current: crate::Ink) -> Result<Gradient, PErr> {
    let repeating = name.starts_with("repeating-") || name.starts_with("-webkit-repeating-");
    let base = name.trim_start_matches("-webkit-").trim_start_matches("repeating-");
    let kind = match base {
        "linear-gradient" => {
            let dir = input
                .try_parse(|i| {
                    let d = if ident(i, "to") {
                        let (mut sx, mut sy) = (0i8, 0i8);
                        for _ in 0..2 {
                            if ident(i, "left") {
                                sx = -1;
                            } else if ident(i, "right") {
                                sx = 1;
                            } else if ident(i, "top") {
                                sy = -1;
                            } else if ident(i, "bottom") {
                                sy = 1;
                            }
                        }
                        match (sx, sy) {
                            (0, -1) => LinearDir::Angle(F32(0.0)),
                            (1, 0) => LinearDir::Angle(F32(90.0)),
                            (0, 1) => LinearDir::Angle(F32(180.0)),
                            (-1, 0) => LinearDir::Angle(F32(270.0)),
                            (0, 0) => return Err(err(i)),
                            (x, y) => LinearDir::Corner(x, y),
                        }
                    } else {
                        LinearDir::Angle(F32(angle(i)?))
                    };
                    i.expect_comma()?;
                    Ok(d)
                })
                .unwrap_or(LinearDir::Angle(F32(180.0)));
            GradientKind::Linear(dir)
        }
        "radial-gradient" => {
            let first = input.try_parse(|i| -> Result<(bool, RadialSize, [LP; 2]), PErr> {
                let (mut circle, mut size, mut any) = (false, RadialSize::FarthestCorner, false);
                let mut lens: Vec<LP> = Vec::new();
                loop {
                    if ident(i, "circle") {
                        circle = true;
                    } else if ident(i, "ellipse") {
                        circle = false;
                    } else if ident(i, "closest-side") {
                        size = RadialSize::ClosestSide;
                    } else if ident(i, "farthest-side") {
                        size = RadialSize::FarthestSide;
                    } else if ident(i, "closest-corner") {
                        size = RadialSize::ClosestCorner;
                    } else if ident(i, "farthest-corner") {
                        size = RadialSize::FarthestCorner;
                    } else if let Ok(l) = i.try_parse(|i| lp(i, ctx)) {
                        lens.push(l);
                    } else {
                        break;
                    }
                    any = true;
                }
                if !lens.is_empty() {
                    size = RadialSize::Explicit(lens[0], lens.get(1).copied());
                    if lens.len() == 1 {
                        circle = true;
                    }
                }
                let at = if ident(i, "at") { position(i, ctx)? } else { [LP { px: F32(0.0), pct: F32(50.0) }; 2] };
                if !any && at == [LP { px: F32(0.0), pct: F32(50.0) }; 2] && !ident(i, "at") {
                    // Nothing parsed: this is the first color stop.
                    return Err(err(i));
                }
                i.expect_comma()?;
                Ok((circle, size, at))
            });
            match first {
                Ok((circle, size, at)) => GradientKind::Radial { circle, size, at },
                Err(_) => GradientKind::Radial { circle: false, size: RadialSize::FarthestCorner, at: [LP { px: F32(0.0), pct: F32(50.0) }; 2] },
            }
        }
        "conic-gradient" => {
            let first = input.try_parse(|i| -> Result<(f32, [LP; 2]), PErr> {
                let mut from = 0.0;
                let mut any = false;
                if ident(i, "from") {
                    from = angle(i)?;
                    any = true;
                }
                let at = if ident(i, "at") {
                    any = true;
                    position(i, ctx)?
                } else {
                    [LP { px: F32(0.0), pct: F32(50.0) }; 2]
                };
                if !any {
                    return Err(err(i));
                }
                i.expect_comma()?;
                Ok((from, at))
            });
            let (from, at) = first.unwrap_or((0.0, [LP { px: F32(0.0), pct: F32(50.0) }; 2]));
            GradientKind::Conic { from: F32(from), at }
        }
        _ => return Err(err(input)),
    };
    let conic = matches!(kind, GradientKind::Conic { .. });
    let items = input.parse_comma_separated(|i| -> Result<Option<Vec<Stop>>, PErr> {
        // A transition hint (a lone position) is not supported and is skipped.
        if let Ok(_hint) = i.try_parse(|i| lp(i, ctx)) {
            return Ok(None);
        }
        let color = parse_color(i)?.resolve(current);
        let mut stops = Vec::new();
        let conv = |i: &mut Parser<'i>| -> Result<LP, PErr> {
            if conic {
                if let Ok(a) = i.try_parse(angle) {
                    return Ok(LP { px: F32(0.0), pct: F32(a / 3.6) });
                }
            }
            lp(i, ctx)
        };
        if let Ok(p) = i.try_parse(conv) {
            stops.push(Stop { color, pos: Some(p) });
            if let Ok(p2) = i.try_parse(conv) {
                stops.push(Stop { color, pos: Some(p2) });
            }
        } else {
            stops.push(Stop { color, pos: None });
        }
        Ok(Some(stops))
    })?;
    let stops: Vec<Stop> = items.into_iter().flatten().flatten().collect();
    if stops.len() < 2 {
        return Err(err(input));
    }
    Ok(Gradient { kind, repeating, stops })
}

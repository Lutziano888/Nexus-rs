//! The colors of CSS Color 4 and 5 beside `rgb()` and `hsl()`: `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`,
//! `color()`, `color-mix()`, `light-dark()`, colors made from others (`rgb(from …)`) and the system colors. All become
//! sRGB; what is outside of it is cut off per channel, as Chrome paints it.

use cssparser::{Parser, Token};

use crate::values::{err, hsl_to_rgb, parse_color, Color, PErr, Rgba};

type V3 = [f32; 3];

/// A color with its channels as sRGB (0–1, may lie outside) and its alpha.
#[derive(Clone, Copy, Debug)]
struct Srgb(V3, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Space {
    Srgb,
    Linear,
    P3,
    A98,
    Prophoto,
    Rec2020,
    XyzD50,
    XyzD65,
    Lab,
    Oklab,
    Hsl,
    Hwb,
    Lch,
    Oklch,
}

fn space(name: &str) -> Option<Space> {
    Some(match name.to_ascii_lowercase().as_str() {
        "srgb" => Space::Srgb,
        "srgb-linear" => Space::Linear,
        "display-p3" => Space::P3,
        "a98-rgb" => Space::A98,
        "prophoto-rgb" => Space::Prophoto,
        "rec2020" => Space::Rec2020,
        "xyz-d50" => Space::XyzD50,
        "xyz" | "xyz-d65" => Space::XyzD65,
        "lab" => Space::Lab,
        "oklab" => Space::Oklab,
        "hsl" => Space::Hsl,
        "hwb" => Space::Hwb,
        "lch" => Space::Lch,
        "oklch" => Space::Oklch,
        _ => return None,
    })
}

fn mul(m: &[V3; 3], v: V3) -> V3 {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

const SRGB_XYZ: [V3; 3] = [[0.412_390_8, 0.357_584_34, 0.180_480_8], [0.212_639, 0.715_168_7, 0.072_192_32], [0.019_330_82, 0.119_194_78, 0.950_532_15]];
const XYZ_SRGB: [V3; 3] = [[3.240_97, -1.537_383_2, -0.498_610_76], [-0.969_243_65, 1.875_967_5, 0.041_555_06], [0.055_630_08, -0.203_976_96, 1.056_971_5]];
const P3_XYZ: [V3; 3] = [[0.486_570_95, 0.265_667_7, 0.198_217_29], [0.228_974_56, 0.691_738_5, 0.079_286_91], [0.0, 0.045_113_38, 1.043_944_4]];
const XYZ_P3: [V3; 3] = [[2.493_496_9, -0.931_383_6, -0.402_710_8], [-0.829_489, 1.762_664, 0.023_624_69], [0.035_845_83, -0.076_172_39, 0.956_884_5]];
const A98_XYZ: [V3; 3] = [[0.576_669, 0.185_558_24, 0.188_228_65], [0.297_344_98, 0.627_363_57, 0.075_291_46], [0.027_031_36, 0.070_688_85, 0.991_337_5]];
const XYZ_A98: [V3; 3] = [[2.041_587_9, -0.565_007, -0.344_731_35], [-0.969_243_65, 1.875_967_5, 0.041_555_06], [0.013_444_28, -0.118_362_39, 1.015_175]];
const PRO_XYZ50: [V3; 3] = [[0.797_760_5, 0.135_185_84, 0.031_349_35], [0.288_071_13, 0.711_843_2, 0.000_085_65], [0.0, 0.0, 0.825_104_6]];
const XYZ50_PRO: [V3; 3] = [[1.345_798_9, -0.255_580_1, -0.051_106_28], [-0.544_622_4, 1.508_232_7, 0.020_536_03], [0.0, 0.0, 1.211_967_5]];
const R2020_XYZ: [V3; 3] = [[0.636_958_05, 0.144_616_9, 0.168_880_98], [0.262_700_2, 0.677_998_1, 0.059_301_72], [0.0, 0.028_072_69, 1.060_985_1]];
const XYZ_R2020: [V3; 3] = [[1.716_651_2, -0.355_670_78, -0.253_366_28], [-0.666_684_35, 1.616_481_2, 0.015_768_55], [0.017_639_86, -0.042_770_61, 0.942_103_1]];
const D65_D50: [V3; 3] = [[1.047_929_8, 0.022_946_79, -0.050_192_22], [0.029_627_82, 0.990_434_5, -0.017_073_82], [-0.009_243_06, 0.015_055_19, 0.751_874_3]];
const D50_D65: [V3; 3] = [[0.955_473_45, -0.023_098_54, 0.063_259_31], [-0.028_369_71, 1.009_995_5, 0.021_041_4], [0.012_314_01, -0.020_507_7, 1.330_365_9]];
const WHITE50: V3 = [0.964_295_7, 1.0, 0.825_104_6];

fn decode(v: f32) -> f32 {
    let a = v.abs();
    (if a <= 0.040_45 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) }).copysign(v)
}

fn encode(v: f32) -> f32 {
    let a = v.abs();
    (if a <= 0.003_130_8 { a * 12.92 } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 }).copysign(v)
}

fn pow(v: f32, e: f32) -> f32 {
    v.abs().powf(e).copysign(v)
}

fn oklab_to_linear([l, a, b]: V3) -> V3 {
    let x = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let y = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let z = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (x, y, z) = (x * x * x, y * y * y, z * z * z);
    [4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z, -1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z, -0.004_196_086 * x - 0.703_418_6 * y + 1.707_614_7 * z]
}

fn linear_to_oklab([r, g, b]: V3) -> V3 {
    let x = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let y = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let z = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * x + 0.793_617_8 * y - 0.004_072_047 * z, 1.977_998_5 * x - 2.428_592_2 * y + 0.450_593_7 * z, 0.025_904_037 * x + 0.782_771_77 * y - 0.808_675_77 * z]
}

fn lab_to_xyz50([l, a, b]: V3) -> V3 {
    let (e, k) = (216.0 / 24389.0, 24389.0 / 27.0);
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (a / 500.0 + fy, fy - b / 200.0);
    let f = |t: f32| if t * t * t > e { t * t * t } else { (116.0 * t - 16.0) / k };
    [f(fx) * WHITE50[0], if l > k * e { fy * fy * fy } else { l / k }, f(fz) * WHITE50[2]]
}

fn xyz50_to_lab(v: V3) -> V3 {
    let (e, k) = (216.0 / 24389.0, 24389.0 / 27.0);
    let f = |t: f32| if t > e { t.cbrt() } else { (k * t + 16.0) / 116.0 };
    let (x, y, z) = (f(v[0] / WHITE50[0]), f(v[1]), f(v[2] / WHITE50[2]));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn polar([l, a, b]: V3) -> V3 {
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

fn rect([l, c, h]: V3) -> V3 {
    let (s, co) = h.to_radians().sin_cos();
    [l, c * co, c * s]
}

/// Channels of `s` (percentages as 0–100, hues in degrees) as sRGB.
fn to_srgb(s: Space, v: V3) -> V3 {
    let linear = |v: V3| v.map(encode);
    let xyz = |v: V3| linear(mul(&XYZ_SRGB, v));
    match s {
        Space::Srgb => v,
        Space::Linear => linear(v),
        Space::P3 => xyz(mul(&P3_XYZ, v.map(decode))),
        Space::A98 => xyz(mul(&A98_XYZ, v.map(|c| pow(c, 563.0 / 256.0)))),
        Space::Prophoto => xyz(mul(&D50_D65, mul(&PRO_XYZ50, v.map(|c| if c.abs() <= 16.0 / 512.0 { c / 16.0 } else { pow(c, 1.8) })))),
        Space::Rec2020 => xyz(mul(&R2020_XYZ, v.map(|c| if c.abs() < 0.081_242_86 { c / 4.5 } else { pow((c.abs() + 0.099_296_83) / 1.099_296_8, 1.0 / 0.45).copysign(c) }))),
        Space::XyzD50 => xyz(mul(&D50_D65, v)),
        Space::XyzD65 => xyz(v),
        Space::Lab => xyz(mul(&D50_D65, lab_to_xyz50(v))),
        Space::Lch => to_srgb(Space::Lab, rect(v)),
        Space::Oklab => linear(oklab_to_linear(v)),
        Space::Oklch => to_srgb(Space::Oklab, rect(v)),
        Space::Hsl => {
            let (r, g, b) = hsl_to_rgb(v[0].rem_euclid(360.0) / 360.0, v[1] / 100.0, v[2] / 100.0);
            [r, g, b]
        }
        Space::Hwb => {
            let (w, k) = (v[1] / 100.0, v[2] / 100.0);
            if w + k >= 1.0 {
                return [w / (w + k); 3];
            }
            let (r, g, b) = hsl_to_rgb(v[0].rem_euclid(360.0) / 360.0, 1.0, 0.5);
            [r, g, b].map(|c| c * (1.0 - w - k) + w)
        }
    }
}

fn from_srgb(s: Space, v: V3) -> V3 {
    let xyz = || mul(&SRGB_XYZ, v.map(decode));
    match s {
        Space::Srgb => v,
        Space::Linear => v.map(decode),
        Space::P3 => mul(&XYZ_P3, xyz()).map(encode),
        Space::A98 => mul(&XYZ_A98, xyz()).map(|c| pow(c, 256.0 / 563.0)),
        Space::Prophoto => mul(&XYZ50_PRO, mul(&D65_D50, xyz())).map(|c| if c.abs() < 1.0 / 512.0 { c * 16.0 } else { pow(c, 1.0 / 1.8) }),
        Space::Rec2020 => mul(&XYZ_R2020, xyz()).map(|c| if c.abs() < 0.018_053_97 { c * 4.5 } else { (1.099_296_8 * c.abs().powf(0.45) - 0.099_296_83).copysign(c) }),
        Space::XyzD50 => mul(&D65_D50, xyz()),
        Space::XyzD65 => xyz(),
        Space::Lab => xyz50_to_lab(mul(&D65_D50, xyz())),
        Space::Lch => polar(from_srgb(Space::Lab, v)),
        Space::Oklab => linear_to_oklab(v.map(decode)),
        Space::Oklch => polar(from_srgb(Space::Oklab, v)),
        Space::Hsl | Space::Hwb => {
            let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
            let d = hi - lo;
            let h = if d.abs() < 1e-6 {
                0.0
            } else if hi == v[0] {
                60.0 * ((v[1] - v[2]) / d).rem_euclid(6.0)
            } else if hi == v[1] {
                60.0 * ((v[2] - v[0]) / d + 2.0)
            } else {
                60.0 * ((v[0] - v[1]) / d + 4.0)
            };
            if s == Space::Hwb {
                return [h, lo * 100.0, (1.0 - hi) * 100.0];
            }
            let l = (hi + lo) / 2.0;
            let sat = if d.abs() < 1e-6 || l <= 0.0 || l >= 1.0 { 0.0 } else { (hi - l) / l.min(1.0 - l) };
            [h, sat * 100.0, l * 100.0]
        }
    }
}

/// Which channel of the space is a hue.
fn hue_at(s: Space) -> Option<usize> {
    match s {
        Space::Hsl | Space::Hwb => Some(0),
        Space::Lch | Space::Oklch => Some(2),
        _ => None,
    }
}

/// Whether the hue of `v` says nothing because the color is gray.
fn gray(s: Space, v: V3) -> bool {
    match s {
        Space::Hsl => v[1] < 0.01,
        Space::Hwb => v[1] + v[2] > 99.99,
        Space::Lch => v[1] < 0.0015,
        Space::Oklch => v[1] < 0.000_04,
        _ => false,
    }
}

/// The names of the channels, and what 100 % of each is.
fn channels(s: Space) -> ([&'static str; 3], V3) {
    match s {
        Space::Hsl => (["h", "s", "l"], [360.0, 100.0, 100.0]),
        Space::Hwb => (["h", "w", "b"], [360.0, 100.0, 100.0]),
        Space::Lab => (["l", "a", "b"], [100.0, 125.0, 125.0]),
        Space::Oklab => (["l", "a", "b"], [1.0, 0.4, 0.4]),
        Space::Lch => (["l", "c", "h"], [100.0, 150.0, 360.0]),
        Space::Oklch => (["l", "c", "h"], [1.0, 0.4, 360.0]),
        Space::XyzD50 | Space::XyzD65 => (["x", "y", "z"], [1.0; 3]),
        _ => (["r", "g", "b"], [1.0; 3]),
    }
}

/// The channels of the color another one is made from.
#[derive(Clone, Copy)]
struct From {
    names: [&'static str; 3],
    values: V3,
    alpha: f32,
}

/// A number, percentage (of `full`), angle, `none`, channel name or calculation of these.
fn channel<'i>(input: &mut Parser<'i>, full: f32, from: Option<&From>, depth: u32) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value * full),
        Token::Dimension { value, ref unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => Ok(value),
            "grad" => Ok(value * 0.9),
            "rad" => Ok(value.to_degrees()),
            "turn" => Ok(value * 360.0),
            _ => Err(err(input)),
        },
        Token::Ident(ref id) => {
            if id.eq_ignore_ascii_case("none") {
                return Ok(0.0);
            }
            let f = from.ok_or_else(|| err(input))?;
            if id.eq_ignore_ascii_case("alpha") {
                return Ok(f.alpha);
            }
            let k = f.names.iter().position(|n| id.eq_ignore_ascii_case(n)).ok_or_else(|| err(input))?;
            Ok(f.values[k])
        }
        Token::ParenthesisBlock if depth < 16 => input.parse_nested_block(|i| sum(i, full, from, depth + 1)),
        Token::Function(ref name) if depth < 16 => {
            let name = name.to_ascii_lowercase();
            input.parse_nested_block(|i| {
                let args = i.parse_comma_separated(|i| sum(i, full, from, depth + 1))?;
                match (name.as_str(), &args[..]) {
                    ("calc" | "-webkit-calc", [v]) => Ok(*v),
                    ("min", all) => Ok(all.iter().copied().fold(f32::INFINITY, f32::min)),
                    ("max", all) => Ok(all.iter().copied().fold(f32::NEG_INFINITY, f32::max)),
                    ("clamp", [lo, v, hi]) => Ok(v.min(*hi).max(*lo)),
                    ("abs", [v]) => Ok(v.abs()),
                    _ => Err(err(i)),
                }
            })
        }
        _ => Err(err(input)),
    }
}

fn sum<'i>(input: &mut Parser<'i>, full: f32, from: Option<&From>, depth: u32) -> Result<f32, PErr> {
    let product = |input: &mut Parser<'i>| -> Result<f32, PErr> {
        let mut v = channel(input, full, from, depth)?;
        loop {
            if input.try_parse(|i| i.expect_delim('*')).is_ok() {
                v *= channel(input, full, from, depth)?;
            } else if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                v /= channel(input, full, from, depth)?;
            } else {
                return Ok(v);
            }
        }
    };
    let mut v = product(input)?;
    loop {
        if input.try_parse(|i| i.expect_delim('+')).is_ok() {
            v += product(input)?;
        } else if input.try_parse(|i| i.expect_delim('-')).is_ok() {
            v -= product(input)?;
        } else {
            return Ok(v);
        }
    }
}

fn byte(v: f32) -> u8 {
    if v.is_nan() { 0 } else { (v.clamp(0.0, 1.0) * 255.0).round() as u8 }
}

fn rgba(Srgb(v, a): Srgb) -> Rgba {
    Rgba { r: byte(v[0]), g: byte(v[1]), b: byte(v[2]), a: byte(a) }
}

fn float(c: Rgba) -> Srgb {
    Srgb([c.r, c.g, c.b].map(|v| f32::from(v) / 255.0), f32::from(c.a) / 255.0)
}

/// `color: from <color>` at the start of a color function; `currentcolor` counts as black there.
fn origin<'i>(input: &mut Parser<'i>) -> Result<Option<Srgb>, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("from")).is_err() {
        return Ok(None);
    }
    Ok(Some(match exact(input)? {
        Exact::Is(c) => c,
        Exact::Current(..) => Srgb([0.0; 3], 1.0),
    }))
}

/// The three channels of space `s` and the alpha.
fn three<'i>(input: &mut Parser<'i>, s: Space, from: Option<Srgb>) -> Result<Srgb, PErr> {
    let (names, full) = channels(s);
    let from = from.map(|Srgb(v, alpha)| From { names, values: from_srgb(s, v), alpha });
    let mut v = [0.0; 3];
    for (slot, full) in v.iter_mut().zip(full) {
        *slot = channel(input, full, from.as_ref(), 0)?;
    }
    let alpha = if input.try_parse(|i| i.expect_delim('/')).is_ok() { channel(input, 1.0, from.as_ref(), 0)?.clamp(0.0, 1.0) } else { from.map_or(1.0, |f| f.alpha) };
    match s {
        Space::Lab | Space::Lch => v[0] = v[0].clamp(0.0, 100.0),
        Space::Oklab | Space::Oklch => v[0] = v[0].clamp(0.0, 1.0),
        _ => {}
    }
    if matches!(s, Space::Lch | Space::Oklch) {
        v[1] = v[1].max(0.0);
    }
    input.expect_exhausted()?;
    Ok(Srgb(to_srgb(s, v), alpha))
}

/// A color before it is rounded.
#[derive(Clone, Copy, Debug)]
enum Exact {
    Is(Srgb),
    /// So much of `currentcolor`, the rest of the color given.
    Current(Rgba, u8),
}

fn exact<'i>(input: &mut Parser<'i>) -> Result<Exact, PErr> {
    if let Ok(c) = input.try_parse(|i| {
        let name = i.expect_function()?.to_ascii_lowercase();
        i.parse_nested_block(|i| function(&name, i))
    }) {
        return Ok(c);
    }
    Ok(match parse_color(input)? {
        Color::Rgba(c) => Exact::Is(float(c)),
        Color::CurrentColor => Exact::Current(Rgba::TRANSPARENT, 255),
        Color::CurrentMix { other, part } => Exact::Current(other, part),
        Color::Scheme { light, .. } => Exact::Is(float(light)),
    })
}

fn function<'i>(name: &str, input: &mut Parser<'i>) -> Result<Exact, PErr> {
    match name {
        "color-mix" => mix(input),
        "light-dark" => {
            let light = exact(input)?;
            input.expect_comma()?;
            let dark = exact(input)?;
            input.expect_exhausted()?;
            Ok(if dark_pass() { dark } else { light })
        }
        "color" => {
            let from = origin(input)?;
            let s = space(&input.expect_ident()?.clone()).filter(|s| channels(*s).1 == [1.0; 3]).ok_or_else(|| err(input))?;
            three(input, s, from).map(Exact::Is)
        }
        "hwb" | "lab" | "lch" | "oklab" | "oklch" => {
            let from = origin(input)?;
            three(input, space(name).unwrap_or(Space::Lab), from).map(Exact::Is)
        }
        "hsl" | "hsla" => {
            let from = origin(input)?;
            three(input, Space::Hsl, from).map(Exact::Is)
        }
        "rgb" | "rgba" => {
            let from = origin(input)?.map(|Srgb(v, alpha)| From { names: ["r", "g", "b"], values: v.map(|c| c * 255.0), alpha });
            let mut v = [0.0; 3];
            // The old way has commas everywhere and knows no `none`.
            let mut commas = false;
            let mut none = false;
            for (k, slot) in v.iter_mut().enumerate() {
                if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
                    none = true;
                } else {
                    *slot = channel(input, 255.0, from.as_ref(), 0)? / 255.0;
                }
                if k == 0 {
                    commas = from.is_none() && input.try_parse(|i| i.expect_comma()).is_ok();
                } else if k == 1 && commas {
                    input.expect_comma()?;
                }
            }
            if commas && none {
                return Err(err(input));
            }
            let more = if commas { input.try_parse(|i| i.expect_comma()).is_ok() } else { input.try_parse(|i| i.expect_delim('/')).is_ok() };
            let a = if more { channel(input, 1.0, from.as_ref(), 0)? } else { from.map_or(1.0, |f| f.alpha) };
            input.expect_exhausted()?;
            Ok(Exact::Is(Srgb(v, a.clamp(0.0, 1.0))))
        }
        _ => Err(err(input)),
    }
}

/// How the hue goes from one color to the other.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

fn mix<'i>(input: &mut Parser<'i>) -> Result<Exact, PErr> {
    let mut s = Space::Oklab;
    let mut way = Way::Shorter;
    if input.try_parse(|i| i.expect_ident_matching("in")).is_ok() {
        s = space(&input.expect_ident()?.clone()).ok_or_else(|| err(input))?;
        if hue_at(s).is_some() {
            for (name, w) in [("shorter", Way::Shorter), ("longer", Way::Longer), ("increasing", Way::Increasing), ("decreasing", Way::Decreasing)] {
                if input.try_parse(|i| i.expect_ident_matching(name).and_then(|()| i.expect_ident_matching("hue"))).is_ok() {
                    way = w;
                }
            }
        }
        input.expect_comma()?;
    }
    let one = |input: &mut Parser<'i>| -> Result<(Exact, Option<f32>), PErr> {
        let before = input.try_parse(|i| i.expect_percentage()).ok();
        let c = exact(input)?;
        let part = before.or_else(|| input.try_parse(|i| i.expect_percentage()).ok());
        match part {
            Some(p) if !(0.0..=1.0).contains(&p) => Err(err(input)),
            _ => Ok((c, part)),
        }
    };
    let (a, pa) = one(input)?;
    input.expect_comma()?;
    let (b, pb) = one(input)?;
    input.expect_exhausted()?;
    let (pa, pb) = match (pa, pb) {
        (None, None) => (0.5, 0.5),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(p)) => (1.0 - p, p),
        (Some(p), Some(q)) => (p, q),
    };
    let total = pa + pb;
    if total <= 0.0 {
        return Err(err(input));
    }
    let (wa, wb, fade) = (pa / total, pb / total, total.min(1.0));
    Ok(match (a, b) {
        (Exact::Is(a), Exact::Is(b)) => Exact::Is(blend(s, way, a, wa, b, wb, fade)),
        // The text color is known only later; then it is mixed in sRGB, which is exact for the usual partner,
        // `transparent`.
        (Exact::Current(_, 255), Exact::Is(o)) => Exact::Current(faded(o, fade), byte(wa * fade)),
        (Exact::Is(o), Exact::Current(_, 255)) => Exact::Current(faded(o, fade), byte(wb * fade)),
        (Exact::Current(o, p), Exact::Is(_)) | (Exact::Is(_), Exact::Current(o, p)) => Exact::Current(o, p),
        (c @ Exact::Current(..), Exact::Current(..)) => c,
    })
}

fn faded(Srgb(v, a): Srgb, by: f32) -> Rgba {
    rgba(Srgb(v, a * by))
}

fn blend(s: Space, way: Way, Srgb(a, aa): Srgb, wa: f32, Srgb(b, ab): Srgb, wb: f32, fade: f32) -> Srgb {
    let (mut a, mut b) = (from_srgb(s, a), from_srgb(s, b));
    let alpha = aa * wa + ab * wb;
    let hue = hue_at(s);
    if let Some(h) = hue {
        // A gray or invisible color takes the hue of the other.
        let (na, nb) = (gray(s, a) || aa == 0.0, gray(s, b) || ab == 0.0);
        if na && !nb {
            a[h] = b[h];
        } else if nb && !na {
            b[h] = a[h];
        }
        let d = b[h] - a[h];
        match way {
            Way::Shorter if d > 180.0 => a[h] += 360.0,
            Way::Shorter if d < -180.0 => b[h] += 360.0,
            Way::Longer if d > 0.0 && d < 180.0 => a[h] += 360.0,
            Way::Longer if d > -180.0 && d <= 0.0 => b[h] += 360.0,
            Way::Increasing if d < 0.0 => b[h] += 360.0,
            Way::Decreasing if d > 0.0 => a[h] += 360.0,
            _ => {}
        }
    }
    let v = std::array::from_fn(|k| {
        if hue == Some(k) {
            a[k] * wa + b[k] * wb
        } else if alpha <= 0.0 {
            0.0
        } else {
            (a[k] * aa * wa + b[k] * ab * wb) / alpha
        }
    });
    Srgb(to_srgb(s, v), alpha * fade)
}

/// The function `name(…)`, whose arguments are `input`.
pub(crate) fn parse_function<'i>(name: &str, input: &mut Parser<'i>) -> Result<Color, PErr> {
    Ok(match function(name, input)? {
        Exact::Is(c) => Color::Rgba(rgba(c)),
        Exact::Current(_, 255) => Color::CurrentColor,
        Exact::Current(other, part) => Color::CurrentMix { other, part },
    })
}

/// `part`/255 of `current` with the rest of `other`, as [`Color::CurrentMix`] says.
pub(crate) fn mix_current(current: Rgba, other: Rgba, part: u8) -> Rgba {
    let w = f32::from(part) / 255.0;
    rgba(blend(Space::Srgb, Way::Shorter, float(current), w, float(other), 1.0 - w, 1.0))
}

/// A color that depends on the scheme is read once for each scheme.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pass {
    Light,
    Dark,
}

thread_local! {
    /// The pass a color is being read in, and whether it asked which one that is.
    static PASS: std::cell::Cell<(Option<Pass>, bool)> = const { std::cell::Cell::new((None, false)) };
}

/// Reads a color with `read` for one scheme; also whether it depends on the scheme.
pub(crate) fn in_pass<T>(pass: Pass, read: impl FnOnce() -> T) -> (T, bool) {
    PASS.set((Some(pass), false));
    let read = read();
    let (_, asked) = PASS.replace((None, false));
    (read, asked)
}

pub(crate) fn inside_a_color() -> bool {
    PASS.get().0.is_some()
}

/// Whether the dark scheme is being read; the color then depends on the scheme.
fn dark_pass() -> bool {
    let (pass, _) = PASS.get();
    PASS.set((pass, true));
    pass == Some(Pass::Dark)
}

/// The background of a page in the dark scheme that gives none, and its text.
pub const DARK_CANVAS: Rgba = Rgba { r: 0x12, g: 0x12, b: 0x12, a: 255 };
pub const DARK_CANVAS_TEXT: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };

/// The system colors (CSS Color 4 §6.2) as Chrome has them.
pub(crate) fn system_color(name: &str) -> Option<Rgba> {
    let light = light_system_color(name)?;
    let hex = |v: u32| Rgba { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 };
    let dark = match name {
        "canvas" | "window" | "background" => DARK_CANVAS,
        "canvastext" | "buttontext" | "buttonborder" | "fieldtext" | "highlighttext" | "windowtext" | "captiontext" | "infotext" | "menutext" => DARK_CANVAS_TEXT,
        "linktext" => hex(0x9e_9eff),
        "visitedtext" => hex(0xd0_adf0),
        "buttonface" | "threedface" => hex(0x6b_6b6b),
        "field" | "selecteditemtext" => hex(0x3b_3b3b),
        "highlight" => hex(0x19_67d2),
        "selecteditem" => hex(0x99_c8ff),
        "accentcolortext" => hex(0),
        _ => return Some(light),
    };
    Some(if dark_pass() { dark } else { light })
}

fn light_system_color(name: &str) -> Option<Rgba> {
    let hex = |v: u32| Some(Rgba { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 });
    match name {
        "canvas" | "field" | "accentcolortext" | "window" | "background" => hex(0xff_ffff),
        "canvastext" | "buttontext" | "fieldtext" | "marktext" | "highlighttext" | "selecteditemtext" | "windowtext" | "captiontext" | "infotext" | "menutext" | "buttonborder" => hex(0),
        "linktext" => hex(0x00_00ee),
        "visitedtext" => hex(0x55_1a8b),
        "activetext" => hex(0xff_0000),
        "buttonface" | "threedface" => hex(0xef_efef),
        "mark" => hex(0xff_ff00),
        "graytext" => hex(0x80_8080),
        "highlight" | "selecteditem" => hex(0xb5_d5ff),
        "accentcolor" => hex(0x00_75ff),
        _ => None,
    }
}

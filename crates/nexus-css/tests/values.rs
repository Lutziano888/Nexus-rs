use cssparser::Parser;
use nexus_css::*;

const CTX: Context = Context { font_size: 20.0, root_font_size: 16.0, viewport_w: 1000.0, viewport_h: 500.0, ch: 0.5, ex: 0.5 };

fn with<T>(css: &str, f: impl FnOnce(&mut Parser) -> Result<T, ()>) -> Result<T, ()> {
    let mut p = Parser::new(css);
    let r = f(&mut p)?;
    p.expect_exhausted().map_err(|_| ())?;
    Ok(r)
}
fn try_length(css: &str) -> Result<Length, ()> { with(css, |p| parse_length(p).map_err(|_| ())) }
fn length(css: &str) -> Length { try_length(css).unwrap() }
fn try_lp(css: &str, neg: AllowNegative) -> Result<LengthPercentage, ()> { with(css, |p| parse_length_percentage(p, neg).map_err(|_| ())) }
fn lp(css: &str) -> LengthPercentage { try_lp(css, AllowNegative::Yes).unwrap() }
fn try_color(css: &str) -> Result<Color, ()> { with(css, |p| parse_color(p).map_err(|_| ())) }
fn color(css: &str) -> Color { try_color(css).unwrap() }
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color { Color::Rgba(Rgba { r, g, b, a }) }

#[test]
fn units_to_px() {
    for (css, px) in [("10px", 10.0), ("2em", 40.0), ("2rem", 32.0), ("1in", 96.0), ("12pt", 16.0), ("10vw", 100.0), ("10vh", 50.0), ("10vmin", 50.0), ("1ex", 10.0), ("0", 0.0)] {
        assert_eq!(length(css).to_px(&CTX), px, "{css}");
    }
}

#[test]
fn unitless_nonzero_is_invalid() {
    assert!(try_length("5").is_err());
}

#[test]
fn percent_stays_percent() {
    assert_eq!(lp("50%").compute(&CTX).unwrap(), LP { px: F32(0.0), pct: F32(50.0) });
}

#[test]
fn calc_mixes_units() {
    let v = lp("calc(100% - 2em + 4px)").compute(&CTX).unwrap();
    assert_eq!(v.resolve(200.0), 200.0 - 40.0 + 4.0);
}

#[test]
fn calc_multiply_divide() {
    assert_eq!(lp("calc((10px + 1em) * 2 / 4)").compute(&CTX).unwrap().px, F32(15.0));
}

#[test]
fn clamp_min_max_resolve() {
    assert_eq!(lp("clamp(10px, 5vw, 2em)").compute(&CTX).unwrap().px, F32(40.0));
    assert_eq!(lp("min(10px, 1em)").compute(&CTX).unwrap().px, F32(10.0));
    assert_eq!(lp("max(10px, 1em)").compute(&CTX).unwrap().px, F32(20.0));
}

#[test]
fn clamp_with_percent_is_none() {
    assert!(lp("min(10px, 50%)").compute(&CTX).is_none());
}

#[test]
fn negative_rejected_when_disallowed() {
    assert!(try_lp("-1px", AllowNegative::No).is_err());
    assert!(try_lp("-1px", AllowNegative::Yes).is_ok());
}

#[test]
fn colors() {
    assert_eq!(color("#f00"), rgba(255, 0, 0, 255));
    assert_eq!(color("#00ff0080"), rgba(0, 255, 0, 128));
    assert_eq!(color("rebeccapurple"), rgba(102, 51, 153, 255));
    assert_eq!(color("rgb(0 0 255 / 50%)"), rgba(0, 0, 255, 128));
    assert_eq!(color("rgba(10, 20, 30, 0.5)"), rgba(10, 20, 30, 128));
    assert_eq!(color("rgb(100%, 0%, 0%)"), rgba(255, 0, 0, 255));
    assert_eq!(color("hsl(120, 100%, 50%)"), rgba(0, 255, 0, 255));
    assert_eq!(color("hsl(240deg 100% 50% / 0.5)"), rgba(0, 0, 255, 128));
    assert_eq!(color("transparent"), rgba(0, 0, 0, 0));
    assert_eq!(color("currentColor"), Color::CurrentColor);
}

#[test]
fn what_is_no_color_is_error() {
    assert!(try_color("oklch(0.5 0.1)").is_err());
    assert!(try_color("rgb(1 2, 3)").is_err());
    // Known since Nachtrag 85.
    assert!(try_color("oklch(0.5 0.1 120)").is_ok());
}

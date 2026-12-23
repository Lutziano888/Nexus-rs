//! The colors of CSS Color 4 and 5; the expected bytes are what Chrome paints.

use nexus_css::{parse_declaration_block, Color, PropertyDeclaration, Rgba};

fn color(css: &str) -> Option<Color> {
    match parse_declaration_block(&format!("color:{css}")).decls.first().map(|d| d.decl.clone()) {
        Some(PropertyDeclaration::Color(c)) => Some(c),
        _ => None,
    }
}

#[test]
fn modern_colors_become_what_chrome_paints() {
    let all: [(&str, [u8; 4]); 51] = [
        ("oklch(.5 .1 30)", [148, 75, 64, 255]),
        ("oklch(70% 0.2 150 / 50%)", [0, 189, 84, 128]),
        ("oklch(0.984 0.003 247.858)", [248, 250, 252, 255]),
        ("oklch(27.9% 0.041 260.031)", [29, 41, 61, 255]),
        ("oklch(.7 .4 150)", [0, 214, 0, 255]),
        ("oklab(.5 .1 .1)", [161, 66, 3, 255]),
        ("oklab(50% 25% -10%)", [138, 73, 120, 255]),
        ("lab(50 40 -30)", [165, 91, 171, 255]),
        ("lab(29.2345% 39.3825 20.0664)", [125, 35, 41, 255]),
        ("lch(50 60 120)", [84, 132, 4, 255]),
        ("lch(52.2345% 72.2 56.2)", [198, 93, 6, 255]),
        ("hwb(194 0% 0% / .5)", [0, 195, 255, 128]),
        ("hwb(120 30% 20%)", [77, 204, 77, 255]),
        ("hwb(0 60% 60%)", [128, 128, 128, 255]),
        ("color(srgb 1 .5 0)", [255, 128, 0, 255]),
        ("color(display-p3 1 .5 0)", [255, 118, 0, 255]),
        ("color(srgb-linear .5 .2 .1)", [188, 124, 89, 255]),
        ("color(a98-rgb .5 .6 .1)", [116, 154, 0, 255]),
        ("color(prophoto-rgb .5 .6 .1)", [146, 174, 0, 255]),
        ("color(rec2020 .5 .6 .1)", [128, 166, 0, 255]),
        ("color(xyz .3 .4 .2)", [139, 182, 107, 255]),
        ("color(xyz-d50 .3 .4 .2 / 80%)", [122, 184, 126, 204]),
        ("color-mix(in srgb, red, blue)", [128, 0, 128, 255]),
        ("color-mix(in srgb, red 30%, blue)", [77, 0, 179, 255]),
        ("color-mix(in oklab, red 50%, transparent)", [253, 0, 0, 128]),
        ("color-mix(in oklch, red, blue)", [186, 0, 194, 255]),
        ("color-mix(in oklch longer hue, red, blue)", [0, 147, 0, 255]),
        ("color-mix(in hsl, red, lime 25%)", [255, 128, 0, 255]),
        ("color-mix(in lab, white, black)", [119, 119, 119, 255]),
        ("color-mix(in lch, red 20%, white)", [255, 217, 203, 255]),
        ("color-mix(in srgb, red 20%, blue 20%)", [128, 0, 128, 102]),
        ("color-mix(in hwb, red, blue)", [255, 0, 255, 255]),
        ("color-mix(in xyz, red, blue)", [188, 0, 188, 255]),
        ("color-mix(in srgb-linear, red, blue)", [188, 0, 188, 255]),
        ("light-dark(#123456, red)", [18, 52, 86, 255]),
        ("rgb(from #336699 r g b / 50%)", [52, 102, 153, 128]),
        ("rgb(from red calc(r - 100) g 50)", [155, 0, 50, 255]),
        ("hsl(from #336699 h s calc(l + 20))", [102, 153, 204, 255]),
        ("oklch(from #336699 calc(l * 1.2) c h)", [80, 132, 185, 255]),
        ("oklch(from #336699 l c h / .3)", [50, 103, 152, 77]),
        ("rgb(calc(1 + 2) 3 4)", [3, 3, 4, 255]),
        ("rgb(none 3 4)", [0, 3, 4, 255]),
        ("hsl(200 50% 50% / 30%)", [63, 149, 192, 77]),
        ("oklch(1 0 none)", [255, 255, 255, 255]),
        ("oklch(.6 .118 184.704)", [0, 150, 137, 255]),
        ("Canvas", [255, 255, 255, 255]),
        ("LinkText", [0, 0, 238, 255]),
        ("GrayText", [128, 128, 128, 255]),
        ("oklch(0.637 0.237 25.331)", [251, 44, 54, 255]),
        ("oklch(62.3% 0.214 259.815)", [43, 127, 255, 255]),
        ("color-mix(in oklab, oklch(62.3% 0.214 259.815) 90%, transparent)", [43, 126, 255, 230]),
    ];
    for (css, want) in all {
        let Some(Color::Rgba(Rgba { r, g, b, a })) = color(css).map(|c| c.in_scheme(false)) else { panic!("{css}: {:?}", color(css)) };
        // (A see-through pixel loses a little of its color on the canvas they were read from.)
        let near = [r, g, b, a].iter().zip(want).all(|(x, y)| x.abs_diff(y) <= 2);
        assert!(near, "{css}: {:?}, not {want:?}", [r, g, b, a]);
    }
}

#[test]
fn the_text_color_can_be_mixed_in() {
    let text = Rgba { r: 200, g: 100, b: 50, a: 255 };
    let of = |css: &str| {
        let Rgba { r, g, b, a } = color(css).unwrap_or_else(|| panic!("{css}")).resolve(text);
        [r, g, b, a]
    };
    assert_eq!(of("color-mix(in oklab, currentcolor 50%, transparent)"), [200, 100, 50, 128]);
    assert_eq!(of("color-mix(in srgb, currentcolor 40%, white)"), [233, 193, 173, 255]);
    assert_eq!(of("color-mix(in srgb, white, currentcolor 100%)"), [200, 100, 50, 255]);
}

#[test]
fn what_is_no_color_stays_none() {
    for css in ["oklch(.5 .1)", "oklch(.5, .1, 30)", "color-mix(red, blue, lime)", "color-mix(in srgb, red 0%, blue 0%)", "color(oklch 1 1 1)", "rgb(r 1 2)", "rgb(1 2 3 4)", "rgb(1 2, 3)", "rgb(1, 2 3)", "rgb(none, 1, 2)", "lab(1 2 3 4)", "nocolor"] {
        assert_eq!(color(css), None, "{css}");
    }
}

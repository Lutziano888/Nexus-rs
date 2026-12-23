use std::sync::Arc;

use nexus_css::*;

fn decls(css: &str) -> Vec<Declaration> {
    parse_declaration_block(css).decls
}

fn px(v: f32) -> LengthPercentage {
    LengthPercentage::Length(Length::Px(v))
}

#[test]
fn margin_shorthand_expands_1_to_4_values() {
    let d = decls("margin: 1px 2px 3px");
    let got: Vec<_> = d.iter().map(|x| x.decl.clone()).collect();
    assert_eq!(
        got,
        vec![
            PropertyDeclaration::MarginTop(Size::Lp(px(1.0))),
            PropertyDeclaration::MarginRight(Size::Lp(px(2.0))),
            PropertyDeclaration::MarginBottom(Size::Lp(px(3.0))),
            PropertyDeclaration::MarginLeft(Size::Lp(px(2.0))),
        ]
    );
}

#[test]
fn margin_with_five_values_is_dropped() {
    assert!(decls("margin: 1px 2px 3px 4px 5px").is_empty());
}

#[test]
fn border_shorthand_sets_all_12_longhands() {
    let d = decls("border: 2px solid red");
    assert_eq!(d.len(), 12);
    assert!(d.contains(&Declaration { decl: PropertyDeclaration::BorderLeftStyle(BorderStyle::Solid), important: false }));
}

#[test]
fn important_flag() {
    assert!(decls("color: red !important")[0].important);
    assert!(!decls("color: red")[0].important);
}

#[test]
fn css_wide_keyword() {
    assert_eq!(decls("color: inherit")[0].decl, PropertyDeclaration::CssWide(LonghandId::Color, CssWideKeyword::Inherit));
    assert_eq!(decls("margin: unset").len(), 4);
}

#[test]
fn var_makes_unparsed_for_each_longhand() {
    let d = decls("padding: var(--p) 1px");
    assert_eq!(d.len(), 4);
    assert!(d.iter().all(|x| matches!(&x.decl, PropertyDeclaration::Unparsed(_, u) if u.shorthand == Some(ShorthandId::Padding))));
    assert!(matches!(&decls("color: var(--c)")[0].decl, PropertyDeclaration::Unparsed(LonghandId::Color, u) if u.shorthand.is_none() && &*u.css == "var(--c)"));
}

#[test]
fn custom_property_keeps_raw_text() {
    assert!(matches!(&decls("--Main-Color:  #fff ")[0].decl, PropertyDeclaration::Custom(n, v) if &**n == "--Main-Color" && &**v == "#fff"));
}

#[test]
fn invalid_value_drops_only_that_declaration() {
    let d = decls("color: rgb(1 2, 3); width: -10px; height: 5px");
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].decl, PropertyDeclaration::Height(Size::Lp(px(5.0))));
}

#[test]
fn ie_hacks_are_ignored() {
    let d = decls("*zoom: 1; _height: 1px; color: red\\9; color: blue");
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].decl, PropertyDeclaration::Color(Color::Rgba(Rgba { r: 0, g: 0, b: 255, a: 255 })));
}

#[test]
fn unknown_property_is_ignored() {
    assert!(decls("-webkit-tap-highlight-color: red; foo: bar").is_empty());
}

#[test]
fn font_shorthand() {
    let got: Vec<_> = decls("font: italic bold 12px/1.5 Arial, sans-serif").into_iter().map(|d| d.decl).collect();
    assert!(got.contains(&PropertyDeclaration::FontStyle(FontStyle::Italic)));
    assert!(got.contains(&PropertyDeclaration::FontWeight(FontWeight::Absolute(700))));
    assert!(got.contains(&PropertyDeclaration::FontSize(FontSize::Lp(px(12.0)))));
    assert!(got.contains(&PropertyDeclaration::LineHeight(LineHeight::Number(1.5))));
    assert!(got.contains(&PropertyDeclaration::FontFamily(
        vec![FontFamily::Named("Arial".into()), FontFamily::Generic(GenericFamily::SansSerif)].into()
    )));
}

#[test]
fn font_shorthand_with_the_size_after_italic() {
    // The size is not the angle of `oblique`.
    for (css, style, size) in [
        ("font: italic 12px Arial", FontStyle::Italic, 12.0),
        ("font: oblique 10deg 12px Arial", FontStyle::Italic, 12.0),
        ("font: small-caps 14px Arial", FontStyle::Normal, 14.0),
    ] {
        let got: Vec<_> = decls(css).into_iter().map(|d| d.decl).collect();
        assert!(got.contains(&PropertyDeclaration::FontStyle(style)), "{css}: {got:?}");
        assert!(got.contains(&PropertyDeclaration::FontSize(FontSize::Lp(px(size)))), "{css}: {got:?}");
        let caps = if css.contains("small-caps") { FontVariantCaps::SmallCaps } else { FontVariantCaps::Normal };
        assert!(got.contains(&PropertyDeclaration::FontVariantCaps(caps)), "{css}: {got:?}");
    }
}

#[test]
fn display_two_value_syntax() {
    assert_eq!(decls("display: inline flow-root")[0].decl, PropertyDeclaration::Display(Display::InlineBlock));
    assert_eq!(decls("display: block flex")[0].decl, PropertyDeclaration::Display(Display::Flex));
    assert_eq!(decls("display: list-item")[0].decl, PropertyDeclaration::Display(Display::ListItem));
}

#[test]
fn content_strings_and_attr() {
    assert_eq!(
        decls("content: \"»\" attr(title)")[0].decl,
        PropertyDeclaration::Content(Content::Items(
            vec![ContentItem::Text("»".into()), ContentItem::Attr(nexus_dom::LocalName::from("title"))].into()
        ))
    );
    assert_eq!(
        decls("content: url(a.png) / \"alt\"")[0].decl,
        PropertyDeclaration::Content(Content::Items(vec![ContentItem::Image("a.png".into())].into()))
    );
}

#[test]
fn background_keeps_only_color() {
    assert_eq!(
        decls("background: url(x.png) no-repeat #fff")[0].decl,
        PropertyDeclaration::BackgroundColor(Color::Rgba(Rgba { r: 255, g: 255, b: 255, a: 255 }))
    );
    assert_eq!(decls("background: none")[0].decl, PropertyDeclaration::BackgroundColor(Color::Rgba(Rgba::TRANSPARENT)));
}

#[test]
fn longhand_metadata() {
    assert_eq!(LonghandId::from_name("Margin-Top"), Some(LonghandId::MarginTop));
    assert_eq!(LonghandId::MarginTop.name(), "margin-top");
    assert!(LonghandId::Color.inherited());
    assert!(!LonghandId::Display.inherited());
}

fn corners(css: &str) -> Vec<[LengthPercentage; 2]> {
    decls(css)
        .into_iter()
        .map(|d| match d.decl {
            PropertyDeclaration::BorderTopLeftRadius(v)
            | PropertyDeclaration::BorderTopRightRadius(v)
            | PropertyDeclaration::BorderBottomRightRadius(v)
            | PropertyDeclaration::BorderBottomLeftRadius(v) => v,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn border_radius_shorthand_takes_one_value_per_corner() {
    let round = |v: [f32; 4]| v.map(|v| [px(v), px(v)]);
    assert_eq!(corners("border-radius: 10px 20px"), round([10.0, 20.0, 10.0, 20.0]));
    assert_eq!(corners("border-radius: 4px 0 0 4px"), round([4.0, 0.0, 0.0, 4.0]));
    assert_eq!(corners("border-radius: 8px 8px 0 0"), round([8.0, 8.0, 0.0, 0.0]));
    assert_eq!(corners("border-radius: 50%"), [const { [const { LengthPercentage::Percent(50.0) }; 2] }; 4]);
}

#[test]
fn corners_can_be_elliptical() {
    let of = |h: [f32; 4], v: [f32; 4]| std::array::from_fn::<_, 4, _>(|i| [px(h[i]), px(v[i])]);
    assert_eq!(corners("border-radius: 1px 2px 3px 4px / 5px"), of([1.0, 2.0, 3.0, 4.0], [5.0; 4]));
    assert_eq!(corners("border-radius: 9px/1px 2px 3px"), of([9.0; 4], [1.0, 2.0, 3.0, 2.0]));
    assert_eq!(corners("border-top-right-radius: 7px 8px"), [[px(7.0), px(8.0)]]);
    for bad in ["1px /", "/ 1px", "1px / 2px / 3px", "1px 2px 3px 4px 5px", "1px / -2px"] {
        assert!(corners(&format!("border-radius: {bad}")).is_empty(), "{bad}");
    }
}

fn background_color(css: &str) -> Color {
    let d = decls(css);
    assert_eq!(d.len(), 5, "{css}: {d:?}");
    match &d[0] {
        Declaration { decl: PropertyDeclaration::BackgroundColor(c), .. } => *c,
        other => panic!("{css}: {other:?}"),
    }
}

#[test]
fn background_shorthand_rejects_garbage() {
    let white = Color::Rgba(Rgba { r: 255, g: 255, b: 255, a: 255 });
    let none = Color::Rgba(Rgba::TRANSPARENT);
    assert!(decls("background: foo bar").is_empty());
    assert!(decls("background: red\\9").is_empty());
    assert!(decls("background: 12 monkeys").is_empty());
    assert!(decls("background: red, url(a.png)").is_empty(), "color only in the last layer");
    assert_eq!(background_color("background: url(a.png) no-repeat center / cover, #fff"), white);
    assert_eq!(background_color("background: linear-gradient(to right, red, blue) 0 0 / 100% 2px no-repeat"), none);
    assert_eq!(background_color(r#"background: #fff url("x.png") repeat-x 50% 0"#), white);
    assert_eq!(background_color("background: none"), none);
    assert_eq!(
        background_color("background: transparent url(a.svg) no-repeat scroll left top / 10px calc(1em + 2px) padding-box border-box"),
        none
    );
    assert_eq!(background_color("background: -webkit-gradient(linear, left top, left bottom, from(#fff), to(#000))"), none);
}

fn decoration(css: &str) -> u8 {
    decls(css)
        .into_iter()
        .find_map(|d| match d.decl {
            PropertyDeclaration::TextDecorationLine(b) => Some(b),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{css}: no line"))
}

#[test]
fn text_decoration_shorthand_rejects_garbage() {
    use text_decoration::*;
    assert!(decls("text-decoration: frob").is_empty());
    assert!(decls("text-decoration: underline 12").is_empty());
    assert_eq!(decoration("text-decoration: underline dotted red"), UNDERLINE);
    assert_eq!(decoration("text-decoration: none"), 0);
    assert_eq!(decoration("text-decoration: 2px wavy underline overline"), UNDERLINE | OVERLINE);
    assert_eq!(decoration("text-decoration: line-through #f00 from-font"), LINE_THROUGH);
}

fn only(css: &str) -> PropertyDeclaration {
    let d = decls(css);
    assert_eq!(d.len(), 1, "{css}");
    d[0].decl.clone()
}

fn pct(v: f32) -> BgPos {
    BgPos { offset: LengthPercentage::Percent(v), far: false }
}

fn pos(x: BgPos, y: BgPos) -> PropertyDeclaration {
    PropertyDeclaration::BackgroundPosition(vec![[x, y]])
}

#[test]
fn background_image_layers() {
    let want: Arc<[Option<Arc<str>>]> = vec![Some("a.png".into()), Some("\0linear-gradient(red,blue)".into()), None, Some("b c.png".into())].into();
    assert_eq!(
        only("background-image: url(a.png), linear-gradient(red,blue), none, url(\"b c.png\")"),
        PropertyDeclaration::BackgroundImage(want)
    );
    assert!(decls("background-image: url(a.png) red").is_empty());
    assert!(decls("background-image: foo(1)").is_empty());
}

#[test]
fn background_position_forms() {
    assert_eq!(only("background-position: center"), pos(pct(50.0), pct(50.0)));
    assert_eq!(only("background-position: right bottom"), pos(pct(100.0), pct(100.0)));
    assert_eq!(only("background-position: top"), pos(pct(50.0), pct(0.0)));
    assert_eq!(only("background-position: top left"), pos(pct(0.0), pct(0.0)));
    assert_eq!(
        only("background-position: 10px 20%"),
        pos(BgPos { offset: px(10.0), far: false }, pct(20.0))
    );
    assert_eq!(
        only("background-position: right 10px top 5px"),
        pos(BgPos { offset: px(10.0), far: true }, BgPos { offset: px(5.0), far: false })
    );
    assert_eq!(
        only("background-position: left 10px top"),
        pos(BgPos { offset: px(10.0), far: false }, pct(0.0))
    );
    assert!(decls("background-position: left right").is_empty());
    assert!(decls("background-position: top 10px").is_empty());
    assert!(decls("background-position: 10px left").is_empty());
}

#[test]
fn background_size_forms() {
    let size = |css: &str| only(css);
    assert_eq!(size("background-size: cover"), PropertyDeclaration::BackgroundSize(vec![BgSize::Cover]));
    assert_eq!(size("background-size: contain"), PropertyDeclaration::BackgroundSize(vec![BgSize::Contain]));
    assert_eq!(size("background-size: auto"), PropertyDeclaration::BackgroundSize(vec![BgSize::Explicit(None, None)]));
    assert_eq!(
        size("background-size: 50%"),
        PropertyDeclaration::BackgroundSize(vec![BgSize::Explicit(Some(LengthPercentage::Percent(50.0)), None)])
    );
    assert_eq!(
        size("background-size: 10px auto, cover"),
        PropertyDeclaration::BackgroundSize(vec![BgSize::Explicit(Some(px(10.0)), None), BgSize::Cover])
    );
    assert!(decls("background-size: -1px").is_empty());
}

#[test]
fn background_repeat_forms() {
    let rep = |css: &str| match only(css) {
        PropertyDeclaration::BackgroundRepeat(v) => v,
        other => panic!("{other:?}"),
    };
    assert_eq!(rep("background-repeat: repeat-x"), vec![[true, false]]);
    assert_eq!(rep("background-repeat: repeat-y"), vec![[false, true]]);
    assert_eq!(rep("background-repeat: no-repeat"), vec![[false, false]]);
    assert_eq!(rep("background-repeat: space round"), vec![[true, true]]);
    assert_eq!(rep("background-repeat: repeat no-repeat, repeat"), vec![[true, false], [true, true]]);
    assert!(decls("background-repeat: repeat-x repeat").is_empty());
}

#[test]
fn object_fit_and_position_parse() {
    assert_eq!(only("object-fit: scale-down"), PropertyDeclaration::ObjectFit(ObjectFit::ScaleDown));
    assert_eq!(only("object-position: left top"), PropertyDeclaration::ObjectPosition([pct(0.0), pct(0.0)]));
    assert!(decls("object-position: 1px, 2px").is_empty());
}

fn bg_list(css: &str) -> (Color, Vec<Option<Arc<str>>>, Vec<[BgPos; 2]>, Vec<BgSize>, Vec<[bool; 2]>) {
    use PropertyDeclaration as P;
    match decls(css).into_iter().map(|d| d.decl).collect::<Vec<_>>().as_slice() {
        [P::BackgroundColor(c), P::BackgroundImage(i), P::BackgroundPosition(p), P::BackgroundSize(s), P::BackgroundRepeat(r)] => {
            (*c, i.to_vec(), p.clone(), s.clone(), r.clone())
        }
        other => panic!("{css}: {other:?}"),
    }
}

#[test]
fn background_shorthand_layers() {
    // The brief called this one invalid, but the color sits in the last layer, so it is valid.
    let (c, _, pos, size, _) = bg_list("background: url(a.png) no-repeat right 4px top / 10px 20px, #fff url(b.png)");
    assert_eq!(c, Color::Rgba(Rgba { r: 255, g: 255, b: 255, a: 255 }));
    assert_eq!(pos[0], [BgPos { offset: px(4.0), far: true }, pct(0.0)]);
    assert_eq!(size[0], BgSize::Explicit(Some(px(10.0)), Some(px(20.0))));
    assert!(decls("background: #fff url(a.png), url(b.png)").is_empty(), "color only in the last layer");
    let (c, img, pos, size, rep) = bg_list("background: url(a.png) no-repeat center / cover, url(b.png) red");
    assert_eq!(c, Color::Rgba(Rgba { r: 255, g: 0, b: 0, a: 255 }));
    assert_eq!(img, vec![Some(Arc::from("a.png")), Some(Arc::from("b.png"))]);
    assert_eq!(rep, vec![[false, false], [true, true]]);
    assert_eq!(size, vec![BgSize::Cover, BgSize::Explicit(None, None)]);
    assert_eq!(pos, vec![[pct(50.0), pct(50.0)], [pct(0.0), pct(0.0)]]);
}

#[test]
fn background_shorthand_resets() {
    let (c, img, pos, size, rep) = bg_list("background: red");
    assert_eq!(c, Color::Rgba(Rgba { r: 255, g: 0, b: 0, a: 255 }));
    assert_eq!(img, vec![None]);
    assert_eq!(pos, vec![[pct(0.0), pct(0.0)]]);
    assert_eq!(size, vec![BgSize::Explicit(None, None)]);
    assert_eq!(rep, vec![[true, true]]);
    let (_, img, pos, size, _) = bg_list("background: url(a.png) 10px 20% / 5px, scroll border-box");
    assert_eq!(img, vec![Some(Arc::from("a.png")), None]);
    assert_eq!(pos[0], [BgPos { offset: px(10.0), far: false }, pct(20.0)]);
    assert_eq!(size[0], BgSize::Explicit(Some(px(5.0)), None));
}

#[test]
fn background_keeps_rejecting_hacks() {
    assert!(decls("background: red\\9").is_empty());
    assert!(decls("background: url(a.png) url(b.png)").is_empty());
    assert!(decls("background: / 10px").is_empty());
    assert!(decls("background: url(a.png),").is_empty());
}

#[test]
fn text_decoration_shorthand_sets_line_style_color_and_thickness() {
    let d: Vec<_> = decls("text-decoration: underline wavy red 2px").into_iter().map(|x| x.decl).collect();
    assert!(d.contains(&PropertyDeclaration::TextDecorationLine(text_decoration::UNDERLINE)));
    assert!(d.contains(&PropertyDeclaration::TextDecorationStyle(TextDecorationStyle::Wavy)));
    assert!(d.contains(&PropertyDeclaration::TextDecorationColor(Color::Rgba(Rgba { r: 255, g: 0, b: 0, a: 255 }))));
    assert!(d.contains(&PropertyDeclaration::TextDecorationThickness(TextDecorationThickness::Lp(px(2.0)))));
    // `none` clears the line and still resets the other parts.
    let d: Vec<_> = decls("text-decoration: none").into_iter().map(|x| x.decl).collect();
    assert!(d.contains(&PropertyDeclaration::TextDecorationLine(0)));
    assert!(d.contains(&PropertyDeclaration::TextDecorationStyle(TextDecorationStyle::Solid)));
    assert!(d.contains(&PropertyDeclaration::TextDecorationColor(Color::CurrentColor)));
    assert!(d.contains(&PropertyDeclaration::TextDecorationThickness(TextDecorationThickness::Auto)));
}

#[test]
fn columns_shorthand_sets_count_and_width() {
    assert_eq!(
        decls("columns: 2 100px").into_iter().map(|d| d.decl).collect::<Vec<_>>(),
        [PropertyDeclaration::ColumnCount(2), PropertyDeclaration::ColumnWidth(Some(Length::Px(100.0)))]
    );
    assert_eq!(
        decls("columns: 3").into_iter().map(|d| d.decl).collect::<Vec<_>>(),
        [PropertyDeclaration::ColumnCount(3), PropertyDeclaration::ColumnWidth(None)]
    );
    assert_eq!(
        decls("columns: 8em").into_iter().map(|d| d.decl).collect::<Vec<_>>(),
        [PropertyDeclaration::ColumnCount(0), PropertyDeclaration::ColumnWidth(Some(Length::Em(8.0)))]
    );
    assert_eq!(
        decls("columns: auto").into_iter().map(|d| d.decl).collect::<Vec<_>>(),
        [PropertyDeclaration::ColumnCount(0), PropertyDeclaration::ColumnWidth(None)]
    );
    assert!(decls("columns: -5px").is_empty());
}

#[test]
fn counter_properties_and_counter_content() {
    assert_eq!(
        only("counter-reset: item 3 section"),
        PropertyDeclaration::CounterReset(vec![(Arc::from("item"), 3), (Arc::from("section"), 0)])
    );
    assert_eq!(
        only("counter-increment: item"),
        PropertyDeclaration::CounterIncrement(vec![(Arc::from("item"), 1)])
    );
    assert_eq!(only("counter-reset: none"), PropertyDeclaration::CounterReset(Vec::new()));
    assert_eq!(
        only("content: counter(item, lower-roman)"),
        PropertyDeclaration::Content(Content::Items(
            vec![ContentItem::Counter(Arc::from("item"), CounterStyle::LowerRoman)].into()
        ))
    );
    assert!(decls("content: counter(item, fancy)").is_empty());
}

#[test]
fn word_wrap_is_an_alias_of_overflow_wrap() {
    assert_eq!(only("word-wrap: break-word"), PropertyDeclaration::OverflowWrap(OverflowWrap::BreakWord));
}

#[test]
fn newer_keywords_are_known() {
    let one = |css: &str| decls(css).into_iter().map(|d| d.decl).next();
    assert_eq!(one("align-items: safe center"), one("align-items: center"));
    assert_eq!(one("align-items: first baseline"), one("align-items: baseline"));
    assert_eq!(one("justify-items: legacy"), one("justify-items: normal"));
    assert_eq!(one("appearance: textfield"), one("appearance: auto"));
    assert_eq!(one("transform: scale(50%)"), one("transform: scale(.5)"));
    assert_eq!(one("width: 10cqw"), one("width: 10vw"));
    assert_eq!(decls("gap: normal").len(), 2);
    assert_eq!(decls("transition: height 1s allow-discrete").len(), 4);
    assert_eq!(one("transition-timing-function: linear(0, .5 20%, 1)"), one("transition-timing-function: ease"));
    assert!(one("word-break: break-word").is_some() && one("aspect-ratio: auto 1 / 2").is_some());
    for bad in ["align-items: safe", "align-items: first center center", "width: 1px 2px", "transform: rotate(50%)"] {
        assert_eq!(one(bad), None, "{bad}");
    }
}

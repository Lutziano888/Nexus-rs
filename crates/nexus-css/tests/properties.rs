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
    let d = decls("color: oklch(1 2 3); width: -10px; height: 5px");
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
    assert!(decls("content: url(a.png)").is_empty());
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

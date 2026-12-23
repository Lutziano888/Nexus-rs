use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

const RED: Rgba = Rgba { r: 255, g: 0, b: 0, a: 255 };
const BLUE: Rgba = Rgba { r: 0, g: 0, b: 255, a: 255 };
const GREEN: Rgba = Rgba { r: 0, g: 128, b: 0, a: 255 };

fn style(html: &str, css: &str) -> (Document, StyleMap) {
    let doc = parse_html(html);
    let sheet = parse_stylesheet(css, Origin::Author);
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    (doc, map)
}

fn id(d: &Document, id: &str) -> NodeId {
    d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id)).expect("element with id")
}

fn s<'a>(d: &Document, m: &'a StyleMap, el: &str) -> &'a ComputedStyle {
    m.get(id(d, el)).expect("styled element")
}

#[test]
fn specificity_beats_order() {
    let (d, m) = style("<p id=t>", "#t{color:red} p{color:blue}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn later_wins_on_equal_specificity() {
    let (d, m) = style("<p id=t>", "p{color:red} p{color:blue}");
    assert_eq!(s(&d, &m, "t").inherited.color, BLUE);
}

#[test]
fn inline_style_beats_id_and_important_beats_inline() {
    let (d, m) = style(r#"<p id=t style="color:blue">"#, "#t{color:red}");
    assert_eq!(s(&d, &m, "t").inherited.color, BLUE);
    let (d, m) = style(r#"<p id=t style="color:blue">"#, "#t{color:red!important}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn invalid_later_declaration_keeps_earlier() {
    let (d, m) = style("<p id=t>", "p{color:red; color: rgb(1 2, 3)}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn inheritance() {
    let (d, m) = style(r#"<div id=a style="color:red;margin:5px"><p id=t></p></div>"#, "");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
    assert_eq!(s(&d, &m, "t").reset.margin[0], SizeC::Lp(LP::ZERO));
    assert_eq!(s(&d, &m, "a").reset.margin[0], SizeC::Lp(LP::px(5.0)));
}

#[test]
fn inherit_keyword_on_reset_property() {
    let (d, m) = style(r#"<div style="margin:5px"><p id=t></p></div>"#, "p{margin:inherit}");
    assert_eq!(s(&d, &m, "t").reset.margin[3], SizeC::Lp(LP::px(5.0)));
}

#[test]
fn initial_and_unset() {
    let (d, m) = style(r#"<div style="color:red"><p id=a></p><p id=b></p></div>"#, "#a{color:initial} #b{color:unset}");
    assert_eq!(s(&d, &m, "a").inherited.color, Rgba::BLACK);
    assert_eq!(s(&d, &m, "b").inherited.color, RED);
}

#[test]
fn em_rem_percent_vw() {
    let (d, m) = style(
        "<div><p id=t></p></div>",
        "html{font-size:10px} div{font-size:20px} p{font-size:2em;padding-left:1em;padding-right:2rem;margin-left:10vw;width:50%}",
    );
    let t = s(&d, &m, "t");
    assert_eq!(t.inherited.font_size, F32(40.0));
    assert_eq!(t.reset.padding[3], LP::px(40.0));
    assert_eq!(t.reset.padding[1], LP::px(20.0));
    assert_eq!(t.reset.margin[3], SizeC::Lp(LP::px(128.0)));
    assert_eq!(t.reset.width, SizeC::Lp(LP { px: F32(0.0), pct: F32(50.0) }));
}

#[test]
fn font_size_keywords_and_percent() {
    let (d, m) = style("<div><p id=a></p><p id=b></p><p id=c></p></div>", "div{font-size:20px} #a{font-size:small} #b{font-size:150%} #c{font-size:larger}");
    assert_eq!(s(&d, &m, "a").inherited.font_size, F32(13.0));
    assert_eq!(s(&d, &m, "b").inherited.font_size, F32(30.0));
    assert_eq!(s(&d, &m, "c").inherited.font_size, F32(24.0));
}

#[test]
fn font_weight_bolder() {
    let (d, m) = style("<div><p id=a></p></div><b><p id=b></p></b>", "b{font-weight:700} p{font-weight:bolder}");
    assert_eq!(s(&d, &m, "a").inherited.font_weight, 700);
    assert_eq!(s(&d, &m, "b").inherited.font_weight, 900);
}

#[test]
fn line_height_number_is_inherited_as_number() {
    let (d, m) = style("<div><p id=t></p></div>", "div{font-size:10px;line-height:2} p{font-size:20px}");
    assert_eq!(s(&d, &m, "t").inherited.line_height, LineHeightC::Number(F32(2.0)));
    let (d, m) = style("<div><p id=t></p></div>", "div{font-size:10px;line-height:2em} p{font-size:20px}");
    assert_eq!(s(&d, &m, "t").inherited.line_height, LineHeightC::Px(F32(20.0)));
}

#[test]
fn monospace_medium_is_13px() {
    let (d, m) = style("<pre id=a></pre><pre id=b></pre><pre id=c></pre>", "pre{font-family:monospace} #b{font-size:16px} #c{font-family:Consolas,monospace}");
    assert_eq!(s(&d, &m, "a").inherited.font_size, F32(13.0));
    assert_eq!(s(&d, &m, "b").inherited.font_size, F32(16.0));
    assert_eq!(s(&d, &m, "c").inherited.font_size, F32(16.0));
}

#[test]
fn var_basic_fallback_and_missing() {
    let (d, m) = style(
        "<p id=a></p><p id=b></p><p id=c></p>",
        ":root{--c:red} body{color:green} #a{color:var(--c)} #b{color:var(--x, blue)} #c{color:var(--missing)}",
    );
    assert_eq!(s(&d, &m, "a").inherited.color, RED);
    assert_eq!(s(&d, &m, "b").inherited.color, BLUE);
    assert_eq!(s(&d, &m, "c").inherited.color, GREEN);
}

#[test]
fn var_inside_calc_and_nested_fallback() {
    let (d, m) = style("<p id=t></p>", ":root{--w: 10px} p{width: calc(var(--w) * 3); margin-left: var(--a, var(--w))}");
    assert_eq!(s(&d, &m, "t").reset.width, SizeC::Lp(LP::px(30.0)));
    assert_eq!(s(&d, &m, "t").reset.margin[3], SizeC::Lp(LP::px(10.0)));
}

#[test]
fn var_cycle_uses_fallback() {
    let (d, m) = style("<p id=t></p>", ":root{--a:var(--b);--b:var(--a)} p{color:var(--a, green)}");
    assert_eq!(s(&d, &m, "t").inherited.color, GREEN);
}

#[test]
fn var_in_shorthand() {
    let (d, m) = style("<p id=t></p>", ":root{--m: 1px 2px} p{margin:var(--m)}");
    assert_eq!(s(&d, &m, "t").reset.margin[1], SizeC::Lp(LP::px(2.0)));
    assert_eq!(s(&d, &m, "t").reset.margin[2], SizeC::Lp(LP::px(1.0)));
}

#[test]
fn var_explosion_is_capped() {
    let mut css = String::from(":root{--l0: xxxxxxxxxxxxxxxx;");
    for i in 1..30 {
        css += &format!("--l{i}: var(--l{}) var(--l{});", i - 1, i - 1);
    }
    css += "} p{color: var(--l29, red)}";
    let start = std::time::Instant::now();
    let (d, m) = style("<p id=t>", &css);
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
    assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
}

#[test]
fn display_none_subtree_has_no_styles() {
    let (d, m) = style(r#"<div id=a style="display:none"><p id=t></p></div>"#, "");
    assert!(m.get(id(&d, "a")).is_some());
    assert!(m.get(id(&d, "t")).is_none());
}

#[test]
fn float_blockifies() {
    let (d, m) = style("<span id=t></span><span id=u></span>", "#t{float:left} #u{position:absolute;display:inline-flex}");
    assert_eq!(s(&d, &m, "t").reset.display, Display::Block);
    assert_eq!(s(&d, &m, "u").reset.display, Display::Flex);
}

#[test]
fn root_is_blockified() {
    let (d, m) = style("<html id=t>", "");
    assert_eq!(s(&d, &m, "t").reset.display, Display::Block);
}

#[test]
fn border_width_zero_without_style_and_currentcolor() {
    let (d, m) = style("<p id=a></p><p id=b></p>", "#a{border-width:4px} #b{color:red;border:2px solid}");
    assert_eq!(s(&d, &m, "a").reset.border_width[0], F32(0.0));
    assert_eq!(s(&d, &m, "b").reset.border_width[2], F32(2.0));
    assert_eq!(s(&d, &m, "b").border_color(2), RED);
}

#[test]
fn unstyled_elements_have_no_border_width() {
    // No rule applies to either element: they share the initial style, whose border style
    // is none, so its computed border width is 0 too.
    let (d, m) = style("<div id=a><span id=b></span></div>", "");
    assert_eq!(s(&d, &m, "a").reset.border_width, [F32(0.0); 4]);
    assert_eq!(s(&d, &m, "b").reset.border_width, [F32(0.0); 4]);
    let (d, m) = style("<p id=c></p>", "#c{border-style:solid}");
    assert_eq!(s(&d, &m, "c").reset.border_width, [F32(3.0); 4], "medium");
}

#[test]
fn media_rules_respect_device() {
    let (d, m) = style("<p id=t>", "@media (min-width:1000px){p{color:red}} @media (min-width:2000px){p{color:blue}}");
    assert_eq!(s(&d, &m, "t").inherited.color, RED);
}

#[test]
fn quotes_feed_open_and_close_quote() {
    let texts = |c: &ContentC| match c {
        ContentC::Items(v) => v.iter().map(part_text).collect::<Vec<_>>(),
        _ => panic!("expected items"),
    };
    let (d, m) = style(
        r#"<q id=t></q>"#,
        r#"q{quotes:'«' '»'} q::before{content:open-quote} q::after{content:close-quote}"#,
    );
    let t = id(&d, "t");
    assert_eq!(texts(&m.before(t).unwrap().reset.content), ["«"]);
    assert_eq!(texts(&m.after(t).unwrap().reset.content), ["»"]);
    // `quotes: none` draws no quote marks (an empty string).
    let (d, m) = style(r#"<q id=t></q>"#, r#"q{quotes:none} q::before{content:open-quote}"#);
    let t = id(&d, "t");
    assert_eq!(texts(&m.before(t).unwrap().reset.content), [""]);
}

#[test]
fn font_variants_map_to_open_type_features() {
    let (d, m) = style(
        r#"<p id=t></p>"#,
        r#"p{font-variant:small-caps;font-variant-numeric:tabular-nums;font-feature-settings:'liga' 0}"#,
    );
    let t = s(&d, &m, "t");
    assert_eq!(t.inherited.font_variant_caps, FontVariantCaps::SmallCaps);
    assert_eq!(t.inherited.font_variant_numeric.proportional, -1);
    let (f, n) = font_features(&t.inherited);
    let pairs: Vec<(u32, u32)> = (0..usize::from(n)).map(|i| (f[2 * i], f[2 * i + 1])).collect();
    let tag = |b: &[u8; 4]| u32::from_be_bytes(*b);
    assert!(pairs.contains(&(tag(b"smcp"), 1)));
    assert!(pairs.contains(&(tag(b"tnum"), 1)));
    assert!(pairs.contains(&(tag(b"liga"), 0)));
    // `font-feature-settings` replaces the value the variant property gave the same tag.
    let (d, m) = style(
        r#"<p id=t></p>"#,
        r#"p{font-variant-ligatures:common-ligatures;font-feature-settings:'liga' 0}"#,
    );
    let (f, n) = font_features(&s(&d, &m, "t").inherited);
    let pairs: Vec<(u32, u32)> = (0..usize::from(n)).map(|i| (f[2 * i], f[2 * i + 1])).collect();
    assert!(pairs.contains(&(tag(b"liga"), 0)));
    assert!(!pairs.contains(&(tag(b"liga"), 1)));
    assert!(pairs.contains(&(tag(b"clig"), 1)));
}

#[test]
fn counters_number_consecutive_items() {
    let texts = |c: &ContentC| match c {
        ContentC::Items(v) => v.iter().map(part_text).collect::<Vec<_>>(),
        _ => panic!("expected items"),
    };
    let (d, m) = style(
        r#"<ol id=l><li id=a></li><li id=b></li></ol>"#,
        r#"ol{counter-reset:item} li{counter-increment:item} li::before{content:counter(item) ". "}"#,
    );
    assert_eq!(texts(&m.before(id(&d, "a")).unwrap().reset.content), ["1", ". "]);
    assert_eq!(texts(&m.before(id(&d, "b")).unwrap().reset.content), ["2", ". "]);
}

#[test]
fn counter_styles_and_counter_set() {
    let texts = |c: &ContentC| match c {
        ContentC::Items(v) => v.iter().map(part_text).collect::<Vec<_>>(),
        _ => panic!("expected items"),
    };
    let (d, m) = style(
        r#"<p id=t></p>"#,
        r#"p{counter-reset:n 1;counter-increment:n 2;counter-set:n 9} p::before{content:counter(n,lower-roman)}"#,
    );
    assert_eq!(texts(&m.before(id(&d, "t")).unwrap().reset.content), ["ix"]);
    let (d, m) = style(
        r#"<p id=t></p>"#,
        r#"p{counter-reset:n;counter-increment:n} p::before{content:counter(n,upper-alpha)}"#,
    );
    assert_eq!(texts(&m.before(id(&d, "t")).unwrap().reset.content), ["A"]);
}

#[test]
fn before_after_only_with_content() {
    let (d, m) = style(r#"<p id=t title="T"></p>"#, r#"p::before{content:"»" attr(title)} p::after{color:red}"#);
    let t = id(&d, "t");
    let before = m.before(t).expect("before style");
    assert_eq!(before.reset.content, ContentC::Items(vec![nexus_css::ContentPart::Text("»".into()), nexus_css::ContentPart::Text("T".into())].into()));
    assert!(m.after(t).is_none());
}

#[test]
fn identical_styles_are_shared() {
    let html = "<p>x</p>".repeat(1000);
    let (_d, m) = style(&html, "p{margin:1em}");
    let (inh, reset) = m.distinct();
    assert!(reset <= 3, "reset styles: {reset}");
    assert!(inh <= 3, "inherited styles: {inh}");
}

#[test]
fn summary_format() {
    let (d, m) = style(r#"<p id=t style="margin:1px 2px;width:calc(50% + 3px);color:#ff0000">"#, "");
    assert_eq!(
        s(&d, &m, "t").summary(),
        "display=inline position=static float=none width=calc(3px+50%) height=auto margin=1px 2px 1px 2px padding=0px 0px 0px 0px font-size=16px font-weight=400 color=#ff0000ff background=#00000000"
    );
}

#[test]
fn deep_dom_does_not_overflow() {
    let html = "<div>".repeat(5000);
    let n = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let d = parse_html(&html);
            let m = compute_styles(&d, &[], &Device::DESKTOP);
            m.distinct().1
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(n >= 1);
}

fn distinct_custom_maps(d: &Document, m: &StyleMap) -> usize {
    let mut set = std::collections::HashSet::new();
    for n in d.descendants(d.root()) {
        if let Some(c) = m.get(n).and_then(|s| s.custom.as_ref()) {
            set.insert(std::sync::Arc::as_ptr(c));
        }
    }
    set.len()
}

#[test]
fn custom_props_declared_on_every_element_share_one_map() {
    // Like MDN's `:root *{--x: var(--y, …)}` polyfill or Tailwind's `*{--tw-…}`.
    let mut css = String::from("*{--a0:xxxxxxxxxxxxxxxx;");
    for i in 1..=10 {
        css += &format!("--a{i}:var(--a{p}) var(--a{p});", p = i - 1);
    }
    for i in 0..50 {
        css += &format!("--c{i}:var(--a10);");
    }
    css += "}";
    let (d, m) = style(&"<i>x</i>".repeat(200), &css);
    assert_eq!(distinct_custom_maps(&d, &m), 1);
}

#[test]
fn var_substitution_has_a_page_budget() {
    // Every element substitutes a different 34 KB value; total work and memory stay bounded.
    let mut css = String::from(":root{--a0:xxxxxxxxxxxxxxxx;");
    for i in 1..=11 {
        css += &format!("--a{i}:var(--a{p}) var(--a{p});", p = i - 1);
    }
    css += "}";
    let html: String = (0..2000).map(|i| format!(r#"<p style="--v: var(--a11) {i}"></p>"#)).collect();
    let (d, m) = style(&html, &css);
    // Retained value text; a value shared by many maps is one allocation and counts once.
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0;
    for n in d.descendants(d.root()) {
        if let Some(c) = m.get(n).and_then(|s| s.custom.as_ref()) {
            for v in c.values() {
                if seen.insert(std::sync::Arc::as_ptr(v) as *const u8) {
                    bytes += v.len();
                }
            }
        }
    }
    assert!(bytes < 24 << 20, "{} MiB of custom property values retained", bytes >> 20);
}

#[test]
fn custom_props_set_on_many_elements_do_not_copy_inherited_ones() {
    // A design-system-sized :root plus an inline custom property on every element.
    let mut css = String::from(":root{");
    for i in 0..2000 {
        css += &format!("--c{i}: {i}px;");
    }
    css += "} p{width:var(--i)}";
    let html: String = (0..2000).map(|i| format!(r#"<p style="--i: {i}px"></p>"#)).collect();
    let (d, m) = style(&html, &css);
    let last = d.descendants(d.root()).filter(|&n| d.local_name(n) == Some("p")).last().unwrap();
    let p = m.get(last).unwrap();
    assert_eq!(p.reset.width, SizeC::Lp(LP::px(1999.0)));
    assert_eq!(p.custom.as_ref().unwrap().get("--c1999").map(|v| &**v), Some("1999px"));
    assert!(m.custom_entries() < 10_000, "{} entries stored", m.custom_entries());
}

#[test]
fn maps_with_many_own_changes_are_flattened_once() {
    // body changes 100 properties on top of :root; 50 children each change a few more.
    let mut css = String::from(":root{--r: 1px} body{");
    for i in 0..100 {
        css += &format!("--b{i}: {i}px;");
    }
    css += "} p{--b5: initial; width: var(--b7)} p:last-child{height: var(--b5, var(--r))}";
    let html: String = (0..50).map(|i| format!(r#"<p style="--i: {i}"></p>"#)).collect();
    let (d, m) = style(&format!("<body>{html}"), &css);
    let last = d.descendants(d.root()).filter(|&n| d.local_name(n) == Some("p")).last().unwrap();
    let p = m.get(last).unwrap();
    let c = p.custom.as_ref().unwrap();
    assert_eq!(c.get("--r").map(|v| &**v), Some("1px"));
    assert_eq!(c.get("--b99").map(|v| &**v), Some("99px"));
    assert_eq!(c.get("--i").map(|v| &**v), Some("49"));
    assert!(c.get("--b5").is_none());
    assert_eq!(c.values().count(), 101);
    assert_eq!(p.reset.width, SizeC::Lp(LP::px(7.0)));
    assert_eq!(p.reset.height, SizeC::Lp(LP::px(1.0)));
    assert!(m.custom_entries() < 1000, "{} entries stored", m.custom_entries());
}

#[test]
fn deep_var_and_block_nesting_does_not_overflow_the_stack() {
    // 63 custom properties, each nesting 71 blocks around a reference to the previous one,
    // declared last-first so resolution recurses through all of them.
    let mut css = String::from(":root{");
    for i in (1..64).rev() {
        css += &format!("--v{i}: calc({}var(--v{}){});", "(".repeat(70), i - 1, ")".repeat(70));
    }
    css += "--v0: 1px; --w0: 2px; --w1: calc(var(--w0) * 2)} p{width:var(--v63)} div{width:var(--w1)}";
    // Declared first-first: each value resolves within the limit and is pasted verbatim into
    // the next, so the final text nests ~4500 blocks; parsing it must fail, not recurse.
    let mut up = String::from(":root{--x0: 1px;");
    for i in 1..64 {
        up += &format!("--x{i}: calc({}var(--x{}){});", "(".repeat(70), i - 1, ")".repeat(70));
    }
    up += "} p{width:var(--x63)}";
    let (t, u, x) = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let (d, m) = style("<p id=t></p><div id=u></div>", &css);
            let (d2, m2) = style("<p id=x></p>", &up);
            assert!(s(&d2, &m2, "x").custom.as_ref().unwrap().get("--x63").is_some_and(|v| v.len() > 8000));
            (s(&d, &m, "t").reset.width, s(&d, &m, "u").reset.width, s(&d2, &m2, "x").reset.width)
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(t, SizeC::Auto);
    assert_eq!(u, SizeC::Lp(LP::px(4.0)));
    assert_eq!(x, SizeC::Auto);
}

#[test]
fn structural_pseudos_on_many_siblings_are_fast() {
    let html = format!("<div>{}</div>", "<p></p>".repeat(20000));
    let css = "p:first-child{color:red} p:last-child{color:blue} p:nth-child(2n){margin-top:1px} p:nth-last-of-type(2){margin-left:2px}";
    let start = std::time::Instant::now();
    let (d, m) = style(&html, css);
    let elapsed = start.elapsed();
    let ps: Vec<NodeId> = d.descendants(d.root()).filter(|&n| d.local_name(n) == Some("p")).collect();
    assert_eq!(m.get(ps[0]).unwrap().inherited.color, RED);
    assert_eq!(m.get(ps[19999]).unwrap().inherited.color, BLUE);
    assert_eq!(m.get(ps[1]).unwrap().reset.margin[0], SizeC::Lp(LP::px(1.0)));
    assert_eq!(m.get(ps[2]).unwrap().reset.margin[0], SizeC::Lp(LP::ZERO));
    assert_eq!(m.get(ps[19998]).unwrap().reset.margin[3], SizeC::Lp(LP::px(2.0)));
    assert!(elapsed < std::time::Duration::from_secs(3), "{elapsed:?}");
}

#[test]
fn initial_border_color_is_currentcolor() {
    let (d, m) = style("<p id=t></p>", "p{color:red;border-style:solid;border-width:2px}");
    assert_eq!(s(&d, &m, "t").reset.border_color[0], Color::CurrentColor);
    assert_eq!(s(&d, &m, "t").border_color(0), RED);
    // `inherit` keeps the keyword, which then uses the child's own color.
    let (d, m) = style(r#"<div style="color:red;border:1px solid"><p id=t style="color:blue;border-color:inherit"></p></div>"#, "");
    assert_eq!(s(&d, &m, "t").border_color(1), BLUE);
}

#[test]
fn garbage_shorthand_values_keep_the_earlier_declaration() {
    let (d, m) = style("<p id=t></p>", "p{background:blue;background:red\\9;text-decoration:underline;text-decoration:frob}");
    assert_eq!(s(&d, &m, "t").reset.background_color, BLUE);
    assert_eq!(s(&d, &m, "t").reset.text_decoration_line, text_decoration::UNDERLINE);
}

fn translate_of(css: &str) -> [LP; 2] {
    let (d, m) = style("<p id=t></p>", &format!("p{{{css}}}"));
    s(&d, &m, "t").reset.translate
}

#[test]
fn transform_translate_computes_to_x_and_y() {
    let pct = |p: f32| LP { px: F32(0.0), pct: F32(p) };
    assert_eq!(translate_of("transform: translate(-50%)"), [pct(-50.0), LP::ZERO]);
    assert_eq!(translate_of("transform: translate(10px, 20%)"), [LP::px(10.0), pct(20.0)]);
    assert_eq!(translate_of("transform: translateX(5px) translateY(-50%)"), [LP::px(5.0), pct(-50.0)]);
    assert_eq!(translate_of("transform: translate3d(1px, 2px, 3px) translateZ(4px)"), [LP::px(1.0), LP::px(2.0)]);
    assert_eq!(translate_of("transform: translateZ(0)"), [LP::ZERO; 2]);
    assert_eq!(translate_of("transform: none"), [LP::ZERO; 2]);
    assert_eq!(translate_of("transform: translate(-50%,-50%) rotate(45deg)"), [LP::ZERO; 2]);
    assert_eq!(translate_of("transform: scale(2)"), [LP::ZERO; 2]);
    assert_eq!(translate_of("transform: translate(1px,2px,3px)"), [LP::ZERO; 2], "invalid is dropped");
}

fn transformed_of(css: &str) -> bool {
    let (d, m) = style("<p id=t></p>", &format!("p{{{css}}}"));
    s(&d, &m, "t").reset.transformed
}

#[test]
fn any_transform_but_none_is_transformed() {
    assert!(transformed_of("transform: translateZ(0)"));
    assert!(transformed_of("transform: rotate(1deg)"));
    assert!(transformed_of("transform: translate(1px) scale(2)"));
    assert!(!transformed_of("transform: none"));
    assert!(!transformed_of("color: red"));
    assert!(!transformed_of("transform: translate(1px,2px,3px)"), "invalid is dropped");
}

#[test]
fn transformed_is_not_inherited_but_follows_inherit() {
    let (d, m) = style("<div style=\"transform:rotate(1deg)\"><p id=t></p><p id=u style=\"transform:inherit\"></p></div>", "");
    assert!(!s(&d, &m, "t").reset.transformed);
    assert!(s(&d, &m, "u").reset.transformed);
}

#[test]
fn huge_translate_sums_saturate() {
    let t = translate_of("transform: translateX(-3e38px) translateX(-3e38px)");
    assert_eq!(t[0].px.0, f32::MIN);
}

fn lp(px: f32, pct: f32) -> LP {
    LP { px: F32(px), pct: F32(pct) }
}

#[test]
fn background_image_layers() {
    let (d, m) = style("<p id=t>", "#t{background-image:url(a.png),linear-gradient(red,blue),none,url('b c.png')}");
    let r = &s(&d, &m, "t").reset;
    assert_eq!(&*r.background_image, &[Some("a.png".into()), None, None, Some("b c.png".into())]);
}

#[test]
fn background_position_forms() {
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e><p id=f>",
        "#a{background-position:center}#b{background-position:right bottom}#c{background-position:top}\
         #e{background-position:10px 20%;font-size:20px}\
         #f{background-position:right 10px top 5px, 1em 0;font-size:20px}",
    );
    assert_eq!(&*s(&d, &m, "a").reset.background_position, &[[lp(0.0, 50.0); 2]]);
    assert_eq!(&*s(&d, &m, "b").reset.background_position, &[[lp(0.0, 100.0); 2]]);
    assert_eq!(&*s(&d, &m, "c").reset.background_position, &[[lp(0.0, 50.0), lp(0.0, 0.0)]]);
    assert_eq!(&*s(&d, &m, "e").reset.background_position, &[[lp(10.0, 0.0), lp(0.0, 20.0)]]);
    assert_eq!(
        &*s(&d, &m, "f").reset.background_position,
        &[[lp(-10.0, 100.0), lp(5.0, 0.0)], [lp(20.0, 0.0), lp(0.0, 0.0)]]
    );
}

#[test]
fn background_size_forms() {
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e><p id=f>",
        "#a{background-size:cover}#b{background-size:contain}#c{background-size:auto}\
         #e{background-size:50%}#f{background-size:10px auto,-1px}",
    );
    assert_eq!(&*s(&d, &m, "a").reset.background_size, &[BgSizeC::Cover]);
    assert_eq!(&*s(&d, &m, "b").reset.background_size, &[BgSizeC::Contain]);
    assert_eq!(&*s(&d, &m, "c").reset.background_size, &[BgSizeC::Explicit(None, None)]);
    assert_eq!(&*s(&d, &m, "e").reset.background_size, &[BgSizeC::Explicit(Some(lp(0.0, 50.0)), None)]);
    assert!(s(&d, &m, "f").reset.background_size.is_empty());
}

#[test]
fn background_repeat_forms() {
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e>",
        "#a{background-repeat:repeat-x}#b{background-repeat:no-repeat}#c{background-repeat:space round}\
         #e{background-repeat:repeat no-repeat}",
    );
    assert_eq!(&*s(&d, &m, "a").reset.background_repeat, &[[true, false]]);
    assert_eq!(&*s(&d, &m, "b").reset.background_repeat, &[[false, false]]);
    assert_eq!(&*s(&d, &m, "c").reset.background_repeat, &[[true, true]]);
    assert_eq!(&*s(&d, &m, "e").reset.background_repeat, &[[true, false]]);
}

#[test]
fn object_fit_and_position() {
    let (d, m) = style("<img id=a><img id=b>", "#a{object-fit:cover;object-position:left top}");
    let a = &s(&d, &m, "a").reset;
    assert_eq!(a.object_fit, ObjectFit::Cover);
    assert_eq!(a.object_position, [lp(0.0, 0.0); 2]);
    let b = &s(&d, &m, "b").reset;
    assert_eq!(b.object_fit, ObjectFit::Fill);
    assert_eq!(b.object_position, [lp(0.0, 50.0); 2]);
    assert!(b.background_image.is_empty() && b.background_position.is_empty());
}

#[test]
fn background_lists_are_not_inherited() {
    let (d, m) = style(
        "<div id=p><p id=c></div>",
        "#p{background-image:url(a.png),none;background-repeat:no-repeat;object-fit:cover}",
    );
    let c = &s(&d, &m, "c").reset;
    assert!(c.background_image.is_empty() && c.background_repeat.is_empty());
    assert_eq!(c.object_fit, ObjectFit::Fill);
}

#[test]
fn background_image_inherit_takes_the_parent_list() {
    let (d, m) = style(
        "<div id=p><p id=c></div>",
        "#p{background-image:url(a.png),none}#c{background-image:inherit;background-repeat:inherit}",
    );
    assert_eq!(&*s(&d, &m, "c").reset.background_image, &[Some("a.png".into()), None]);
    assert!(s(&d, &m, "c").reset.background_repeat.is_empty());
    let (d, m) = style("<p id=c>", "#c{background-image:url(a.png);background-image:initial}");
    assert!(s(&d, &m, "c").reset.background_image.is_empty());
}

#[test]
fn bg_layer_pairs_cyclically() {
    assert_eq!(bg_layer(&[1, 2], 0, 9), 1);
    assert_eq!(bg_layer(&[1, 2], 3, 9), 2);
    assert_eq!(bg_layer(&[1, 2, 3], 4, 9), 2);
    assert_eq!(bg_layer::<i32>(&[], 5, 9), 9);
}

#[test]
fn mask_shorthand_and_webkit_alias() {
    let (d, m) = style(
        "<p id=a><p id=b>",
        "#a{-webkit-mask:url(i.svg) no-repeat center / cover} #b{mask:url(j.svg) no-repeat}",
    );
    let a = &s(&d, &m, "a").reset;
    assert_eq!(&*a.mask_image, &[Some("i.svg".into())]);
    assert_eq!(&*a.mask_repeat, &[[false, false]]);
    assert!(a.background_image.is_empty());
    assert_eq!(&*s(&d, &m, "b").reset.mask_image, &[Some("j.svg".into())]);
}

#[test]
fn mask_image_and_webkit_alias() {
    let (d, m) = style(
        "<p id=a><p id=b>",
        "#a{-webkit-mask-image:url(i.svg);mask-repeat:no-repeat;-webkit-mask-size:cover} #b{mask-image:none}",
    );
    let a = &s(&d, &m, "a").reset;
    assert_eq!(&*a.mask_image, &[Some("i.svg".into())]);
    assert_eq!(&*a.mask_repeat, &[[false, false]]);
    assert_eq!(a.mask_size.len(), 1);
    assert!(s(&d, &m, "a").reset.background_image.is_empty());
    assert_eq!(&*s(&d, &m, "b").reset.mask_image, &[None]);
}

#[test]
fn width_intrinsic_keywords() {
    let (d, m) = style("<p id=a><p id=b><p id=c><p id=e>", "#a{width:max-content}#b{width:min-content}#c{width:fit-content}#e{width:10px}");
    let k = |id: &str| s(&d, &m, id).reset.width_intrinsic;
    assert_eq!((k("a"), k("b"), k("c"), k("e")), (2, 1, 3, 0));
    assert_eq!(s(&d, &m, "a").reset.width, SizeC::Auto);
}

#[test]
fn box_shadow_layers() {
    let (d, m) = style(
        "<p id=a><p id=b><p id=c>",
        "#a{color:#00f;box-shadow:2px 3px 4px 5px red, inset 0 0 1em currentcolor} #b{box-shadow:none} #c{box-shadow:1px 2px rgba(0,0,0,.5)}",
    );
    let a = &s(&d, &m, "a").reset.box_shadow;
    assert_eq!(a.len(), 2);
    assert_eq!((a[0].x.0, a[0].y.0, a[0].blur.0, a[0].spread.0, a[0].inset), (2.0, 3.0, 4.0, 5.0, false));
    assert_eq!((a[0].color.r, a[0].color.g), (255, 0));
    assert!(a[1].inset && a[1].blur.0 == 16.0 && a[1].color.b == 255);
    assert!(s(&d, &m, "b").reset.box_shadow.is_empty());
    let c = &s(&d, &m, "c").reset.box_shadow;
    assert_eq!((c[0].blur.0, c[0].spread.0, c[0].color.a), (0.0, 0.0, 128));
}

#[test]
fn text_shadow_is_inherited() {
    let (d, m) = style("<div id=p><span id=c>", "#p{text-shadow:1px 2px 3px #f00}");
    let c = &s(&d, &m, "c").inherited.text_shadow;
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].x.0, c[0].y.0, c[0].blur.0, c[0].color.r), (1.0, 2.0, 3.0, 255));
}

#[test]
fn gradients_are_parsed_into_layers() {
    use nexus_css::{GradientKind, LinearDir, RadialSize};
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e>",
        "#a{color:#00f;background-image:linear-gradient(to right, red 10%, currentcolor 20px 50%, #00ff00), url(x.png)}
         #b{background:radial-gradient(circle closest-side at 20% 30%, #fff, #000)}
         #c{background-image:repeating-linear-gradient(45deg, red, blue 10px)}
         #e{background-image:conic-gradient(from 90deg at center, red, blue)}",
    );
    let a = s(&d, &m, "a").reset.clone();
    assert_eq!(a.background_image.len(), 2);
    assert!(a.background_image[0].is_none() && a.background_image[1].as_deref() == Some("x.png"));
    let g = a.background_gradient[0].as_ref().expect("gradient");
    assert_eq!(g.kind, GradientKind::Linear(LinearDir::Angle(nexus_css::F32(90.0))));
    assert_eq!(g.stops.len(), 4);
    assert_eq!(g.stops[1].color.b, 255, "currentcolor");
    assert!(g.stops[1].pos.is_some() && g.stops[2].pos.is_some() && g.stops[3].pos.is_none());
    assert!(a.background_gradient[1].is_none());
    let b = s(&d, &m, "b").reset.background_gradient[0].clone().expect("radial");
    assert!(matches!(b.kind, GradientKind::Radial { circle: true, size: RadialSize::ClosestSide, .. }));
    let c = s(&d, &m, "c").reset.background_gradient[0].clone().expect("repeating");
    assert!(c.repeating);
    assert!(matches!(s(&d, &m, "e").reset.background_gradient[0].as_ref().unwrap().kind, GradientKind::Conic { .. }));
}

#[test]
fn outline_longhands_and_shorthand() {
    use nexus_css::{BorderStyle, Color, Rgba};
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e>",
        "#a{color:#00f;outline:2px dashed} #b{outline:none} #c{outline:1px solid red;outline-offset:-3px} #e{outline:auto}",
    );
    let a = &s(&d, &m, "a").reset;
    assert_eq!((a.outline_width.0, a.outline_style), (2.0, BorderStyle::Dashed));
    assert_eq!(s(&d, &m, "a").outline_color(), Rgba { r: 0, g: 0, b: 255, a: 255 }, "currentcolor");
    let b = &s(&d, &m, "b").reset;
    assert_eq!(b.outline_style, BorderStyle::None);
    let c = &s(&d, &m, "c").reset;
    assert_eq!((c.outline_width.0, c.outline_offset.0), (1.0, -3.0));
    assert_eq!(s(&d, &m, "c").outline_color(), Rgba { r: 255, g: 0, b: 0, a: 255 });
    // `auto` is a solid ring; the default width is medium (3px).
    let e = &s(&d, &m, "e").reset;
    assert_eq!((e.outline_width.0, e.outline_style), (3.0, BorderStyle::Solid));
    assert_eq!(e.outline_color, Color::CurrentColor);
}

#[test]
fn outline_is_not_inherited() {
    let (d, m) = style("<div id=p><span id=c>", "#p{outline:1px solid red}");
    assert_eq!(s(&d, &m, "c").reset.outline_style, nexus_css::BorderStyle::None);
}

#[test]
fn aspect_ratio_values() {
    use nexus_css::AspectRatio;
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e>",
        "#a{aspect-ratio:16/9} #b{aspect-ratio:1.5} #c{aspect-ratio:auto} #e{aspect-ratio:auto 4/3}",
    );
    assert_eq!(s(&d, &m, "a").reset.aspect_ratio.map(|r| r.0), Some(16.0 / 9.0));
    assert_eq!(s(&d, &m, "b").reset.aspect_ratio.map(|r| r.0), Some(1.5));
    assert_eq!(s(&d, &m, "c").reset.aspect_ratio, None);
    assert_eq!(s(&d, &m, "e").reset.aspect_ratio, None, "auto <ratio>");
    assert_eq!(AspectRatio::Ratio(2.0), AspectRatio::Ratio(2.0));
    assert_eq!(parse_declaration_block("aspect-ratio:0").decls.len(), 0);
}

#[test]
fn cursor_and_inherited_flags() {
    use nexus_css::{Cursor, PointerEvents, UserSelect};
    let (d, m) = style(
        "<p id=a><p id=b><p id=c><p id=e><p id=f>",
        "#a{cursor:pointer} #b{cursor:url(x.cur) 4 12, grab} #c{pointer-events:none} #e{pointer-events:painted} #f{user-select:none}",
    );
    assert_eq!(s(&d, &m, "a").inherited.cursor, Cursor::Pointer);
    assert_eq!(s(&d, &m, "b").inherited.cursor, Cursor::Grab);
    assert_eq!(s(&d, &m, "c").inherited.pointer_events, PointerEvents::None);
    assert_eq!(s(&d, &m, "e").inherited.pointer_events, PointerEvents::Auto);
    assert_eq!(s(&d, &m, "f").inherited.user_select, UserSelect::None);
    // All three are inherited.
    let (d, m) = style("<div id=p><span id=c>", "#p{cursor:move;pointer-events:none;user-select:text}");
    let c = &s(&d, &m, "c").inherited;
    assert_eq!((c.cursor, c.pointer_events, c.user_select), (Cursor::Move, PointerEvents::None, UserSelect::Text));
}

#[test]
fn cursor_defaults_to_auto() {
    let (d, m) = style("<p id=a>", "");
    use nexus_css::{Cursor, PointerEvents, UserSelect};
    let i = &s(&d, &m, "a").inherited;
    assert_eq!((i.cursor, i.pointer_events, i.user_select), (Cursor::Auto, PointerEvents::Auto, UserSelect::Auto));
}

#[test]
fn appearance_and_accent_color() {
    use nexus_css::Appearance;
    let (d, m) = style("<p id=a>", "#a{appearance:none;accent-color:#c00}");
    let a = s(&d, &m, "a");
    assert_eq!(a.reset.appearance, Appearance::None);
    assert_eq!(a.inherited.accent_color, Some(Rgba { r: 204, g: 0, b: 0, a: 255 }));
    // `-webkit-appearance` is the same property; `auto` is the initial value.
    let (d, m) = style("<p id=a>", "#a{-webkit-appearance:none;appearance:auto}");
    assert_eq!(s(&d, &m, "a").reset.appearance, Appearance::Auto);
    // `accent-color` is inherited, `appearance` is not.
    let (d, m) = style("<div id=p><span id=c>", "#p{accent-color:red;appearance:none}");
    let c = s(&d, &m, "c");
    assert_eq!(c.inherited.accent_color, Some(RED));
    assert_eq!(c.reset.appearance, Appearance::Auto);
}

#[test]
fn placeholder_style() {
    let (d, m) = style("<input id=a placeholder=x>", "#a::placeholder{color:red}");
    let ph = m.placeholder(id(&d, "a")).expect("placeholder style");
    assert_eq!(ph.inherited.color, RED);
    // The element itself keeps its own color.
    assert_ne!(s(&d, &m, "a").inherited.color, RED);
    // Without a rule there is no placeholder style.
    let (d, m) = style("<input id=a placeholder=x>", "");
    assert!(m.placeholder(id(&d, "a")).is_none());
}

#[test]
fn focus_matches_the_focused_element() {
    let doc = parse_html("<div id=p><input id=a><input id=b></div>");
    let sheet = parse_stylesheet(
        "#a:focus{color:red} #b:focus{color:blue} #p:focus-within{background-color:red}",
        Origin::Author,
    );
    let map = compute_styles_with(&doc, &[&sheet], &Device::DESKTOP, Some(id(&doc, "a")));
    assert_eq!(map.get(id(&doc, "a")).unwrap().inherited.color, RED);
    assert_eq!(map.get(id(&doc, "b")).unwrap().inherited.color, Rgba::BLACK);
    // `:focus-within` matches the ancestor of the focused element.
    assert_eq!(map.get(id(&doc, "p")).unwrap().reset.background_color, RED);
    // Without a focused element nothing matches.
    let map = compute_styles(&doc, &[&sheet], &Device::DESKTOP);
    assert_eq!(map.get(id(&doc, "a")).unwrap().inherited.color, Rgba::BLACK);
}

#[test]
fn selection_caret_color_and_scheme() {
    use nexus_css::ColorScheme;
    let (d, m) = style(
        "<input id=a><input id=b>",
        "::selection{background:#c00} #a{caret-color:#0a0;color-scheme:dark} #b{color-scheme:light dark}",
    );
    let a = s(&d, &m, "a");
    assert_eq!(a.inherited.caret_color, Some(Rgba { r: 0, g: 170, b: 0, a: 255 }));
    assert!(a.inherited.color_scheme.is_dark());
    let sel = m.selection(id(&d, "a")).expect("selection style");
    assert_eq!(sel.reset.background_color, Rgba { r: 204, g: 0, b: 0, a: 255 });
    // `light dark` keeps light: the browser prefers light.
    assert!(!s(&d, &m, "b").inherited.color_scheme.is_dark());
    assert_eq!(ColorScheme { light: true, dark: false }.is_dark(), false);
}

/// Selectors that need ancestors or siblings: a shortcut that rejects rules early must not drop any of them.
#[test]
fn selectors_with_ancestors_and_siblings_still_match() {
    let html = r#"<DIV class="Outer  two" id=o><SECTION><ul><li><p id=deep class="a b">x</p></li></ul></SECTION></DIV>
        <div class=x><h2></h2><h3></h3><em id=sib></em></div>"#;
    for selector in [
        ".Outer p",
        ".two .a.b",
        "#o > section p",
        "div section ul > li > p",
        "DIV SECTION p",
        "Section P",
        "body .Outer #o p, #o p",
        ":is(.Outer ul) p",
        "li:is(.Outer *) > p",
        ":not(.nowhere .x) > p",
        "p:not(.x .y)",
        "ul :where(li) .b",
    ] {
        let (d, m) = style(html, &format!("{selector}{{color:red}}"));
        assert_eq!(s(&d, &m, "deep").inherited.color, RED, "{selector}");
    }
    for selector in ["div h2 + h3 + em", ".x h2 ~ em", "body .x > h2 + h3 ~ em", ".x > h2 ~ h3 + em"] {
        let (d, m) = style(html, &format!("{selector}{{color:red}}"));
        assert_eq!(s(&d, &m, "sib").inherited.color, RED, "{selector}");
    }
    for selector in [".outer p", "#O p", ".Outer > p", "ol p", ".x p", "section h2 + h3"] {
        let (d, m) = style(html, &format!("{selector}{{color:red}}"));
        assert_eq!(s(&d, &m, "deep").inherited.color, Rgba::BLACK, "{selector}");
    }
}

#[test]
fn content_alternative_text_is_not_drawn() {
    let texts = |c: &ContentC| match c {
        ContentC::Items(v) => v.iter().map(part_text).collect::<Vec<_>>(),
        _ => panic!("expected items"),
    };
    let (d, m) = style(r#"<p id=t></p>"#, r#"p::after{content:"\200b" " (external)"; content:"x" / " (external)"}"#);
    let t = id(&d, "t");
    assert_eq!(texts(&m.after(t).unwrap().reset.content), ["x"]);
}

#[test]
fn numbers_may_be_math_functions() {
    // IKEA: `font-weight: clamp(400, var(--w, 400), 700)`.
    let (d, m) = style(
        "<h1 id=a class=x></h1><p id=b></p>",
        ".x{--w:700;font-weight:clamp(400, var(--w, 400), 700)} p{font-weight:calc(300 + 200);opacity:calc(1 / 4);line-height:calc(1.5 * 1)}",
    );
    assert_eq!(s(&d, &m, "a").inherited.font_weight, 700);
    assert_eq!(s(&d, &m, "b").inherited.font_weight, 500);
}

#[test]
fn env_gives_nothing_for_notches_and_else_the_fallback() {
    let (d, m) = style(
        "<p id=t></p>",
        "p{--e:env(safe-area-inset-left, 9px);width:calc(100px + env(safe-area-inset-top));height:env(nobody, 7px);margin-left:var(--e);padding-left:3px;padding-left:env(nobody)}",
    );
    let r = &s(&d, &m, "t").reset;
    let px = |v: f32| style(&"<p id=t></p>".to_owned(), &format!("p{{width:{v}px}}"));
    let width = |v: f32| {
        let (d, m) = px(v);
        s(&d, &m, "t").reset.width.clone()
    };
    assert_eq!((r.width.clone(), r.height.clone()), (width(100.0), width(7.0)));
    assert_eq!(s(&d, &m, "t").property("margin-left").as_deref(), Some("0px"));
    // Without a fallback the declaration is invalid when it is computed.
    assert_eq!(s(&d, &m, "t").property("padding-left").as_deref(), Some("0px"));
}

#[test]
fn a_flex_basis_alone_grows() {
    // CSS Flexbox 1 §7.1.1: what `flex` leaves out is 1, not the initial value.
    let (d, m) = style("<div id=a></div><div id=b></div><div id=c></div>", "#a{flex:300px} #b{flex:auto 2} #c{flex-basis:300px}");
    assert_eq!((s(&d, &m, "a").reset.flex_grow.0, s(&d, &m, "a").reset.flex_shrink.0), (1.0, 1.0));
    assert_eq!(s(&d, &m, "b").reset.flex_grow.0, 2.0);
    assert_eq!(s(&d, &m, "c").reset.flex_grow.0, 0.0);
}

#[test]
fn math_functions_where_only_a_length_fits() {
    let (d, m) = style(
        "<div id=a></div><div id=b></div><div id=c></div>",
        "div{font-size:20px} #a{border:solid max(1px, .0625rem) red;letter-spacing:calc(1px + .1em);outline:clamp(1px, 5px, 3px) solid}
         #b{border:2px solid;border-width:calc(1px + 10%)} #c{border:2px solid;border-left-width:calc(1px - 5px);box-shadow:0 calc(var(--w, 3px) * -1) 0 red}",
    );
    let a = s(&d, &m, "a");
    assert_eq!(a.reset.border_width.map(|w| w.0), [1.0; 4]);
    assert_eq!(a.inherited.letter_spacing.0, 3.0);
    assert_eq!(a.reset.outline_width.0, 3.0);
    // A percentage is no width of a border: the declaration is invalid.
    assert_eq!(s(&d, &m, "b").reset.border_width.map(|w| w.0), [2.0; 4]);
    // What a `calc()` gives is moved into the range.
    let c = s(&d, &m, "c");
    assert_eq!(c.reset.border_width.map(|w| w.0), [2.0, 2.0, 2.0, 0.0]);
    assert_eq!(c.reset.box_shadow.first().map(|b| b.y.0), Some(-3.0));
}

fn part_text(part: &nexus_css::ContentPart) -> String {
    match part {
        nexus_css::ContentPart::Text(t) | nexus_css::ContentPart::Counter { text: t, .. } => t.to_string(),
        nexus_css::ContentPart::Image(url) => panic!("a picture: {url}"),
    }
}

/// Elements with the same rules under the same inherited values share one computation. An own `style` attribute that
/// says nothing new prevents that: with and without it, random pages have the same styles.
#[test]
fn a_shared_style_is_the_one_an_element_has_by_itself() {
    let css = "div{font-size:1.1em;padding:1em} .a{border:2px solid;color:red;width:50%} .b{all:unset} .c{border:inherit;padding:inherit;display:inherit}
        .d{--x:3px;margin:var(--x)} .e{--x:calc(var(--x) + 1px);width:var(--x)} .f{display:flex;color:inherit} .g{display:contents}
        .a .b{font-size:larger;line-height:2em} .a > .c{background:currentcolor;font-weight:bolder} button{display:flex} .d::before{content:attr(title) 'x' open-quote;border:inherit}
        .e::after{content:'';display:inline-block;width:2em;font-size:1.5em} .f::before{content:counter(n)} .g > *{float:left;height:var(--x, 7px)}
        .c .d{quotes:'<' '>';overflow-x:hidden} .h{color-scheme:dark;color:light-dark(#111,#eee);width:3ch} .h .a{color:initial;font:revert}";
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let classes = ["a", "b", "c", "d", "e", "f", "g", "h", "a b", "c d", "e f", ""];
    for page in 0..200 {
        let (mut plain, mut own, mut open) = (String::new(), String::new(), Vec::new());
        for i in 0..60 {
            let tag = ["div", "div", "p", "button", "span", "b"][next(6)];
            let start = format!("<{tag} title=t{} class='{}'", next(3), classes[next(classes.len())]);
            plain += &format!("{start}>");
            own += &format!("{start} style='counter-set:none'>");
            open.push(tag);
            while !open.is_empty() && (i == 59 || next(5) > 1) {
                let end = format!("</{}>", open.pop().unwrap());
                plain += &end;
                own += &end;
            }
        }
        let ((d, shared), (e, alone)) = (style(&plain, css), style(&own, css));
        assert_eq!(d.len(), e.len());
        for n in (0..d.len()).map(nexus_dom::NodeId::from_index) {
            assert_eq!(shared.get(n), alone.get(n), "page {page} node {}: {plain}", n.index());
            assert_eq!(shared.before(n), alone.before(n), "page {page} ::before of {}: {plain}", n.index());
            assert_eq!(shared.after(n), alone.after(n), "page {page} ::after of {}: {plain}", n.index());
        }
    }
}

use nexus_text::{testfont, Family, Fonts, Glyph, ShapeStyle, ShapedRun};

fn statics() -> Fonts {
    Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test")
}

fn style(f: &mut Fonts, families: &[Family], size: f32, letter: f32, word: f32) -> ShapeStyle {
    let group = f.group(families, 400, false);
    ShapeStyle { group, size, letter_spacing: letter, word_spacing: word, features: [0; 16], n_features: 0 }
}

fn shape(f: &mut Fonts, text: &str, base: u32, st: &ShapeStyle) -> (Vec<ShapedRun>, Vec<Glyph>) {
    let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
    f.shape(text, base, st, &mut runs, &mut glyphs);
    (runs, glyphs)
}

fn advances(glyphs: &[Glyph]) -> Vec<f32> {
    glyphs.iter().map(|g| g.advance).collect()
}

fn clusters(glyphs: &[Glyph]) -> Vec<u32> {
    glyphs.iter().map(|g| g.cluster).collect()
}

#[test]
fn ascii_advances_are_one_em() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (runs, glyphs) = shape(&mut f, "abc", 0, &st);
    assert_eq!(runs.len(), 1);
    assert_eq!(advances(&glyphs), [10.0, 10.0, 10.0]);
    assert_eq!(clusters(&glyphs), [0, 1, 2]);
    assert_eq!(f.face_name(runs[0].face), "Test-Regular");
    assert_eq!(runs[0].glyphs, 0..3);
}

#[test]
fn base_offsets_clusters() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (mut runs, mut glyphs) = (Vec::new(), vec![Glyph { id: 9, cluster: 0, advance: 1.0, x_offset: 0.0, y_offset: 0.0 }]);
    f.shape("ab", 100, &st, &mut runs, &mut glyphs);
    assert_eq!(clusters(&glyphs[1..]), [100, 101]);
    assert_eq!((runs[0].start, runs[0].end), (100, 102));
    assert_eq!(runs[0].glyphs, 1..3, "glyph ranges index the shared vector");
}

#[test]
fn fallback_splits_runs() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (runs, glyphs) = shape(&mut f, "aЖ Жb", 0, &st);
    let faces: Vec<&str> = runs.iter().map(|r| f.face_name(r.face)).collect();
    assert_eq!(faces, ["Test-Regular", "Fallback-Regular", "Test-Regular", "Fallback-Regular", "Test-Regular"]);
    assert_eq!(advances(&glyphs), [10.0, 5.0, 10.0, 5.0, 10.0]);
}

#[test]
fn spacing() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 2.0, 5.0);
    let (_, glyphs) = shape(&mut f, "a b", 0, &st);
    assert_eq!(advances(&glyphs), [12.0, 17.0, 12.0]);
}

#[test]
fn notdef_for_uncovered() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (runs, glyphs) = shape(&mut f, "\u{4E00}", 0, &st);
    assert_eq!(glyphs.len(), 1);
    assert_eq!((glyphs[0].id, glyphs[0].advance), (0, 10.0));
    assert_eq!(f.face_name(runs[0].face), "Test-Regular");
}

#[test]
fn degenerate_inputs() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (runs, glyphs) = shape(&mut f, "", 0, &st);
    assert!(runs.is_empty() && glyphs.is_empty());
    for size in [0.0, f32::NAN, -5.0, f32::INFINITY] {
        let st = ShapeStyle { size, ..st };
        let (_, glyphs) = shape(&mut f, "ab", 0, &st);
        assert_eq!(advances(&glyphs), [0.0, 0.0], "size {size}");
    }
    let st_nan = ShapeStyle { letter_spacing: f32::NAN, word_spacing: f32::NAN, ..st };
    assert_eq!(advances(&shape(&mut f, "a b", 0, &st_nan).1), [10.0, 10.0, 10.0]);
    let huge = ShapeStyle { size: 1e38, ..st };
    assert_eq!(advances(&shape(&mut f, "ab", 0, &huge).1), [10_000.0, 10_000.0]);
    let (_, glyphs) = shape(&mut f, "\u{200B}", 0, &st);
    assert_eq!(advances(&glyphs), [0.0]);
    let extreme = ShapeStyle { letter_spacing: -1e30, ..st };
    assert!(shape(&mut f, "abc", 0, &extreme).1.iter().all(|g| g.advance.is_finite()));
}

#[test]
fn rtl_runs_keep_logical_order() {
    let mut f = statics();
    let st = style(&mut f, &[Family::Name("Test")], 10.0, 0.0, 0.0);
    let (runs, glyphs) = shape(&mut f, "a\u{5D0}\u{5D1}\u{5D2}\u{5D3}", 0, &st);
    assert_eq!(runs.len(), 2);
    assert!(!runs[0].rtl && runs[1].rtl);
    let hebrew = &glyphs[runs[1].glyphs.start as usize..runs[1].glyphs.end as usize];
    assert_eq!(clusters(hebrew), [1, 3, 5, 7]);
    assert_eq!(advances(hebrew), [5.0, 5.0, 5.0, 5.0]);
}

#[cfg(windows)]
#[test]
fn system_shaping_matches_chrome() {
    let ceil64 = |x: f32| (x * 64.0).ceil() / 64.0;
    let mut f = Fonts::system();
    let width = |f: &mut Fonts, family: Family, text: &str| {
        let st = style(f, &[family], 16.0, 0.0, 0.0);
        shape(f, text, 0, &st).1.iter().map(|g| g.advance).sum::<f32>()
    };
    assert_eq!(ceil64(width(&mut f, Family::Name("Times New Roman"), "AVATAR Wolf quickly")), 146.78125);
    assert_eq!(ceil64(width(&mut f, Family::Name("Arial"), "iiiiiiiiii")), 35.546875);
    let av = width(&mut f, Family::Serif, "AV");
    let a_v = width(&mut f, Family::Serif, "A") + width(&mut f, Family::Serif, "V");
    assert!(av < a_v, "kerning applies: {av} vs {a_v}");
    let st = style(&mut f, &[Family::Serif], 16.0, 0.0, 0.0);
    let (_, glyphs) = shape(&mut f, "中文✓", 0, &st);
    assert!(glyphs.iter().all(|g| g.id != 0), "fallback covers CJK and ✓: {glyphs:?}");
}

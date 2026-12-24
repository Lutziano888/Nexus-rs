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

/// A text shaped before comes from memory: it must be what shaping it again would give, wherever in the whole text it
/// starts and whatever is already in the vectors.
#[test]
fn shaping_again_gives_the_same_at_any_offset() {
    let texts = ["abc", "hello world  again", "a\u{301}b", "ab אבג cd", "x\u{2764}\u{FE0F}y", ""];
    let styles = [(10.0, 0.0, 0.0), (10.0, 2.0, 0.0), (10.0, 0.0, 3.0), (17.5, 0.0, 0.0)];
    let mut warm = statics();
    for round in 0..3 {
        for text in texts {
            for (size, letter, word) in styles {
                let base = round * 7;
                let st = style(&mut warm, &[Family::Name("Test")], size, letter, word);
                let mut cold = statics();
                let cold_st = style(&mut cold, &[Family::Name("Test")], size, letter, word);
                // Something is in the vectors already.
                let (mut runs, mut glyphs) = shape(&mut warm, "zz", 0, &st);
                let (mut fresh_runs, mut fresh_glyphs) = shape(&mut cold, "zz", 0, &cold_st);
                warm.shape(text, base, &st, &mut runs, &mut glyphs);
                cold.shape(text, base, &cold_st, &mut fresh_runs, &mut fresh_glyphs);
                assert_eq!(glyphs, fresh_glyphs, "{text:?} {size} {letter} {word} round {round}");
                assert_eq!(runs, fresh_runs, "{text:?} {size} {letter} {word} round {round}");
            }
        }
    }
}

#[test]
fn a_new_font_of_the_page_is_used_for_texts_shaped_before() {
    let mut f = statics();
    f.begin_page(1);
    let before = style(&mut f, &[Family::Name("Web"), Family::Name("Test")], 10.0, 0.0, 0.0);
    let (first, _) = shape(&mut f, "abc", 0, &before);
    assert!(f.add_face("Web", 400, false, Vec::new(), testfont::test_bold().to_vec()));
    let after = style(&mut f, &[Family::Name("Web"), Family::Name("Test")], 10.0, 0.0, 0.0);
    let (second, _) = shape(&mut f, "abc", 0, &after);
    assert_ne!(first[0].face, second[0].face);
    // The next page does not have it.
    f.begin_page(2);
    let last = style(&mut f, &[Family::Name("Web"), Family::Name("Test")], 10.0, 0.0, 0.0);
    let (third, _) = shape(&mut f, "abc", 0, &last);
    assert_eq!(first[0].face, third[0].face);
}

#[test]
fn a_built_in_font_is_there_for_every_page() {
    let mut f = statics();
    assert!(f.add_built_in("Own", 400, testfont::test()));
    assert!(f.add_built_in("Own", 700, testfont::test_bold()));
    assert!(!f.add_built_in("Own", 500, b"no font"));
    for page in [1, 2] {
        f.begin_page(page);
        for (weight, name) in [(300, "Own 400"), (400, "Own 400"), (700, "Own 700")] {
            let g = f.group(&[Family::Name("own"), Family::Name("Test")], weight, false);
            let face = f.primary(g);
            assert_eq!(f.face_name(face), name, "page {page}");
        }
    }
    // A page's own font of that name wins.
    assert!(f.add_face("Own", 400, false, Vec::new(), testfont::fallback().to_vec()));
    let g = f.group(&[Family::Name("Own")], 400, false);
    let face = f.primary(g);
    assert_ne!(f.face_name(face), "Own 400");
}

/// Many texts shaped at once, by several threads, get the glyphs they get one by one, however many there are.
#[test]
fn texts_prepared_together_are_shaped_as_alone() {
    let (mut together, mut alone) = (statics(), statics());
    let styles = |f: &mut Fonts| {
        [(10.0, 0.0, 0.0), (17.5, 1.0, 0.0), (10.0, 0.0, 3.0)].map(|(size, letter, word)| style(f, &[Family::Name("Test")], size, letter, word))
    };
    let (a, b) = (styles(&mut together), styles(&mut alone));
    let words = ["ab c", "aЖ Жb", "\u{4E00}x", "e\u{301}a", "\u{AD}b", "–“a”", "אב a", "\u{1F600}"];
    // The last round is more than is ever kept, with some texts too long to be.
    for (round, count) in [3, 60, 60, 900].into_iter().enumerate() {
        let texts: Vec<String> = (0..count)
            .map(|i| {
                let long = if i % 400 == 399 { 9_000 } else { 60 + i % 50 };
                format!("{round} {} ", i / 2) + &(0..long).map(|k| words[(i * 7 + k * k) % words.len()]).collect::<Vec<_>>().join(" ")
            })
            .chain([String::new()])
            .collect();
        let jobs: Vec<(&str, ShapeStyle)> = texts.iter().enumerate().map(|(i, t)| (&**t, a[i % 3])).collect();
        let mut from = 0;
        while from < jobs.len() {
            let ready = together.prepare(&jobs[from..]);
            assert!(ready > 0);
            for i in from..from + ready {
                assert_eq!(shape(&mut together, &texts[i], 7, &a[i % 3]), shape(&mut alone, &texts[i], 7, &b[i % 3]), "round {round} text {i}");
            }
            from += ready;
        }
    }
}

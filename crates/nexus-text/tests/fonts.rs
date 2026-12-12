use nexus_text::{testfont, Family, FontMetrics, Fonts};
use rustybuzz::ttf_parser;

fn statics() -> Fonts {
    Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test")
}

fn advance(face: &ttf_parser::Face, c: char) -> Option<u16> {
    face.glyph_hor_advance(face.glyph_index(c)?)
}

#[test]
fn testfont_parses() {
    let face = ttf_parser::Face::parse(testfont::test(), 0).expect("test font parses");
    assert_eq!(face.units_per_em(), 1000);
    assert!(face.glyph_index('A').is_some());
    assert!(face.glyph_index('\u{2022}').is_some());
    assert!(face.glyph_index('Ж').is_none());
    assert_eq!(advance(&face, 'A'), Some(1000));
    assert_eq!(face.glyph_hor_advance(ttf_parser::GlyphId(0)), Some(1000));

    let fb = ttf_parser::Face::parse(testfont::fallback(), 0).expect("fallback font parses");
    assert_eq!(advance(&fb, 'Ж'), Some(500));
    assert_eq!(advance(&fb, 'א'), Some(500));
    assert!(fb.glyph_index('A').is_none());
}

#[test]
fn a_page_face_is_used_for_its_family_and_falls_back_when_missing() {
    let mut f = statics();
    let name = |f: &mut Fonts, fam: &[Family], w: u16| {
        let g = f.group(fam, w, false);
        f.face_name(f.primary(g)).to_owned()
    };
    // Before the page brings its own face, the family is unknown and the fallback draws.
    assert_eq!(name(&mut f, &[Family::Name("Page Face")], 400), "Test-Regular");
    assert!(f.add_face("Page Face", 400, false, Vec::new(), testfont::fallback().to_vec()));
    // The same family list now resolves to the page face (and the cached group is gone).
    assert_eq!(name(&mut f, &[Family::Name("page face")], 400), "Fallback-Regular");
    // A second face of the family: weight picks the matching one.
    assert!(f.add_face("Page Face", 700, false, Vec::new(), testfont::test_bold().to_vec()));
    assert_eq!(name(&mut f, &[Family::Name("Page Face")], 700), "Test-Bold");
    assert_eq!(name(&mut f, &[Family::Name("Page Face")], 400), "Fallback-Regular");
    // Bytes that are no font register nothing; the family keeps its fallback.
    assert!(!f.add_face("Broken", 400, false, Vec::new(), vec![0, 1, 2, 3]));
    assert_eq!(name(&mut f, &[Family::Name("Broken")], 400), "Test-Regular");
    // An unknown family beside a known one: the known one wins.
    assert_eq!(name(&mut f, &[Family::Name("Nope"), Family::Name("Test")], 400), "Test-Regular");
}

#[test]
fn a_woff2_file_is_decoded_and_used() {
    let data = std::fs::read("../../corpus/probe/fonts/roboto-subset.woff2").expect("probe font");
    assert_eq!(&data[..4], b"wOF2");
    let mut f = statics();
    assert!(f.add_face("Roboto Probe", 400, false, Vec::new(), data));
    let g = f.group(&[Family::Name("Roboto Probe")], 400, false);
    let face = f.primary(g);
    assert!(f.face_name(face).starts_with("Roboto"), "{}", f.face_name(face));
    // The loaded face is the sfnt the decoder produced, not the WOFF2 wrapper.
    let (sfnt, _) = f.face_data(face).expect("loaded");
    assert_eq!(&sfnt[..4], &[0, 1, 0, 0]);
    // A broken web font registers nothing.
    assert!(!f.add_face("Kaputt", 400, false, Vec::new(), b"wOF2kaputt".to_vec()));
    assert!(!f.add_face("Kaputt", 400, false, Vec::new(), b"wOFFkaputt".to_vec()));
}

#[test]
fn families_resolve_case_insensitive() {
    let mut f = statics();
    let name = |f: &mut Fonts, fam: &[Family], w: u16| {
        let g = f.group(fam, w, false);
        f.face_name(f.primary(g)).to_owned()
    };
    assert_eq!(name(&mut f, &[Family::Name("tEsT")], 400), "Test-Regular");
    assert_eq!(name(&mut f, &[Family::Name("Test")], 700), "Test-Bold");
    assert_eq!(name(&mut f, &[Family::Name("Nope")], 400), "Test-Regular");
    assert_eq!(name(&mut f, &[Family::Serif], 400), "Test-Regular");
    assert_eq!(name(&mut f, &[Family::Name("Fallback"), Family::Name("Test")], 400), "Fallback-Regular");
}

#[test]
fn metrics_scale_with_size() {
    let mut f = statics();
    let g = f.group(&[Family::Name("Test")], 400, false);
    let m = f.metrics(f.primary(g), 10.0);
    assert_eq!(m, FontMetrics { ascent: 8.0, descent: 2.0, line_gap: 0.0, x_height: 5.0 });
    let zero = FontMetrics { ascent: 0.0, descent: 0.0, line_gap: 0.0, x_height: 0.0 };
    assert_eq!(f.metrics(f.primary(g), f32::NAN), zero);
    assert_eq!(f.metrics(f.primary(g), -3.0), zero);
    assert_eq!(f.metrics(f.primary(g), 1e38).ascent, 8000.0);
}

#[test]
fn groups_are_cached() {
    let mut f = statics();
    let a = f.group(&[Family::Name("Test"), Family::Serif], 400, false);
    let loaded = f.loaded_faces();
    let b = f.group(&[Family::Name("Test"), Family::Serif], 400, false);
    assert_eq!(a, b);
    assert_eq!(f.loaded_faces(), loaded);
}

#[test]
fn empty_database_uses_last_resort() {
    let mut f = Fonts::from_static(&[], "X");
    let g = f.group(&[Family::Serif], 400, false);
    assert_eq!(f.face_name(f.primary(g)), "Test-Regular");
}

#[cfg(windows)]
#[test]
fn system_defaults_match_chrome() {
    let mut f = Fonts::system();
    let mut name = |fam: &[Family], w: u16| {
        let g = f.group(fam, w, false);
        f.face_name(f.primary(g)).to_owned()
    };
    assert_eq!(name(&[Family::Serif], 400), "TimesNewRomanPSMT");
    assert_eq!(name(&[Family::SansSerif], 400), "ArialMT");
    assert_eq!(name(&[Family::Monospace], 400), "Consolas");
    assert_eq!(name(&[Family::Name("times")], 400), "TimesNewRomanPSMT");
    assert_eq!(name(&[Family::Name("Helvetica")], 400), "ArialMT");
    assert_eq!(name(&[Family::Name("courier")], 400), "CourierNewPSMT");
    assert_eq!(name(&[Family::Name("SEGOE UI")], 400), "SegoeUI");
    assert_eq!(name(&[Family::Serif], 700), "TimesNewRomanPS-BoldMT");

    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    let g = f.group(&[Family::Serif], 400, false);
    let m = f.metrics(f.primary(g), 16.0);
    assert!(close(m.ascent, 14.2578125), "{m:?}");
    assert!(close(m.descent, 3.4609375), "{m:?}");
    assert!(close(m.line_gap, 0.6796875), "{m:?}");
    assert!(close(m.x_height, 7.15625), "{m:?}");
    let g = f.group(&[Family::Monospace], 400, false);
    let m = f.metrics(f.primary(g), 13.0);
    assert!(close(m.ascent, 11.958984375), "{m:?}");
    assert!(close(m.descent, 3.2626953125), "{m:?}");
    assert!(close(m.line_gap, 0.0), "{m:?}");
}

#[test]
fn glyphs_have_box_outlines() {
    let face = ttf_parser::Face::parse(testfont::test(), 0).unwrap();
    let bbox = |face: &ttf_parser::Face, c: char| {
        let mut sink = Sink;
        let r = face.outline_glyph(face.glyph_index(c).unwrap(), &mut sink)?;
        Some((r.x_min, r.y_min, r.x_max, r.y_max))
    };
    assert_eq!(bbox(&face, 'a'), Some((100, 0, 900, 700)));
    assert_eq!(bbox(&face, ' '), None);
    assert_eq!(bbox(&face, '\u{A0}'), None);
    assert!(face.outline_glyph(ttf_parser::GlyphId(0), &mut Sink).is_none());

    let fb = ttf_parser::Face::parse(testfont::fallback(), 0).unwrap();
    assert_eq!(bbox(&fb, 'Ж'), Some((100, 0, 400, 700)));
    assert_eq!(bbox(&fb, ' '), None);
}

struct Sink;

impl ttf_parser::OutlineBuilder for Sink {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

#[test]
fn swash_rasterizes_test_glyph() {
    use swash::scale::{image::Content, Render, ScaleContext, Source};
    use swash::zeno::Format;
    let font = swash::FontRef::from_index(testfont::test(), 0).expect("swash parses the test font");
    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(10.0).hint(true).build();
    let image = Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut scaler, 66).expect("glyph renders");
    assert_eq!(image.content, Content::Mask);
    let p = image.placement;
    assert_eq!((p.left, p.top, p.width, p.height), (1, 7, 8, 7));
    assert_eq!(image.data.len(), 56);
    assert!(image.data.iter().all(|&v| v >= 250), "{:?}", image.data);
}

#[test]
fn face_data_round_trips() {
    let mut f = statics();
    let g = f.group(&[Family::Name("Test")], 400, false);
    let (data, index) = f.face_data(f.primary(g)).expect("loaded");
    assert_eq!(index, 0);
    assert!(std::ptr::eq(data, testfont::test()));
}

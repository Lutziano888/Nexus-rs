use nexus_text::{testfont, Family, FaceId, Fonts, GlyphCache, PathCmd, ShapeStyle, MAX_DEVICE_FONT_SIZE, MAX_MASK_SIZE};

fn statics() -> Fonts {
    Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test")
}

fn face(f: &mut Fonts) -> FaceId {
    let g = f.group(&[Family::Name("Test")], 400, false);
    f.primary(g)
}

const A: u16 = 66;

#[test]
fn mask_matches_outline() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    let img = c.get(&f, face, A, 10.0, 0).expect("mask");
    assert_eq!((img.left, img.top, img.width, img.height, img.color), (1, 7, 8, 7, false));
    assert_eq!(img.data.len(), 56);
    assert!(img.data.iter().all(|&v| v >= 250), "{:?}", img.data);
}

#[test]
fn subpixel_positions() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    let (w, h);
    {
        let img = c.get(&f, face, A, 10.0, 1).expect("mask");
        assert_eq!((img.left, img.width), (1, 9));
        (w, h) = (img.width as usize, img.height as usize);
        for row in 0..h {
            let first = img.data[row * w] as i32;
            let last = img.data[row * w + w - 1] as i32;
            assert!((first - 191).abs() <= 3, "row {row}: {first}");
            assert!((last - 64).abs() <= 3, "row {row}: {last}");
        }
    }
    assert!(c.get(&f, face, A, 10.0, 0).is_some());
    assert_eq!(c.len(), 2);
}

#[test]
fn sizes_are_quantized() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    c.get(&f, face, A, 10.0, 0);
    c.get(&f, face, A, 10.004, 0);
    assert_eq!(c.len(), 1);
    c.get(&f, face, A, 10.5, 0);
    assert_eq!(c.len(), 2);
    let misses = c.misses();
    c.get(&f, face, A, 10.5, 0);
    assert_eq!(c.misses(), misses);
}

#[test]
fn cache_stays_within_budget() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(16 * 1024);
    for size in 10..=100 {
        for subpx in 0..4 {
            assert!(c.get(&f, face, A, size as f32, subpx).is_some());
            assert!(c.bytes() <= 16384, "{} bytes at size {size}", c.bytes());
        }
    }
    let misses = c.misses();
    assert!(c.get(&f, face, A, 100.0, 3).is_some());
    assert_eq!(c.misses(), misses, "most recent glyph stays cached");
    let big = c.get(&f, face, A, 200.0, 0).expect("oversized image is still returned");
    assert_eq!(big.data.len(), 22400);
    assert!(c.bytes() <= 16384);
}

#[test]
fn degenerate_requests() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 513.0, 1e30] {
        assert!(c.get(&f, face, A, size, 0).is_none(), "size {size}");
    }
    assert!(c.get(&f, face, A, MAX_MASK_SIZE, 0).is_some());
    assert_eq!(c.get(&f, face, 60000, 10.0, 0).map(|i| i.width), Some(0));
    assert_eq!(c.get(&f, face, 1, 10.0, 0).map(|i| i.width), Some(0));
    let a3 = c.get(&f, face, A, 10.0, 3).map(|i| i.data.clone());
    assert_eq!(c.get(&f, face, A, 10.0, 7).map(|i| i.data.clone()), a3);
}

#[test]
fn outlines_for_huge_glyphs() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    let mut v = Vec::new();
    assert!(c.outline(&f, face, A, 1000.0, &mut v));
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut pt = |x: f32, y: f32| {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    };
    for cmd in &v {
        match *cmd {
            PathCmd::Move(x, y) | PathCmd::Line(x, y) => pt(x, y),
            PathCmd::Quad(a, b, x, y) => {
                pt(a, b);
                pt(x, y)
            }
            PathCmd::Cubic(a, b, d, e, x, y) => {
                pt(a, b);
                pt(d, e);
                pt(x, y)
            }
            PathCmd::Close => {}
        }
    }
    assert_eq!((lo, hi), ((100.0, -700.0), (900.0, 0.0)));
    assert!(c.outline(&f, face, 1, 1000.0, &mut v));
    assert!(v.is_empty());
    assert!(!c.outline(&f, face, A, f32::NAN, &mut v));
    assert!(!c.outline(&f, face, A, -2.0, &mut v));
    assert!(v.is_empty());
}

#[cfg(windows)]
#[test]
fn system_glyphs() {
    let mut f = Fonts::system();
    let glyph = |f: &mut Fonts, family: &str, size: f32, text: &str| {
        let group = f.group(&[Family::Name(family)], 400, false);
        let st = ShapeStyle { group, size, letter_spacing: 0.0, word_spacing: 0.0, features: [0; 16], n_features: 0 };
        let (mut runs, mut glyphs) = (Vec::new(), Vec::new());
        f.shape(text, 0, &st, &mut runs, &mut glyphs);
        (runs[0].face, glyphs[0].id)
    };
    let mut c = GlyphCache::new(1 << 20);
    let (face, id) = glyph(&mut f, "Times New Roman", 16.0, "H");
    let h = c.get(&f, face, id, 16.0, 0).expect("H");
    assert!((10..=12).contains(&h.height), "height {}", h.height);
    assert!((10..=12).contains(&h.top), "top {}", h.top);
    assert!(!h.color);
    let (face, id) = glyph(&mut f, "Segoe UI Emoji", 32.0, "\u{1F600}");
    let e = c.get(&f, face, id, 32.0, 0).expect("emoji");
    assert!(e.color);
    assert!(e.width > 0);
    assert_eq!(e.data.len(), (e.width * e.height * 4) as usize);
    assert!(e.data.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "premultiplied");
}

/// The top of the outline of glyph `A` at `size` px: its distance above the baseline.
fn outline_height(c: &mut GlyphCache, f: &Fonts, face: FaceId, size: f32) -> f32 {
    let mut v = Vec::new();
    assert!(c.outline(f, face, A, size, &mut v));
    v.iter()
        .map(|cmd| match *cmd {
            PathCmd::Move(_, y) | PathCmd::Line(_, y) => -y,
            PathCmd::Quad(_, b, _, y) => (-b).max(-y),
            PathCmd::Cubic(_, b, _, e, _, y) => (-b).max(-e).max(-y),
            PathCmd::Close => 0.0,
        })
        .fold(0.0, f32::max)
}

/// Outlines are for device sizes: CSS size times the scale, up to `MAX_FONT_SIZE` times the largest scale.
#[test]
fn outlines_of_device_sizes_above_the_css_cap() {
    let mut f = statics();
    let face = face(&mut f);
    let mut c = GlyphCache::new(1 << 20);
    // 4000 CSS px at 2x and 6000 CSS px at 2x.
    let (a, b) = (outline_height(&mut c, &f, face, 8000.0), outline_height(&mut c, &f, face, 12000.0));
    assert_eq!((a, b), (5600.0, 8400.0));
    assert_eq!(outline_height(&mut c, &f, face, 40000.0), 28000.0);
    // Beyond the cap the size stays at it.
    let cap = MAX_DEVICE_FONT_SIZE;
    assert_eq!(outline_height(&mut c, &f, face, 1e9), cap * 0.7);
}

/// A `FaceId` is an index into one `Fonts`: a cache that meets another `Fonts` must not answer with glyphs of the
/// first one.
#[test]
fn cache_follows_its_fonts() {
    let mut a = statics();
    let fa = face(&mut a);
    let mut b = Fonts::from_static(&[testfont::fallback(), testfont::test()], "Fallback");
    let g = b.group(&[Family::Name("Fallback")], 400, false);
    let fb = b.primary(g);
    assert_eq!(fa, fb, "both are face 0");
    let mut c = GlyphCache::new(1 << 20);
    assert!(c.get(&a, fa, A, 10.0, 0).expect("mask").width > 0);
    // Glyph 66 is another box in the other font (half as wide).
    let own = GlyphCache::new(1 << 20).get(&b, fb, A, 10.0, 0).cloned().expect("image");
    assert_eq!(own.width, 3);
    assert_eq!(c.get(&b, fb, A, 10.0, 0), Some(&own));
    // And back: the first fonts' glyphs are rasterized again.
    assert!(c.get(&a, fa, A, 10.0, 0).expect("mask").width > 0);
}

/// A `FaceId` of another `Fonts` that this one has not loaded gives empty glyphs, not a panic.
#[test]
fn unknown_face_ids_give_nothing() {
    let mut other = statics();
    let g = other.group(&[Family::Name("Test")], 700, false);
    let foreign = other.primary(g);
    let f = Fonts::from_static(&[testfont::test()], "Test");
    let mut c = GlyphCache::new(1 << 20);
    // Nothing is loaded in `f` yet: the id is out of range.
    assert_eq!(f.loaded_faces(), 0);
    assert_eq!(c.get(&f, foreign, A, 10.0, 0).expect("image").width, 0);
    let mut v = Vec::new();
    assert!(c.outline(&f, foreign, A, 1000.0, &mut v) && v.is_empty());
    assert_eq!(f.face_name(foreign), "");
    assert!(f.face_data(foreign).is_none());
}

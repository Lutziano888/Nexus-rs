//! A picture shown by [`VideoPlace`] gives the pixels of painting the page with it.

mod common;

use common::*;
use nexus_css::{compute_styles, parse_stylesheet, ua_stylesheet, Device, Origin};
use nexus_dom::parse_html;
use nexus_layout::{build_box_tree_with, layout, ImageState, ImageStates};
use nexus_paint::{build_display_list, Before, DisplayList, Frame, VideoPicture, VideoPlace};
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};

const W: u32 = 400;
const H: u32 = 300;

/// The page `html`, in which `<img id=v>` stands for a video of 64 × 36 px.
fn page(html: &str, scale: f32) -> (DisplayList, Fonts) {
    let doc = parse_html(&format!("{BASE}{html}"));
    let css: String = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("style")).map(|n| doc.text_content(n)).collect();
    let author = parse_stylesheet(&css, Origin::Author);
    let (w, h) = (W as f32 / scale, H as f32 / scale);
    let styles = compute_styles(&doc, &[ua_stylesheet(), &author], &Device { width: w, height: h, scale, dark: false });
    let mut states = ImageStates::new();
    for n in doc.descendants(doc.root()).filter(|&n| doc.attr(n, "id") == Some("v")) {
        states.insert(n, ImageState::Ready { key: "v".into(), width: 64, height: 36, density: 1.0 });
    }
    let mut fonts = fonts();
    let mut tree = build_box_tree_with(&doc, &styles, &mut fonts, &states);
    layout(&mut tree, w, h);
    (build_display_list(&doc, &tree, &fonts), fonts)
}

fn picture(n: u32) -> TestBitmaps {
    let pixels: Vec<[u8; 4]> = (0..64 * 36u32).map(|i| [(i * 7 + n * 50) as u8, (i / 64 * 7 + n * 90) as u8, (i % 64 * 4) as u8 ^ (n * 77) as u8, 255]).collect();
    let mut b = TestBitmaps::default();
    b.0.insert("v".into(), bitmap(64, 36, &pixels));
    b
}

/// Paints the page with one picture, puts another over it and compares with painting the page with that one. Returns
/// how many pixels of the page the picture covers; `None` if there is no place for it.
fn check(html: &str, scroll: f32, scale: f32) -> Option<u32> {
    let (list, fonts) = page(html, scale);
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let paint = |images: &TestBitmaps, glyphs: &mut GlyphCache| {
        let mut frame = Frame::new(W, H, scale).unwrap();
        frame.render_with(&list, scroll, &fonts, glyphs, images);
        let mut out = vec![0u32; (W * H) as usize];
        frame.copy_xrgb(&mut out);
        out
    };
    let (first, second) = (picture(0), picture(1));
    let (mut window, expected) = (paint(&first, &mut glyphs), paint(&second, &mut glyphs));
    let place = VideoPlace::find(&list, "v", scroll, (W, H), scale, &fonts, &mut glyphs, &first, None)?;
    let mut scaled = VideoPicture::default();
    assert!(!scaled.fits(&place.cut));
    scaled.take(&second.0["v"], &place.cut);
    let mut shown = window.clone();
    // Only some of the rows, then the others.
    place.put(&scaled, &mut window, W, (0, 97));
    place.put(&scaled, &mut window, W, (97, H));
    let near = |a: u32, b: u32| [0, 8, 16].iter().all(|at| (a >> at & 0xff).abs_diff(b >> at & 0xff) <= 1);
    for (i, (&a, &b)) in window.iter().zip(&expected).enumerate() {
        assert!(near(a, b), "{a:06x} for {b:06x} at {},{} (scroll {scroll}, scale {scale}) of {html}", i as u32 % W, i as u32 / W);
    }
    let covered = place.show(&mut scaled, |pixels, stride, [x0, y0, x1, y1]| {
        for (y, row) in (y0..y1).zip(pixels.chunks(stride)) {
            let to = (y * W) as usize;
            shown[to + x0 as usize..to + x1 as usize].copy_from_slice(&row[..(x1 - x0) as usize]);
        }
        (x1 - x0) * (y1 - y0)
    });
    assert!(shown == window, "the other way to show it gives other pixels: {html}");
    // It is as it was.
    let mut again = paint(&first, &mut glyphs);
    place.put(&scaled, &mut again, W, (0, H));
    assert!(again == window);
    covered
}

const VIDEO: &str = "<style>#v { display: block; width: 301px; height: 171px }</style>";

#[test]
fn a_video_with_nothing_over_it() {
    for scale in [1.0, 1.25, 2.0] {
        for scroll in [0.0, 13.0, 90.0] {
            let n = check(&format!("{VIDEO}<p>text</p><img id=v><div style='height: 900px'></div>"), scroll, scale);
            assert!(n.is_some_and(|n| n > 10_000), "{scroll} {scale}: {n:?}");
        }
    }
    // Its own size, and cut by `object-fit`.
    assert!(check("<img id=v>", 0.0, 1.0) == Some(64 * 36));
    assert!(check("<style>#v { display: block; width: 100px; height: 150px; object-fit: cover }</style><img id=v>", 0.0, 1.0) == Some(100 * 150));
    assert!(check("<style>#v { display: block; width: 128px; height: 150px; object-fit: contain }</style><img id=v>", 0.0, 1.0) == Some(128 * 72));
}

#[test]
fn what_lies_over_the_video_stays_there() {
    let player = |over: &str| {
        format!(
            "{VIDEO}<style>.player {{ position: relative; width: 301px; height: 171px; margin: 10px; border-radius: 12px; overflow: hidden; background: #000 }}
             .bar {{ position: absolute; left: 8px; right: 8px; bottom: 6px; height: 9px; background: rgba(255,255,255,.3) }}
             .shade {{ position: absolute; left: 0; right: 0; bottom: 0; height: 60px; background: linear-gradient(to bottom, transparent, rgba(0,0,0,.7)) }}
             .half {{ position: absolute; left: 90px; top: 60px; width: 70px; height: 20px; opacity: .5; background: #c40; color: #fff; border-radius: 6px }}
             .turned {{ position: absolute; left: 200px; top: 50px; width: 30px; height: 20px; background: #0a4; transform: rotate(30deg) }}
             .moved {{ position: absolute; left: 0; top: 0; width: 13px; height: 13px; border-radius: 50%; background: #f00; transform: translateX(83px) }}
             .bright {{ position: absolute; left: 20px; top: 20px; width: 40px; height: 14px; background: #246; filter: brightness(1.5) }}
             </style><body style='background: #9c7'><div class=player><img id=v>{over}</div><div style='height: 900px'></div>"
        )
    };
    let all = "<div class=shade></div><div class=bar></div><div class=half>words</div><div class=turned></div><div class=moved></div><div class=bright></div>";
    for scale in [1.0, 1.25] {
        for scroll in [0.0, 41.0, 100.0] {
            assert!(check(&player(""), scroll, scale).is_some(), "round corners");
            assert!(check(&player(all), scroll, scale).is_some(), "controls");
        }
    }
}

#[test]
fn bars_that_stay_in_place() {
    let bar = "<div style='position: fixed; left: 0; top: 0; width: 250px; height: 40px; background: rgba(20,40,200,.8)'>bar</div>";
    let above = "<div style='position: relative; z-index: 3; margin-top: -30px; width: 50px; height: 20px; background: #fa0'></div>";
    for scroll in [0.0, 7.0, 60.0, 150.0] {
        assert!(check(&format!("{VIDEO}<img id=v>{above}{bar}<div style='height: 900px'></div>"), scroll, 1.0).is_some());
        // The video itself stays in place.
        let fixed = format!("{VIDEO}<div style='height: 900px'>text</div><div style='position: fixed; left: 30px; top: 25px; z-index: 1'><img id=v></div>{bar}");
        assert_eq!(check(&fixed, scroll, 1.0), Some(301 * 171));
    }
}

#[test]
fn no_place_for_what_must_be_painted_with_the_page() {
    let over = |style: &str| format!("{VIDEO}<div style='position: relative'><img id=v><div style='position: absolute; left: 20px; top: 20px; width: 50px; height: 50px; {style}'></div></div>");
    assert!(check(&over("background: rgba(0,0,0,.4)"), 0.0, 1.0).is_some());
    assert_eq!(check(&over("backdrop-filter: blur(4px)"), 0.0, 1.0), None);
    assert_eq!(check(&over("background: #888; mix-blend-mode: multiply"), 0.0, 1.0), None);
    // The same beside the video does not matter.
    assert!(check(&over("backdrop-filter: blur(4px); left: 330px"), 0.0, 1.0).is_some());
    // Nor does what is not seen.
    assert!(check(&over("backdrop-filter: blur(4px); opacity: 0"), 0.0, 1.0).is_some());
    let on = |style: &str| check(&format!("{VIDEO}<div style='{style}'><img id=v></div>"), 0.0, 1.0);
    assert_eq!(on("opacity: .5"), None);
    assert_eq!(on("transform: rotate(3deg)"), None);
    assert_eq!(on("filter: blur(2px)"), None);
    assert_eq!(on("display: none"), None);
    // Scrolled away, and twice on the page.
    assert_eq!(check(&format!("{VIDEO}<img id=v><div style='height: 900px'></div>"), 400.0, 1.0), None);
    assert_eq!(check(&format!("{VIDEO}<img id=v><img id=v>"), 0.0, 1.0), None);
}

/// What lies over the video is taken over from the place before where it did not change: the same as finding it anew.
#[test]
fn a_place_is_the_same_with_the_one_before() {
    let html = |time: &str, bar: &str| {
        format!(
            "{VIDEO}<body style='background: #9c7'><div style='position: relative; width: 301px; margin: 10px; border-radius: 12px; overflow: hidden'><img id=v>
             <div style='position: absolute; left: 8px; bottom: 9px; width: 90px; background: rgba(0,0,0,.4); color: #fff'>{time}</div></div>
             <div style='position: fixed; left: 0; top: 0; width: 250px; height: 40px; background: {bar}'>bar</div><div style='height: 900px'></div>"
        )
    };
    let states = [(html("0:01", "rgba(20,40,200,.8)"), 0.0), (html("0:02", "rgba(20,40,200,.8)"), 0.0), (html("0:02", "rgba(220,40,20,.5)"), 0.0), (html("0:02", "#00f"), 25.0), (html("0:03", "#00f"), 110.0), (html("0:03", "#00f"), 8.0)];
    let images = picture(1);
    let mut glyphs = GlyphCache::new(DEFAULT_GLYPH_BUDGET);
    let mut frame = Frame::new(W, H, 1.0).unwrap();
    let mut last: Option<(DisplayList, VideoPlace)> = None;
    let mut taken_over = 0;
    for (html, scroll) in &states {
        let (list, fonts) = page(html, 1.0);
        if let Some((old, _)) = &last {
            frame.list_changed(&list, old);
        }
        let changed = frame.pending(&list).map(|rows| rows.map(|(a, z)| ((a - *scroll as i32).clamp(0, H as i32) as u32, (z - *scroll as i32).clamp(0, H as i32) as u32)));
        let before = changed.zip(last.as_ref()).map(|(changed, (_, place))| Before { place, changed });
        taken_over += usize::from(before.is_some());
        let place = VideoPlace::find(&list, "v", *scroll, (W, H), 1.0, &fonts, &mut glyphs, &images, before).unwrap();
        let anew = VideoPlace::find(&list, "v", *scroll, (W, H), 1.0, &fonts, &mut glyphs, &images, None).unwrap();
        let mut scaled = VideoPicture::default();
        scaled.take(&images.0["v"], &place.cut);
        let [a, b] = [&place, &anew].map(|place| {
            let mut out = vec![0u32; (W * H) as usize];
            place.put(&scaled, &mut out, W, (0, H));
            out
        });
        assert!(a == b, "{html} at {scroll}");
        frame.render_with(&list, *scroll, &fonts, &mut glyphs, &images);
        last = Some((list, place));
    }
    assert!(taken_over >= 4, "{taken_over}");
}

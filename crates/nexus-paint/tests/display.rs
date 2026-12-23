mod common;

use common::*;
use nexus_layout::Level;
use nexus_paint::{build_display_list, Item};

/// The dump lines of `BASE` + `html`.
fn lines(html: &str) -> Vec<String> {
    list(html).lines().map(str::to_owned).collect()
}

/// Index of the first line containing `needle`.
fn pos(lines: &[String], needle: &str) -> usize {
    lines.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle:?} in {lines:#?}"))
}

fn has_line(lines: &[String], line: &str) -> bool {
    lines.iter().any(|l| l == line)
}

#[test]
fn block_backgrounds() {
    let d = lines("<div style=\"background:#f00;height:10px\"></div>");
    assert!(has_line(&d, "rect 0,0 800x10 #ff0000ff"), "{d:#?}");
}

#[test]
fn canvas_takes_root_or_body_background() {
    let d = lines("<body style=\"background:#f00\"><div style=\"height:10px\"></div>");
    assert_eq!(d[0], "canvas #ff0000ff");
    assert!(d[1..].iter().all(|l| !l.contains("#ff0000ff")), "body does not paint it again: {d:#?}");
    let d = lines(
        "<style>html{background:#00f}</style><body style=\"background:#f00\"><div style=\"height:10px\"></div>",
    );
    assert_eq!(d[0], "canvas #0000ffff");
    assert!(has_line(&d, "rect 0,0 800x10 #ff0000ff"), "{d:#?}");
    assert!(d[1..].iter().all(|l| !l.contains("#0000ffff")), "the root does not paint it again: {d:#?}");
    let d = lines("<div style=\"height:10px\"></div>");
    assert_eq!(d[0], "canvas #00000000");
}

#[test]
fn borders_and_current_color() {
    let d = lines("<div style=\"width:20px;height:20px;border:1px solid #000\"></div>");
    assert!(has_line(&d, "border 0,0 22x22 1 solid #000000ff"), "{d:#?}");
    let d = lines("<div style=\"color:#0f0;border:1px solid;width:5px;height:5px\"></div>");
    assert!(has_line(&d, "border 0,0 7x7 1 solid #00ff00ff"), "{d:#?}");
    let d = lines("<div style=\"border-top:2px dashed #f00;border-left:1px solid #000;width:5px;height:5px\"></div>");
    let want = "border 0,0 6x7 2,0,0,1 dashed,none,none,solid #ff0000ff,#000000ff,#000000ff,#000000ff";
    assert!(has_line(&d, want), "{d:#?}");
}

#[test]
fn border_radii() {
    let d = lines("<div style=\"width:40px;height:40px;border-radius:10px;background:#000\"></div>");
    assert!(has_line(&d, "rect 0,0 40x40 #000000ff r=10"), "{d:#?}");
    let d = lines("<div style=\"width:60px;height:40px;border-radius:50%;background:#000\"></div>");
    assert!(has_line(&d, "rect 0,0 60x40 #000000ff r=30:20,30:20,30:20,30:20"), "{d:#?}");
    // Adjacent radii that do not fit their side shrink by the same factor (CSS Backgrounds 3 §5.5).
    let d = lines("<div style=\"width:40px;height:40px;border-radius:30px;background:#000\"></div>");
    assert!(has_line(&d, "rect 0,0 40x40 #000000ff r=20"), "{d:#?}");
    let d = lines("<div style=\"width:40px;height:40px;border-radius:1e30px;background:#000\"></div>");
    assert!(has_line(&d, "rect 0,0 40x40 #000000ff r=20"), "{d:#?}");
}

#[test]
fn block_backgrounds_before_inline_content() {
    // The order against the text is checked in Task 7 (`block_backgrounds_under_text`).
    let d = lines(
        "<div style=\"height:10px\">a</div><div style=\"margin-top:-10px;height:10px;background:#f00\"></div>",
    );
    assert!(has_line(&d, "rect 0,0 800x10 #ff0000ff"), "{d:#?}");
}

#[test]
fn positioned_boxes_paint_last_in_tree_order() {
    let d = lines(
        "<div style=\"height:10px;background:#f00;position:relative\"></div>\
         <div style=\"height:10px;margin-top:-10px;background:#00f\"></div>",
    );
    assert!(pos(&d, "#0000ffff") < pos(&d, "#ff0000ff"), "{d:#?}");
    // Positioned boxes found in a positioned box come before the ones already waiting.
    let d = lines(
        "<div style=\"position:relative\"><div style=\"position:relative;height:5px;background:#0f0\"></div></div>\
         <div style=\"position:relative;height:5px;background:#00f\"></div>",
    );
    assert!(pos(&d, "#00ff00ff") < pos(&d, "#0000ffff"), "{d:#?}");
    // Tree order also through inline-blocks, which are painted with the inline content.
    let d = lines(
        "<div><span style=\"display:inline-block;width:10px;height:10px\">\
         <span style=\"display:block;position:relative;height:5px;background:#0f0\"></span></span></div>\
         <div style=\"position:relative;height:5px;background:#00f\"></div>",
    );
    assert!(pos(&d, "#00ff00ff") < pos(&d, "#0000ffff"), "{d:#?}");
}

#[test]
fn opacity_groups() {
    let d = lines("<div style=\"opacity:.5;height:10px;background:#f00\"></div>");
    let n = d.len();
    assert_eq!(d[n - 3..], ["push 0.5", "rect 0,0 800x10 #ff0000ff", "pop"], "{d:#?}");
    let d = lines("<div style=\"opacity:0;height:10px;background:#f00\"></div>");
    assert!(d.iter().all(|l| !l.starts_with("rect")), "{d:#?}");
    let d = lines("<div style=\"opacity:.5\"><div style=\"position:relative;height:5px;background:#0f0\"></div></div>");
    let (push, green, pop) = (pos(&d, "push 0.5"), pos(&d, "#00ff00ff"), pos(&d, "pop"));
    assert!(push < green && green < pop, "{d:#?}");
}

#[test]
fn visibility_hidden() {
    let d = list(
        "<div style=\"visibility:hidden;height:10px;background:#f00\">\
         <div style=\"visibility:visible;height:5px;background:#00f\"></div></div>",
    );
    assert!(!d.contains("#ff0000ff") && d.contains("#0000ffff"), "{d}");
}

#[test]
fn inline_boxes() {
    let d = lines("<span style=\"background:#f00\">ab</span>");
    assert!(has_line(&d, "rect 0,0 20x10 #ff0000ff"), "{d:#?}");
    let d = lines("<div style=\"width:60px\"><span style=\"border:2px solid #000\">bbb ccc</span></div>");
    let borders: Vec<&String> = d.iter().filter(|l| l.starts_with("border")).collect();
    assert_eq!(borders.len(), 2, "{d:#?}");
    assert!(borders[0].contains(" 2,0,2,2 ") && borders[1].contains(" 2,2,2,0 "), "{d:#?}");
    // Radii like a box, but square corners where a line cuts the box (Chrome: `box-decoration-break: slice`).
    let d = lines("<div style=\"width:60px\"><span style=\"border-radius:4px;background:#f00\">bbb ccc</span></div>");
    let rects: Vec<&String> = d.iter().filter(|l| l.starts_with("rect")).collect();
    let want = ["rect 0,0 30x10 #ff0000ff r=4:4,0:0,0:0,4:4", "rect 0,10 30x10 #ff0000ff r=0:0,4:4,4:4,0:0"];
    assert_eq!(rects, want, "{d:#?}");
    let d = lines("<span style=\"border-radius:4px;background:#f00\">ab</span>");
    assert!(has_line(&d, "rect 0,0 20x10 #ff0000ff r=4"), "{d:#?}");
    // The middle line of a span over three lines has neither edge.
    let span = "<span style=\"border-radius:4px;background:#f00\">bbb ccc ddd</span>";
    let d = lines(&format!("<div style=\"width:40px\">{span}</div>"));
    assert!(has_line(&d, "rect 0,10 30x10 #ff0000ff"), "{d:#?}");
}

#[test]
fn floats_and_inline_blocks_paint_atomically() {
    for kind in ["display:inline-block", "float:left"] {
        let d = lines(&format!(
            "<div><span style=\"{kind};width:10px;height:10px;background:#f00\">\
             <span style=\"display:block;background:#00f;height:5px\"></span></span>\
             <span style=\"background:#0f0\">x</span></div>"
        ));
        let (red, blue, green) = (pos(&d, "#ff0000ff"), pos(&d, "#0000ffff"), pos(&d, "#00ff00ff"));
        assert!(red < blue && blue < green, "{kind}: {d:#?}");
    }
}

#[test]
fn extent_covers_document() {
    let (l, _) = build("<div style=\"height:3000px\"></div>", 800.0, 600.0);
    assert_eq!((l.extent.width, l.extent.height), (800.0, 3000.0));
    let (l, _) = build("", 800.0, 600.0);
    assert!(l.extent.height >= 0.0);
    // A box moved below the root counts too.
    let (l, _) = build("<div style=\"position:relative;top:5000px;height:10px;background:#f00\"></div>", 800.0, 600.0);
    assert_eq!(l.extent.height, 5010.0);
}

#[test]
fn deep_nesting_on_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let div = "<div style=\"border:1px solid;opacity:.99\">";
            let (l, _) = build(&format!("{}x{}", div.repeat(5000), "</div>".repeat(5000)), 800.0, 600.0);
            let pushes = l.items.iter().filter(|i| matches!(i, Item::PushOpacity { .. })).count();
            let pops = l.items.iter().filter(|i| matches!(i, Item::PopOpacity)).count();
            let borders = l.items.iter().filter(|i| matches!(i, Item::Border { .. })).count();
            assert!(pushes > 500 && pops == pushes && borders == pushes, "{pushes} {pops} {borders}");
            assert!(draw_stats(&l, 100, 100, 0, 1.0).1.max_layers <= 8);
            let span = "<span style=\"display:inline-block;background:#f00\">";
            let html = format!("<div>{}x{}</div>", span.repeat(600), "</span>".repeat(600));
            let (doc, tree, fonts) = lay(&html, 800.0, 600.0);
            // M3 nests boxes at most 512 deep (`MAX_DEPTH`, with html, body and the div): the deeper spans are
            // like `display: contents`. Every inline-block box there is gets its rect.
            let atomics = tree.boxes.iter().filter(|b| b.level == Level::Atomic).count();
            assert!(atomics > 500, "{atomics}");
            let d = build_display_list(&doc, &tree, &fonts).dump(&fonts);
            assert_eq!(d.lines().filter(|l| l.starts_with("rect")).count(), atomics);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn end_to_end_pixels() {
    const BLUE_PX: [u8; 4] = [0, 0, 255, 255];
    let p = paint("<div style=\"background:#00f;height:20px\"></div>", 40, 20, 1.0);
    assert_eq!((px(&p, 0, 0), px(&p, 39, 19)), (BLUE_PX, BLUE_PX));
    let p = paint("<div style=\"background:#00f;height:20px\"></div>", 80, 40, 2.0);
    assert_eq!(px(&p, 79, 39), BLUE_PX);
}

#[test]
fn screen_reader_text_is_not_painted() {
    let html = "<div style=\"position:relative;height:50px\">\
                <a style=\"position:absolute;width:1px;height:1px;margin:-1px;padding:0;border:0;overflow:hidden;\
                background:#f00\">Zum Inhalt springen\
                <span style=\"position:absolute;width:5px;height:5px;background:#0f0\"></span></a></div>";
    let (l, _) = build(html, 800.0, 600.0);
    assert!(!l.items.iter().any(|i| matches!(i, Item::Text { .. })), "{:#?}", l.items);
    let d = lines(html);
    assert!(d.iter().all(|l| !l.contains("#ff0000ff") && !l.contains("#00ff00ff")), "{d:#?}");
}

#[test]
fn small_boxes_still_paint() {
    for style in ["width:2px;height:2px;overflow:hidden", "width:1px;height:1px;overflow:visible",
                  "position:relative;width:1px;height:1px;overflow:hidden"] {
        let html = format!("<div style=\"position:absolute;{style};background:#f00\"></div>");
        let (l, _) = build(&html, 800.0, 600.0);
        assert!(l.items.iter().any(|i| matches!(i, Item::Rect { .. })), "{style}");
    }
}

#[test]
fn extent_ignores_boxes_left_and_above() {
    let (l, _) = build("<div style=\"height:100px\"></div>\
                        <div style=\"position:absolute;left:-9999px;top:-500px;width:10px;height:10px;background:#000\">\
                        </div>", 800.0, 600.0);
    assert_eq!((l.extent.x, l.extent.y, l.extent.width, l.extent.height), (0.0, 0.0, 800.0, 100.0));
    let (l, _) = build("<div style=\"position:absolute;top:1000px;height:10px;width:10px;background:#000\"></div>",
                       800.0, 600.0);
    assert_eq!(l.extent.height, 1010.0);
}

// ---- images ----

use std::collections::HashMap;
use std::sync::Arc;

use nexus_layout::{build_box_tree_with, ImageState, ImageStates};
use nexus_paint::{build_display_list_with, ImageLookup};

struct TestImages(HashMap<&'static str, (u32, u32)>);

impl ImageLookup for TestImages {
    fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)> {
        self.0.get(url).map(|&(w, h)| (Arc::from(url), w, h))
    }
}

/// The items of `html` with the known background images `known` and the `<img id=i>` ready at `img` (pixels).
fn image_items(html: &str, known: &[(&'static str, (u32, u32))], img: Option<(u32, u32)>) -> Vec<Item> {
    let doc = nexus_dom::parse_html(&format!("{BASE}{html}"));
    let css: String = doc
        .descendants(doc.root())
        .filter(|&n| doc.local_name(n) == Some("style"))
        .map(|n| doc.text_content(n))
        .collect();
    let author = nexus_css::parse_stylesheet(&css, nexus_css::Origin::Author);
    let device = nexus_css::Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let styles = nexus_css::compute_styles(&doc, &[nexus_css::ua_stylesheet(), &author], &device);
    let mut states = ImageStates::new();
    if let Some((w, h)) = img {
        let n = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("i")).expect("#i");
        states.insert(n, ImageState::Ready { key: "img".into(), width: w, height: h, density: 1.0 });
    }
    let mut fonts = fonts();
    let mut tree = build_box_tree_with(&doc, &styles, &mut fonts, &states);
    nexus_layout::layout(&mut tree, 800.0, 600.0);
    let images = TestImages(known.iter().copied().collect());
    build_display_list_with(&doc, &tree, &fonts, &images).items
}

fn images(items: &[Item]) -> Vec<(&str, Rect, [bool; 2], Rect, f32)> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Image { key, tile, repeat, clip, radii, .. } => Some((&**key, *tile, *repeat, *clip, radii.0[0][0])),
            _ => None,
        })
        .collect()
}

use nexus_layout::Rect;

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, width: w, height: h }
}

#[test]
fn img_fills_its_content_box() {
    let it = image_items("<img id=i style=\"width:40px;height:40px;padding:5px\">", &[], Some((20, 10)));
    let v = images(&it);
    assert_eq!(v, vec![("img", r(5.0, 5.0, 40.0, 40.0), [false, false], r(5.0, 5.0, 40.0, 40.0), 0.0)], "{it:#?}");
}

#[test]
fn object_fit_contain_and_cover() {
    let tile = |fit: &str| {
        let html = format!("<img id=i style=\"display:block;width:40px;height:40px;object-fit:{fit}\">");
        images(&image_items(&html, &[], Some((20, 10)))).remove(0).1
    };
    assert_eq!(tile("contain"), r(0.0, 10.0, 40.0, 20.0));
    assert_eq!(tile("cover"), r(-20.0, 0.0, 80.0, 40.0));
    assert_eq!(tile("none"), r(10.0, 15.0, 20.0, 10.0));
    assert_eq!(tile("scale-down"), r(10.0, 15.0, 20.0, 10.0));
}

#[test]
fn background_layers_in_order() {
    let it = image_items(
        "<div style=\"width:20px;height:20px;border:1px solid #000;background:url(a) no-repeat, url(b) #f00\"></div>",
        &[("a", (5, 5)), ("b", (5, 5))],
        None,
    );
    let kinds: Vec<String> = it
        .iter()
        .map(|i| match i {
            Item::Rect { .. } => "rect".to_owned(),
            Item::Image { key, .. } => format!("image {key}"),
            Item::Border { .. } => "border".to_owned(),
            _ => "other".to_owned(),
        })
        .collect();
    assert_eq!(kinds, ["rect", "image b", "image a", "border"]);
}

#[test]
fn background_size_and_position() {
    let tile = |bg: &str| {
        let html = format!("<div style=\"width:100px;height:50px;background:url(a) {bg}\"></div>");
        images(&image_items(&html, &[("a", (10, 10))], None)).remove(0).1
    };
    assert_eq!(tile("no-repeat right 10px top 5px / 20px auto"), r(70.0, 5.0, 20.0, 20.0));
    let t = tile("no-repeat 0 0 / cover");
    assert_eq!((t.width, t.height), (100.0, 100.0));
    let t = tile("no-repeat 0 0 / contain");
    assert_eq!((t.width, t.height), (50.0, 50.0));
    let t = tile("no-repeat 0 0 / 50%");
    assert_eq!((t.width, t.height), (50.0, 50.0));
}

#[test]
fn unknown_background_paints_nothing() {
    let it = image_items("<div style=\"width:20px;height:20px;background:url(a)\"></div>", &[], None);
    assert!(images(&it).is_empty(), "{it:#?}");
}

#[test]
fn background_clip_is_the_border_box_with_radii() {
    let it = image_items(
        "<div style=\"width:20px;height:20px;border:2px solid;border-radius:6px;background:url(a)\"></div>",
        &[("a", (5, 5))],
        None,
    );
    let v = images(&it);
    assert_eq!(v.len(), 1, "{it:#?}");
    assert_eq!((v[0].3, v[0].4), (r(0.0, 0.0, 24.0, 24.0), 6.0));
    assert_eq!(v[0].2, [true, true]);
}

#[test]
fn hidden_image_is_not_listed() {
    let it = image_items(
        "<div style=\"visibility:hidden;width:20px;height:20px;background:url(a)\"></div>\
         <img id=i style=\"visibility:hidden;width:5px;height:5px\">",
        &[("a", (5, 5))],
        Some((5, 5)),
    );
    assert!(images(&it).is_empty(), "{it:#?}");
}

#[test]
fn canvas_donor_and_inline_boxes_paint_images() {
    let it = image_items("<body style=\"background:#f00 url(a)\"><div style=\"height:10px\"></div>", &[("a", (5, 5))], None);
    assert!(it.iter().all(|i| !matches!(i, Item::Rect { .. })), "{it:#?}");
    assert_eq!(images(&it).len(), 1, "{it:#?}");
    let it = image_items("<span style=\"background:url(a) no-repeat;padding:0 3px\">ab</span>", &[("a", (5, 5))], None);
    let v = images(&it);
    assert_eq!(v.len(), 1, "{it:#?}");
    assert_eq!(v[0].3.width, 26.0);
}

#[test]
fn inline_opacity_fades_background_images() {
    let html = "<span style=\"opacity:0.5;background:url(a) no-repeat\">ab</span>\
                <div style=\"width:20px;height:20px;background:url(a)\"></div>";
    let it = image_items(html, &[("a", (5, 5))], None);
    let alphas: Vec<f32> = it
        .iter()
        .filter_map(|i| match i {
            Item::Image { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect();
    // The block background comes first, then the inline content.
    assert_eq!(alphas, [1.0, 0.5], "{it:#?}");
}

#[test]
fn floats_are_painted_over_block_backgrounds_and_under_text() {
    let d = lines(
        "<div style=\"background:#00f;height:20px\"></div>\
         <div style=\"float:left;width:30px;height:10px;background:#f00\"></div>x",
    );
    assert!(has_line(&d, "rect 0,0 800x20 #0000ffff"), "{d:#?}");
    assert!(has_line(&d, "rect 0,20 30x10 #ff0000ff"), "{d:#?}");
    assert!(pos(&d, "#0000ffff") < pos(&d, "#ff0000ff"), "{d:#?}");
    assert!(pos(&d, "#ff0000ff") < pos(&d, "text"), "{d:#?}");
}

#[test]
fn overflow_hidden_clips_its_descendants_at_the_padding_box() {
    let d = lines(
        "<div style=\"overflow:hidden;width:50px;height:20px;border:2px solid #000;background:#00f\">\
         <div style=\"height:100px;background:#f00\"></div></div><div style=\"height:5px;background:#0f0\"></div>",
    );
    // The border box is painted outside the clip; the child inside it.
    assert!(!in_clip(&d, "#0000ffff"), "{d:#?}");
    assert!(in_clip(&d, "#ff0000ff"), "{d:#?}");
    assert!(d.iter().any(|l| l.starts_with("clip 2,2 50x20")), "{d:#?}");
    assert!(!in_clip(&d, "#00ff00ff"), "the sibling is not clipped: {d:#?}");
}

#[test]
fn visible_overflow_and_the_root_do_not_clip() {
    let d = lines("<div style=\"height:20px\"><div style=\"height:100px;background:#f00\"></div></div>");
    assert!(!d.iter().any(|l| l.starts_with("clip")), "{d:#?}");
    let d = lines("<style>html,body{overflow:hidden}</style><div style=\"height:100px;background:#f00\"></div>");
    assert!(!d.iter().any(|l| l.starts_with("clip")), "the viewport takes it: {d:#?}");
}

#[test]
fn clipped_content_does_not_extend_the_page() {
    // A 38 px header with a 352 px menu in it (as on tagesschau.de).
    let (list, _) = build(
        "<div style=\"overflow:hidden;height:38px\"><div style=\"height:352px;background:#f00\"></div></div>",
        800.0,
        600.0,
    );
    assert_eq!(list.extent.height, 38.0);
}

/// Whether the first line with `needle` is inside a clip group.
fn in_clip(lines: &[String], needle: &str) -> bool {
    let mut depth = 0;
    for l in lines {
        if l.starts_with("clip ") {
            depth += 1;
        } else if l == "endclip" {
            depth -= 1;
        } else if l.contains(needle) {
            return depth > 0;
        }
    }
    panic!("no {needle:?} in {lines:#?}");
}

#[test]
fn positioned_descendants_are_cut_by_the_boxes_that_contain_them() {
    // Contained by the clipping box: cut. Contained by the page (no positioned ancestor) or the viewport: not cut.
    let d = lines(
        "<div style=\"position:relative;overflow:hidden;width:50px;height:20px\">\
         <div style=\"position:absolute;top:0;left:0;width:200px;height:200px;background:#f00\"></div></div>",
    );
    assert!(in_clip(&d, "#ff0000ff"), "{d:#?}");
    let d = lines(
        "<div style=\"overflow:hidden;width:50px;height:20px\">\
         <div style=\"position:absolute;top:0;left:0;width:200px;height:200px;background:#f00\"></div></div>",
    );
    assert!(!in_clip(&d, "#ff0000ff"), "an outside containing block: {d:#?}");
    // A fixed box is an overlay of its own, not cut by anything around it.
    let (list, fonts) = build(
        "<div style=\"overflow:hidden;width:50px;height:20px\">\
         <div style=\"position:fixed;top:0;left:0;width:200px;height:200px;background:#f00\"></div></div>",
        800.0,
        600.0,
    );
    let dump = list.overlays[0].list.dump(&fonts);
    assert!(dump.contains("#ff0000ff") && !dump.contains("clip"), "{dump}");
}

#[test]
fn rounded_overflow_clips_with_the_inner_radii() {
    let d = lines("<div style=\"overflow:hidden;width:40px;height:40px;border-radius:10px;border:2px solid #000\"><div style=\"height:50px;background:#f00\"></div></div>");
    assert!(has_line(&d, "clip 2,2 40x40 r=8") || d.iter().any(|l| l.starts_with("clip 2,2 40x40 r=8")), "{d:#?}");
}

#[test]
fn z_index_sorts_the_late_boxes() {
    let color = |c: &str, z: &str| {
        format!("<div style=\"position:absolute;top:0;left:0;width:10px;height:10px;z-index:{z};background:{c}\"></div>")
    };
    // Tree order red (z 2), green (auto), blue (z -1), yellow (z 1): blue below the content, green, yellow, red.
    let html = format!(
        "{}{}{}{}<div style=\"height:5px;background:#808080\"></div>",
        color("#f00", "2"),
        color("#0f0", "auto"),
        color("#00f", "-1"),
        color("#ff0", "1")
    );
    let d = lines(&html);
    let at = |c: &str| pos(&d, c);
    assert!(at("#0000ffff") < at("#808080ff"), "negative below the flow: {d:#?}");
    assert!(at("#808080ff") < at("#00ff00ff"), "{d:#?}");
    assert!(at("#00ff00ff") < at("#ffff00ff") && at("#ffff00ff") < at("#ff0000ff"), "{d:#?}");
}

#[test]
fn equal_z_index_keeps_tree_order() {
    let d = lines(
        "<div style=\"position:relative;z-index:1;height:5px;background:#f00\"></div>\
         <div style=\"position:relative;z-index:1;height:5px;background:#0f0\"></div>\
         <div style=\"position:relative;height:5px;background:#00f\"></div>",
    );
    assert!(pos(&d, "#0000ffff") < pos(&d, "#ff0000ff") && pos(&d, "#ff0000ff") < pos(&d, "#00ff00ff"), "{d:#?}");
}

#[test]
fn a_context_paints_its_own_background_below_its_negative_children() {
    let d = lines(
        "<div style=\"position:relative;z-index:0;height:20px;background:#f00\">\
         <div style=\"position:absolute;z-index:-1;top:0;left:0;width:5px;height:5px;background:#00f\"></div>x</div>",
    );
    assert!(pos(&d, "#ff0000ff") < pos(&d, "#0000ffff") && pos(&d, "#0000ffff") < pos(&d, "text"), "{d:#?}");
}

#[test]
fn what_the_outer_context_paints_after_a_sticky_in_an_inner_one_goes_over_it() {
    // The sticky box is in the context of `#in` (z-index 0); the header (z-index 3) is painted after that context
    // and must be painted over the sticky box again: the overlay's range reaches the end of the page list.
    let (list, _) = build(
        "<div style=\"position:relative;z-index:0\" id=in><div style=\"position:sticky;top:0;height:50px;background:#00f\"></div></div>\
         <div style=\"position:absolute;top:0;left:0;z-index:3;width:20px;height:20px;background:#f00\"></div>",
        800.0,
        600.0,
    );
    let ov = &list.overlays[0];
    assert!(ov.at < ov.until && ov.until == list.items.len(), "{} {} {}", ov.at, ov.until, list.items.len());
}

#[test]
fn box_shadow_becomes_shadow_items_around_the_background() {
    let d = lines("<div style=\"width:10px;height:10px;background:#00f;box-shadow:2px 3px 4px 1px red, inset 0 0 3px #000\"></div>");
    let at = |p: &str| d.iter().position(|l| l.starts_with(p));
    let (shadow, rect) = (at("shadow").expect("shadow"), d.iter().position(|l| l.starts_with("rect") && l.contains("#0000ffff")).unwrap());
    let inset = at("insetshadow").expect("inset shadow");
    // The outer shadow is under the background, the inset one over it (and under the border).
    assert!(shadow < rect && rect < inset, "{d:#?}");
    assert!(d[shadow].contains("2,3") && d[shadow].contains("blur=4") && d[shadow].contains("spread=1") && d[shadow].contains("#ff0000ff"), "{}", d[shadow]);
    assert!(d[inset].contains("blur=3") && d[inset].contains("#000000ff"), "{}", d[inset]);
    assert_eq!(d.iter().filter(|l| l.starts_with("shadow")).count(), 1, "{d:#?}");
}

#[test]
fn an_inset_shadow_covers_the_padding_box_not_the_border() {
    let d = lines("<div style=\"width:10px;height:10px;border:2px solid #0f0;box-shadow:inset 0 1px 2px #000\"></div>");
    // Border box 14x14 at 0,0: the inner shadow is painted in the padding box, 2 px in.
    let inset = d.iter().find(|l| l.starts_with("insetshadow")).expect("inset shadow");
    assert!(inset.contains("2,2 10x10"), "{inset}");
    assert!(inset.contains("0,1") && inset.contains("blur=2"), "{inset}");
}

#[test]
fn outline_becomes_a_border_item_outside_the_box() {
    let d = lines("<div style=\"width:20px;height:10px;border:2px solid #000;outline:3px solid #f00;outline-offset:2px\"></div>");
    // Border box 24x14 at 0,0; the ring runs from 2 to 5 px outside it.
    assert!(has_line(&d, "border -5,-5 34x24 3 solid #ff0000ff"), "{d:#?}");
    // The outline is painted after the border, so it is not hidden by it.
    let border = d.iter().rposition(|l| l == "border 0,0 24x14 2 solid #000000ff").expect("border");
    assert!(border < pos(&d, "#ff0000ff"), "{d:#?}");
}

#[test]
fn outline_follows_the_border_radius_and_needs_a_style_and_a_width() {
    let d = lines("<div style=\"width:40px;height:40px;border-radius:4px;outline:2px solid #f00\"></div>");
    let ring = d.iter().find(|l| l.starts_with("border -2,-2")).expect("ring");
    assert!(ring.contains("r=6"), "{ring}");
    let d = lines("<div style=\"width:40px;height:40px;outline:0 solid #f00\"></div>");
    assert!(!d.iter().any(|l| l.contains("#ff0000ff")), "no outline at width 0: {d:#?}");
    let d = lines("<div style=\"width:40px;height:40px;outline:2px none #f00\"></div>");
    assert!(!d.iter().any(|l| l.contains("#ff0000ff")), "no outline without a style: {d:#?}");
    let d = lines("<div style=\"width:40px;height:40px;outline:2px solid\"></div>");
    assert!(d.iter().any(|l| l.starts_with("border -2,-2") && l.contains("#000000ff")), "currentcolor: {d:#?}");
}

#[test]
fn text_shadow_adds_text_items_before_the_text() {
    let d = lines("<p style=\"margin:0;color:#00f;text-shadow:2px 2px #f00, 0 0 4px #0f0\">Hi</p>");
    let first_text = d.iter().position(|l| l.starts_with("text ") && l.contains("#0000ffff")).expect("text");
    let sharp = d.iter().position(|l| l.starts_with("text ") && l.contains("#ff0000ff")).expect("sharp shadow");
    let blurred = d.iter().position(|l| l.starts_with("textshadow") && l.contains("blur=4")).expect("blurred shadow");
    assert!(blurred < sharp && sharp < first_text, "{d:#?}");
}

#[test]
fn gradient_backgrounds_become_gradient_items_between_the_color_and_the_border() {
    let d = lines("<div style=\"width:20px;height:10px;background-color:#00f;background-image:linear-gradient(red, blue), radial-gradient(circle, #fff, #000);border:1px solid #000\"></div>");
    let at = |p: &str| d.iter().position(|l| l.starts_with(p)).unwrap_or_else(|| panic!("{p}: {d:#?}"));
    let (rect, border) = (at("rect"), at("border"));
    let grads: Vec<usize> = d.iter().enumerate().filter(|(_, l)| l.starts_with("gradient")).map(|(i, _)| i).collect();
    assert_eq!(grads.len(), 2, "{d:#?}");
    assert!(rect < grads[0] && grads[1] < border, "{d:#?}");
    // The last layer is painted first.
    assert!(d[grads[0]].starts_with("gradient radial") && d[grads[1]].starts_with("gradient linear"), "{d:#?}");
}

#[test]
fn z_index_applies_to_flex_items_without_position() {
    // apple.com: `.tile-ctas { z-index: 3 }` (a flex item) must paint over the later absolutely positioned image wrapper.
    let d = lines(
        "<div style=\"display:flex;position:relative;height:20px\">\
         <div style=\"z-index:3;width:10px;height:10px;background:#f00\"></div>\
         <div style=\"position:absolute;top:0;left:0;width:10px;height:10px;background:#00f\"></div></div>",
    );
    assert!(pos(&d, "#0000ffff") < pos(&d, "#ff0000ff"), "{d:#?}");
}

#[test]
fn a_dark_page_without_a_background_has_the_dark_canvas() {
    let d = lines("<style>:root{color-scheme:dark}</style><p>x</p>");
    assert_eq!(d[0], "canvas #121212ff");
    let d = lines("<style>:root{color-scheme:dark}body{background:#f00}</style><p>x</p>");
    assert_eq!(d[0], "canvas #ff0000ff");
    // Only the root element decides.
    let d = lines("<div style=\"color-scheme:dark\">x</div>");
    assert_eq!(d[0], "canvas #00000000");
}

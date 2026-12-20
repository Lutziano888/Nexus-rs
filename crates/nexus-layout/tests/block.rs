mod common;

use common::{el, fonts, lay, lay_w, rect, styled};
use nexus_layout::{build_box_tree, layout};

#[test]
fn auto_width_fills_container() {
    let l = lay("<div id=a style=\"margin:0 10px;padding:5px;border:2px solid\"></div>");
    assert_eq!(rect(&l, "a"), (10.0, 0.0, 780.0, 14.0));
}

#[test]
fn auto_margins_center() {
    let l = lay("<div style=\"width:200px\"><div id=a style=\"width:100px;margin:0 auto;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (50.0, 0.0, 100.0, 10.0));
}

#[test]
fn over_constrained_ignores_margin_right() {
    let l = lay(
        "<div style=\"width:200px\"><div id=a style=\"width:150px;margin-left:100px;margin-right:100px;height:1px\"></div></div>",
    );
    assert_eq!(rect(&l, "a"), (100.0, 0.0, 150.0, 1.0));
}

#[test]
fn auto_margins_never_negative() {
    let l = lay("<div style=\"width:200px\"><div id=a style=\"width:300px;margin:0 auto;height:1px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 0.0);
    let l = lay("<div style=\"width:200px\"><div id=a style=\"width:300px;margin-left:auto;height:1px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 0.0);
    let l = lay("<div style=\"width:200px\"><div id=a style=\"width:50px;margin-left:auto;margin-right:20px;height:1px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 130.0);
}

#[test]
fn box_sizing() {
    let l = lay(
        "<div id=a style=\"width:100px;padding:10px;border:5px solid;box-sizing:border-box\"></div>\
         <div id=b style=\"width:100px;padding:10px;border:5px solid\"></div>\
         <div id=c style=\"width:10px;padding:10px;box-sizing:border-box\"></div>\
         <div id=d style=\"height:10px;padding:2px;border:1px solid;box-sizing:border-box\"></div>",
    );
    assert_eq!(rect(&l, "a").2, 100.0);
    assert_eq!(rect(&l, "b").2, 130.0);
    assert_eq!(rect(&l, "c").2, 20.0);
    assert_eq!(rect(&l, "d").3, 10.0);
}

#[test]
fn min_max_width() {
    let l = lay("<div id=a style=\"width:50%;max-width:300px\"></div><div id=b style=\"width:100px;min-width:500px;max-width:200px\"></div>");
    assert_eq!(rect(&l, "a").2, 300.0);
    assert_eq!(rect(&l, "b").2, 500.0);
    let l = lay("<div id=a style=\"max-width:300px;margin:0 auto\"></div>");
    assert_eq!(rect(&l, "a"), (250.0, 0.0, 300.0, 0.0));
}

#[test]
fn percentage_heights() {
    let l = lay("<div style=\"height:200px\"><div id=a style=\"height:50%\"></div></div><div><div id=b style=\"height:50%\"></div></div>");
    assert_eq!(rect(&l, "a").3, 100.0);
    assert_eq!(rect(&l, "b").3, 0.0);
    let l = lay("<style>html,body{height:100%}</style><div id=c style=\"height:50%\"></div>");
    assert_eq!(rect(&l, "c").3, 300.0);
    let l = lay("<div style=\"height:100px\"><div id=d style=\"min-height:50%;max-height:20%\"></div></div>");
    assert_eq!(rect(&l, "d").3, 50.0, "min-height wins over max-height");
}

#[test]
fn sibling_margins_collapse() {
    for (mb, mt, y) in [(20, 30, 40.0), (20, -5, 25.0), (-10, -20, -10.0)] {
        let l = lay(&format!(
            "<div style=\"height:10px;margin-bottom:{mb}px\"></div><div id=b style=\"height:10px;margin-top:{mt}px\"></div>"
        ));
        assert_eq!(rect(&l, "b").1, y, "margins {mb} / {mt}");
    }
}

#[test]
fn parent_and_first_child_collapse() {
    let l = lay("<div id=p style=\"margin-top:10px\"><div id=c style=\"margin-top:20px;height:5px\"></div></div>");
    assert_eq!((rect(&l, "p").1, rect(&l, "c").1), (20.0, 20.0));
    let l = lay("<div id=p style=\"margin-top:10px;padding-top:1px\"><div id=c style=\"margin-top:20px;height:5px\"></div></div>");
    assert_eq!((rect(&l, "p").1, rect(&l, "c").1), (10.0, 31.0));
}

#[test]
fn parent_and_last_child_collapse() {
    let l = lay("<div id=p><div style=\"height:5px;margin-bottom:20px\"></div></div><div id=n style=\"height:1px\"></div>");
    assert_eq!(rect(&l, "p").3, 5.0);
    assert_eq!(rect(&l, "n").1, 25.0);
    // With bottom padding the child's margin stays inside.
    let l = lay("<div id=p style=\"padding-bottom:1px\"><div style=\"height:5px;margin-bottom:20px\"></div></div>");
    assert_eq!(rect(&l, "p").3, 26.0);
}

#[test]
fn empty_block_collapses_through() {
    let l = lay(
        "<div style=\"height:1px\"></div><div id=e style=\"margin:10px 0 30px\"></div><div id=n style=\"height:1px;margin-top:20px\"></div>",
    );
    assert_eq!(rect(&l, "n").1, 31.0);
    assert_eq!(rect(&l, "e").1, 11.0, "placed as if it had a bottom border");
    // A parent of only empty children collapses through as well.
    let l = lay(
        "<div style=\"height:1px\"></div><div id=p><div style=\"margin:10px 0\"></div></div><div id=n style=\"height:1px;margin-top:5px\"></div>",
    );
    assert_eq!(rect(&l, "n").1, 11.0);
    assert_eq!(rect(&l, "p").3, 0.0);
}

#[test]
fn bfc_root_contains_margins() {
    for style in ["display:flow-root", "overflow:hidden"] {
        let l = lay(&format!("<div id=p style=\"{style}\"><div style=\"margin-top:20px;height:5px\"></div></div>"));
        assert_eq!((rect(&l, "p").1, rect(&l, "p").3), (0.0, 25.0), "{style}");
    }
}

#[test]
fn out_of_flow_takes_no_space() {
    let l = lay(
        "<div style=\"height:10px\"></div><div id=o style=\"position:absolute;height:50px\"></div><div id=n style=\"height:1px\"></div>",
    );
    assert_eq!(rect(&l, "o").1, 10.0);
    assert_eq!(rect(&l, "n").1, 10.0);
}

#[test]
fn relative_offsets() {
    let l = lay(
        "<div id=a style=\"position:relative;left:10px;top:5px;height:10px\"><div id=c style=\"height:1px\"></div></div>\
         <div id=b style=\"height:1px\"></div>\
         <div id=r style=\"position:relative;right:10px;bottom:5px;height:1px\"></div>",
    );
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (10.0, 5.0));
    assert_eq!((rect(&l, "c").0, rect(&l, "c").1), (10.0, 5.0), "children move along");
    assert_eq!(rect(&l, "b").1, 10.0);
    assert_eq!((rect(&l, "r").0, rect(&l, "r").1), (-10.0, 6.0));
}

#[test]
fn nested_padding_and_borders_offset_children() {
    let l = lay("<div style=\"margin:3px;padding:4px;border:1px solid\"><div id=c style=\"margin-left:2px;height:1px\"></div></div>");
    assert_eq!(rect(&l, "c"), (10.0, 8.0, 782.0, 1.0));
}

#[test]
fn extreme_values_stay_finite() {
    let l = lay("<div id=a style=\"width:1e30px;height:1e40px;margin-left:-1e40px;padding:1e30px\"></div><div id=b></div>");
    let (x, y, w, h) = rect(&l, "a");
    assert!([x, y, w, h].iter().all(|v| v.is_finite()), "{:?}", (x, y, w, h));
    assert!(w >= 33_554_428.0);
    assert!(rect(&l, "b").1.is_finite());
    let l = lay_w("<div id=a style=\"padding:10px\"><div id=c style=\"margin:0 -1e30px\"></div></div>", 0.0);
    let (x, y, w, h) = rect(&l, "c");
    assert!([x, y, w, h].iter().all(|v| v.is_finite()), "{:?}", (x, y, w, h));
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let (doc, styles) = styled(&format!("{}x{}", "<div>".repeat(5000), "</div>".repeat(5000)));
            let mut tree = build_box_tree(&doc, &styles, &mut fonts());
            layout(&mut tree, 800.0, 600.0);
            let outer = tree.element_rects()[&doc.find_first("div").expect("outer div")];
            assert!(outer.width.is_finite() && outer.height.is_finite());
            assert_eq!(outer.width, 800.0);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn dump_shows_geometry() {
    let l = lay("<div id=a style=\"width:100.5px;height:20px\"></div>");
    assert_eq!(l.tree.dump(&l.doc, el(&l, "a")), "block div 0,0 100.5x20");
}

#[test]
fn anonymous_blocks_have_no_edges() {
    let l = lay("<div id=a>x<p style=\"margin:0\">y</p>z</div>");
    assert_eq!(rect(&l, "a").3, 30.0, "three lines, no borders around the anonymous blocks");
}

#[test]
fn webkit_center_centers_block_children_with_a_width() {
    let l = lay("<div style=\"width:200px;text-align:-webkit-center\"><div id=a style=\"width:100px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (50.0, 0.0, 100.0, 10.0));
    // Inherited through a block that fills its parent; a table (shrink to fit) is centered too.
    let l = lay(
        "<center style=\"display:block;width:200px\"><form><table id=t><tr><td style=\"width:40px;height:10px\"></td></tr></table></form></center>",
    );
    let (x, _, w, _) = rect(&l, "t");
    assert!(w < 200.0 && (x - (200.0 - w) / 2.0).abs() <= 1.0, "x={x} w={w}");
    // A plain `text-align: center` leaves block boxes where they are.
    let l = lay("<div style=\"width:200px;text-align:center\"><div id=a style=\"width:100px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 0.0);
}

#[test]
fn logical_properties_map_onto_the_physical_ones() {
    let l = lay(
        "<div id=a style=\"margin-inline:10px 20px;margin-block-start:5px;padding-inline-start:7px;inline-size:100px;block-size:30px\"></div>\
         <div id=p style=\"position:relative;height:50px\"><span id=s style=\"position:absolute;inset-inline-start:15px;inset-block:3px 4px;width:10px\"></span></div>\
         <div id=b style=\"border-inline:2px solid red;width:50px;height:10px\"></div>",
    );
    // left margin 10, top margin 5, size 100x30 (+7px left padding)
    assert_eq!(rect(&l, "a"), (10.0, 5.0, 107.0, 30.0));
    let s = rect(&l, "s");
    assert_eq!((s.0, s.2), (15.0, 10.0));
    let b = rect(&l, "b");
    assert_eq!(b.2, 54.0, "border-inline gives both sides a border");
}

#[test]
fn css_nesting_is_written_out_with_the_parent_selector() {
    let l = lay(
        "<style>.a{display:block;width:100px;height:10px;\
         & .b{display:block;width:50px;height:10px}\
         .c{display:block;height:7px}\
         &::after{content:\"\";display:block;width:100%;height:5px}}\
         .d{display:block;width:40px;height:4px;@media (min-width:100px){width:80px}}\
         .e,.f{display:block;height:3px;&:not(.x){width:20px}}</style>\
         <div class=a id=a><span class=b id=b></span><div class=c id=c></div></div><div class=d id=d></div><div class=f id=f></div>",
    );
    assert_eq!(rect(&l, "b").2, 50.0, "`& .b`");
    assert_eq!(rect(&l, "c").3, 7.0, "implicit descendant");
    assert_eq!(rect(&l, "d").2, 80.0, "nested @media");
    assert_eq!(rect(&l, "f").2, 20.0, "`&:not()` in a list");
}

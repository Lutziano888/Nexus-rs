mod common;

use common::*;
use nexus_dom::{Document, NodeId};
use nexus_paint::{element_top, hit_test};

fn by_id(doc: &Document, id: &str) -> NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(id)).expect("element with id")
}

/// The id of the element hit at (`x`, `y`) in `BASE` + `html` (800 × 600), `None` without a hit or an id.
fn hit(html: &str, x: f32, y: f32) -> Option<String> {
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    hit_test(&tree, x, y).map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned())
}

#[test]
fn text_in_a_link_hits_the_link() {
    // Every character is 10 × 10 px: "ab" covers 0..20, " cd" 20..50.
    let html = "<p id=p style=\"margin:0\"><a id=l>ab</a> cd</p>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("l"));
    assert_eq!(hit(html, 15.0, 9.0).as_deref(), Some("l"));
    assert_eq!(hit(html, 35.0, 5.0).as_deref(), Some("p"));
    // Beside the text: the paragraph's own box.
    assert_eq!(hit(html, 300.0, 5.0).as_deref(), Some("p"));
}

#[test]
fn text_in_nested_inlines_hits_the_innermost() {
    let html = "<p id=p style=\"margin:0\"><a id=l>a<b id=b>b</b>c</a></p>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("l"));
    assert_eq!(hit(html, 15.0, 5.0).as_deref(), Some("b"));
    assert_eq!(hit(html, 25.0, 5.0).as_deref(), Some("l"));
}

#[test]
fn block_in_a_link_hits_the_block() {
    let html = "<a id=l><div id=d style=\"height:20px\">x</div></a>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("d"));
    assert_eq!(hit(html, 300.0, 15.0).as_deref(), Some("d"));
}

#[test]
fn anonymous_blocks_count_for_the_element_above() {
    // "a" and "c" are in anonymous blocks beside the paragraph.
    let html = "<div id=d>a<p id=p style=\"margin:0\">b</p>c</div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("d"));
    assert_eq!(hit(html, 300.0, 5.0).as_deref(), Some("d"));
    assert_eq!(hit(html, 5.0, 15.0).as_deref(), Some("p"));
    assert_eq!(hit(html, 5.0, 25.0).as_deref(), Some("d"));
}

#[test]
fn positioned_box_wins_over_flow() {
    let html = "<div style=\"height:50px\">x</div><div id=o style=\"position:relative;top:-50px;height:50px\"></div>";
    assert_eq!(hit(html, 5.0, 10.0).as_deref(), Some("o"));
    // A later positioned box wins over an earlier one; a block in flow painted after it does not.
    let html = "<div id=a style=\"position:relative;height:20px\"></div>\
                <div id=b style=\"position:relative;margin-top:-10px;height:20px\"></div>\
                <div id=c style=\"margin-top:-20px;height:20px\">x</div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("a"));
    assert_eq!(hit(html, 5.0, 15.0).as_deref(), Some("b"));
    assert_eq!(hit(html, 5.0, 25.0).as_deref(), Some("b"));}

#[test]
fn translucent_box_is_painted_last() {
    let html = "<div id=t style=\"opacity:0.5;height:20px\"></div><div id=f style=\"margin-top:-20px\">x</div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("t"));
    // Invisible overlays are still hit, as in Chrome.
    let html = "<div id=f style=\"height:20px\">x</div>\
                <div id=t style=\"opacity:0;margin-top:-20px;height:20px\"></div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("t"));
}

#[test]
fn hidden_boxes_are_not_hit() {
    let html = "<div id=o style=\"height:20px\"><div id=h style=\"visibility:hidden;height:20px\"></div></div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("o"));
    let html = "<p id=p style=\"margin:0\"><span id=s style=\"visibility:hidden\">ab</span></p>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("p"));
}

#[test]
fn pointer_events_none_falls_through() {
    // The link ignores the mouse: the point counts for the box below it.
    let html = "<div id=o style=\"height:40px\"><a id=l href=#x style=\"pointer-events:none\">ab</a></div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("o"));
    // A child that sets `pointer-events:auto` again is hit.
    let html = "<div id=o style=\"pointer-events:none;height:40px\"><a id=l href=#x style=\"pointer-events:auto\">ab</a></div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("l"));
    // The property is inherited: plain text in such a box is not hit either, the box itself is (its own value is
    // `auto` there, so it stays).
    let html = "<div id=o style=\"height:40px\"><p id=p style=\"margin:0;pointer-events:none\">ab</p></div>";
    assert_eq!(hit(html, 5.0, 5.0).as_deref(), Some("o"));
}

#[test]
fn points_outside_hit_nothing() {
    let html = "<div style=\"height:20px\">x</div>";
    assert_eq!(hit(html, -5.0, -5.0), None);
    assert_eq!(hit(html, 5.0, 1e9), None);
    assert_eq!(hit(html, f32::NAN, 5.0), None);
    assert_eq!(hit(html, 5.0, f32::INFINITY), None);
    assert_eq!(hit(html, f32::NEG_INFINITY, f32::NAN), None);
}

#[test]
fn element_top_of_blocks_and_inlines() {
    let html = "<div style=\"height:30px\"></div><p id=b style=\"margin:0\">x <span id=s>y</span></p>\
                <span style=display:none id=n>z</span>\
                <p style=\"margin:0\"><a id=a style=\"vertical-align:top\">w</a></p>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    assert_eq!(element_top(&tree, by_id(&doc, "b")), Some(30.0));
    assert_eq!(element_top(&tree, by_id(&doc, "s")), Some(30.0));
    assert_eq!(element_top(&tree, by_id(&doc, "n")), None);
    assert_eq!(element_top(&tree, by_id(&doc, "a")), Some(40.0));
}

#[test]
fn element_top_of_an_inline_on_a_later_line() {
    // 30 px wide: "aa bb" breaks after "aa"; the span starts on the second line.
    let html = "<p style=\"margin:0;width:30px\">aa <span id=s>bb</span></p>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    assert_eq!(element_top(&tree, by_id(&doc, "s")), Some(10.0));
}

#[test]
fn screen_reader_text_is_not_hit() {
    let html = "<div id=p style=\"height:50px\"><a id=l href=#x style=\"position:absolute;left:0;top:0;\
                width:1px;height:1px;overflow:hidden\">Skip</a></div>";
    assert_eq!(hit(html, 0.5, 0.5).as_deref(), Some("p"));
}

#[test]
fn floats_are_hit_over_the_block_they_overlap() {
    let html = "<div id=a style=\"height:50px\"></div><div id=f style=\"float:left;width:30px;height:20px;margin-top:-30px\"></div>";
    assert_eq!(hit(html, 10.0, 30.0).as_deref(), Some("f"));
    assert_eq!(hit(html, 100.0, 30.0).as_deref(), Some("a"));
}

#[test]
fn hit_fixed_after_scroll() {
    let html = "<div id=a style=\"height:2000px\"></div>\
                <div id=f style=\"position:fixed;top:0;left:0;width:100px;height:20px\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    // Unscrolled: the bar at the top. Scrolled by 500: window row 10 is page row 510, the bar is there.
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 10.0, 0.0, 600.0)).as_deref(), Some("f"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 510.0, 500.0, 600.0)).as_deref(), Some("f"));
    // The page under it, and the place the bar has left.
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 540.0, 500.0, 600.0)).as_deref(), Some("a"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 10.0, 500.0, 600.0)).as_deref(), Some("a"));
    // Without scroll awareness `hit_test` finds it where the layout put it.
    assert_eq!(id(hit_test(&tree, 10.0, 10.0)).as_deref(), Some("f"));
}

#[test]
fn fixed_boxes_are_hit_by_z_index_not_by_tree_order() {
    // A dialog that comes first in the tree but has the higher `z-index` is above the backdrop after it.
    let html = "<div id=a style=\"height:2000px\"></div>\
                <div id=dlg style=\"position:fixed;top:100px;left:100px;width:200px;height:100px;z-index:103\"><button id=b style=\"width:100px;height:30px\">x</button></div>\
                <div id=bd style=\"position:fixed;top:0;left:0;width:800px;height:600px;z-index:102\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 110.0, 110.0, 0.0, 600.0)).as_deref(), Some("b"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 250.0, 150.0, 0.0, 600.0)).as_deref(), Some("dlg"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 500.0, 400.0, 0.0, 600.0)).as_deref(), Some("bd"));
    // The same with the roles of tree order and z-index swapped: the later one with the higher z-index wins.
    let html = "<div id=a style=\"height:2000px\"></div>\
                <div id=bd style=\"position:fixed;top:0;left:0;width:800px;height:600px;z-index:1\"></div>\
                <div id=dlg style=\"position:fixed;top:100px;left:100px;width:200px;height:100px;z-index:5\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 150.0, 150.0, 0.0, 600.0)).as_deref(), Some("dlg"));
}

#[test]
fn a_positioned_box_above_a_fixed_backdrop_is_hit() {
    // The dialog is not fixed itself but has the higher `z-index`; the fixed backdrop is later in the tree.
    let html = "<div id=a style=\"height:2000px\"></div>\
                <div id=dlg style=\"position:absolute;top:100px;left:100px;width:200px;height:100px;z-index:5\"><button id=b style=\"width:100px;height:30px\">x</button></div>\
                <div id=bd style=\"position:fixed;top:0;left:0;width:800px;height:600px;z-index:1\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 110.0, 110.0, 0.0, 600.0)).as_deref(), Some("b"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 500.0, 400.0, 0.0, 600.0)).as_deref(), Some("bd"));
    // The reverse: a fixed box with the higher `z-index` covers the positioned one.
    let html = "<div id=dlg style=\"position:absolute;top:100px;left:100px;width:200px;height:100px;z-index:1\"></div>\
                <div id=bd style=\"position:fixed;top:0;left:0;width:800px;height:600px;z-index:5\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 150.0, 150.0, 0.0, 600.0)).as_deref(), Some("bd"));
}

#[test]
fn a_fixed_dialog_inside_a_positioned_parent_is_above_a_later_backdrop() {
    // Like YouTube's consent dialog: the dialog (z 2202) is inside `ytd-app` (absolute, z auto), the backdrop
    // (z 2201) comes later under the body.
    let html = "<div id=app style=\"position:absolute;top:0;left:0;width:800px;height:600px\">\
                <div id=dlg style=\"position:fixed;top:100px;left:100px;width:300px;height:200px;z-index:2202\"><button id=b style=\"width:100px;height:30px\">x</button></div></div>\
                <div id=bd style=\"position:fixed;top:0;left:0;width:800px;height:600px;z-index:2201\"></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 110.0, 110.0, 0.0, 600.0)).as_deref(), Some("b"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 350.0, 250.0, 0.0, 600.0)).as_deref(), Some("dlg"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 600.0, 500.0, 0.0, 600.0)).as_deref(), Some("bd"));
}

#[test]
fn hit_sticky_while_stuck() {
    let html = "<div style=\"height:50px\"></div><div id=p style=\"height:500px\">\
                <div id=s style=\"position:sticky;top:0;height:10px;width:100px\"></div></div>";
    let (doc, tree, _) = lay(html, 800.0, 600.0);
    let id = |n: Option<nexus_dom::NodeId>| n.map(|n| doc.attr(n, "id").unwrap_or("<no id>").to_owned());
    // Stuck at scroll 100: it is at page row 100..110.
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 105.0, 100.0, 600.0)).as_deref(), Some("s"));
    assert_eq!(id(nexus_paint::hit_test_scrolled(&tree, 10.0, 55.0, 100.0, 600.0)).as_deref(), Some("p"));
}

#[test]
fn overflow_clips_what_is_hit() {
    let html = "<div id=a style=\"overflow:hidden;width:50px;height:20px\">\
                <div id=b style=\"height:100px\"></div></div><div id=c style=\"height:100px\"></div>";
    assert_eq!(hit(html, 10.0, 10.0).as_deref(), Some("b"));
    // Below the clip the child is cut off: the page behind it is hit.
    assert_eq!(hit(html, 10.0, 60.0).as_deref(), Some("c"));
    assert_eq!(hit(html, 100.0, 10.0).as_deref(), Some("<no id>"), "right of the box: the body");
}

#[test]
fn positioned_boxes_are_clipped_only_by_their_containing_blocks() {
    let cut = "<div id=a style=\"position:relative;overflow:hidden;width:50px;height:20px\">\
               <div id=p style=\"position:absolute;top:0;left:0;width:200px;height:200px\"></div></div><div id=c style=\"height:300px\"></div>";
    assert_eq!(hit(cut, 10.0, 10.0).as_deref(), Some("p"));
    assert_eq!(hit(cut, 100.0, 100.0).as_deref(), Some("c"));
    let free = "<div id=a style=\"overflow:hidden;width:50px;height:20px\">\
                <div id=p style=\"position:absolute;top:0;left:0;width:200px;height:200px\"></div></div>";
    assert_eq!(hit(free, 100.0, 100.0).as_deref(), Some("p"));
}

#[test]
fn rounded_clip_cuts_the_corner_hit() {
    let html = "<div id=a style=\"overflow:hidden;width:40px;height:40px;border-radius:20px\"><div id=b style=\"height:40px\"></div></div>";
    assert_eq!(hit(html, 20.0, 20.0).as_deref(), Some("b"));
    assert_eq!(hit(html, 1.0, 1.0).as_deref(), Some("a"));
}

#[test]
fn z_index_decides_which_positioned_box_is_hit() {
    let html = "<div id=hi style=\"position:absolute;z-index:2;top:0;left:0;width:30px;height:30px\"></div>\
                <div id=lo style=\"position:absolute;z-index:1;top:0;left:0;width:30px;height:30px\"></div>\
                <div id=neg style=\"position:absolute;z-index:-1;top:0;left:40px;width:30px;height:30px\"></div>\
                <div id=flow style=\"height:50px\"></div>";
    assert_eq!(hit(html, 10.0, 10.0).as_deref(), Some("hi"));
    // A negative z-index is under the in-flow block.
    assert_eq!(hit(html, 50.0, 10.0).as_deref(), Some("flow"));
}

#[test]
fn a_turned_box_is_hit_where_it_is_painted() {
    // 100 × 20 at (0, 0), turned 90° about its center (50, 10): it stands upright over x 40..60, y -40..60.
    let html = "<body style='margin:0'><div id=a style='width:100px;height:20px;transform:rotate(90deg)'><span id=s>x</span></div><div id=b style='height:100px'></div>";
    assert_eq!(hit(html, 50.0, 50.0).as_deref(), Some("a"), "below the original box, on the turned one");
    assert_eq!(hit(html, 90.0, 10.0).as_deref(), Some("<no id>"), "where it was, it is not any more");
    assert_eq!(hit(html, 50.0, 70.0).as_deref(), Some("b"), "past the turned box");
}

#[test]
fn a_scaled_box_is_hit_over_its_larger_area() {
    let html = "<body style='margin:0'><div id=a style='width:10px;height:10px;transform:scale(3);transform-origin:0 0'></div>";
    assert_eq!(hit(html, 25.0, 25.0).as_deref(), Some("a"));
    assert_eq!(hit(html, 35.0, 5.0).as_deref(), Some("<no id>"), "the body, beside it");
}

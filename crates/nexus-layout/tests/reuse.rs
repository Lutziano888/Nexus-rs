//! A box that is asked for the same input again keeps its geometry: the result is what laying everything out
//! again gives.

mod common;

use common::{fonts, styled};
use nexus_layout::{build_box_tree, layout_with};

fn same(html: &str) {
    for w in [800.0, 333.0] {
        let (doc, styles) = styled(html);
        let mut a = build_box_tree(&doc, &styles, &mut fonts());
        let mut b = build_box_tree(&doc, &styles, &mut fonts());
        layout_with(&mut a, w, 600.0, true);
        layout_with(&mut b, w, 600.0, false);
        assert_eq!(a.boxes.len(), b.boxes.len());
        for (i, (x, y)) in a.boxes.iter().zip(&b.boxes).enumerate() {
            assert_eq!(format!("{:?}", x.geo), format!("{:?}", y.geo), "box {i} {:?} at width {w}", x.source);
        }
        for (i, (x, y)) in a.inlines.iter().zip(&b.inlines).enumerate() {
            assert_eq!(format!("{:?}{:?}", x.lines, x.frags), format!("{:?}{:?}", y.lines, y.frags), "text block {i} at width {w}");
        }
    }
}

#[test]
fn nested_flex_with_text() {
    same(
        "<div style='display:flex'><div style='display:flex;flex-direction:column;flex:1'>\
           <div style='display:flex'><span>some words that wrap around in a narrow box</span><div style='flex:1'>more text here</div></div>\
           <div style='display:flex;justify-content:space-between'><b>one</b><i>two two</i><u>three</u></div>\
         </div><div style='display:flex;width:120px;flex:none'><p>side bar with words</p></div></div>",
    );
}

#[test]
fn grid_table_and_floats() {
    same(
        "<div style='display:grid;grid-template-columns:1fr 2fr;gap:5px'><div>a b c d e f g</div><div style='display:flex'><span>x y z</span></div></div>\
         <table><tr><td>cell one</td><td><div style='display:flex'>cell two is longer</div></td></tr></table>\
         <div style='float:left;width:100px'>float</div><div style='overflow:hidden'>beside the float some text</div>",
    );
}

#[test]
fn out_of_flow_and_positioned_boxes() {
    same(
        "<div style='position:relative;display:flex;height:100px'><div style='position:absolute;right:0;top:0;width:50px;height:20px'>x</div>\
         <div style='display:flex;flex:1'><span>in flow text</span></div></div>\
         <div style='position:relative'><div style='display:flex'><p style='position:absolute;left:10px'>abs</p>text</div></div>",
    );
}

mod common;

use common::{lay, rect};

fn grid(style: &str, items: &str) -> String {
    format!("<div id=c style=\"display:grid;width:300px;{style}\">{items}</div>")
}

fn cell(id: &str, style: &str) -> String {
    format!("<div id={id} style=\"{style}\"></div>")
}

#[test]
fn fixed_and_fraction_columns() {
    let l = lay(&grid(
        "grid-template-columns:50px 1fr 2fr",
        &(cell("a", "height:10px") + &cell("b", "height:10px") + &cell("d", "height:10px")),
    ));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 50.0, 10.0));
    assert_eq!(rect(&l, "b"), (50.0, 0.0, 250.0 / 3.0, 10.0));
    assert!((rect(&l, "d").0 - (50.0 + 250.0 / 3.0)).abs() < 0.01);
    assert!((rect(&l, "d").2 - 500.0 / 3.0).abs() < 0.01);
}

#[test]
fn rows_follow_the_items_and_wrap() {
    let l = lay(&grid(
        "grid-template-columns:100px 100px",
        &(cell("a", "height:10px") + &cell("b", "height:30px") + &cell("d", "height:20px") + &cell("e", "height:5px")),
    ));
    // Row 1 is as high as the highest item, row 2 starts below it.
    assert_eq!(rect(&l, "d").1, 30.0);
    assert_eq!(rect(&l, "e"), (100.0, 30.0, 100.0, 5.0));
    assert_eq!(rect(&l, "c").3, 50.0);
}

#[test]
fn repeat_and_gaps() {
    let l = lay(&grid(
        "grid-template-columns:repeat(3, 1fr);gap:10px 20px",
        &(cell("a", "height:10px") + &cell("b", "height:10px") + &cell("d", "height:10px") + &cell("e", "height:10px")),
    ));
    // (300 - 2 * 20) / 3 = 86.67 wide, 20 px between columns, 10 px between rows.
    assert!((rect(&l, "a").2 - 260.0 / 3.0).abs() < 0.01);
    assert!((rect(&l, "b").0 - (260.0 / 3.0 + 20.0)).abs() < 0.01);
    assert_eq!(rect(&l, "e").1, 20.0);
}

#[test]
fn explicit_placement_and_span() {
    let l = lay(&grid(
        "grid-template-columns:repeat(3, 100px);grid-template-rows:20px 20px",
        &(cell("a", "grid-column:1 / 3;height:5px") + &cell("b", "grid-column:3;grid-row:1 / span 2") + &cell("d", "")),
    ));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 200.0, 5.0));
    assert_eq!(rect(&l, "b"), (200.0, 0.0, 100.0, 40.0));
    // The unplaced one takes the first free cell: row 2, column 1.
    assert_eq!(rect(&l, "d"), (0.0, 20.0, 100.0, 20.0));
}

#[test]
fn auto_columns_follow_their_content() {
    let l = lay(&grid(
        "grid-template-columns:auto 1fr",
        "<div id=a style=\"height:10px\">abcd</div><div id=b style=\"height:10px\">e</div>",
    ));
    assert_eq!(rect(&l, "a").2, 40.0);
    assert_eq!(rect(&l, "b").0, 40.0);
    assert_eq!(rect(&l, "b").2, 260.0);
}

#[test]
fn minmax_and_percent() {
    let l = lay(&grid("grid-template-columns:25% minmax(100px, 1fr)", &(cell("a", "height:10px") + &cell("b", "height:10px"))));
    assert_eq!(rect(&l, "a").2, 75.0);
    assert_eq!(rect(&l, "b").2, 225.0);
}

#[test]
fn auto_fill_and_auto_fit() {
    let items = cell("a", "height:10px") + &cell("b", "height:10px");
    let l = lay(&grid("grid-template-columns:repeat(auto-fill, 100px)", &items));
    assert_eq!((rect(&l, "a").2, rect(&l, "b").0), (100.0, 100.0));
    // `auto-fit` collapses the empty tracks: the two items share the width.
    let l = lay(&grid("grid-template-columns:repeat(auto-fit, minmax(100px, 1fr))", &items));
    assert_eq!((rect(&l, "a").2, rect(&l, "b").0), (150.0, 150.0));
    // `auto-fill` keeps them.
    let l = lay(&grid("grid-template-columns:repeat(auto-fill, minmax(100px, 1fr))", &items));
    assert_eq!(rect(&l, "a").2, 100.0);
}

#[test]
fn justify_and_align_items() {
    let l = lay(&grid(
        "grid-template-columns:100px;grid-template-rows:50px;justify-items:center;align-items:end",
        &cell("a", "width:20px;height:10px"),
    ));
    assert_eq!(rect(&l, "a"), (40.0, 40.0, 20.0, 10.0));
    let l = lay(&grid(
        "grid-template-columns:100px;grid-template-rows:50px",
        &cell("a", "justify-self:end;align-self:center;width:20px;height:10px"),
    ));
    assert_eq!(rect(&l, "a"), (80.0, 20.0, 20.0, 10.0));
}

#[test]
fn items_stretch_by_default() {
    let l = lay(&grid("grid-template-columns:100px 100px;grid-template-rows:40px", &(cell("a", "") + &cell("b", "height:10px"))));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 100.0, 40.0));
    // A set height is kept.
    assert_eq!(rect(&l, "b").3, 10.0);
}

#[test]
fn column_flow() {
    let l = lay(&grid("grid-template-rows:20px 20px;grid-auto-flow:column;grid-auto-columns:50px", &(cell("a", "") + &cell("b", "") + &cell("d", ""))));
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (0.0, 0.0));
    assert_eq!((rect(&l, "b").0, rect(&l, "b").1), (0.0, 20.0));
    assert_eq!((rect(&l, "d").0, rect(&l, "d").1, rect(&l, "d").2), (50.0, 0.0, 50.0));
}

#[test]
fn implicit_tracks_and_auto_rows() {
    let l = lay(&grid("grid-template-columns:100px;grid-auto-rows:30px", &(cell("a", "") + &cell("b", ""))));
    assert_eq!(rect(&l, "b"), (0.0, 30.0, 100.0, 30.0));
}

#[test]
fn inline_grid_shrinks_to_its_columns() {
    let l = lay("<div><span id=c style=\"display:inline-grid;grid-template-columns:30px 40px\"><i id=a style=\"height:10px\"></i><i style=\"height:10px\"></i></span></div>");
    assert_eq!(rect(&l, "c").2, 70.0);
}

#[test]
fn inline_children_are_items() {
    let l = lay("<div id=c style=\"display:grid;grid-template-columns:1fr 1fr;width:200px\"><a id=a>x</a><a id=b>y</a></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").2), (0.0, 100.0));
    assert_eq!(rect(&l, "b").0, 100.0);
}

#[test]
fn extreme_values_stay_finite() {
    for style in [
        "grid-template-columns:repeat(100000, 1fr)",
        "grid-template-columns:1e30px 1fr",
        "grid-template-columns:repeat(auto-fill, 0px)",
        "grid-column:-5 / 1e9",
        "grid-column:99999 / span 99999",
        "grid-row:2 / 1",
    ] {
        let l = lay(&grid("grid-template-columns:100px 100px", &cell("a", &format!("{style};height:10px"))));
        let r = rect(&l, "a");
        assert!([r.0, r.1, r.2, r.3].iter().all(|v| v.is_finite()), "{style}: {r:?}");
        let r = rect(&l, "c");
        assert!([r.0, r.1, r.2, r.3].iter().all(|v| v.is_finite()), "{style}: {r:?}");
    }
    let l = lay(&grid(&"", &"<div style=\"height:1px\"></div>".repeat(3000)));
    assert!(rect(&l, "c").3.is_finite());
}

#[test]
fn template_areas_place_named_items() {
    let l = lay(&grid(
        "grid-template-columns:50px 1fr;grid-template-rows:20px 30px;grid-template-areas:&quot;side main&quot; &quot;side foot&quot;",
        &(cell("m", "grid-area:main") + &cell("s", "grid-area:side") + &cell("f", "grid-area:foot")),
    ));
    assert_eq!(rect(&l, "s"), (0.0, 0.0, 50.0, 50.0));
    assert_eq!(rect(&l, "m"), (50.0, 0.0, 250.0, 20.0));
    assert_eq!(rect(&l, "f"), (50.0, 20.0, 250.0, 30.0));
}

#[test]
fn areas_with_empty_cells_and_implicit_tracks() {
    let l = lay(&grid(
        "grid-template-columns:40px 20px 1fr;grid-template-areas:&quot;a . b&quot;",
        &(cell("a", "grid-area:a;height:10px") + &cell("b", "grid-area:b;height:10px")),
    ));
    assert_eq!((rect(&l, "a").0, rect(&l, "b").0), (0.0, 60.0));
    // The areas also make rows the template did not list.
    let l = lay(&grid("grid-template-areas:&quot;x&quot; &quot;y&quot;", &(cell("x", "grid-area:x;height:10px") + &cell("y", "grid-area:y;height:10px"))));
    assert_eq!(rect(&l, "y").1, 10.0);
}

#[test]
fn grid_area_with_numbers() {
    let l = lay(&grid("grid-template-columns:100px 100px 100px;grid-template-rows:10px 10px", &cell("a", "grid-area:1 / 2 / 3 / 4")));
    assert_eq!(rect(&l, "a"), (100.0, 0.0, 200.0, 20.0));
}

#[test]
fn place_items_centers_and_a_percent_height_resolves_against_the_single_row() {
    // BBC's logo: `display:grid; place-items:center; height:26px` around an svg with `height:100%`.
    let l = lay(&grid(
        "place-items:center;height:26px",
        "<div id=a style=\"width:auto;height:100%\"><div style=\"width:40px;height:10px\"></div></div>",
    ));
    assert_eq!(rect(&l, "a"), (130.0, 0.0, 40.0, 26.0));
    let l = lay(&grid("grid-template-columns:100px;grid-template-rows:50px;place-items:end center", &cell("a", "width:20px;height:10px")));
    assert_eq!(rect(&l, "a"), (40.0, 40.0, 20.0, 10.0));
    let l = lay(&grid("grid-template-columns:100px;grid-template-rows:50px", &cell("a", "place-self:center end;width:20px;height:10px")));
    assert_eq!(rect(&l, "a"), (80.0, 20.0, 20.0, 10.0));
}

#[test]
fn auto_margins_center_an_item_in_its_area() {
    let l = lay(&grid("", "<div id=a style=\"width:100px;height:10px;margin:0 auto\"></div>"));
    assert_eq!(rect(&l, "a"), (100.0, 0.0, 100.0, 10.0));
    let l = lay(&grid("", "<div id=a style=\"width:100px;height:10px;margin-left:auto\"></div>"));
    assert_eq!(rect(&l, "a"), (200.0, 0.0, 100.0, 10.0));
}

#[test]
fn implicit_auto_column_with_justify_content_center_fits_its_content() {
    // apple.com `.tile-ctas { display:grid; justify-content:center }` around a padded button with text.
    let l = lay(&grid("justify-content:center", "<a id=a style=\"display:block;padding:10px 20px\">Shop gifts</a>"));
    let (x, _, w, h) = rect(&l, "a");
    assert!(w > 60.0 && w < 200.0, "width {w}");
    assert!((x - (300.0 - w) / 2.0).abs() < 0.5, "centered: x {x} w {w}");
    assert!(h > 20.0, "height {h}");
}

#[test]
fn rows_share_out_the_min_height() {
    // CSS Grid 1 §12.1: with an `auto` height the rows are sized again for the height `min-height` gives.
    let l = lay(&grid("min-height:60px;align-items:center", "<div id=a style=\"height:20px\"></div>"));
    assert_eq!(rect(&l, "a").1, 20.0);
    let l = lay(&grid("min-height:60px;align-content:end", "<div id=a style=\"height:20px\"></div>"));
    assert_eq!(rect(&l, "a").1, 40.0);
    let l = lay(&grid("min-height:60px;box-sizing:border-box;padding:5px 0", "<div id=a></div>"));
    assert_eq!((rect(&l, "a").1, rect(&l, "a").3), (5.0, 50.0));
    // A row that is higher stays as it is.
    let l = lay(&grid("min-height:60px;align-items:center", "<div id=a style=\"height:80px\"></div>"));
    assert_eq!((rect(&l, "a").1, rect(&l, "a").3), (0.0, 80.0));
}

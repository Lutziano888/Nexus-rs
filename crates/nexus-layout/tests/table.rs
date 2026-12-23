mod common;

use common::{lay, line_texts, rect};

/// A table with no spacing, padding or borders and a width, in a 200 px wide `div`.
fn table(attrs: &str, body: &str) -> String {
    format!(
        "<style>table{{border-spacing:0}}td,th{{padding:0}}</style><div style=\"width:200px\">\
         <table id=t {attrs}>{body}</table></div>"
    )
}

#[test]
fn two_columns_side_by_side() {
    let l = lay(&table("", "<tr><td id=a>ab</td><td id=b>cdef</td></tr>"));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 20.0, 10.0));
    assert_eq!(rect(&l, "b"), (20.0, 0.0, 40.0, 10.0));
    assert_eq!(rect(&l, "t"), (0.0, 0.0, 60.0, 10.0));
}

#[test]
fn rows_stack_and_columns_align() {
    let l = lay(&table("", "<tr><td id=a>a</td><td id=b>b</td></tr><tr><td id=c>cccc</td><td id=d>d</td></tr>"));
    assert_eq!(rect(&l, "a").2, 40.0);
    assert_eq!(rect(&l, "c"), (0.0, 10.0, 40.0, 10.0));
    assert_eq!(rect(&l, "d"), (40.0, 10.0, 10.0, 10.0));
}

#[test]
fn spacing_padding_and_border_attributes() {
    let l = lay(
        "<div style=\"width:200px\"><table id=t cellspacing=4 cellpadding=3 border=1><tr><td id=a>ab</td></tr></table></div>",
    );
    // Cell: 20 px text, 3 px padding, 1 px border on each side; 4 px spacing around; 1 px table border.
    assert_eq!(rect(&l, "a"), (4.0 + 1.0, 4.0 + 1.0, 20.0 + 6.0 + 2.0, 10.0 + 6.0 + 2.0));
    assert_eq!(rect(&l, "t").2, 28.0 + 8.0 + 2.0);
}

#[test]
fn colspan_and_rowspan() {
    let l = lay(&table(
        "",
        "<tr><td id=a colspan=2>aaaaaa</td><td id=b rowspan=2>b</td></tr>\
         <tr><td id=c>cc</td><td id=d>dd</td></tr>",
    ));
    // The first row's cell is 60 px wide over two columns of 20 px (c, d) that get 30 px each.
    assert_eq!(rect(&l, "a").2, 60.0);
    assert_eq!(rect(&l, "c").0, 0.0);
    assert_eq!(rect(&l, "d").0, 30.0);
    assert_eq!(rect(&l, "b").0, 60.0);
    assert_eq!(rect(&l, "b").3, 20.0);
}

#[test]
fn vertical_align_in_cells() {
    let l = lay(&table(
        "",
        "<tr><td style=\"height:50px\"></td><td id=m>x</td><td id=t style=\"vertical-align:top\">x</td>\
         <td id=b style=\"vertical-align:bottom\">x</td></tr>",
    ));
    // Cells are as high as the row; the content is in the middle, top or bottom of it.
    assert_eq!(rect(&l, "m").3, 50.0);
    let line = |id: &str| common::line_boxes(&l, id)[0].y;
    let top_of = |id: &str| rect(&l, id).1;
    assert_eq!(top_of("m"), 0.0);
    // The padding the cell gets is the distance of the first line from its top.
    assert_eq!(line("m") + top_of("m"), 0.0);
}

#[test]
fn width_attribute_and_percent_columns() {
    let l = lay(&table("width=200", "<tr><td id=a width=25%>a</td><td id=b>b</td></tr>"));
    assert_eq!(rect(&l, "t").2, 200.0);
    assert_eq!(rect(&l, "a").2, 50.0);
    assert_eq!(rect(&l, "b").2, 150.0);
}

#[test]
fn extra_width_goes_to_the_columns() {
    let l = lay(&table("width=200", "<tr><td id=a>aa</td><td id=b>bbbbbb</td></tr>"));
    assert_eq!(rect(&l, "t").2, 200.0);
    assert_eq!(rect(&l, "a").2 + rect(&l, "b").2, 200.0);
    assert!(rect(&l, "b").2 > rect(&l, "a").2);
}

#[test]
fn text_wraps_when_the_table_is_narrow() {
    let l = lay(&table("width=40", "<tr><td id=a>aa bb cc</td></tr>"));
    assert_eq!(rect(&l, "t").2, 40.0);
    assert_eq!(rect(&l, "a").3, 30.0);
}

#[test]
fn fixed_layout_takes_the_first_row() {
    let l = lay(&table(
        "width=200 style=\"table-layout:fixed\"",
        "<tr><td id=a width=50>aaaaaaaaaaaaaaaaaaaa</td><td id=b>b</td></tr>",
    ));
    assert_eq!(rect(&l, "a").2, 50.0);
    assert_eq!(rect(&l, "b").2, 150.0);
}

#[test]
fn row_groups_and_header_footer_order() {
    let l = lay(&table(
        "",
        "<tfoot><tr><td id=f>f</td></tr></tfoot><tbody><tr><td id=b>b</td></tr></tbody><thead><tr><td id=h>h</td></tr></thead>",
    ));
    assert_eq!(rect(&l, "h").1, 0.0);
    assert_eq!(rect(&l, "b").1, 10.0);
    assert_eq!(rect(&l, "f").1, 20.0);
}

#[test]
fn caption_sits_above() {
    let l = lay(&table("", "<caption id=c>cap</caption><tr><td id=a>a</td></tr>"));
    assert_eq!(rect(&l, "c").1, 0.0);
    assert_eq!(rect(&l, "a").1, 10.0);
}

#[test]
fn ragged_rows_and_empty_tables() {
    let l = lay(&table("", "<tr><td id=a>a</td><td>b</td><td>c</td></tr><tr><td id=d>d</td></tr>"));
    assert_eq!(rect(&l, "d").0, 0.0);
    let l = lay("<table id=t></table>");
    assert_eq!(rect(&l, "t").3, 0.0);
}

#[test]
fn nested_tables() {
    let l = lay(&table("", "<tr><td id=a><table id=n><tr><td id=x>xx</td></tr></table></td><td id=b>b</td></tr>"));
    assert_eq!(rect(&l, "a").2, 20.0);
    assert_eq!(rect(&l, "b").0, rect(&l, "a").2);
}

#[test]
fn collapsed_borders_share_the_edge() {
    let l = lay(
        "<style>table{border-collapse:collapse}td{border:1px solid;padding:0}</style>\
         <div style=\"width:200px\"><table id=t><tr><td id=a>a</td><td id=b>b</td></tr><tr><td id=c>c</td><td id=d>d</td></tr></table></div>",
    );
    // Two 10 px cells with 1 px borders: 1 + 10 + 1 + 10 + 1 = 23 wide when the edges are shared, not 24.
    assert_eq!(rect(&l, "t").2, 22.0 + 1.0);
    let (a, b) = (rect(&l, "a"), rect(&l, "b"));
    assert_eq!(b.0 - a.0, a.2 - 1.0 + 1.0 - 1.0 + 1.0, "adjacent cells: {a:?} {b:?}");
}

#[test]
fn huge_spans_and_big_tables_stay_bounded() {
    let l = lay(&table("", "<tr><td id=a colspan=100000>a</td><td>b</td></tr>"));
    assert!(rect(&l, "a").2.is_finite());
    let start = std::time::Instant::now();
    let row = "<tr>".to_string() + &"<td>x</td>".repeat(100) + "</tr>";
    let l = lay(&table("", &row.repeat(100)));
    assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
    assert!(rect(&l, "t").3.is_finite());
}

#[test]
fn a_table_grows_to_what_its_columns_need() {
    // `width` 30 is less than the 60 px of the two columns; a fixed layout would keep it.
    let l = lay(&table("style=\"width:30px\"", "<tr><td id=a>ab</td><td id=b>cdef</td></tr>"));
    assert_eq!(rect(&l, "t").2, 60.0);
    let l = lay(&table("style=\"width:30px;table-layout:fixed\"", "<tr><td id=a>ab</td><td id=b>cdef</td></tr>"));
    assert_eq!(rect(&l, "t").2, 30.0);
}

#[test]
fn percent_columns_widen_a_shrink_to_fit_table() {
    // Google's search form: 25% | content | 25%. The content column gets the other half of the table.
    let l = lay(
        "<center style=\"display:block\"><table cellspacing=0 cellpadding=0><tr><td width=25%>&nbsp;</td>\
         <td><div id=m style=\"width:300px;height:10px\"></div></td><td width=25%>&nbsp;</td></tr></table></center>",
    );
    let (x, _, w, _) = rect(&l, "m");
    assert_eq!(w, 300.0);
    assert!((x - 250.0).abs() <= 1.0, "the middle column is centered in the 800px page, x={x}");
}

#[test]
fn empty_row_groups_take_no_room() {
    // Tables that scripts fill start like this.
    for body in ["<tbody id=g></tbody>", "<thead></thead><tbody id=g></tbody>"] {
        assert_eq!(rect(&lay(&table("", body)), "g").3, 0.0);
    }
    let l = lay(&table("", "<tr><td id=a>ab</td></tr><tbody id=g></tbody>"));
    assert_eq!((rect(&l, "a").3, rect(&l, "g").1, rect(&l, "g").3, rect(&l, "t").3), (10.0, 10.0, 0.0, 10.0));
    let l = lay(&table("", "<thead id=h></thead><tbody><tr><td id=a>ab</td></tr></tbody>"));
    assert_eq!((rect(&l, "h").3, rect(&l, "a").1, rect(&l, "t").3), (0.0, 0.0, 10.0));
}

// ---- CSS 2.1 §17.2.1: what is missing between a table and its cells is made up ----

fn div(style: &str, body: &str) -> String {
    format!("<div style=\"{style}\">{body}</div>")
}

const CELLS: &str = "<div id=a style=\"display:table-cell;width:50%\">aa</div> <div id=b style=\"display:table-cell\">bb</div>";

#[test]
fn cells_without_a_row_get_one() {
    let l = lay(&div("display:table;width:200px;border-spacing:0", CELLS));
    assert_eq!((rect(&l, "a").0, rect(&l, "a").2), (0.0, 100.0));
    assert_eq!((rect(&l, "b").0, rect(&l, "b").2), (100.0, 100.0));
    assert_eq!(rect(&l, "a").1, rect(&l, "b").1);
    assert_eq!(line_texts(&l, "b"), ["bb"]);
    // In a row group, too.
    let l = lay(&div("display:table;width:200px;border-spacing:0", &div("display:table-row-group", CELLS)));
    assert_eq!((rect(&l, "b").0, line_texts(&l, "b")), (100.0, vec!["bb".to_owned()]));
}

#[test]
fn other_boxes_in_a_table_get_a_row_and_a_cell() {
    // Next to each other they share a cell.
    let l = lay(&div("display:table;border-spacing:0", "<div id=a style=\"width:30px;height:5px\"></div><div id=b style=\"width:40px;height:6px\"></div>"));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 30.0, 5.0));
    assert_eq!(rect(&l, "b"), (0.0, 5.0, 40.0, 6.0));
    // Beside a cell they are a cell of their own; before a row they are a row of their own.
    let l = lay(&div(
        "display:table;border-spacing:0",
        "<div id=a style=\"width:30px;height:5px\"></div><div style=\"display:table-cell\"><p id=b style=\"margin:0;width:40px;height:6px\"></p></div><div style=\"display:table-row\"><div id=c style=\"height:9px\"></div></div>",
    ));
    assert_eq!(rect(&l, "b"), (30.0, 0.0, 40.0, 6.0));
    assert_eq!(rect(&l, "c"), (0.0, 6.0, 30.0, 9.0));
}

#[test]
fn a_table_of_text_is_as_wide_as_the_text() {
    let l = lay(&format!("<div id=a style=\"display:table;margin:0 auto\">aaaa</div>{}", div("display:table;border-spacing:0", "<span id=b>bb</span>")));
    let (x, _, w, h) = rect(&l, "a");
    assert!(w > 20.0 && w < 60.0 && h > 5.0, "{w} {h}");
    assert!((x - (800.0 - w) / 2.0).abs() < 1.0, "centered: {x}");
}

#[test]
fn cells_without_a_table_get_one() {
    let l = lay(&div("width:300px", &format!("<p id=p style=\"margin:0;height:7px\"></p>{CELLS}<p id=q style=\"margin:0;height:7px\"></p>")));
    let (a, b) = (rect(&l, "a"), rect(&l, "b"));
    assert_eq!((a.1, b.1), (7.0, 7.0));
    assert!(b.0 >= a.0 + a.2, "side by side: {a:?} {b:?}");
    assert_eq!(rect(&l, "q").1, 7.0 + a.3);
    // Rows without a table, as after `table { display: block }`.
    let l = lay("<table cellpadding=0 cellspacing=0 style=\"display:block\"><tr><td id=a>aa<td id=b>bb<tr><td id=c>cc</table>");
    assert_eq!(rect(&l, "a").1, rect(&l, "b").1);
    assert_eq!(rect(&l, "c").0, rect(&l, "a").0);
    assert!(rect(&l, "c").1 > rect(&l, "a").1 && rect(&l, "b").0 > rect(&l, "a").0);
}

#[test]
fn a_block_row_in_a_table_is_still_shown() {
    let l = lay("<table cellpadding=0 cellspacing=0><tr id=r style=\"display:block\"><td id=a>aa<td id=b>bb</table>");
    assert_eq!((line_texts(&l, "a"), line_texts(&l, "b")), (vec!["aa".to_owned()], vec!["bb".to_owned()]));
    assert!(rect(&l, "b").0 >= rect(&l, "a").0 + rect(&l, "a").2);
}

#[test]
fn floats_flex_items_and_positioned_cells_are_blocks() {
    let l = lay(&div("width:300px;display:flex", CELLS));
    assert_eq!((rect(&l, "a").2, rect(&l, "b").0), (150.0, 150.0));
    let l = lay(&div("width:300px", "<div id=a style=\"display:table-cell;float:left;width:20px;height:4px\"></div><div id=b style=\"display:table-cell;float:left;width:20px;height:4px\"></div>"));
    assert_eq!((rect(&l, "a").0, rect(&l, "b").0), (0.0, 20.0));
}

#[test]
fn the_columns_share_the_width_as_in_chrome() {
    // The widths Edge gives (in a font whose letters are 8.8 px wide; here they are 10 px).
    for (style, cells, want) in [
        ("", &[("100px", "a"), ("", "bbbb"), ("", "cc")][..], &[100.0, 333.3, 166.7][..]),
        ("", &[("100px", "a"), ("50px", "bbbb")], &[400.0, 200.0]),
        ("", &[("20%", "a"), ("30%", "bbbb")], &[240.0, 360.0]),
        ("", &[("20%", "a"), ("60px", "bbbb")], &[120.0, 480.0]),
        ("", &[("20%", "a"), ("60px", "bbbb"), ("", "c")], &[120.0, 60.0, 420.0]),
        ("", &[("60px", "a"), ("", "")], &[60.0, 540.0]),
        ("", &[("1%", "a"), ("100%", "b")], &[10.0, 590.0]),
        ("", &[("80%", "a"), ("80%", "b"), ("", "c")], &[472.0, 118.0, 10.0]),
        ("width:auto;", &[("100%", "a"), ("", "b")], &[590.0, 10.0]),
        ("width:auto;", &[("50%", "aa"), ("50%", "b")], &[20.0, 20.0]),
        ("table-layout:fixed;", &[("20%", "a"), ("60px", "b")], &[120.0, 480.0]),
        ("table-layout:fixed;", &[("100px", "a"), ("50px", "b")], &[400.0, 200.0]),
        ("table-layout:fixed;", &[("100px", "a"), ("", "bbbbbbbbbb"), ("", "")], &[100.0, 250.0, 250.0]),
    ] {
        let body: String = cells.iter().enumerate().map(|(i, (w, text))| format!("<i id=c{i} style=\"display:table-cell;width:{w}\">{text}</i>")).collect();
        let l = lay(&div("width:600px", &div(&format!("display:table;width:600px;border-spacing:0;{style}"), &body)));
        let got: Vec<f32> = (0..cells.len()).map(|i| (rect(&l, &format!("c{i}")).2 * 10.0).round() / 10.0).collect();
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.3), "{style} {cells:?}: {got:?}, not {want:?}");
    }
}

#[test]
fn buttons_and_pictures_are_no_parts_of_a_table() {
    // CSS Tables 3 §2: replaced elements with a table `display` are inline; browsers treat buttons the same.
    for tag in ["<button id=a style=\"display:table-cell;width:50px\">a</button>", "<img id=a style=\"display:table-cell;width:50px;height:20px\">"] {
        let l = lay(&format!("<div>{tag}<i id=b style=\"display:inline-block;width:20px;height:20px\"></i></div>"));
        let (a, b) = (rect(&l, "a"), rect(&l, "b"));
        assert_eq!(b.0, a.0 + a.2, "on the same line: {tag}");
    }
}

#[test]
fn a_measured_table_with_collapsed_borders_has_room_for_its_text() {
    // The border of the table goes to its cells; a container that measures the table first must count it there too.
    for outer in ["display:flex", "display:flex;flex-direction:column;align-items:flex-start", "float:left", "display:inline-block", "display:grid;justify-items:start"] {
        let l = lay(&format!(
            "<div style=\"{outer}\"><table id=t style=\"border-collapse:collapse;border:4px solid\"><tr><td id=c style=\"padding:0\">some words</td></tr></table></div>"
        ));
        assert_eq!(rect(&l, "t").2, 108.0, "{outer}");
        assert_eq!(rect(&l, "t").3, 18.0, "one line: {outer}");
    }
}

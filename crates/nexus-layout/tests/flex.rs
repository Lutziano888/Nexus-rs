mod common;

use common::{line_box, lay, rect};

fn flex(style: &str, items: &str) -> String {
    format!("<div id=c style=\"display:flex;width:200px;{style}\">{items}</div>")
}

fn item(id: &str, style: &str) -> String {
    format!("<div id={id} style=\"{style}\"></div>")
}

#[test]
fn row_items_side_by_side_and_stretched() {
    let l = lay(&flex("", &(item("a", "width:50px;height:30px") + &item("b", "width:60px"))));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 50.0, 30.0));
    // `align-items: stretch`: the second item is as high as the line.
    assert_eq!(rect(&l, "b"), (50.0, 0.0, 60.0, 30.0));
    assert_eq!(rect(&l, "c").3, 30.0);
}

#[test]
fn grow_shares_the_free_space() {
    let l = lay(&flex("", &(item("a", "flex:1;height:10px") + &item("b", "flex:3;height:10px"))));
    assert_eq!(rect(&l, "a").2, 50.0);
    assert_eq!(rect(&l, "b"), (50.0, 0.0, 150.0, 10.0));
    let l = lay(&flex("", &(item("a", "width:40px;flex-grow:1;height:10px") + &item("b", "width:60px;height:10px"))));
    assert_eq!(rect(&l, "a").2, 140.0);
    assert_eq!(rect(&l, "b").0, 140.0);
}

#[test]
fn shrink_takes_back_what_does_not_fit() {
    let l = lay(&flex("", &(item("a", "width:150px;height:10px") + &item("b", "width:150px;height:10px"))));
    assert_eq!((rect(&l, "a").2, rect(&l, "b").2), (100.0, 100.0));
    // The shrink factor is weighted by the base size.
    let l = lay(&flex("", &(item("a", "width:100px;height:10px") + &item("b", "width:200px;height:10px;flex-shrink:0"))));
    assert_eq!(rect(&l, "b").2, 200.0);
    assert_eq!(rect(&l, "a").2, 0.0);
}

#[test]
fn basis_and_min_max() {
    let l = lay(&flex("", &(item("a", "flex:0 0 50px;height:10px") + &item("b", "flex:1 1 0;max-width:80px;height:10px"))));
    assert_eq!(rect(&l, "a").2, 50.0);
    assert_eq!(rect(&l, "b").2, 80.0);
    let l = lay(&flex("", &(item("a", "flex:1;min-width:120px;height:10px") + &item("b", "flex:1;height:10px"))));
    assert_eq!(rect(&l, "a").2, 120.0);
    assert_eq!(rect(&l, "b").2, 80.0);
}

#[test]
fn wrap_starts_new_lines() {
    let l = lay(&flex(
        "flex-wrap:wrap",
        &(item("a", "width:80px;height:10px") + &item("b", "width:80px;height:10px") + &item("w3", "width:80px;height:10px")),
    ));
    assert_eq!(rect(&l, "b").0, 80.0);
    assert_eq!(rect(&l, "w3"), (0.0, 10.0, 80.0, 10.0));
}

#[test]
fn justify_content() {
    let items = item("a", "width:40px;height:10px") + &item("b", "width:40px;height:10px");
    for (jc, ax, bx) in [
        ("flex-start", 0.0, 40.0),
        ("flex-end", 120.0, 160.0),
        ("center", 60.0, 100.0),
        ("space-between", 0.0, 160.0),
        ("space-around", 30.0, 130.0),
        ("space-evenly", 40.0, 120.0),
    ] {
        let l = lay(&flex(&format!("justify-content:{jc}"), &items));
        assert_eq!((rect(&l, "a").0, rect(&l, "b").0), (ax, bx), "{jc}");
    }
}

#[test]
fn align_items_and_self() {
    let tall = item("t", "width:10px;height:50px");
    for (ai, y) in [("flex-start", 0.0), ("flex-end", 40.0), ("center", 20.0)] {
        let l = lay(&flex(&format!("align-items:{ai}"), &(tall.clone() + &item("a", "width:10px;height:10px"))));
        assert_eq!(rect(&l, "a").1, y, "{ai}");
    }
    let l = lay(&flex("align-items:flex-start", &(tall + &item("a", "width:10px;height:10px;align-self:flex-end"))));
    assert_eq!(rect(&l, "a").1, 40.0);
}

#[test]
fn centered_item_larger_than_the_container_overflows_on_both_sides() {
    let l = lay(&flex("align-items:center;justify-content:center;height:24px;width:24px", &item("a", "width:40px;height:40px;flex-shrink:0")));
    assert_eq!(rect(&l, "a"), (-8.0, -8.0, 40.0, 40.0));
}

#[test]
fn percentage_height_inside_a_stretched_item_resolves() {
    let l = lay(&flex("height:40px", "<div id=w><div id=in style=\"height:100%\"></div></div>"));
    assert_eq!(rect(&l, "w").3, 40.0);
    assert_eq!(rect(&l, "in").3, 40.0);
}

#[test]
fn gaps() {
    let l = lay(&flex("gap:10px 20px;flex-wrap:wrap", &(item("a", "width:90px;height:10px") + &item("b", "width:90px;height:10px") + &item("w3", "width:90px;height:10px"))));
    // Two fit in a line with the 20 px column gap (90 + 20 + 90); the third is on the next line 10 px lower.
    assert_eq!(rect(&l, "b").0, 110.0);
    assert_eq!(rect(&l, "w3").1, 20.0);
}

#[test]
fn order_changes_the_sequence() {
    let l = lay(&flex("", &(item("a", "width:50px;height:10px;order:2") + &item("b", "width:50px;height:10px") + &item("first", "width:50px;height:10px;order:-1"))));
    assert_eq!((rect(&l, "first").0, rect(&l, "b").0, rect(&l, "a").0), (0.0, 50.0, 100.0));
}

#[test]
fn auto_margins_take_the_free_space() {
    let l = lay(&flex("", &(item("a", "width:40px;height:10px") + &item("b", "width:40px;height:10px;margin-left:auto"))));
    assert_eq!(rect(&l, "b").0, 160.0);
    let l = lay(&flex("height:100px", &item("a", "width:40px;height:10px;margin:auto")));
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (80.0, 45.0));
}

#[test]
fn reverse_directions() {
    let l = lay(&flex("flex-direction:row-reverse", &(item("a", "width:50px;height:10px") + &item("b", "width:50px;height:10px"))));
    assert_eq!((rect(&l, "a").0, rect(&l, "b").0), (150.0, 100.0));
}

#[test]
fn column_direction() {
    let l = lay(&flex("flex-direction:column", &(item("a", "height:30px") + &item("b", "height:20px"))));
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 200.0, 30.0));
    assert_eq!(rect(&l, "b").1, 30.0);
    assert_eq!(rect(&l, "c").3, 50.0);
    // With a height the items can grow; `align-items: center` shrinks them to their width.
    let l = lay(&flex("flex-direction:column;height:100px;align-items:center", &(item("a", "width:50px;flex:1") + &item("b", "width:50px;height:20px"))));
    assert_eq!(rect(&l, "a"), (75.0, 0.0, 50.0, 80.0));
    assert_eq!(rect(&l, "b").1, 80.0);
}

#[test]
fn loose_text_and_inline_children_become_items() {
    let l = lay("<div id=c style=\"display:flex\"><a id=a>one</a><a id=b>two</a>text</div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").2), (0.0, 30.0));
    assert_eq!(rect(&l, "b").0, 30.0);
    assert_eq!(rect(&l, "c").3, 10.0);
}

#[test]
fn inline_flex_shrinks_to_its_items() {
    let l = lay(&format!("<div><span id=c style=\"display:inline-flex\">{}{}</span></div>", item("a", "width:30px;height:10px"), item("b", "width:40px;height:10px")));
    assert_eq!(rect(&l, "c").2, 70.0);
}

#[test]
fn text_items_do_not_shrink_below_their_longest_word() {
    let l = lay(&flex("", "<div id=a style=\"flex:1\">aaaaaaaa b</div><div id=b style=\"width:150px\">x</div>"));
    // 200 - 150 = 50 px would be left, but "aaaaaaaa" needs 80.
    assert_eq!(rect(&l, "a").2, 80.0);
}

#[test]
fn nested_flex_and_extreme_values_stay_finite() {
    let l = lay(&flex("", &format!("<div id=a style=\"display:flex;flex:1\">{}</div>", item("x", "flex:1;height:10px"))));
    assert_eq!(rect(&l, "x").2, 200.0);
    for style in ["flex:1e30", "flex:0 0 1e30px", "width:1e30px", "margin-left:-1e30px", "flex-basis:-5px", "flex:1 1 calc(0px / 0)"] {
        let l = lay(&flex("", &(item("a", &format!("{style};height:10px")) + &item("b", "height:10px;flex:1"))));
        for id in ["a", "b", "c"] {
            let r = rect(&l, id);
            assert!([r.0, r.1, r.2, r.3].iter().all(|v| v.is_finite()), "{style} {id}: {r:?}");
        }
    }
}

#[test]
fn many_items_stay_bounded() {
    let items = "<div style=\"width:1px;height:1px\"></div>".repeat(3000);
    let l = lay(&flex("flex-wrap:wrap", &items));
    assert!(rect(&l, "c").3.is_finite());
}

#[test]
fn an_item_contains_its_floats() {
    // A flex item is a formatting context root: it grows around a float, whether or not it floats itself.
    let l = lay(&flex(
        "flex-direction:column",
        "<div id=a style=\"float:left\"><div style=\"float:left;width:50px;height:40px\"></div></div>\
         <div id=b><div style=\"float:left;width:50px;height:30px\"></div></div>",
    ));
    assert_eq!(rect(&l, "a").3, 40.0);
    assert_eq!(rect(&l, "b"), (0.0, 40.0, 200.0, 30.0));
}

#[test]
fn legacy_webkit_box_is_a_plain_block() {
    // The `line-clamp` trick: text and a span stay in one line, spaces included, instead of becoming items.
    let l = lay("<div id=c style=\"display:-webkit-box;width:300px\">ab <span id=s>cd</span> ef</div>");
    assert_eq!(rect(&l, "c").3, 10.0);
    assert_eq!(rect(&l, "s").0, 30.0);
}

#[test]
fn an_overflowing_item_is_centered_by_justify_content_center() {
    // 40px wide box with 16px padding: 8px of content, a 24px item overflows 8px on each side.
    let l = lay("<div id=c style=\"display:flex;justify-content:center;box-sizing:border-box;width:40px;padding:0 16px\">\
                 <div id=a style=\"width:24px;height:10px;flex-shrink:0\"></div></div>");
    assert_eq!(rect(&l, "a").0, 8.0);
}

#[test]
fn a_percent_height_item_of_a_row_container_with_definite_height_fills_it() {
    let l = lay("<div id=c style=\"display:flex;width:100px;height:20px\">\
                 <div id=a style=\"display:flex;width:100%;height:100%\"><div id=b style=\"width:100%;height:100%\"></div></div></div>");
    assert_eq!(rect(&l, "a").3, 20.0);
    assert_eq!(rect(&l, "b").3, 20.0);
}

/// The outline of Google's sign-in field: an absolute flex box, `height:100%`, whose pieces have no height of
/// their own and fill it.
#[test]
fn items_of_an_absolute_flex_box_with_percent_height_stretch() {
    // Built like the page: the containing block gets its height from the input, and the outline sits inside two
    // flex boxes.
    let html = "<div id=p style=\"position:relative;width:200px\"><div style=\"display:flex;height:100%\">\
        <label style=\"display:flex;align-items:center;width:100%\"><div style=\"height:56px;width:100%\"></div>\
        <div id=c style=\"display:flex;position:absolute;top:0;left:0;width:100%;height:100%\">\
        <div id=a style=\"width:8px\"></div><div id=b style=\"font-size:12px\">x</div></div></label></div></div>";
    let l = lay(html);
    assert_eq!(rect(&l, "c").3, 56.0);
    assert_eq!(rect(&l, "a").3, 56.0);
    assert_eq!(rect(&l, "b").3, 56.0);
}

#[test]
fn a_flexible_column_item_does_not_get_smaller_than_its_content() {
    // `body { min-height; display: flex; flex-direction: column } main { flex: 1; display: flex; flex-direction: column }`
    // (rust-lang.org): the container's height is auto, `flex: 1` has a basis of 0, but `min-height: auto` keeps the item
    // at its content's height, so the footer comes after it and not on top of it.
    let l = lay("<div id=c style=\"display:flex;flex-direction:column;width:200px\"><div id=m style=\"flex:1;display:flex;flex-direction:column\"><div id=h style=\"height:40px;margin-bottom:10px\"></div><div id=s style=\"height:20px\"></div></div><div id=f style=\"height:5px\"></div></div>");
    assert_eq!(rect(&l, "m").3, 70.0);
    assert_eq!(rect(&l, "f").1, 70.0);
}

#[test]
fn a_button_with_display_flex_is_a_row_not_the_centering_column_of_the_default_sheet() {
    let l = lay("<button id=b style=\"display:flex;border:0;padding:0;font:inherit\"><span id=x style=\"width:30px;height:10px\"></span><span id=y style=\"width:20px;height:10px\"></span></button>");
    assert_eq!(rect(&l, "x").1, rect(&l, "y").1, "side by side");
    assert_eq!(rect(&l, "y").0, rect(&l, "x").0 + 30.0);
}

#[test]
fn a_stretched_row_item_lets_its_column_content_sit_at_the_end() {
    // apple.com hero: `.tile-wrapper { display:flex; min-height:200px } .tile-content { display:flex; flex-direction:column; justify-content:flex-end }`
    let l = lay("<div id=w style=\"display:flex;justify-content:center;width:300px;min-height:200px\"><div id=t style=\"display:flex;flex-direction:column;justify-content:flex-end;align-items:center\"><div id=h style=\"width:50px;height:30px\"></div></div></div>");
    assert_eq!(rect(&l, "t").3, 200.0);
    assert_eq!(rect(&l, "h").1, 170.0);
}

#[test]
fn text_alone_is_an_item() {
    // The pattern of most buttons and menus: nothing but a word in a flex or grid box.
    let x = |css: &str| {
        let l = lay(&format!("<div id=c style=\"width:100px;height:40px;{css}\">ab</div>"));
        let r = line_box(&l, "c");
        (r.0, r.1)
    };
    assert_eq!(x("display:flex;align-items:center;justify-content:center"), (40.0, 15.0));
    assert_eq!(x("display:flex;flex-direction:column;align-items:flex-end;justify-content:flex-end"), (80.0, 30.0));
    assert_eq!(x("display:grid;place-items:center"), (40.0, 15.0));
    assert_eq!(x("display:flex"), (0.0, 0.0));
}

#[test]
fn a_stretched_item_centers_its_own_items() {
    // The second box is as tall as the first; its text sits in the middle of that.
    let l = lay("<div style=\"display:flex\"><div style=\"height:40px;width:10px\"></div><div id=c style=\"display:flex;align-items:center\">ab</div></div>");
    assert_eq!((rect(&l, "c").3, line_box(&l, "c").1), (40.0, 15.0));
    // The same in a column, where the item grows, and in a grid.
    let l = lay("<div style=\"display:flex;flex-direction:column;height:60px\"><div style=\"height:20px\"></div><div id=c style=\"flex:1;display:flex;align-items:center\">ab</div></div>");
    assert_eq!((rect(&l, "c").3, line_box(&l, "c").1), (40.0, 35.0));
    let l = lay("<div style=\"display:grid;grid-template-columns:50px 50px\"><div style=\"height:40px\"></div><div id=c style=\"display:flex;align-items:center\">ab</div></div>");
    assert_eq!((rect(&l, "c").3, line_box(&l, "c").1), (40.0, 15.0));
    // `height: 100%` in it refers to the stretched height.
    let l = lay("<div style=\"display:flex\"><div style=\"height:40px;width:10px\"></div><div><div id=p style=\"height:100%\"></div></div></div>");
    assert_eq!(rect(&l, "p").3, 40.0);
}

#[test]
fn align_content_places_the_only_line_of_a_wrapping_container() {
    // CSS Flexbox §9.4: only the line of a container that cannot wrap is as high as the container.
    for (content, y, h) in [("center", 40.0, 20.0), ("flex-end", 80.0, 20.0), ("flex-start", 0.0, 20.0), ("stretch", 0.0, 100.0)] {
        let l = lay(&format!(
            "<div style=\"display:flex;flex-wrap:wrap;height:100px;align-content:{content}\"><div id=a><div style=\"height:20px;width:30px\"></div></div></div>"
        ));
        let r = rect(&l, "a");
        assert_eq!((r.1, r.3), (y, h), "{content}");
        let l = lay(&format!(
            "<div style=\"display:flex;height:100px;align-content:{content}\"><div id=a><div style=\"height:20px;width:30px\"></div></div></div>"
        ));
        let r = rect(&l, "a");
        assert_eq!((r.1, r.3), (0.0, 100.0), "nowrap {content}");
    }
}

#[test]
fn a_percentage_basis_in_a_column_without_a_height_is_the_content() {
    // The heights Edge gives: `flex: 1` has the basis 0%, which is `content` when there is nothing to take it of.
    for (outer, item, want) in [
        ("", "flex:1", 30.0),
        ("", "flex:1 1 0px", 0.0),
        ("", "flex:1 1 0", 0.0),
        ("", "flex:1 1 0%", 30.0),
        ("", "flex:2 3", 30.0),
        ("", "flex-grow:1;flex-basis:50%", 30.0),
        ("height:80px", "flex:1", 80.0),
        ("min-height:50px", "flex:1", 50.0),
    ] {
        let l = lay(&format!(
            "<div style=\"display:flex;flex-direction:column;width:100px;{outer}\"><div id=a style=\"overflow:auto;{item}\"><div style=\"height:30px\"></div></div></div>"
        ));
        assert_eq!(rect(&l, "a").3, want, "{outer} {item}");
    }
}

#[test]
fn a_column_shares_out_its_min_and_max_height() {
    // `min-height: 100vh` with `flex: 1` (the footer stays at the bottom), dialogs with a `max-height` and a part that
    // scrolls. Top and height of the items `a` and `b`, as Edge gives them.
    let i = "<div style=\"height:30px;flex:none\"></div>";
    let item = |id: &str, style: &str, n: usize| format!("<div id={id} style=\"{style}\">{}</div>", i.repeat(n));
    let gone = item("b", "position:absolute;height:0", 0);
    for (outer, a, b, want) in [
        ("min-height:100px", item("a", "flex:1", 1), item("b", "", 1), [0.0, 70.0, 70.0, 30.0]),
        ("min-height:100px;justify-content:center", item("a", "", 1), gone.clone(), [35.0, 30.0, -1.0, 0.0]),
        ("min-height:100px", item("a", "flex:1", 2), item("b", "flex:1", 1), [0.0, 65.0, 65.0, 35.0]),
        ("max-height:50px", item("a", "overflow:auto", 3), item("b", "", 1), [0.0, 20.0, 20.0, 30.0]),
        ("max-height:50px", item("a", "overflow:auto;flex:1", 3), item("b", "flex:none", 1), [0.0, 20.0, 20.0, 30.0]),
        ("max-height:50px", item("a", "", 3), item("b", "", 1), [0.0, 90.0, 90.0, 30.0]),
        ("max-height:50px", item("a", "flex:0 1 60px", 1), item("b", "flex:0 1 60px", 1), [0.0, 30.0, 30.0, 30.0]),
        ("min-height:100px;padding:10px;box-sizing:border-box;border:1px solid", item("a", "flex:1", 1), gone.clone(), [11.0, 78.0, -1.0, 0.0]),
        ("min-height:100px", item("a", "margin-top:auto", 1), gone.clone(), [70.0, 30.0, -1.0, 0.0]),
        ("min-height:100px;flex-direction:column-reverse", item("a", "", 1), item("b", "flex:1", 1), [70.0, 30.0, 0.0, 70.0]),
        ("min-height:20px;max-height:200px", item("a", "flex:1", 1), gone.clone(), [0.0, 30.0, -1.0, 0.0]),
        ("min-height:100px", format!("<div id=a style=\"flex:1;display:flex;flex-direction:column\">{}</div>", item("b", "flex:1", 1)), String::new(), [0.0, 100.0, 0.0, 100.0]),
    ] {
        let l = lay(&format!("<div style=\"display:flex;flex-direction:column;width:100px;{outer}\">{a}{b}</div>"));
        let (a, b) = (rect(&l, "a"), rect(&l, "b"));
        let got = [a.1, a.3, if want[2] < 0.0 { -1.0 } else { b.1 }, b.3];
        assert_eq!(got, want, "{outer}");
    }
}

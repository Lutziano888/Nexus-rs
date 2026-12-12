use nexus_css::Device;
use nexus_dom::{parse_html, Document, NodeId};
use nexus_engine::{control_value, edit, is_text_control, Edit, Move, NoLoader, Page, Url};

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

fn id(doc: &Document, name: &str) -> NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(name)).expect("element with id")
}

#[test]
fn a_click_past_the_text_puts_the_caret_after_the_last_character() {
    let base = Url::parse("https://x.test/").unwrap();
    let html = "<body style=margin:0><input id=t value=nexus>";
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
    let mut fonts = test_fonts();
    page.layout(&mut fonts);
    let t = id(&page.doc, "t");
    let content = {
        let tree = page.boxes.as_ref().expect("laid out");
        tree.get(tree.box_of(t).expect("field box")).geo.content_box()
    };
    // Beside the end of "nexus" (5 × 16 px) but inside the field: the caret goes after the last character.
    let x = content.x + 5.0 * 16.0 + 20.0;
    assert_eq!(page.caret_at(t, x, content.y + 3.0, &mut fonts), 5);
    // Before the text the caret stays at its start.
    assert_eq!(page.caret_at(t, content.x, content.y + 3.0, &mut fonts), 0);
}

#[test]
fn typing_inserts_and_deletes_at_the_caret() {
    let mut doc = parse_html("<input id=t value=Hallo><input id=n type=number value=42><input id=d value=x disabled>");
    let t = id(&doc, "t");
    assert!(is_text_control(&doc, t));
    assert_eq!(control_value(&doc, t).as_deref(), Some("Hallo"));
    let out = edit(&mut doc, t, 5, 5, Edit::Insert(" Welt".into())).expect("insert");
    assert_eq!((out.caret.anchor, out.caret.head), (10, 10));
    assert_eq!(doc.attr(t, "value"), Some("Hallo Welt"));
    let out = edit(&mut doc, t, 10, 10, Edit::Backspace).expect("backspace");
    assert_eq!((out.caret.head, doc.attr(t, "value")), (9, Some("Hallo Wel")));
    // Arrows move by one character, Home and End go to the ends of the value.
    assert_eq!(edit(&mut doc, t, 9, 9, Edit::Move { to: Move::Left, extend: false }).unwrap().caret.head, 8);
    assert_eq!(edit(&mut doc, t, 9, 9, Edit::Move { to: Move::Home, extend: false }).unwrap().caret.head, 0);
    assert_eq!(edit(&mut doc, t, 0, 0, Edit::Move { to: Move::End, extend: false }).unwrap().caret.head, 9);
    let out = edit(&mut doc, t, 0, 0, Edit::Delete).expect("delete");
    assert_eq!(out.caret.head, 0);
    assert_eq!(doc.attr(t, "value"), Some("allo Wel"));
    // A number input takes text too; a disabled one does not.
    let n = id(&doc, "n");
    assert_eq!(edit(&mut doc, n, 2, 2, Edit::Insert("3".into())).unwrap().caret.head, 3);
    assert_eq!(doc.attr(n, "value"), Some("423"));
    let d = id(&doc, "d");
    assert!(!is_text_control(&doc, d));
    assert!(edit(&mut doc, d, 0, 0, Edit::Insert("y".into())).is_none());
}

#[test]
fn shift_selects_and_typing_replaces_the_selection() {
    let mut doc = parse_html("<input id=t value=\"Hallo Welt\"><textarea id=a>Zeile 1\nZeile 2</textarea>");
    let t = id(&doc, "t");
    // Shift+Right twice extends the selection, Shift+Left shrinks it.
    let out = edit(&mut doc, t, 0, 0, Edit::Move { to: Move::Right, extend: true }).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (0, 1));
    let out = edit(&mut doc, t, 0, 1, Edit::Move { to: Move::Right, extend: true }).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (0, 2));
    let out = edit(&mut doc, t, 0, 2, Edit::Move { to: Move::Left, extend: true }).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (0, 1));
    // Without Shift the selection collapses; Home and End select to the line ends.
    let out = edit(&mut doc, t, 0, 1, Edit::Move { to: Move::Right, extend: false }).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (1, 1));
    let out = edit(&mut doc, t, 0, 0, Edit::Move { to: Move::End, extend: true }).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (0, 10));
    // Typing over a selection replaces it; Backspace and Delete remove it.
    let out = edit(&mut doc, t, 0, 5, Edit::Insert("Hi".into())).unwrap();
    assert_eq!((out.caret.head, doc.attr(t, "value")), (2, Some("Hi Welt")));
    let out = edit(&mut doc, t, 2, 5, Edit::Backspace).unwrap();
    assert_eq!((out.caret.head, doc.attr(t, "value")), (2, Some("Hilt")));
    let out = edit(&mut doc, t, 0, 0, Edit::SelectAll).unwrap();
    assert_eq!((out.caret.anchor, out.caret.head), (0, 4));
    let out = edit(&mut doc, t, 0, 4, Edit::Delete).unwrap();
    assert_eq!((out.caret.head, doc.attr(t, "value")), (0, Some("")));
    // Select all in a textarea covers both lines.
    let a = id(&doc, "a");
    let out = edit(&mut doc, a, 0, 0, Edit::SelectAll).unwrap();
    assert_eq!(out.caret.head, 15);
}

#[test]
fn textarea_home_and_end_stay_on_the_line_and_enter_adds_one() {
    let mut doc = parse_html("<textarea id=a>Zeile 1\nZeile 2</textarea>");
    let a = id(&doc, "a");
    assert_eq!(control_value(&doc, a).as_deref(), Some("Zeile 1\nZeile 2"));
    // Caret at the end: Home goes to the start of the second line, End to its end.
    assert_eq!(edit(&mut doc, a, 15, 15, Edit::Move { to: Move::Home, extend: false }).unwrap().caret.head, 8);
    assert_eq!(edit(&mut doc, a, 8, 8, Edit::Move { to: Move::End, extend: false }).unwrap().caret.head, 15);
    // Enter adds a line break; Backspace joins the lines.
    let out = edit(&mut doc, a, 15, 15, Edit::Insert("\n".into())).expect("enter");
    assert_eq!(out.caret.head, 16);
    assert_eq!(doc.text_content(a), "Zeile 1\nZeile 2\n");
    let out = edit(&mut doc, a, 16, 16, Edit::Backspace).expect("backspace");
    assert_eq!(out.caret.head, 15);
    assert_eq!(doc.text_content(a), "Zeile 1\nZeile 2");
}

#[test]
fn elements_that_take_no_text_stay_unchanged() {
    let mut doc = parse_html("<p id=p>x</p><input id=c type=checkbox><select id=s><option>a</option></select>");
    for name in ["p", "c", "s"] {
        let n = id(&doc, name);
        assert_eq!(control_value(&doc, n), None, "{name}");
        assert!(edit(&mut doc, n, 0, 0, Edit::Insert("y".into())).is_none(), "{name}");
    }
}

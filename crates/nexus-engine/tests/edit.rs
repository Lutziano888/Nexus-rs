use nexus_dom::{parse_html, Document, NodeId};
use nexus_engine::{control_value, edit, is_text_control, Edit};

fn id(doc: &Document, name: &str) -> NodeId {
    doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(name)).expect("element with id")
}

#[test]
fn typing_inserts_and_deletes_at_the_caret() {
    let mut doc = parse_html("<input id=t value=Hallo><input id=n type=number value=42><input id=d value=x disabled>");
    let t = id(&doc, "t");
    assert!(is_text_control(&doc, t));
    assert_eq!(control_value(&doc, t).as_deref(), Some("Hallo"));
    let at = edit(&mut doc, t, 5, Edit::Insert(" Welt".into())).expect("insert");
    assert_eq!(at, 10);
    assert_eq!(doc.attr(t, "value"), Some("Hallo Welt"));
    let at = edit(&mut doc, t, at, Edit::Backspace).expect("backspace");
    assert_eq!((at, doc.attr(t, "value")), (9, Some("Hallo Wel")));
    // Arrows move by one character, Home and End go to the ends of the value.
    assert_eq!(edit(&mut doc, t, 9, Edit::Left), Some(8));
    assert_eq!(edit(&mut doc, t, 9, Edit::Home), Some(0));
    assert_eq!(edit(&mut doc, t, 0, Edit::End), Some(9));
    assert_eq!(edit(&mut doc, t, 0, Edit::Delete), Some(0));
    assert_eq!(doc.attr(t, "value"), Some("allo Wel"));
    // A number input takes text too; a disabled one does not.
    let n = id(&doc, "n");
    assert_eq!(edit(&mut doc, n, 2, Edit::Insert("3".into())), Some(3));
    assert_eq!(doc.attr(n, "value"), Some("423"));
    let d = id(&doc, "d");
    assert!(!is_text_control(&doc, d));
    assert_eq!(edit(&mut doc, d, 0, Edit::Insert("y".into())), None);
}

#[test]
fn textarea_home_and_end_stay_on_the_line_and_enter_adds_one() {
    let mut doc = parse_html("<textarea id=a>Zeile 1\nZeile 2</textarea>");
    let a = id(&doc, "a");
    assert_eq!(control_value(&doc, a).as_deref(), Some("Zeile 1\nZeile 2"));
    // Caret at the end: Home goes to the start of the second line, End to its end.
    assert_eq!(edit(&mut doc, a, 15, Edit::Home), Some(8));
    assert_eq!(edit(&mut doc, a, 8, Edit::End), Some(15));
    // Enter adds a line break; Backspace joins the lines.
    let at = edit(&mut doc, a, 15, Edit::Insert("\n".into())).expect("enter");
    assert_eq!(at, 16);
    assert_eq!(doc.text_content(a), "Zeile 1\nZeile 2\n");
    let at = edit(&mut doc, a, at, Edit::Backspace).expect("backspace");
    assert_eq!(at, 15);
    assert_eq!(doc.text_content(a), "Zeile 1\nZeile 2");
}

#[test]
fn elements_that_take_no_text_stay_unchanged() {
    let mut doc = parse_html("<p id=p>x</p><input id=c type=checkbox><select id=s><option>a</option></select>");
    for name in ["p", "c", "s"] {
        let n = id(&doc, name);
        assert_eq!(control_value(&doc, n), None, "{name}");
        assert_eq!(edit(&mut doc, n, 0, Edit::Insert("y".into())), None, "{name}");
    }
}

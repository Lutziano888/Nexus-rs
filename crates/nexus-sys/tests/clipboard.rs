#[test]
#[ignore = "überschreibt die Zwischenablage des Nutzers"]
#[cfg(windows)]
fn clipboard_round_trip() {
    assert!(nexus_sys::set_clipboard_text("Größe ✓"));
    assert_eq!(nexus_sys::clipboard_text().as_deref(), Some("Größe ✓"));
}

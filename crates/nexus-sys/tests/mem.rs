#[cfg(windows)]
#[test]
fn working_set_grows_after_touching_memory() {
    let before = nexus_sys::working_set_bytes().unwrap();
    assert!(before > 1_000_000);
    let v = vec![1u8; 64 * 1024 * 1024]; // 64 MB, written → resident in the working set
    let after = nexus_sys::working_set_bytes().unwrap();
    assert!(after >= before + 50 * 1024 * 1024, "before={before} after={after}");
    std::hint::black_box(&v);
}

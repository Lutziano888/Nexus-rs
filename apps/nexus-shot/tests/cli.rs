use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus-shot"))
        .args(args)
        .output()
        .expect("nexus-shot runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn fixture(name: &str, bytes: &[u8]) -> PathBuf {
    let p = std::env::temp_dir().join(format!("nexus-shot-test-{}-{name}", std::process::id()));
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn prints_stats_line() {
    let f = fixture("stats.html", b"<p>hi");
    let out = run(&[f.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    assert!(s.starts_with("nodes="), "{s}");
    assert!(s.contains(" parse_ms=") && s.contains(" ram_mb=") && s.contains(" encoding=UTF-8"), "{s}");
    assert_eq!(s.trim_end().lines().count(), 1);
}

#[test]
fn dump_flag_prints_tree_first() {
    let f = fixture("dump.html", b"<p>hi");
    let s = stdout(&run(&[f.to_str().unwrap(), "--dump"]));
    assert!(s.starts_with("#document\n"), "{s}");
    assert!(s.contains("\"hi\""));
    assert!(s.trim_end().lines().last().unwrap().starts_with("nodes="));
}

#[test]
fn missing_file_is_error() {
    let out = run(&["C:/does/not/exist.html"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("error: "), "{}", stderr(&out));
}

#[test]
fn binary_file_is_error() {
    let f = fixture("zeros.bin", &[0u8; 16 * 1024]);
    let out = run(&[f.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("not an HTML/text file"));
}

#[test]
fn no_args_prints_usage() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("usage: nexus-shot"));
}

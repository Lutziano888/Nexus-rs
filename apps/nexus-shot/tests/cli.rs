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
    assert!(!s.contains("net_ms="), "a file has no network time: {s}");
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

#[test]
fn utf16le_bom_file_is_accepted() {
    let mut bytes = vec![0xFF, 0xFE];
    for u in "<p>hallo</p>".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let f = fixture("utf16.html", &bytes);
    let out = run(&[f.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("encoding=UTF-16LE"));
}

#[test]
fn jpeg_file_is_error() {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00];
    bytes.extend((0..8000u32).map(|i| (i * 37 % 200 + 40) as u8));
    let f = fixture("photo.jpg", &bytes);
    let out = run(&[f.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("not an HTML/text file"));
}

#[test]
fn styles_flag_prints_summary() {
    let f = fixture("styles.html", br#"<p id=a class="x y">hi"#);
    let out = run(&[f.to_str().unwrap(), "--styles"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    assert!(s.lines().any(|l| l.starts_with("    p#a.x.y display=block")), "{s}");
    let last = s.trim_end().lines().last().unwrap();
    assert!(last.starts_with("nodes=") && last.contains(" style_ms="), "{last}");
}

#[test]
fn stats_line_has_css_columns() {
    let f = fixture("css-stats.html", b"<style>p{color:red}</style><p>hi");
    let s = stdout(&run(&[f.to_str().unwrap()]));
    for col in [" css_ms=", " style_ms=", " sheets=2 ", " rules=", " styles="] {
        assert!(s.contains(col), "missing {col:?} in {s}");
    }
}

#[test]
fn corpus_dir_uses_linked_stylesheets() {
    let dir = std::env::temp_dir().join(format!("nexus-shot-corpus-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("css")).unwrap();
    std::fs::write(dir.join("index.html"), r#"<link rel=stylesheet href="/s.css"><p id=a>x"#).unwrap();
    std::fs::write(dir.join("url.txt"), "https://ex.test/page").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://ex.test/s.css\tcss/00.css\n").unwrap();
    std::fs::write(dir.join("css/00.css"), "#a{width:5px}").unwrap();
    let s = stdout(&run(&[dir.join("index.html").to_str().unwrap(), "--styles"]));
    assert!(s.contains("p#a display=block position=static float=none width=5px"), "{s}");
    assert!(s.contains(" sheets=2 "), "{s}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rects_option_prints_positions() {
    let f = fixture("rects.html", b"<div id=a style=\"width:100px;height:20px\"></div><span>x</span>");
    let out = run(&[f.to_str().unwrap(), "--rects"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    assert!(s.lines().any(|l| l == "a 8 8 100 20"), "{s}");
    assert!(s.trim_end().lines().last().unwrap().starts_with("nodes="), "{s}");
}

#[test]
fn layout_option_prints_box_tree() {
    let f = fixture("layout.html", b"<p>hi");
    let out = run(&[f.to_str().unwrap(), "--layout"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    assert!(s.starts_with("block html"), "{s}");
    assert!(s.contains("block body"), "{s}");
}

#[test]
fn stats_include_layout_times() {
    let f = fixture("times.html", b"<p>hi");
    let s = stdout(&run(&[f.to_str().unwrap()]));
    for key in [" boxes=", " lines=1 ", " fonts_ms=", " box_ms=", " layout_ms=", " faces="] {
        assert!(s.contains(key), "{key} missing in {s}");
    }
    assert!(!s.contains("  "), "fields are separated by one space: {s}");
}

fn png_size(path: &std::path::Path) -> (u32, u32) {
    let b = std::fs::read(path).expect("png written");
    assert_eq!(&b[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert_eq!(&b[12..16], b"IHDR");
    (u32::from_be_bytes(b[16..20].try_into().unwrap()), u32::from_be_bytes(b[20..24].try_into().unwrap()))
}

fn png_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nexus-shot-test-{}-{name}", std::process::id()))
}

#[test]
fn png_option_writes_viewport_image() {
    let f = fixture("png.html", b"<p>hi");
    let png = png_path("out.png");
    let out = run(&[f.to_str().unwrap(), "--png", png.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(png_size(&png), (1280, 800));
}

#[test]
fn scale_option_scales_png() {
    let f = fixture("scale.html", b"<p>hi");
    let png = png_path("scaled.png");
    let out = run(&[f.to_str().unwrap(), "--scale", "2", "--png", png.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(png_size(&png), (2560, 1600));
    let out = run(&[f.to_str().unwrap(), "--scale", "0"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("error: "), "{}", stderr(&out));
}

#[test]
fn stats_include_paint_times() {
    let f = fixture("paintstats.html", b"<p>hi");
    let s = stdout(&run(&[f.to_str().unwrap()]));
    for key in [" items=", " glyphs=", " paint_ms=", " raster_ms=", " first_paint_ms=", " glyph_kb="] {
        assert!(s.contains(key), "{key} missing in {s}");
    }
    assert_eq!(s.trim_end().lines().count(), 1);
}

#[test]
fn bench_scroll_prints_frame_times() {
    let f = fixture("bench.html", b"<div style=\"height:5000px\">x</div>");
    let out = run(&[f.to_str().unwrap(), "--bench-scroll"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    let line = s.lines().find(|l| l.starts_with("bench frames=")).unwrap_or_else(|| panic!("{s}"));
    assert!(line.contains(" max_ms=") && line.contains(" median_ms=") && line.contains(" full_ms="), "{line}");
}

#[test]
fn takes_a_url() {
    use nexus_net::{Reply, TestServer};
    let server = TestServer::start(|_| Reply::Normal {
        status: 200,
        headers: vec![("content-type".to_string(), "text/html".to_string())],
        body: b"<p>hi".to_vec(),
    });
    let out = run(&[server.url("/").as_str(), "--dump"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let s = stdout(&out);
    assert!(s.starts_with("#document\n"), "{s}");
    assert!(s.contains("\"hi\""), "{s}");
    let stats = s.lines().find(|l| l.starts_with("nodes=")).unwrap_or_else(|| panic!("{s}"));
    assert!(stats.contains(" net_ms="), "{stats}");
}

#[test]
fn unreachable_url_is_error() {
    let server = nexus_net::TestServer::start(|_| nexus_net::Reply::Silent);
    let url = server.url("/");
    drop(server);
    let out = run(&[url.as_str()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("error: Keine Verbindung zum Server."), "{}", stderr(&out));
}

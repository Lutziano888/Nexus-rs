//! How long the styles of saved pages take: `cargo run --release -p nexus-css --example style_bench -- corpus/github
//! [corpus/news ...]`. The style sheets are those next to the page (`css/*.css`), then its `<style>` elements.
//! `NEXUS_BENCH_ROUNDS=20` sets the number of rounds, `NEXUS_BENCH_DUMP=<folder>` writes all styles to a file per page,
//! to compare two versions.

use std::fmt::Write;
use std::path::Path;
use std::time::Instant;

use nexus_css::*;
use nexus_dom::{parse_html, Document, NodeId};

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn sheets(doc: &Document, dir: &Path) -> Vec<Stylesheet> {
    let mut files: Vec<_> = std::fs::read_dir(dir.join("css")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    let mut out: Vec<Stylesheet> =
        files.iter().filter_map(|f| std::fs::read(f).ok()).map(|b| parse_stylesheet(&String::from_utf8_lossy(&b), Origin::Author)).collect();
    for n in doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("style")) {
        out.push(parse_stylesheet(&doc.text_content(n), Origin::Author));
    }
    out
}

fn dump(doc: &Document, styles: &StyleMap) -> String {
    let mut out = String::new();
    for n in (0..doc.len()).map(NodeId::from_index) {
        let all = [styles.get(n), styles.before(n), styles.after(n), styles.placeholder(n), styles.selection(n)];
        for (i, s) in all.into_iter().enumerate() {
            if let Some(s) = s {
                // Custom properties have no fixed order.
                let _ = writeln!(out, "{} {i} {:?} {:?}", n.index(), s.inherited, s.reset);
            }
        }
    }
    out
}

fn main() {
    let rounds: usize = std::env::var("NEXUS_BENCH_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(15);
    let device = Device::DESKTOP;
    let (ix, scopes) = (Interaction::default(), Scopes::default());
    for dir in std::env::args().skip(1) {
        let dir = Path::new(&dir);
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let html = String::from_utf8_lossy(&std::fs::read(dir.join("index.html")).expect("index.html")).into_owned();
        let mut doc = parse_html(&html);
        let author = sheets(&doc, dir);
        let mut all = vec![ua_stylesheet()];
        all.extend(&author);
        let t = Instant::now();
        let index = RuleIndex::new(&all, &device);
        let index_ms = ms(t);
        let mut styles = compute_styles_indexed(&doc, &index, &scopes, &device, ix);
        let full = (0..rounds).map(|_| {
            let t = Instant::now();
            styles = compute_styles_indexed(&doc, &index, &scopes, &device, ix);
            ms(t)
        });
        let full = median(full.collect());
        if let Some(to) = std::env::var_os("NEXUS_BENCH_DUMP") {
            std::fs::write(Path::new(&to).join(format!("{name}.txt")), dump(&doc, &styles)).expect("the dump folder exists");
        }
        // One class on the last element: what most changes of a script come down to.
        let last = doc.descendants(doc.root()).filter(|&n| styles.get(n).is_some()).last().expect("an element");
        doc.track_changes();
        let one = (0..rounds).map(|i| {
            doc.set_attr(last, "class", if i % 2 == 0 { "bench-on" } else { "" });
            let changes = doc.take_changes().expect("tracked");
            let t = Instant::now();
            let dirty = dirty_for_changes(&doc, &changes, index.reach());
            styles = recompute_styles(&doc, &index, &scopes, &device, ix, &styles, &dirty);
            ms(t)
        });
        let one = median(one.collect());
        let elements = (0..doc.len()).filter(|&i| styles.get(NodeId::from_index(i)).is_some()).count();
        println!("{name}: {elements} elements of {} nodes, distinct {:?}, index {index_ms:.1} ms, all {full:.2} ms, one class {one:.2} ms", doc.len(), styles.distinct());
    }
}

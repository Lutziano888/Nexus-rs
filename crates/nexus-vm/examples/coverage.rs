//! `cargo run --release -p nexus-vm --example coverage -- file.js ...`: how much of a script the compiler understands.
fn main() {
    for f in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&f).expect("readable file");
        let t = std::time::Instant::now();
        match nexus_vm::coverage(&src) {
            Ok(c) => {
                println!("{f}: {} bytes, {} functions, {} unsupported constructs, {:.0} ms", src.len(), c.functions, c.failed, t.elapsed().as_secs_f64() * 1000.0);
                let mut r: Vec<_> = c.reasons.into_iter().collect();
                r.sort_by(|a, b| b.1.cmp(&a.1));
                for (why, n) in r.iter().take(25) {
                    println!("  {n:6}  {why}");
                }
            }
            Err(e) => println!("{f}: {e}"),
        }
    }
}

//! Runs script files in one VM and reports errors and timing: `cargo run --release -p nexus-vm --example run -- a.js b.js`.
use std::time::Instant;

fn main() {
    let mut vm = nexus_vm::Vm::new();
    vm.echo = true;
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("readable file");
        let t = Instant::now();
        let r = vm.eval(&src);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(_) => eprintln!("{path}: ok in {ms:.0} ms"),
            Err(e) => eprintln!("{path}: {e} (after {ms:.0} ms)"),
        }
    }
}

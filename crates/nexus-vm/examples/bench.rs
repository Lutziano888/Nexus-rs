//! `cargo run --release -p nexus-vm --example bench`: a few small programs, timed.
use std::time::Instant;

use nexus_vm::Vm;

const PROGRAMS: &[(&str, &str)] = &[
    ("fib(30)", "function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(30)"),
    ("loop 10M", "var s = 0; for (var i = 0; i < 10000000; i++) { s += i & 7; } s"),
    (
        "objects 1M",
        "function P(x) { this.x = x; } P.prototype.get = function () { return this.x; }; var t = 0; for (var i = 0; i < 1000000; i++) { var p = new P(i); t += p.get(); } t",
    ),
    ("array 1M", "var a = []; for (var i = 0; i < 1000000; i++) a.push(i); var s = 0; for (var j = 0; j < a.length; j++) s += a[j]; s"),
];

fn main() {
    for (name, src) in PROGRAMS {
        let mut vm = Vm::new();
        let t = Instant::now();
        let v = vm.eval(src).expect("runs");
        println!("{name:12} {:>8.1} ms   = {}", t.elapsed().as_secs_f64() * 1000.0, vm.display(v));
    }
}

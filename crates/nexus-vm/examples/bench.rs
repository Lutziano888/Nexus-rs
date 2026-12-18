//! `cargo run --release -p nexus-vm --example bench`: a few small programs, timed.
use std::time::Instant;

use nexus_vm::Vm;

const PROGRAMS: &[(&str, &str)] = &[
    ("fib(30)", "function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(30)"),
    ("loop-in-fn 10M", "function f(){ var s = 0; for (var i = 0; i < 10000000; i++) { s += i & 7; } return s } f()"),
    ("loop 10M", "var s = 0; for (var i = 0; i < 10000000; i++) { s += i & 7; } s"),
    (
        "objects 1M",
        "function P(x) { this.x = x; } P.prototype.get = function () { return this.x; }; var t = 0; for (var i = 0; i < 1000000; i++) { var p = new P(i); t += p.get(); } t",
    ),
    (
        "closures 1M",
        "function mk(n) { return function (x) { return x + n; }; } var f = mk(3), t = 0; for (var i = 0; i < 1000000; i++) { t = f(t) & 0xffff; } t",
    ),
    ("forEach/map 300k", "var a = []; for (var i = 0; i < 300000; i++) a.push(i); var t = 0; a.map(function (x) { return x * 2; }).forEach(function (x) { t = (t + x) & 0xffff; }); t"),
    (
        "props 1M",
        "var o = { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6 }, t = 0; for (var i = 0; i < 1000000; i++) { t += o.a + o.c + o.f; o.b = i & 3; } t",
    ),
    ("string 200k", "var s = '', n = 0; for (var i = 0; i < 200000; i++) { s += 'ab'; n += s.length & 1; } n"),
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

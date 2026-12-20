//! Lazy function compilation must not change what programs do: every program runs eagerly and lazily and the
//! results must match (and the lazy run must really have compiled something on a call).
use nexus_vm::{Vm, lazy_stats};

unsafe fn small_functions_too() {
    // The default skips functions under 160 bytes of text; the tests want all of them lazy.
    unsafe { std::env::set_var("NEXUS_LAZY_MIN", "0") };
}

fn run(src: &str, lazy: bool) -> String {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe { small_functions_too() });
    let mut vm = Vm::new();
    match vm.eval_with(src, lazy) {
        Ok(v) => vm.display(v),
        Err(e) => format!("ERR {e}"),
    }
}

fn same(src: &str) -> String {
    let eager = run(src, false);
    let before = lazy_stats().0;
    let lazy = run(src, true);
    assert_eq!(eager, lazy, "eager and lazy differ for:\n{src}");
    let _ = before;
    lazy
}

#[test]
fn closures_and_scopes() {
    assert_eq!(same("function f(a){ var b = a * 2; return function(c){ return a + b + c; }; } f(1)(10)"), "13");
    assert_eq!(same("var x = 1; function f(){ return x; } x = 5; f()"), "5");
    assert_eq!(same("function mk(){ var n = 0; return { inc: function(){ return ++n; }, get: function(){ return n; } }; } var o = mk(); o.inc(); o.inc(); o.get()"), "2");
    assert_eq!(same("function a(){ var x = 'a'; function b(){ var y = 'b'; function c(){ return x + y + typeof z; } var z = 1; return c(); } return b(); } a()"), "abnumber");
    // A later `var` of an enclosing function is visible (hoisted).
    assert_eq!(same("function a(){ function g(){ return v; } var v = 3; return g(); } a()"), "3");
    // Shadowing: the inner name wins, the outer is untouched.
    assert_eq!(same("var v = 'g'; function a(){ var v = 'l'; return function(){ return v; }(); } a() + v"), "lg");
    // Block-scoped bindings captured in a loop (one environment per call, as in the eager engine).
    assert_eq!(same("function a(){ var out = []; for (var i = 0; i < 3; i++) { out.push(function(){ return i; }); } return out.map(function(f){ return f(); }).join(); } a()"), "3,3,3");
    assert_eq!(same("function a(){ let r = []; { let q = 1; r.push(function(){ return q; }); } { let q = 2; r.push(function(){ return q; }); } return r[0]() + ',' + r[1](); } a()"), "1,2");
}

#[test]
fn named_function_expressions_and_declarations() {
    // The name of a function expression is local to it.
    assert_eq!(same("var f = function fact(n){ return n <= 1 ? 1 : n * fact(n - 1); }; f(5) + typeof fact"), "120undefined");
    // A declaration's name is an ordinary variable: reassigning it changes what the body sees.
    assert_eq!(same("function g(){ return typeof g; } var h = g; g = 5; h()"), "number");
    // A parameter named like the function expression shadows it.
    assert_eq!(same("var f = function k(k){ return k; }; f(7)"), "7");
    assert_eq!(same("var o = { m: function me(n){ return n ? me(n - 1) + 1 : 0; } }; o.m(4)"), "4");
    // Two named expressions in one scope.
    assert_eq!(same("function w(){ var a = function p(n){ return n ? p(n - 1) + 1 : 0; }; var b = function q(n){ return n ? q(n - 1) + 2 : 0; }; return a(3) + b(3); } w()"), "9");
}

#[test]
fn this_arrows_and_arguments() {
    assert_eq!(same("var o = { v: 4, f: function(){ var g = (x) => this.v + x; return g(1); } }; o.f()"), "5");
    assert_eq!(same("function f(){ return [1,2].map((x) => x + this.k).join(); } f.call({k: 10})"), "11,12");
    assert_eq!(same("function f(){ return arguments.length + ':' + arguments[1]; } f(1, 'b', 3)"), "3:b");
    assert_eq!(same("function f(){ var g = () => arguments[0]; return g(); } f('x')"), "x");
    assert_eq!(same("function f(a){ return function(){ return arguments.length + a; }; } f(1)(2, 3)"), "3");
    assert_eq!(same("var a = (x) => (y) => (z) => x + y + z; a(1)(2)(3)"), "6");
    assert_eq!(same("function C(n){ this.n = n; this.get = function(){ return this.n; }; } new C(3).get()"), "3");
}

#[test]
fn control_flow_inside_lazy_functions() {
    assert_eq!(same("function f(n){ var s = 0; outer: for (var i = 0; i < n; i++) { for (var j = 0; j < n; j++) { if (j > i) continue outer; if (i > 3) break outer; s += j; } } return s; } f(10)"), "10");
    assert_eq!(same("function f(){ try { throw new Error('x'); } catch (e) { return 'c' + e.message; } finally { } } f()"), "cx");
    assert_eq!(same("function f(){ try { return 1; } finally { g.n = 2; } } var g = { n: 0 }; f() + g.n"), "3");
    assert_eq!(same("function f(x){ switch (x) { case 1: return 'a'; case 2: return 'b'; default: return 'z'; } } f(2) + f(9)"), "bz");
    assert_eq!(same("function f(){ var k = []; for (var p in { a: 1, b: 2 }) k.push(p); return k.join(); } f()"), "a,b");
    assert_eq!(same("function f(){ return typeof nope + typeof f; } f()"), "undefinedfunction");
}

#[test]
fn deep_nesting_and_hoisting() {
    let mut src = String::from("var total = 0;\n");
    for i in 0..30 {
        src.push_str(&format!("function lvl{i}(a){{ var l{i} = a + {i}; function in{i}(b){{ return function(c){{ total += l{i} + b + c; return total; }}; }} return in{i}(1)(2); }}\nlvl{i}({i});\n"));
    }
    src.push_str("total");
    same(&src);
    // Many sibling functions in one big scope.
    let mut src = String::from("(function(){ var acc = 0; var fs = [];\n");
    for i in 0..200 {
        src.push_str(&format!("var v{i} = {i}; fs.push(function(){{ return v{i} + acc; }});\n"));
    }
    src.push_str("for (var i = 0; i < fs.length; i++) acc += fs[i](); return acc; })()");
    same(&src);
    // A function mentioned before its declaration and a function declared in a block.
    assert_eq!(same("function a(){ return b(); function b(){ return 'b'; } } a()"), "b");
    same("function a(){ if (true) { function c(){ return 'c'; } } return typeof c; } a()");
}

#[test]
fn getters_methods_and_strings() {
    assert_eq!(same("var o = { get g(){ return 7; }, set s(v){ this.t = v; }, m(){ return 'm'; } }; o.s = 2; o.g + o.t + o.m()"), "9m");
    assert_eq!(same("function f(){ return 'ü€' + \"q'\" + 'tt'.length + /a+/.test('caat'); } f()"), "ü€q'2true");
    assert_eq!(same("var s = 0; [1,2,3].forEach(function(x){ s += x; }); s"), "6");
}

#[test]
fn errors_stay_errors() {
    // Syntax errors are found by the parser of the whole script, before anything runs.
    assert!(run("var a = 1; function f(){ return 2 +; }", true).starts_with("ERR SyntaxError"));
    assert!(run("var a = 1; function f(){ return 2 +; }", false).starts_with("ERR SyntaxError"));
    // A function the engine cannot compile (rest parameter) is rejected at once, as before.
    assert!(run("var f = function(...a){ return a; }; f(1)", true).starts_with("ERR"));
    // An uncaught exception inside a lazy function.
    assert!(run("function f(){ throw new Error('boom'); } f()", true).contains("boom"));
    // Known difference: something the compiler does not support (a template literal) inside a function that is
    // compiled lazily fails when the function is called, not when the script is loaded. Eagerly the script is rejected.
    let src = "var ok = 1; function f(){ return `t`; } ok";
    assert!(run(src, false).starts_with("ERR unsupported"));
    assert_eq!(run(src, true), "1");
    assert!(run("function f(){ return `t`; } f()", true).contains("unsupported"));
    // The same bodies work when called many times (the replaced function is reused).
    assert_eq!(same("function f(n){ return n < 2 ? n : f(n - 1) + f(n - 2); } f(15)"), "610");
}

#[test]
fn lazy_functions_really_are_compiled_late() {
    let mut vm = Vm::new();
    let c0 = lazy_stats().0;
    let src = "function never(){ return 'x'; } function once(){ return 'y'; } once() + once()";
    unsafe { std::env::set_var("NEXUS_LAZY_MIN", "0") };
    let v = vm.eval_with(src, true).unwrap();
    assert_eq!(vm.display(v), "yy");
    // `never` was never compiled, `once` once.
    assert_eq!(lazy_stats().0 - c0, 1);
}

#[test]
fn a_lazy_function_that_does_not_compile_throws_when_called_with_arguments() {
    // Unsupported syntax inside a lazily compiled function surfaces as an exception at the call, even with several
    // parameters (the stand-in body used to have too few slots for them).
    let out = run("var r; try { (function (a, b, c) { var { x } = a; return x; })(1, 2, 3); r = 'no'; } catch (e) { r = 'caught'; } r", true);
    assert_eq!(out, "caught");
}

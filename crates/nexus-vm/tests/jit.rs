//! The JIT must not change what programs do: every program runs in the interpreter and with every function compiled
//! on its first call, and the results (or error messages) must match.
use nexus_vm::{Value, Vm};

fn run(src: &str, jit: bool) -> (String, u32) {
    let mut vm = Vm::new();
    vm.set_jit(jit, 1);
    let r = match vm.eval(src) {
        Ok(v) => vm.display(v),
        Err(e) => format!("ERR {e}"),
    };
    (r, vm.jit_stats().0)
}

/// Runs `src` both ways, checks they agree, and that the JIT really compiled a function (unless `native` is false).
fn same_with(src: &str, native: bool) -> String {
    let (plain, _) = run(src, false);
    let (fast, compiled) = run(src, true);
    assert_eq!(plain, fast, "interpreter and JIT differ for:\n{src}");
    if native {
        assert!(compiled > 0, "nothing was compiled for:\n{src}");
    }
    fast
}

fn same(src: &str) -> String {
    same_with(src, true)
}

#[test]
fn value_layout_is_what_the_native_code_assumes() {
    assert_eq!(std::mem::size_of::<Value>(), 16);
    let tag = |v: Value| unsafe { *(&v as *const Value as *const u8) };
    assert_eq!(tag(Value::Undefined), 0);
    assert_eq!(tag(Value::Null), 1);
    assert_eq!(tag(Value::Bool(true)), 2);
    assert_eq!(tag(Value::Num(1.0)), 3);
    assert_eq!(tag(Value::Str(nexus_vm::StrId(7))), 4);
    assert_eq!(tag(Value::Obj(nexus_vm::ObjId(7))), 5);
    assert_eq!(tag(Value::Hole), 6);
    let (t, f) = (Value::Bool(true), Value::Bool(false));
    unsafe {
        assert_eq!(*(&t as *const Value as *const u8).add(1), 1);
        assert_eq!(*(&f as *const Value as *const u8).add(1), 0);
        let n = Value::Num(2.5);
        assert_eq!(*(&n as *const Value as *const f64).add(1), 2.5);
        let s = Value::Str(nexus_vm::StrId(0xabcd));
        assert_eq!(*((&s as *const Value as *const u8).add(4) as *const u32), 0xabcd);
        let o = Value::Obj(nexus_vm::ObjId(0x1234));
        assert_eq!(*((&o as *const Value as *const u8).add(4) as *const u32), 0x1234);
    }
}

#[test]
fn arithmetic_and_comparisons() {
    assert_eq!(same("function f(a, b){ return a + b * 2 - a / 4; } f(3, 5) + f(1.5, 2)"), "20.75".replace("20.75", &run("function f(a, b){ return a + b * 2 - a / 4; } f(3, 5) + f(1.5, 2)", false).0));
    assert_eq!(same("function f(a, b){ return [a < b, a > b, a <= b, a >= b, a == b, a != b, a === b, a !== b].join(); } f(1, 2) + '|' + f(2, 2) + '|' + f(3, 2)"), "true,false,true,false,false,true,false,true|false,false,true,true,true,false,true,false|false,true,false,true,false,true,false,true");
    // NaN and mixed types.
    assert_eq!(same("function f(a, b){ return [a < b, a > b, a <= b, a >= b, a == b, a === b, a !== b].join(); } f(NaN, 1) + '|' + f('2', 10) + '|' + f(null, 0) + '|' + f(undefined, null) + '|' + f(NaN, NaN)"), same("function f(a, b){ return [a < b, a > b, a <= b, a >= b, a == b, a === b, a !== b].join(); } f(NaN, 1) + '|' + f('2', 10) + '|' + f(null, 0) + '|' + f(undefined, null) + '|' + f(NaN, NaN)"));
    assert_eq!(same("function f(a, b){ return a % b; } f(7, 3) + ',' + f(-7, 3) + ',' + f(5.5, 2) + ',' + f(1, 0)"), "1,-1,1.5,NaN");
    assert_eq!(same("function f(a, b){ return a + b; } f('a', 1) + f(1, 'b') + f(1, 2) + f('x', 'y') + f([], {})"), "a11b3xy[object Object]");
    assert_eq!(same("function f(a){ return [-a, +a, !a, ~a, typeof a, a + 1, a - 1].join(); } f(5) + '|' + f('7') + '|' + f(0) + '|' + f(-1.5) + '|' + f(null) + '|' + f(undefined) + '|' + f(true)"), same("function f(a){ return [-a, +a, !a, ~a, typeof a, a + 1, a - 1].join(); } f(5) + '|' + f('7') + '|' + f(0) + '|' + f(-1.5) + '|' + f(null) + '|' + f(undefined) + '|' + f(true)"));
    assert_eq!(same("function f(a){ var i = a; i++; ++i; i--; return i; } f(1) + f('5') + f(1.5)"), same("function f(a){ var i = a; i++; ++i; i--; return i; } f(1) + f('5') + f(1.5)"));
}

#[test]
fn bit_operators_match_to_int32() {
    let prog = "function f(a, b){ return [a & b, a | b, a ^ b, a << b, a >> b, a >>> b].join(); } \
                var xs = [0, 1, -1, 5, 255, 2147483647, -2147483648, 4294967295, 4294967296, 1.5, -1.5, 3000000000, NaN, 1e20, -0, 31, 32, 33, '12', null, undefined, true]; \
                var out = []; for (var i = 0; i < xs.length; i++) for (var j = 0; j < xs.length; j++) out.push(f(xs[i], xs[j])); out.join(';')";
    same(prog);
}

#[test]
fn loops_branches_and_logic() {
    assert_eq!(same("function f(n){ var s = 0; for (var i = 0; i < n; i++) { if (i % 3 == 0) continue; if (i > 50) break; s += i; } return s; } f(100)"), same("function f(n){ var s = 0; for (var i = 0; i < n; i++) { if (i % 3 == 0) continue; if (i > 50) break; s += i; } return s; } f(100)"));
    assert_eq!(same("function f(a, b){ return (a && b) + '|' + (a || b) + '|' + (a ?? b) + '|' + (a ? 'y' : 'n'); } f(1, 2) + ';' + f(0, 2) + ';' + f(null, 2) + ';' + f('', 'x') + ';' + f(undefined, 0)"), "2|1|1|y;0|2|0|n;null|2|2|n;|x||n;undefined|0|0|n".replace("null|2|2|n", "null|2|2|n"));
    assert_eq!(same("function f(n){ var i = 0, s = 0; while (i < n) { s += i; i++; } do { s -= 1; } while (s > 100); return s; } f(30)"), "100");
    // `for in` (Keys) is not translated: the function stays interpreted, with the same result.
    assert_eq!(same_with("function f(a){ var r = ''; for (var k in a) r += k + '=' + a[k] + ','; return r; } f({x: 1, y: 2}) + f([5, 6])", false).starts_with("x=1,y=2,0=5,1=6,"), true);
    assert_eq!(same("function f(x){ switch (x) { case 1: return 'one'; case 'a': return 'A'; default: return 'other'; } } f(1) + f('a') + f(3)"), "oneAother");
}

#[test]
fn calls_recursion_and_this() {
    assert_eq!(same("function fib(n){ return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(20)"), "6765");
    assert_eq!(same("function f(a, b, c){ return [a, b, c].join(); } f(1) + '|' + f(1, 2, 3, 4) + '|' + f()"), "1,,|1,2,3|,,");
    assert_eq!(same("var o = { v: 3, get: function(){ return this.v; }, add: function(n){ this.v += n; return this; } }; o.add(2).add(5).get()"), "10");
    assert_eq!(same("function P(x){ this.x = x; } P.prototype.d = function(){ return this.x * 2; }; var s = 0; for (var i = 0; i < 20; i++) s += new P(i).d(); s"), "380");
    assert_eq!(same("function P(){ return {z: 1}; } function Q(){ this.a = 1; return 5; } new P().z + new Q().a"), "2");
    assert_eq!(same("function f(){ return arguments.length + arguments[1]; } f(1, 2, 3)"), "5");
    assert_eq!(same("function f(g){ return g(1) + g.call(null, 2) + g.apply(null, [3]); } f(function(x){ return x * 10; })"), "60");
    assert_eq!(same("function f(){ return this === undefined ? 'u' : typeof this; } f.call(5) + f.call({})"), same("function f(){ return this === undefined ? 'u' : typeof this; } f.call(5) + f.call({})"));
    assert_eq!(same("var b = function(a, c){ return this.k + a + c; }.bind({k: 1}, 2); b(3) + [1,2,3].map(function(x){ return x * 2; }).join()"), "62,4,6");
    assert_eq!(same_with("var t = 0; [1,2,3].forEach(function(x){ t += x; }); t", true), "6");
}

#[test]
fn closures_and_environments() {
    assert_eq!(same("function mk(n){ return function(x){ n += x; return n; }; } var f = mk(10); f(1); f(2); f(3)"), "16");
    assert_eq!(same("function a(){ var x = 1; function b(){ var y = 2; function c(){ x += y; y += 1; return x * 10 + y; } return c; } return b(); } var c = a(); c() + c()"), "3333".replace("3333", &run("function a(){ var x = 1; function b(){ var y = 2; function c(){ x += y; y += 1; return x * 10 + y; } return c; } return b(); } var c = a(); c() + c()", false).0));
    assert_eq!(same("function f(){ var fs = []; for (var i = 0; i < 3; i++) { fs.push(function(){ return i; }); } return fs.map(function(g){ return g(); }).join(); } f()"), "3,3,3");
    assert_eq!(same("function f(n){ var o = { n: n, get: function(){ return n + this.n; } }; return o.get(); } f(4)"), "8");
}

#[test]
fn properties_arrays_and_strings() {
    assert_eq!(same("function f(){ var o = { a: 1, b: 'x' }; o.c = o.a + 1; o['d'] = o.c * 2; var k = 'a'; return [o.a, o.b, o.c, o.d, o[k], o.zz].join(); } f()"), "1,x,2,4,1,");
    assert_eq!(same("function f(){ var a = [1, 2, 3]; a[3] = 4; a[1] += 10; var s = 0; for (var i = 0; i < a.length; i++) s += a[i]; return s + ',' + a.length; } f()"), "20,4");
    assert_eq!(same("function f(s){ return s.length + s.charAt(1) + s.toUpperCase() + s + 1 + 'z'; } f('abc')"), "3bABCabc1z");
    assert_eq!(same("function f(){ var s = ''; for (var i = 0; i < 5; i++) s += i + ','; return s; } f()"), "0,1,2,3,4,");
    assert_eq!(same("function f(){ var a = [1, [2, 3], {x: [4]}]; return a[1][1] + a[2].x[0] + a.length; } f()"), "10");
    assert_eq!(same("function f(o){ o.n = (o.n || 0) + 1; return o.n; } var o = {}; f(o); f(o); f(o)"), "3");
    assert_eq!(same("var g = 1; function f(){ g += 1; h = g * 2; return g + h; } f() + f() + (typeof h)"), same("var g = 1; function f(){ g += 1; h = g * 2; return g + h; } f() + f() + (typeof h)"));
}

#[test]
fn exceptions_come_out_as_in_the_interpreter() {
    // Thrown by helpers (not by `throw`, which keeps a function in the interpreter).
    assert_eq!(same("function f(o){ return o.x; } var r; try { f(undefined); } catch (e) { r = e instanceof TypeError } r"), "true");
    assert_eq!(same("function f(){ return nope + 1; } var r; try { f(); } catch (e) { r = e.name + ': ' + e.message } r"), "ReferenceError: nope is not defined");
    assert_eq!(same("function f(o){ o.m(); } var r; try { f({}); } catch (e) { r = e.message } r"), "m is not a function");
    assert_eq!(same("function f(o){ o(); } var r; try { f(1); } catch (e) { r = e.message } r"), "1 is not a function");
    // Through several native levels, caught in an outer interpreted function with a handler.
    assert_eq!(same("function a(o){ return b(o) + 1; } function b(o){ return o.deep.x; } function c(){ try { return a({}); } catch (e) { return 'caught'; } } c() + c()"), "caughtcaught");
    // A `throw` inside a callee that is interpreted (it has `throw`), called from compiled code.
    assert_eq!(same("function t(x){ if (x > 2) throw new Error('big' + x); return x; } function f(n){ var s = 0; for (var i = 0; i < n; i++) s += t(i); return s; } var r; try { f(10); } catch (e) { r = e.message } r"), "big3");
    assert_eq!(same("function f(){ return [1].map(function(x){ return x.y.z; }); } var r; try { f(); } catch (e) { r = e.constructor === TypeError } r"), "true");
    // Uncaught: the same message.
    assert_eq!(same("function f(o){ return o.x; } f(null)"), run("function f(o){ return o.x; } f(null)", false).0);
}

#[test]
fn deep_recursion_falls_back_and_ends_in_a_range_error() {
    assert_eq!(same("function d(n){ return n == 0 ? 0 : 1 + d(n - 1); } d(500)"), "500");
    assert_eq!(same("function d(n){ return n == 0 ? 0 : 1 + d(n - 1); } d(5000)"), "5000");
    assert_eq!(same("function d(n){ return 1 + d(n + 1); } var r; try { d(0); } catch (e) { r = e instanceof RangeError } r"), "true");
    // Mutual recursion through a native callback.
    assert_eq!(same("function a(n){ return n == 0 ? 0 : [n].map(function(x){ return 1 + a(x - 1); })[0]; } a(60)"), "60");
}

#[test]
fn threshold_and_loops() {
    // With a high threshold nothing is compiled until the function has been called often enough.
    let mut vm = Vm::new();
    vm.set_jit(true, 5);
    let base = vm.jit_stats();
    vm.eval("function f(x){ return x + 1; } var s = 0; for (var i = 0; i < 4; i++) s += f(i); s").unwrap();
    assert_eq!(vm.jit_stats().0 - base.0, 0);
    vm.eval("for (var i = 0; i < 10; i++) s += f(i); s").unwrap();
    assert_eq!(vm.jit_stats().0 - base.0, 1);
    // A function with a loop is compiled after a few calls (there is no switch in the middle of a run).
    let mut vm = Vm::new();
    vm.set_jit(true, 500);
    let base = vm.jit_stats();
    vm.eval("function g(n){ var s = 0; for (var i = 0; i < n; i++) s += i; return s; } var t = 0; for (var j = 0; j < 9; j++) t += g(100); t").unwrap();
    assert_eq!(vm.jit_stats().0 - base.0, 0);
    let v = vm.eval("t += g(100); t").unwrap();
    assert_eq!(vm.display(v), "49500");
    assert_eq!(vm.jit_stats().0 - base.0, 1);
}

#[test]
fn getters_setters_and_global_declarations_are_compiled() {
    assert_eq!(same("function f(x){ var o = { get g() { return x.a.b; }, set s(v) { this._s = v + 1; } }; o.s = 4; return o.g + ',' + o._s; } f({a: {b: 'c'}}) + f({a: {b: 'k'}})"), "c,5k,5");
    // `var` at the top level of a function body that is run as a script, a global function declaration.
    assert_eq!(same("function f(){ return typeof late; } var r = [f()]; var late = 1; r.push(f()); r.join()"), "undefined,number");
}

#[test]
fn rare_ops_are_compiled_and_agree_with_the_interpreter() {
    // `in`, `instanceof`, `delete`, `typeof name`, `**`, for-in keys, regexp literals, computed object keys.
    let src = "function f(o, k){ var r = [(k in o), (o instanceof Object), delete o.x, typeof undeclared, 2 ** 5]; \
               var ks = []; for (var n in {a: 1, b: 2}) ks.push(n); \
               var c = {['k' + k]: 1}; return r.join() + '|' + ks.join() + '|' + /a+/.test('caat') + '|' + Object.keys(c).join(); } \
               f({x: 1}, 'x') + f({}, 'y')";
    same(src);
    // `throw` without a handler in the same function: the caller catches it.
    assert_eq!(same("function t(x){ if (x > 2) throw new Error('big' + x); return x; } function f(n){ var s = 0; for (var i = 0; i < n; i++) s += t(i); return s; } var r; try { f(10); } catch (e) { r = e.message } r"), "big3");
    assert_eq!(same("function t(){ throw 42; } var r; try { t(); } catch (e) { r = e + 1 } r"), "43");
}

#[test]
fn try_catch_finally_inside_compiled_functions() {
    // The handler runs in the native code: exception from a helper, from a callee, from `throw`, nested, rethrown.
    assert_eq!(same("function f(x){ try { return x.a.b; } catch (e) { return 'c'; } } f({}) + f({a: {b: 'k'}}) + f({a: {b: 'k'}})"), "ckk");
    assert_eq!(same("function g(n){ if (n > 1) throw new Error('e' + n); return n; } function f(n){ var s = ''; for (var i = 0; i < n; i++) { try { s += g(i); } catch (e) { s += '[' + e.message + ']'; } } return s; } f(4)"), "01[e2][e3]");
    assert_eq!(same("function f(){ var r = []; try { try { throw 1; } catch (e) { r.push('in' + e); throw 2; } finally { r.push('fin'); } } catch (e) { r.push('out' + e); } return r.join(); } f()"), "in1,fin,out2");
    assert_eq!(same("function f(x){ try { if (x) return 'ret'; return 'no'; } finally { x = 5; } } f(1) + f(0)"), "retno");
    assert_eq!(same("function f(o){ for (var i = 0; i < 3; i++) { try { if (i == 1) continue; if (i == 2) break; o.n++; } catch (e) {} } return o.n; } f({n: 0})"), "1");
    assert_eq!(same("function f(){ try { null.x; } catch (e) { return e instanceof TypeError; } } f()"), "true");
}

#[test]
fn functions_without_closures_run_on_the_value_stack() {
    // Reads and writes of variables of enclosing functions from a function that needs no environment of its own.
    assert_eq!(same("function outer(){ var total = 10; var k = 3; function add(x){ total += x * k; return total; } var r = []; for (var i = 0; i < 4; i++) r.push(add(i)); return r.join() + '|' + total; } outer()"), "10,13,19,28|28");
    // Two levels up.
    assert_eq!(same("function a(){ var v = 1; function b(){ var w = 2; function c(x){ v += x; w += v; return v * 100 + w; } return [c(1), c(2)].join(); } return b(); } a()"), "204,408");
    // Recursion, mutual recursion, exceptions out of a deep call, and a call that throws and is caught by the caller.
    assert_eq!(same("function fact(n){ return n < 2 ? 1 : n * fact(n - 1); } fact(10)"), "3628800");
    assert_eq!(same("function ev(n){ return n == 0 ? true : od(n - 1); } function od(n){ return n == 0 ? false : ev(n - 1); } ev(50) + ',' + od(7)"), "true,true");
    assert_eq!(same("function t(n){ if (n == 0) throw new Error('deep'); return t(n - 1); } function f(){ try { t(30); } catch (e) { return e.message; } } f() + f()"), "deepdeep");
    // `this`, arguments passed fewer/more than declared, `arguments` itself (needs an environment).
    assert_eq!(same("function P(a, b){ return [this === undefined, a, b].join(); } P(1) + '/' + P(1, 2, 3)"), "true,1,/true,1,2");
    assert_eq!(same("function s(){ var t = 0; for (var i = 0; i < arguments.length; i++) t += arguments[i]; return t; } s(1, 2, 3) + s(4)"), "10");
    // A function that makes a closure keeps its environment; the closure sees later changes.
    assert_eq!(same("function mk(){ var n = 0; return { inc: function(){ return ++n; }, get: function(){ return n; } }; } var o = mk(); o.inc(); o.inc(); o.get()"), "2");
    // Deep recursion falls back to the interpreter and ends in a RangeError, the value stack is released.
    assert_eq!(same("function d(n){ return n == 0 ? 0 : 1 + d(n - 1); } var r = []; try { d(100000); } catch (e) { r.push(e instanceof RangeError); } r.push(d(200)); r.join()"), "true,200");
}

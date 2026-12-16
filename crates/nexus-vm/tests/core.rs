use nexus_vm::{Value, Vm};

fn run(src: &str) -> String {
    let mut vm = Vm::new();
    let v = vm.eval(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    vm.display(v)
}

fn fails(src: &str) -> String {
    Vm::new().eval(src).expect_err("should fail")
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(run("1 + 2 * 3"), "7");
    assert_eq!(run("(1 + 2) * 3"), "9");
    assert_eq!(run("10 % 4 + 2 ** 3"), "10");
    assert_eq!(run("7 / 2"), "3.5");
    assert_eq!(run("-5 + +'3'"), "-2");
    assert_eq!(run("5 & 3 | 8"), "9");
    assert_eq!(run("1 << 4 >> 2"), "4");
    assert_eq!(run("-1 >>> 28"), "15");
}

#[test]
fn strings_and_coercions() {
    assert_eq!(run("'a' + 'b' + 1"), "ab1");
    assert_eq!(run("1 + 2 + 'x'"), "3x");
    assert_eq!(run("'abc'.length"), "3");
    assert_eq!(run("'abc'[1]"), "b");
    assert_eq!(run("'5' * '4'"), "20");
    assert_eq!(run("typeof 'x' + typeof 1 + typeof undefined + typeof null + typeof {}"), "stringnumberundefinedobjectobject");
    assert_eq!(run("'a' < 'b'"), "true");
}

#[test]
fn equality() {
    assert_eq!(run("1 == '1'"), "true");
    assert_eq!(run("1 === '1'"), "false");
    assert_eq!(run("null == undefined"), "true");
    assert_eq!(run("null === undefined"), "false");
    assert_eq!(run("NaN === NaN"), "false");
    assert_eq!(run("'ab' === 'a' + 'b'"), "true");
}

#[test]
fn variables_and_scopes() {
    assert_eq!(run("var a = 1; let b = 2; const c = 3; a + b + c"), "6");
    assert_eq!(run("let x = 1; { let x = 2; } x"), "1");
    assert_eq!(run("var x = 1; { var x = 2; } x"), "2");
    assert_eq!(run("function f() { return g(); function g() { return 7; } } f()"), "7");
    assert_eq!(run("h(); function h() { return 1; } 5"), "5");
}

#[test]
fn control_flow() {
    assert_eq!(run("var s = 0; for (var i = 0; i < 5; i++) { s += i; } s"), "10");
    assert_eq!(run("var i = 0; while (true) { if (i >= 3) break; i++; } i"), "3");
    assert_eq!(run("var s = 0; for (var i = 0; i < 10; i++) { if (i % 2) continue; s += i; } s"), "20");
    assert_eq!(run("var n = 0; do { n++; } while (n < 4); n"), "4");
    assert_eq!(run("1 ? 'a' : 'b'"), "a");
    assert_eq!(run("0 || 'x'"), "x");
    assert_eq!(run("1 && 2"), "2");
    assert_eq!(run("null ?? 'd'"), "d");
    assert_eq!(run("0 ?? 'd'"), "0");
}

#[test]
fn functions_and_closures() {
    assert_eq!(run("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(15)"), "610");
    assert_eq!(
        run("function counter() { var c = 0; return function () { c++; return c; }; } var a = counter(); a(); a(); a()"),
        "3"
    );
    assert_eq!(run("var add = (a, b) => a + b; add(2, 3)"), "5");
    assert_eq!(run("var mk = x => y => x * y; mk(6)(7)"), "42");
    assert_eq!(run("(function () { return this; })() === undefined"), "true");
    assert_eq!(run("function f(a, b) { return b; } f(1)"), "undefined");
}

#[test]
fn objects_methods_and_this() {
    assert_eq!(run("var o = { a: 1, b: { c: 2 } }; o.a + o.b.c"), "3");
    assert_eq!(run("var o = { n: 5, get: function () { return this.n; } }; o.get()"), "5");
    assert_eq!(run("var o = {}; o.x = 1; o['y'] = 2; o.x + o.y"), "3");
    assert_eq!(run("var o = { k: 1 }; o.k += 4; o.k++; o.k"), "6");
    assert_eq!(run("var o = { a: 1 }; var k = 'a'; o[k] += 2; o[k]"), "3");
    assert_eq!(run("var o = { a: 1 }; o.missing"), "undefined");
    assert_eq!(run("var f = () => this; typeof f"), "function");
}

#[test]
fn prototypes_and_new() {
    let src = "function P(x) { this.x = x; } P.prototype.get = function () { return this.x; }; var p = new P(9); p.get()";
    assert_eq!(run(src), "9");
    assert_eq!(run("function Q() { return { z: 1 }; } new Q().z"), "1");
    assert_eq!(run("function A() {} var a = new A(); a.constructor === A"), "true");
}

#[test]
fn arrays() {
    assert_eq!(run("var a = [1, 2, 3]; a.length"), "3");
    assert_eq!(run("var a = []; a.push(1); a.push(2); a[0] + a[1]"), "3");
    assert_eq!(run("var a = [1, 2, 3]; a[1] = 9; a.join ? 1 : a"), "1,9,3");
    assert_eq!(run("var a = [5]; a[3] = 1; a.length"), "4");
    assert_eq!(run("var a = [1, 2]; a.pop() + a.length"), "3");
    assert_eq!(run("var a = [1, 2, 3]; var s = 0; for (var i = 0; i < a.length; i++) s += a[i]; s"), "6");
    assert_eq!(run("var a = [1, 2]; a[0]++; a[0]"), "2");
}

#[test]
fn builtins() {
    assert_eq!(run("Math.floor(3.7) + Math.max(1, 5, 3) + Math.abs(-2)"), "10");
    assert_eq!(run("String(12) + Number('4')"), "124");
    let mut vm = Vm::new();
    vm.eval("console.log('a', 1); console.log([1, 2]);").unwrap();
    assert_eq!(vm.output, vec!["a 1".to_string(), "1,2".to_string()]);
}

#[test]
fn number_formatting() {
    assert_eq!(run("0.1 + 0.2"), "0.30000000000000004");
    assert_eq!(run("1 / 0"), "Infinity");
    assert_eq!(run("0 / 0"), "NaN");
    assert_eq!(run("100"), "100");
    assert_eq!(run("-0"), "0");
}

#[test]
fn errors_are_reported() {
    assert!(fails("var x = ;").starts_with("SyntaxError"));
    assert!(fails("null.x").contains("Cannot read properties of null"));
    assert!(fails("var f = 3; f()").contains("is not a function"));
    assert!(fails("function f() { return f(); } f()").contains("Maximum call stack"));
    assert!(fails("class A {}").contains("unsupported"));
    assert!(fails("try { } catch (e) { }").contains("unsupported"));
}

#[test]
fn value_is_small_and_copy() {
    assert!(std::mem::size_of::<Value>() <= 16);
    let v = Value::Num(1.0);
    let w = v;
    assert_eq!(v, w);
}

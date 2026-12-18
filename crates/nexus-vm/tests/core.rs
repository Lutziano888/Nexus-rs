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
    assert_eq!(run("var a = [1, 2, 3]; a[1] = 9; a.join('-')"), "1-9-3");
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
    assert!(fails("with (x) {}").contains("unsupported") || fails("with (x) {}").contains("SyntaxError"));
    assert!(fails("throw new TypeError('boom')").contains("Uncaught TypeError: boom"));
    assert!(fails("undefinedName").contains("ReferenceError: undefinedName is not defined"));
}

#[test]
fn value_is_small_and_copy() {
    assert!(std::mem::size_of::<Value>() <= 16);
    let v = Value::Num(1.0);
    let w = v;
    assert_eq!(v, w);
}

#[test]
fn exceptions() {
    assert_eq!(run("var r; try { throw 5; } catch (e) { r = e + 1; } r"), "6");
    assert_eq!(run("var r = ''; try { null.x; } catch (e) { r = e.name + '|' + e.message; } r"), "TypeError|Cannot read properties of null (reading 'x')");
    assert_eq!(run("var l = []; try { l.push(1); } finally { l.push(2); } l.join()"), "1,2");
    assert_eq!(run("function f() { try { return 1; } finally { g = 2; } } var g = 0; f() + g"), "3");
    assert_eq!(run("function f() { try { throw 1; } catch (e) { return 'c'; } finally { g = 'f'; } } var g; f() + g"), "cf");
    assert_eq!(run("var s = 0; for (var i = 0; i < 5; i++) { try { if (i == 2) continue; if (i == 4) break; s += i; } finally { s += 10; } } s"), "54");
    assert_eq!(run("function thrower() { throw new Error('x'); } function f() { try { thrower(); } catch (e) { return e instanceof Error; } } f()"), "true");
    assert_eq!(run("var r = 0; try { try { throw 1; } finally { r += 1; } } catch (e) { r += 10; } r"), "11");
    assert_eq!(run("[3,1,2].map(function (x) { try { if (x == 1) throw 0; return x; } catch (e) { return -1; } }).join()"), "3,-1,2");
}

#[test]
fn switch_labels_and_loops() {
    assert_eq!(run("function f(x) { switch (x) { case 1: return 'a'; case 2: case 3: return 'b'; default: return 'z'; } } f(1) + f(3) + f(9)"), "abz");
    assert_eq!(run("var r = ''; switch (2) { case 1: r += 'a'; case 2: r += 'b'; case 3: r += 'c'; break; case 4: r += 'd'; } r"), "bc");
    assert_eq!(run("var r = ''; switch (7) { default: r += 'd'; case 1: r += 'a'; } r"), "da");
    assert_eq!(run("var n = 0; outer: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { if (j == 1) continue outer; if (i == 2) break outer; n++; } } n"), "2");
    assert_eq!(run("var o = {a: 1, b: 2}; var k = ''; for (var p in o) k += p; k"), "ab");
    assert_eq!(run("var s = 0; for (var v of [1, 2, 3]) s += v; s"), "6");
    assert_eq!(run("blk: { var x = 1; break blk; x = 2; } x"), "1");
}

#[test]
fn operators_and_objects() {
    assert_eq!(run("[] instanceof Array && !({} instanceof Array)"), "true");
    assert_eq!(run("'a' in {a: 1} && !('b' in {a: 1})"), "true");
    assert_eq!(run("var o = {a: 1, b: 2}; delete o.a; Object.keys(o).join()"), "b");
    assert_eq!(run("var o = { get x() { return 41 + 1; }, set x(v) { this.y = v; } }; o.x = 5; o.x + o.y"), "47");
    assert_eq!(run("function f() { return arguments.length + arguments[1]; } f(1, 2, 3)"), "5");
    assert_eq!(run("typeof notDefinedAnywhere"), "undefined");
    assert_eq!(run("function C(v) { this.v = v; } C.prototype.get = function () { return this.v; }; new C(4).get()"), "4");
    assert_eq!(run("var g = 1; function f() { return g; } globalThis.g = 5; f()"), "5");
}

#[test]
fn standard_library() {
    assert_eq!(run("[3, 1, 2].sort().join()"), "1,2,3");
    assert_eq!(run("[3, 1, 2].sort(function (a, b) { return b - a; }).join()"), "3,2,1");
    assert_eq!(run("[1, 2, 3, 4].filter(function (x) { return x % 2 == 0; }).map(function (x) { return x * x; }).join()"), "4,16");
    assert_eq!(run("[1, 2, 3].reduce(function (a, b) { return a + b; }, 10)"), "16");
    assert_eq!(run("'a,b,c'.split(',').length + 'Hello'.toUpperCase() + 'abc'.slice(1) + 'abcdef'.substring(4, 2)"), "3HELLObccd");
    assert_eq!(run("'  x '.trim() + 'abc'.indexOf('c') + 'x'.repeat(3) + String.fromCharCode(65)"), "x2xxxA");
    assert_eq!(run("JSON.stringify({a: [1, 'x', null], b: true})"), "{\"a\":[1,\"x\",null],\"b\":true}");
    assert_eq!(run("var o = JSON.parse('{\"a\": [1, 2, {\"b\": \"c\"}], \"d\": 1.5}'); o.a[2].b + o.d + o.a.length"), "c1.53");
    assert_eq!(run("parseInt('42px') + parseFloat('1.5e1x') + Number('7') + (255).toString(16)"), "64ff");
    assert_eq!(run("function f(a, b) { return this.x + a + b; } f.call({x: 1}, 2, 3) + f.apply({x: 10}, [1, 1]) + f.bind({x: 100}, 1)(1)"), "120");
    assert_eq!(run("Object.assign({}, {a: 1}, {b: 2}).b + Object.create({z: 3}).z"), "5");
    assert_eq!(run("var o = {}; Object.defineProperty(o, 'v', { get: function () { return 9; } }); o.v"), "9");
    assert_eq!(run("(1234.5678).toFixed(2) + Math.round(2.5) + Math.min() + Array.isArray([])"), "1234.573Infinitytrue");
}

#[test]
fn regular_expressions() {
    assert_eq!(run("/a+b/.test('xaab')"), "true");
    assert_eq!(run("var m = /(\\d+)-(\\d+)/.exec('tel 12-345 x'); m[1] + m[2] + m.index"), "123454");
    assert_eq!(run("'a1b22c333'.replace(/\\d+/g, '#')"), "a#b#c#");
    assert_eq!(run("'John Smith'.replace(/(\\w+)\\s(\\w+)/, '$2, $1')"), "Smith, John");
    assert_eq!(run("'a-b_c'.split(/[-_]/).join('|')"), "a|b|c");
    assert_eq!(run("'x1y2'.match(/\\d/g).join()"), "1,2");
    assert_eq!(run("'abc'.replace(/b/, function (m) { return m.toUpperCase(); })"), "aBc");
    assert_eq!(run("/^(?=a)ab\\1?/i.test('AB')"), "true");
    assert_eq!(run("var re = /o/g; var n = 0; while (re.exec('foo boo')) n++; n"), "4");
    assert_eq!(run("new RegExp('a.c', 'i').test('xABCx') + ' ' + /x/gi"), "true /x/gi");
    assert_eq!(run("'a.b'.replace('.', '-') + 'aaa'.replaceAll('a', 'b')"), "a-bbbb");
    assert_eq!(run("'héllo wörld'.replace(/ö/, 'o').search(/w/)"), "6");
}

#[test]
fn finally_runs_on_return() {
    assert_eq!(
        run("var log=[]; function f(){ try { return 1; } finally { log.push('f'); } } f(); f(); log.length"),
        "2"
    );
    assert_eq!(
        run("var n=0; function g(){ for(var i=0;i<3;i++){ try { if(i==1) continue; if(i==2) break; } finally { n++; } } return n; } g()"),
        "3"
    );
}

#[test]
fn includes_and_pop_semantics() {
    assert_eq!(run("var a={},b={}; var r=[a]; [r.includes(b), r.includes(a)].join()"), "false,true");
    assert_eq!(run("var a={},r=[]; r.push(a); r.pop(); r.includes(a)"), "false");
    assert_eq!(run("var r=[]; function f(y){ if(r.includes(y)) throw Error('c'); r.push(y); try { return g(y) } finally { r.pop() } } function g(y){ return y.n>0 ? f({n:y.n-1}) : 1 } f({n:3})"), "1");
    assert_eq!(run("var r=[]; var k={}; function f(y,d){ if(r.includes(y)) return 'circ'; r.push(y); try { var m=1; if(d==0) return 'ok'; return f({},d-1)+f(y,0)==='x'?1:'v' } finally { r.pop() } } f(k,2)"), "v");
}

#[test]
fn finally_on_throw_across_frames() {
    assert_eq!(run("var r=[1]; function f(){ try { throw 1 } finally { r.pop() } } try { f() } catch(e){} r.length"), "0");
    assert_eq!(run("var r=[1,2]; function f(){ try { g() } finally { r.pop() } } function g(){ try { throw 1 } finally { r.pop() } } try { f() } catch(e){} r.length"), "0");
    assert_eq!(run("var r=[1]; function f(){ try { return 5 } finally { r.pop() } } var x=0; try { x=f() } catch(e){} x+':'+r.length"), "5:0");
    assert_eq!(run("var r=[1]; function f(){ try { try { return 5 } finally { r.pop() } } catch(e){ return 9 } } f()+':'+r.length"), "5:0");
    assert_eq!(run("var r=[1]; function f(){ try { return (function(){ throw 1 })() } catch(e){ return 7 } finally { r.pop() } } f()+':'+r.length"), "7:0");
}

#[test]
fn symbol_iterator_protocol() {
    assert_eq!(
        run("function c(G){var y=typeof Symbol!='undefined'&&Symbol.iterator&&G[Symbol.iterator]; if(y) return y.call(G); throw Error('no')} var m=new Map(); m.set('a',1); var it=c(m); var r=it.next(); var s=c(new Set([5,6])); var t=c('hi'); r.value[0]+r.value[1]+':'+s.next().value+':'+t.next().value+':'+c([7]).next().value"),
        "a1:5:h:7"
    );
}

#[test]
fn di_container_shape() {
    let src = r#"
    var Iie = function(k){this.key=k};
    var ahr, Uht;
    ahr=function(G,y,k){k=k===void 0?!1:k;
      if(G.resolving.includes(y))throw Error("yd`"+y);if(G.cachedValues.has(y))return G.cachedValues.get(y);
      if(G.providers.has(y)){G.resolving.push(y);try{var m=G.providers.get(y);var a=k;
        if(m.useValue!==void 0)var U=m.useValue;
        else if(m.useFactory){var q=m.deps?Uht(G,m.deps):[];U=m.useFactory.apply(m,q)}
        else{if(!a)throw Error("Ad`"+y);U=void 0}
        m.skipCache||G.cachedValues.set(y,U);
        return U}finally{G.resolving.pop()}}
      if(!k)throw Error("zd`"+y);};
    Uht=function(G,y){return y?y.map(function(k){return k instanceof Iie?ahr(G,k.key,!0):ahr(G,k)}):[]};
    var A={},B={},C={};
    var G={resolving:[],cachedValues:new Map(),providers:new Map()};
    G.providers.set(A,{useValue:1});
    G.providers.set(B,{useFactory:function(a){return a+1},deps:[A]});
    G.providers.set(C,{useFactory:function(a,b){return a+b},deps:[A,B]});
    ahr(G,C)+':'+ahr(G,B)+':'+G.resolving.length
    "#;
    assert_eq!(run(src), "3:2:0");
}

#[test]
fn proto_assignment() {
    assert_eq!(run("var P={f:function(){return 7}}; var o={}; o.__proto__=P; o.f()+':'+(Object.getPrototypeOf(o)===P)+':'+(o.__proto__===P)"), "7:true:true");
}

#[test]
fn collector_frees_garbage_and_keeps_what_is_reachable() {
    let mut vm = Vm::new();
    vm.eval(
        "var keep = { list: [1, 2, { name: 'x' + 'y' }] };
         function make() { var n = 0; return function () { n++; return keep.list[2].name + n; }; }
         var counter = make();
         var acc = { get v() { return 7; } };
         for (var i = 0; i < 2000; i++) { var junk = { i: i, s: 'junk' + i, a: [i, i + 1], f: function () { return i; } }; }",
    )
    .unwrap();
    let before = vm.live_objects();
    let (objects, strings) = vm.collect(&[]);
    assert!(objects > 1500, "freed only {objects} of {before}");
    assert!(strings > 1500, "freed only {strings} strings");
    let v = vm.eval("counter() + counter() + acc.v").unwrap();
    assert_eq!(vm.display(v), "xy1xy27");
    // The freed slots serve new objects without disturbing the live ones.
    let v = vm.eval("var s = 0, all = []; for (var j = 0; j < 3000; j++) { all.push({ k: j, t: 'n' + j }); } for (var j = 0; j < all.length; j++) { s += all[j].k + all[j].t.length; } s + keep.list[1]").unwrap();
    assert_eq!(vm.display(v), "4512392");
    vm.collect(&[]);
    let v = vm.eval("all[2999].t + counter()").unwrap();
    assert_eq!(vm.display(v), "n2999xy3");
}

#[test]
fn fused_compare_jumps_keep_semantics() {
    // A jump from `&&` lands right before the branch; the compare must not swallow it.
    assert_eq!(run("var r = ''; function t(a,b,c,d){ if (a < b && c < d) return 'y'; return 'n'; } r = t(1,2,3,4) + t(2,1,3,4) + t(1,2,4,3); r"), "ynn");
    assert_eq!(run("var n = 0; for (var i = 0; i <= 5; i++) { if (i >= 2 && i !== 4) n++; } n"), "3");
    assert_eq!(run("var a = NaN, r = 0; if (a < 1) r += 1; if (a >= 1) r += 2; if (!(a < 1)) r += 4; r"), "4");
    assert_eq!(run("var s = 0; while ('2' > '10') { s = 9; break; } s"), "9");
    assert_eq!(run("var x = 3, r = ''; if (x === 3) r += 'a'; if (x !== 3) r += 'b'; r"), "a");
}

#[test]
fn discarded_assignments_and_updates() {
    assert_eq!(run("var i = 5; i++; ++i; i--; i += 10; i *= 2; i"), "32");
    assert_eq!(run("var s = '1'; s++; s"), "2");
    assert_eq!(run("function f(){ var a = 1, b; for (var k = 0; k < 3; k++, a += 2) b = a; return a * 10 + b } f()"), "75");
    assert_eq!(run("let q = 1; { q += 4; } q"), "5");
}

#[test]
fn instanceof_asks_symbol_has_instance() {
    let define = "function A() {} Object.defineProperty(A, Symbol.hasInstance, { value: function (v) { return this === A && v === 7; } });";
    assert_eq!(run(&format!("{define} [7 instanceof A, 8 instanceof A].join()")), "true,false");
    // A constructor without its own answer keeps the prototype walk.
    assert_eq!(run("function B() {} function C() {} C.prototype = Object.create(B.prototype); [new C() instanceof B, ({}) instanceof B].join()"), "true,false");
}

/// A regex that runs again is not compiled again, but every evaluation is still its own object.
#[test]
fn a_reused_regex_keeps_objects_and_flags_apart() {
    let src = "function make(f) { return new RegExp('a', f); }
        var x = make('g'), y = make('g'), z = make('gi');
        x.exec('aa');
        [x === y, x.lastIndex, y.lastIndex, z.test('A'), x.test('A'), make('gi').flags].join()";
    assert_eq!(run(src), "false,1,0,true,false,gi");
}

/// Collecting can be put off while a page loads: each run marks everything the page has built so far.
#[test]
fn a_higher_loading_floor_puts_collecting_off() {
    let fill = "var keep = []; for (var i = 0; i < 400000; i++) keep.push({});";
    let mut usual = Vm::new();
    // Whatever `NEXUS_GC_FLOOR` says in this shell.
    usual.set_loading_gc_floor(0);
    usual.eval(fill).expect("runs");
    assert!(usual.gc_wanted());
    let mut patient = Vm::new();
    patient.set_loading_gc_floor(1_200_000);
    patient.eval(fill).expect("runs");
    assert!(!patient.gc_wanted());
}

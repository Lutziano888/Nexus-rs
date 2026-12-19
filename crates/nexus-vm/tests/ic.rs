//! Inline caches (`NEXUS_IC=1`) must not change results: each program runs with and without them.
use nexus_vm::Vm;

fn run(src: &str, ic: bool) -> String {
    let mut vm = Vm::new();
    vm.set_inline_caches(ic);
    match vm.eval(src) {
        Ok(v) => vm.display(v),
        Err(e) => format!("ERR {e}"),
    }
}

fn same(src: &str) -> String {
    let (a, b) = (run(src, false), run(src, true));
    assert_eq!(a, b, "differs for:\n{src}");
    a
}

#[test]
fn own_and_inherited_properties() {
    assert_eq!(same("function P(x){ this.x = x; this.y = 2; } P.prototype.get = function(){ return this.x + this.y; }; var t = 0; for (var i = 0; i < 50; i++) { t += new P(i).get(); } t"), "1325");
    // The same site sees objects whose property is at different positions.
    assert_eq!(same("var a = { x: 1, y: 2 }, b = { y: 3, x: 4 }, c = { z: 0, y: 1, x: 5 }; var s = 0; var l = [a, b, c, a, b, c]; for (var i = 0; i < l.length; i++) s += l[i].x * 10 + l[i].y; s"), "212");
    // A property that is deleted and added again moves.
    assert_eq!(same("var o = { a: 1, b: 2, c: 3 }; function g(){ return o.b; } var r = [g(), g()]; delete o.a; r.push(g()); delete o.b; r.push(g()); o.b = 9; r.push(g()); r.join()"), "2,2,2,,9");
}

#[test]
fn prototype_changes_after_caching() {
    // An inherited method shadowed by an own property later on.
    assert_eq!(same("var proto = { m: function(){ return 'p'; } }; var o = Object.create(proto); function call(){ return o.m(); } var r = [call(), call()]; o.m = function(){ return 'own'; }; r.push(call(), call()); r.join()"), "p,p,own,own");
    // The prototype's property is replaced, or turned into an accessor.
    assert_eq!(same("var proto = { v: 1 }; var o = Object.create(proto); function g(){ return o.v; } var r = [g(), g()]; proto.v = 2; r.push(g()); Object.defineProperty(proto, 'v', { get: function(){ return 7; } }); r.push(g(), g()); r.join()"), "1,1,2,7,7");
    // Another prototype object in the same site.
    assert_eq!(same("var p1 = { v: 'a' }, p2 = { w: 0, v: 'b' }; var os = [Object.create(p1), Object.create(p2), Object.create(p1)]; var r = []; for (var round = 0; round < 3; round++) for (var i = 0; i < os.length; i++) r.push(os[i].v); r.join('')"), "abaabaaba");
    assert_eq!(same("var p1 = { v: 'a' }, p2 = { v: 'b' }; var o = Object.create(p1); function g(){ return o.v; } var r = [g(), g()]; Object.setPrototypeOf(o, p2); r.push(g(), g()); r.join('')"), "aabb");
}

#[test]
fn writes() {
    assert_eq!(same("var o = { a: 1, b: 2 }; function s(v){ o.b = v; } s(5); s(6); delete o.a; s(7); o.b + ':' + Object.keys(o).join()"), "7:b");
    // Writing where the setter lives on the prototype, and where the own property is a setter.
    assert_eq!(same("var log = []; var proto = { set v(x){ log.push('set' + x); } }; var o = Object.create(proto); function w(x){ o.v = x; } w(1); w(2); Object.defineProperty(o, 'v', { value: 5, writable: true, enumerable: true, configurable: true }); w(3); log.join() + o.v"), "set1,set23"); 
    assert_eq!(same("var a = []; function f(v){ a.length = v; } f(3); f(1); a.length"), "1");
    assert_eq!(same("var o = {}; function w(k){ o.p = k; } for (var i = 0; i < 20; i++) w(i); o.p"), "19");
}

#[test]
fn arrays_strings_and_functions() {
    assert_eq!(same("var a = [3,1,2]; function m(){ return a.push(9) + a.length; } m() + m()"), "18");
    assert_eq!(same("function f(){} f.p = 1; function g(){ return f.p + (f.prototype.constructor === f ? 1 : 0); } g() + g()"), "4");
    assert_eq!(same("var s = 'abc'; function g(){ return s.length + s.charAt(1); } g() + g()"), "3b3b");
}

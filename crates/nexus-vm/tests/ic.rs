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

#[test]
fn shapes_follow_the_order_and_set_of_names() {
    // Same names, different order: different positions behind one site.
    assert_eq!(same("function mk(f){ var o = {}; if (f) { o.a = 1; o.b = 2; } else { o.b = 20; o.a = 10; } return o; } var l = [mk(1), mk(0), mk(1), mk(0)]; var r = []; for (var i = 0; i < l.length; i++) r.push(l[i].a + '/' + l[i].b); r.join()"), "1/2,10/20,1/2,10/20");
    // Deleting gives an object that is no longer tracked; later adds must not match an old shape.
    assert_eq!(same("function g(o){ return o.c; } var a = {a: 1, b: 2, c: 3}, b = {a: 1, b: 2, c: 3}; var r = [g(a), g(b), g(a), g(b)]; delete b.a; r.push(g(b), g(a)); b.a = 5; r.push(g(b)); r.join()"), "3,3,3,3,3,3,3");
    // Many properties: past the tracked size, results stay right.
    assert_eq!(same("var o = {}; for (var i = 0; i < 40; i++) o['p' + i] = i; function g(x){ return x.p39 + x.p0; } var r = [g(o), g(o)]; o.p39 = 100; r.push(g(o)); r.join()"), "39,39,100");
    // An accessor defined over a cached data property.
    assert_eq!(same("var o = {a: 1, b: 2}; function g(){ return o.b; } var r = [g(), g()]; Object.defineProperty(o, 'b', {get: function(){ return 'acc'; }}); r.push(g(), g()); r.join()"), "2,2,acc,acc");
    // Writes through a site that sees two shapes.
    assert_eq!(same("function s(o){ o.x = 7; return o.x; } var a = {x: 1}, b = {y: 0, x: 2}, c = {}; var r = [s(a), s(b), s(a), s(b), s(c), s(c)]; r.join() + JSON.stringify([a, b, c])"), "7,7,7,7,7,7[{\"x\":7},{\"y\":0,\"x\":7},{\"x\":7}]");
}

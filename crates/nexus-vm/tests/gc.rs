//! The generational collector must never free something a script can still reach. The same random program runs
//! twice, once in a Vm that never collects and once in a Vm that collects (young or full) after nearly every
//! step with the verifier on (`NEXUS_VM_GCVERIFY`: before a young sweep it traces everything and panics on a live
//! object the young collection would free). The checksums of every step must match.
use nexus_vm::Vm;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const SETUP: &str = r#"
var A = [], M = {}, S = '', B = [], G = [], N = 0;
var counter = (function () { var last = { n: 0 }; return function () { last = { n: last.n + 1, prev: last.n > 3 ? null : last }; return last.n; }; })();
var acc = (function () { var s = ''; return function (x) { s += x; if (s.length > 200) s = s.slice(100); return s; }; })();
function checksum() {
  var t = 0, i, k;
  for (i = 0; i < A.length; i++) {
    var o = A[i];
    t += o.id + o.name.length + o.tags.join(',').length + (o.ref ? o.ref.v.length + (o.ref.w ? o.ref.w.length : 0) : 0);
  }
  for (k in M) { t += M[k].length + String(M[k][0]).length; }
  for (i = 0; i < B.length; i++) { t += B[i](); }
  for (i = 0; i < G.length; i++) { t += G[i].g; }
  return t + ':' + S.length + ':' + A.length + ':' + counter() + ':' + acc('q');
}
"#;

fn step(rng: &mut Rng) -> String {
    let n = rng.below(1000);
    match rng.below(14) {
        0 => format!("A.push({{ id: {n}, name: 'name' + {n}, tags: [{n}, 'x' + {n}] }}); N++;"),
        1 => format!("if (A.length) {{ A[{n} % A.length].ref = {{ v: 'ref' + {n} }}; }}"),
        2 => format!("if (A.length) {{ A[{n} % A.length].tags.push('t' + {n}); }}"),
        3 => "if (A.length > 40) { A.splice(3, 7); }".to_string(),
        4 => format!("M['k' + ({n} % 30)] = [{n}, 'v' + {n}, {{ z: {n} }}];"),
        5 => format!("S += 'chunk{n}';"),
        6 => format!("(function () {{ var junk = []; for (var i = 0; i < 300; i++) junk.push({{ a: i, b: 'j' + i }}); }})();"),
        7 => format!("B.push((function (x) {{ return function () {{ x = {{ q: x.q + 1 }}; return x.q; }}; }})({{ q: {n} }})); if (B.length > 20) B.shift();"),
        8 => format!("var o{n} = {{}}; Object.defineProperty(o{n}, 'g', {{ get: function () {{ return {n} + 1; }} }}); G.push(o{n}); if (G.length > 15) G.shift();"),
        9 => format!("if (A.length) {{ var e = A[{n} % A.length]; e.ref = e.ref || {{ v: 'r' }}; e.ref.w = 'w' + {n}; }}"),
        10 => format!("if (A.length > 2) {{ A.sort(function (a, b) {{ return (a.id % 7) - (b.id % 7); }}); }}"),
        11 => format!("if (A.length) {{ var h = A[{n} % A.length]; A[{n} % A.length] = {{ id: h.id, name: h.name + '!', tags: h.tags.slice(0, 2) }}; }}"),
        12 => format!("S = S.length > 400 ? S.slice(200) + 'x{n}' : S + 'y{n}';"),
        _ => format!("var f{n} = function (a) {{ return a + '{n}'; }}.bind(null, 'b'); M['bound'] = [f{n}(), f{n}, 1];"),
    }
}

fn run_program(seed: u64, collect: bool) -> Vec<String> {
    let mut rng = Rng(seed);
    let mut grng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
    let mut vm = Vm::new();
    vm.eval(SETUP).unwrap();
    let mut out = Vec::new();
    for i in 0..500 {
        let code = step(&mut rng);
        if let Err(e) = vm.eval(&code) {
            panic!("step {i}: {e}\n{code}");
        }
        let v = vm.eval("checksum()").unwrap_or_else(|e| panic!("checksum after step {i} ({code}): {e}"));
        out.push(vm.display(v));
        if std::env::var_os("GCDBG").is_some() { eprintln!("[{collect}] {i}: {code} => {}", out.last().unwrap()); }
        if collect {
            let c = grng.below(10);
            if std::env::var_os("GCDBG").is_some() { eprintln!("   gc {c}"); }
            match c {
                0..=6 => {
                    vm.collect_young(&[]);
                }
                7 => {
                    vm.collect_full(&[]);
                }
                _ => {}
            }
        }
    }
    if collect {
        let st = vm.gc_stats;
        assert!(st.minors > 50 && st.majors > 10, "{st:?}");
    }
    out
}

#[test]
fn collecting_never_changes_results() {
    unsafe { std::env::set_var("NEXUS_VM_GCVERIFY", "1") };
    for seed in [1u64, 2, 3, 99, 12345, 777_777] {
        let plain = run_program(seed, false);
        let gc = run_program(seed, true);
        assert_eq!(plain.len(), gc.len());
        for (i, (a, b)) in plain.iter().zip(&gc).enumerate() {
            assert_eq!(a, b, "seed {seed} step {i}");
        }
    }
}

#[test]
fn young_collection_frees_garbage_and_keeps_old_data() {
    unsafe { std::env::set_var("NEXUS_VM_GCVERIFY", "1") };
    let mut vm = Vm::new();
    vm.eval("var keep = { list: [] };").unwrap();
    vm.collect_full(&[]);
    let base = vm.live_objects();
    // Garbage only: a young collection takes it all.
    vm.eval("(function () { for (var i = 0; i < 5000; i++) { var t = { a: [i], b: 's' + i }; } })();").unwrap();
    assert!(vm.live_objects() > base + 5000);
    vm.collect_young(&[]);
    assert!(vm.live_objects() <= base + 5, "{} vs {base}", vm.live_objects());
    // An old object that gets a young value keeps it across a young collection.
    vm.eval("keep.list.push({ v: 'young' + 1 }); keep.x = 'str' + 2;").unwrap();
    vm.collect_young(&[]);
    vm.eval("(function () { for (var i = 0; i < 3000; i++) { var t = { a: i }; } })();").unwrap();
    vm.collect_young(&[]);
    let v = vm.eval("keep.list[0].v + keep.x").unwrap();
    assert_eq!(vm.display(v), "young1str2");
}

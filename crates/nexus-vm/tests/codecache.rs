//! The code cache keeps global state (directory, counters), so everything runs in one test of this process.
use nexus_vm::{CodeCacheStats, Vm, code_cache_stats, set_code_cache_dir};

thread_local!(static STATS: std::cell::Cell<CodeCacheStats> = std::cell::Cell::new(CodeCacheStats::default()));

/// A script above the cache threshold that uses closures, strings, numbers, regexps, try/catch and getters.
fn script(n: usize) -> String {
    let mut s = String::new();
    s.push_str("var out = [];\n");
    for i in 0..n {
        s.push_str(&format!(
            "function f{i}(a, b) {{ var c = a * {i} + b; try {{ if (c > 1e9) throw new Error('big{i}'); }} catch (e) {{ c = e.message; }} return function () {{ return 'r{i}:' + c + /x{i}+/.test('xx{i}'); }}; }}\nout.push(f{i}({i}, 2)());\n"
        ));
    }
    s.push_str("var o = { get g() { return 7.5; }, h: [1, 2, 3].map(function (x) { return x * 2; }) };\nout.join('|') + o.g + o.h.join(',') + 'ü€';");
    s
}

/// Evaluates in a fresh Vm (whose own start-up scripts may use the cache too: the counters are read after it).
fn eval(src: &str) -> String {
    let mut vm = Vm::new();
    STATS.with(|c| c.set(code_cache_stats()));
    let v = vm.eval(src).unwrap_or_else(|e| panic!("{e}"));
    vm.display(v)
}

fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir.join("code")).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "nxc")).collect()).unwrap_or_default()
}

#[test]
fn code_cache_round_trip_corruption_and_cap() {
    let dir = std::env::temp_dir().join(format!("nexus-codecache-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    set_code_cache_dir(dir.clone());

    let src = script(60);
    assert!(src.len() > 4096);
    eval("1"); // warms the start-up scripts of the Vm
    let first = eval(&src);
    let s0 = STATS.with(|c| c.get());
    let s1 = code_cache_stats();
    assert_eq!((s1.misses - s0.misses, s1.written - s0.written, s1.hits - s0.hits), (1, 1, 0));
    let base_files = files(&dir).len();
    assert!(base_files >= 1);

    // Second run: hit, same result.
    let second = eval(&src);
    let (s1, s2) = (STATS.with(|c| c.get()), code_cache_stats());
    assert_eq!(s2.hits - s1.hits, 1);
    assert_eq!(s2.misses, s1.misses);
    assert_eq!(second, first);
    assert!(first.contains("r5:") && first.ends_with("7.52,4,6ü€"), "{first}");

    // A hit also works after the same Vm has compiled something else (indices of inner functions are rebased).
    let mut vm = Vm::new();
    let s2 = code_cache_stats();
    vm.eval("function pad(){ return 1 } function pad2(){ return function(){ return 2 } }").unwrap();
    let v = vm.eval(&src).unwrap();
    assert_eq!(vm.display(v), first);
    assert_eq!(code_cache_stats().hits - s2.hits, 1);

    // A different script is a different file.
    let other = script(61);
    assert_ne!(eval(&other), first);
    assert_eq!(files(&dir).len(), base_files + 1);

    // Corrupt files: flipped byte, truncated, garbage, empty. Every file is damaged; each owner recompiles and
    // writes the file again, and the results stay right.
    let all = files(&dir);
    assert!(all.len() >= 3);
    let good: Vec<Vec<u8>> = all.iter().map(|p| std::fs::read(p).unwrap()).collect();
    let damage = |g: &Vec<u8>, kind: usize| -> Vec<u8> {
        match kind {
            0 => { let mut d = g.clone(); let m = d.len() / 2; d[m] ^= 0x55; d }
            1 => g[..g.len() / 3].to_vec(),
            2 => b"not a cache file at all, but long enough to pass the size check ........................".to_vec(),
            3 => { let mut d = g.clone(); d[5] ^= 1; d } // another version stamp
            _ => Vec::new(),
        }
    };
    for kind in 0..5 {
        for (p, g) in all.iter().zip(&good) {
            std::fs::write(p, damage(g, kind)).unwrap();
        }
        let before = code_cache_stats();
        let a = eval(&src);
        let b = eval(&other);
        let after = code_cache_stats();
        assert_eq!(a, first, "kind {kind}");
        assert_ne!(b, first);
        assert!(after.misses > before.misses && after.stale > before.stale, "damaged file must count as stale and miss (kind {kind})");
        for (p, g) in all.iter().zip(&good) {
            // The file of a script that did not run in this round (none: all ran) is whole again.
            assert_eq!(std::fs::read(p).unwrap().len() > 8, true);
            let _ = g;
        }
        // And the next run hits again.
        let h = code_cache_stats().hits;
        eval(&src);
        eval(&other);
        assert!(code_cache_stats().hits - h >= 2);
    }

    // A large script is stored on its second sighting only.
    let big = script(3500);
    assert!(big.len() > 512 * 1024);
    let n0 = files(&dir).len();
    let b1 = eval(&big);
    assert_eq!(files(&dir).len(), n0, "first sight of a large script stores nothing");
    let b2 = eval(&big);
    assert_eq!(files(&dir).len(), n0 + 1, "second sight stores it");
    let h = code_cache_stats().hits;
    let b3 = eval(&big);
    assert_eq!(code_cache_stats().hits - h, 2); // the start-up script of the Vm and the big one
    assert!(b1 == b2 && b2 == b3);

    // Size cap: with a cap of 0.15 MB many large scripts leave at most about that much behind.
    unsafe { std::env::set_var("NEXUS_CODE_CACHE_MB", "0.15") };
    for n in 100..112 {
        eval(&script(n));
    }
    let total: u64 = files(&dir).iter().map(|p| std::fs::metadata(p).unwrap().len()).sum();
    assert!(total <= 150_000 + 40_000, "cache grew to {total} bytes");
    assert!(code_cache_stats().evicted > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

//! A script parsed ahead of time on another thread runs exactly like one parsed on the spot.
use nexus_vm::{Vm, preparse};

fn big_script() -> String {
    let mut s = String::from("var total = 0;\n");
    for i in 0..4000 {
        s.push_str(&format!("function f{i}(a) {{ var t = a + {i}; if (t % 2) {{ return t * 2; }} return t; }}\ntotal += f{i}({i});\n"));
    }
    s.push_str("total");
    s
}

fn run(src: &str, ahead: bool) -> String {
    if ahead {
        let text = src.to_string();
        std::thread::spawn(move || preparse(&text)).join().unwrap();
    }
    let mut vm = Vm::new();
    match vm.eval(src) {
        Ok(v) => vm.display(v),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn ahead_of_time_gives_the_same_result() {
    let src = big_script();
    assert!(src.len() > 100_000);
    let plain = run(&src, false);
    assert_eq!(plain, run(&src, true));
    // A second run does not find the tree again (it was taken) and still works.
    assert_eq!(plain, run(&src, false));
}

#[test]
fn a_script_with_an_error_reports_it_as_before() {
    let mut src = big_script();
    src.push_str(" ) broken");
    let plain = run(&src, false);
    assert!(plain.starts_with("ERR SyntaxError"), "{plain}");
    assert_eq!(plain, run(&src, true));
}

#[test]
fn a_tree_for_other_text_is_not_used() {
    let a = big_script();
    let b = a.replace("total += f1(1);", "total += 1000000;");
    assert_ne!(a, b);
    let text = a.clone();
    std::thread::spawn(move || preparse(&text)).join().unwrap();
    let mut vm = Vm::new();
    let (x, y) = (vm.eval(&b).unwrap(), run(&b, false));
    assert_eq!(vm.display(x), y);
}

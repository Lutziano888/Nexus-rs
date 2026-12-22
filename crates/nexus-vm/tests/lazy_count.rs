//! The count of lazily compiled functions is one for the whole process, so this test has a file (and a process) of its
//! own: beside other tests it counted theirs too.
use nexus_vm::{Vm, lazy_stats};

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

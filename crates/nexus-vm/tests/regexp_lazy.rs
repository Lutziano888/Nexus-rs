//! Big regular expressions are compiled when first used; small ones when written (errors surface there).
use nexus_vm::Vm;

fn run(src: &str) -> String {
    let mut vm = Vm::new();
    match vm.eval(src) {
        Ok(v) => vm.display(v),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn a_big_pattern_works_when_used() {
    let alts: Vec<String> = (0..400).map(|i| format!("word{i}x")).collect();
    let src = format!("var re = new RegExp('({})', 'g'); 'a word7x b word399x c'.replace(re, '<$1>')", alts.join("|"));
    assert_eq!(run(&src), "a <word7x> b <word399x> c");
    // Never used: no cost, no error.
    let src = format!("var re = new RegExp('({})'); typeof re + re.source.length", alts.join("|"));
    assert!(run(&src).starts_with("object"));
}

#[test]
fn a_small_invalid_pattern_still_throws_at_once() {
    assert_eq!(run("var r; try { new RegExp('(abc'); } catch (e) { r = e.name } r"), "SyntaxError");
    assert_eq!(run("/a+b/.test('caab') + ',' + 'x1y22'.replace(/\\d+/g, '#')"), "true,x#y#");
}

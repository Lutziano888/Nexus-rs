//! The V8 engine as a second JavaScript engine (`NEXUS_ENGINE=v8`).
pub use v8;
use std::sync::Once;

mod tasks;
pub use tasks::{next_task, own_isolate, run_tasks, set_waker};

static INIT: Once = Once::new();

pub fn init() {
    INIT.call_once(|| {
        // Bytecode is made with its source positions at once. V8 otherwise parses a function a second time when somebody
        // first reads `error.stack` below it; for a bundle in one function (YouTube: 9.8 MB) that took 400 ms.
        v8::V8::set_flags_from_string("--no-enable-lazy-source-positions");
        // Diagnostics: V8's own switches, for example `NEXUS_V8_FLAGS="--trace-gc --trace-deopt"`.
        if let Ok(flags) = std::env::var("NEXUS_V8_FLAGS") {
            v8::V8::set_flags_from_string(&flags);
        }
        let platform = v8::new_custom_platform(0, false, false, tasks::Tasks).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}

/// Runs a script and returns the result as text (spike).
pub fn eval(src: &str) -> Result<String, String> {
    init();
    let isolate = &mut v8::Isolate::new(Default::default());
    v8::scope!(let scope, isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);
    let code = v8::String::new(scope, src).ok_or("bad source")?;
    let script = v8::Script::compile(scope, code, None).ok_or("compile error")?;
    let r = script.run(scope).ok_or("run error")?;
    Ok(r.to_rust_string_lossy(scope))
}

#[cfg(test)]
mod tests {
    #[test]
    fn evaluates() {
        assert_eq!(super::eval("1 + 2 + 'x'").unwrap(), "3x");
    }
}

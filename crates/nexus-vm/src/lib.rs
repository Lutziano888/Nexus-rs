//! The Nexus JavaScript engine (work in progress).
//!
//! Pipeline: `oxc_parser` reads the source, [`compile`] turns the syntax tree into compact bytecode (one
//! [`FuncProto`] per function), and the [`Vm`] interprets it. Strings and objects live in arenas of the [`Vm`] and are
//! addressed by 32-bit handles ([`StrId`], [`ObjId`]); a [`Value`] is a small `Copy` enum.
//!
//! Milestone 1 covers the core language: numbers, strings, booleans, `null`/`undefined`, variables (`var`, `let`,
//! `const`), functions, closures, arrow functions, `this`, objects with prototypes, `new`, arrays, the usual operators,
//! `if`/`while`/`do`/`for`/`break`/`continue`, and a few built-ins (`console.log`, `Math`, `Array.prototype.push`).
//! Anything else is reported as an `unsupported` error and never silently ignored. There is no garbage collector yet.

mod builtins;
mod codecache;
mod compile;
mod host;
mod jit;
mod value;
mod vm;

/// How much of `source` the compiler understands (see [`Coverage`]).
pub fn coverage(source: &str) -> Result<Coverage, String> {
    compile::coverage(&mut Vm::new(), source)
}

pub use codecache::{CodeCacheStats, code_cache_stats, set_code_cache_dir};
pub use compile::{Coverage, FuncProto, Op, preparse};
pub use value::{ObjId, StrId, Value};
/// How many function bodies were compiled on first call so far, and the microseconds that took.
pub fn lazy_stats() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (vm::LAZY_COMPILED.load(Relaxed), vm::LAZY_US.load(Relaxed))
}

/// Functions compiled to native code so far, functions that could not be, and the microseconds compiling took (all `Vm`s).
pub fn jit_totals() -> (u64, u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (jit::JIT_COMPILED.load(Relaxed), jit::JIT_REJECTED.load(Relaxed), jit::JIT_US.load(Relaxed))
}

pub use vm::{GcStats, FxMap, FxSet, NativeFn, Res, Throw, Vm};

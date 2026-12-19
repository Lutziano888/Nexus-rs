//! A baseline JIT (Cranelift) for hot functions, behind `NEXUS_JIT=1`.
//!
//! A function is translated op by op. The operand stack lives in a stack slot of the native frame (16 bytes per
//! [`Value`], whose layout is fixed, see `value.rs`), locals are read and written in the environment's slot vector, and
//! numbers take inline fast paths for arithmetic, comparisons and jumps. Everything else (property access, calls,
//! strings, global variables, closures, ...) calls an `extern "C"` helper that runs the same code as the interpreter.
//! A function that uses an op without a translation (`try`, `throw`, `in`, `instanceof`, `delete`, regexps, ...) is not
//! compiled at all and stays in the interpreter. An exception makes a helper return 1; the native code then returns 1
//! too and the caller (the interpreter) finds the handler, so the JIT needs no handler tables. No garbage collection
//! runs while a script runs (see `Vm::collect`), so values in native frames need no registration.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};

use crate::compile::Op;
use crate::value::{StrId, Value};
use crate::vm::{Env, Vm};

/// Native code of one function: `(vm, slots of the env, env, inline caches of the function, result) -> 0 ok / 1 exception (in `vm.jit_exc`)`.
pub(crate) type JitFn = unsafe extern "C" fn(*mut Vm, *mut Value, *const Env, *const std::cell::Cell<crate::vm::Ic>, *mut Value) -> u32;

/// Where a function is on its way to native code.
#[derive(Clone, Copy, Debug)]
pub(crate) enum JitSlot {
    /// Calls so far.
    Count(u32),
    /// Native code; `true`: it needs no environment of its own (see `Compiler::compile`) and is called with the
    /// slots of a value stack and the *enclosing* environment.
    Code(JitFn, bool),
    /// Being compiled by the background thread.
    Pending,
    /// Cannot be compiled (an op without translation) or compiling failed.
    Never,
}

impl Default for JitSlot {
    fn default() -> JitSlot {
        JitSlot::Count(0)
    }
}

pub(crate) static JIT_COMPILED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) static JIT_REJECTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) static JIT_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const T_UNDEF: u8 = 0;
const T_NULL: u8 = 1;
const T_BOOL: u8 = 2;
const T_NUM: u8 = 3;

const B_ADD: u32 = 0;
const B_SUB: u32 = 1;
const B_MUL: u32 = 2;
const B_DIV: u32 = 3;
const B_MOD: u32 = 4;
const B_LT: u32 = 5;
const B_GT: u32 = 6;
const B_LE: u32 = 7;
const B_GE: u32 = 8;
const B_EQ: u32 = 9;
const B_NE: u32 = 10;
const B_SEQ: u32 = 11;
const B_SNE: u32 = 12;
const B_AND: u32 = 13;
const B_OR: u32 = 14;
const B_XOR: u32 = 15;
const B_SHL: u32 = 16;
const B_SHR: u32 = 17;
const B_USHR: u32 = 18;

const U_NEG: u32 = 0;
const U_PLUS: u32 = 1;
const U_NOT: u32 = 2;
const U_BITNOT: u32 = 3;
const U_TYPEOF: u32 = 4;
const U_INC: u32 = 5;
const U_DEC: u32 = 6;

// ---- helpers called from native code (the same semantics as the interpreter's ops) ----

unsafe extern "C" fn h_binop(vm: *mut Vm, op: u32, a: *const Value, b: *const Value, out: *mut Value) {
    let (vm, a, b) = unsafe { (&mut *vm, *a, *b) };
    let num = |vm: &Vm, f: &dyn Fn(f64, f64) -> f64| Value::Num(f(vm.to_number(a), vm.to_number(b)));
    let int = |vm: &Vm, f: &dyn Fn(i32, i32) -> f64| Value::Num(f(crate::vm::to_int32(vm.to_number(a)), crate::vm::to_int32(vm.to_number(b))));
    let r = match op {
        B_ADD => vm.add_values(a, b),
        B_SUB => num(vm, &|x, y| x - y),
        B_MUL => num(vm, &|x, y| x * y),
        B_DIV => num(vm, &|x, y| x / y),
        B_MOD => num(vm, &|x, y| x % y),
        B_LT => Value::Bool(vm.less(a, b).unwrap_or(false)),
        B_GT => Value::Bool(vm.less(b, a).unwrap_or(false)),
        B_LE => Value::Bool(vm.less(b, a).map_or(false, |x| !x)),
        B_GE => Value::Bool(vm.less(a, b).map_or(false, |x| !x)),
        B_EQ => Value::Bool(vm.loose_eq(a, b)),
        B_NE => Value::Bool(!vm.loose_eq(a, b)),
        B_SEQ => Value::Bool(vm.strict_eq(a, b)),
        B_SNE => Value::Bool(!vm.strict_eq(a, b)),
        B_AND => int(vm, &|x, y| (x & y) as f64),
        B_OR => int(vm, &|x, y| (x | y) as f64),
        B_XOR => int(vm, &|x, y| (x ^ y) as f64),
        B_SHL => int(vm, &|x, y| x.wrapping_shl(y as u32 & 31) as f64),
        B_SHR => int(vm, &|x, y| (x >> (y as u32 & 31)) as f64),
        _ => int(vm, &|x, y| ((x as u32) >> (y as u32 & 31)) as f64),
    };
    unsafe { *out = r };
}

unsafe extern "C" fn h_unop(vm: *mut Vm, op: u32, a: *const Value, out: *mut Value) {
    let (vm, a) = unsafe { (&mut *vm, *a) };
    let r = match op {
        U_NEG => Value::Num(-vm.to_number(a)),
        U_PLUS => Value::Num(vm.to_number(a)),
        U_NOT => Value::Bool(!vm.truthy(a)),
        U_BITNOT => Value::Num(!crate::vm::to_int32(vm.to_number(a)) as f64),
        U_TYPEOF => {
            let t = vm.type_of(a);
            Value::Str(vm.intern(t))
        }
        U_INC => Value::Num(vm.to_number(a) + 1.0),
        _ => Value::Num(vm.to_number(a) - 1.0),
    };
    unsafe { *out = r };
}

/// `JumpIfNotLt/Gt/Le/Ge` condition: 1 when the comparison holds.
unsafe extern "C" fn h_cmp(vm: *mut Vm, op: u32, a: *const Value, b: *const Value) -> u32 {
    let (vm, a, b) = unsafe { (&*vm, *a, *b) };
    (match op {
        B_LT => vm.less(a, b).unwrap_or(false),
        B_GT => vm.less(b, a).unwrap_or(false),
        B_LE => vm.less(b, a).map_or(false, |x| !x),
        B_GE => vm.less(a, b).map_or(false, |x| !x),
        _ => vm.strict_eq(a, b),
    }) as u32
}

unsafe extern "C" fn h_truthy(vm: *mut Vm, a: *const Value) -> u32 {
    let (vm, a) = unsafe { (&*vm, *a) };
    vm.truthy(a) as u32
}

/// Stores `r`: 0 on success; on an exception the thrown value goes to `vm.jit_exc` and 1 is returned.
fn finish(vm: &mut Vm, r: crate::vm::Res<Value>, out: *mut Value) -> u32 {
    match r {
        Ok(v) => {
            if !out.is_null() {
                unsafe { *out = v };
            }
            0
        }
        Err(crate::vm::Throw(e)) => {
            vm.jit_exc = e;
            1
        }
    }
}

unsafe extern "C" fn h_getglobal(vm: *mut Vm, k: u32, out: *mut Value) -> u32 {
    let vm = unsafe { &mut *vm };
    let r = vm.jit_get_global(StrId(k));
    finish(vm, r, out)
}

unsafe extern "C" fn h_setglobal(vm: *mut Vm, k: u32, v: *const Value) -> u32 {
    let (vm, v) = unsafe { (&mut *vm, *v) };
    let g = Value::Obj(vm.global);
    let r = vm.set_prop(g, StrId(k), v).map(|_| Value::Undefined);
    finish(vm, r, std::ptr::null_mut())
}

unsafe extern "C" fn h_getprop(vm: *mut Vm, k: u32, o: *const Value, out: *mut Value) -> u32 {
    let (vm, o) = unsafe { (&mut *vm, *o) };
    let r = vm.get_prop(o, StrId(k));
    finish(vm, r, out)
}

unsafe extern "C" fn h_setprop(vm: *mut Vm, k: u32, o: *const Value, v: *const Value) -> u32 {
    let (vm, o, v) = unsafe { (&mut *vm, *o, *v) };
    let r = vm.set_prop(o, StrId(k), v).map(|_| Value::Undefined);
    finish(vm, r, std::ptr::null_mut())
}

unsafe extern "C" fn h_getprop_ic(vm: *mut Vm, k: u32, ic: *const std::cell::Cell<crate::vm::Ic>, o: *const Value, out: *mut Value) -> u32 {
    let (vm, o, ic) = unsafe { (&mut *vm, *o, &*ic) };
    let r = vm.jit_get_prop_ic(ic, o, StrId(k));
    finish(vm, r, out)
}

unsafe extern "C" fn h_setprop_ic(vm: *mut Vm, k: u32, ic: *const std::cell::Cell<crate::vm::Ic>, o: *const Value, v: *const Value) -> u32 {
    let (vm, o, v, ic) = unsafe { (&mut *vm, *o, *v, &*ic) };
    let r = vm.jit_set_prop_ic(ic, o, StrId(k), v).map(|_| Value::Undefined);
    finish(vm, r, std::ptr::null_mut())
}

unsafe extern "C" fn h_getelem(vm: *mut Vm, o: *const Value, k: *const Value, out: *mut Value) -> u32 {
    let (vm, o, k) = unsafe { (&mut *vm, *o, *k) };
    let r = vm.get_elem(o, k);
    finish(vm, r, out)
}

unsafe extern "C" fn h_setelem(vm: *mut Vm, o: *const Value, k: *const Value, v: *const Value) -> u32 {
    let (vm, o, k, v) = unsafe { (&mut *vm, *o, *k, *v) };
    let r = vm.set_elem(o, k, v).map(|_| Value::Undefined);
    finish(vm, r, std::ptr::null_mut())
}

unsafe extern "C" fn h_initprop(vm: *mut Vm, k: u32, o: *const Value, v: *const Value) {
    let (vm, o, v) = unsafe { (&mut *vm, *o, *v) };
    if let Value::Obj(o) = o {
        vm.put(o, StrId(k), v, true);
    }
}

unsafe extern "C" fn h_newobject(vm: *mut Vm, out: *mut Value) {
    let vm = unsafe { &mut *vm };
    let id = vm.new_object();
    unsafe { *out = Value::Obj(id) };
}

unsafe extern "C" fn h_newarray(vm: *mut Vm, items: *const Value, n: u32, out: *mut Value) {
    let vm = unsafe { &mut *vm };
    let items = unsafe { std::slice::from_raw_parts(items, n as usize) }.to_vec();
    let id = vm.new_array(items);
    unsafe { *out = Value::Obj(id) };
}

unsafe extern "C" fn h_closure(vm: *mut Vm, env: *const Env, idx: u32, out: *mut Value) {
    let vm = unsafe { &mut *vm };
    // SAFETY: `env` is the environment of the running call, kept alive by its frame; one more owner is taken.
    let env = unsafe {
        std::rc::Rc::increment_strong_count(env);
        std::rc::Rc::from_raw(env)
    };
    let id = vm.jit_closure(idx as usize, env);
    unsafe { *out = Value::Obj(id) };
}

/// `[callee, this, args...]` at `base`; the result replaces the callee.
unsafe extern "C" fn h_call(vm: *mut Vm, base: *mut Value, argc: u32, construct: u32, hint: u32, out: *mut Value) -> u32 {
    let vm = unsafe { &mut *vm };
    let (callee, this) = unsafe { (*base, *base.add(1)) };
    let args = unsafe { std::slice::from_raw_parts(base.add(2), argc as usize) };
    let r = vm.jit_call(callee, this, args, construct != 0, if hint == u32::MAX { None } else { Some(StrId(hint)) });
    finish(vm, r, out)
}

const M_EXP: u32 = 0;
const M_INSTANCEOF: u32 = 1;
const M_IN: u32 = 2;
const M_DELPROP: u32 = 3;
const M_DELELEM: u32 = 4;
const M_KEYS: u32 = 5;
const M_TYPEOFGLOBAL: u32 = 6;
const M_INITELEM: u32 = 7;
const M_REGEXP: u32 = 8;
const M_THROW: u32 = 9;
const M_TAKEEXC: u32 = 10;
const M_INITGETTER: u32 = 11;
const M_INITSETTER: u32 = 12;
const M_DECLAREGLOBAL: u32 = 13;

/// The ops that are rare in hot code and need no inline path: operands at `base`, result to `out`.
unsafe extern "C" fn h_misc(vm: *mut Vm, kind: u32, aux: u32, aux2: u32, base: *mut Value, out: *mut Value) -> u32 {
    let vm = unsafe { &mut *vm };
    let a = |i: usize| unsafe { *base.add(i) };
    let r: crate::vm::Res<Value> = match kind {
        M_EXP => {
            let (x, y) = (vm.to_number(a(0)), vm.to_number(a(1)));
            Ok(Value::Num(x.powf(y)))
        }
        M_INSTANCEOF => vm.instance_of(a(0), a(1)).map(Value::Bool),
        M_IN => {
            let key = vm.to_key(a(0));
            vm.has_property(a(1), key).map(Value::Bool)
        }
        M_DELPROP => Ok(Value::Bool(vm.delete_prop(a(0), StrId(aux)))),
        M_DELELEM => {
            let key = vm.to_key(a(1));
            Ok(Value::Bool(vm.delete_prop(a(0), key)))
        }
        M_KEYS => {
            let keys = match a(0) {
                Value::Undefined | Value::Null => Vec::new(),
                other => vm.enumerable_keys(other),
            };
            Ok(Value::Obj(vm.new_array(keys)))
        }
        M_TYPEOFGLOBAL => {
            let g = vm.global;
            let v = match vm.lookup(Some(g), StrId(aux)) {
                Some(crate::vm::PropVal::Data(v)) => v,
                _ => Value::Undefined,
            };
            let t = vm.type_of(v);
            Ok(Value::Str(vm.intern(t)))
        }
        M_INITELEM => {
            if let Value::Obj(o) = a(0) {
                let key = vm.to_key(a(1));
                vm.put(o, key, a(2), true);
            }
            Ok(a(0))
        }
        M_REGEXP => {
            let (ps, fs) = (vm.str(StrId(aux)).to_string(), vm.str(StrId(aux2)).to_string());
            crate::builtins::make_regexp(vm, &ps, &fs)
        }
        M_INITGETTER | M_INITSETTER => {
            if let Value::Obj(o) = a(0) {
                vm.init_accessor(o, StrId(aux), a(1), kind == M_INITSETTER);
            }
            Ok(a(0))
        }
        M_DECLAREGLOBAL => {
            let g = vm.global;
            if vm.lookup(Some(g), StrId(aux)).is_none() {
                vm.put(g, StrId(aux), Value::Undefined, true);
            }
            Ok(Value::Undefined)
        }
        M_TAKEEXC => Ok(std::mem::replace(&mut vm.jit_exc, Value::Undefined)),
        _ => Err(crate::vm::Throw(a(0))),
    };
    finish(vm, r, out)
}

unsafe extern "C" fn h_setup(vm: *mut Vm, env: *const Env, depth: u32, slot: u32, v: *const Value) {
    let (vm, v) = unsafe { (&mut *vm, *v) };
    vm.jit_set_up(env, depth, slot, v);
}

unsafe extern "C" fn h_up(env: *const Env, depth: u32) -> *mut Value {
    unsafe { (&*env).slots_ptr_up(depth) }
}

// ---- the compiler ----

/// What every function needs of the helpers: their ids in the module.
struct Helpers {
    binop: FuncId,
    unop: FuncId,
    cmp: FuncId,
    truthy: FuncId,
    getglobal: FuncId,
    setglobal: FuncId,
    getprop: FuncId,
    setprop: FuncId,
    getelem: FuncId,
    setelem: FuncId,
    initprop: FuncId,
    newobject: FuncId,
    newarray: FuncId,
    closure: FuncId,
    call: FuncId,
    setup: FuncId,
    up: FuncId,
    misc: FuncId,
    getprop_ic: FuncId,
    setprop_ic: FuncId,
}

/// The Cranelift side: lives on one thread (the caller's, or the background worker's).
pub(crate) struct Compiler {
    module: JITModule,
    h: Helpers,
    counter: u32,
    pub compiled: u32,
    pub rejected: u32,
}

fn sig(module: &JITModule, params: &[ir::Type], ret: Option<ir::Type>) -> ir::Signature {
    let mut s = module.make_signature();
    for &p in params {
        s.params.push(AbiParam::new(p));
    }
    if let Some(r) = ret {
        s.returns.push(AbiParam::new(r));
    }
    s
}

impl Compiler {
    pub(crate) fn new() -> Option<Compiler> {
        let mut flags = settings::builder();
        flags.set("use_colocated_libcalls", "false").ok()?;
        flags.set("is_pic", "false").ok()?;
        flags.set("opt_level", if std::env::var("NEXUS_JIT_OPT").map_or(false, |v| v == "speed") { "speed" } else { "none" }).ok()?;
        let isa = cranelift_native::builder().ok()?.finish(settings::Flags::new(flags)).ok()?;
        let mut jb = JITBuilder::with_isa(isa, default_libcall_names());
        let syms: &[(&str, *const u8)] = &[
            ("h_binop", h_binop as *const u8),
            ("h_unop", h_unop as *const u8),
            ("h_cmp", h_cmp as *const u8),
            ("h_truthy", h_truthy as *const u8),
            ("h_getglobal", h_getglobal as *const u8),
            ("h_setglobal", h_setglobal as *const u8),
            ("h_getprop", h_getprop as *const u8),
            ("h_setprop", h_setprop as *const u8),
            ("h_getelem", h_getelem as *const u8),
            ("h_setelem", h_setelem as *const u8),
            ("h_initprop", h_initprop as *const u8),
            ("h_newobject", h_newobject as *const u8),
            ("h_newarray", h_newarray as *const u8),
            ("h_closure", h_closure as *const u8),
            ("h_call", h_call as *const u8),
            ("h_setup", h_setup as *const u8),
            ("h_up", h_up as *const u8),
            ("h_misc", h_misc as *const u8),
            ("h_getprop_ic", h_getprop_ic as *const u8),
            ("h_setprop_ic", h_setprop_ic as *const u8),
        ];
        for (n, p) in syms {
            jb.symbol(*n, *p);
        }
        let mut module = JITModule::new(jb);
        let h = Helpers {
            binop: decl(&mut module, "h_binop", &[types::I64, types::I32, types::I64, types::I64, types::I64], None)?,
            unop: decl(&mut module, "h_unop", &[types::I64, types::I32, types::I64, types::I64], None)?,
            cmp: decl(&mut module, "h_cmp", &[types::I64, types::I32, types::I64, types::I64], Some(types::I32))?,
            truthy: decl(&mut module, "h_truthy", &[types::I64, types::I64], Some(types::I32))?,
            getglobal: decl(&mut module, "h_getglobal", &[types::I64, types::I32, types::I64], Some(types::I32))?,
            setglobal: decl(&mut module, "h_setglobal", &[types::I64, types::I32, types::I64], Some(types::I32))?,
            getprop: decl(&mut module, "h_getprop", &[types::I64, types::I32, types::I64, types::I64], Some(types::I32))?,
            setprop: decl(&mut module, "h_setprop", &[types::I64, types::I32, types::I64, types::I64], Some(types::I32))?,
            getelem: decl(&mut module, "h_getelem", &[types::I64, types::I64, types::I64, types::I64], Some(types::I32))?,
            setelem: decl(&mut module, "h_setelem", &[types::I64, types::I64, types::I64, types::I64], Some(types::I32))?,
            initprop: decl(&mut module, "h_initprop", &[types::I64, types::I32, types::I64, types::I64], None)?,
            newobject: decl(&mut module, "h_newobject", &[types::I64, types::I64], None)?,
            newarray: decl(&mut module, "h_newarray", &[types::I64, types::I64, types::I32, types::I64], None)?,
            closure: decl(&mut module, "h_closure", &[types::I64, types::I64, types::I32, types::I64], None)?,
            call: decl(&mut module, "h_call", &[types::I64, types::I64, types::I32, types::I32, types::I32, types::I64], Some(types::I32))?,
            setup: decl(&mut module, "h_setup", &[types::I64, types::I64, types::I32, types::I32, types::I64], None)?,
            up: decl(&mut module, "h_up", &[types::I64, types::I32], Some(types::I64))?,
            getprop_ic: decl(&mut module, "h_getprop_ic", &[types::I64, types::I32, types::I64, types::I64, types::I64], Some(types::I32))?,
            setprop_ic: decl(&mut module, "h_setprop_ic", &[types::I64, types::I32, types::I64, types::I64, types::I64], Some(types::I32))?,
            misc: decl(&mut module, "h_misc", &[types::I64, types::I32, types::I32, types::I32, types::I64, types::I64], Some(types::I32))?,
        };
        Some(Compiler { module, h, counter: 0, compiled: 0, rejected: 0 })
    }
}

fn decl(module: &mut JITModule, name: &str, params: &[ir::Type], ret: Option<ir::Type>) -> Option<FuncId> {
    let s = sig(module, params, ret);
    module.declare_function(name, Linkage::Import, &s).ok()
}

/// Stack effect of an op: `(values popped, values pushed)`; `None` for an op that cannot be compiled.
fn effect(op: Op) -> Option<(usize, usize)> {
    Some(match op {
        Op::Undef | Op::Null | Op::True | Op::False | Op::Num(_) | Op::Str(_) => (0, 1),
        Op::Pop => (1, 0),
        Op::Dup => (1, 2),
        Op::GetLocal(_) | Op::GetUp(..) | Op::GetGlobal(_) | Op::Closure(_) | Op::NewObject => (0, 1),
        Op::SetLocal(_) | Op::SetUp(..) | Op::SetGlobal(_) => (1, 0),
        Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::Eq | Op::Ne | Op::StrictEq | Op::StrictNe | Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => (2, 1),
        Op::Neg | Op::Plus | Op::Not | Op::BitNot | Op::TypeOf | Op::Inc | Op::Dec | Op::ToNum => (1, 1),
        Op::Jump(_) => (0, 0),
        Op::JumpIfFalse(_) | Op::JumpIfTrue(_) => (1, 0),
        Op::JumpIfNotLt(_) | Op::JumpIfNotGt(_) | Op::JumpIfNotLe(_) | Op::JumpIfNotGe(_) | Op::JumpIfNotStrictEq(_) | Op::JumpIfNotStrictNe(_) => (2, 0),
        // The fall-through pops the value; the jump keeps it (handled in the depth analysis).
        Op::JumpIfFalseOrPop(_) | Op::JumpIfTrueOrPop(_) | Op::JumpIfNotNullishOrPop(_) => (1, 0),
        Op::Call(n) | Op::New(n) => (n as usize + 2, 1),
        Op::Return => (1, 0),
        Op::NewArray(n) => (n as usize, 1),
        Op::SetProp(_) => (2, 1),
        Op::GetProp(_) => (1, 1),
        Op::GetMethod(_) => (1, 2),
        Op::GetElem => (2, 1),
        Op::SetElem => (3, 1),
        Op::InitProp(_) => (2, 1),
        Op::Exp | Op::InstanceOf | Op::In | Op::DeleteElem => (2, 1),
        Op::DeleteProp(_) | Op::Keys => (1, 1),
        Op::TypeOfGlobal(_) | Op::RegExp(..) => (0, 1),
        Op::InitElem => (3, 1),
        Op::Throw => (1, 0),
        Op::TryStart(_) | Op::TryEnd => (0, 0),
        Op::InitAccessor(..) => (2, 1),
        Op::DeclareGlobal(_) => (0, 0),
        _ => return None,
    })
}

pub(crate) fn jump_target(op: Op) -> Option<u32> {
    match op {
        Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfTrue(t) | Op::JumpIfNotLt(t) | Op::JumpIfNotGt(t) | Op::JumpIfNotLe(t) | Op::JumpIfNotGe(t) | Op::JumpIfNotStrictEq(t) | Op::JumpIfNotStrictNe(t) | Op::JumpIfFalseOrPop(t) | Op::JumpIfTrueOrPop(t) | Op::JumpIfNotNullishOrPop(t) => Some(t),
        _ => None,
    }
}

/// The handlers that are active at an op: `(target pc, stack depth at the `TryStart`)`, innermost last.
type Handlers = Vec<(u32, usize)>;

/// Stack depth before each op (`None`: not reachable), the active handlers there, and the deepest the stack gets;
/// `None` when some op is not supported or two paths meet with different depths or handlers.
fn depths(code: &[Op]) -> Option<(Vec<Option<usize>>, Vec<Handlers>, usize)> {
    let mut depth: Vec<Option<usize>> = vec![None; code.len() + 1];
    let mut hs: Vec<Handlers> = vec![Vec::new(); code.len() + 1];
    let mut work: Vec<(usize, usize, Handlers)> = vec![(0, 0, Vec::new())];
    let mut max = 0;
    while let Some((pc, d, h)) = work.pop() {
        if pc >= code.len() {
            return None;
        }
        match depth[pc] {
            Some(x) if x == d && hs[pc] == h => continue,
            Some(_) => return None,
            None => {
                depth[pc] = Some(d);
                hs[pc] = h.clone();
            }
        }
        let op = code[pc];
        let Some((pops, pushes)) = effect(op) else {
            if std::env::var_os("NEXUS_JIT_LOG").is_some() {
                eprintln!("jit-reject-name {:?}", op);
            }
            return None;
        };
        if d < pops {
            return None;
        }
        let after = d - pops + pushes;
        max = max.max(d).max(after).max(d + 1);
        match op {
            Op::Return | Op::Throw => {}
            Op::Jump(t) => work.push((t as usize, after, h)),
            Op::JumpIfFalseOrPop(t) | Op::JumpIfTrueOrPop(t) | Op::JumpIfNotNullishOrPop(t) => {
                work.push((t as usize, d, h.clone()));
                work.push((pc + 1, after, h));
            }
            Op::TryStart(t) => {
                // The handler runs with the handlers of the `TryStart`, the exception on top of the stack.
                work.push((t as usize, d + 1, h.clone()));
                max = max.max(d + 1);
                let mut inner = h;
                inner.push((t, d));
                work.push((pc + 1, d, inner));
            }
            Op::TryEnd => {
                let mut outer = h;
                outer.pop()?;
                work.push((pc + 1, d, outer));
            }
            _ => {
                if let Some(t) = jump_target(op) {
                    work.push((t as usize, after, h.clone()));
                }
                work.push((pc + 1, after, h));
            }
        }
    }
    Some((depth, hs, max))
}

impl Compiler {
    /// Compiles a function; `None` when it uses an op without translation.
    pub(crate) fn compile(&mut self, name: &str, code: &[Op], env_optional: bool) -> Option<(JitFn, bool)> {
        use std::sync::atomic::Ordering::Relaxed;
        let t0 = std::time::Instant::now();
        let r = self.compile_inner(name, code, env_optional);
        JIT_US.fetch_add(t0.elapsed().as_micros() as u64, Relaxed);
        if r.is_some() { JIT_COMPILED.fetch_add(1, Relaxed); } else { JIT_REJECTED.fetch_add(1, Relaxed); }
        r
    }

    /// A function that makes no closure and has no `arguments` object (`env_optional`) can run without an environment
    /// object of its own: its locals are plain slots, `env` is the enclosing environment, and `GetUp(d)` means
    /// `d - 1` levels up from it. Nobody can hold on to such a frame.
    fn compile_inner(&mut self, pname: &str, code: &[Op], env_optional: bool) -> Option<(JitFn, bool)> {
        let no_env = env_optional && !code.iter().any(|o| matches!(o, Op::Closure(_)));
        let Some((depth, handlers, maxdepth)) = depths(code) else {
            self.rejected += 1;
            return None;
        };
        let t_start = std::time::Instant::now();
        let mut ctx = self.module.make_context();
        let mut fctx = FunctionBuilderContext::new();
        self.counter += 1;
        let name = format!("js{}", self.counter);
        let fsig = sig(&self.module, &[types::I64, types::I64, types::I64, types::I64, types::I64], Some(types::I32));
        let fid = self.module.declare_function(&name, Linkage::Local, &fsig).ok()?;
        ctx.func.signature = fsig;
        ctx.func.name = ir::UserFuncName::user(0, fid.as_u32());
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let mut g = Gen::new(&mut b, &mut self.module, &self.h, maxdepth, code, no_env as u32);
            g.run(code, &depth, &handlers);
            b.seal_all_blocks();
            b.finalize(self.module.target_config());
        }
        let t_def = std::time::Instant::now();
        if self.module.define_function(fid, &mut ctx).is_err() {
            self.module.clear_context(&mut ctx);
            self.rejected += 1;
            return None;
        }
        self.module.clear_context(&mut ctx);
        let d_def = t_def.elapsed();
        let t_fin = std::time::Instant::now();
        if self.module.finalize_definitions().is_err() {
            return None;
        }
        if std::env::var_os("NEXUS_JIT_LOG").is_some() {
            eprintln!("jit {} ops={} build={:?} define={:?} finalize={:?}", pname, code.len(), t_def.duration_since(t_start), d_def, t_fin.elapsed());
        }
        let p = self.module.get_finalized_function(fid);
        self.compiled += 1;
        // SAFETY: the function was generated with the signature of `JitFn`.
        Some((unsafe { std::mem::transmute::<*const u8, JitFn>(p) }, no_env))
    }
}

struct Gen<'a, 'b> {
    b: &'a mut FunctionBuilder<'b>,
    refs: Vec<ir::FuncRef>,
    vm: ir::Value,
    slots: ir::Value,
    env: ir::Value,
    /// The function's inline caches (`Vm::ic_cells`).
    ic: ir::Value,
    out: ir::Value,
    stack: ir::StackSlot,
    ups: Vec<(u32, ir::Value)>,
    /// 1 when `env` is the enclosing environment (see `Compiler::compile_inner`), else 0.
    shift: u32,
    throw_block: ir::Block,
    /// The handlers active at the op being translated.
    cur: Handlers,
    /// Per handler target: the block that moves the exception onto the stack, and the stack depth to put it at.
    catches: Vec<(u32, ir::Block, usize)>,
}

// Indexes into `Gen::refs`.
const R_BINOP: usize = 0;
const R_UNOP: usize = 1;
const R_CMP: usize = 2;
const R_TRUTHY: usize = 3;
const R_GETGLOBAL: usize = 4;
const R_SETGLOBAL: usize = 5;
const R_GETPROP: usize = 6;
const R_SETPROP: usize = 7;
const R_GETELEM: usize = 8;
const R_SETELEM: usize = 9;
const R_INITPROP: usize = 10;
const R_NEWOBJECT: usize = 11;
const R_NEWARRAY: usize = 12;
const R_CLOSURE: usize = 13;
const R_CALL: usize = 14;
const R_SETUP: usize = 15;
const R_UP: usize = 16;
const R_MISC: usize = 17;
const R_GETPROP_IC: usize = 18;
const R_SETPROP_IC: usize = 19;

impl<'a, 'b> Gen<'a, 'b> {
    fn new(b: &'a mut FunctionBuilder<'b>, module: &mut JITModule, h: &Helpers, maxdepth: usize, code: &[Op], shift: u32) -> Gen<'a, 'b> {
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let (vm, slots, env, ic, out) = {
            let p = b.block_params(entry);
            (p[0], p[1], p[2], p[3], p[4])
        };
        let ids = [h.binop, h.unop, h.cmp, h.truthy, h.getglobal, h.setglobal, h.getprop, h.setprop, h.getelem, h.setelem, h.initprop, h.newobject, h.newarray, h.closure, h.call, h.setup, h.up, h.misc, h.getprop_ic, h.setprop_ic];
        let refs = ids.iter().map(|&id| module.declare_func_in_func(id, b.func)).collect();
        let stack = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, (16 * maxdepth.max(1)) as u32, 4));
        let throw_block = b.create_block();
        let mut g = Gen { b, refs, vm, slots, env, ic, out, stack, ups: Vec::new(), throw_block, cur: Vec::new(), catches: Vec::new(), shift };
        // Environments `depth` levels up: their slot vectors are found once, here.
        let mut wanted: Vec<u32> = code.iter().filter_map(|o| match o { Op::GetUp(d, _) => Some(*d), _ => None }).collect();
        wanted.sort_unstable();
        wanted.dedup();
        for d in wanted {
            let dv = g.b.ins().iconst(types::I32, (d - shift) as i64);
            let c = g.b.ins().call(g.refs[R_UP], &[env, dv]);
            let p = g.b.inst_results(c)[0];
            g.ups.push((d, p));
        }
        g
    }

    fn slot(&mut self, i: usize) -> ir::Value {
        self.b.ins().stack_addr(types::I64, self.stack, (16 * i) as i32)
    }

    /// The cache cell of the op at `pc`.
    fn ic_at(&mut self, pc: usize) -> ir::Value {
        let off = pc * std::mem::size_of::<std::cell::Cell<crate::vm::Ic>>();
        self.b.ins().iadd_imm(self.ic, off as i64)
    }

    fn iconst32(&mut self, v: i64) -> ir::Value {
        self.b.ins().iconst(types::I32, v)
    }

    fn copy(&mut self, dst: ir::Value, src: ir::Value) {
        let f = MemFlagsData::trusted();
        let lo = self.b.ins().load(types::I64, f, src, 0);
        let hi = self.b.ins().load(types::I64, f, src, 8);
        self.b.ins().store(f, lo, dst, 0);
        self.b.ins().store(f, hi, dst, 8);
    }

    fn tag(&mut self, p: ir::Value) -> ir::Value {
        self.b.ins().load(types::I8, MemFlagsData::trusted(), p, 0)
    }

    fn set_tag(&mut self, p: ir::Value, t: u8) {
        let v = self.b.ins().iconst(types::I8, t as i64);
        self.b.ins().store(MemFlagsData::trusted(), v, p, 0);
    }

    fn set_num(&mut self, p: ir::Value, x: ir::Value) {
        self.set_tag(p, T_NUM);
        self.b.ins().store(MemFlagsData::trusted(), x, p, 8);
    }

    fn set_bool(&mut self, p: ir::Value, x: ir::Value) {
        // `x` is an i8 0/1.
        self.set_tag(p, T_BOOL);
        self.b.ins().store(MemFlagsData::trusted(), x, p, 1);
    }

    fn num(&mut self, p: ir::Value) -> ir::Value {
        self.b.ins().load(types::F64, MemFlagsData::trusted(), p, 8)
    }

    /// Continues in a new block when the helper's status (an i32) is not 0: the exception exit.
    fn check(&mut self, status: ir::Value) {
        let cont = self.b.create_block();
        let exit = self.exc_exit();
        self.b.ins().brif(status, exit, &[], cont, &[]);
        self.b.switch_to_block(cont);
    }

    /// Where an exception goes: the innermost handler of this function, or out of it.
    fn exc_exit(&mut self) -> ir::Block {
        let Some(&(t, dtry)) = self.cur.last() else { return self.throw_block };
        if let Some(&(_, blk, _)) = self.catches.iter().find(|(x, _, _)| *x == t) {
            return blk;
        }
        let blk = self.b.create_block();
        self.catches.push((t, blk, dtry));
        blk
    }

    /// Runs `h_misc`; an exception leaves through the common exit (`Throw` always does).
    fn misc(&mut self, kind: u32, aux: u32, aux2: u32, base: ir::Value, out: ir::Value) {
        let (vm, k, a1, a2) = (self.vm, self.iconst32(kind as i64), self.iconst32(aux as i64), self.iconst32(aux2 as i64));
        let st = self.call(R_MISC, &[vm, k, a1, a2, base, out]);
        self.check(st);
    }

    fn call(&mut self, r: usize, args: &[ir::Value]) -> ir::Value {
        let c = self.b.ins().call(self.refs[r], args);
        let res = self.b.inst_results(c);
        if res.is_empty() { self.vm } else { res[0] }
    }

    /// Both operands are numbers? (the tags are loaded here)
    fn both_num(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        let (ta, tb) = (self.tag(a), self.tag(b));
        let ea = self.b.ins().icmp_imm(IntCC::Equal, ta, T_NUM as i64);
        let eb = self.b.ins().icmp_imm(IntCC::Equal, tb, T_NUM as i64);
        self.b.ins().band(ea, eb)
    }

    fn binop_slow(&mut self, op: u32, a: ir::Value, b: ir::Value, out: ir::Value) {
        let o = self.iconst32(op as i64);
        let vm = self.vm;
        self.call(R_BINOP, &[vm, o, a, b, out]);
    }

    /// `a op b` into `out` with the number fast path `fast`, else the helper.
    fn arith(&mut self, op: u32, a: ir::Value, b: ir::Value, out: ir::Value) {
        let fast = self.b.create_block();
        let slow = self.b.create_block();
        let done = self.b.create_block();
        let both = self.both_num(a, b);
        self.b.ins().brif(both, fast, &[], slow, &[]);
        self.b.switch_to_block(fast);
        let (x, y) = (self.num(a), self.num(b));
        match op {
            B_ADD | B_SUB | B_MUL | B_DIV => {
                let r = match op {
                    B_ADD => self.b.ins().fadd(x, y),
                    B_SUB => self.b.ins().fsub(x, y),
                    B_MUL => self.b.ins().fmul(x, y),
                    _ => self.b.ins().fdiv(x, y),
                };
                self.set_num(out, r);
            }
            _ => {
                let cc = match op {
                    B_LT => FloatCC::LessThan,
                    B_GT => FloatCC::GreaterThan,
                    B_LE => FloatCC::LessThanOrEqual,
                    B_GE => FloatCC::GreaterThanOrEqual,
                    B_SEQ | B_EQ => FloatCC::Equal,
                    _ => FloatCC::NotEqual,
                };
                let r = self.b.ins().fcmp(cc, x, y);
                self.set_bool(out, r);
            }
        }
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(slow);
        self.binop_slow(op, a, b, out);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
    }

    /// `a op b` for the bit operators into `a`: two numbers that are whole and in the `i32` range are computed
    /// inline, everything else goes to the helper (which converts like `ToInt32`).
    fn bitop(&mut self, op: u32, a: ir::Value, b: ir::Value) {
        let fast = self.b.create_block();
        let slow = self.b.create_block();
        let done = self.b.create_block();
        let both = self.both_num(a, b);
        let check2 = self.b.create_block();
        self.b.ins().brif(both, check2, &[], slow, &[]);
        self.b.switch_to_block(check2);
        let (x, y) = (self.num(a), self.num(b));
        let (xi, yi) = (self.b.ins().fcvt_to_sint_sat(types::I32, x), self.b.ins().fcvt_to_sint_sat(types::I32, y));
        let (xr, yr) = (self.b.ins().fcvt_from_sint(types::F64, xi), self.b.ins().fcvt_from_sint(types::F64, yi));
        let (ex, ey) = (self.b.ins().fcmp(FloatCC::Equal, xr, x), self.b.ins().fcmp(FloatCC::Equal, yr, y));
        let ok = self.b.ins().band(ex, ey);
        self.b.ins().brif(ok, fast, &[], slow, &[]);
        self.b.switch_to_block(fast);
        let r = match op {
            B_AND => {
                let r = self.b.ins().band(xi, yi);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
            B_OR => {
                let r = self.b.ins().bor(xi, yi);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
            B_XOR => {
                let r = self.b.ins().bxor(xi, yi);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
            B_SHL => {
                // Cranelift masks the shift count to the type's width, as JavaScript does.
                let r = self.b.ins().ishl(xi, yi);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
            B_SHR => {
                let r = self.b.ins().sshr(xi, yi);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
            _ => {
                let r = self.b.ins().ushr(xi, yi);
                let r = self.b.ins().uextend(types::I64, r);
                self.b.ins().fcvt_from_sint(types::F64, r)
            }
        };
        self.set_num(a, r);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(slow);
        self.binop_slow(op, a, b, a);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
    }

    /// The truth of the value at `p` as an i8 (non-zero: true).
    fn truthy(&mut self, p: ir::Value) -> ir::Value {
        let isbool = self.b.create_block();
        let other = self.b.create_block();
        let done = self.b.create_block();
        self.b.append_block_param(done, types::I32);
        let t = self.tag(p);
        let c = self.b.ins().icmp_imm(IntCC::Equal, t, T_BOOL as i64);
        self.b.ins().brif(c, isbool, &[], other, &[]);
        self.b.switch_to_block(isbool);
        let v = self.b.ins().load(types::I8, MemFlagsData::trusted(), p, 1);
        let v = self.b.ins().uextend(types::I32, v);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(other);
        let vm = self.vm;
        let r = self.call(R_TRUTHY, &[vm, p]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(done);
        self.b.block_params(done)[0]
    }

    /// Condition of a fused compare-and-jump: i8-like, non-zero when the comparison holds.
    fn cond(&mut self, op: u32, a: ir::Value, b: ir::Value) -> ir::Value {
        let fast = self.b.create_block();
        let slow = self.b.create_block();
        let done = self.b.create_block();
        self.b.append_block_param(done, types::I32);
        let both = self.both_num(a, b);
        self.b.ins().brif(both, fast, &[], slow, &[]);
        self.b.switch_to_block(fast);
        let (x, y) = (self.num(a), self.num(b));
        let cc = match op {
            B_LT => FloatCC::LessThan,
            B_GT => FloatCC::GreaterThan,
            B_LE => FloatCC::LessThanOrEqual,
            B_GE => FloatCC::GreaterThanOrEqual,
            B_SEQ => FloatCC::Equal,
            _ => FloatCC::NotEqual,
        };
        let r = self.b.ins().fcmp(cc, x, y);
        let r = self.b.ins().uextend(types::I32, r);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(slow);
        let (vm, o) = (self.vm, self.iconst32(if op == B_SNE { B_SEQ } else { op } as i64));
        let r = self.call(R_CMP, &[vm, o, a, b]);
        let r = if op == B_SNE {
            let z = self.b.ins().icmp_imm(IntCC::Equal, r, 0);
            self.b.ins().uextend(types::I32, z)
        } else {
            r
        };
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(done);
        self.b.block_params(done)[0]
    }

    fn run(&mut self, code: &[Op], depth: &[Option<usize>], handlers: &[Handlers]) {
        // A block per jump target.
        let mut blocks: Vec<Option<ir::Block>> = vec![None; code.len() + 1];
        for (pc, op) in code.iter().enumerate() {
            if depth[pc].is_none() {
                continue;
            }
            if let Some(t) = jump_target(*op).or(if let Op::TryStart(t) = op { Some(*t) } else { None }) {
                if blocks[t as usize].is_none() {
                    blocks[t as usize] = Some(self.b.create_block());
                }
            }
        }
        let mut live = true;
        for pc in 0..code.len() {
            let Some(d) = depth[pc] else {
                continue;
            };
            if let Some(blk) = blocks[pc] {
                if live {
                    self.b.ins().jump(blk, &[]);
                }
                self.b.switch_to_block(blk);
                live = true;
            } else if !live {
                // Reachable only through a block that does not exist: cannot happen (every target has one).
                continue;
            }
            let op = code[pc];
            self.cur = handlers[pc].clone();
            self.op(pc, op, d, &blocks, code);
            live = !matches!(op, Op::Return | Op::Throw | Op::Jump(_));
        }
        // Handlers: the exception goes on the stack where the `TryStart` was, then the handler's code continues.
        let mut i = 0;
        while i < self.catches.len() {
            let (t, blk, dtry) = self.catches[i];
            i += 1;
            self.b.switch_to_block(blk);
            let o = self.slot(dtry);
            let (vm, k, z) = (self.vm, self.iconst32(M_TAKEEXC as i64), self.iconst32(0));
            self.call(R_MISC, &[vm, k, z, z, o, o]);
            self.b.ins().jump(blocks[t as usize].expect("handler block"), &[]);
        }
        // The exit for exceptions.
        self.b.switch_to_block(self.throw_block);
        let one = self.iconst32(1);
        self.b.ins().return_(&[one]);
    }

    fn op(&mut self, pc: usize, op: Op, d: usize, blocks: &[Option<ir::Block>], code: &[Op]) {
        match op {
            Op::Undef | Op::Null => {
                let p = self.slot(d);
                self.set_tag(p, if matches!(op, Op::Undef) { T_UNDEF } else { T_NULL });
            }
            Op::True | Op::False => {
                let p = self.slot(d);
                let v = self.b.ins().iconst(types::I8, matches!(op, Op::True) as i64);
                self.set_bool(p, v);
            }
            Op::Num(x) => {
                let p = self.slot(d);
                let v = self.b.ins().f64const(x);
                self.set_num(p, v);
            }
            Op::Str(s) => {
                let p = self.slot(d);
                self.set_tag(p, 4);
                let v = self.b.ins().iconst(types::I32, s.0 as i64);
                self.b.ins().store(MemFlagsData::trusted(), v, p, 4);
            }
            Op::Pop | Op::TryStart(_) | Op::TryEnd => {}
            Op::Dup => {
                let (dst, src) = (self.slot(d), self.slot(d - 1));
                self.copy(dst, src);
            }
            Op::GetLocal(s) => {
                let (dst, src) = (self.slot(d), self.b.ins().iadd_imm(self.slots, 16 * s as i64));
                self.copy(dst, src);
            }
            Op::SetLocal(s) => {
                let (src, dst) = (self.slot(d - 1), self.b.ins().iadd_imm(self.slots, 16 * s as i64));
                self.copy(dst, src);
            }
            Op::GetUp(depth_up, s) => {
                let base = self.ups.iter().find(|(x, _)| *x == depth_up).map(|(_, v)| *v).expect("environment pointer");
                let (dst, src) = (self.slot(d), self.b.ins().iadd_imm(base, 16 * s as i64));
                self.copy(dst, src);
            }
            Op::SetUp(depth_up, s) => {
                let src = self.slot(d - 1);
                let (vm, env) = (self.vm, self.env);
                let (dv, sv) = (self.iconst32((depth_up - self.shift) as i64), self.iconst32(s as i64));
                self.call(R_SETUP, &[vm, env, dv, sv, src]);
            }
            Op::GetGlobal(k) => {
                let out = self.slot(d);
                let (vm, kv) = (self.vm, self.iconst32(k.0 as i64));
                let st = self.call(R_GETGLOBAL, &[vm, kv, out]);
                self.check(st);
            }
            Op::SetGlobal(k) => {
                let src = self.slot(d - 1);
                let (vm, kv) = (self.vm, self.iconst32(k.0 as i64));
                let st = self.call(R_SETGLOBAL, &[vm, kv, src]);
                self.check(st);
            }
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::Eq | Op::Ne | Op::StrictEq | Op::StrictNe | Op::Mod | Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => {
                let (a, b2) = (self.slot(d - 2), self.slot(d - 1));
                let id = match op {
                    Op::Add => B_ADD,
                    Op::Sub => B_SUB,
                    Op::Mul => B_MUL,
                    Op::Div => B_DIV,
                    Op::Mod => B_MOD,
                    Op::Lt => B_LT,
                    Op::Gt => B_GT,
                    Op::Le => B_LE,
                    Op::Ge => B_GE,
                    Op::Eq => B_EQ,
                    Op::Ne => B_NE,
                    Op::StrictEq => B_SEQ,
                    Op::StrictNe => B_SNE,
                    Op::BitAnd => B_AND,
                    Op::BitOr => B_OR,
                    Op::BitXor => B_XOR,
                    Op::Shl => B_SHL,
                    Op::Shr => B_SHR,
                    _ => B_USHR,
                };
                // `==` / `!=` on two numbers is the same as `===` / `!==`.
                if matches!(id, B_ADD | B_SUB | B_MUL | B_DIV | B_LT | B_GT | B_LE | B_GE | B_SEQ | B_SNE | B_EQ | B_NE) {
                    self.arith(id, a, b2, a);
                } else if matches!(id, B_AND | B_OR | B_XOR | B_SHL | B_SHR | B_USHR) {
                    self.bitop(id, a, b2);
                } else {
                    self.binop_slow(id, a, b2, a);
                }
            }
            Op::Neg | Op::Plus | Op::ToNum | Op::Not | Op::BitNot | Op::TypeOf | Op::Inc | Op::Dec => {
                let a = self.slot(d - 1);
                let id = match op {
                    Op::Neg => U_NEG,
                    Op::Plus | Op::ToNum => U_PLUS,
                    Op::Not => U_NOT,
                    Op::BitNot => U_BITNOT,
                    Op::TypeOf => U_TYPEOF,
                    Op::Inc => U_INC,
                    _ => U_DEC,
                };
                let numeric = matches!(op, Op::Neg | Op::Plus | Op::ToNum | Op::Inc | Op::Dec);
                if numeric {
                    let fast = self.b.create_block();
                    let slow = self.b.create_block();
                    let done = self.b.create_block();
                    let t = self.tag(a);
                    let c = self.b.ins().icmp_imm(IntCC::Equal, t, T_NUM as i64);
                    self.b.ins().brif(c, fast, &[], slow, &[]);
                    self.b.switch_to_block(fast);
                    let x = self.num(a);
                    let r = match op {
                        Op::Neg => self.b.ins().fneg(x),
                        Op::Inc => {
                            let one = self.b.ins().f64const(1.0);
                            self.b.ins().fadd(x, one)
                        }
                        Op::Dec => {
                            let one = self.b.ins().f64const(1.0);
                            self.b.ins().fsub(x, one)
                        }
                        _ => x,
                    };
                    self.set_num(a, r);
                    self.b.ins().jump(done, &[]);
                    self.b.switch_to_block(slow);
                    let (vm, idv) = (self.vm, self.iconst32(id as i64));
                    self.call(R_UNOP, &[vm, idv, a, a]);
                    self.b.ins().jump(done, &[]);
                    self.b.switch_to_block(done);
                } else {
                    let (vm, idv) = (self.vm, self.iconst32(id as i64));
                    self.call(R_UNOP, &[vm, idv, a, a]);
                }
            }
            Op::Jump(t) => {
                let blk = blocks[t as usize].expect("jump target block");
                self.b.ins().jump(blk, &[]);
            }
            Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
                let p = self.slot(d - 1);
                let truth = self.truthy(p);
                let (target, next) = (blocks[t as usize].expect("block"), self.b.create_block());
                if matches!(op, Op::JumpIfFalse(_)) {
                    self.b.ins().brif(truth, next, &[], target, &[]);
                } else {
                    self.b.ins().brif(truth, target, &[], next, &[]);
                }
                self.b.switch_to_block(next);
            }
            Op::JumpIfNotLt(t) | Op::JumpIfNotGt(t) | Op::JumpIfNotLe(t) | Op::JumpIfNotGe(t) | Op::JumpIfNotStrictEq(t) | Op::JumpIfNotStrictNe(t) => {
                let (a, b2) = (self.slot(d - 2), self.slot(d - 1));
                let id = match op {
                    Op::JumpIfNotLt(_) => B_LT,
                    Op::JumpIfNotGt(_) => B_GT,
                    Op::JumpIfNotLe(_) => B_LE,
                    Op::JumpIfNotGe(_) => B_GE,
                    Op::JumpIfNotStrictEq(_) => B_SEQ,
                    _ => B_SNE,
                };
                let c = self.cond(id, a, b2);
                let (target, next) = (blocks[t as usize].expect("block"), self.b.create_block());
                self.b.ins().brif(c, next, &[], target, &[]);
                self.b.switch_to_block(next);
            }
            Op::JumpIfFalseOrPop(t) | Op::JumpIfTrueOrPop(t) => {
                let p = self.slot(d - 1);
                let truth = self.truthy(p);
                let (target, next) = (blocks[t as usize].expect("block"), self.b.create_block());
                if matches!(op, Op::JumpIfFalseOrPop(_)) {
                    self.b.ins().brif(truth, next, &[], target, &[]);
                } else {
                    self.b.ins().brif(truth, target, &[], next, &[]);
                }
                self.b.switch_to_block(next);
            }
            Op::JumpIfNotNullishOrPop(t) => {
                let p = self.slot(d - 1);
                let tg = self.tag(p);
                let undef = self.b.ins().icmp_imm(IntCC::Equal, tg, T_UNDEF as i64);
                let null = self.b.ins().icmp_imm(IntCC::Equal, tg, T_NULL as i64);
                let nullish = self.b.ins().bor(undef, null);
                let (target, next) = (blocks[t as usize].expect("block"), self.b.create_block());
                self.b.ins().brif(nullish, next, &[], target, &[]);
                self.b.switch_to_block(next);
            }
            Op::Call(n) | Op::New(n) => {
                let n = n as usize;
                let base = self.slot(d - n - 2);
                let hint = code[..pc].iter().rev().find_map(|o| match o {
                    Op::GetMethod(k) | Op::GetProp(k) | Op::GetGlobal(k) => Some(k.0),
                    _ => None,
                });
                let (vm, argc, cons, hv) = (self.vm, self.iconst32(n as i64), self.iconst32(matches!(op, Op::New(_)) as i64), self.iconst32(hint.map_or(u32::MAX as i64, |k| k as i64)));
                let st = self.call(R_CALL, &[vm, base, argc, cons, hv, base]);
                self.check(st);
            }
            Op::Return => {
                let src = self.slot(d - 1);
                let out = self.out;
                self.copy(out, src);
                let zero = self.iconst32(0);
                self.b.ins().return_(&[zero]);
            }
            Op::Closure(idx) => {
                let out = self.slot(d);
                let (vm, env, iv) = (self.vm, self.env, self.iconst32(idx as i64));
                self.call(R_CLOSURE, &[vm, env, iv, out]);
            }
            Op::NewObject => {
                let out = self.slot(d);
                let vm = self.vm;
                self.call(R_NEWOBJECT, &[vm, out]);
            }
            Op::NewArray(n) => {
                let items = self.slot(d - n as usize);
                let (vm, nv) = (self.vm, self.iconst32(n as i64));
                self.call(R_NEWARRAY, &[vm, items, nv, items]);
            }
            Op::GetProp(k) => {
                let p = self.slot(d - 1);
                let (vm, kv, icp) = (self.vm, self.iconst32(k.0 as i64), self.ic_at(pc));
                let st = self.call(R_GETPROP_IC, &[vm, kv, icp, p, p]);
                self.check(st);
            }
            Op::GetMethod(k) => {
                let (f, o) = (self.slot(d - 1), self.slot(d));
                self.copy(o, f);
                let (vm, kv, icp) = (self.vm, self.iconst32(k.0 as i64), self.ic_at(pc));
                let st = self.call(R_GETPROP_IC, &[vm, kv, icp, o, f]);
                self.check(st);
            }
            Op::SetProp(k) => {
                let (o, v) = (self.slot(d - 2), self.slot(d - 1));
                let (vm, kv, icp) = (self.vm, self.iconst32(k.0 as i64), self.ic_at(pc));
                let st = self.call(R_SETPROP_IC, &[vm, kv, icp, o, v]);
                self.check(st);
                self.copy(o, v);
            }
            Op::GetElem => {
                let (o, k) = (self.slot(d - 2), self.slot(d - 1));
                let vm = self.vm;
                let st = self.call(R_GETELEM, &[vm, o, k, o]);
                self.check(st);
            }
            Op::SetElem => {
                let (o, k, v) = (self.slot(d - 3), self.slot(d - 2), self.slot(d - 1));
                let vm = self.vm;
                let st = self.call(R_SETELEM, &[vm, o, k, v]);
                self.check(st);
                self.copy(o, v);
            }
            Op::InitProp(k) => {
                let (o, v) = (self.slot(d - 2), self.slot(d - 1));
                let (vm, kv) = (self.vm, self.iconst32(k.0 as i64));
                self.call(R_INITPROP, &[vm, kv, o, v]);
            }
            Op::Exp | Op::InstanceOf | Op::In | Op::DeleteElem => {
                let kind = match op { Op::Exp => M_EXP, Op::InstanceOf => M_INSTANCEOF, Op::In => M_IN, _ => M_DELELEM };
                let o = self.slot(d - 2);
                self.misc(kind, 0, 0, o, o);
            }
            Op::DeleteProp(k) => {
                let o = self.slot(d - 1);
                self.misc(M_DELPROP, k.0, 0, o, o);
            }
            Op::Keys => {
                let o = self.slot(d - 1);
                self.misc(M_KEYS, 0, 0, o, o);
            }
            Op::TypeOfGlobal(k) => {
                let o = self.slot(d);
                self.misc(M_TYPEOFGLOBAL, k.0, 0, o, o);
            }
            Op::RegExp(p, f) => {
                let o = self.slot(d);
                self.misc(M_REGEXP, p.0, f.0, o, o);
            }
            Op::InitElem => {
                let o = self.slot(d - 3);
                self.misc(M_INITELEM, 0, 0, o, o);
            }
            Op::InitAccessor(k, is_setter) => {
                let o = self.slot(d - 2);
                self.misc(if is_setter { M_INITSETTER } else { M_INITGETTER }, k.0, 0, o, o);
            }
            Op::DeclareGlobal(k) => {
                let o = self.slot(d);
                self.misc(M_DECLAREGLOBAL, k.0, 0, o, o);
            }
            Op::Throw => {
                let o = self.slot(d - 1);
                let (vm, k, a1) = (self.vm, self.iconst32(M_THROW as i64), self.iconst32(0));
                self.call(R_MISC, &[vm, k, a1, a1, o, o]);
                let exit = self.exc_exit();
                self.b.ins().jump(exit, &[]);
            }
            _ => unreachable!("effect() rejects other ops"),
        }
    }
}

/// What the interpreter talks to: compiles on the spot (tests, `NEXUS_JIT_BG=0`) or hands the work to a thread, so
/// that the interpreter keeps running while Cranelift works on another core.
pub(crate) struct Engine {
    mode: Mode,
    pub compiled: u32,
    pub rejected: u32,
}

enum Mode {
    Sync(Compiler),
    Background {
        tx: std::sync::mpsc::Sender<(u64, String, Vec<Op>, bool)>,
        rx: std::sync::mpsc::Receiver<(u64, Option<(usize, bool)>)>,
        pending: std::collections::HashMap<u64, std::rc::Rc<crate::compile::FuncProto>>,
        next: u64,
    },
}

/// The outcome of asking for native code.
pub(crate) enum Compiled {
    Ready(Option<(JitFn, bool)>),
    Queued,
}

impl Engine {
    pub(crate) fn new(background: bool) -> Option<Engine> {
        let mode = if background {
            let (tx, jobs) = std::sync::mpsc::channel::<(u64, String, Vec<Op>, bool)>();
            let (done, rx) = std::sync::mpsc::channel::<(u64, Option<(usize, bool)>)>();
            std::thread::Builder::new()
                .name("nexus-jit".into())
                .spawn(move || {
                    let mut c = Compiler::new();
                    while let Ok((id, name, code, opt)) = jobs.recv() {
                        let r = c.as_mut().and_then(|c| c.compile(&name, &code, opt)).map(|(f, e)| (f as usize, e));
                        if done.send((id, r)).is_err() {
                            break;
                        }
                    }
                    // The code may still be called (the interpreter may outlive this loop by a moment): never free it.
                    std::mem::forget(c);
                })
                .ok()?;
            Mode::Background { tx, rx, pending: std::collections::HashMap::new(), next: 0 }
        } else {
            Mode::Sync(Compiler::new()?)
        };
        Some(Engine { mode, compiled: 0, rejected: 0 })
    }

    /// Asks for native code of `proto`. In the background mode the answer comes later through [`Engine::poll`].
    pub(crate) fn compile(&mut self, proto: &std::rc::Rc<crate::compile::FuncProto>) -> Compiled {
        match &mut self.mode {
            Mode::Sync(c) => {
                let r = c.compile(&proto.name, &proto.code, proto.arguments_slot.is_none());
                if r.is_some() { self.compiled += 1 } else { self.rejected += 1 }
                Compiled::Ready(r)
            }
            Mode::Background { tx, pending, next, .. } => {
                *next += 1;
                if tx.send((*next, proto.name.clone(), proto.code.clone(), proto.arguments_slot.is_none())).is_err() {
                    self.rejected += 1;
                    return Compiled::Ready(None);
                }
                pending.insert(*next, proto.clone());
                Compiled::Queued
            }
        }
    }

    /// Takes the finished work of the background thread and gives the functions their native code.
    pub(crate) fn poll(&mut self) {
        let Mode::Background { rx, pending, .. } = &mut self.mode else { return };
        while let Ok((id, r)) = rx.try_recv() {
            let Some(proto) = pending.remove(&id) else { continue };
            match r {
                Some((p, no_env)) => {
                    // SAFETY: the worker produced it with the signature of `JitFn`.
                    proto.jit.set(JitSlot::Code(unsafe { std::mem::transmute::<usize, JitFn>(p) }, no_env));
                    self.compiled += 1;
                }
                None => {
                    proto.jit.set(JitSlot::Never);
                    self.rejected += 1;
                }
            }
        }
    }
}

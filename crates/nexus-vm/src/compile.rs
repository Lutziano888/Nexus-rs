//! Syntax tree to bytecode.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator};

use crate::value::StrId;
use crate::vm::Vm;

/// One instruction. The machine is a stack machine; `Call(n)` expects `[callee, this, arg1..argn]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Undef,
    Null,
    True,
    False,
    Num(f64),
    Str(StrId),
    Pop,
    Dup,
    /// Local of the running function's environment.
    GetLocal(u32),
    SetLocal(u32),
    /// Variable `depth` functions up, `slot` in its environment.
    GetUp(u32, u32),
    SetUp(u32, u32),
    GetGlobal(StrId),
    SetGlobal(StrId),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Exp,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    UShr,
    Neg,
    Plus,
    Not,
    BitNot,
    TypeOf,
    /// Number conversion, then +1 / -1.
    Inc,
    Dec,
    ToNum,
    Jump(u32),
    JumpIfFalse(u32),
    /// Fused compare + `JumpIfFalse`: `[a, b]` -> jump unless the comparison holds.
    JumpIfNotLt(u32),
    JumpIfNotGt(u32),
    JumpIfNotLe(u32),
    JumpIfNotGe(u32),
    JumpIfNotStrictEq(u32),
    JumpIfNotStrictNe(u32),
    /// If the top is falsy: jump and keep it; otherwise pop it.
    JumpIfFalseOrPop(u32),
    JumpIfTrueOrPop(u32),
    JumpIfNotNullishOrPop(u32),
    Call(u32),
    New(u32),
    Return,
    Closure(u32),
    NewObject,
    NewArray(u32),
    /// `[obj, value]` -> `[value]`.
    SetProp(StrId),
    /// `[obj]` -> `[value]`.
    GetProp(StrId),
    /// `[obj]` -> `[function, obj]` (for a method call).
    GetMethod(StrId),
    /// `[obj, key]` -> `[value]`.
    GetElem,
    /// `[obj, key, value]` -> `[value]`.
    SetElem,
    /// `[obj, value]` -> `[obj]` (object literal).
    InitProp(StrId),
    /// `[obj, key, value]` -> `[obj]` (object literal with a computed key).
    InitElem,
    /// Pops the test; jumps when it is truthy.
    JumpIfTrue(u32),
    InstanceOf,
    /// `[key, obj]` -> `[bool]`.
    In,
    DeleteProp(StrId),
    /// `[obj, key]` -> `[bool]`.
    DeleteElem,
    /// `[obj]` -> `[array of the names for-in visits]`.
    Keys,
    /// Installs an exception handler that continues at the target with the exception on the stack.
    TryStart(u32),
    TryEnd,
    Throw,
    /// `typeof name` for a name that may not exist.
    TypeOfGlobal(StrId),
    /// Creates the global `name` (as undefined) unless it exists.
    DeclareGlobal(StrId),
    /// `[obj, function]` -> `[obj]`: defines a getter (false) or setter (true) in an object literal.
    InitAccessor(StrId, bool),
    /// A regular expression literal: pattern and flags.
    RegExp(StrId, StrId),
}

/// A compiled function.
#[derive(Debug)]
pub struct FuncProto {
    pub name: String,
    pub code: Vec<Op>,
    pub nslots: usize,
    pub nparams: usize,
    pub is_arrow: bool,
    /// Slot that receives the `arguments` object, when the body uses it.
    pub arguments_slot: Option<u32>,
    /// Slot names, only recorded when `NEXUS_VM_TRACE` is set (for diagnostics).
    pub slot_names: Vec<(u32, String)>,
    /// Set while the body is not compiled yet (`code`, `nslots` are empty): where its text is and what encloses it.
    pub(crate) lazy: Option<Box<Lazy>>,
    /// Inline cache hints of the property ops, one per op; made when the function first runs one (see `Vm::ic_get`).
    pub(crate) ic: std::cell::OnceCell<Box<[std::cell::Cell<crate::vm::Ic>]>>,
    /// Native code of the function (see `jit.rs`) or how close it is to getting some.
    pub(crate) jit: std::cell::Cell<crate::jit::JitSlot>,
}

/// The name table of one scope. Shared (`Rc`) with the stubs of lazily compiled functions, copied when changed.
type Scope = Rc<HashMap<String, u32>>;

/// What a function that is compiled later needs of an enclosing function: its scopes at the point of definition.
#[derive(Debug)]
pub(crate) struct Frozen {
    scopes: Vec<Scope>,
    is_arrow: bool,
}

/// A function whose body is compiled when it is first called (see [`Compiler::lazy_span`]).
pub(crate) struct Lazy {
    src: Rc<str>,
    /// Sorted offsets of `arguments` in `src`: a function that mentions it is compiled at once (it may need a slot of its parent).
    args: Rc<Vec<u32>>,
    start: u32,
    end: u32,
    /// The enclosing functions, outermost first, as they were when this function was defined.
    chain: Rc<Vec<Rc<Frozen>>>,
}

impl std::fmt::Debug for Lazy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lazy({}..{})", self.start, self.end)
    }
}

/// Functions shorter than this are compiled at once: a stub costs about as much.
const LAZY_MIN_BYTES: usize = 160;

/// Scripts shorter than this are always compiled eagerly. `NEXUS_LAZY=0` / `=1` forces off / on.
const LAZY_MIN_SOURCE: usize = 48 * 1024;

/// `NEXUS_VM_DISASM` set? Read once: the compiler asks for every function.
fn disasm_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NEXUS_VM_DISASM").is_some())
}

fn trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NEXUS_VM_TRACE").is_some())
}

pub(crate) fn lazy_wanted(source_len: usize) -> bool {
    use std::sync::OnceLock;
    static MODE: OnceLock<Option<String>> = OnceLock::new();
    let mode = MODE.get_or_init(|| std::env::var("NEXUS_LAZY").ok());
    if disasm_on() || trace_on() {
        return false;
    }
    match mode.as_deref() {
        Some("0") => false,
        // For tests: every script, every function that has parameters we can handle.
        Some("2") => true,
        Some(_) => source_len >= 4096,
        None => LAZY_DEFAULT && source_len >= LAZY_MIN_SOURCE,
    }
}

/// Functions shorter than this (bytes of text) are compiled at once; `NEXUS_LAZY_MIN` changes it (tests use 0).
fn lazy_min_bytes() -> usize {
    use std::sync::OnceLock;
    static MIN: OnceLock<usize> = OnceLock::new();
    *MIN.get_or_init(|| std::env::var("NEXUS_LAZY_MIN").ok().and_then(|v| v.parse().ok()).unwrap_or(LAZY_MIN_BYTES))
}

/// Whether lazy compilation is on when `NEXUS_LAZY` is not set.
const LAZY_DEFAULT: bool = true;

#[derive(Clone, Copy, PartialEq)]
enum LoopKind {
    Loop,
    Switch,
    /// A labeled statement that is not a loop: only `break label` leaves it.
    Block,
}

struct LoopCtx {
    breaks: Vec<usize>,
    continues: Vec<usize>,
    labels: Vec<String>,
    kind: LoopKind,
    /// How many `try` regions were open when the loop began.
    tries: usize,
}

/// An open `try` region: its handler, and the `finally` block to run when control leaves it early.
#[derive(Clone, Copy)]
struct TryCtx {
    fin: Option<*const BlockStatement<'static>>,
}

struct FnCtx {
    code: Vec<Op>,
    scopes: Vec<Scope>,
    /// The last snapshot of the scopes (reused while they are unchanged).
    frozen: Option<Rc<Frozen>>,
    nslots: u32,
    nparams: usize,
    is_arrow: bool,
    name: String,
    loops: Vec<LoopCtx>,
    tries: Vec<TryCtx>,
    pending: Vec<String>,
    arguments_slot: Option<u32>,
    /// The last code position somebody took as a jump target.
    barrier: usize,
}

impl FnCtx {
    fn new(name: String, is_arrow: bool) -> FnCtx {
        let mut f = FnCtx { code: Vec::new(), scopes: vec![Scope::default()], frozen: None, nslots: 0, nparams: 0, is_arrow, name, loops: Vec::new(), tries: Vec::new(), pending: Vec::new(), arguments_slot: None, barrier: usize::MAX };
        if !is_arrow {
            f.declare("this");
        }
        f
    }

    fn declare(&mut self, name: &str) -> u32 {
        if let Some(&s) = self.scopes.last().and_then(|m| m.get(name)) {
            return s;
        }
        let s = self.nslots;
        self.nslots += 1;
        Rc::make_mut(self.scopes.last_mut().expect("a scope")).insert(name.to_string(), s);
        s
    }

    fn declare_function_level(&mut self, name: &str) -> u32 {
        if let Some(&s) = self.scopes[0].get(name) {
            return s;
        }
        let s = self.nslots;
        self.nslots += 1;
        Rc::make_mut(&mut self.scopes[0]).insert(name.to_string(), s);
        s
    }

    /// A snapshot of the scopes for a function that is compiled later (shared while nothing changed).
    fn freeze(&mut self) -> Rc<Frozen> {
        if let Some(fr) = &self.frozen {
            if fr.is_arrow == self.is_arrow && fr.scopes.len() == self.scopes.len() && fr.scopes.iter().zip(&self.scopes).all(|(a, b)| Rc::ptr_eq(a, b)) {
                return fr.clone();
            }
        }
        let fr = Rc::new(Frozen { scopes: self.scopes.clone(), is_arrow: self.is_arrow });
        self.frozen = Some(fr.clone());
        fr
    }

    /// A stand-in for an enclosing function while a stub is compiled: it only answers name lookups.
    fn thawed(fr: &Rc<Frozen>) -> FnCtx {
        FnCtx { code: Vec::new(), scopes: fr.scopes.clone(), frozen: Some(fr.clone()), nslots: 0, nparams: 0, is_arrow: fr.is_arrow, name: String::new(), loops: Vec::new(), tries: Vec::new(), pending: Vec::new(), arguments_slot: None, barrier: usize::MAX }
    }

    fn temp(&mut self) -> u32 {
        let s = self.nslots;
        self.nslots += 1;
        s
    }

    fn lookup(&self, name: &str) -> Option<u32> {
        self.scopes.iter().rev().find_map(|m| m.get(name).copied())
    }

    fn emit(&mut self, op: Op) -> usize {
        // A compare right before its `JumpIfFalse` becomes one op, unless a jump may land
        // between the two (`here()` marks every position that can be a jump target).
        if let Op::JumpIfFalse(t) = op {
            if self.barrier != self.code.len() {
                let fused = match self.code.last() {
                    Some(Op::Lt) => Some(Op::JumpIfNotLt(t)),
                    Some(Op::Gt) => Some(Op::JumpIfNotGt(t)),
                    Some(Op::Le) => Some(Op::JumpIfNotLe(t)),
                    Some(Op::Ge) => Some(Op::JumpIfNotGe(t)),
                    Some(Op::StrictEq) => Some(Op::JumpIfNotStrictEq(t)),
                    Some(Op::StrictNe) => Some(Op::JumpIfNotStrictNe(t)),
                    _ => None,
                };
                if let Some(f) = fused {
                    let last = self.code.len() - 1;
                    self.code[last] = f;
                    return last;
                }
            }
        }
        self.code.push(op);
        self.code.len() - 1
    }
}

type R<T = ()> = Result<T, String>;

/// What a coverage run found: how many functions compiled and why the others did not.
#[derive(Debug, Default)]
pub struct Coverage {
    pub functions: usize,
    pub failed: usize,
    pub reasons: HashMap<String, usize>,
}

struct Compiler<'v> {
    vm: &'v mut Vm,
    fns: Vec<FnCtx>,
    /// Coverage mode: a function that cannot be compiled is counted and replaced by `undefined`.
    cov: Option<Coverage>,
    /// Name an anonymous function expression takes from the binding it is assigned to.
    hint: Option<String>,
    /// Set when function bodies may be compiled on first call.
    lazy: Option<LazyCtx>,
    /// The last chain of enclosing functions handed to a stub (reused while unchanged).
    chain_cache: Option<Rc<Vec<Rc<Frozen>>>>,
}

struct LazyCtx {
    src: Rc<str>,
    args: Rc<Vec<u32>>,
    /// Added to a position in the parsed text to get the position in `src` (a stub is parsed as `(` + text + `)`).
    delta: i64,
}

fn unsupported<T>(what: &str) -> R<T> {
    Err(format!("unsupported: {what}"))
}

/// Compiles `source` (a classic script) and returns the index of its main function in the [`Vm`].
pub fn compile(vm: &mut Vm, source: &str) -> Result<usize, String> {
    compile_with(vm, source, false, lazy_wanted(source.len())).map(|(f, _)| f)
}

/// Like [`compile`], with lazy compilation chosen by the caller.
pub(crate) fn compile_mode(vm: &mut Vm, source: &str, lazy: bool) -> Result<usize, String> {
    compile_with(vm, source, false, lazy).map(|(f, _)| f)
}

/// Compiles `source` in coverage mode: the result says how much of it the compiler understands.
pub fn coverage(vm: &mut Vm, source: &str) -> Result<Coverage, String> {
    compile_with(vm, source, true, false).map(|(_, c)| c.unwrap_or_default())
}

/// A script parsed ahead of time on another thread (see [`preparse`]): the syntax tree with the arena and the text it
/// points into.
struct Parsed {
    key: [u8; 16],
    program: Program<'static>,
    // Dropped after `program` (field order), which borrows both.
    _alloc: Box<Allocator>,
    _text: Box<str>,
}

// SAFETY: the tree only points into the two boxes next to it and nothing else is shared; the whole value moves as one.
unsafe impl Send for Parsed {}

static PREPARSED: std::sync::Mutex<Vec<Parsed>> = std::sync::Mutex::new(Vec::new());
/// Scripts shorter than this are parsed where they are compiled (the hand-over would cost more than it saves).
const PREPARSE_MIN: usize = 100_000;

/// Parses `source` here and keeps the result for the next compile of the same text. A page's download threads call
/// this, so the 9 MB bundle is parsed while the script thread still runs earlier scripts. Parse errors are not kept:
/// the compile parses again and reports them.
pub fn preparse(source: &str) {
    if source.len() < PREPARSE_MIN || std::env::var_os("NEXUS_PREPARSE").map_or(false, |v| v == "0") {
        return;
    }
    if crate::codecache::is_stored(source) {
        return;
    }
    let text: Box<str> = source.into();
    let alloc = Box::new(Allocator::default());
    // SAFETY: both boxes live as long as the tree (they are stored with it and never moved out of their boxes).
    let (text_ref, alloc_ref): (&'static str, &'static Allocator) = unsafe { (&*(text.as_ref() as *const str), &*(alloc.as_ref() as *const Allocator)) };
    let ret = Parser::new(alloc_ref, text_ref, SourceType::cjs()).parse();
    if ret.panicked || !ret.errors.is_empty() {
        return;
    }
    let key = crate::codecache::key_of(source);
    if let Ok(mut v) = PREPARSED.lock() {
        // A few at most: a script that is never compiled must not pin its tree for ever.
        if v.len() >= 4 {
            v.remove(0);
        }
        v.push(Parsed { key, program: ret.program, _alloc: alloc, _text: text });
    }
}

fn take_preparsed(source: &str) -> Option<Parsed> {
    if source.len() < PREPARSE_MIN || PREPARSED.lock().map_or(true, |v| v.is_empty()) {
        return None;
    }
    let key = crate::codecache::key_of(source);
    let mut v = PREPARSED.lock().ok()?;
    let i = v.iter().position(|p| p.key == key)?;
    Some(v.remove(i))
}

fn compile_with(vm: &mut Vm, source: &str, cov: bool, lazy: bool) -> Result<(usize, Option<Coverage>), String> {
    let allocator = Allocator::default();
    let pre = take_preparsed(source);
    let t_parse = std::time::Instant::now();
    let ret = if pre.is_none() { Some(Parser::new(&allocator, source, SourceType::cjs()).parse()) } else { None };
    if source.len() > 100_000 && std::env::var_os("NEXUS_VM_PROF").is_some() {
        eprintln!("prof: parsed {} KB in {:.0} ms{}", source.len() / 1024, t_parse.elapsed().as_secs_f64() * 1000.0, if pre.is_some() { " (ahead of time)" } else { "" });
    }
    if let Some(ret) = &ret {
        if ret.panicked || !ret.errors.is_empty() {
            let msg = ret.errors.first().map_or("parse failure".to_string(), |e| e.to_string());
            return Err(format!("SyntaxError: {msg}"));
        }
    }
    let program: &Program = match (&pre, &ret) {
        (Some(p), _) => &p.program,
        (None, Some(r)) => &r.program,
        _ => unreachable!(),
    };
    let lazy = (lazy && !cov).then(|| LazyCtx { src: Rc::from(source), args: Rc::new(source.match_indices("arguments").map(|(i, _)| i as u32).collect()), delta: 0 });
    let mut c = Compiler { vm, fns: vec![FnCtx::new("main".into(), false)], cov: cov.then(Coverage::default), hint: None, lazy, chain_cache: None };
    let result = c.fns[0].temp();
    let mut body = || -> R {
        c.hoist_vars(&program.body)?;
        c.hoist_lexical(&program.body)?;
        c.hoist_functions(&program.body)?;
        for stmt in program.body.iter() {
            match stmt {
                // The value of the last expression statement is the value of the script.
                Statement::ExpressionStatement(e) => {
                    c.expr(&e.expression)?;
                    c.emit(Op::Dup);
                    c.emit(Op::SetLocal(result));
                    c.emit(Op::Pop);
                }
                other => c.stmt(other)?,
            }
        }
        Ok(())
    };
    if let Err(e) = body() {
        // In coverage mode a failure outside any function is counted too.
        match &mut c.cov {
            Some(cv) => {
                cv.failed += 1;
                *cv.reasons.entry(e).or_default() += 1;
                c.fns.truncate(1);
            }
            None => return Err(e),
        }
    }
    c.emit(Op::GetLocal(result));
    c.emit(Op::Return);
    let f = c.fns.pop().expect("main");
    let cov = c.cov.take();
    let idx = c.finish(f);
    Ok((idx, cov))
}

impl Compiler<'_> {
    fn finish(&mut self, f: FnCtx) -> usize {
        if disasm_on() {
            eprintln!("fn {:?}:", f.name);
            for (i, o) in f.code.iter().enumerate() {
                eprintln!("  {i:4} {o:?}");
            }
        }
        let proto = Self::proto_of(f);
        self.vm.add_func(proto)
    }

    fn proto_of(f: FnCtx) -> FuncProto {
        FuncProto { name: f.name, code: f.code, nslots: f.nslots as usize, nparams: f.nparams, is_arrow: f.is_arrow, arguments_slot: f.arguments_slot, slot_names: if std::env::var_os("NEXUS_VM_TRACE").is_some() { f.scopes.iter().flat_map(|m| m.iter().map(|(k, &v)| (v, k.clone()))).collect() } else { Vec::new() }, lazy: None, ic: Default::default(), jit: Default::default() }
    }

    fn cur(&mut self) -> &mut FnCtx {
        self.fns.last_mut().expect("a function")
    }

    fn emit(&mut self, op: Op) -> usize {
        self.cur().emit(op)
    }

    fn here(&mut self) -> u32 {
        let f = self.cur();
        f.barrier = f.code.len();
        f.code.len() as u32
    }

    fn patch(&mut self, at: usize) {
        let to = self.here();
        self.patch_to(at, to);
    }

    fn patch_to(&mut self, at: usize, to: u32) {
        match &mut self.cur().code[at] {
            Op::Jump(t)
            | Op::JumpIfFalse(t)
            | Op::JumpIfNotLt(t)
            | Op::JumpIfNotGt(t)
            | Op::JumpIfNotLe(t)
            | Op::JumpIfNotGe(t)
            | Op::JumpIfNotStrictEq(t)
            | Op::JumpIfNotStrictNe(t)
            | Op::JumpIfTrue(t)
            | Op::JumpIfFalseOrPop(t)
            | Op::JumpIfTrueOrPop(t)
            | Op::JumpIfNotNullishOrPop(t)
            | Op::TryStart(t) => *t = to,
            other => unreachable!("patching {other:?}"),
        }
    }

    fn push_loop(&mut self, kind: LoopKind) {
        let f = self.cur();
        let labels = std::mem::take(&mut f.pending);
        let tries = f.tries.len();
        f.loops.push(LoopCtx { breaks: Vec::new(), continues: Vec::new(), labels, kind, tries });
    }

    /// The loop or switch a `break` / `continue` (with an optional label) leaves.
    fn find_target(&mut self, label: Option<&str>, is_continue: bool) -> R<usize> {
        let loops = &self.cur().loops;
        for (i, l) in loops.iter().enumerate().rev() {
            let hit = match label {
                Some(name) => l.labels.iter().any(|x| x == name) && (!is_continue || l.kind == LoopKind::Loop),
                None => if is_continue { l.kind == LoopKind::Loop } else { l.kind != LoopKind::Block },
            };
            if hit {
                return Ok(i);
            }
        }
        Err("SyntaxError: no loop to break out of or continue".into())
    }

    /// Leaving `try` regions early (return, break, continue): close their handlers and run their `finally` blocks.
    fn emit_exits(&mut self, down_to: usize) -> R {
        let full = self.cur().tries.clone();
        let mut i = full.len();
        while i > down_to {
            i -= 1;
            self.cur().tries.truncate(i);
            self.emit(Op::TryEnd);
            if let Some(p) = full[i].fin {
                // The AST outlives compilation.
                let b: &BlockStatement = unsafe { &*p };
                self.block(b)?;
            }
        }
        self.cur().tries = full;
        Ok(())
    }

    fn block(&mut self, b: &BlockStatement) -> R {
        self.cur().scopes.push(Scope::default());
        let r = self.hoist_lexical(&b.body).and_then(|_| self.hoist_functions(&b.body)).and_then(|_| b.body.iter().try_for_each(|s| self.stmt(s)));
        self.cur().scopes.pop();
        r
    }

    fn is_global_scope(&self) -> bool {
        self.fns.len() == 1 && self.fns[0].scopes.len() == 1
    }

    /// A `var`: a slot in a function, a property of the global object at the top of a script.
    fn declare_var(&mut self, name: &str) {
        if self.fns.len() == 1 {
            let id = self.intern(name);
            self.emit(Op::DeclareGlobal(id));
        } else {
            self.cur().declare_function_level(name);
        }
    }

    fn bind_arguments(&mut self) {
        let mut i = self.fns.len() - 1;
        while i > 0 && self.fns[i].is_arrow {
            i -= 1;
        }
        if i > 0 {
            let slot = self.fns[i].declare_function_level("arguments");
            self.fns[i].arguments_slot = Some(slot);
        }
    }

    fn intern(&mut self, s: &str) -> StrId {
        self.vm.intern(s)
    }

    /// `(depth, slot)` of `name`, searching the running function first.
    fn resolve(&self, name: &str) -> Option<(u32, u32)> {
        for (depth, f) in self.fns.iter().rev().enumerate() {
            if let Some(s) = f.lookup(name) {
                return Some((depth as u32, s));
            }
        }
        None
    }

    fn get_var(&mut self, name: &str) {
        if name == "arguments" && self.resolve(name).is_none() {
            self.bind_arguments();
        }
        match self.resolve(name) {
            Some((0, s)) => self.emit(Op::GetLocal(s)),
            Some((d, s)) => self.emit(Op::GetUp(d, s)),
            None => {
                let id = self.intern(name);
                self.emit(Op::GetGlobal(id))
            }
        };
    }

    /// Stores the top of the stack (popping it).
    fn set_var(&mut self, name: &str) {
        match self.resolve(name) {
            Some((0, s)) => self.emit(Op::SetLocal(s)),
            Some((d, s)) => self.emit(Op::SetUp(d, s)),
            None => {
                let id = self.intern(name);
                self.emit(Op::SetGlobal(id))
            }
        };
    }

    // ---- hoisting ----

    fn hoist_vars(&mut self, stmts: &[Statement]) -> R {
        for s in stmts {
            self.hoist_vars_in(s)?;
        }
        Ok(())
    }

    fn hoist_vars_in(&mut self, s: &Statement) -> R {
        match s {
            Statement::VariableDeclaration(d) if d.kind == VariableDeclarationKind::Var => {
                for decl in &d.declarations {
                    let name = binding_name(&decl.id)?;
                    self.declare_var(name);
                }
            }
            Statement::BlockStatement(b) => self.hoist_vars(&b.body)?,
            Statement::LabeledStatement(l) => self.hoist_vars_in(&l.body)?,
            Statement::TryStatement(t) => {
                self.hoist_vars(&t.block.body)?;
                if let Some(h) = &t.handler {
                    self.hoist_vars(&h.body.body)?;
                }
                if let Some(f) = &t.finalizer {
                    self.hoist_vars(&f.body)?;
                }
            }
            Statement::SwitchStatement(sw) => {
                for c in &sw.cases {
                    self.hoist_vars(&c.consequent)?;
                }
            }
            Statement::ForInStatement(f) => {
                if let ForStatementLeft::VariableDeclaration(d) = &f.left {
                    if d.kind == VariableDeclarationKind::Var {
                        let name = binding_name(&d.declarations[0].id)?;
                        self.declare_var(name);
                    }
                }
                self.hoist_vars_in(&f.body)?;
            }
            Statement::ForOfStatement(f) => {
                if let ForStatementLeft::VariableDeclaration(d) = &f.left {
                    if d.kind == VariableDeclarationKind::Var {
                        let name = binding_name(&d.declarations[0].id)?;
                        self.declare_var(name);
                    }
                }
                self.hoist_vars_in(&f.body)?;
            }
            Statement::IfStatement(i) => {
                self.hoist_vars_in(&i.consequent)?;
                if let Some(a) = &i.alternate {
                    self.hoist_vars_in(a)?;
                }
            }
            Statement::WhileStatement(w) => self.hoist_vars_in(&w.body)?,
            Statement::DoWhileStatement(w) => self.hoist_vars_in(&w.body)?,
            Statement::ForStatement(f) => {
                if let Some(ForStatementInit::VariableDeclaration(d)) = &f.init {
                    if d.kind == VariableDeclarationKind::Var {
                        for decl in &d.declarations {
                            let name = binding_name(&decl.id)?;
                            self.declare_var(name);
                        }
                    }
                }
                self.hoist_vars_in(&f.body)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// `let` / `const` names of a statement list exist from its start, so earlier closures resolve them.
    fn hoist_lexical(&mut self, stmts: &[Statement]) -> R {
        for s in stmts {
            if let Statement::VariableDeclaration(d) = s {
                if d.kind != VariableDeclarationKind::Var {
                    for decl in &d.declarations {
                        let name = binding_name(&decl.id)?;
                        if self.is_global_scope() {
                            let id = self.intern(name);
                            self.emit(Op::DeclareGlobal(id));
                        } else {
                            self.cur().declare(name);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Function declarations of a statement list exist (initialized) from its start.
    fn hoist_functions(&mut self, stmts: &[Statement]) -> R {
        if !self.is_global_scope() {
            // Every name exists before any of the functions is compiled: they may refer to each other.
            for s in stmts {
                if let Statement::FunctionDeclaration(f) = s {
                    if let Some(i) = &f.id {
                        self.cur().declare(i.name.as_str());
                    }
                }
            }
        }
        for s in stmts {
            if let Statement::FunctionDeclaration(f) = s {
                let name = f.id.as_ref().map(|i| i.name.as_str()).ok_or("unsupported: anonymous function declaration")?;
                self.function(f)?;
                self.set_var(name);
            }
        }
        Ok(())
    }

    // ---- functions ----

    /// In coverage mode a function that failed to compile is counted and stands in as `undefined`.
    fn recover(&mut self, e: String) -> R {
        match &mut self.cov {
            Some(cv) => {
                cv.failed += 1;
                *cv.reasons.entry(e).or_default() += 1;
                self.emit(Op::Undef);
                Ok(())
            }
            None => Err(e),
        }
    }

    fn function(&mut self, f: &Function) -> R {
        if let Some(cv) = &mut self.cov {
            cv.functions += 1;
        }
        if f.generator || f.r#async {
            return self.recover("unsupported: generator or async function".into());
        }
        let hinted = self.hint.take();
        let name = f.id.as_ref().map_or_else(|| hinted.unwrap_or_default(), |i| i.name.to_string());
        // A named function expression can call itself by name: the name lives in a scope of its own (on top of the
        // enclosing function's scopes) that maps to a hidden slot, which receives the closure.
        let self_slot = if f.r#type == FunctionType::FunctionExpression && f.id.is_some() {
            let slot = self.cur().temp();
            let mut overlay = HashMap::new();
            overlay.insert(name.clone(), slot);
            self.cur().scopes.push(Rc::new(overlay));
            Some(slot)
        } else {
            None
        };
        let r = match self.lazy_span(f.span, &f.params, false) {
            Some((start, end)) => Ok(self.stub(name, f.params.items.len(), false, start, end)),
            None => self.function_ctx(f, name).map(|ctx| self.finish(ctx)),
        };
        if self_slot.is_some() {
            self.cur().scopes.pop();
        }
        let idx = match r {
            Ok(i) => i,
            Err(e) => return self.recover(e),
        };
        self.emit(Op::Closure(idx as u32));
        if let Some(slot) = self_slot {
            self.emit(Op::Dup);
            self.emit(Op::SetLocal(slot));
        }
        Ok(())
    }

    /// Compiles the body of `f` in a new function context and returns it.
    fn function_ctx(&mut self, f: &Function, name: String) -> R<FnCtx> {
        self.fns.push(FnCtx::new(name, false));
        let r = self.function_body(&f.params, f.body.as_deref().map(|b| &b.statements[..]).unwrap_or(&[]), None);
        let ctx = self.fns.pop().expect("function");
        r.map(|_| ctx)
    }

    fn arrow(&mut self, a: &ArrowFunctionExpression) -> R {
        if let Some(cv) = &mut self.cov {
            cv.functions += 1;
        }
        if a.r#async {
            return self.recover("unsupported: async arrow function".into());
        }
        let name = self.hint.take().unwrap_or_default();
        let r = match self.lazy_span(a.span, &a.params, true) {
            Some((start, end)) => Ok(self.stub(name, a.params.items.len(), true, start, end)),
            None => self.arrow_ctx(a, name).map(|ctx| self.finish(ctx)),
        };
        match r {
            Ok(idx) => {
                self.emit(Op::Closure(idx as u32));
                Ok(())
            }
            Err(e) => self.recover(e),
        }
    }

    fn arrow_ctx(&mut self, a: &ArrowFunctionExpression, name: String) -> R<FnCtx> {
        self.fns.push(FnCtx::new(name, true));
        let expr = if a.expression {
            match a.body.statements.first() {
                Some(Statement::ExpressionStatement(e)) => Some(&e.expression),
                _ => None,
            }
        } else {
            None
        };
        let r = self.function_body(&a.params, &a.body.statements, expr);
        let ctx = self.fns.pop().expect("function");
        r.map(|_| ctx)
    }

    /// The text range of a function that may be compiled on first call, or `None` when it is compiled now.
    fn lazy_span(&self, span: oxc_span::Span, params: &FormalParameters, is_arrow: bool) -> Option<(usize, usize)> {
        let lz = self.lazy.as_ref()?;
        let (start, end) = ((span.start as i64 + lz.delta) as usize, (span.end as i64 + lz.delta) as usize);
        if end - start < lazy_min_bytes() || params.rest.is_some() || params.items.iter().any(|p| p.initializer.is_some() || binding_name(&p.pattern).is_err()) {
            return None;
        }
        if !is_arrow && !lz.src[start..].starts_with("function") {
            return None;
        }
        // `arguments` may add a slot to the enclosing function: such a function is compiled in place.
        let i = lz.args.partition_point(|&p| (p as usize) < start);
        if lz.args.get(i).is_some_and(|&p| (p as usize) < end) {
            return None;
        }
        Some((start, end))
    }

    /// Registers a function whose body is compiled when it is first called.
    fn stub(&mut self, name: String, nparams: usize, is_arrow: bool, start: usize, end: usize) -> usize {
        let chain = self.chain();
        let lz = self.lazy.as_ref().expect("lazy mode");
        let info = Lazy { src: lz.src.clone(), args: lz.args.clone(), start: start as u32, end: end as u32, chain };
        self.vm.add_func(FuncProto { name, code: Vec::new(), nslots: 0, nparams, is_arrow, arguments_slot: None, slot_names: Vec::new(), lazy: Some(Box::new(info)), ic: Default::default(), jit: Default::default() })
    }

    /// The enclosing functions as they are now, shared with the previous stub while nothing changed.
    fn chain(&mut self) -> Rc<Vec<Rc<Frozen>>> {
        let v: Vec<Rc<Frozen>> = self.fns.iter_mut().map(FnCtx::freeze).collect();
        if let Some(c) = &self.chain_cache {
            if c.len() == v.len() && c.iter().zip(&v).all(|(a, b)| Rc::ptr_eq(a, b)) {
                return c.clone();
            }
        }
        let rc = Rc::new(v);
        self.chain_cache = Some(rc.clone());
        rc
    }

    fn function_body(&mut self, params: &FormalParameters, body: &[Statement], arrow_expr: Option<&Expression>) -> R {
        if params.rest.is_some() {
            return unsupported("rest parameter");
        }
        for p in &params.items {
            if p.initializer.is_some() {
                return unsupported("default parameter value");
            }
            let name = binding_name(&p.pattern)?;
            self.cur().declare_function_level(name);
        }
        self.cur().nparams = params.items.len();
        self.hoist_vars(body)?;
        self.hoist_lexical(body)?;
        self.hoist_functions(body)?;
        if let Some(e) = arrow_expr {
            self.expr(e)?;
            self.emit(Op::Return);
            return Ok(());
        }
        for s in body {
            self.stmt(s)?;
        }
        self.emit(Op::Undef);
        self.emit(Op::Return);
        Ok(())
    }

    // ---- statements ----

    /// In coverage mode an unsupported statement is counted and skipped.
    fn stmt(&mut self, s: &Statement) -> R {
        let depth = self.fns.len();
        let (tl, ll, sl) = (self.cur().tries.len(), self.cur().loops.len(), self.cur().scopes.len());
        match self.stmt_inner(s) {
            Err(e) if self.cov.is_some() => {
                self.fns.truncate(depth);
                let f = self.cur();
                f.tries.truncate(tl);
                f.loops.truncate(ll);
                f.scopes.truncate(sl);
                f.pending.clear();
                self.note(e);
                Ok(())
            }
            r => r,
        }
    }

    fn note(&mut self, e: String) {
        if let Some(cv) = &mut self.cov {
            cv.failed += 1;
            *cv.reasons.entry(e).or_default() += 1;
        }
    }

    fn stmt_inner(&mut self, s: &Statement) -> R {
        match s {
            Statement::ExpressionStatement(e) => self.expr_discard(&e.expression)?,
            Statement::VariableDeclaration(d) => self.var_decl(d)?,
            // Hoisted at the start of their statement list.
            Statement::FunctionDeclaration(_) => {}
            Statement::ReturnStatement(r) => {
                match &r.argument {
                    Some(e) => self.expr(e)?,
                    None => {
                        self.emit(Op::Undef);
                    }
                }
                self.emit_exits(0)?;
                self.emit(Op::Return);
            }
            Statement::BlockStatement(b) => self.block(b)?,
            Statement::ThrowStatement(t) => {
                self.expr(&t.argument)?;
                self.emit(Op::Throw);
            }
            Statement::TryStatement(t) => self.try_stmt(t)?,
            Statement::SwitchStatement(sw) => self.switch_stmt(sw)?,
            Statement::ForInStatement(f) => {
                self.cur().scopes.push(Scope::default());
                let r = self.for_in_of(&f.left, &f.right, &f.body, false);
                self.cur().scopes.pop();
                r?;
            }
            Statement::ForOfStatement(f) => {
                if f.r#await {
                    return unsupported("for await");
                }
                self.cur().scopes.push(Scope::default());
                let r = self.for_in_of(&f.left, &f.right, &f.body, true);
                self.cur().scopes.pop();
                r?;
            }
            Statement::LabeledStatement(l) => {
                self.cur().pending.push(l.label.name.to_string());
                match &l.body {
                    Statement::ForStatement(_)
                    | Statement::WhileStatement(_)
                    | Statement::DoWhileStatement(_)
                    | Statement::ForInStatement(_)
                    | Statement::ForOfStatement(_)
                    | Statement::SwitchStatement(_)
                    | Statement::LabeledStatement(_) => self.stmt(&l.body)?,
                    body => {
                        self.push_loop(LoopKind::Block);
                        let r = self.stmt(body);
                        let ctx = self.cur().loops.pop().expect("label context");
                        r?;
                        for b in ctx.breaks {
                            self.patch(b);
                        }
                    }
                }
            }
            Statement::EmptyStatement(_) => {}
            Statement::IfStatement(i) => {
                self.expr(&i.test)?;
                let to_else = self.emit(Op::JumpIfFalse(0));
                self.stmt(&i.consequent)?;
                match &i.alternate {
                    Some(a) => {
                        let to_end = self.emit(Op::Jump(0));
                        self.patch(to_else);
                        self.stmt(a)?;
                        self.patch(to_end);
                    }
                    None => self.patch(to_else),
                }
            }
            Statement::WhileStatement(w) => {
                let top = self.here();
                self.expr(&w.test)?;
                let exit = self.emit(Op::JumpIfFalse(0));
                self.push_loop(LoopKind::Loop);
                self.stmt(&w.body)?;
                let l = self.cur().loops.pop().expect("loop");
                for c in l.continues {
                    self.patch_to(c, top);
                }
                self.emit(Op::Jump(top));
                self.patch(exit);
                for b in l.breaks {
                    self.patch(b);
                }
            }
            Statement::DoWhileStatement(w) => {
                let top = self.here();
                self.push_loop(LoopKind::Loop);
                self.stmt(&w.body)?;
                let l = self.cur().loops.pop().expect("loop");
                let test = self.here();
                for c in l.continues {
                    self.patch_to(c, test);
                }
                self.expr(&w.test)?;
                let exit = self.emit(Op::JumpIfFalse(0));
                self.emit(Op::Jump(top));
                self.patch(exit);
                for b in l.breaks {
                    self.patch(b);
                }
            }
            Statement::ForStatement(f) => {
                self.cur().scopes.push(Scope::default());
                let r = self.for_loop(f);
                self.cur().scopes.pop();
                r?;
            }
            Statement::BreakStatement(b) => {
                let idx = self.find_target(b.label.as_ref().map(|l| l.name.as_str()), false)?;
                let tries = self.cur().loops[idx].tries;
                self.emit_exits(tries)?;
                let at = self.emit(Op::Jump(0));
                self.cur().loops[idx].breaks.push(at);
            }
            Statement::ContinueStatement(b) => {
                let idx = self.find_target(b.label.as_ref().map(|l| l.name.as_str()), true)?;
                let tries = self.cur().loops[idx].tries;
                self.emit_exits(tries)?;
                let at = self.emit(Op::Jump(0));
                self.cur().loops[idx].continues.push(at);
            }
            other => {
                if self.cov.is_some() {
                    self.visit_unsupported_children(other);
                }
                return unsupported(&format!("statement {}", statement_name(other)));
            }
        }
        Ok(())
    }

    /// Coverage mode only: the bodies of a statement this compiler does not know are still looked at.
    fn visit_unsupported_children(&mut self, s: &Statement) {
        self.cur().scopes.push(Scope::default());
        match s {
            Statement::TryStatement(t) => {
                self.note("unsupported: statement try".into());
                let _ = t.block.body.iter().try_for_each(|x| self.stmt(x));
                if let Some(h) = &t.handler {
                    let _ = h.body.body.iter().try_for_each(|x| self.stmt(x));
                }
                if let Some(f) = &t.finalizer {
                    let _ = f.body.iter().try_for_each(|x| self.stmt(x));
                }
                self.cur().scopes.pop();
                // The statement itself was counted above.
                self.cov_uncount("unsupported: statement try");
                return;
            }
            Statement::ForInStatement(f) => {
                let _ = self.stmt(&f.body);
                let _ = self.expr(&f.right);
            }
            Statement::ForOfStatement(f) => {
                let _ = self.stmt(&f.body);
                let _ = self.expr(&f.right);
            }
            Statement::SwitchStatement(sw) => {
                let _ = self.expr(&sw.discriminant);
                for c in &sw.cases {
                    if let Some(t) = &c.test {
                        let _ = self.expr(t);
                    }
                    let _ = c.consequent.iter().try_for_each(|x| self.stmt(x));
                }
            }
            Statement::ThrowStatement(t) => {
                let _ = self.expr(&t.argument);
            }
            Statement::LabeledStatement(l) => {
                let _ = self.stmt(&l.body);
            }
            _ => {}
        }
        self.cur().scopes.pop();
    }

    fn cov_uncount(&mut self, key: &str) {
        if let Some(cv) = &mut self.cov {
            // `stmt` counts the returned error once more: the visit already counted this one.
            if let Some(n) = cv.reasons.get_mut(key) {
                *n = n.saturating_sub(1);
            }
            cv.failed = cv.failed.saturating_sub(1);
        }
    }

    fn try_stmt(&mut self, t: &TryStatement) -> R {
        let fin_ptr = t.finalizer.as_ref().map(|f| &**f as *const BlockStatement as *const BlockStatement<'static>);
        let fin_start = fin_ptr.map(|p| {
            let at = self.emit(Op::TryStart(0));
            self.cur().tries.push(TryCtx { fin: Some(p) });
            at
        });
        match &t.handler {
            Some(h) => {
                let catch_start = self.emit(Op::TryStart(0));
                self.cur().tries.push(TryCtx { fin: None });
                self.block(&t.block)?;
                self.cur().tries.pop();
                self.emit(Op::TryEnd);
                let skip = self.emit(Op::Jump(0));
                self.patch(catch_start);
                self.cur().scopes.push(Scope::default());
                let r = (|| -> R {
                    match &h.param {
                        Some(p) => {
                            let name = binding_name(&p.pattern)?;
                            self.cur().declare(name);
                            self.set_var(name);
                        }
                        None => {
                            self.emit(Op::Pop);
                        }
                    }
                    self.hoist_lexical(&h.body.body)?;
                    self.hoist_functions(&h.body.body)?;
                    h.body.body.iter().try_for_each(|s| self.stmt(s))
                })();
                self.cur().scopes.pop();
                r?;
                self.patch(skip);
            }
            None => self.block(&t.block)?,
        }
        if let (Some(p), Some(start)) = (fin_ptr, fin_start) {
            self.cur().tries.pop();
            self.emit(Op::TryEnd);
            let b: &BlockStatement = unsafe { &*p };
            self.block(b)?;
            let end = self.emit(Op::Jump(0));
            self.patch(start);
            let tmp = self.cur().temp();
            self.emit(Op::SetLocal(tmp));
            self.block(b)?;
            self.emit(Op::GetLocal(tmp));
            self.emit(Op::Throw);
            self.patch(end);
        }
        Ok(())
    }

    fn switch_stmt(&mut self, sw: &SwitchStatement) -> R {
        let td = self.cur().temp();
        self.expr(&sw.discriminant)?;
        self.emit(Op::SetLocal(td));
        self.cur().scopes.push(Scope::default());
        let r = (|| -> R {
            let mut tests = Vec::new();
            for c in &sw.cases {
                match &c.test {
                    Some(t) => {
                        self.emit(Op::GetLocal(td));
                        self.expr(t)?;
                        self.emit(Op::StrictEq);
                        tests.push(Some(self.emit(Op::JumpIfTrue(0))));
                    }
                    None => tests.push(None),
                }
            }
            let to_default = self.emit(Op::Jump(0));
            self.push_loop(LoopKind::Switch);
            let mut default_at = None;
            for (c, test) in sw.cases.iter().zip(tests) {
                match test {
                    Some(j) => self.patch(j),
                    None => default_at = Some(self.here()),
                }
                self.hoist_lexical(&c.consequent)?;
                self.hoist_functions(&c.consequent)?;
                for s in &c.consequent {
                    self.stmt(s)?;
                }
            }
            let ctx = self.cur().loops.pop().expect("switch context");
            match default_at {
                Some(at) => self.patch_to(to_default, at),
                None => self.patch(to_default),
            }
            for b in ctx.breaks {
                self.patch(b);
            }
            Ok(())
        })();
        self.cur().scopes.pop();
        r
    }

    /// `for (x in o)` and `for (x of a)`; the latter walks array-likes (arrays, strings, `arguments`) by index.
    fn for_in_of(&mut self, left: &ForStatementLeft, right: &Expression, body: &Statement, of: bool) -> R {
        let name: String = match left {
            ForStatementLeft::VariableDeclaration(d) => {
                let name = binding_name(&d.declarations[0].id)?.to_string();
                if d.kind != VariableDeclarationKind::Var {
                    self.cur().declare(&name);
                }
                name
            }
            ForStatementLeft::AssignmentTargetIdentifier(id) => id.name.to_string(),
            _ => return unsupported("for-in/of target"),
        };
        let (tk, ti) = (self.cur().temp(), self.cur().temp());
        self.expr(right)?;
        if !of {
            self.emit(Op::Keys);
        }
        self.emit(Op::SetLocal(tk));
        self.emit(Op::Num(0.0));
        self.emit(Op::SetLocal(ti));
        let top = self.here();
        self.emit(Op::GetLocal(ti));
        self.emit(Op::GetLocal(tk));
        let len = self.intern("length");
        self.emit(Op::GetProp(len));
        self.emit(Op::Lt);
        let exit = self.emit(Op::JumpIfFalse(0));
        self.emit(Op::GetLocal(tk));
        self.emit(Op::GetLocal(ti));
        self.emit(Op::GetElem);
        self.set_var(&name);
        self.push_loop(LoopKind::Loop);
        self.stmt(body)?;
        let l = self.cur().loops.pop().expect("loop");
        let cont = self.here();
        for c in l.continues {
            self.patch_to(c, cont);
        }
        self.emit(Op::GetLocal(ti));
        self.emit(Op::Inc);
        self.emit(Op::SetLocal(ti));
        self.emit(Op::Jump(top));
        self.patch(exit);
        for b in l.breaks {
            self.patch(b);
        }
        Ok(())
    }

    fn for_loop(&mut self, f: &ForStatement) -> R {
        match &f.init {
            Some(ForStatementInit::VariableDeclaration(d)) => self.var_decl(d)?,
            Some(init) => {
                if let Some(e) = init.as_expression() {
                    self.expr_discard(e)?;
                }
            }
            None => {}
        }
        let top = self.here();
        let exit = match &f.test {
            Some(t) => {
                self.expr(t)?;
                Some(self.emit(Op::JumpIfFalse(0)))
            }
            None => None,
        };
        self.push_loop(LoopKind::Loop);
        self.stmt(&f.body)?;
        let l = self.cur().loops.pop().expect("loop");
        let cont = self.here();
        for c in l.continues {
            self.patch_to(c, cont);
        }
        if let Some(u) = &f.update {
            self.expr_discard(u)?;
        }
        self.emit(Op::Jump(top));
        if let Some(e) = exit {
            self.patch(e);
        }
        for b in l.breaks {
            self.patch(b);
        }
        Ok(())
    }

    fn hint_for(&mut self, e: &Expression, name: &str) {
        if matches!(e, Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)) {
            self.hint = Some(name.to_string());
        }
    }

    fn var_decl(&mut self, d: &VariableDeclaration) -> R {
        for decl in &d.declarations {
            let name = binding_name(&decl.id)?;
            let is_var = d.kind == VariableDeclarationKind::Var;
            if !is_var {
                if self.is_global_scope() {
                    let id = self.intern(name);
                    self.emit(Op::DeclareGlobal(id));
                } else {
                    self.cur().declare(name);
                }
            }
            match &decl.init {
                Some(init) => {
                    self.hint_for(init, name);
                    self.expr(init)?;
                    self.set_var(name);
                }
                None if !is_var => {
                    self.emit(Op::Undef);
                    self.set_var(name);
                }
                None => {}
            }
        }
        Ok(())
    }

    // ---- expressions ----

    /// In coverage mode an unsupported expression is counted and replaced by `undefined`.
    fn expr(&mut self, e: &Expression) -> R {
        let depth = self.fns.len();
        match self.expr_inner(e) {
            Err(err) if self.cov.is_some() => {
                self.fns.truncate(depth);
                self.note(err);
                self.emit(Op::Undef);
                Ok(())
            }
            r => r,
        }
    }

    fn expr_inner(&mut self, e: &Expression) -> R {
        match e {
            Expression::NumericLiteral(n) => {
                self.emit(Op::Num(n.value));
            }
            Expression::StringLiteral(s) => {
                let id = self.intern(s.value.as_str());
                self.emit(Op::Str(id));
            }
            Expression::BooleanLiteral(b) => {
                self.emit(if b.value { Op::True } else { Op::False });
            }
            Expression::NullLiteral(_) => {
                self.emit(Op::Null);
            }
            Expression::Identifier(id) => {
                if id.name == "undefined" && self.resolve("undefined").is_none() {
                    self.emit(Op::Undef);
                } else {
                    self.get_var(id.name.as_str());
                }
            }
            Expression::ThisExpression(_) => self.get_var("this"),
            Expression::ParenthesizedExpression(p) => self.expr(&p.expression)?,
            Expression::SequenceExpression(s) => {
                for (i, x) in s.expressions.iter().enumerate() {
                    self.expr(x)?;
                    if i + 1 < s.expressions.len() {
                        self.emit(Op::Pop);
                    }
                }
            }
            Expression::BinaryExpression(b) => {
                self.expr(&b.left)?;
                self.expr(&b.right)?;
                self.emit(binary_op(b.operator)?);
            }
            Expression::LogicalExpression(l) => {
                self.expr(&l.left)?;
                let j = match l.operator {
                    LogicalOperator::And => self.emit(Op::JumpIfFalseOrPop(0)),
                    LogicalOperator::Or => self.emit(Op::JumpIfTrueOrPop(0)),
                    LogicalOperator::Coalesce => self.emit(Op::JumpIfNotNullishOrPop(0)),
                };
                self.expr(&l.right)?;
                self.patch(j);
            }
            Expression::UnaryExpression(u) => self.unary(u)?,
            Expression::ConditionalExpression(c) => {
                self.expr(&c.test)?;
                let to_else = self.emit(Op::JumpIfFalse(0));
                self.expr(&c.consequent)?;
                let to_end = self.emit(Op::Jump(0));
                self.patch(to_else);
                self.expr(&c.alternate)?;
                self.patch(to_end);
            }
            Expression::AssignmentExpression(a) => self.assignment(a)?,
            Expression::UpdateExpression(u) => self.update(u)?,
            Expression::CallExpression(c) => self.call(c)?,
            Expression::NewExpression(n) => {
                self.expr(&n.callee)?;
                self.emit(Op::Undef);
                let argc = self.args(&n.arguments)?;
                self.emit(Op::New(argc));
            }
            Expression::RegExpLiteral(r) => {
                let raw = r.raw.as_ref().map_or("", |a| a.as_str());
                let end = raw.rfind('/').filter(|&e| e > 0).ok_or("SyntaxError: bad regular expression literal")?;
                let (p, f) = (self.intern(&raw[1..end]), self.intern(&raw[end + 1..]));
                self.emit(Op::RegExp(p, f));
            }
            Expression::FunctionExpression(f) => self.function(f)?,
            Expression::ArrowFunctionExpression(a) => self.arrow(a)?,
            Expression::ObjectExpression(o) => self.object(o)?,
            Expression::ArrayExpression(a) => {
                for el in &a.elements {
                    match el.as_expression() {
                        Some(x) => self.expr(x)?,
                        None if matches!(el, ArrayExpressionElement::Elision(_)) => {
                            self.emit(Op::Undef);
                        }
                        None => return unsupported("spread in an array literal"),
                    }
                }
                self.emit(Op::NewArray(a.elements.len() as u32));
            }
            Expression::StaticMemberExpression(m) => {
                if m.optional {
                    return unsupported("optional chaining");
                }
                self.expr(&m.object)?;
                let k = self.intern(m.property.name.as_str());
                self.emit(Op::GetProp(k));
            }
            Expression::ComputedMemberExpression(m) => {
                if m.optional {
                    return unsupported("optional chaining");
                }
                self.expr(&m.object)?;
                self.expr(&m.expression)?;
                self.emit(Op::GetElem);
            }
            other => return unsupported(&format!("expression {}", expression_name(other))),
        }
        Ok(())
    }

    fn args(&mut self, args: &[Argument]) -> R<u32> {
        for a in args {
            match a.as_expression() {
                Some(x) => self.expr(x)?,
                None => return unsupported("spread argument"),
            }
        }
        Ok(args.len() as u32)
    }

    fn call(&mut self, c: &CallExpression) -> R {
        if c.optional {
            return unsupported("optional call");
        }
        match &c.callee {
            Expression::StaticMemberExpression(m) if !m.optional => {
                self.expr(&m.object)?;
                let k = self.intern(m.property.name.as_str());
                self.emit(Op::GetMethod(k));
            }
            Expression::ComputedMemberExpression(m) if !m.optional => {
                // [obj] -> [obj, obj, key] -> [obj, fn]; the receiver stays below the function, so swap via temps.
                let t = self.cur().temp();
                self.expr(&m.object)?;
                self.emit(Op::Dup);
                self.emit(Op::SetLocal(t));
                self.expr(&m.expression)?;
                self.emit(Op::GetElem);
                self.emit(Op::GetLocal(t));
            }
            callee => {
                self.expr(callee)?;
                self.emit(Op::Undef);
            }
        }
        let argc = self.args(&c.arguments)?;
        self.emit(Op::Call(argc));
        Ok(())
    }

    fn unary(&mut self, u: &UnaryExpression) -> R {
        match u.operator {
            UnaryOperator::UnaryNegation => {
                self.expr(&u.argument)?;
                self.emit(Op::Neg);
            }
            UnaryOperator::UnaryPlus => {
                self.expr(&u.argument)?;
                self.emit(Op::Plus);
            }
            UnaryOperator::LogicalNot => {
                self.expr(&u.argument)?;
                self.emit(Op::Not);
            }
            UnaryOperator::BitwiseNot => {
                self.expr(&u.argument)?;
                self.emit(Op::BitNot);
            }
            UnaryOperator::Typeof => match &u.argument {
                Expression::Identifier(id) if self.resolve(id.name.as_str()).is_none() && id.name != "arguments" => {
                    if id.name == "undefined" {
                        self.emit(Op::Undef);
                        self.emit(Op::TypeOf);
                    } else {
                        let k = self.intern(id.name.as_str());
                        self.emit(Op::TypeOfGlobal(k));
                    }
                }
                arg => {
                    self.expr(arg)?;
                    self.emit(Op::TypeOf);
                }
            },
            UnaryOperator::Void => {
                self.expr(&u.argument)?;
                self.emit(Op::Pop);
                self.emit(Op::Undef);
            }
            UnaryOperator::Delete => {
                let mut arg = &u.argument;
                while let Expression::ParenthesizedExpression(p) = arg {
                    arg = &p.expression;
                }
                match arg {
                    Expression::StaticMemberExpression(m) => {
                        self.expr(&m.object)?;
                        let k = self.intern(m.property.name.as_str());
                        self.emit(Op::DeleteProp(k));
                    }
                    Expression::ComputedMemberExpression(m) => {
                        self.expr(&m.object)?;
                        self.expr(&m.expression)?;
                        self.emit(Op::DeleteElem);
                    }
                    Expression::Identifier(_) => {
                        self.emit(Op::False);
                    }
                    other => {
                        self.expr(other)?;
                        self.emit(Op::Pop);
                        self.emit(Op::True);
                    }
                }
            }
        }
        Ok(())
    }

    fn object(&mut self, o: &ObjectExpression) -> R {
        self.emit(Op::NewObject);
        for p in &o.properties {
            let ObjectPropertyKind::ObjectProperty(p) = p else {
                return unsupported("object spread");
            };
            if p.kind != PropertyKind::Init {
                if p.computed {
                    return unsupported("computed getter or setter");
                }
                let name: String = match &p.key {
                    PropertyKey::StaticIdentifier(id) => id.name.to_string(),
                    PropertyKey::StringLiteral(s) => s.value.to_string(),
                    PropertyKey::NumericLiteral(n) => crate::vm::num_to_string(n.value),
                    _ => return unsupported("property key"),
                };
                self.expr(&p.value)?;
                let k = self.intern(&name);
                self.emit(Op::InitAccessor(k, p.kind == PropertyKind::Set));
                continue;
            }
            if p.computed {
                match p.key.as_expression() {
                    Some(k) => self.expr(k)?,
                    None => return unsupported("computed key"),
                }
                self.expr(&p.value)?;
                self.emit(Op::InitElem);
                continue;
            }
            let name: String = match &p.key {
                PropertyKey::StaticIdentifier(id) => id.name.to_string(),
                PropertyKey::StringLiteral(s) => s.value.to_string(),
                PropertyKey::NumericLiteral(n) => crate::vm::num_to_string(n.value),
                _ => return unsupported("property key"),
            };
            self.expr(&p.value)?;
            let k = self.intern(&name);
            self.emit(Op::InitProp(k));
        }
        Ok(())
    }

    /// An expression whose value nobody reads: assignments and `i++` to a plain variable skip the
    /// copy of the result (`Dup`/`Pop`), everything else is compiled as usual and popped.
    fn expr_discard(&mut self, e: &Expression) -> R {
        match e {
            Expression::AssignmentExpression(a) => {
                if let AssignmentTarget::AssignmentTargetIdentifier(id) = &a.left {
                    let compound = match a.operator {
                        AssignmentOperator::Assign => Some(None),
                        op => op.to_binary_operator().and_then(|b| binary_op(b).ok()).map(Some),
                    };
                    if let Some(compound) = compound {
                        let name = id.name.as_str();
                        if let Some(op) = compound {
                            self.get_var(name);
                            self.expr(&a.right)?;
                            self.emit(op);
                        } else {
                            self.hint_for(&a.right, name);
                            self.expr(&a.right)?;
                        }
                        self.set_var(name);
                        return Ok(());
                    }
                }
            }
            Expression::UpdateExpression(u) => {
                if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &u.argument {
                    let name = id.name.as_str();
                    self.get_var(name);
                    self.emit(if u.operator == UpdateOperator::Increment { Op::Inc } else { Op::Dec });
                    self.set_var(name);
                    return Ok(());
                }
            }
            _ => {}
        }
        self.expr(e)?;
        self.emit(Op::Pop);
        Ok(())
    }

    fn assignment(&mut self, a: &AssignmentExpression) -> R {
        let compound = match a.operator {
            AssignmentOperator::Assign => None,
            op => match op.to_binary_operator() {
                Some(b) => Some(binary_op(b)?),
                None => return unsupported("logical assignment"),
            },
        };
        match &a.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let name = id.name.as_str();
                if let Some(op) = compound {
                    self.get_var(name);
                    self.expr(&a.right)?;
                    self.emit(op);
                } else {
                    self.hint_for(&a.right, name);
                    self.expr(&a.right)?;
                }
                self.emit(Op::Dup);
                self.set_var(name);
            }
            AssignmentTarget::StaticMemberExpression(m) => {
                let k = self.intern(m.property.name.as_str());
                self.expr(&m.object)?;
                if let Some(op) = compound {
                    self.emit(Op::Dup);
                    self.emit(Op::GetProp(k));
                    self.expr(&a.right)?;
                    self.emit(op);
                } else {
                    let pn = m.property.name.to_string();
                    self.hint_for(&a.right, &pn);
                    self.expr(&a.right)?;
                }
                self.emit(Op::SetProp(k));
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                if let Some(op) = compound {
                    let (to, tk) = (self.cur().temp(), self.cur().temp());
                    self.expr(&m.object)?;
                    self.emit(Op::SetLocal(to));
                    self.expr(&m.expression)?;
                    self.emit(Op::SetLocal(tk));
                    self.emit(Op::GetLocal(to));
                    self.emit(Op::GetLocal(tk));
                    self.emit(Op::GetLocal(to));
                    self.emit(Op::GetLocal(tk));
                    self.emit(Op::GetElem);
                    self.expr(&a.right)?;
                    self.emit(op);
                } else {
                    self.expr(&m.object)?;
                    self.expr(&m.expression)?;
                    self.expr(&a.right)?;
                }
                self.emit(Op::SetElem);
            }
            _ => return unsupported("assignment target (destructuring)"),
        }
        Ok(())
    }

    fn update(&mut self, u: &UpdateExpression) -> R {
        let step = if u.operator == UpdateOperator::Increment { Op::Inc } else { Op::Dec };
        match &u.argument {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                let name = id.name.as_str();
                self.get_var(name);
                if u.prefix {
                    self.emit(step);
                    self.emit(Op::Dup);
                } else {
                    self.emit(Op::ToNum);
                    self.emit(Op::Dup);
                    self.emit(step);
                }
                self.set_var(name);
            }
            SimpleAssignmentTarget::StaticMemberExpression(m) => {
                let k = self.intern(m.property.name.as_str());
                let t = self.cur().temp();
                self.expr(&m.object)?;
                self.emit(Op::Dup);
                self.emit(Op::GetProp(k));
                self.emit(Op::ToNum);
                self.emit(Op::Dup);
                self.emit(Op::SetLocal(t));
                self.emit(step);
                self.emit(Op::SetProp(k));
                if u.prefix {
                    // `SetProp` left the new value.
                } else {
                    self.emit(Op::Pop);
                    self.emit(Op::GetLocal(t));
                }
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                let (to, tk, told) = (self.cur().temp(), self.cur().temp(), self.cur().temp());
                self.expr(&m.object)?;
                self.emit(Op::SetLocal(to));
                self.expr(&m.expression)?;
                self.emit(Op::SetLocal(tk));
                self.emit(Op::GetLocal(to));
                self.emit(Op::GetLocal(tk));
                self.emit(Op::GetLocal(to));
                self.emit(Op::GetLocal(tk));
                self.emit(Op::GetElem);
                self.emit(Op::ToNum);
                self.emit(Op::Dup);
                self.emit(Op::SetLocal(told));
                self.emit(step);
                self.emit(Op::SetElem);
                if !u.prefix {
                    self.emit(Op::Pop);
                    self.emit(Op::GetLocal(told));
                }
            }
            _ => return unsupported("update target"),
        }
        Ok(())
    }
}

fn binding_name<'a>(p: &'a BindingPattern) -> R<&'a str> {
    match p {
        BindingPattern::BindingIdentifier(id) => Ok(id.name.as_str()),
        _ => unsupported("destructuring pattern"),
    }
}

fn binary_op(op: BinaryOperator) -> R<Op> {
    Ok(match op {
        BinaryOperator::Addition => Op::Add,
        BinaryOperator::Subtraction => Op::Sub,
        BinaryOperator::Multiplication => Op::Mul,
        BinaryOperator::Division => Op::Div,
        BinaryOperator::Remainder => Op::Mod,
        BinaryOperator::Exponential => Op::Exp,
        BinaryOperator::LessThan => Op::Lt,
        BinaryOperator::GreaterThan => Op::Gt,
        BinaryOperator::LessEqualThan => Op::Le,
        BinaryOperator::GreaterEqualThan => Op::Ge,
        BinaryOperator::Equality => Op::Eq,
        BinaryOperator::Inequality => Op::Ne,
        BinaryOperator::StrictEquality => Op::StrictEq,
        BinaryOperator::StrictInequality => Op::StrictNe,
        BinaryOperator::BitwiseAnd => Op::BitAnd,
        BinaryOperator::BitwiseOR => Op::BitOr,
        BinaryOperator::BitwiseXOR => Op::BitXor,
        BinaryOperator::ShiftLeft => Op::Shl,
        BinaryOperator::ShiftRight => Op::Shr,
        BinaryOperator::ShiftRightZeroFill => Op::UShr,
        BinaryOperator::In => Op::In,
        BinaryOperator::Instanceof => Op::InstanceOf,
    })
}

fn statement_name(s: &Statement) -> &'static str {
    match s {
        Statement::ForInStatement(_) => "for-in",
        Statement::ForOfStatement(_) => "for-of",
        Statement::SwitchStatement(_) => "switch",
        Statement::ThrowStatement(_) => "throw",
        Statement::TryStatement(_) => "try",
        Statement::LabeledStatement(_) => "label",
        Statement::ClassDeclaration(_) => "class",
        _ => "of this kind",
    }
}

fn expression_name(e: &Expression) -> &'static str {
    match e {
        Expression::TemplateLiteral(_) => "template literal",
        Expression::RegExpLiteral(_) => "regular expression",
        Expression::ClassExpression(_) => "class",
        Expression::AwaitExpression(_) => "await",
        Expression::YieldExpression(_) => "yield",
        Expression::TaggedTemplateExpression(_) => "tagged template",
        Expression::ChainExpression(_) => "optional chain",
        Expression::BigIntLiteral(_) => "bigint",
        _ => "of this kind",
    }
}

/// Compiles the body of a stub made by the compiler (a function that was not compiled when its script was).
pub(crate) fn compile_lazy(vm: &mut Vm, name: &str, is_arrow: bool, lz: &Lazy) -> Result<FuncProto, String> {
    let (start, end) = (lz.start as usize, lz.end as usize);
    let text = format!("({})", &lz.src[start..end]);
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, &text, SourceType::cjs()).parse();
    if ret.panicked || !ret.errors.is_empty() {
        let msg = ret.errors.first().map_or("parse failure".to_string(), |e| e.to_string());
        return Err(format!("SyntaxError: {msg}"));
    }
    let mut expr = match ret.program.body.first() {
        Some(Statement::ExpressionStatement(e)) => &e.expression,
        _ => return Err("internal error: function text did not parse as an expression".into()),
    };
    while let Expression::ParenthesizedExpression(p) = expr {
        expr = &p.expression;
    }
    let mut c = Compiler {
        vm,
        fns: lz.chain.iter().map(FnCtx::thawed).collect(),
        cov: None,
        hint: None,
        lazy: Some(LazyCtx { src: lz.src.clone(), args: lz.args.clone(), delta: start as i64 - 1 }),
        chain_cache: Some(lz.chain.clone()),
    };
    let ctx = match expr {
        Expression::FunctionExpression(f) if !is_arrow => c.function_ctx(f, name.to_string())?,
        Expression::ArrowFunctionExpression(a) if is_arrow => c.arrow_ctx(a, name.to_string())?,
        other => return Err(format!("internal error: function text parsed as {}", expression_name(other))),
    };
    Ok(Compiler::proto_of(ctx))
}

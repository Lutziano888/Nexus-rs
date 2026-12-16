//! The interpreter: arenas for strings and objects, the stack machine, and the first built-ins.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::compile::{FuncProto, Op, compile};
use crate::value::{ObjId, StrId, Value};

type NativeFn = fn(&mut Vm, Value, &[Value]) -> Result<Value, String>;

/// The variables of one running function (its locals, including `this`), and the environment it was created in.
struct Env {
    slots: RefCell<Vec<Value>>,
    parent: Option<Rc<Env>>,
}

struct Closure {
    func: usize,
    env: Rc<Env>,
}

enum Kind {
    Plain,
    Array(Vec<Value>),
    Func(Closure),
    Native(NativeFn),
}

struct Object {
    proto: Option<ObjId>,
    props: Vec<(StrId, Value)>,
    kind: Kind,
}

struct Frame {
    func: Rc<FuncProto>,
    pc: usize,
    env: Rc<Env>,
    /// Where the callee sat on the stack: the result goes there.
    base: usize,
    /// For `new`: the object under construction.
    construct: Option<Value>,
}

const MAX_FRAMES: usize = 9000;

pub struct Vm {
    strs: Vec<Rc<str>>,
    interned: HashMap<Rc<str>, StrId>,
    objs: Vec<Object>,
    funcs: Vec<Rc<FuncProto>>,
    globals: HashMap<StrId, Value>,
    /// What `console.log` wrote, one entry per call.
    pub output: Vec<String>,
    /// Also print `console.log` lines to stdout.
    pub echo: bool,
    object_proto: ObjId,
    array_proto: ObjId,
    function_proto: ObjId,
    k_length: StrId,
    k_prototype: StrId,
    k_constructor: StrId,
}

impl Default for Vm {
    fn default() -> Self {
        Vm::new()
    }
}

pub(crate) fn num_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if n == 0.0 {
        "0".into()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

fn str_to_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).map_or(f64::NAN, |v| v as f64);
    }
    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) => t.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn to_int32(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    (n.trunc().rem_euclid(4294967296.0) as u64 as u32) as i32
}

fn index_of(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_digit() || (b[0] == b'0' && b.len() > 1) || b.len() > 10 {
        return None;
    }
    s.parse().ok()
}

impl Vm {
    pub fn new() -> Vm {
        let mut vm = Vm {
            strs: Vec::new(),
            interned: HashMap::new(),
            objs: Vec::new(),
            funcs: Vec::new(),
            globals: HashMap::new(),
            output: Vec::new(),
            echo: false,
            object_proto: ObjId(0),
            array_proto: ObjId(0),
            function_proto: ObjId(0),
            k_length: StrId(0),
            k_prototype: StrId(0),
            k_constructor: StrId(0),
        };
        vm.k_length = vm.intern("length");
        vm.k_prototype = vm.intern("prototype");
        vm.k_constructor = vm.intern("constructor");
        vm.object_proto = vm.alloc(Object { proto: None, props: Vec::new(), kind: Kind::Plain });
        vm.array_proto = vm.alloc(Object { proto: Some(vm.object_proto), props: Vec::new(), kind: Kind::Plain });
        vm.function_proto = vm.alloc(Object { proto: Some(vm.object_proto), props: Vec::new(), kind: Kind::Plain });
        vm.install_builtins();
        vm
    }

    // ---- arenas ----

    pub fn intern(&mut self, s: &str) -> StrId {
        if let Some(&id) = self.interned.get(s) {
            return id;
        }
        let rc: Rc<str> = Rc::from(s);
        let id = StrId(self.strs.len() as u32);
        self.strs.push(rc.clone());
        self.interned.insert(rc, id);
        id
    }

    fn new_string(&mut self, s: String) -> Value {
        let id = StrId(self.strs.len() as u32);
        self.strs.push(Rc::from(s));
        Value::Str(id)
    }

    pub fn str(&self, id: StrId) -> &str {
        &self.strs[id.0 as usize]
    }

    fn alloc(&mut self, o: Object) -> ObjId {
        self.objs.push(o);
        ObjId(self.objs.len() as u32 - 1)
    }

    fn new_object(&mut self) -> ObjId {
        let proto = Some(self.object_proto);
        self.alloc(Object { proto, props: Vec::new(), kind: Kind::Plain })
    }

    fn new_array(&mut self, items: Vec<Value>) -> ObjId {
        let proto = Some(self.array_proto);
        self.alloc(Object { proto, props: Vec::new(), kind: Kind::Array(items) })
    }

    pub(crate) fn add_func(&mut self, f: FuncProto) -> usize {
        self.funcs.push(Rc::new(f));
        self.funcs.len() - 1
    }

    fn native(&mut self, f: NativeFn) -> Value {
        let proto = Some(self.function_proto);
        Value::Obj(self.alloc(Object { proto, props: Vec::new(), kind: Kind::Native(f) }))
    }

    fn define(&mut self, obj: ObjId, name: &str, v: Value) {
        let k = self.intern(name);
        self.objs[obj.0 as usize].props.push((k, v));
    }

    // ---- conversions ----

    pub fn display(&self, v: Value) -> String {
        match v {
            Value::Undefined => "undefined".into(),
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => num_to_string(n),
            Value::Str(s) => self.str(s).to_string(),
            Value::Obj(id) => match &self.objs[id.0 as usize].kind {
                Kind::Array(items) => items
                    .iter()
                    .map(|&x| if matches!(x, Value::Undefined | Value::Null) { String::new() } else { self.display(x) })
                    .collect::<Vec<_>>()
                    .join(","),
                Kind::Func(_) | Kind::Native(_) => "function".into(),
                Kind::Plain => "[object Object]".into(),
            },
        }
    }

    fn to_number(&self, v: Value) -> f64 {
        match v {
            Value::Undefined => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => b as u8 as f64,
            Value::Num(n) => n,
            Value::Str(s) => str_to_number(self.str(s)),
            Value::Obj(_) => str_to_number(&self.display(v)),
        }
    }

    fn truthy(&self, v: Value) -> bool {
        match v {
            Value::Undefined | Value::Null => false,
            Value::Bool(b) => b,
            Value::Num(n) => n != 0.0 && !n.is_nan(),
            Value::Str(s) => !self.str(s).is_empty(),
            Value::Obj(_) => true,
        }
    }

    fn type_of(&self, v: Value) -> &'static str {
        match v {
            Value::Undefined => "undefined",
            Value::Null => "object",
            Value::Bool(_) => "boolean",
            Value::Num(_) => "number",
            Value::Str(_) => "string",
            Value::Obj(id) => match self.objs[id.0 as usize].kind {
                Kind::Func(_) | Kind::Native(_) => "function",
                _ => "object",
            },
        }
    }

    /// The interned key of a property name given as a value.
    fn to_key(&mut self, v: Value) -> StrId {
        match v {
            Value::Str(id) => {
                let canonical = self.interned.get(self.str(id)).copied();
                match canonical {
                    Some(c) => c,
                    None => {
                        let s = self.strs[id.0 as usize].clone();
                        self.intern(&s)
                    }
                }
            }
            other => {
                let s = self.display(other);
                self.intern(&s)
            }
        }
    }

    fn strict_eq(&self, a: Value, b: Value) -> bool {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x == y || self.str(x) == self.str(y),
            _ => a == b,
        }
    }

    fn loose_eq(&self, a: Value, b: Value) -> bool {
        match (a, b) {
            (Value::Undefined | Value::Null, Value::Undefined | Value::Null) => true,
            (Value::Undefined | Value::Null, _) | (_, Value::Undefined | Value::Null) => false,
            (Value::Obj(_), Value::Obj(_)) => a == b,
            (Value::Num(_) | Value::Str(_) | Value::Bool(_), Value::Num(_) | Value::Str(_) | Value::Bool(_)) => {
                if let (Value::Str(_), Value::Str(_)) = (a, b) {
                    self.strict_eq(a, b)
                } else {
                    self.to_number(a) == self.to_number(b)
                }
            }
            (Value::Obj(_), other) | (other, Value::Obj(_)) => {
                let o = if let Value::Obj(_) = a { a } else { b };
                let p = self.display(o);
                match other {
                    Value::Str(s) => self.str(s) == p,
                    _ => self.to_number(other) == str_to_number(&p),
                }
            }
        }
    }

    // ---- properties ----

    fn lookup(&self, mut cur: Option<ObjId>, k: StrId) -> Option<Value> {
        while let Some(id) = cur {
            let o = &self.objs[id.0 as usize];
            if let Some(&(_, v)) = o.props.iter().find(|(pk, _)| *pk == k) {
                return Some(v);
            }
            cur = o.proto;
        }
        None
    }

    fn get_prop(&mut self, o: Value, k: StrId) -> Result<Value, String> {
        match o {
            Value::Obj(id) => {
                let obj = &self.objs[id.0 as usize];
                match &obj.kind {
                    Kind::Array(items) => {
                        if k == self.k_length {
                            return Ok(Value::Num(items.len() as f64));
                        }
                        if let Some(i) = index_of(self.str(k)) {
                            return Ok(items.get(i).copied().unwrap_or(Value::Undefined));
                        }
                    }
                    Kind::Func(_) if k == self.k_prototype => {
                        if let Some(&(_, v)) = obj.props.iter().find(|(pk, _)| *pk == k) {
                            return Ok(v);
                        }
                        // Every function has a fresh prototype object that points back at it.
                        let p = self.new_object();
                        let ck = self.k_constructor;
                        self.objs[p.0 as usize].props.push((ck, o));
                        self.objs[id.0 as usize].props.push((k, Value::Obj(p)));
                        return Ok(Value::Obj(p));
                    }
                    _ => {}
                }
                Ok(self.lookup(Some(id), k).unwrap_or(Value::Undefined))
            }
            Value::Str(s) => {
                if k == self.k_length {
                    return Ok(Value::Num(self.str(s).encode_utf16().count() as f64));
                }
                if let Some(i) = index_of(self.str(k)) {
                    let unit = self.str(s).encode_utf16().nth(i);
                    return Ok(match unit {
                        Some(u) => self.new_string(String::from_utf16_lossy(&[u])),
                        None => Value::Undefined,
                    });
                }
                Ok(Value::Undefined)
            }
            Value::Undefined | Value::Null => {
                Err(format!("TypeError: Cannot read properties of {} (reading '{}')", self.display(o), self.str(k)))
            }
            _ => Ok(Value::Undefined),
        }
    }

    fn set_prop(&mut self, o: Value, k: StrId, v: Value) -> Result<(), String> {
        match o {
            Value::Obj(id) => {
                let index = index_of(self.str(k));
                let obj = &mut self.objs[id.0 as usize];
                if let (Kind::Array(items), Some(i)) = (&mut obj.kind, index) {
                    if i >= items.len() {
                        items.resize(i + 1, Value::Undefined);
                    }
                    items[i] = v;
                    return Ok(());
                }
                match obj.props.iter_mut().find(|(pk, _)| *pk == k) {
                    Some(slot) => slot.1 = v,
                    None => obj.props.push((k, v)),
                }
                Ok(())
            }
            Value::Undefined | Value::Null => {
                Err(format!("TypeError: Cannot set properties of {} (setting '{}')", self.display(o), self.str(k)))
            }
            _ => Ok(()),
        }
    }

    fn get_elem(&mut self, o: Value, key: Value) -> Result<Value, String> {
        if let (Value::Obj(id), Value::Num(n)) = (o, key) {
            if let Kind::Array(items) = &self.objs[id.0 as usize].kind {
                if n >= 0.0 && n.fract() == 0.0 {
                    return Ok(items.get(n as usize).copied().unwrap_or(Value::Undefined));
                }
            }
        }
        let k = self.to_key(key);
        self.get_prop(o, k)
    }

    fn set_elem(&mut self, o: Value, key: Value, v: Value) -> Result<(), String> {
        if let (Value::Obj(id), Value::Num(n)) = (o, key) {
            if let Kind::Array(items) = &mut self.objs[id.0 as usize].kind {
                if n >= 0.0 && n.fract() == 0.0 && n < 1e9 {
                    let i = n as usize;
                    if i >= items.len() {
                        items.resize(i + 1, Value::Undefined);
                    }
                    items[i] = v;
                    return Ok(());
                }
            }
        }
        let k = self.to_key(key);
        self.set_prop(o, k, v)
    }

    // ---- running ----

    /// Compiles and runs `source`; the result is the value of its last expression statement.
    pub fn eval(&mut self, source: &str) -> Result<Value, String> {
        let main = compile(self, source)?;
        self.run(main)
    }

    fn add_values(&mut self, a: Value, b: Value) -> Value {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => Value::Num(x + y),
            (Value::Str(_), _) | (_, Value::Str(_)) | (Value::Obj(_), _) | (_, Value::Obj(_)) => {
                let mut s = self.display(a);
                s.push_str(&self.display(b));
                self.new_string(s)
            }
            _ => Value::Num(self.to_number(a) + self.to_number(b)),
        }
    }

    fn less(&self, a: Value, b: Value) -> Option<bool> {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => Some(x < y),
            (Value::Str(x), Value::Str(y)) => Some(self.str(x) < self.str(y)),
            _ => {
                let (x, y) = (self.to_number(a), self.to_number(b));
                if x.is_nan() || y.is_nan() { None } else { Some(x < y) }
            }
        }
    }

    fn run(&mut self, main: usize) -> Result<Value, String> {
        let proto = self.funcs[main].clone();
        let env = Rc::new(Env { slots: RefCell::new(vec![Value::Undefined; proto.nslots]), parent: None });
        let mut frames = vec![Frame { func: proto, pc: 0, env, base: 0, construct: None }];
        let mut stack: Vec<Value> = Vec::with_capacity(256);
        macro_rules! pop {
            () => {
                stack.pop().ok_or_else(|| "internal error: stack underflow".to_string())?
            };
        }
        loop {
            let frame = frames.last_mut().expect("a frame");
            let op = frame.func.code[frame.pc];
            frame.pc += 1;
            match op {
                Op::Undef => stack.push(Value::Undefined),
                Op::Null => stack.push(Value::Null),
                Op::True => stack.push(Value::Bool(true)),
                Op::False => stack.push(Value::Bool(false)),
                Op::Num(n) => stack.push(Value::Num(n)),
                Op::Str(s) => stack.push(Value::Str(s)),
                Op::Pop => {
                    pop!();
                }
                Op::Dup => {
                    let v = *stack.last().ok_or("internal error: stack underflow")?;
                    stack.push(v);
                }
                Op::GetLocal(s) => stack.push(frame.env.slots.borrow()[s as usize]),
                Op::SetLocal(s) => {
                    let v = pop!();
                    frame.env.slots.borrow_mut()[s as usize] = v;
                }
                Op::GetUp(d, s) => {
                    let mut e = &frame.env;
                    for _ in 0..d {
                        e = e.parent.as_ref().ok_or("internal error: no parent environment")?;
                    }
                    stack.push(e.slots.borrow()[s as usize]);
                }
                Op::SetUp(d, s) => {
                    let v = pop!();
                    let mut e = &frame.env;
                    for _ in 0..d {
                        e = e.parent.as_ref().ok_or("internal error: no parent environment")?;
                    }
                    e.slots.borrow_mut()[s as usize] = v;
                }
                Op::GetGlobal(k) => stack.push(self.globals.get(&k).copied().unwrap_or(Value::Undefined)),
                Op::SetGlobal(k) => {
                    let v = pop!();
                    self.globals.insert(k, v);
                }
                Op::Add => {
                    let (b, a) = (pop!(), pop!());
                    let r = self.add_values(a, b);
                    stack.push(r);
                }
                Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Exp => {
                    let (b, a) = (pop!(), pop!());
                    let (x, y) = (self.to_number(a), self.to_number(b));
                    stack.push(Value::Num(match op {
                        Op::Sub => x - y,
                        Op::Mul => x * y,
                        Op::Div => x / y,
                        Op::Mod => x % y,
                        _ => x.powf(y),
                    }));
                }
                Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                    let (b, a) = (pop!(), pop!());
                    let r = match op {
                        Op::Lt => self.less(a, b).unwrap_or(false),
                        Op::Gt => self.less(b, a).unwrap_or(false),
                        Op::Le => self.less(b, a).map_or(false, |x| !x),
                        _ => self.less(a, b).map_or(false, |x| !x),
                    };
                    stack.push(Value::Bool(r));
                }
                Op::Eq | Op::Ne | Op::StrictEq | Op::StrictNe => {
                    let (b, a) = (pop!(), pop!());
                    let eq = if matches!(op, Op::Eq | Op::Ne) { self.loose_eq(a, b) } else { self.strict_eq(a, b) };
                    stack.push(Value::Bool(if matches!(op, Op::Eq | Op::StrictEq) { eq } else { !eq }));
                }
                Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => {
                    let (b, a) = (pop!(), pop!());
                    let (x, y) = (to_int32(self.to_number(a)), to_int32(self.to_number(b)));
                    stack.push(Value::Num(match op {
                        Op::BitAnd => (x & y) as f64,
                        Op::BitOr => (x | y) as f64,
                        Op::BitXor => (x ^ y) as f64,
                        Op::Shl => x.wrapping_shl(y as u32 & 31) as f64,
                        Op::Shr => (x >> (y as u32 & 31)) as f64,
                        _ => ((x as u32) >> (y as u32 & 31)) as f64,
                    }));
                }
                Op::Neg => {
                    let a = pop!();
                    stack.push(Value::Num(-self.to_number(a)));
                }
                Op::Plus | Op::ToNum => {
                    let a = pop!();
                    stack.push(Value::Num(self.to_number(a)));
                }
                Op::Not => {
                    let a = pop!();
                    stack.push(Value::Bool(!self.truthy(a)));
                }
                Op::BitNot => {
                    let a = pop!();
                    stack.push(Value::Num(!to_int32(self.to_number(a)) as f64));
                }
                Op::TypeOf => {
                    let a = pop!();
                    let t = self.type_of(a);
                    let id = self.intern(t);
                    stack.push(Value::Str(id));
                }
                Op::Inc | Op::Dec => {
                    let a = pop!();
                    let n = self.to_number(a);
                    stack.push(Value::Num(if op == Op::Inc { n + 1.0 } else { n - 1.0 }));
                }
                Op::Jump(t) => frame.pc = t as usize,
                Op::JumpIfFalse(t) => {
                    let v = pop!();
                    if !self.truthy(v) {
                        frame.pc = t as usize;
                    }
                }
                Op::JumpIfFalseOrPop(t) => {
                    let v = *stack.last().ok_or("internal error: stack underflow")?;
                    if !self.truthy(v) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::JumpIfTrueOrPop(t) => {
                    let v = *stack.last().ok_or("internal error: stack underflow")?;
                    if self.truthy(v) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::JumpIfNotNullishOrPop(t) => {
                    let v = *stack.last().ok_or("internal error: stack underflow")?;
                    if !matches!(v, Value::Undefined | Value::Null) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::Closure(idx) => {
                    let env = frame.env.clone();
                    let proto = Some(self.function_proto);
                    let id = self.alloc(Object { proto, props: Vec::new(), kind: Kind::Func(Closure { func: idx as usize, env }) });
                    stack.push(Value::Obj(id));
                }
                Op::NewObject => {
                    let id = self.new_object();
                    stack.push(Value::Obj(id));
                }
                Op::NewArray(n) => {
                    let at = stack.len() - n as usize;
                    let items: Vec<Value> = stack.drain(at..).collect();
                    let id = self.new_array(items);
                    stack.push(Value::Obj(id));
                }
                Op::GetProp(k) => {
                    let o = pop!();
                    let v = self.get_prop(o, k)?;
                    stack.push(v);
                }
                Op::GetMethod(k) => {
                    let o = pop!();
                    let v = self.get_prop(o, k)?;
                    stack.push(v);
                    stack.push(o);
                }
                Op::SetProp(k) => {
                    let (v, o) = (pop!(), pop!());
                    self.set_prop(o, k, v)?;
                    stack.push(v);
                }
                Op::GetElem => {
                    let (k, o) = (pop!(), pop!());
                    let v = self.get_elem(o, k)?;
                    stack.push(v);
                }
                Op::SetElem => {
                    let (v, k, o) = (pop!(), pop!(), pop!());
                    self.set_elem(o, k, v)?;
                    stack.push(v);
                }
                Op::InitProp(k) => {
                    let v = pop!();
                    let o = *stack.last().ok_or("internal error: stack underflow")?;
                    self.set_prop(o, k, v)?;
                }
                Op::InitElem => {
                    let (v, k) = (pop!(), pop!());
                    let o = *stack.last().ok_or("internal error: stack underflow")?;
                    self.set_elem(o, k, v)?;
                }
                Op::Call(argc) | Op::New(argc) => {
                    let construct = matches!(op, Op::New(_));
                    let argc = argc as usize;
                    let base = stack.len() - argc - 2;
                    let (callee, this) = (stack[base], stack[base + 1]);
                    let Value::Obj(cid) = callee else {
                        return Err(format!("TypeError: {} is not a function", self.display(callee)));
                    };
                    match &self.objs[cid.0 as usize].kind {
                        Kind::Func(c) => {
                            let (fidx, penv) = (c.func, c.env.clone());
                            let func = self.funcs[fidx].clone();
                            if frames.len() >= MAX_FRAMES {
                                return Err("RangeError: Maximum call stack size exceeded".into());
                            }
                            let this = if construct {
                                let pk = self.k_prototype;
                                let p = self.get_prop(callee, pk)?;
                                let obj = self.new_object();
                                if let Value::Obj(pid) = p {
                                    self.objs[obj.0 as usize].proto = Some(pid);
                                }
                                Value::Obj(obj)
                            } else {
                                this
                            };
                            let mut slots = vec![Value::Undefined; func.nslots];
                            let first = if func.is_arrow { 0 } else { 1 };
                            if !func.is_arrow {
                                slots[0] = this;
                            }
                            for i in 0..argc.min(func.nparams) {
                                slots[first + i] = stack[base + 2 + i];
                            }
                            stack.truncate(base);
                            let env = Rc::new(Env { slots: RefCell::new(slots), parent: Some(penv) });
                            frames.push(Frame { func, pc: 0, env, base, construct: construct.then_some(this) });
                        }
                        Kind::Native(f) => {
                            let f = *f;
                            let args: Vec<Value> = stack[base + 2..].to_vec();
                            stack.truncate(base);
                            let r = f(self, this, &args)?;
                            stack.push(r);
                        }
                        _ => return Err(format!("TypeError: {} is not a function", self.display(callee))),
                    }
                }
                Op::Return => {
                    let mut v = pop!();
                    let fr = frames.pop().expect("a frame");
                    if let Some(t) = fr.construct {
                        if !matches!(v, Value::Obj(_)) {
                            v = t;
                        }
                    }
                    stack.truncate(fr.base);
                    if frames.is_empty() {
                        return Ok(v);
                    }
                    stack.push(v);
                }
            }
        }
    }

    // ---- built-ins ----

    fn install_builtins(&mut self) {
        // console.log
        let console = self.new_object();
        let log = self.native(|vm, _, args| {
            let line = args.iter().map(|&a| vm.display(a)).collect::<Vec<_>>().join(" ");
            if vm.echo {
                println!("{line}");
            }
            vm.output.push(line);
            Ok(Value::Undefined)
        });
        self.define(console, "log", log);
        let k = self.intern("console");
        self.globals.insert(k, Value::Obj(console));

        // Math
        let math = self.new_object();
        macro_rules! math1 {
            ($name:expr, $f:expr) => {{
                let f = self.native(|vm, _, args| {
                    let x = vm.to_number(args.first().copied().unwrap_or(Value::Undefined));
                    let g: fn(f64) -> f64 = $f;
                    Ok(Value::Num(g(x)))
                });
                self.define(math, $name, f);
            }};
        }
        math1!("floor", f64::floor);
        math1!("ceil", f64::ceil);
        math1!("sqrt", f64::sqrt);
        math1!("abs", f64::abs);
        math1!("trunc", f64::trunc);
        math1!("round", |x| (x + 0.5).floor());
        let max = self.native(|vm, _, args| Ok(Value::Num(args.iter().map(|&a| vm.to_number(a)).fold(f64::NEG_INFINITY, f64::max))));
        self.define(math, "max", max);
        let min = self.native(|vm, _, args| Ok(Value::Num(args.iter().map(|&a| vm.to_number(a)).fold(f64::INFINITY, f64::min))));
        self.define(math, "min", min);
        let pow = self.native(|vm, _, args| {
            let x = vm.to_number(args.first().copied().unwrap_or(Value::Undefined));
            let y = vm.to_number(args.get(1).copied().unwrap_or(Value::Undefined));
            Ok(Value::Num(x.powf(y)))
        });
        self.define(math, "pow", pow);
        let k = self.intern("Math");
        self.globals.insert(k, Value::Obj(math));

        // Array.prototype
        let push = self.native(|vm, this, args| {
            let Value::Obj(id) = this else { return Err("TypeError: push called on a non-array".into()) };
            match &mut vm.objs[id.0 as usize].kind {
                Kind::Array(items) => {
                    items.extend_from_slice(args);
                    Ok(Value::Num(items.len() as f64))
                }
                _ => Err("TypeError: push called on a non-array".into()),
            }
        });
        let ap = self.array_proto;
        self.define(ap, "push", push);
        let pop = self.native(|vm, this, _| {
            let Value::Obj(id) = this else { return Err("TypeError: pop called on a non-array".into()) };
            match &mut vm.objs[id.0 as usize].kind {
                Kind::Array(items) => Ok(items.pop().unwrap_or(Value::Undefined)),
                _ => Err("TypeError: pop called on a non-array".into()),
            }
        });
        self.define(ap, "pop", pop);

        // Conversions
        let string = self.native(|vm, _, args| {
            let s = vm.display(args.first().copied().unwrap_or(Value::Undefined));
            Ok(vm.new_string(s))
        });
        let k = self.intern("String");
        self.globals.insert(k, string);
        let number = self.native(|vm, _, args| Ok(Value::Num(vm.to_number(args.first().copied().unwrap_or(Value::Num(0.0))))));
        let k = self.intern("Number");
        self.globals.insert(k, number);
        let k = self.intern("NaN");
        self.globals.insert(k, Value::Num(f64::NAN));
        let k = self.intern("Infinity");
        self.globals.insert(k, Value::Num(f64::INFINITY));
    }
}

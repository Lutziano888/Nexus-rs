//! The surface an embedder (the browser's DOM layer) uses: host objects, native functions, accessors, calls.

use crate::value::{ObjId, StrId, Value};
use crate::vm::{Kind, NativeFn, Object, Prop, PropVal, Res, Throw, Vm};

impl Vm {
    pub fn global_object(&self) -> ObjId {
        self.global
    }

    pub fn set_global(&mut self, name: &str, v: Value) {
        let g = self.global;
        let k = self.intern(name);
        self.put(g, k, v, false);
    }

    pub fn get_global(&mut self, name: &str) -> Value {
        self.lookup_global(name)
    }

    pub fn str_value(&mut self, s: &str) -> Value {
        self.new_string(s.to_string())
    }

    /// A string value that takes the text over (no copy).
    pub fn string_value(&mut self, s: String) -> Value {
        self.new_string(s)
    }

    pub fn plain_object(&mut self) -> ObjId {
        self.new_object()
    }

    /// A plain object whose prototype is `proto`.
    pub fn object_with_proto(&mut self, proto: ObjId) -> ObjId {
        self.alloc(Object::new(Some(proto), Kind::Plain))
    }

    pub fn array_value(&mut self, items: Vec<Value>) -> Value {
        Value::Obj(self.new_array(items))
    }

    /// The elements of an array value (holes read as `undefined`).
    pub fn array_items(&self, v: Value) -> Option<Vec<Value>> {
        match v {
            Value::Obj(id) => match &self.objs[id.0 as usize].kind {
                Kind::Array(items) => Some(items.iter().map(|&x| if x == Value::Hole { Value::Undefined } else { x }).collect()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn to_num(&self, v: Value) -> f64 {
        self.to_number(v)
    }

    pub fn is_truthy(&self, v: Value) -> bool {
        self.truthy(v)
    }

    pub fn is_function(&self, v: Value) -> bool {
        self.is_callable(v)
    }

    /// A function property of `obj` (not enumerable, like a built-in method).
    pub fn def_fn(&mut self, obj: ObjId, name: &str, f: NativeFn) {
        let v = self.native(f);
        self.define(obj, name, v);
    }

    pub fn def_value(&mut self, obj: ObjId, name: &str, v: Value) {
        self.define(obj, name, v);
    }

    /// An ordinary (enumerable) data property.
    pub fn set_field(&mut self, obj: ObjId, name: &str, v: Value) {
        let k = self.intern(name);
        self.put(obj, k, v, true);
    }

    pub fn def_accessor(&mut self, obj: ObjId, name: &str, get: Option<NativeFn>, set: Option<NativeFn>) {
        let k = self.intern(name);
        let g = get.map_or(Value::Undefined, |f| self.native(f));
        let s = set.map_or(Value::Undefined, |f| self.native(f));
        self.mark_accessor(k);
        let o = &mut self.objs[obj.0 as usize];
        let p = Prop { key: k, val: PropVal::Accessor { get: crate::vm::acc_id(g), set: crate::vm::acc_id(s) }, enumerable: false };
        match o.find(k) {
            Some(i) => o.props[i] = p,
            None => o.push(p),
        }
    }

    pub fn get_field(&mut self, v: Value, name: &str) -> Res<Value> {
        let k = self.intern(name);
        self.get_prop(v, k)
    }

    pub fn put_field(&mut self, v: Value, name: &str, x: Value) -> Res<()> {
        let k = self.intern(name);
        self.set_prop(v, k, x)
    }

    pub fn call(&mut self, f: Value, this: Value, args: &[Value]) -> Res<Value> {
        self.call_value(f, this, args)
    }

    pub fn construct(&mut self, f: Value, args: &[Value]) -> Res<Value> {
        self.construct_value(f, args)
    }

    /// A new object that carries the embedder handle `id`, with prototype `proto`.
    pub fn new_host(&mut self, proto: ObjId, id: u32) -> Value {
        Value::Obj(self.alloc(Object::new(Some(proto), Kind::Host(id))))
    }

    pub fn host_id(&self, v: Value) -> Option<u32> {
        match v {
            Value::Obj(id) => match self.objs[id.0 as usize].kind {
                Kind::Host(h) => Some(h),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn throw_error(&mut self, kind: &str, msg: &str) -> Throw {
        self.error(kind, msg)
    }

    pub fn describe_value(&mut self, v: Value) -> String {
        self.describe(v)
    }

    /// Runs queued promise jobs.
    pub fn run_jobs(&mut self) {
        let f = self.lookup_global("__runJobs");
        if self.is_callable(f) {
            let _ = self.call_value(f, Value::Undefined, &[]);
        }
    }

    /// Runs timers that are due at `now` (milliseconds); the number that ran.
    pub fn run_timers(&mut self, now: f64) -> usize {
        self.run_timers_until(now, None)
    }

    /// Like [`Vm::run_timers`]; with `limit` (epoch milliseconds) no further timer starts once it has passed.
    pub fn run_timers_until(&mut self, now: f64, limit: Option<f64>) -> usize {
        let f = self.lookup_global("__runTimers");
        let limit = limit.map_or(Value::Undefined, Value::Num);
        match self.call_value(f, Value::Undefined, &[Value::Num(now), limit]) {
            Ok(Value::Num(n)) => n as usize,
            _ => 0,
        }
    }

    /// When the next one-shot timer is due (epoch milliseconds), if any is pending.
    pub fn next_timer(&mut self) -> Option<f64> {
        self.timer_time("__nextTimer")
    }

    /// Like [`Vm::next_timer`], with intervals: when something is due next at all.
    pub fn next_wake(&mut self) -> Option<f64> {
        self.timer_time("__nextWake")
    }

    fn timer_time(&mut self, name: &str) -> Option<f64> {
        let f = self.lookup_global(name);
        match self.call_value(f, Value::Undefined, &[]) {
            Ok(Value::Num(n)) if n >= 0.0 => Some(n),
            _ => None,
        }
    }

    pub fn key(&mut self, s: &str) -> StrId {
        self.intern(s)
    }
}

//! The standard library: `console`, `Math`, `Object`, `Function.prototype`, `Array`, `String`, `Number`, `JSON`, errors.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::value::{ObjId, Value};
use crate::vm::{Kind, Object, PropVal, Res, Vm, index_of, num_to_string, str_to_number};

fn arg(args: &[Value], i: usize) -> Value {
    args.get(i).copied().unwrap_or(Value::Undefined)
}

fn def(vm: &mut Vm, obj: ObjId, name: &str, f: crate::vm::NativeFn) {
    let v = vm.native(f);
    vm.define(obj, name, v);
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn from_units(vm: &mut Vm, u: &[u16]) -> Value {
    vm.new_string(String::from_utf16_lossy(u))
}

fn string(vm: &mut Vm, s: &str) -> Value {
    vm.new_string(s.to_string())
}

fn int_arg(vm: &Vm, args: &[Value], i: usize, default: f64) -> f64 {
    match args.get(i) {
        None | Some(Value::Undefined) => default,
        Some(&v) => {
            let n = vm.to_number(v);
            if n.is_nan() { 0.0 } else { n.trunc() }
        }
    }
}

/// A relative index (negative counts from the end) clamped to `0..=len`.
fn rel(n: f64, len: usize) -> usize {
    if n < 0.0 { (len as f64 + n).max(0.0) as usize } else { (n as usize).min(len) }
}

fn arr_mut(vm: &mut Vm, this: Value) -> Res<&mut Vec<Value>> {
    let id = match this {
        Value::Obj(id) if matches!(vm.objs[id.0 as usize].kind, Kind::Array(_)) => id,
        _ => return Err(vm.type_error("this is not an array")),
    };
    match &mut vm.objs[id.0 as usize].kind {
        Kind::Array(v) => Ok(v),
        _ => unreachable!(),
    }
}

fn arr_copy(vm: &mut Vm, this: Value) -> Res<Vec<Value>> {
    Ok(arr_mut(vm, this)?.clone())
}

fn this_string(vm: &mut Vm, this: Value) -> String {
    vm.display(this)
}

/// Own property names of `v` (enumerable ones only, or all), array indices first.
fn own_keys(vm: &mut Vm, v: Value, only_enumerable: bool) -> Vec<crate::value::StrId> {
    let mut out = Vec::new();
    if let Value::Obj(id) = v {
        if let Kind::Array(items) = &vm.objs[id.0 as usize].kind {
            let n = items.len();
            for i in 0..n {
                out.push(vm.intern(&i.to_string()));
            }
            if !only_enumerable {
                out.push(vm.k_length);
            }
        }
        out.extend(vm.objs[id.0 as usize].props.iter().filter(|p| p.enumerable || !only_enumerable).map(|p| p.key));
    } else if let Value::Str(s) = v {
        let n = vm.str(s).encode_utf16().count();
        for i in 0..n {
            out.push(vm.intern(&i.to_string()));
        }
    }
    out
}

static RNG: AtomicU64 = AtomicU64::new(0x2545_F491_4F6C_DD1D);

fn random() -> f64 {
    let mut x = RNG.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    RNG.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

pub(crate) fn install(vm: &mut Vm) {
    let g = vm.global;
    let op = vm.object_proto;
    let fp = vm.function_proto;
    let ap = vm.array_proto;
    let sp = vm.string_proto;
    let np = vm.number_proto;
    let bp = vm.boolean_proto;

    for name in ["globalThis", "window", "self"] {
        vm.define(g, name, Value::Obj(g));
    }
    vm.define(g, "undefined", Value::Undefined);
    vm.define(g, "NaN", Value::Num(f64::NAN));
    vm.define(g, "Infinity", Value::Num(f64::INFINITY));

    // ---- console ----
    let console = vm.new_object();
    fn log(vm: &mut Vm, _this: Value, args: &[Value]) -> Res<Value> {
        let line = args.iter().map(|&a| vm.display(a)).collect::<Vec<_>>().join(" ");
        if vm.echo {
            println!("{line}");
        }
        vm.output.push(line);
        Ok(Value::Undefined)
    }
    for n in ["log", "warn", "error", "info", "debug"] {
        def(vm, console, n, log);
    }
    vm.define(g, "console", Value::Obj(console));

    // ---- Math ----
    let math = vm.new_object();
    macro_rules! math1 {
        ($name:expr, $f:expr) => {
            def(vm, math, $name, |vm, _t, a| Ok(Value::Num($f(vm.to_number(arg(a, 0))))));
        };
    }
    math1!("abs", f64::abs);
    math1!("floor", f64::floor);
    math1!("ceil", f64::ceil);
    math1!("round", |x: f64| (x + 0.5).floor());
    math1!("trunc", f64::trunc);
    math1!("sqrt", f64::sqrt);
    math1!("cbrt", f64::cbrt);
    math1!("sin", f64::sin);
    math1!("cos", f64::cos);
    math1!("tan", f64::tan);
    math1!("atan", f64::atan);
    math1!("asin", f64::asin);
    math1!("acos", f64::acos);
    math1!("exp", f64::exp);
    math1!("log", f64::ln);
    math1!("log2", f64::log2);
    math1!("log10", f64::log10);
    math1!("sign", |x: f64| if x.is_nan() || x == 0.0 { x } else { x.signum() });
    def(vm, math, "pow", |vm, _t, a| Ok(Value::Num(vm.to_number(arg(a, 0)).powf(vm.to_number(arg(a, 1))))));
    def(vm, math, "atan2", |vm, _t, a| Ok(Value::Num(vm.to_number(arg(a, 0)).atan2(vm.to_number(arg(a, 1))))));
    def(vm, math, "random", |_vm, _t, _a| Ok(Value::Num(random())));
    def(vm, math, "max", |vm, _t, a| {
        let mut r = f64::NEG_INFINITY;
        for &v in a {
            let n = vm.to_number(v);
            if n.is_nan() {
                return Ok(Value::Num(f64::NAN));
            }
            r = r.max(n);
        }
        Ok(Value::Num(r))
    });
    def(vm, math, "min", |vm, _t, a| {
        let mut r = f64::INFINITY;
        for &v in a {
            let n = vm.to_number(v);
            if n.is_nan() {
                return Ok(Value::Num(f64::NAN));
            }
            r = r.min(n);
        }
        Ok(Value::Num(r))
    });
    def(vm, math, "hypot", |vm, _t, a| Ok(Value::Num(a.iter().map(|&v| vm.to_number(v).powi(2)).sum::<f64>().sqrt())));
    for (n, v) in [("PI", std::f64::consts::PI), ("E", std::f64::consts::E), ("LN2", std::f64::consts::LN_2), ("SQRT2", std::f64::consts::SQRT_2)] {
        vm.define(math, n, Value::Num(v));
    }
    vm.define(g, "Math", Value::Obj(math));

    // ---- Object ----
    let object = vm.native(|vm, _t, a| match arg(a, 0) {
        v @ Value::Obj(_) => Ok(v),
        _ => Ok(Value::Obj(vm.new_object())),
    });
    let Value::Obj(object_id) = object else { unreachable!() };
    let pk = vm.k_prototype;
    vm.put(object_id, pk, Value::Obj(op), false);
    let ck = vm.k_constructor;
    vm.put(op, ck, object, false);
    vm.define(g, "Object", object);
    def(vm, object_id, "keys", |vm, _t, a| {
        let keys = own_keys(vm, arg(a, 0), true);
        let items = keys.into_iter().map(Value::Str).collect();
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, object_id, "getOwnPropertyNames", |vm, _t, a| {
        let keys = own_keys(vm, arg(a, 0), false);
        let items = keys.into_iter().map(Value::Str).collect();
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, object_id, "values", |vm, _t, a| {
        let o = arg(a, 0);
        let keys = own_keys(vm, o, true);
        let mut items = Vec::new();
        for k in keys {
            items.push(vm.get_prop(o, k)?);
        }
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, object_id, "entries", |vm, _t, a| {
        let o = arg(a, 0);
        let keys = own_keys(vm, o, true);
        let mut items = Vec::new();
        for k in keys {
            let v = vm.get_prop(o, k)?;
            items.push(Value::Obj(vm.new_array(vec![Value::Str(k), v])));
        }
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, object_id, "assign", |vm, _t, a| {
        let target = arg(a, 0);
        for &src in a.iter().skip(1) {
            for k in own_keys(vm, src, true) {
                let v = vm.get_prop(src, k)?;
                vm.set_prop(target, k, v)?;
            }
        }
        Ok(target)
    });
    def(vm, object_id, "create", |vm, _t, a| {
        let proto = match arg(a, 0) {
            Value::Obj(p) => Some(p),
            _ => None,
        };
        Ok(Value::Obj(vm.alloc(Object::new(proto, Kind::Plain))))
    });
    def(vm, object_id, "getPrototypeOf", |vm, _t, a| {
        Ok(match arg(a, 0) {
            Value::Obj(id) => vm.objs[id.0 as usize].proto.map_or(Value::Null, Value::Obj),
            Value::Str(_) => Value::Obj(vm.string_proto),
            Value::Num(_) => Value::Obj(vm.number_proto),
            _ => Value::Null,
        })
    });
    def(vm, object_id, "setPrototypeOf", |vm, _t, a| {
        if let Value::Obj(id) = arg(a, 0) {
            vm.objs[id.0 as usize].proto = match arg(a, 1) {
                Value::Obj(p) => Some(p),
                _ => None,
            };
        }
        Ok(arg(a, 0))
    });
    def(vm, object_id, "defineProperty", |vm, _t, a| {
        let (o, key, desc) = (arg(a, 0), arg(a, 1), arg(a, 2));
        let Value::Obj(id) = o else { return Err(vm.type_error("Object.defineProperty called on non-object")) };
        let k = vm.to_key(key);
        let (gk, sk, vk, ek) = (vm.intern("get"), vm.intern("set"), vm.intern("value"), vm.intern("enumerable"));
        let (get, set) = (vm.get_prop(desc, gk)?, vm.get_prop(desc, sk)?);
        let enumerable = {
            let e = vm.get_prop(desc, ek)?;
            vm.truthy(e)
        };
        if !matches!(get, Value::Undefined) || !matches!(set, Value::Undefined) {
            let obj = &mut vm.objs[id.0 as usize];
            let p = crate::vm::Prop { key: k, val: PropVal::Accessor { get, set }, enumerable };
            match obj.find(k) {
                Some(i) => obj.props[i] = p,
                None => obj.push(p),
            }
        } else {
            let v = vm.get_prop(desc, vk)?;
            let existing = vm.objs[id.0 as usize].find(k);
            let enumerable = enumerable || (existing.is_some() && {
                let e = vm.objs[id.0 as usize].props[existing.unwrap()].enumerable;
                matches!(vm.get_prop(desc, ek), Ok(Value::Undefined)) && e
            });
            vm.set_elem_data(id, k, v, enumerable);
        }
        Ok(o)
    });
    def(vm, object_id, "freeze", |_vm, _t, a| Ok(arg(a, 0)));
    def(vm, object_id, "isFrozen", |_vm, _t, _a| Ok(Value::Bool(false)));
    def(vm, op, "hasOwnProperty", |vm, this, a| {
        let k = vm.to_key(arg(a, 0));
        Ok(Value::Bool(own_keys(vm, this, false).contains(&k)))
    });
    def(vm, op, "toString", |vm, this, _a| {
        let s = match this {
            Value::Obj(id) if matches!(vm.objs[id.0 as usize].kind, Kind::Array(_)) => "[object Array]",
            Value::Undefined => "[object Undefined]",
            Value::Null => "[object Null]",
            _ => "[object Object]",
        };
        Ok(string(vm, s))
    });
    def(vm, op, "valueOf", |_vm, this, _a| Ok(this));
    def(vm, op, "isPrototypeOf", |vm, this, a| {
        let (Value::Obj(p), Value::Obj(mut cur)) = (this, arg(a, 0)) else { return Ok(Value::Bool(false)) };
        while let Some(n) = vm.objs[cur.0 as usize].proto {
            if n == p {
                return Ok(Value::Bool(true));
            }
            cur = n;
        }
        Ok(Value::Bool(false))
    });

    // ---- Function.prototype ----
    let function = vm.native(|vm, _t, _a| Err(vm.error("EvalError", "the Function constructor is not supported")));
    let Value::Obj(function_id) = function else { unreachable!() };
    vm.put(function_id, pk, Value::Obj(fp), false);
    vm.put(fp, ck, function, false);
    vm.define(g, "Function", function);
    def(vm, fp, "call", |vm, this, a| vm.call_value(this, arg(a, 0), a.get(1..).unwrap_or(&[])));
    def(vm, fp, "apply", |vm, this, a| {
        let list = match arg(a, 1) {
            Value::Undefined | Value::Null => Vec::new(),
            v => arr_copy(vm, v)?,
        };
        vm.call_value(this, arg(a, 0), &list)
    });
    def(vm, fp, "bind", |vm, this, a| {
        if !vm.is_callable(this) {
            return Err(vm.type_error("Bind must be called on a function"));
        }
        let proto = Some(vm.function_proto);
        let kind = Kind::Bound { target: this, this: arg(a, 0), args: a.get(1..).unwrap_or(&[]).to_vec() };
        Ok(Value::Obj(vm.alloc(Object::new(proto, kind))))
    });
    def(vm, fp, "toString", |vm, _this, _a| Ok(string(vm, "function () { [native code] }")));

    // ---- Array ----
    let array = vm.native(|vm, _t, a| {
        if let [Value::Num(n)] = a {
            return Ok(Value::Obj(vm.new_array(vec![Value::Undefined; *n as usize])));
        }
        Ok(Value::Obj(vm.new_array(a.to_vec())))
    });
    let Value::Obj(array_id) = array else { unreachable!() };
    vm.put(array_id, pk, Value::Obj(ap), false);
    vm.put(ap, ck, array, false);
    vm.define(g, "Array", array);
    def(vm, array_id, "isArray", |vm, _t, a| {
        Ok(Value::Bool(matches!(arg(a, 0), Value::Obj(id) if matches!(vm.objs[id.0 as usize].kind, Kind::Array(_)))))
    });
    def(vm, array_id, "of", |vm, _t, a| Ok(Value::Obj(vm.new_array(a.to_vec()))));
    def(vm, array_id, "from", |vm, _t, a| {
        let src = arg(a, 0);
        let mut items = match src {
            Value::Obj(id) if matches!(vm.objs[id.0 as usize].kind, Kind::Array(_)) => arr_copy(vm, src)?,
            Value::Str(s) => {
                let text = vm.str(s).to_string();
                text.chars().map(|c| vm.new_string(c.to_string())).collect()
            }
            Value::Obj(_) => {
                let lk = vm.k_length;
                let n = vm.get_prop(src, lk)?;
                let n = vm.to_number(n);
                let mut v = Vec::new();
                for i in 0..(if n.is_finite() && n > 0.0 { n as usize } else { 0 }) {
                    let k = vm.intern(&i.to_string());
                    v.push(vm.get_prop(src, k)?);
                }
                v
            }
            _ => Vec::new(),
        };
        let f = arg(a, 1);
        if vm.is_callable(f) {
            for (i, it) in items.iter_mut().enumerate() {
                *it = vm.call_value(f, Value::Undefined, &[*it, Value::Num(i as f64)])?;
            }
        }
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, ap, "push", |vm, this, a| {
        let v = arr_mut(vm, this)?;
        v.extend_from_slice(a);
        Ok(Value::Num(v.len() as f64))
    });
    def(vm, ap, "pop", |vm, this, _a| Ok(arr_mut(vm, this)?.pop().unwrap_or(Value::Undefined)));
    def(vm, ap, "shift", |vm, this, _a| {
        let v = arr_mut(vm, this)?;
        Ok(if v.is_empty() { Value::Undefined } else { v.remove(0) })
    });
    def(vm, ap, "unshift", |vm, this, a| {
        let v = arr_mut(vm, this)?;
        v.splice(0..0, a.iter().copied());
        Ok(Value::Num(v.len() as f64))
    });
    def(vm, ap, "slice", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let (s, e) = (rel(int_arg(vm, a, 0, 0.0), items.len()), rel(int_arg(vm, a, 1, items.len() as f64), items.len()));
        Ok(Value::Obj(vm.new_array(if s < e { items[s..e].to_vec() } else { Vec::new() })))
    });
    def(vm, ap, "splice", |vm, this, a| {
        let len = arr_mut(vm, this)?.len();
        let s = rel(int_arg(vm, a, 0, 0.0), len);
        let count = if a.len() < 2 { len - s } else { (int_arg(vm, a, 1, 0.0).max(0.0) as usize).min(len - s) };
        let ins: Vec<Value> = a.get(2..).unwrap_or(&[]).to_vec();
        let removed: Vec<Value> = arr_mut(vm, this)?.splice(s..s + count, ins).collect();
        Ok(Value::Obj(vm.new_array(removed)))
    });
    def(vm, ap, "concat", |vm, this, a| {
        let mut items = arr_copy(vm, this)?;
        for &x in a {
            match x {
                Value::Obj(id) if matches!(vm.objs[id.0 as usize].kind, Kind::Array(_)) => items.extend(arr_copy(vm, x)?),
                other => items.push(other),
            }
        }
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, ap, "join", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let sep = match arg(a, 0) {
            Value::Undefined => ",".to_string(),
            v => vm.display(v),
        };
        let parts: Vec<String> = items.iter().map(|&x| if matches!(x, Value::Undefined | Value::Null) { String::new() } else { vm.display(x) }).collect();
        Ok(vm.new_string(parts.join(&sep)))
    });
    def(vm, ap, "toString", |vm, this, _a| Ok(vm.new_string(vm.display(this))));
    def(vm, ap, "reverse", |vm, this, _a| {
        arr_mut(vm, this)?.reverse();
        Ok(this)
    });
    def(vm, ap, "indexOf", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let from = rel(int_arg(vm, a, 1, 0.0), items.len());
        let t = arg(a, 0);
        Ok(Value::Num(items.iter().skip(from).position(|&x| vm.strict_eq(x, t)).map_or(-1.0, |i| (i + from) as f64)))
    });
    def(vm, ap, "lastIndexOf", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let t = arg(a, 0);
        Ok(Value::Num(items.iter().rposition(|&x| vm.strict_eq(x, t)).map_or(-1.0, |i| i as f64)))
    });
    def(vm, ap, "includes", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let t = arg(a, 0);
        Ok(Value::Bool(items.iter().any(|&x| vm.strict_eq(x, t) || matches!((x, t), (Value::Num(p), Value::Num(q)) if p.is_nan() && q.is_nan()))))
    });
    def(vm, ap, "forEach", |vm, this, a| {
        let f = arg(a, 0);
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
        }
        Ok(Value::Undefined)
    });
    def(vm, ap, "map", |vm, this, a| {
        let f = arg(a, 0);
        let mut out = Vec::new();
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            out.push(vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?);
        }
        Ok(Value::Obj(vm.new_array(out)))
    });
    def(vm, ap, "filter", |vm, this, a| {
        let f = arg(a, 0);
        let mut out = Vec::new();
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            let r = vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
            if vm.truthy(r) {
                out.push(x);
            }
        }
        Ok(Value::Obj(vm.new_array(out)))
    });
    def(vm, ap, "some", |vm, this, a| {
        let f = arg(a, 0);
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            let r = vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
            if vm.truthy(r) {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    def(vm, ap, "every", |vm, this, a| {
        let f = arg(a, 0);
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            let r = vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
            if !vm.truthy(r) {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    });
    def(vm, ap, "find", |vm, this, a| {
        let f = arg(a, 0);
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            let r = vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
            if vm.truthy(r) {
                return Ok(x);
            }
        }
        Ok(Value::Undefined)
    });
    def(vm, ap, "findIndex", |vm, this, a| {
        let f = arg(a, 0);
        for (i, x) in arr_copy(vm, this)?.into_iter().enumerate() {
            let r = vm.call_value(f, arg(a, 1), &[x, Value::Num(i as f64), this])?;
            if vm.truthy(r) {
                return Ok(Value::Num(i as f64));
            }
        }
        Ok(Value::Num(-1.0))
    });
    def(vm, ap, "reduce", |vm, this, a| {
        let f = arg(a, 0);
        let items = arr_copy(vm, this)?;
        let mut it = items.into_iter().enumerate();
        let mut acc = if a.len() > 1 {
            a[1]
        } else {
            match it.next() {
                Some((_, x)) => x,
                None => return Err(vm.type_error("Reduce of empty array with no initial value")),
            }
        };
        for (i, x) in it {
            acc = vm.call_value(f, Value::Undefined, &[acc, x, Value::Num(i as f64), this])?;
        }
        Ok(acc)
    });
    def(vm, ap, "sort", |vm, this, a| {
        let items = arr_copy(vm, this)?;
        let cmp = arg(a, 0);
        let sorted = merge_sort(vm, items, cmp)?;
        *arr_mut(vm, this)? = sorted;
        Ok(this)
    });

    // ---- String ----
    let string_ctor = vm.native(|vm, _t, a| {
        let s = if a.is_empty() { String::new() } else { vm.display(a[0]) };
        Ok(vm.new_string(s))
    });
    let Value::Obj(string_id) = string_ctor else { unreachable!() };
    vm.put(string_id, pk, Value::Obj(sp), false);
    vm.put(sp, ck, string_ctor, false);
    vm.define(g, "String", string_ctor);
    def(vm, string_id, "fromCharCode", |vm, _t, a| {
        let u: Vec<u16> = a.iter().map(|&v| vm.to_number(v) as u32 as u16).collect();
        Ok(from_units(vm, &u))
    });
    def(vm, sp, "toString", |vm, this, _a| Ok(vm.new_string(vm.display(this))));
    def(vm, sp, "valueOf", |_vm, this, _a| Ok(this));
    def(vm, sp, "charAt", |vm, this, a| {
        let u = units(&this_string(vm, this));
        let i = int_arg(vm, a, 0, 0.0);
        let r: Vec<u16> = if i >= 0.0 { u.get(i as usize).copied().into_iter().collect() } else { Vec::new() };
        Ok(from_units(vm, &r))
    });
    def(vm, sp, "charCodeAt", |vm, this, a| {
        let u = units(&this_string(vm, this));
        let i = int_arg(vm, a, 0, 0.0);
        Ok(Value::Num(if i >= 0.0 { u.get(i as usize).map_or(f64::NAN, |&c| c as f64) } else { f64::NAN }))
    });
    def(vm, sp, "codePointAt", |vm, this, a| {
        let s = this_string(vm, this);
        let i = int_arg(vm, a, 0, 0.0).max(0.0) as usize;
        let u = units(&s);
        Ok(match u.get(i) {
            None => Value::Undefined,
            Some(_) => {
                let c = char::decode_utf16(u[i..].iter().copied()).next().and_then(|r| r.ok());
                Value::Num(c.map_or(u[i] as f64, |c| c as u32 as f64))
            }
        })
    });
    def(vm, sp, "indexOf", |vm, this, a| {
        let (s, t) = (units(&this_string(vm, this)), units(&vm.display(arg(a, 0))));
        let from = rel(int_arg(vm, a, 1, 0.0), s.len());
        Ok(Value::Num(find_units(&s, &t, from).map_or(-1.0, |i| i as f64)))
    });
    def(vm, sp, "lastIndexOf", |vm, this, a| {
        let (s, t) = (units(&this_string(vm, this)), units(&vm.display(arg(a, 0))));
        let mut best = -1.0;
        let mut from = 0;
        while let Some(i) = find_units(&s, &t, from) {
            best = i as f64;
            from = i + 1;
        }
        Ok(Value::Num(best))
    });
    def(vm, sp, "includes", |vm, this, a| {
        let (s, t) = (units(&this_string(vm, this)), units(&vm.display(arg(a, 0))));
        Ok(Value::Bool(find_units(&s, &t, 0).is_some()))
    });
    def(vm, sp, "startsWith", |vm, this, a| {
        let s = this_string(vm, this);
        let t = vm.display(arg(a, 0));
        let from = int_arg(vm, a, 1, 0.0).max(0.0) as usize;
        let u = units(&s);
        let tail = String::from_utf16_lossy(&u[from.min(u.len())..]);
        Ok(Value::Bool(tail.starts_with(&t)))
    });
    def(vm, sp, "endsWith", |vm, this, a| {
        let s = this_string(vm, this);
        let t = vm.display(arg(a, 0));
        Ok(Value::Bool(s.ends_with(&t)))
    });
    def(vm, sp, "slice", |vm, this, a| {
        let u = units(&this_string(vm, this));
        let (s, e) = (rel(int_arg(vm, a, 0, 0.0), u.len()), rel(int_arg(vm, a, 1, u.len() as f64), u.len()));
        Ok(from_units(vm, if s < e { &u[s..e] } else { &[] }))
    });
    def(vm, sp, "substring", |vm, this, a| {
        let u = units(&this_string(vm, this));
        let clamp = |n: f64| if n.is_nan() || n < 0.0 { 0 } else { (n as usize).min(u.len()) };
        let (x, y) = (clamp(int_arg(vm, a, 0, 0.0)), clamp(int_arg(vm, a, 1, u.len() as f64)));
        let (s, e) = (x.min(y), x.max(y));
        Ok(from_units(vm, &u[s..e]))
    });
    def(vm, sp, "substr", |vm, this, a| {
        let u = units(&this_string(vm, this));
        let s = rel(int_arg(vm, a, 0, 0.0), u.len());
        let n = (int_arg(vm, a, 1, (u.len() - s) as f64).max(0.0) as usize).min(u.len() - s);
        Ok(from_units(vm, &u[s..s + n]))
    });
    def(vm, sp, "toLowerCase", |vm, this, _a| {
        let s = this_string(vm, this).to_lowercase();
        Ok(vm.new_string(s))
    });
    def(vm, sp, "toUpperCase", |vm, this, _a| {
        let s = this_string(vm, this).to_uppercase();
        Ok(vm.new_string(s))
    });
    def(vm, sp, "trim", |vm, this, _a| {
        let s = this_string(vm, this).trim().to_string();
        Ok(vm.new_string(s))
    });
    def(vm, sp, "trimStart", |vm, this, _a| {
        let s = this_string(vm, this).trim_start().to_string();
        Ok(vm.new_string(s))
    });
    def(vm, sp, "trimEnd", |vm, this, _a| {
        let s = this_string(vm, this).trim_end().to_string();
        Ok(vm.new_string(s))
    });
    def(vm, sp, "concat", |vm, this, a| {
        let mut s = this_string(vm, this);
        for &x in a {
            s.push_str(&vm.display(x));
        }
        Ok(vm.new_string(s))
    });
    def(vm, sp, "repeat", |vm, this, a| {
        let n = int_arg(vm, a, 0, 0.0);
        if n < 0.0 || !n.is_finite() {
            return Err(vm.error("RangeError", "Invalid count value"));
        }
        let s = this_string(vm, this).repeat(n as usize);
        Ok(vm.new_string(s))
    });
    def(vm, sp, "padStart", |vm, this, a| Ok(pad(vm, this, a, true)));
    def(vm, sp, "padEnd", |vm, this, a| Ok(pad(vm, this, a, false)));
    def(vm, sp, "split", |vm, this, a| {
        let s = this_string(vm, this);
        let parts: Vec<String> = match arg(a, 0) {
            Value::Undefined => vec![s],
            sep => {
                let sep = vm.display(sep);
                if sep.is_empty() { String::from_utf16_lossy(&units(&s)).chars().map(|c| c.to_string()).collect() } else { s.split(&sep).map(String::from).collect() }
            }
        };
        let items = parts.into_iter().map(|p| vm.new_string(p)).collect();
        Ok(Value::Obj(vm.new_array(items)))
    });
    def(vm, sp, "replace", |vm, this, a| {
        let s = this_string(vm, this);
        let pat = vm.display(arg(a, 0));
        let Some(at) = s.find(&pat) else { return Ok(vm.new_string(s)) };
        let rep = match arg(a, 1) {
            f if vm.is_callable(f) => {
                let m = vm.new_string(pat.clone());
                let whole = vm.new_string(s.clone());
                let r = vm.call_value(f, Value::Undefined, &[m, Value::Num(at as f64), whole])?;
                vm.display(r)
            }
            v => vm.display(v),
        };
        Ok(vm.new_string(format!("{}{}{}", &s[..at], rep, &s[at + pat.len()..])))
    });
    def(vm, sp, "localeCompare", |vm, this, a| {
        let (x, y) = (this_string(vm, this), vm.display(arg(a, 0)));
        Ok(Value::Num(match x.cmp(&y) {
            std::cmp::Ordering::Less => -1.0,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => 1.0,
        }))
    });

    // ---- Number / Boolean ----
    let number = vm.native(|vm, _t, a| Ok(Value::Num(if a.is_empty() { 0.0 } else { vm.to_number(a[0]) })));
    let Value::Obj(number_id) = number else { unreachable!() };
    vm.put(number_id, pk, Value::Obj(np), false);
    vm.put(np, ck, number, false);
    vm.define(g, "Number", number);
    for (n, v) in [("MAX_SAFE_INTEGER", 9007199254740991.0), ("MIN_SAFE_INTEGER", -9007199254740991.0), ("EPSILON", f64::EPSILON), ("MAX_VALUE", f64::MAX), ("MIN_VALUE", 5e-324), ("POSITIVE_INFINITY", f64::INFINITY), ("NEGATIVE_INFINITY", f64::NEG_INFINITY), ("NaN", f64::NAN)] {
        vm.define(number_id, n, Value::Num(v));
    }
    def(vm, number_id, "isInteger", |_vm, _t, a| Ok(Value::Bool(matches!(arg(a, 0), Value::Num(n) if n.is_finite() && n.fract() == 0.0))));
    def(vm, number_id, "isFinite", |_vm, _t, a| Ok(Value::Bool(matches!(arg(a, 0), Value::Num(n) if n.is_finite()))));
    def(vm, number_id, "isNaN", |_vm, _t, a| Ok(Value::Bool(matches!(arg(a, 0), Value::Num(n) if n.is_nan()))));
    def(vm, np, "toString", |vm, this, a| {
        let n = vm.to_number(this);
        let radix = int_arg(vm, a, 0, 10.0) as u32;
        if radix == 10 || !(2..=36).contains(&radix) || !n.is_finite() {
            return Ok(vm.new_string(num_to_string(n)));
        }
        let neg = n < 0.0;
        let mut i = n.abs().trunc() as u64;
        let mut digits = Vec::new();
        loop {
            digits.push(std::char::from_digit((i % radix as u64) as u32, radix).unwrap_or('0'));
            i /= radix as u64;
            if i == 0 {
                break;
            }
        }
        if neg {
            digits.push('-');
        }
        Ok(vm.new_string(digits.into_iter().rev().collect()))
    });
    def(vm, np, "toFixed", |vm, this, a| {
        let n = vm.to_number(this);
        let d = int_arg(vm, a, 0, 0.0).clamp(0.0, 100.0) as usize;
        Ok(vm.new_string(format!("{n:.d$}")))
    });
    def(vm, np, "valueOf", |_vm, this, _a| Ok(this));
    let boolean = vm.native(|vm, _t, a| Ok(Value::Bool(vm.truthy(arg(a, 0)))));
    let Value::Obj(boolean_id) = boolean else { unreachable!() };
    vm.put(boolean_id, pk, Value::Obj(bp), false);
    vm.put(bp, ck, boolean, false);
    vm.define(g, "Boolean", boolean);
    def(vm, bp, "toString", |vm, this, _a| Ok(vm.new_string(vm.display(this))));
    def(vm, g, "isNaN", |vm, _t, a| Ok(Value::Bool(vm.to_number(arg(a, 0)).is_nan())));
    def(vm, g, "isFinite", |vm, _t, a| Ok(Value::Bool(vm.to_number(arg(a, 0)).is_finite())));
    def(vm, g, "parseFloat", |vm, _t, a| {
        let s = vm.display(arg(a, 0));
        let t = s.trim_start();
        let mut end = 0;
        let mut seen_dot = false;
        let mut seen_e = false;
        let b = t.as_bytes();
        while end < b.len() {
            let c = b[end];
            let ok = c.is_ascii_digit()
                || (c == b'.' && !seen_dot && !seen_e)
                || ((c == b'-' || c == b'+') && (end == 0 || matches!(b[end - 1], b'e' | b'E')))
                || ((c == b'e' || c == b'E') && !seen_e && end > 0);
            if !ok {
                break;
            }
            seen_dot |= c == b'.';
            seen_e |= c == b'e' || c == b'E';
            end += 1;
        }
        let mut cand = &t[..end];
        while !cand.is_empty() && cand.parse::<f64>().is_err() {
            cand = &cand[..cand.len() - 1];
        }
        Ok(Value::Num(if t.starts_with("Infinity") { f64::INFINITY } else { cand.parse().unwrap_or(f64::NAN) }))
    });
    def(vm, g, "parseInt", |vm, _t, a| {
        let s = vm.display(arg(a, 0));
        let mut t = s.trim();
        let neg = t.starts_with('-');
        t = t.trim_start_matches(['-', '+']);
        let mut radix = int_arg(vm, a, 1, 0.0) as u32;
        if (radix == 0 || radix == 16) && (t.starts_with("0x") || t.starts_with("0X")) {
            t = &t[2..];
            radix = 16;
        }
        if radix == 0 {
            radix = 10;
        }
        if !(2..=36).contains(&radix) {
            return Ok(Value::Num(f64::NAN));
        }
        let digits: String = t.chars().take_while(|c| c.is_digit(radix)).collect();
        if digits.is_empty() {
            return Ok(Value::Num(f64::NAN));
        }
        let mut v = 0f64;
        for c in digits.chars() {
            v = v * radix as f64 + c.to_digit(radix).unwrap_or(0) as f64;
        }
        Ok(Value::Num(if neg { -v } else { v }))
    });
    let pf = vm.lookup_global("parseFloat");
    vm.define(number_id, "parseFloat", pf);
    let pi = vm.lookup_global("parseInt");
    vm.define(number_id, "parseInt", pi);

    // ---- JSON ----
    let json = vm.new_object();
    def(vm, json, "stringify", |vm, _t, a| {
        let mut out = String::new();
        let indent = match arg(a, 2) {
            Value::Num(n) => " ".repeat(n.clamp(0.0, 10.0) as usize),
            Value::Str(s) => vm.str(s).chars().take(10).collect(),
            _ => String::new(),
        };
        Ok(if stringify(vm, arg(a, 0), &indent, 0, &mut out, 0)? { vm.new_string(out) } else { Value::Undefined })
    });
    def(vm, json, "parse", |vm, _t, a| {
        let text = vm.display(arg(a, 0));
        let chars: Vec<char> = text.chars().collect();
        let mut p = 0;
        let v = parse_json(vm, &chars, &mut p)?;
        skip_ws(&chars, &mut p);
        if p != chars.len() {
            return Err(vm.error("SyntaxError", &format!("Unexpected token in JSON at position {p}")));
        }
        Ok(v)
    });
    vm.define(g, "JSON", Value::Obj(json));

    // ---- Date / performance ----
    let date = vm.native(|vm, _t, _a| Ok(vm.new_string(format!("{}", now_ms() as i64))));
    let Value::Obj(date_id) = date else { unreachable!() };
    def(vm, date_id, "now", |_vm, _t, _a| Ok(Value::Num(now_ms().floor())));
    vm.define(g, "Date", date);
    let perf = vm.new_object();
    def(vm, perf, "now", |_vm, _t, _a| Ok(Value::Num(now_ms())));
    vm.define(g, "performance", Value::Obj(perf));

    // ---- errors ----
    let base = vm.alloc(Object::new(Some(op), Kind::Plain));
    for name in ["Error", "TypeError", "RangeError", "ReferenceError", "SyntaxError", "EvalError", "URIError"] {
        let proto = if name == "Error" { base } else { vm.alloc(Object::new(Some(base), Kind::Plain)) };
        let ctor = match name {
            "Error" => vm.native(|vm, this, a| error_ctor(vm, "Error", this, a)),
            "TypeError" => vm.native(|vm, this, a| error_ctor(vm, "TypeError", this, a)),
            "RangeError" => vm.native(|vm, this, a| error_ctor(vm, "RangeError", this, a)),
            "ReferenceError" => vm.native(|vm, this, a| error_ctor(vm, "ReferenceError", this, a)),
            "SyntaxError" => vm.native(|vm, this, a| error_ctor(vm, "SyntaxError", this, a)),
            "EvalError" => vm.native(|vm, this, a| error_ctor(vm, "EvalError", this, a)),
            _ => vm.native(|vm, this, a| error_ctor(vm, "URIError", this, a)),
        };
        let Value::Obj(cid) = ctor else { unreachable!() };
        vm.put(cid, pk, Value::Obj(proto), false);
        vm.put(proto, ck, ctor, false);
        let nm = string(vm, name);
        let nk = vm.k_name;
        vm.put(proto, nk, nm, false);
        let empty = string(vm, "");
        let mk = vm.k_message;
        vm.put(proto, mk, empty, false);
        vm.define(g, name, ctor);
        vm.error_protos.push((match name {
            "Error" => "Error",
            "TypeError" => "TypeError",
            "RangeError" => "RangeError",
            "ReferenceError" => "ReferenceError",
            "SyntaxError" => "SyntaxError",
            "EvalError" => "EvalError",
            _ => "URIError",
        }, proto));
    }
    def(vm, base, "toString", |vm, this, _a| {
        let (nk, mk) = (vm.k_name, vm.k_message);
        let (n, m) = (vm.get_prop(this, nk)?, vm.get_prop(this, mk)?);
        let (n, m) = (vm.display(n), vm.display(m));
        Ok(vm.new_string(if m.is_empty() { n } else { format!("{n}: {m}") }))
    });
    let _ = (index_of, str_to_number);
}

fn error_ctor(vm: &mut Vm, kind: &str, this: Value, a: &[Value]) -> Res<Value> {
    let msg = match arg(a, 0) {
        Value::Undefined => None,
        v => Some(vm.display(v)),
    };
    // `Error.call(this, ...)` inside a custom error constructor fills in `this`.
    let target = match this {
        Value::Obj(id) if id != vm.global => this,
        _ => vm.make_error(kind, ""),
    };
    if let Some(m) = msg {
        let mv = vm.new_string(m.clone());
        let mk = vm.k_message;
        if let Value::Obj(id) = target {
            vm.put(id, mk, mv, false);
            let sk = vm.intern("stack");
            let st = vm.new_string(format!("{kind}: {m}"));
            vm.put(id, sk, st, false);
        }
    }
    Ok(target)
}

fn find_units(s: &[u16], t: &[u16], from: usize) -> Option<usize> {
    if t.is_empty() {
        return Some(from.min(s.len()));
    }
    if t.len() > s.len() {
        return None;
    }
    (from..=s.len() - t.len()).find(|&i| s[i..i + t.len()] == *t)
}

fn pad(vm: &mut Vm, this: Value, a: &[Value], start: bool) -> Value {
    let s = vm.display(this);
    let len = int_arg(vm, a, 0, 0.0).max(0.0) as usize;
    let fill = match arg(a, 1) {
        Value::Undefined => " ".to_string(),
        v => vm.display(v),
    };
    let have = s.encode_utf16().count();
    if len <= have || fill.is_empty() {
        return vm.new_string(s);
    }
    let padding: String = fill.chars().cycle().take(len - have).collect();
    vm.new_string(if start { format!("{padding}{s}") } else { format!("{s}{padding}") })
}

fn merge_sort(vm: &mut Vm, items: Vec<Value>, cmp: Value) -> Res<Vec<Value>> {
    if items.len() <= 1 {
        return Ok(items);
    }
    let mid = items.len() / 2;
    let right = merge_sort(vm, items[mid..].to_vec(), cmp)?;
    let left = merge_sort(vm, items[..mid].to_vec(), cmp)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        // `true` when the right element must come first.
        let right_first = match (left[i], right[j]) {
            (_, Value::Undefined) => false,
            (Value::Undefined, _) => true,
            (x, y) => {
                if vm.is_callable(cmp) {
                    let r = vm.call_value(cmp, Value::Undefined, &[x, y])?;
                    vm.to_number(r) > 0.0
                } else {
                    vm.display(x) > vm.display(y)
                }
            }
        };
        if right_first {
            out.push(right[j]);
            j += 1;
        } else {
            out.push(left[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&left[i..]);
    out.extend_from_slice(&right[j..]);
    Ok(out)
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Writes the JSON text of `v`; false when it has none (`undefined`, functions).
fn stringify(vm: &mut Vm, v: Value, indent: &str, level: usize, out: &mut String, depth: u32) -> Res<bool> {
    if depth > 100 {
        return Err(vm.type_error("Converting circular structure to JSON"));
    }
    match v {
        Value::Undefined => return Ok(false),
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(&if n.is_finite() { num_to_string(n) } else { "null".into() }),
        Value::Str(s) => quote(&vm.str(s).to_string(), out),
        Value::Obj(id) => {
            if vm.is_callable(v) {
                return Ok(false);
            }
            let nl = |out: &mut String, lvl: usize| {
                if !indent.is_empty() {
                    out.push('\n');
                    out.push_str(&indent.repeat(lvl));
                }
            };
            if let Kind::Array(items) = &vm.objs[id.0 as usize].kind {
                let items = items.clone();
                out.push('[');
                for (i, x) in items.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    nl(out, level + 1);
                    if !stringify(vm, x, indent, level + 1, out, depth + 1)? {
                        out.push_str("null");
                    }
                }
                if !out.ends_with('[') {
                    nl(out, level);
                }
                out.push(']');
            } else {
                let keys = own_keys(vm, v, true);
                out.push('{');
                let mut first = true;
                for k in keys {
                    let val = vm.get_prop(v, k)?;
                    let mut piece = String::new();
                    if !stringify(vm, val, indent, level + 1, &mut piece, depth + 1)? {
                        continue;
                    }
                    if !first {
                        out.push(',');
                    }
                    first = false;
                    nl(out, level + 1);
                    quote(&vm.str(k).to_string(), out);
                    out.push(':');
                    if !indent.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&piece);
                }
                if !first {
                    nl(out, level);
                }
                out.push('}');
            }
        }
    }
    Ok(true)
}

fn skip_ws(c: &[char], p: &mut usize) {
    while *p < c.len() && c[*p].is_whitespace() {
        *p += 1;
    }
}

fn parse_json(vm: &mut Vm, c: &[char], p: &mut usize) -> Res<Value> {
    skip_ws(c, p);
    let bad = |vm: &mut Vm, p: usize| vm.error("SyntaxError", &format!("Unexpected token in JSON at position {p}"));
    let Some(&ch) = c.get(*p) else { return Err(vm.error("SyntaxError", "Unexpected end of JSON input")) };
    match ch {
        '{' => {
            *p += 1;
            let o = vm.new_object();
            skip_ws(c, p);
            if c.get(*p) == Some(&'}') {
                *p += 1;
                return Ok(Value::Obj(o));
            }
            loop {
                skip_ws(c, p);
                if c.get(*p) != Some(&'"') {
                    return Err(bad(vm, *p));
                }
                let k = parse_json_string(vm, c, p)?;
                skip_ws(c, p);
                if c.get(*p) != Some(&':') {
                    return Err(bad(vm, *p));
                }
                *p += 1;
                let v = parse_json(vm, c, p)?;
                let key = vm.intern(&k);
                vm.put(o, key, v, true);
                skip_ws(c, p);
                match c.get(*p) {
                    Some(',') => *p += 1,
                    Some('}') => {
                        *p += 1;
                        return Ok(Value::Obj(o));
                    }
                    _ => return Err(bad(vm, *p)),
                }
            }
        }
        '[' => {
            *p += 1;
            let mut items = Vec::new();
            skip_ws(c, p);
            if c.get(*p) == Some(&']') {
                *p += 1;
                return Ok(Value::Obj(vm.new_array(items)));
            }
            loop {
                items.push(parse_json(vm, c, p)?);
                skip_ws(c, p);
                match c.get(*p) {
                    Some(',') => *p += 1,
                    Some(']') => {
                        *p += 1;
                        return Ok(Value::Obj(vm.new_array(items)));
                    }
                    _ => return Err(bad(vm, *p)),
                }
            }
        }
        '"' => {
            let s = parse_json_string(vm, c, p)?;
            Ok(vm.new_string(s))
        }
        't' | 'f' | 'n' => {
            for (word, v) in [("true", Value::Bool(true)), ("false", Value::Bool(false)), ("null", Value::Null)] {
                if c[*p..].starts_with(&word.chars().collect::<Vec<_>>()) {
                    *p += word.len();
                    return Ok(v);
                }
            }
            Err(bad(vm, *p))
        }
        _ => {
            let start = *p;
            while *p < c.len() && matches!(c[*p], '0'..='9' | '-' | '+' | '.' | 'e' | 'E') {
                *p += 1;
            }
            let t: String = c[start..*p].iter().collect();
            match t.parse::<f64>() {
                Ok(n) if !t.is_empty() => Ok(Value::Num(n)),
                _ => Err(bad(vm, start)),
            }
        }
    }
}

fn parse_json_string(vm: &mut Vm, c: &[char], p: &mut usize) -> Res<String> {
    *p += 1;
    let mut s = String::new();
    loop {
        let Some(&ch) = c.get(*p) else { return Err(vm.error("SyntaxError", "Unterminated string in JSON")) };
        *p += 1;
        match ch {
            '"' => return Ok(s),
            '\\' => {
                let Some(&e) = c.get(*p) else { return Err(vm.error("SyntaxError", "Bad escape in JSON")) };
                *p += 1;
                match e {
                    'n' => s.push('\n'),
                    't' => s.push('\t'),
                    'r' => s.push('\r'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'u' => {
                        let hex: String = c.get(*p..*p + 4).unwrap_or(&[]).iter().collect();
                        *p += 4;
                        let mut code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                        // A surrogate pair is two escapes.
                        if (0xD800..0xDC00).contains(&code) && c.get(*p) == Some(&'\\') && c.get(*p + 1) == Some(&'u') {
                            let lo: String = c.get(*p + 2..*p + 6).unwrap_or(&[]).iter().collect();
                            if let Ok(l) = u32::from_str_radix(&lo, 16) {
                                if (0xDC00..0xE000).contains(&l) {
                                    code = 0x10000 + ((code - 0xD800) << 10) + (l - 0xDC00);
                                    *p += 6;
                                }
                            }
                        }
                        s.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    other => s.push(other),
                }
            }
            ch => s.push(ch),
        }
    }
}

//! The interpreter: arenas for strings and objects, the stack machine, exceptions and property access.

use std::cell::RefCell;
use std::collections::HashMap as StdHashMap;

/// A fast, non-cryptographic hasher for the engine's own keys (string and property handles, interned text).
#[derive(Default, Clone, Copy)]
pub struct FxHasher(u64);

impl std::hash::Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            h = (h.rotate_left(5) ^ u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        for &b in chunks.remainder() {
            h = (h.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u8(&mut self, n: u8) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_usize(&mut self, n: usize) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub(crate) type HashMap<K, V> = StdHashMap<K, V, std::hash::BuildHasherDefault<FxHasher>>;
/// The fast hash map and set of the engine (and of its host): integer and short-string keys, no DoS concern.
pub type FxMap<K, V> = HashMap<K, V>;
pub type FxSet<K> = std::collections::HashSet<K, std::hash::BuildHasherDefault<FxHasher>>;
use std::rc::Rc;

use crate::compile::{FuncProto, Op};
use crate::value::{ObjId, StrId, Value};

/// A JavaScript exception in flight: the thrown value.
#[derive(Clone, Copy, Debug)]
pub struct Throw(pub Value);

pub type Res<T> = Result<T, Throw>;
pub type NativeFn = fn(&mut Vm, Value, &[Value]) -> Res<Value>;

/// The variables of one running function (its locals, including `this`), and the environment it was created in.
pub(crate) struct Env {
    slots: RefCell<Vec<Value>>,
    parent: Option<Rc<Env>>,
    /// Survived a collection (generational GC): writes of objects into it must be remembered.
    old: std::cell::Cell<bool>,
    /// Already in `Vm::dirty_envs`.
    dirty: std::cell::Cell<bool>,
}

impl Env {
    /// Where the slots of the environment `depth` levels up start (0: this one). For native code; the vector is never
    /// resized while the function runs.
    pub(crate) fn slots_ptr_up(&self, depth: u32) -> *mut Value {
        let mut e = self;
        for _ in 0..depth {
            e = e.parent.as_deref().expect("a parent environment");
        }
        unsafe { (*e.slots.as_ptr()).as_mut_ptr() }
    }

    fn new(slots: Vec<Value>, parent: Option<Rc<Env>>) -> Env {
        Env { slots: RefCell::new(slots), parent, old: std::cell::Cell::new(false), dirty: std::cell::Cell::new(false) }
    }
}

pub(crate) struct Closure {
    pub func: usize,
    env: Rc<Env>,
}

/// A regular expression that is compiled when first used if its pattern is big (the HTML-entity regexps of page
/// libraries take ~90 ms to compile and are often never run); small ones are compiled when created, so a syntax error
/// still surfaces at the literal.
pub(crate) struct LazyRegex {
    pub pattern: String,
    pub flags: String,
    pub cell: std::cell::OnceCell<Option<Rc<regress::Regex>>>,
}

impl LazyRegex {
    pub(crate) fn get(&self) -> Option<Rc<regress::Regex>> {
        self.cell.get_or_init(|| regress::Regex::with_flags(&self.pattern, self.flags.as_str()).ok().map(Rc::new)).clone()
    }
}

pub(crate) enum Kind {
    Plain,
    Array(Vec<Value>),
    Func(Closure),
    Native(NativeFn),
    Bound { target: Value, this: Value, args: Vec<Value> },
    RegExp(Rc<LazyRegex>),
    /// An object of the embedder (a DOM node): the payload is the embedder's own handle.
    Host(u32),
}

pub(crate) fn acc_val(x: u32) -> Value {
    if x == u32::MAX { Value::Undefined } else { Value::Obj(ObjId(x)) }
}

pub(crate) fn acc_id(v: Value) -> u32 {
    match v {
        Value::Obj(o) => o.0,
        _ => u32::MAX,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PropVal {
    Data(Value),
    /// Getter and setter as object ids (`u32::MAX`: none), so a property stays small.
    Accessor { get: u32, set: u32 },
}

#[derive(Clone, Copy)]
pub(crate) struct Prop {
    pub key: StrId,
    pub val: PropVal,
    pub enumerable: bool,
}

/// Shape of an object: the ordered list of its property names, as a number. Objects that got the same names in
/// the same order share a shape, so "this site always sees shape 7" means "the key is at the same position".
/// The tree of shapes is global (per thread); `SHAPE_DICT` marks objects that are not tracked (many properties,
/// or a property was deleted): no cache ever matches it.
pub(crate) const SHAPE_DICT: u32 = u32::MAX;
/// Objects with more properties than this are not tracked.
const SHAPE_MAX_PROPS: usize = 32;

struct ShapeTable {
    next: u32,
    trans: HashMap<(u32, u32), u32>,
}

thread_local! {
    static SHAPES: RefCell<ShapeTable> = RefCell::new(ShapeTable { next: 1, trans: HashMap::default() });
    /// Direct-mapped front of `trans`: repeated creation of equal objects hits this.
    static SHAPE_FRONT: [std::cell::Cell<(u32, u32, u32)>; 128] = [const { std::cell::Cell::new((u32::MAX, 0, 0)) }; 128];
}

/// The shape after adding the property `k` to an object of shape `s`.
fn shape_add(s: u32, k: StrId) -> u32 {
    if s == SHAPE_DICT {
        return SHAPE_DICT;
    }
    let slot = (s.wrapping_mul(31).wrapping_add(k.0) & 127) as usize;
    let hit = SHAPE_FRONT.with(|f| {
        let e = f[slot].get();
        if e.0 == s && e.1 == k.0 { Some(e.2) } else { None }
    });
    if let Some(n) = hit {
        return n;
    }
    let n = SHAPES.with(|t| {
        let mut t = t.borrow_mut();
        match t.trans.get(&(s, k.0)) {
            Some(&n) => n,
            None => {
                let n = t.next;
                t.next += 1;
                t.trans.insert((s, k.0), n);
                n
            }
        }
    });
    SHAPE_FRONT.with(|f| f[slot].set((s, k.0, n)));
    n
}

pub(crate) struct Object {
    pub proto: Option<ObjId>,
    pub props: Vec<Prop>,
    /// See [`SHAPE_DICT`]: the names in `props`, in order (values and flags are not part of it).
    pub shape: u32,
    /// Key -> position in `props`, built once an object has many properties.
    index: Option<Box<HashMap<StrId, u32>>>,
    pub kind: Kind,
}

impl Object {
    pub(crate) fn new(proto: Option<ObjId>, kind: Kind) -> Object {
        Object { proto, props: Vec::new(), shape: 0, index: None, kind }
    }

    pub(crate) fn find(&self, k: StrId) -> Option<usize> {
        match &self.index {
            Some(ix) => ix.get(&k).map(|&i| i as usize),
            None => self.props.iter().position(|p| p.key == k),
        }
    }

    pub(crate) fn push(&mut self, p: Prop) {
        self.props.push(p);
        let n = self.props.len();
        self.shape = if n > SHAPE_MAX_PROPS { SHAPE_DICT } else { shape_add(self.shape, p.key) };
        match &mut self.index {
            Some(ix) => {
                ix.insert(p.key, n as u32 - 1);
            }
            None if n > 12 => {
                self.index = Some(Box::new(self.props.iter().enumerate().map(|(i, p)| (p.key, i as u32)).collect()));
            }
            None => {}
        }
    }

    pub(crate) fn remove(&mut self, i: usize) {
        self.shape = SHAPE_DICT;
        self.props.remove(i);
        self.index = None;
        if self.props.len() > 12 {
            self.index = Some(Box::new(self.props.iter().enumerate().map(|(i, p)| (p.key, i as u32)).collect()));
        }
    }
}

struct Frame {
    func: Rc<FuncProto>,
    pc: usize,
    env: Rc<Env>,
    /// Where the callee sat on the stack: the result goes there.
    base: usize,
    /// For `new`: the object under construction.
    construct: Option<Value>,
    /// Active `try` handlers: (catch position, stack height).
    handlers: Vec<(usize, usize)>,
}

const MAX_FRAMES: usize = 9000;
/// Native code calling native code this deep, then the interpreter takes over (the native stack is limited).
const JIT_MAX_DEPTH: u32 = 48;

// ---- sampling profiler (NEXUS_VM_PROF=1): a thread reads what the interpreter is running ----
static PROF_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROF_FN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Native function name by address, and (calls, nanoseconds, nanoseconds spent in nested calls) per address.
static NATIVE_NAMES: std::sync::Mutex<Option<HashMap<usize, String>>> = std::sync::Mutex::new(None);
static NATIVE_STATS: std::sync::Mutex<Option<HashMap<usize, (u64, u64)>>> = std::sync::Mutex::new(None);
static PROF_OPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Name and size of every function the profiler may have sampled (the records themselves can be freed: lazy stubs, dead VMs).
static PROF_NAMES: std::sync::Mutex<Option<HashMap<usize, (String, usize)>>> = std::sync::Mutex::new(None);
static PROF_OP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn start_profiler() {
    use std::sync::atomic::Ordering::Relaxed;
    if PROF_ON.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let mut by_fn: StdHashMap<usize, u32> = StdHashMap::new();
        let mut by_op: StdHashMap<String, u32> = StdHashMap::new();
        let mut total = 0u32;
        let mut last = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_micros(300));
            let (f, o) = (PROF_FN.load(Relaxed), PROF_OP.load(Relaxed));
            if f != 0 && PROF_ON.load(Relaxed) {
                *by_fn.entry(f).or_default() += 1;
                // The function and position are read apart; a mismatch only blurs one sample.
                let known = PROF_NAMES.lock().ok().map_or(false, |m| m.as_ref().map_or(false, |m| m.contains_key(&f)));
                let fp = unsafe { &*(f as *const FuncProto) };
                if let Some(op) = if known { fp.code.get(o) } else { None } {
                    let d = format!("{op:?}");
                    *by_op.entry(d.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()).or_default() += 1;
                }
                total += 1;
            }
            if last.elapsed().as_secs() >= 3 {
                last = std::time::Instant::now();
                let mut v: Vec<_> = by_fn.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1));
                eprintln!("prof: {total} samples, {} M ops; top functions:", PROF_OPS.load(Relaxed) / 1_000_000);
                for (f, n) in v.iter().take(18) {
                    let (name, len) = PROF_NAMES.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(*f).cloned())).unwrap_or_default();
                    eprintln!("prof: {:5.1}%  {:?} ({} ops)", **n as f64 * 100.0 / total as f64, name, len);
                }
                if let (Ok(st), Ok(nm)) = (NATIVE_STATS.lock(), NATIVE_NAMES.lock()) {
                    if let (Some(st), Some(nm)) = (st.as_ref(), nm.as_ref()) {
                        let mut v: Vec<_> = st.iter().collect();
                        v.sort_by(|a, b| b.1.1.cmp(&a.1.1));
                        let line: Vec<String> = v.iter().take(30).map(|(f, (n, ns))| format!("{} {}x {:.0}ms", nm.get(f).map_or("?", |s| s.as_str()), n, *ns as f64 / 1e6)).collect();
                        eprintln!("prof: natives (inclusive): {}", line.join(", "));
                    }
                }
                let mut o: Vec<_> = by_op.iter().collect();
                o.sort_by(|a, b| b.1.cmp(a.1));
                eprintln!("prof: top ops: {}", o.iter().take(12).map(|(i, n)| format!("{} {:.1}%", i, **n as f64 * 100.0 / total as f64)).collect::<Vec<_>>().join(", "));
            }
        }
    });
}
const MAX_NATIVE_DEPTH: u32 = 160;


/// A growable byte buffer shared by strings that are prefixes of one another. Appending to the longest of them writes
/// into spare capacity in place (existing prefixes never change or move), so `s += x` loops stay linear.
struct Buf {
    ptr: *mut u8,
    cap: usize,
    used: std::cell::Cell<usize>,
}

impl Buf {
    fn with_capacity(cap: usize) -> Rc<Buf> {
        let b: Box<[u8]> = vec![0u8; cap].into_boxed_slice();
        let ptr = Box::into_raw(b) as *mut u8;
        Rc::new(Buf { ptr, cap, used: std::cell::Cell::new(0) })
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        // SAFETY: `ptr`/`cap` came from `Box::into_raw` of a boxed slice of exactly this length.
        unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(self.ptr, self.cap))) }
    }
}

/// The text of one string value: its own allocation, or the first `len` bytes of a shared [`Buf`].
#[derive(Clone)]
pub(crate) enum VStr {
    Own(Rc<str>),
    View { buf: Rc<Buf>, len: usize },
}

impl std::ops::Deref for VStr {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            VStr::Own(r) => r,
            // SAFETY: the first `len` bytes were written from valid UTF-8 and are never modified afterwards.
            VStr::View { buf, len } => unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(buf.ptr, *len)) },
        }
    }
}

/// Flags of an arena slot (generational collector).
const OLD: u8 = 1;
/// An old object that was handed out mutably since the last collection: it may now point to young objects.
const DIRTY: u8 = 2;
const MARK: u8 = 4;

/// The object arena. Reading is plain indexing; every `&mut` access to an *old* object is a write barrier: the object
/// is remembered, so a young collection finds the references it holds to young objects.
pub(crate) struct Heap {
    items: Vec<Object>,
    flags: Vec<u8>,
    /// Old objects handed out mutably since the last collection.
    remembered: Vec<u32>,
    /// Slots allocated since the last collection.
    young: Vec<u32>,
}

impl Heap {
    fn new() -> Heap {
        Heap { items: Vec::new(), flags: Vec::new(), remembered: Vec::new(), young: Vec::new() }
    }

    fn push(&mut self, o: Object) -> usize {
        self.items.push(o);
        self.flags.push(0);
        self.young.push(self.items.len() as u32 - 1);
        self.items.len() - 1
    }

    /// Puts a new object into a slot the collector freed.
    fn reuse(&mut self, i: usize, o: Object) {
        self.items[i] = o;
        self.flags[i] = 0;
        self.young.push(i as u32);
    }
}

impl std::ops::Deref for Heap {
    type Target = [Object];
    fn deref(&self) -> &[Object] {
        &self.items
    }
}

impl std::ops::Index<usize> for Heap {
    type Output = Object;
    #[inline]
    fn index(&self, i: usize) -> &Object {
        &self.items[i]
    }
}

impl std::ops::IndexMut<usize> for Heap {
    #[inline]
    fn index_mut(&mut self, i: usize) -> &mut Object {
        let f = &mut self.flags[i];
        if *f & (OLD | DIRTY) == OLD {
            *f |= DIRTY;
            self.remembered.push(i as u32);
        }
        &mut self.items[i]
    }
}

/// Marking state of one collection. `of` / `sf` are the flags of the objects and strings (`MARK` is set on what is
/// reachable). A young collection (`minor`) treats old objects and strings as already live and does not look into
/// them; a full one traces everything.
struct Gc {
    of: Vec<u8>,
    sf: Vec<u8>,
    work: Vec<u32>,
    minor: bool,
    envs: FxSet<*const Env>,
}

impl Gc {
    #[inline]
    fn value(&mut self, v: Value) {
        match v {
            Value::Obj(o) => {
                let f = &mut self.of[o.0 as usize];
                let skip = if self.minor { OLD | MARK } else { MARK };
                if *f & skip == 0 {
                    *f |= MARK;
                    self.work.push(o.0);
                }
            }
            Value::Str(s) => self.string(s),
            _ => {}
        }
    }

    #[inline]
    fn string(&mut self, s: StrId) {
        let f = &mut self.sf[s.0 as usize];
        if !(self.minor && *f & OLD != 0) {
            *f |= MARK;
        }
    }

    fn env(&mut self, env: &Rc<Env>) {
        let mut cur = Some(env.clone());
        while let Some(e) = cur {
            if self.minor {
                // An old environment was traced when it was promoted; what it gained since is in `dirty_envs`.
                if e.old.get() {
                    break;
                }
            } else if !self.envs.insert(Rc::as_ptr(&e)) {
                break;
            }
            e.old.set(true);
            e.dirty.set(false);
            for v in e.slots.borrow().iter() {
                self.value(*v);
            }
            cur = e.parent.clone();
        }
    }

    /// Traces from the objects on the work list.
    fn run(&mut self, objs: &Heap) {
        while let Some(i) = self.work.pop() {
            let o = &objs[i as usize];
            if let Some(p) = o.proto {
                self.value(Value::Obj(p));
            }
            for p in &o.props {
                self.string(p.key);
                match p.val {
                    PropVal::Data(v) => self.value(v),
                    PropVal::Accessor { get, set } => {
                        self.value(acc_val(get));
                        self.value(acc_val(set));
                    }
                }
            }
            match &o.kind {
                Kind::Array(items) => {
                    for v in items {
                        self.value(*v);
                    }
                }
                Kind::Func(c) => self.env(&c.env),
                Kind::Bound { target, this, args } => {
                    self.value(*target);
                    self.value(*this);
                    for v in args {
                        self.value(*v);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Vm {
    /// Live objects by kind, for `NEXUS_VM_GCLOG`: `(plain, arrays, functions, props, array slots)`.
    pub fn census(&self) -> (usize, usize, usize, usize, usize) {
        let free: FxSet<u32> = self.free_objs.iter().copied().collect();
        let (mut pl, mut ar, mut fu, mut pr, mut sl) = (0, 0, 0, 0, 0);
        for (i, o) in self.objs.iter().enumerate() {
            if free.contains(&(i as u32)) {
                continue;
            }
            pr += o.props.len();
            match &o.kind {
                Kind::Plain => pl += 1,
                Kind::Array(a) => {
                    ar += 1;
                    sl += a.len();
                }
                Kind::Func(_) => fu += 1,
                _ => {}
            }
        }
        (pl, ar, fu, pr, sl)
    }

    /// Switches the inline caches for property reads and writes on or off (see `NEXUS_IC`).
    pub fn set_inline_caches(&mut self, on: bool) {
        self.ic_on = on;
    }

    pub fn live_objects(&self) -> usize {
        self.objs.len() - self.free_objs.len()
    }

    /// Objects that survived a collection and are still live.
    fn old_live(&self) -> usize {
        self.live_objects().saturating_sub(self.objs.young.len())
    }

    /// Whether enough objects piled up since the last collection that the host should call [`Vm::collect`]: many
    /// new ones (a young collection is due) or many old ones (a full one).
    pub fn gc_wanted(&self) -> bool {
        if !self.gen_gc {
            return self.live_objects() > self.gc_threshold;
        }
        // A raised floor for the loading time (`set_loading_gc_floor`) puts young collections off as well.
        let patient = self.loading_gc_floor > GC_FLOOR && self.born.elapsed() < LOADING;
        (!patient && (self.objs.young.len() > self.young_limit || self.young_strs.len() > self.young_limit * 2)) || self.old_live() > self.gc_threshold
    }

    /// Remembers that the old environment `env` now holds `v` (a young object or string may be among them).
    #[cold]
    fn env_written(&mut self, env: &Rc<Env>, v: Value) {
        if matches!(v, Value::Obj(_) | Value::Str(_)) && !env.dirty.get() {
            env.dirty.set(true);
            self.dirty_envs.push(env.clone());
        }
    }

    /// Frees the objects and strings no longer reachable from the global object, the built-in prototypes and `roots`
    /// (values the embedder keeps). Only call it while no script runs: no native function may hold values then.
    /// A young collection (only what was made since the last collection) when that suffices, else a full one.
    /// Returns `(objects freed, strings freed)`.
    pub fn collect(&mut self, roots: &[Value]) -> (usize, usize) {
        if self.gen_gc && self.old_live() <= self.gc_threshold {
            self.collect_young(roots)
        } else {
            self.collect_full(roots)
        }
    }

    fn start_objects(&self) -> Vec<ObjId> {
        let mut start: Vec<ObjId> = vec![self.global, self.object_proto, self.array_proto, self.function_proto, self.string_proto, self.number_proto, self.boolean_proto, self.regexp_proto];
        start.extend(self.error_protos.iter().map(|(_, o)| *o));
        start
    }

    /// Full mark and sweep: everything is traced; the survivors become old.
    pub fn collect_full(&mut self, roots: &[Value]) -> (usize, usize) {
        let t0 = std::time::Instant::now();
        let mut g = Gc { of: vec![0; self.objs.len()], sf: vec![0; self.strs.len()], work: Vec::new(), minor: false, envs: Default::default() };
        for o in self.start_objects() {
            g.value(Value::Obj(o));
        }
        for r in roots {
            g.value(*r);
        }
        g.run(&self.objs);
        let Gc { of, sf, .. } = g;
        self.free_objs.clear();
        let (mut fo, mut fs) = (0, 0);
        for i in 0..self.objs.len() {
            if of[i] & MARK == 0 {
                if !matches!(self.objs[i].kind, Kind::Plain) || !self.objs[i].props.is_empty() || self.objs[i].proto.is_some() {
                    fo += 1;
                }
                self.objs.items[i] = Object::new(None, Kind::Plain);
                self.objs.flags[i] = 0;
                self.free_objs.push(i as u32);
            } else {
                self.objs.flags[i] = OLD;
            }
        }
        self.free_strs.clear();
        for i in 0..self.strs.len() {
            // Interned strings (their own canonical form) are referenced by compiled code and stay.
            if sf[i] & MARK == 0 && self.canon[i] != i as u32 {
                if !self.strs[i].is_empty() {
                    fs += 1;
                    self.strs[i] = VStr::Own(self.empty_str.clone());
                }
                self.canon[i] = u32::MAX;
                self.sflags[i] = 0;
                self.free_strs.push(i as u32);
            } else {
                self.sflags[i] = OLD;
            }
        }
        self.objs.young.clear();
        self.objs.remembered.clear();
        self.young_strs.clear();
        self.dirty_envs.clear();
        // Free the objects the freed environments held, then compact the pool of spare environments.
        self.env_pool.clear();
        let live = self.objs.len() - self.free_objs.len();
        let floor = if self.born.elapsed() < LOADING { self.loading_gc_floor } else { GC_FLOOR };
        self.gc_threshold = (live * 2).max(floor);
        self.gc_stats.majors += 1;
        self.gc_stats.major_us += t0.elapsed().as_micros() as u64;
        (fo, fs)
    }

    /// Young collection: traces only what was made since the last collection, starting from the roots, the old
    /// objects and environments written since then (the write barrier), and frees what they do not reach. Every
    /// survivor becomes old.
    pub fn collect_young(&mut self, roots: &[Value]) -> (usize, usize) {
        let t0 = std::time::Instant::now();
        let mut g = Gc { of: std::mem::take(&mut self.objs.flags), sf: std::mem::take(&mut self.sflags), work: Vec::new(), minor: true, envs: Default::default() };
        for o in self.start_objects() {
            g.value(Value::Obj(o));
        }
        for r in roots {
            g.value(*r);
        }
        // Old objects that were written to since the last collection are scanned, but not marked.
        g.work.extend(self.objs.remembered.iter().copied());
        for e in self.dirty_envs.drain(..) {
            e.dirty.set(false);
            for v in e.slots.borrow().iter() {
                g.value(*v);
            }
        }
        g.run(&self.objs);
        let Gc { mut of, mut sf, .. } = g;
        if self.verify_gc {
            // Everything reachable from the roots must be old or marked now.
            let mut full = Gc { of: vec![0; of.len()], sf: vec![0; sf.len()], work: Vec::new(), minor: false, envs: Default::default() };
            for o in self.start_objects() {
                full.value(Value::Obj(o));
            }
            for r in roots {
                full.value(*r);
            }
            full.run(&self.objs);
            for i in 0..of.len() {
                if full.of[i] & MARK != 0 && of[i] & (OLD | MARK) == 0 {
                    panic!("young GC would free live object {i} (kind {})", match &self.objs[i].kind { Kind::Plain => "plain", Kind::Array(_) => "array", Kind::Func(_) => "function", Kind::Native(_) => "native", Kind::Bound { .. } => "bound", Kind::RegExp(_) => "regexp", Kind::Host(_) => "host" });
                }
            }
            for i in 0..sf.len() {
                if full.sf[i] & MARK != 0 && sf[i] & (OLD | MARK) == 0 {
                    panic!("young GC would free live string {i}: {:?}", &self.strs[i][..self.strs[i].len().min(60)]);
                }
            }
        }
        let (mut fo, mut fs) = (0, 0);
        for &i in &self.objs.young {
            let i = i as usize;
            if of[i] & MARK != 0 {
                of[i] = OLD;
            } else {
                if !matches!(self.objs.items[i].kind, Kind::Plain) || !self.objs.items[i].props.is_empty() || self.objs.items[i].proto.is_some() {
                    fo += 1;
                }
                self.objs.items[i] = Object::new(None, Kind::Plain);
                of[i] = 0;
                self.free_objs.push(i as u32);
            }
        }
        for &i in &self.objs.remembered {
            of[i as usize] &= !DIRTY;
        }
        for &i in &self.young_strs {
            let i = i as usize;
            if sf[i] & MARK != 0 {
                sf[i] = OLD;
            } else {
                if !self.strs[i].is_empty() {
                    fs += 1;
                    self.strs[i] = VStr::Own(self.empty_str.clone());
                }
                self.canon[i] = u32::MAX;
                sf[i] = 0;
                self.free_strs.push(i as u32);
            }
        }
        self.objs.flags = of;
        self.sflags = sf;
        self.objs.young.clear();
        self.objs.remembered.clear();
        self.young_strs.clear();
        self.env_pool.clear();
        self.gc_stats.minors += 1;
        self.gc_stats.minor_us += t0.elapsed().as_micros() as u64;
        (fo, fs)
    }
}

/// What one property op site has seen: objects of shape `shape` have the key at `idx` of their own properties, or
/// (`proto`) have no such key and their prototype, of shape `hshape`, has it at `idx`. `misses` counts refills: a
/// site that keeps changing is given up on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ic {
    pub shape: u32,
    pub hshape: u32,
    pub idx: u16,
    pub proto: bool,
    pub misses: u8,
}

/// An empty cache must match no object: not `SHAPE_DICT` (untracked objects have that), and no shape is ever numbered this high.
pub(crate) const IC_EMPTY: Ic = Ic { shape: SHAPE_DICT - 1, hshape: 0, idx: 0, proto: false, misses: 0 };

fn ic_table(n: usize) -> Box<[std::cell::Cell<Ic>]> {
    (0..n).map(|_| std::cell::Cell::new(IC_EMPTY)).collect()
}

impl Vm {
    /// A cached read: the data property of `id` (or of its prototype) as seen before, if the shapes still match.
    /// Never `length` / `prototype` / indexes (arrays and functions make those up), so a hit is exactly what `lookup`
    /// would find.
    #[inline]
    fn ic_get(&self, ic: &std::cell::Cell<Ic>, id: ObjId) -> Option<Value> {
        let h = ic.get();
        let obj = &self.objs[id.0 as usize];
        if obj.shape != h.shape {
            return None;
        }
        let holder = if h.proto {
            let hp = &self.objs[obj.proto?.0 as usize];
            if hp.shape != h.hshape {
                return None;
            }
            hp
        } else {
            obj
        };
        match holder.props.get(h.idx as usize) {
            Some(Prop { val: PropVal::Data(v), .. }) => Some(*v),
            _ => None,
        }
    }

    fn ic_key_ok(&self, k: StrId) -> bool {
        k != self.k_length && k != self.k_prototype && index_of(self.str(k)).is_none()
    }

    #[cold]
    fn ic_fill_get(&self, ic: &std::cell::Cell<Ic>, id: ObjId, k: StrId) {
        let mut h = ic.get();
        if h.misses >= 8 || !self.ic_key_ok(k) {
            return;
        }
        let data_at = |o: &Object| o.find(k).filter(|&i| i < 256 && matches!(o.props[i].val, PropVal::Data(_)));
        let obj = &self.objs[id.0 as usize];
        if obj.shape == SHAPE_DICT {
            return;
        }
        match obj.find(k) {
            Some(_) => {
                if let Some(i) = data_at(obj) {
                    h = Ic { shape: obj.shape, hshape: 0, idx: i as u16, proto: false, misses: h.misses.saturating_add(1) };
                }
            }
            None => {
                if let Some(p) = obj.proto {
                    let po = &self.objs[p.0 as usize];
                    if po.shape != SHAPE_DICT {
                        if let Some(i) = data_at(po) {
                            h = Ic { shape: obj.shape, hshape: po.shape, idx: i as u16, proto: true, misses: h.misses.saturating_add(1) };
                        }
                    }
                }
            }
        }
        ic.set(h);
    }

    /// A cached write to an existing own data property.
    #[inline]
    fn ic_set(&mut self, ic: &std::cell::Cell<Ic>, id: ObjId, v: Value) -> bool {
        let h = ic.get();
        if h.proto {
            return false;
        }
        let obj = &mut self.objs[id.0 as usize];
        if obj.shape != h.shape {
            return false;
        }
        match obj.props.get_mut(h.idx as usize) {
            Some(p) if matches!(p.val, PropVal::Data(_)) => {
                p.val = PropVal::Data(v);
                true
            }
            _ => false,
        }
    }

    #[cold]
    fn ic_fill_set(&self, ic: &std::cell::Cell<Ic>, id: ObjId, k: StrId) {
        let h = ic.get();
        if h.misses >= 8 || !self.ic_key_ok(k) {
            return;
        }
        let obj = &self.objs[id.0 as usize];
        if obj.shape == SHAPE_DICT {
            return;
        }
        if let Some(i) = obj.find(k).filter(|&i| i < 256 && matches!(obj.props[i].val, PropVal::Data(_))) {
            ic.set(Ic { shape: obj.shape, hshape: 0, idx: i as u16, proto: false, misses: h.misses.saturating_add(1) });
        }
    }
}

/// Collections so far and what they cost.
#[derive(Debug, Clone, Copy, Default)]
pub struct GcStats {
    pub minors: u64,
    pub majors: u64,
    pub minor_us: u64,
    pub major_us: u64,
}

/// Young objects that may pile up before the host should collect at its next safe point (`NEXUS_VM_YOUNG`; strings: twice as many).
const YOUNG_OBJS: usize = 40_000;

/// Functions compiled on first call so far, and the time that took (microseconds).
pub(crate) static LAZY_COMPILED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) static LAZY_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Vm {
    strs: Vec<VStr>,
    /// Per string: is it pure ASCII (then UTF-16 index = byte index, no conversion needed).
    ascii: Vec<bool>,
    /// Per string: the interned string with the same text once known (`u32::MAX` before), so property keys hash once.
    canon: Vec<u32>,
    /// Property keys that some object defines as an accessor: assignments to other keys skip the setter search.
    accessor_keys: Vec<bool>,
    /// Environments of finished calls that nobody captured, ready for the next call (their slot vectors keep their capacity).
    env_pool: Vec<Rc<Env>>,
    /// Frame and value stacks of finished `exec1` calls, for the next one.
    exec_pool: Vec<(Vec<Frame>, Vec<Value>)>,
    /// Arena slots freed by the collector, reused by the next allocations.
    free_objs: Vec<u32>,
    free_strs: Vec<u32>,
    /// Live objects above which the host should collect at its next safe point.
    gc_threshold: usize,
    /// When the realm was made: until `LOADING` has passed, garbage collection waits longer.
    born: std::time::Instant,
    loading_gc_floor: usize,
    /// Compiled regexes by flags and pattern: a literal in a loop or a function is compiled once.
    pub(crate) regexes: HashMap<String, Rc<LazyRegex>>,
    empty_str: Rc<str>,
    /// Interned one-character ASCII strings, filled on demand.
    char_strs: Vec<Option<StrId>>,
    interned: HashMap<Rc<str>, StrId>,
    pub(crate) objs: Heap,
    /// Per string: OLD / MARK (generational collector). Interned strings are old from the start.
    sflags: Vec<u8>,
    /// Non-interned strings made since the last collection.
    young_strs: Vec<u32>,
    /// Old environments written since the last collection (they may point to young objects).
    dirty_envs: Vec<Rc<Env>>,
    /// Generational collection on (`NEXUS_VM_GEN=0` turns it off: every collection is a full one).
    gen_gc: bool,
    verify_gc: bool,
    young_limit: usize,
    /// Inline caches for property reads and writes (`NEXUS_IC=1` turns them on; they gained too little to be the default).
    ic_on: bool,
    /// Native code for hot functions (`NEXUS_JIT=1`, see `jit.rs`).
    jit_on: bool,
    jit: Option<Box<crate::jit::Engine>>,
    /// Compile on a background thread (`NEXUS_JIT_BG=0` compiles on the spot).
    jit_bg: bool,
    /// Direct-mapped cache `name -> position in the global object's properties` (checked on every use).
    gcache: Vec<(u32, u32)>,
    /// Native code that runs right now (nested): the native stack is limited.
    jit_depth: u32,
    /// Locals of native calls that need no environment object: a fixed block (never reallocated, native code holds
    /// pointers into it) and the first free slot.
    jit_stack: Vec<Value>,
    jit_sp: usize,
    /// The exception a native function reports (status 1) is kept here.
    pub(crate) jit_exc: Value,
    /// Calls before a function is compiled.
    jit_threshold: u32,
    /// Calls before a function with a loop is compiled (a loop is hot even in one call; there is no switch in a run).
    jit_loop_calls: u32,
    pub gc_stats: GcStats,
    funcs: Vec<Rc<FuncProto>>,
    pub(crate) global: ObjId,
    /// What `console.log` wrote, one entry per call.
    pub output: Vec<String>,
    /// Also print `console.log` lines to stdout.
    pub echo: bool,
    pub(crate) object_proto: ObjId,
    pub(crate) array_proto: ObjId,
    pub(crate) function_proto: ObjId,
    pub(crate) string_proto: ObjId,
    pub(crate) number_proto: ObjId,
    pub(crate) boolean_proto: ObjId,
    pub(crate) regexp_proto: ObjId,
    pub(crate) error_protos: Vec<(&'static str, ObjId)>,
    pub(crate) k_length: StrId,
    pub(crate) k_prototype: StrId,
    /// The string `Symbol.hasInstance` stands for (see `prelude.js`).
    pub(crate) k_has_instance: StrId,
    pub(crate) k_constructor: StrId,
    pub(crate) k_message: StrId,
    pub(crate) k_name: StrId,
    depth: u32,
    trace: bool,
}

impl Drop for Vm {
    fn drop(&mut self) {
        if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
            let bytes: usize = self.strs.iter().map(|s| s.len()).sum();
            let props: usize = self.objs.iter().map(|o| o.props.capacity()).sum();
            let arrays: usize = self.objs.iter().map(|o| if let Kind::Array(a) = &o.kind { a.capacity() } else { 0 }).sum();
            let mut buckets = [(0usize, 0usize); 8];
            for st in &self.strs {
                let b = match st.len() { 0..=15 => 0, 16..=63 => 1, 64..=255 => 2, 256..=1023 => 3, 1024..=4095 => 4, 4096..=16383 => 5, 16384..=65535 => 6, _ => 7 };
                buckets[b].0 += 1;
                buckets[b].1 += st.len();
            }
            eprintln!("prof: string sizes (count, KB) <16:{:?} <64:{:?} <256:{:?} <1K:{:?} <4K:{:?} <16K:{:?} <64K:{:?} more:{:?}", (buckets[0].0, buckets[0].1 / 1024), (buckets[1].0, buckets[1].1 / 1024), (buckets[2].0, buckets[2].1 / 1024), (buckets[3].0, buckets[3].1 / 1024), (buckets[4].0, buckets[4].1 / 1024), (buckets[5].0, buckets[5].1 / 1024), (buckets[6].0, buckets[6].1 / 1024), (buckets[7].0, buckets[7].1 / 1024));
            let mut big: Vec<&VStr> = self.strs.iter().filter(|s| s.len() >= 4096).collect();
            big.sort_by_key(|s| std::cmp::Reverse(s.len()));
            for st in big.iter().step_by((big.len() / 8).max(1)).take(8) {
                eprintln!("prof: big string {} B: {:?}", st.len(), st.chars().take(70).collect::<String>());
            }
            let mut seen = FxSet::default();
            let (mut own, mut bufs, mut nbufs) = (0usize, 0usize, 0usize);
            for st in &self.strs {
                match st {
                    VStr::Own(r) => own += r.len(),
                    VStr::View { buf, .. } => {
                        if seen.insert(buf.ptr as usize) {
                            bufs += buf.cap;
                            nbufs += 1;
                        }
                    }
                }
            }
            eprintln!("prof: strings own {} KB, {} shared buffers {} KB", own / 1024, nbufs, bufs / 1024);
            eprintln!("prof: heap at exit: {} objects ({} B each, {} props, {} array slots), {} strings ({} KB text)", self.objs.len(), std::mem::size_of::<Object>(), props, arrays, self.strs.len(), bytes / 1024);
        }
        // The profiler thread reads function records that die with the engine.
        PROF_FN.store(0, std::sync::atomic::Ordering::Relaxed);
    }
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
    } else if n.fract() == 0.0 && n.abs() < 9007199254740992.0 {
        // Integers are by far the most common numbers to print; this skips the exact float formatting.
        (n as i64).to_string()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

pub(crate) fn str_to_number(s: &str) -> f64 {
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

pub(crate) fn to_int32(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    (n.trunc().rem_euclid(4294967296.0) as u64 as u32) as i32
}

pub(crate) fn index_of(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_digit() || (b[0] == b'0' && b.len() > 1) || b.len() > 10 {
        return None;
    }
    s.parse().ok()
}

/// Objects that may pile up before a collection: at least this many, or as many again as survived the last one.
const GC_FLOOR: usize = 150_000;
/// While a page loads nearly everything survives, so every collection is time on the way to the content. A higher
/// floor for that time (`NEXUS_GC_FLOOR`, e.g. 1200000) trades memory for speed: on YouTube about 0.2 s sooner for
/// about 220 MB more at the peak.
const LOADING: std::time::Duration = std::time::Duration::from_secs(10);

impl Vm {
    pub fn new() -> Vm {
        if std::env::var_os("NEXUS_VM_PROF").is_some() {
            start_profiler();
        }
        let mut vm = Vm {
            strs: Vec::new(),
            ascii: Vec::new(),
            canon: Vec::new(),
            accessor_keys: Vec::new(),
            env_pool: Vec::new(),
            exec_pool: Vec::new(),
            free_objs: Vec::new(),
            free_strs: Vec::new(),
            gc_threshold: GC_FLOOR,
            loading_gc_floor: GC_FLOOR,
            born: std::time::Instant::now(),
            regexes: HashMap::default(),
            empty_str: Rc::from(""),
            char_strs: vec![None; 128],
            interned: HashMap::default(),
            objs: Heap::new(),
            sflags: Vec::new(),
            young_strs: Vec::new(),
            dirty_envs: Vec::new(),
            gen_gc: std::env::var("NEXUS_VM_GEN").map_or(true, |v| v != "0"),
            verify_gc: std::env::var_os("NEXUS_VM_GCVERIFY").is_some(),
            ic_on: std::env::var("NEXUS_IC").map_or(false, |v| v == "1"),
            jit_on: std::env::var("NEXUS_JIT").map_or(false, |v| v == "1"),
            jit: None,
            gcache: vec![(u32::MAX, 0); 512],
            jit_bg: std::env::var("NEXUS_JIT_BG").map_or(true, |v| v != "0"),
            jit_depth: 0,
            jit_stack: Vec::new(),
            jit_sp: 0,
            jit_exc: Value::Undefined,
            jit_threshold: std::env::var("NEXUS_JIT_THRESHOLD").ok().and_then(|s| s.parse().ok()).unwrap_or(500),
            jit_loop_calls: std::env::var("NEXUS_JIT_LOOP_CALLS").ok().and_then(|s| s.parse().ok()).unwrap_or(10),
            young_limit: std::env::var("NEXUS_VM_YOUNG").ok().and_then(|v| v.parse().ok()).unwrap_or(YOUNG_OBJS),
            gc_stats: GcStats::default(),
            funcs: Vec::new(),
            global: ObjId(0),
            output: Vec::new(),
            echo: false,
            object_proto: ObjId(0),
            array_proto: ObjId(0),
            function_proto: ObjId(0),
            string_proto: ObjId(0),
            number_proto: ObjId(0),
            boolean_proto: ObjId(0),
            regexp_proto: ObjId(0),
            error_protos: Vec::new(),
            k_length: StrId(0),
            k_prototype: StrId(0),
            k_has_instance: StrId(0),
            k_constructor: StrId(0),
            k_message: StrId(0),
            k_name: StrId(0),
            depth: 0,
            trace: std::env::var_os("NEXUS_VM_TRACE").is_some(),
        };
        vm.k_length = vm.intern("length");
        vm.k_prototype = vm.intern("prototype");
        vm.k_has_instance = vm.intern("@@sym.hasInstance");
        vm.k_constructor = vm.intern("constructor");
        vm.k_message = vm.intern("message");
        vm.k_name = vm.intern("name");
        vm.object_proto = vm.alloc(Object::new(None, Kind::Plain));
        let op = Some(vm.object_proto);
        vm.array_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.function_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.string_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.number_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.boolean_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.regexp_proto = vm.alloc(Object::new(op, Kind::Plain));
        vm.global = vm.alloc(Object::new(op, Kind::Plain));
        crate::builtins::install(&mut vm);
        if let Some(floor) = std::env::var("NEXUS_GC_FLOOR").ok().and_then(|v| v.parse().ok()) {
            vm.set_loading_gc_floor(floor);
        }
        vm
    }

    /// Objects that may pile up before the first collections, while the page is young.
    pub fn set_loading_gc_floor(&mut self, floor: usize) {
        self.loading_gc_floor = floor.max(GC_FLOOR);
        self.gc_threshold = self.loading_gc_floor;
    }

    // ---- arenas ----

    pub fn intern(&mut self, s: &str) -> StrId {
        if let Some(&id) = self.interned.get(s) {
            return id;
        }
        let rc: Rc<str> = Rc::from(s);
        let id = StrId(self.strs.len() as u32);
        self.ascii.push(s.is_ascii());
        self.canon.push(id.0);
        self.sflags.push(OLD);
        self.strs.push(VStr::Own(rc.clone()));
        self.interned.insert(rc, id);
        id
    }

    /// A new non-interned string, in a slot the collector freed when there is one.
    fn push_str(&mut self, v: VStr, ascii: bool) -> StrId {
        if let Some(i) = self.free_strs.pop() {
            let u = i as usize;
            self.strs[u] = v;
            self.ascii[u] = ascii;
            self.canon[u] = u32::MAX;
            self.sflags[u] = 0;
            self.young_strs.push(i);
            return StrId(i);
        }
        let id = StrId(self.strs.len() as u32);
        self.ascii.push(ascii);
        self.canon.push(u32::MAX);
        self.sflags.push(0);
        self.young_strs.push(id.0);
        self.strs.push(v);
        id
    }

    pub(crate) fn new_string(&mut self, s: String) -> Value {
        let ascii = s.is_ascii();
        self.new_string_flagged(s, ascii)
    }

    /// `x + y` for two strings. When `x` is the longest string of its buffer, `y` is appended in place (amortised
    /// constant time); otherwise a buffer with room to grow is started.
    pub(crate) fn concat(&mut self, x: StrId, y: StrId) -> Value {
        let ascii = self.str_ascii(x) && self.str_ascii(y);
        let ylen = self.strs[y.0 as usize].len();
        if ylen == 0 {
            return Value::Str(x);
        }
        let xlen = self.strs[x.0 as usize].len();
        // Short results stay plain: a buffer is not worth it below this size.
        if xlen + ylen < 256 {
            let mut s = String::with_capacity(xlen + ylen);
            s.push_str(self.str(x));
            s.push_str(self.str(y));
            return self.new_string_flagged(s, ascii);
        }
        let total = xlen + ylen;
        let view = match &self.strs[x.0 as usize] {
            VStr::View { buf, len } if *len == buf.used.get() && *len + ylen <= buf.cap => {
                let buf = buf.clone();
                // SAFETY: the bytes after `used` are not part of any string; `y` is a different string's text and
                // cannot overlap the spare capacity of this buffer (it lies inside a buffer's used range).
                let (src, n) = { let t: &str = &self.strs[y.0 as usize]; (t.as_ptr(), t.len()) };
                unsafe { std::ptr::copy(src, buf.ptr.add(*len), n) };
                buf.used.set(total);
                VStr::View { buf, len: total }
            }
            _ => {
                let buf = Buf::with_capacity((total * 2).max(512));
                // SAFETY: `total <= cap`; both sources are valid strings of the given lengths.
                unsafe {
                    std::ptr::copy_nonoverlapping(self.str(x).as_ptr(), buf.ptr, xlen);
                    std::ptr::copy_nonoverlapping(self.str(y).as_ptr(), buf.ptr.add(xlen), ylen);
                }
                buf.used.set(total);
                VStr::View { buf, len: total }
            }
        };
        Value::Str(self.push_str(view, ascii))
    }

    pub(crate) fn new_string_flagged(&mut self, s: String, ascii: bool) -> Value {
        Value::Str(self.push_str(VStr::Own(Rc::from(s)), ascii))
    }

    pub(crate) fn mark_accessor(&mut self, k: StrId) {
        let i = k.0 as usize;
        if self.accessor_keys.len() <= i {
            self.accessor_keys.resize(i + 1, false);
        }
        self.accessor_keys[i] = true;
    }

    fn is_accessor_key(&self, k: StrId) -> bool {
        self.accessor_keys.get(k.0 as usize).copied().unwrap_or(false)
    }

    pub(crate) fn str_rc(&self, id: StrId) -> VStr {
        self.strs[id.0 as usize].clone()
    }

    pub(crate) fn str_ascii(&self, id: StrId) -> bool {
        self.ascii[id.0 as usize]
    }

    /// The one-character string for an ASCII byte (shared, so repeated `charAt` allocates nothing).
    pub(crate) fn ascii_char(&mut self, b: u8) -> Value {
        if let Some(id) = self.char_strs[b as usize] {
            return Value::Str(id);
        }
        let id = self.intern(std::str::from_utf8(&[b]).unwrap_or(""));
        self.char_strs[b as usize] = Some(id);
        Value::Str(id)
    }

    pub fn str(&self, id: StrId) -> &str {
        &self.strs[id.0 as usize]
    }

    pub(crate) fn alloc(&mut self, o: Object) -> ObjId {
        if let Some(i) = self.free_objs.pop() {
            self.objs.reuse(i as usize, o);
            return ObjId(i);
        }
        ObjId(self.objs.push(o) as u32)
    }

    pub(crate) fn new_object(&mut self) -> ObjId {
        let proto = Some(self.object_proto);
        self.alloc(Object::new(proto, Kind::Plain))
    }

    pub(crate) fn new_array(&mut self, items: Vec<Value>) -> ObjId {
        let proto = Some(self.array_proto);
        self.alloc(Object::new(proto, Kind::Array(items)))
    }

    pub(crate) fn add_func(&mut self, f: FuncProto) -> usize {
        self.funcs.push(Rc::new(f));
        self.funcs.len() - 1
    }

    /// Compiles the body of a function that was left uncompiled (see `Compiler::lazy_span`) and puts it in place.
    #[cold]
    fn realize(&mut self, fidx: usize) -> Rc<FuncProto> {
        let old = self.funcs[fidx].clone();
        let Some(lz) = old.lazy.as_deref() else { return old };
        let t0 = std::time::Instant::now();
        let proto = match crate::compile::compile_lazy(self, &old.name, old.is_arrow, lz) {
            Ok(p) => p,
            Err(e) => {
                // The error surfaces where the function is called, as an exception.
                let (ek, msg) = (self.intern("Error"), self.intern(&e));
                FuncProto { name: old.name.clone(), code: vec![Op::GetGlobal(ek), Op::Undef, Op::Str(msg), Op::New(1), Op::Throw], nslots: 1 + old.nparams, nparams: old.nparams, is_arrow: old.is_arrow, arguments_slot: None, slot_names: Vec::new(), lazy: None, ic: Default::default(), jit: Default::default() }
            }
        };
        LAZY_COMPILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        LAZY_US.fetch_add(t0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        let rc = Rc::new(proto);
        self.funcs[fidx] = rc.clone();
        rc
    }

    pub(crate) fn func_count(&self) -> usize {
        self.funcs.len()
    }

    pub(crate) fn func_at(&self, i: usize) -> &FuncProto {
        &self.funcs[i]
    }

    pub(crate) fn native(&mut self, f: NativeFn) -> Value {
        let proto = Some(self.function_proto);
        Value::Obj(self.alloc(Object::new(proto, Kind::Native(f))))
    }

    /// A data property that `for-in` does not list (how built-ins are installed).
    pub(crate) fn define(&mut self, obj: ObjId, name: &str, v: Value) {
        if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
            if let Value::Obj(o) = v {
                if let Kind::Native(f) = &self.objs[o.0 as usize].kind {
                    if let Ok(mut n) = NATIVE_NAMES.lock() {
                        n.get_or_insert_with(HashMap::default).insert(*f as usize, name.to_string());
                    }
                }
            }
        }
        let k = self.intern(name);
        self.put(obj, k, v, false);
    }

    pub(crate) fn put(&mut self, obj: ObjId, k: StrId, v: Value, enumerable: bool) {
        let o = &mut self.objs[obj.0 as usize];
        match o.find(k) {
            Some(i) => {
                o.props[i].val = PropVal::Data(v);
                o.props[i].enumerable = enumerable;
            }
            None => o.push(Prop { key: k, val: PropVal::Data(v), enumerable }),
        }
    }

    // ---- errors ----

    pub(crate) fn make_error(&mut self, kind: &str, msg: &str) -> Value {
        let proto = self.error_protos.iter().find(|(n, _)| *n == kind).map(|&(_, p)| p).unwrap_or(self.object_proto);
        let o = self.alloc(Object::new(Some(proto), Kind::Plain));
        let m = self.new_string(msg.to_string());
        let mk = self.k_message;
        self.put(o, mk, m, false);
        let stack = self.new_string(format!("{kind}: {msg}"));
        let sk = self.intern("stack");
        self.put(o, sk, stack, false);
        Value::Obj(o)
    }

    pub(crate) fn error(&mut self, kind: &str, msg: &str) -> Throw {
        Throw(self.make_error(kind, msg))
    }

    pub(crate) fn type_error(&mut self, msg: &str) -> Throw {
        self.error("TypeError", msg)
    }

    /// `Name: message` of a thrown value, for reports.
    pub fn describe(&mut self, v: Value) -> String {
        if let Value::Obj(_) = v {
            let (nk, mk) = (self.k_name, self.k_message);
            if let (Ok(n), Ok(m)) = (self.get_prop(v, nk), self.get_prop(v, mk)) {
                if !matches!(m, Value::Undefined) {
                    return format!("{}: {}", self.display(n), self.display(m));
                }
            }
        }
        self.display(v)
    }

    // ---- conversions ----

    pub fn display(&self, v: Value) -> String {
        match v {
            Value::Undefined | Value::Hole => "undefined".into(),
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => num_to_string(n),
            Value::Str(s) => self.str(s).to_string(),
            Value::Obj(id) => match &self.objs[id.0 as usize].kind {
                Kind::Array(items) => items
                    .iter()
                    .map(|&x| if matches!(x, Value::Undefined | Value::Null | Value::Hole) { String::new() } else { self.display(x) })
                    .collect::<Vec<_>>()
                    .join(","),
                Kind::Func(_) | Kind::Native(_) | Kind::Bound { .. } => "function".into(),
                Kind::RegExp(_) => {
                    let (sk, fk) = (self.interned.get("source"), self.interned.get("flags"));
                    let get = |k: Option<&StrId>| k.and_then(|&k| self.lookup(Some(id), k)).map(|p| match p { PropVal::Data(Value::Str(s)) => self.str(s).to_string(), _ => String::new() }).unwrap_or_default();
                    format!("/{}/{}", get(sk), get(fk))
                }
                Kind::Plain | Kind::Host(_) => "[object Object]".into(),
            },
        }
    }

    pub(crate) fn to_number(&self, v: Value) -> f64 {
        match v {
            Value::Undefined | Value::Hole => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => b as u8 as f64,
            Value::Num(n) => n,
            Value::Str(s) => str_to_number(self.str(s)),
            Value::Obj(_) => str_to_number(&self.display(v)),
        }
    }

    pub(crate) fn truthy(&self, v: Value) -> bool {
        match v {
            Value::Undefined | Value::Null | Value::Hole => false,
            Value::Bool(b) => b,
            Value::Num(n) => n != 0.0 && !n.is_nan(),
            Value::Str(s) => !self.str(s).is_empty(),
            Value::Obj(_) => true,
        }
    }

    pub(crate) fn type_of(&self, v: Value) -> &'static str {
        match v {
            Value::Undefined | Value::Hole => "undefined",
            Value::Null => "object",
            Value::Bool(_) => "boolean",
            Value::Num(_) => "number",
            Value::Str(_) => "string",
            Value::Obj(id) => match self.objs[id.0 as usize].kind {
                Kind::Func(_) | Kind::Native(_) | Kind::Bound { .. } => "function",
                _ => "object",
            },
        }
    }

    pub(crate) fn is_callable(&self, v: Value) -> bool {
        self.type_of(v) == "function"
    }

    /// The interned key of a property name given as a value.
    pub(crate) fn to_key(&mut self, v: Value) -> StrId {
        match v {
            Value::Str(id) => {
                let c = self.canon[id.0 as usize];
                if c != u32::MAX {
                    return StrId(c);
                }
                let s = self.strs[id.0 as usize].clone();
                let k = self.intern(&s);
                self.canon[id.0 as usize] = k.0;
                k
            }
            other => {
                let s = self.display(other);
                self.intern(&s)
            }
        }
    }

    pub(crate) fn strict_eq(&self, a: Value, b: Value) -> bool {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x == y || self.str(x) == self.str(y),
            _ => a == b,
        }
    }

    pub(crate) fn loose_eq(&self, a: Value, b: Value) -> bool {
        let norm = |v: Value| if v == Value::Hole { Value::Undefined } else { v };
        let (a, b) = (norm(a), norm(b));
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
            (Value::Hole, _) | (_, Value::Hole) => false,
        }
    }

    // ---- properties ----

    /// The first property `k` on the chain of `cur`.
    /// Position of the global `k` in the global object, through a small cache that is checked against the property
    /// itself (so removing or reordering properties cannot make it wrong).
    #[inline]
    fn global_slot(&mut self, k: StrId) -> Option<usize> {
        let c = (k.0 as usize) & 511;
        let (ck, ci) = self.gcache[c];
        let g = &self.objs[self.global.0 as usize];
        if ck == k.0 {
            if let Some(p) = g.props.get(ci as usize) {
                if p.key == k {
                    return Some(ci as usize);
                }
            }
        }
        let i = g.find(k)?;
        self.gcache[c] = (k.0, i as u32);
        Some(i)
    }

    /// `lookup(Some(global), k)` for global variables.
    #[inline]
    pub(crate) fn global_lookup(&mut self, k: StrId) -> Option<PropVal> {
        match self.global_slot(k) {
            Some(i) => Some(self.objs[self.global.0 as usize].props[i].val),
            None => {
                let g = self.global;
                self.lookup(Some(g), k)
            }
        }
    }

    pub(crate) fn lookup(&self, mut cur: Option<ObjId>, k: StrId) -> Option<PropVal> {
        while let Some(id) = cur {
            let o = &self.objs[id.0 as usize];
            if let Some(i) = o.find(k) {
                return Some(o.props[i].val);
            }
            cur = o.proto;
        }
        None
    }

    fn proto_of_primitive(&self, v: Value) -> Option<ObjId> {
        match v {
            Value::Str(_) => Some(self.string_proto),
            Value::Num(_) => Some(self.number_proto),
            Value::Bool(_) => Some(self.boolean_proto),
            _ => None,
        }
    }

    pub(crate) fn get_prop(&mut self, o: Value, k: StrId) -> Res<Value> {
        match o {
            Value::Obj(id) => {
                let obj = &self.objs[id.0 as usize];
                match &obj.kind {
                    Kind::Array(items) => {
                        if k == self.k_length {
                            return Ok(Value::Num(items.len() as f64));
                        }
                        if let Some(i) = index_of(self.str(k)) {
                            return Ok(items.get(i).copied().filter(|&x| x != Value::Hole).unwrap_or(Value::Undefined));
                        }
                    }
                    Kind::Func(_) | Kind::Native(_) if k == self.k_prototype => {
                        if let Some(i) = obj.find(k) {
                            if let PropVal::Data(v) = obj.props[i].val {
                                return Ok(v);
                            }
                        }
                        // Every function has a fresh prototype object that points back at it.
                        let p = self.new_object();
                        let ck = self.k_constructor;
                        self.put(p, ck, o, false);
                        self.put(id, k, Value::Obj(p), false);
                        return Ok(Value::Obj(p));
                    }
                    _ => {}
                }
                match self.lookup(Some(id), k) {
                    Some(PropVal::Data(v)) => Ok(v),
                    Some(PropVal::Accessor { get, .. }) => {
                        let get = acc_val(get);
                        if matches!(get, Value::Undefined) { Ok(Value::Undefined) } else { self.call_value(get, o, &[]) }
                    }
                    None => Ok(Value::Undefined),
                }
            }
            Value::Str(s) => {
                if k == self.k_length {
                    let n = if self.str_ascii(s) { self.str(s).len() } else { self.str(s).encode_utf16().count() };
                    return Ok(Value::Num(n as f64));
                }
                if let Some(i) = index_of(self.str(k)) {
                    if self.str_ascii(s) {
                        return Ok(match self.str(s).as_bytes().get(i).copied() {
                            Some(b) => self.ascii_char(b),
                            None => Value::Undefined,
                        });
                    }
                    let unit = self.str(s).encode_utf16().nth(i);
                    return Ok(match unit {
                        Some(u) => self.new_string(String::from_utf16_lossy(&[u])),
                        None => Value::Undefined,
                    });
                }
                self.get_from_primitive(o, k)
            }
            Value::Undefined | Value::Null => {
                let msg = format!("Cannot read properties of {} (reading '{}')", self.display(o), self.str(k));
                Err(self.type_error(&msg))
            }
            _ => self.get_from_primitive(o, k),
        }
    }

    fn get_from_primitive(&mut self, o: Value, k: StrId) -> Res<Value> {
        match self.lookup(self.proto_of_primitive(o), k) {
            Some(PropVal::Data(v)) => Ok(v),
            Some(PropVal::Accessor { get, .. }) => {
                        let get = acc_val(get);
                if matches!(get, Value::Undefined) { Ok(Value::Undefined) } else { self.call_value(get, o, &[]) }
            }
            None => Ok(Value::Undefined),
        }
    }

    pub(crate) fn set_prop(&mut self, o: Value, k: StrId, v: Value) -> Res<()> {
        match o {
            Value::Obj(id) => {
                let index = if matches!(self.objs[id.0 as usize].kind, Kind::Array(_)) { index_of(self.str(k)) } else { None };
                if let (Kind::Array(items), Some(i)) = (&mut self.objs[id.0 as usize].kind, index) {
                    if i >= items.len() {
                        items.resize(i + 1, Value::Hole);
                    }
                    items[i] = v;
                    return Ok(());
                }
                if k == self.k_length {
                    let n = self.to_number_simple(v);
                    if let Kind::Array(items) = &mut self.objs[id.0 as usize].kind {
                        items.resize(n as usize, Value::Hole);
                        return Ok(());
                    }
                }
                let obj = &mut self.objs[id.0 as usize];
                if let Some(i) = obj.find(k) {
                    match obj.props[i].val {
                        PropVal::Data(_) => obj.props[i].val = PropVal::Data(v),
                        PropVal::Accessor { set, .. } => {
                            let set = acc_val(set);
                            if !matches!(set, Value::Undefined) {
                                self.call_value(set, o, &[v])?;
                            }
                        }
                    }
                    return Ok(());
                }
                // An inherited setter takes the assignment.
                if self.is_accessor_key(k) {
                    if let Some(PropVal::Accessor { set, .. }) = self.lookup(self.objs[id.0 as usize].proto, k) {
                        let set = acc_val(set);
                        if !matches!(set, Value::Undefined) {
                            self.call_value(set, o, &[v])?;
                        }
                        return Ok(());
                    }
                }
                self.objs[id.0 as usize].push(Prop { key: k, val: PropVal::Data(v), enumerable: true });
                Ok(())
            }
            Value::Undefined | Value::Null => {
                let msg = format!("Cannot set properties of {} (setting '{}')", self.display(o), self.str(k));
                Err(self.type_error(&msg))
            }
            _ => Ok(()),
        }
    }

    fn to_number_simple(&self, v: Value) -> f64 {
        let n = self.to_number(v);
        if n.is_finite() && n >= 0.0 && n < 4294967296.0 { n.floor() } else { 0.0 }
    }

    pub(crate) fn get_elem(&mut self, o: Value, key: Value) -> Res<Value> {
        if let (Value::Obj(id), Value::Num(n)) = (o, key) {
            if let Kind::Array(items) = &self.objs[id.0 as usize].kind {
                if n >= 0.0 && n.fract() == 0.0 {
                    return Ok(items.get(n as usize).copied().filter(|&x| x != Value::Hole).unwrap_or(Value::Undefined));
                }
            }
        }
        let k = self.to_key(key);
        self.get_prop(o, k)
    }

    pub(crate) fn set_elem(&mut self, o: Value, key: Value, v: Value) -> Res<()> {
        if let (Value::Obj(id), Value::Num(n)) = (o, key) {
            if let Kind::Array(items) = &mut self.objs[id.0 as usize].kind {
                if n >= 0.0 && n.fract() == 0.0 && n < 1e9 {
                    let i = n as usize;
                    if i >= items.len() {
                        items.resize(i + 1, Value::Hole);
                    }
                    items[i] = v;
                    return Ok(());
                }
            }
        }
        let k = self.to_key(key);
        self.set_prop(o, k, v)
    }

    pub(crate) fn has_property(&mut self, o: Value, k: StrId) -> Res<bool> {
        let Value::Obj(id) = o else {
            let msg = format!("Cannot use 'in' operator to search for '{}' in {}", self.str(k), self.display(o));
            return Err(self.type_error(&msg));
        };
        if let Kind::Array(items) = &self.objs[id.0 as usize].kind {
            if k == self.k_length {
                return Ok(true);
            }
            if let Some(i) = index_of(self.str(k)) {
                return Ok(i < items.len() && items[i] != Value::Hole);
            }
        }
        Ok(self.lookup(Some(id), k).is_some())
    }

    pub(crate) fn delete_prop(&mut self, o: Value, k: StrId) -> bool {
        if let Value::Obj(id) = o {
            if let Some(i) = index_of(self.str(k)) {
                if let Kind::Array(items) = &mut self.objs[id.0 as usize].kind {
                    if i < items.len() {
                        items[i] = Value::Undefined;
                    }
                    return true;
                }
            }
            let obj = &mut self.objs[id.0 as usize];
            if let Some(i) = obj.find(k) {
                obj.remove(i);
            }
        }
        true
    }

    /// The names `for-in` visits: enumerable keys of the object and its prototypes, own ones first.
    pub(crate) fn enumerable_keys(&mut self, o: Value) -> Vec<Value> {
        let mut out: Vec<StrId> = Vec::new();
        let mut cur = match o {
            Value::Obj(id) => Some(id),
            other => self.proto_of_primitive(other),
        };
        let mut seen: std::collections::HashSet<StrId> = std::collections::HashSet::new();
        let mut idx_strings: Vec<Value> = Vec::new();
        if let Value::Str(s) = o {
            let n = self.str(s).encode_utf16().count();
            for i in 0..n {
                idx_strings.push(self.new_string(i.to_string()));
            }
        }
        while let Some(id) = cur {
            if let Kind::Array(items) = &self.objs[id.0 as usize].kind {
                let present: Vec<usize> = items.iter().enumerate().filter(|(_, x)| **x != Value::Hole).map(|(i, _)| i).collect();
                for i in present {
                    let k = self.intern(&i.to_string());
                    if seen.insert(k) {
                        out.push(k);
                    }
                }
            }
            let keys: Vec<StrId> = self.objs[id.0 as usize].props.iter().filter(|p| p.enumerable).map(|p| p.key).collect();
            for k in keys {
                if seen.insert(k) {
                    out.push(k);
                }
            }
            cur = self.objs[id.0 as usize].proto;
        }
        idx_strings.into_iter().chain(out.into_iter().map(Value::Str)).collect()
    }

    pub(crate) fn instance_of(&mut self, v: Value, ctor: Value) -> Res<bool> {
        if !self.is_callable(ctor) {
            return Err(self.type_error("Right-hand side of 'instanceof' is not callable"));
        }
        let own_answer = self.get_prop(ctor, self.k_has_instance)?;
        if self.is_callable(own_answer) {
            let answer = self.call(own_answer, ctor, &[v])?;
            return Ok(self.truthy(answer));
        }
        let pk = self.k_prototype;
        let proto = self.get_prop(ctor, pk)?;
        let Value::Obj(target) = proto else { return Ok(false) };
        let Value::Obj(id) = v else { return Ok(false) };
        let mut cur = self.objs[id.0 as usize].proto;
        while let Some(p) = cur {
            if p == target {
                return Ok(true);
            }
            cur = self.objs[p.0 as usize].proto;
        }
        Ok(false)
    }

    // ---- running ----

    /// Compiles and runs `source`; the result is the value of its last expression statement.
    pub fn eval(&mut self, source: &str) -> Result<Value, String> {
        let t0 = std::time::Instant::now();
        let main = crate::codecache::compile_cached(self, source)?;
        if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) && source.len() > 20_000 {
            eprintln!("prof: compiled {} KB in {:.0} ms", source.len() / 1024, t0.elapsed().as_secs_f64() * 1000.0);
        }
        self.run_main(main)
    }

    /// Like [`Vm::eval`] without the disk cache, with lazy function compilation switched on or off by the caller
    /// (for tests and measurements).
    pub fn eval_with(&mut self, source: &str, lazy: bool) -> Result<Value, String> {
        let main = crate::compile::compile_mode(self, source, lazy)?;
        self.run_main(main)
    }

    fn run_main(&mut self, main: usize) -> Result<Value, String> {
        let proto = self.funcs[main].clone();
        let mut slots = vec![Value::Undefined; proto.nslots];
        slots[0] = Value::Obj(self.global);
        let env = Rc::new(Env::new(slots, None));
        let frame = Frame { func: proto, pc: 0, env, base: 0, construct: None, handlers: Vec::new() };
        match self.exec1(frame) {
            Ok(v) => Ok(v),
            Err(Throw(v)) => Err(format!("Uncaught {}", self.describe(v))),
        }
    }

    pub(crate) fn add_values(&mut self, a: Value, b: Value) -> Value {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => Value::Num(x + y),
            (Value::Str(x), Value::Str(y)) => self.concat(x, y),
            (Value::Str(_), _) | (_, Value::Str(_)) | (Value::Obj(_), _) | (_, Value::Obj(_)) => {
                let mut s = self.display(a);
                s.push_str(&self.display(b));
                self.new_string(s)
            }
            _ => Value::Num(self.to_number(a) + self.to_number(b)),
        }
    }

    pub(crate) fn less(&self, a: Value, b: Value) -> Option<bool> {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => if x.is_nan() || y.is_nan() { None } else { Some(x < y) },
            (Value::Str(x), Value::Str(y)) => Some(self.str(x) < self.str(y)),
            _ => {
                let (x, y) = (self.to_number(a), self.to_number(b));
                if x.is_nan() || y.is_nan() { None } else { Some(x < y) }
            }
        }
    }

    /// Calls a function value from native code (a getter, a callback, `Function.prototype.call`).
    pub(crate) fn call_value(&mut self, f: Value, this: Value, args: &[Value]) -> Res<Value> {
        let Value::Obj(id) = f else {
            let msg = format!("{} is not a function", self.display(f));
            return Err(self.type_error(&msg));
        };
        match &self.objs[id.0 as usize].kind {
            Kind::Native(nf) => {
                let nf = *nf;
                if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
                    let t0 = std::time::Instant::now();
                    let r = nf(self, this, args);
                    let ns = t0.elapsed().as_nanos() as u64;
                    if let Ok(mut st) = NATIVE_STATS.lock() {
                        let e = st.get_or_insert_with(HashMap::default).entry(nf as usize).or_insert((0, 0));
                        e.0 += 1;
                        e.1 += ns;
                    }
                    return r;
                }
                nf(self, this, args)
            }
            Kind::Bound { target, this: bt, args: ba } => {
                let (target, bt) = (*target, *bt);
                let mut all = ba.clone();
                all.extend_from_slice(args);
                self.call_value(target, bt, &all)
            }
            Kind::Func(c) => {
                let (fidx, penv) = (c.func, c.env.clone());
                if self.depth >= MAX_NATIVE_DEPTH {
                    return Err(self.error("RangeError", "Maximum call stack size exceeded"));
                }
                let frame = self.make_frame(fidx, penv, this, args, 0, None);
                if self.jit_on {
                    if let Some(r) = self.try_jit(&frame) {
                        let v = r?;
                        return Ok(self.finish_native(frame, v));
                    }
                }
                self.depth += 1;
                let r = self.exec1(frame);
                self.depth -= 1;
                r
            }
            _ => {
                let msg = format!("{} is not a function", self.display(f));
                Err(self.type_error(&msg))
            }
        }
    }

    /// `new f(...args)` from native code.
    pub(crate) fn construct_value(&mut self, f: Value, args: &[Value]) -> Res<Value> {
        let Value::Obj(id) = f else {
            let msg = format!("{} is not a constructor", self.display(f));
            return Err(self.type_error(&msg));
        };
        match &self.objs[id.0 as usize].kind {
            Kind::Func(c) => {
                let (fidx, penv) = (c.func, c.env.clone());
                let pk = self.k_prototype;
                let p = self.get_prop(f, pk)?;
                let obj = self.new_object();
                if let Value::Obj(pid) = p {
                    self.objs[obj.0 as usize].proto = Some(pid);
                }
                if self.depth >= MAX_NATIVE_DEPTH {
                    return Err(self.error("RangeError", "Maximum call stack size exceeded"));
                }
                let this = Value::Obj(obj);
                let frame = self.make_frame(fidx, penv, this, args, 0, Some(this));
                if self.jit_on {
                    if let Some(r) = self.try_jit(&frame) {
                        let v = r?;
                        return Ok(self.finish_native(frame, v));
                    }
                }
                self.depth += 1;
                let r = self.exec1(frame);
                self.depth -= 1;
                r
            }
            _ => self.call_value(f, Value::Undefined, args),
        }
    }

    /// Switches the JIT on or off (`NEXUS_JIT=1` does it at start) and sets after how many calls a function is compiled.
    pub fn set_jit(&mut self, on: bool, threshold: u32) {
        self.jit_on = on;
        // Explicit switching is for tests: they want the code to be there after the call.
        if self.jit_bg {
            // An engine that was started by the environment switch works in the background: start a fresh one.
            self.jit = None;
        }
        self.jit_bg = false;
        self.jit_threshold = threshold;
        self.jit_loop_calls = self.jit_loop_calls.min(threshold);
    }

    /// `(functions compiled, functions that could not be)`.
    pub fn jit_stats(&self) -> (u32, u32) {
        self.jit.as_ref().map_or((0, 0), |e| (e.compiled, e.rejected))
    }

    /// Runs the call of `frame` natively when its function has native code (or has been called often enough to get
    /// some). `None`: the interpreter must run it.
    fn try_jit(&mut self, frame: &Frame) -> Option<Res<Value>> {
        if self.jit_depth >= JIT_MAX_DEPTH {
            return None;
        }
        let code = match frame.func.jit.get() {
            crate::jit::JitSlot::Never => return None,
            crate::jit::JitSlot::Code(c, ne) => (c, ne),
            crate::jit::JitSlot::Pending => {
                if let Some(e) = self.jit.as_mut() {
                    e.poll();
                }
                match frame.func.jit.get() {
                    crate::jit::JitSlot::Code(c, ne) => (c, ne),
                    _ => return None,
                }
            }
            crate::jit::JitSlot::Count(n) => {
                // A function with a loop is worth compiling after a few calls: there is no switch in the middle of a run.
                let n = if n == 0 && frame.func.code.iter().enumerate().any(|(i, o)| crate::jit::jump_target(*o).map_or(false, |t| t as usize <= i)) {
                    self.jit_threshold.saturating_sub(self.jit_loop_calls.max(1))
                } else {
                    n
                };
                if n + 1 < self.jit_threshold {
                    frame.func.jit.set(crate::jit::JitSlot::Count(n + 1));
                    return None;
                }
                if self.jit.is_none() {
                    self.jit = crate::jit::Engine::new(self.jit_bg).map(Box::new);
                }
                let compiled = match self.jit.as_mut() {
                    Some(e) => e.compile(&frame.func),
                    None => crate::jit::Compiled::Ready(None),
                };
                match compiled {
                    crate::jit::Compiled::Ready(Some((c, ne))) => {
                        frame.func.jit.set(crate::jit::JitSlot::Code(c, ne));
                        (c, ne)
                    }
                    crate::jit::Compiled::Ready(None) => {
                        frame.func.jit.set(crate::jit::JitSlot::Never);
                        return None;
                    }
                    crate::jit::Compiled::Queued => {
                        frame.func.jit.set(crate::jit::JitSlot::Pending);
                        return None;
                    }
                }
            }
        };
        let (code, no_env) = code;
        let env = &frame.env;
        // Code without an environment of its own gets the enclosing one (its `GetUp(d)` count from there).
        let env_ptr = if no_env { env.parent.as_ref().map_or(std::ptr::null(), Rc::as_ptr) } else { Rc::as_ptr(env) };
        // SAFETY: the slot vector is not resized while the function runs; the environment lives as long as `frame`.
        let slots = unsafe { (*env.slots.as_ptr()).as_mut_ptr() };
        let mut out = Value::Undefined;
        let vm: *mut Vm = self;
        self.jit_depth += 1;
        // SAFETY: `code` was made for exactly this signature and `proto`.
        let ic = Vm::ic_cells(&frame.func);
        let st = unsafe { code(vm, slots, env_ptr, ic, &mut out) };
        self.jit_depth -= 1;
        Some(if st == 0 { Ok(out) } else { Err(Throw(std::mem::replace(&mut self.jit_exc, Value::Undefined))) })
    }

    /// What `Op::Return` does after a call that ran natively: the result of a `new`, and the environment back to the pool.
    fn finish_native(&mut self, fr: Frame, mut v: Value) -> Value {
        if let Some(t) = fr.construct {
            if !matches!(v, Value::Obj(_)) {
                v = t;
            }
        }
        let mut env = fr.env;
        if self.env_pool.len() < 512 {
            if let Some(m) = Rc::get_mut(&mut env) {
                m.parent = None;
                self.env_pool.push(env);
            }
        }
        v
    }

    // ---- what native code calls (see `jit.rs`) ----

    /// `get_prop` for native code, with the site's cache.
    pub(crate) fn jit_get_prop_ic(&mut self, ic: &std::cell::Cell<Ic>, o: Value, k: StrId) -> Res<Value> {
        if let Value::Obj(id) = o {
            if let Some(v) = self.ic_get(ic, id) {
                return Ok(v);
            }
            let v = self.get_prop(o, k)?;
            self.ic_fill_get(ic, id, k);
            return Ok(v);
        }
        self.get_prop(o, k)
    }

    /// `set_prop` for native code, with the site's cache.
    pub(crate) fn jit_set_prop_ic(&mut self, ic: &std::cell::Cell<Ic>, o: Value, k: StrId, v: Value) -> Res<()> {
        if let Value::Obj(id) = o {
            if self.ic_set(ic, id, v) {
                return Ok(());
            }
            self.set_prop(o, k, v)?;
            self.ic_fill_set(ic, id, k);
            return Ok(());
        }
        self.set_prop(o, k, v)
    }

    /// The cache cells of `proto`, one per op (made on first use).
    pub(crate) fn ic_cells(proto: &FuncProto) -> *const std::cell::Cell<Ic> {
        proto.ic.get_or_init(|| ic_table(proto.code.len())).as_ptr()
    }

    /// Defines a getter or setter in an object literal.
    pub(crate) fn init_accessor(&mut self, o: ObjId, k: StrId, f: Value, is_setter: bool) {
        self.mark_accessor(k);
        let obj = &mut self.objs[o.0 as usize];
        match obj.find(k) {
            Some(i) => {
                let (mut g, mut s) = match obj.props[i].val {
                    PropVal::Accessor { get, set } => (acc_val(get), acc_val(set)),
                    PropVal::Data(_) => (Value::Undefined, Value::Undefined),
                };
                if is_setter { s = f } else { g = f }
                obj.props[i].val = PropVal::Accessor { get: acc_id(g), set: acc_id(s) };
            }
            None => {
                let (g, s) = if is_setter { (Value::Undefined, f) } else { (f, Value::Undefined) };
                obj.push(Prop { key: k, val: PropVal::Accessor { get: acc_id(g), set: acc_id(s) }, enumerable: true });
            }
        }
    }

    pub(crate) fn jit_get_global(&mut self, k: StrId) -> Res<Value> {
        let g = self.global;
        match self.global_lookup(k) {
            Some(PropVal::Data(v)) => Ok(v),
            Some(PropVal::Accessor { get, .. }) => self.call_value(acc_val(get), Value::Obj(g), &[]),
            None => {
                let msg = format!("{} is not defined", self.str(k));
                Err(self.error("ReferenceError", &msg))
            }
        }
    }

    pub(crate) fn jit_set_up(&mut self, env: *const Env, depth: u32, slot: u32, v: Value) {
        // SAFETY: the environment of the running call is alive.
        let env = unsafe { &*env };
        // Depth 0 is the environment itself: a call's own environment is young, but code that runs without one of
        // its own gets the enclosing environment here, which may be old; the write barrier covers both.
        if depth == 0 {
            if env.old.get() {
                // SAFETY: the pointer is the running call's environment (or its enclosing one), alive for the call.
                let e2 = unsafe {
                    Rc::increment_strong_count(env as *const Env);
                    Rc::from_raw(env as *const Env)
                };
                self.env_written(&e2, v);
            }
            env.slots.borrow_mut()[slot as usize] = v;
            return;
        }
        let mut e = env.parent.as_ref().expect("a parent environment");
        for _ in 1..depth {
            e = e.parent.as_ref().expect("a parent environment");
        }
        if e.old.get() {
            let e2 = e.clone();
            self.env_written(&e2, v);
        }
        e.slots.borrow_mut()[slot as usize] = v;
    }

    pub(crate) fn jit_closure(&mut self, idx: usize, env: Rc<Env>) -> ObjId {
        let proto = Some(self.function_proto);
        self.alloc(Object::new(proto, Kind::Func(Closure { func: idx, env })))
    }

    /// `Op::Call` / `Op::New` for native code: `hint` names the callee for the error message.
    /// A call from native code to a function that has native code too: no `Frame`, no generic call path. `None`
    /// when anything unusual is involved (then the general path runs): not a plain closure, no native code yet,
    /// `arguments`, deep recursion, profiling.
    #[inline]
    fn jit_fast_call(&mut self, cid: ObjId, this: Value, args: &[Value]) -> Option<Res<Value>> {
        if self.jit_depth >= JIT_MAX_DEPTH || PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let (fidx, penv) = match &self.objs[cid.0 as usize].kind {
            Kind::Func(c) => (c.func, &c.env),
            _ => return None,
        };
        let f = &self.funcs[fidx];
        let crate::jit::JitSlot::Code(code, no_env) = f.jit.get() else { return None };
        if f.arguments_slot.is_some() {
            return None;
        }
        let (nslots, nparams, is_arrow) = (f.nslots, f.nparams, f.is_arrow);
        let ic = Vm::ic_cells(f);
        let penv = penv.clone();
        let first = if is_arrow { 0 } else { 1 };
        let vm: *mut Vm = self;
        let mut out = Value::Undefined;
        if no_env {
            // Locals on the value stack; the enclosing environment is all the code needs.
            const STACK: usize = 1 << 17;
            if self.jit_stack.is_empty() {
                self.jit_stack = vec![Value::Undefined; STACK];
            }
            let base = self.jit_sp;
            if base + nslots > STACK {
                return None;
            }
            let slots = unsafe { self.jit_stack.as_mut_ptr().add(base) };
            // SAFETY: `base..base + nslots` is inside the block and belongs to this call alone.
            unsafe {
                for i in 0..nslots {
                    *slots.add(i) = Value::Undefined;
                }
                if !is_arrow {
                    *slots = this;
                }
                for i in 0..args.len().min(nparams) {
                    *slots.add(first + i) = args[i];
                }
            }
            self.jit_sp = base + nslots;
            self.jit_depth += 1;
            // SAFETY: `code` was made for exactly this signature and function.
            let st = unsafe { code(vm, slots, Rc::as_ptr(&penv), ic, &mut out) };
            self.jit_depth -= 1;
            self.jit_sp = base;
            return Some(if st == 0 { Ok(out) } else { Err(Throw(std::mem::replace(&mut self.jit_exc, Value::Undefined))) });
        }
        let mut env = match self.env_pool.pop() {
            Some(mut e) => {
                if let Some(m) = Rc::get_mut(&mut e) {
                    let sl = m.slots.get_mut();
                    sl.clear();
                    sl.resize(nslots, Value::Undefined);
                    m.parent = Some(penv);
                    m.old.set(false);
                    m.dirty.set(false);
                }
                e
            }
            None => Rc::new(Env::new(vec![Value::Undefined; nslots], Some(penv))),
        };
        let slots = {
            // SAFETY: nothing else touches the slots of an environment that was just made.
            let sl = unsafe { &mut *env.slots.as_ptr() };
            if !is_arrow {
                sl[0] = this;
            }
            for i in 0..args.len().min(nparams) {
                sl[first + i] = args[i];
            }
            sl.as_mut_ptr()
        };
        let env_ptr = Rc::as_ptr(&env);
        self.jit_depth += 1;
        // SAFETY: `code` was made for exactly this signature and function; `slots`/`env` live until after the call.
        let st = unsafe { code(vm, slots, env_ptr, ic, &mut out) };
        self.jit_depth -= 1;
        if self.env_pool.len() < 512 {
            if let Some(m) = Rc::get_mut(&mut env) {
                m.parent = None;
                self.env_pool.push(env);
            }
        }
        Some(if st == 0 { Ok(out) } else { Err(Throw(std::mem::replace(&mut self.jit_exc, Value::Undefined))) })
    }

    pub(crate) fn jit_call(&mut self, callee: Value, this: Value, args: &[Value], construct: bool, hint: Option<StrId>) -> Res<Value> {
        if !construct {
            if let Value::Obj(cid) = callee {
                if let Some(r) = self.jit_fast_call(cid, this, args) {
                    return r;
                }
            }
        }
        let Value::Obj(cid) = callee else {
            let name = match hint {
                Some(k) => self.str(k).to_string(),
                None => self.display(callee),
            };
            let msg = format!("{name} is not a function");
            return Err(self.type_error(&msg));
        };
        match &self.objs[cid.0 as usize].kind {
            Kind::Func(_) if construct => self.construct_value(callee, args),
            Kind::Bound { target, args: ba, .. } if construct => {
                // `new` on a bound function constructs its target.
                let (target, mut all) = (*target, ba.clone());
                all.extend_from_slice(args);
                self.construct_value(target, &all)
            }
            Kind::Func(_) | Kind::Native(_) | Kind::Bound { .. } => self.call_value(callee, this, args),
            _ => {
                let msg = format!("{} is not a function", self.display(callee));
                Err(self.type_error(&msg))
            }
        }
    }

    fn make_frame(&mut self, fidx: usize, penv: Rc<Env>, this: Value, args: &[Value], base: usize, construct: Option<Value>) -> Frame {
        let func = match &self.funcs[fidx] {
            f if f.lazy.is_none() => f.clone(),
            _ => self.realize(fidx),
        };
        let env = match self.env_pool.pop() {
            Some(mut e) => {
                if let Some(m) = Rc::get_mut(&mut e) {
                    let sl = m.slots.get_mut();
                    sl.clear();
                    sl.resize(func.nslots, Value::Undefined);
                    m.parent = Some(penv);
                    m.old.set(false);
                    m.dirty.set(false);
                }
                e
            }
            None => Rc::new(Env::new(vec![Value::Undefined; func.nslots], Some(penv))),
        };
        if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(mut m) = PROF_NAMES.lock() {
                m.get_or_insert_with(HashMap::default).insert(Rc::as_ptr(&func) as usize, (func.name.clone(), func.code.len()));
            }
        }
        let first = if func.is_arrow { 0 } else { 1 };
        {
            let mut slots = env.slots.borrow_mut();
            if !func.is_arrow {
                slots[0] = this;
            }
            for i in 0..args.len().min(func.nparams) {
                slots[first + i] = args[i];
            }
        }
        if let Some(s) = func.arguments_slot {
            let a = self.new_array(args.to_vec());
            env.slots.borrow_mut()[s as usize] = Value::Obj(a);
        }
        Frame { func, pc: 0, env, base, construct, handlers: Vec::new() }
    }

    /// Runs one call to the end. The frame and value stacks come from a pool: native code calls back into scripts
    /// all the time (`map`, `forEach`, timers, events), and two fresh vectors per call were a large share of the cost.
    fn exec1(&mut self, frame: Frame) -> Res<Value> {
        // The profiler samples whatever was run last: hand that back to the caller, or to nobody, so that time spent
        // outside the interpreter (waiting, layout) is not counted for the last function.
        let before = PROF_FN.load(std::sync::atomic::Ordering::Relaxed);
        let (mut frames, mut stack) = self.exec_pool.pop().unwrap_or_default();
        frames.push(frame);
        let r = self.exec_frames(&mut frames, &mut stack);
        PROF_FN.store(before, std::sync::atomic::Ordering::Relaxed);
        // After an exception the frames and values of the failed call are still there.
        frames.clear();
        stack.clear();
        if self.exec_pool.len() < 64 && stack.capacity() < 1 << 16 {
            self.exec_pool.push((frames, stack));
        }
        r
    }

    fn exec_frames(&mut self, frames: &mut Vec<Frame>, stack: &mut Vec<Value>) -> Res<Value> {
        macro_rules! pop {
            () => {
                stack.pop().expect("compiler invariant: a value on the stack")
            };
        }
        macro_rules! throw {
            ($v:expr) => {{
                let v: Value = $v;
                if self.trace {
                    let names: Vec<&str> = frames.iter().rev().take(8).map(|f| f.func.name.as_str()).collect();
                    let d = self.describe(v);
                    let fr = frames.last().expect("frame");
                    let lo = fr.pc.saturating_sub(6);
                    let ops: Vec<String> = fr.func.code[lo..fr.pc].iter().map(|o| match o { Op::GetProp(k) | Op::GetMethod(k) | Op::GetGlobal(k) | Op::Str(k) => format!("{o:?}={}", self.str(*k)),
                        Op::GetUp(d, sl) => {
                            let _ = d;
                            let nm: Vec<&str> = self.funcs.iter().filter(|f| f.nslots > *sl as usize).flat_map(|f| f.slot_names.iter().filter(|(i, _)| i == sl).map(|(_, n)| n.as_str())).take(3).collect();
                            format!("{o:?}={nm:?}")
                        } o => format!("{o:?}") }).collect();
                    eprintln!("throw {d} in {names:?} ops {ops:?}");
                    if std::env::var_os("NEXUS_VM_LOCALS").is_some() {
                        { let fr = frames.last().expect("frame"); let lo = fr.pc.saturating_sub(24); for (i, o) in fr.func.code[lo..fr.pc.min(fr.func.code.len())].iter().enumerate() { eprintln!("    {:4} {:?}", lo + i, o); } }
                        let snap: Vec<(String, Vec<Value>)> = frames.iter().rev().take(4).map(|f| (f.func.name.clone(), f.env.slots.borrow().clone())).collect();
                        for (n, slots) in snap {
                            let parts: Vec<String> = slots.iter().take(10).map(|v| { let t = self.describe(*v); t.chars().take(60).collect() }).collect();
                            eprintln!("  frame {n:?}: {parts:?}");
                                        }
                        if let Some(Value::Obj(yo)) = frames.last().and_then(|f| f.env.slots.borrow().get(2).copied()) {
                            let props: Vec<(StrId, PropVal)> = self.objs[yo.0 as usize].props.iter().map(|p| (p.key, p.val)).collect();
                            for (k, pv) in props { if let PropVal::Data(v) = pv { let t = self.describe(v); eprintln!("  y.{} = {}", self.str(k), t.chars().take(80).collect::<String>()); } }
                            if let Some(po) = self.objs[yo.0 as usize].proto { let props: Vec<StrId> = self.objs[po.0 as usize].props.iter().map(|p| p.key).collect(); let ks: Vec<&str> = props.iter().map(|k| self.str(*k)).collect(); eprintln!("  y.proto keys {ks:?}"); }
                        }
                        let g0 = frames.last().and_then(|_| frames.iter().rev().next()).map(|f| f.env.slots.borrow().get(1).copied());
                        if let Some(Some(Value::Obj(go))) = g0 {
                            let props: Vec<(StrId, PropVal)> = self.objs[go.0 as usize].props.iter().map(|p| (p.key, p.val)).collect();
                            for (k, pv) in props {
                                if let PropVal::Data(Value::Obj(o)) = pv {
                                    if let Kind::Array(items) = &self.objs[o.0 as usize].kind {
                                        let items = items.clone();
                                        let d: Vec<String> = items.iter().map(|v| { let t = self.describe(*v); t.chars().take(30).collect() }).collect();
                                        eprintln!("  G.{} = array{:?}", self.str(k), d);
                                    }
                                }
                            }
                        }
                    }
                }
                loop {
                    let fr = frames.last_mut().expect("a frame");
                    if let Some((pc, len)) = fr.handlers.pop() {
                        stack.truncate(len);
                        stack.push(v);
                        fr.pc = pc;
                        break;
                    }
                    frames.pop();
                    if frames.is_empty() {
                        return Err(Throw(v));
                    }
                }
                continue;
            }};
        }
        macro_rules! tri {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(Throw(v)) => throw!(v),
                }
            };
        }
        let prof = PROF_ON.load(std::sync::atomic::Ordering::Relaxed);
        loop {
            let frame = frames.last_mut().expect("a frame");
            // The compiler ends every function with a return, so `pc` stays inside the code.
            debug_assert!(frame.pc < frame.func.code.len());
            let op = unsafe { *frame.func.code.get_unchecked(frame.pc) };
            frame.pc += 1;
            if prof {
                PROF_FN.store(Rc::as_ptr(&frame.func) as usize, std::sync::atomic::Ordering::Relaxed);
                PROF_OP.store(frame.pc - 1, std::sync::atomic::Ordering::Relaxed);
                PROF_OPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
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
                    let v = *stack.last().expect("a value");
                    stack.push(v);
                }
                Op::GetLocal(s) => stack.push(frame.env.slots.borrow()[s as usize]),
                Op::SetLocal(s) => {
                    let v = pop!();
                    // No write barrier: the environment of the running call is young (made by `make_frame`, or
                    // recycled with its flags reset), and no collection happens while a script runs.
                    frame.env.slots.borrow_mut()[s as usize] = v;
                }
                Op::GetUp(d, s) => {
                    let mut e = &frame.env;
                    for _ in 0..d {
                        e = e.parent.as_ref().expect("a parent environment");
                    }
                    stack.push(e.slots.borrow()[s as usize]);
                }
                Op::SetUp(d, s) => {
                    let v = pop!();
                    let mut e = &frame.env;
                    for _ in 0..d {
                        e = e.parent.as_ref().expect("a parent environment");
                    }
                    if e.old.get() {
                        let e2 = e.clone();
                        self.env_written(&e2, v);
                    }
                    e.slots.borrow_mut()[s as usize] = v;
                }
                Op::GetGlobal(k) => {
                    let g = self.global;
                    match self.global_lookup(k) {
                        Some(PropVal::Data(v)) => stack.push(v),
                        Some(PropVal::Accessor { get, .. }) => {
                        let get = acc_val(get);
                            let v = tri!(self.call_value(get, Value::Obj(g), &[]));
                            stack.push(v);
                        }
                        None => {
                            let msg = format!("{} is not defined", self.str(k));
                            let e = self.error("ReferenceError", &msg);
                            throw!(e.0);
                        }
                    }
                }
                Op::TypeOfGlobal(k) => {
                    let g = self.global;
                    let v = match self.lookup(Some(g), k) {
                        Some(PropVal::Data(v)) => v,
                        _ => Value::Undefined,
                    };
                    let t = self.type_of(v);
                    let id = self.intern(t);
                    stack.push(Value::Str(id));
                }
                Op::SetGlobal(k) => {
                    let v = pop!();
                    match self.global_slot(k) {
                        Some(i) if matches!(self.objs[self.global.0 as usize].props[i].val, PropVal::Data(_)) => {
                            self.objs[self.global.0 as usize].props[i].val = PropVal::Data(v);
                        }
                        _ => {
                            let g = Value::Obj(self.global);
                            tri!(self.set_prop(g, k, v));
                        }
                    }
                }
                Op::DeclareGlobal(k) => {
                    let g = self.global;
                    if self.lookup(Some(g), k).is_none() {
                        self.put(g, k, Value::Undefined, true);
                    }
                }
                Op::Add => {
                    let (b, a) = (pop!(), pop!());
                    if let (Value::Num(x), Value::Num(y)) = (a, b) {
                        stack.push(Value::Num(x + y));
                    } else {
                        let r = self.add_values(a, b);
                        stack.push(r);
                    }
                }
                Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Exp => {
                    let (b, a) = (pop!(), pop!());
                    let (x, y) = match (a, b) {
                        (Value::Num(x), Value::Num(y)) => (x, y),
                        _ => (self.to_number(a), self.to_number(b)),
                    };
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
                    let r = if let (Value::Num(x), Value::Num(y)) = (a, b) {
                        match op {
                            Op::Lt => x < y,
                            Op::Gt => x > y,
                            Op::Le => x <= y,
                            _ => x >= y,
                        }
                    } else {
                        match op {
                        Op::Lt => self.less(a, b).unwrap_or(false),
                        Op::Gt => self.less(b, a).unwrap_or(false),
                        Op::Le => self.less(b, a).map_or(false, |x| !x),
                        _ => self.less(a, b).map_or(false, |x| !x),
                        }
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
                Op::InstanceOf => {
                    let (b, a) = (pop!(), pop!());
                    let r = tri!(self.instance_of(a, b));
                    stack.push(Value::Bool(r));
                }
                Op::In => {
                    let (o, k) = (pop!(), pop!());
                    let key = self.to_key(k);
                    let r = tri!(self.has_property(o, key));
                    stack.push(Value::Bool(r));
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
                    let n = if let Value::Num(n) = a { n } else { self.to_number(a) };
                    stack.push(Value::Num(if op == Op::Inc { n + 1.0 } else { n - 1.0 }));
                }
                Op::Jump(t) => frame.pc = t as usize,
                Op::JumpIfFalse(t) => {
                    let v = pop!();
                    let t_ = if let Value::Bool(b) = v { b } else { self.truthy(v) };
                    if !t_ {
                        frame.pc = t as usize;
                    }
                }
                Op::JumpIfNotLt(t) | Op::JumpIfNotGt(t) | Op::JumpIfNotLe(t) | Op::JumpIfNotGe(t) => {
                    let (b, a) = (pop!(), pop!());
                    let r = if let (Value::Num(x), Value::Num(y)) = (a, b) {
                        match op {
                            Op::JumpIfNotLt(_) => x < y,
                            Op::JumpIfNotGt(_) => x > y,
                            Op::JumpIfNotLe(_) => x <= y,
                            _ => x >= y,
                        }
                    } else {
                        match op {
                            Op::JumpIfNotLt(_) => self.less(a, b).unwrap_or(false),
                            Op::JumpIfNotGt(_) => self.less(b, a).unwrap_or(false),
                            Op::JumpIfNotLe(_) => self.less(b, a).map_or(false, |x| !x),
                            _ => self.less(a, b).map_or(false, |x| !x),
                        }
                    };
                    if !r {
                        frame.pc = t as usize;
                    }
                }
                Op::JumpIfNotStrictEq(t) | Op::JumpIfNotStrictNe(t) => {
                    let (b, a) = (pop!(), pop!());
                    let eq = self.strict_eq(a, b);
                    let r = if matches!(op, Op::JumpIfNotStrictEq(_)) { eq } else { !eq };
                    if !r {
                        frame.pc = t as usize;
                    }
                }
                Op::JumpIfTrue(t) => {
                    let v = pop!();
                    if self.truthy(v) {
                        frame.pc = t as usize;
                    }
                }
                Op::JumpIfFalseOrPop(t) => {
                    let v = *stack.last().expect("a value");
                    if !self.truthy(v) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::JumpIfTrueOrPop(t) => {
                    let v = *stack.last().expect("a value");
                    if self.truthy(v) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::JumpIfNotNullishOrPop(t) => {
                    let v = *stack.last().expect("a value");
                    if !matches!(v, Value::Undefined | Value::Null) {
                        frame.pc = t as usize;
                    } else {
                        stack.pop();
                    }
                }
                Op::TryStart(t) => frame.handlers.push((t as usize, stack.len())),
                Op::TryEnd => {
                    frame.handlers.pop();
                }
                Op::Throw => {
                    let v = pop!();
                    throw!(v);
                }
                Op::Closure(idx) => {
                    let env = frame.env.clone();
                    let proto = Some(self.function_proto);
                    let id = self.alloc(Object::new(proto, Kind::Func(Closure { func: idx as usize, env })));
                    stack.push(Value::Obj(id));
                }
                Op::RegExp(p, f) => {
                    let (ps, fs) = (self.str(p).to_string(), self.str(f).to_string());
                    let v = tri!(crate::builtins::make_regexp(self, &ps, &fs));
                    stack.push(v);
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
                    let v = match o {
                        Value::Obj(id) if self.ic_on => {
                            let ic = &frame.func.ic.get_or_init(|| ic_table(frame.func.code.len()))[frame.pc - 1];
                            match self.ic_get(ic, id) {
                                Some(v) => v,
                                None => {
                                    let v = tri!(self.get_prop(o, k));
                                    self.ic_fill_get(ic, id, k);
                                    v
                                }
                            }
                        }
                        _ => tri!(self.get_prop(o, k)),
                    };
                    stack.push(v);
                }
                Op::GetMethod(k) => {
                    let o = pop!();
                    let v = match o {
                        Value::Obj(id) if self.ic_on => {
                            let ic = &frame.func.ic.get_or_init(|| ic_table(frame.func.code.len()))[frame.pc - 1];
                            match self.ic_get(ic, id) {
                                Some(v) => v,
                                None => {
                                    let v = tri!(self.get_prop(o, k));
                                    self.ic_fill_get(ic, id, k);
                                    v
                                }
                            }
                        }
                        _ => tri!(self.get_prop(o, k)),
                    };
                    stack.push(v);
                    stack.push(o);
                }
                Op::SetProp(k) => {
                    let (v, o) = (pop!(), pop!());
                    match o {
                        Value::Obj(id) if self.ic_on => {
                            let ic = &frame.func.ic.get_or_init(|| ic_table(frame.func.code.len()))[frame.pc - 1];
                            if !self.ic_set(ic, id, v) {
                                tri!(self.set_prop(o, k, v));
                                self.ic_fill_set(ic, id, k);
                            }
                        }
                        _ => tri!(self.set_prop(o, k, v)),
                    }
                    stack.push(v);
                }
                Op::GetElem => {
                    let (k, o) = (pop!(), pop!());
                    let v = tri!(self.get_elem(o, k));
                    stack.push(v);
                }
                Op::SetElem => {
                    let (v, k, o) = (pop!(), pop!(), pop!());
                    tri!(self.set_elem(o, k, v));
                    stack.push(v);
                }
                Op::InitProp(k) => {
                    let v = pop!();
                    let Value::Obj(o) = *stack.last().expect("an object") else { unreachable!() };
                    self.put(o, k, v, true);
                }
                Op::InitElem => {
                    let (v, k) = (pop!(), pop!());
                    let Value::Obj(o) = *stack.last().expect("an object") else { unreachable!() };
                    let key = self.to_key(k);
                    self.put(o, key, v, true);
                }
                Op::InitAccessor(k, is_setter) => {
                    let f = pop!();
                    let Value::Obj(o) = *stack.last().expect("an object") else { unreachable!() };
                    self.init_accessor(o, k, f, is_setter);
                }
                Op::DeleteProp(k) => {
                    let o = pop!();
                    let r = self.delete_prop(o, k);
                    stack.push(Value::Bool(r));
                }
                Op::DeleteElem => {
                    let (k, o) = (pop!(), pop!());
                    let key = self.to_key(k);
                    let r = self.delete_prop(o, key);
                    stack.push(Value::Bool(r));
                }
                Op::Keys => {
                    let o = pop!();
                    let keys = match o {
                        Value::Undefined | Value::Null => Vec::new(),
                        other => self.enumerable_keys(other),
                    };
                    let a = self.new_array(keys);
                    stack.push(Value::Obj(a));
                }
                Op::Call(argc) | Op::New(argc) => {
                    let construct = matches!(op, Op::New(_));
                    let mut argc = argc as usize;
                    let base = stack.len() - argc - 2;
                    if !construct {
                        // `f.call(t, ...)` and `f.apply(t, list)` become a direct call of `f`: no native frame, no nested interpreter.
                        loop {
                            let Value::Obj(cid) = stack[base] else { break };
                            let Kind::Native(nf) = &self.objs[cid.0 as usize].kind else { break };
                            let nf = *nf as usize;
                            let target = stack[base + 1];
                            if (nf != crate::builtins::fn_call as usize && nf != crate::builtins::fn_apply as usize) || !self.is_callable(target) {
                                break;
                            }
                            if nf == crate::builtins::fn_call as usize {
                                stack[base] = target;
                                if argc == 0 {
                                    stack[base + 1] = Value::Undefined;
                                } else {
                                    stack[base + 1] = stack[base + 2];
                                    stack.remove(base + 2);
                                    argc -= 1;
                                }
                            } else {
                                let this_arg = if argc >= 1 { stack[base + 2] } else { Value::Undefined };
                                let list: Option<Vec<Value>> = if argc < 2 || matches!(stack[base + 3], Value::Undefined | Value::Null) {
                                    Some(Vec::new())
                                } else if let Value::Obj(aid) = stack[base + 3] {
                                    match &self.objs[aid.0 as usize].kind {
                                        Kind::Array(items) => Some(items.iter().map(|&v| if v == Value::Hole { Value::Undefined } else { v }).collect()),
                                        _ => None,
                                    }
                                } else {
                                    None
                                };
                                let Some(list) = list else { break };
                                stack.truncate(base);
                                stack.push(target);
                                stack.push(this_arg);
                                argc = list.len();
                                stack.extend(list);
                            }
                        }
                    }
                    let (callee, this) = (stack[base], stack[base + 1]);
                    let Value::Obj(cid) = callee else {
                        let hint = frame.func.code[..frame.pc].iter().rev().find_map(|o| match o {
                            Op::GetMethod(k) | Op::GetProp(k) | Op::GetGlobal(k) => Some(self.str(*k).to_string()),
                            _ => None,
                        });
                        let msg = format!("{} is not a function", hint.unwrap_or_else(|| self.display(callee)));
                        let e = self.type_error(&msg);
                        throw!(e.0);
                    };
                    match &self.objs[cid.0 as usize].kind {
                        Kind::Func(c) => {
                            let (fidx, penv) = (c.func, c.env.clone());
                            if frames.len() >= MAX_FRAMES {
                                let e = self.error("RangeError", "Maximum call stack size exceeded");
                                throw!(e.0);
                            }
                            let this = if construct {
                                let pk = self.k_prototype;
                                let p = tri!(self.get_prop(callee, pk));
                                let obj = self.new_object();
                                if let Value::Obj(pid) = p {
                                    self.objs[obj.0 as usize].proto = Some(pid);
                                }
                                Value::Obj(obj)
                            } else {
                                this
                            };
                            let new_frame = self.make_frame(fidx, penv, this, &stack[base + 2..], base, construct.then_some(this));
                            if self.jit_on {
                                if let Some(r) = self.try_jit(&new_frame) {
                                    stack.truncate(base);
                                    let v = tri!(r);
                                    let v = self.finish_native(new_frame, v);
                                    stack.push(v);
                                    continue;
                                }
                            }
                            stack.truncate(base);
                            frames.push(new_frame);
                        }
                        Kind::Native(_) | Kind::Bound { .. } => {
                            let args = &stack[base + 2..];
                            let r = if construct && matches!(self.objs[cid.0 as usize].kind, Kind::Bound { .. }) {
                                // `new` on a bound function constructs its target.
                                let Kind::Bound { target, args: ba, .. } = &self.objs[cid.0 as usize].kind else { unreachable!() };
                                let (target, mut all) = (*target, ba.clone());
                                all.extend_from_slice(args);
                                self.construct_value(target, &all)
                            } else {
                                self.call_value(callee, this, args)
                            };
                            stack.truncate(base);
                            let r = tri!(r);
                            stack.push(r);
                        }
                        _ => {
                            let msg = format!("{} is not a function", self.display(callee));
                            let e = self.type_error(&msg);
                            throw!(e.0);
                        }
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
                    // No closure took the environment: its slot vector serves the next call.
                    let mut env = fr.env;
                    if self.env_pool.len() < 512 {
                        if let Some(m) = Rc::get_mut(&mut env) {
                            m.parent = None;
                            self.env_pool.push(env);
                        }
                    }
                    if frames.is_empty() {
                        return Ok(v);
                    }
                    stack.push(v);
                }
            }
        }
    }
}

impl Vm {
    /// Stores a data property by name key, as `Object.defineProperty` does (also on array indices).
    pub(crate) fn set_elem_data(&mut self, id: ObjId, k: StrId, v: Value, enumerable: bool) {
        if let (Kind::Array(items), Some(i)) = (&mut self.objs[id.0 as usize].kind, index_of(&self.strs[k.0 as usize])) {
            if i >= items.len() {
                items.resize(i + 1, Value::Hole);
            }
            items[i] = v;
            return;
        }
        self.put(id, k, v, enumerable);
    }

    pub(crate) fn lookup_global(&mut self, name: &str) -> Value {
        let k = self.intern(name);
        match self.lookup(Some(self.global), k) {
            Some(PropVal::Data(v)) => v,
            _ => Value::Undefined,
        }
    }

    pub(crate) fn new_string_value(&mut self, s: &str) -> Value {
        self.new_string(s.to_string())
    }
}

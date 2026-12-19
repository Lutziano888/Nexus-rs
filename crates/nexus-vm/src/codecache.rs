//! Code cache on disk: the compiled bytecode of a script, keyed by a hash of the script text.
//!
//! A [`FuncProto`] refers to interned strings by [`StrId`] (an index into the arena of one [`Vm`]) and to inner
//! functions by their index in the function table of that `Vm`; neither survives a restart. The file therefore carries
//! its own string table, and `Closure` targets are stored relative to the first function of the script. Loading
//! interns the strings again and rebases the targets.
//!
//! Off with `NEXUS_CODE_CACHE=0`. The directory is [`set_code_cache_dir`] (the app: `<data>/cache`), else
//! `NEXUS_CACHE_DIR`; the files live in its `code` subdirectory. The total size is capped (`NEXUS_CODE_CACHE_MB`,
//! default 256); the oldest files go first. A file that is corrupt, truncated or written by another format version is
//! deleted and counts as a miss.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::compile::{FuncProto, Op};
use crate::value::StrId;
use crate::vm::{FxMap, Vm};

/// Bump when the file layout changes. (Changes to the compiler itself are caught by hashing `compile.rs`.)
const FORMAT: u32 = 1;
const MAGIC: &[u8; 4] = b"NXVC";
/// Scripts shorter than this are compiled every time: reading a file costs more than compiling them.
const MIN_SOURCE: usize = 4096;
/// Scripts of this size or more are stored on their second sighting only (`NEXUS_CODE_CACHE_SEEN=0`: at once).
const LARGE: usize = 512 * 1024;
/// How many keys of large scripts that were seen once are remembered.
const SEEN_MAX: usize = 2048;
const HEADER: usize = 4 + 4 + 16 + 8 + 4 + 4 + 4;

static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Where the code cache lives (its files go to the `code` subdirectory). Without it `NEXUS_CACHE_DIR` is used.
pub fn set_code_cache_dir(dir: PathBuf) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

/// What the cache did so far in this process.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CodeCacheStats {
    pub hits: u64,
    pub misses: u64,
    /// Files that were corrupt or from another version (deleted, counted as a miss too).
    pub stale: u64,
    pub written: u64,
    pub evicted: u64,
    /// Time spent loading the hits, microseconds.
    pub load_us: u64,
    /// What compiling those hits had cost when they were stored, minus the load time (never negative per file).
    pub saved_us: u64,
    /// Time spent compiling the misses and writing their files.
    pub miss_us: u64,
}

impl std::fmt::Display for CodeCacheStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "code cache: {} hit, {} miss ({} stale), {} written, {} evicted; loading hits {:.1} ms, saved ~{:.1} ms; misses took {:.1} ms",
            self.hits,
            self.misses,
            self.stale,
            self.written,
            self.evicted,
            self.load_us as f64 / 1000.0,
            self.saved_us as f64 / 1000.0,
            self.miss_us as f64 / 1000.0
        )
    }
}

static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
static STALE: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static EVICTED: AtomicU64 = AtomicU64::new(0);
static LOAD_US: AtomicU64 = AtomicU64::new(0);
static SAVED_US: AtomicU64 = AtomicU64::new(0);
static MISS_US: AtomicU64 = AtomicU64::new(0);
/// Bytes in the directory as far as this process knows (`usize::MAX`: not scanned yet).
static DIR_BYTES: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn code_cache_stats() -> CodeCacheStats {
    CodeCacheStats {
        hits: HITS.load(Relaxed),
        misses: MISSES.load(Relaxed),
        stale: STALE.load(Relaxed),
        written: WRITTEN.load(Relaxed),
        evicted: EVICTED.load(Relaxed),
        load_us: LOAD_US.load(Relaxed),
        saved_us: SAVED_US.load(Relaxed),
        miss_us: MISS_US.load(Relaxed),
    }
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("NEXUS_CODE_CACHE").map(|v| v != "0").unwrap_or(true)
            // The trace and disassembly switches change what the compiler records or prints.
            && std::env::var_os("NEXUS_VM_TRACE").is_none()
            && std::env::var_os("NEXUS_VM_DISASM").is_none()
    })
}

fn max_bytes() -> usize {
    let mb = std::env::var("NEXUS_CODE_CACHE_MB").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(256.0);
    (mb * (1 << 20) as f64) as usize
}

fn cache_dir() -> Option<PathBuf> {
    let d = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone().or_else(|| std::env::var_os("NEXUS_CACHE_DIR").map(PathBuf::from))?;
    Some(d.join("code"))
}

fn report() -> bool {
    static R: OnceLock<bool> = OnceLock::new();
    *R.get_or_init(|| std::env::var_os("NEXUS_JS_CONSOLE").is_some())
}

// ---- hashing ----

fn fold(a: u64, b: u64) -> u64 {
    let p = (a as u128).wrapping_mul(b as u128);
    (p as u64) ^ ((p >> 64) as u64)
}

/// A 64-bit hash of `data` (a folded multiply per 8 bytes). Not cryptographic; two seeds make a 128-bit cache key.
fn hash64(data: &[u8], seed: u64) -> u64 {
    const K: [u64; 3] = [0x9e37_79b9_7f4a_7c15, 0xbf58_476d_1ce4_e5b9, 0x94d0_49bb_1331_11eb];
    let mut h = seed ^ K[0];
    let mut chunks = data.chunks_exact(8);
    for c in &mut chunks {
        h = fold(h ^ u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]), K[1]);
    }
    let mut tail = [0u8; 8];
    let rest = chunks.remainder();
    tail[..rest.len()].copy_from_slice(rest);
    h = fold(h ^ u64::from_le_bytes(tail) ^ ((rest.len() as u64) << 56), K[2]);
    fold(h ^ data.len() as u64, K[1])
}

pub(crate) fn key_of(source: &str) -> [u8; 16] {
    let b = source.as_bytes();
    let mut k = [0u8; 16];
    k[..8].copy_from_slice(&hash64(b, 0x1234_5678_9abc_def0).to_le_bytes());
    k[8..].copy_from_slice(&hash64(b, 0x0fed_cba9_8765_4321).to_le_bytes());
    k
}

/// Version stamp of the file format and of the compiler that made the bytecode.
fn version() -> u32 {
    static V: OnceLock<u32> = OnceLock::new();
    *V.get_or_init(|| {
        let h = hash64(include_str!("compile.rs").as_bytes(), FORMAT as u64);
        (h as u32) ^ ((h >> 32) as u32)
    })
}

// ---- encoding ----

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, b: u8) {
        self.buf.push(b);
    }
    fn var(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.buf.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.buf.push(v as u8);
    }
    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.var(b.len() as u64);
        self.buf.extend_from_slice(b);
    }
}

/// Numbers the strings of a script in the order they are first used.
struct StrMap {
    ids: FxMap<StrId, u32>,
    order: Vec<StrId>,
}

impl StrMap {
    fn id(&mut self, s: StrId) -> u32 {
        if let Some(&i) = self.ids.get(&s) {
            return i;
        }
        let i = self.order.len() as u32;
        self.ids.insert(s, i);
        self.order.push(s);
        i
    }
}

fn encode_op(w: &mut Writer, op: Op, strmap: &mut StrMap, base: u32) {
    match op {
        Op::Undef => { w.u8(0); }
        Op::Null => { w.u8(1); }
        Op::True => { w.u8(2); }
        Op::False => { w.u8(3); }
        Op::Num(a0) => { w.u8(4); w.f64(a0); }
        Op::Str(a0) => { w.u8(5); w.var(strmap.id(a0) as u64); }
        Op::Pop => { w.u8(6); }
        Op::Dup => { w.u8(7); }
        Op::GetLocal(a0) => { w.u8(8); w.var(a0 as u64); }
        Op::SetLocal(a0) => { w.u8(9); w.var(a0 as u64); }
        Op::GetUp(a0, a1) => { w.u8(10); w.var(a0 as u64); w.var(a1 as u64); }
        Op::SetUp(a0, a1) => { w.u8(11); w.var(a0 as u64); w.var(a1 as u64); }
        Op::GetGlobal(a0) => { w.u8(12); w.var(strmap.id(a0) as u64); }
        Op::SetGlobal(a0) => { w.u8(13); w.var(strmap.id(a0) as u64); }
        Op::Add => { w.u8(14); }
        Op::Sub => { w.u8(15); }
        Op::Mul => { w.u8(16); }
        Op::Div => { w.u8(17); }
        Op::Mod => { w.u8(18); }
        Op::Exp => { w.u8(19); }
        Op::Lt => { w.u8(20); }
        Op::Gt => { w.u8(21); }
        Op::Le => { w.u8(22); }
        Op::Ge => { w.u8(23); }
        Op::Eq => { w.u8(24); }
        Op::Ne => { w.u8(25); }
        Op::StrictEq => { w.u8(26); }
        Op::StrictNe => { w.u8(27); }
        Op::BitAnd => { w.u8(28); }
        Op::BitOr => { w.u8(29); }
        Op::BitXor => { w.u8(30); }
        Op::Shl => { w.u8(31); }
        Op::Shr => { w.u8(32); }
        Op::UShr => { w.u8(33); }
        Op::Neg => { w.u8(34); }
        Op::Plus => { w.u8(35); }
        Op::Not => { w.u8(36); }
        Op::BitNot => { w.u8(37); }
        Op::TypeOf => { w.u8(38); }
        Op::Inc => { w.u8(39); }
        Op::Dec => { w.u8(40); }
        Op::ToNum => { w.u8(41); }
        Op::Jump(a0) => { w.u8(42); w.var(a0 as u64); }
        Op::JumpIfFalse(a0) => { w.u8(43); w.var(a0 as u64); }
        Op::JumpIfNotLt(a0) => { w.u8(44); w.var(a0 as u64); }
        Op::JumpIfNotGt(a0) => { w.u8(45); w.var(a0 as u64); }
        Op::JumpIfNotLe(a0) => { w.u8(46); w.var(a0 as u64); }
        Op::JumpIfNotGe(a0) => { w.u8(47); w.var(a0 as u64); }
        Op::JumpIfNotStrictEq(a0) => { w.u8(48); w.var(a0 as u64); }
        Op::JumpIfNotStrictNe(a0) => { w.u8(49); w.var(a0 as u64); }
        Op::JumpIfFalseOrPop(a0) => { w.u8(50); w.var(a0 as u64); }
        Op::JumpIfTrueOrPop(a0) => { w.u8(51); w.var(a0 as u64); }
        Op::JumpIfNotNullishOrPop(a0) => { w.u8(52); w.var(a0 as u64); }
        Op::Call(a0) => { w.u8(53); w.var(a0 as u64); }
        Op::New(a0) => { w.u8(54); w.var(a0 as u64); }
        Op::Return => { w.u8(55); }
        Op::Closure(a0) => { w.u8(56); w.var(a0.wrapping_sub(base) as u64); }
        Op::NewObject => { w.u8(57); }
        Op::NewArray(a0) => { w.u8(58); w.var(a0 as u64); }
        Op::SetProp(a0) => { w.u8(59); w.var(strmap.id(a0) as u64); }
        Op::GetProp(a0) => { w.u8(60); w.var(strmap.id(a0) as u64); }
        Op::GetMethod(a0) => { w.u8(61); w.var(strmap.id(a0) as u64); }
        Op::GetElem => { w.u8(62); }
        Op::SetElem => { w.u8(63); }
        Op::InitProp(a0) => { w.u8(64); w.var(strmap.id(a0) as u64); }
        Op::InitElem => { w.u8(65); }
        Op::JumpIfTrue(a0) => { w.u8(66); w.var(a0 as u64); }
        Op::InstanceOf => { w.u8(67); }
        Op::In => { w.u8(68); }
        Op::DeleteProp(a0) => { w.u8(69); w.var(strmap.id(a0) as u64); }
        Op::DeleteElem => { w.u8(70); }
        Op::Keys => { w.u8(71); }
        Op::TryStart(a0) => { w.u8(72); w.var(a0 as u64); }
        Op::TryEnd => { w.u8(73); }
        Op::Throw => { w.u8(74); }
        Op::TypeOfGlobal(a0) => { w.u8(75); w.var(strmap.id(a0) as u64); }
        Op::DeclareGlobal(a0) => { w.u8(76); w.var(strmap.id(a0) as u64); }
        Op::InitAccessor(a0, a1) => { w.u8(77); w.var(strmap.id(a0) as u64); w.u8(a1 as u8); }
        Op::RegExp(a0, a1) => { w.u8(78); w.var(strmap.id(a0) as u64); w.var(strmap.id(a1) as u64); }
    }
}

fn encode(vm: &Vm, source: &str, base: usize, compile_us: u32) -> Vec<u8> {
    let n = vm.func_count() - base;
    let mut strmap = StrMap { ids: FxMap::default(), order: Vec::new() };
    let mut body = Writer { buf: Vec::with_capacity(source.len()) };
    for i in 0..n {
        let f = vm.func_at(base + i);
        body.bytes(f.name.as_bytes());
        body.var(f.nslots as u64);
        body.var(f.nparams as u64);
        body.u8(f.is_arrow as u8);
        body.var(f.arguments_slot.map_or(0, |s| s as u64 + 1));
        body.var(f.code.len() as u64);
        for &op in &f.code {
            encode_op(&mut body, op, &mut strmap, base as u32);
        }
    }
    let mut w = Writer { buf: Vec::with_capacity(body.buf.len() + HEADER + 4096) };
    w.buf.extend_from_slice(MAGIC);
    w.buf.extend_from_slice(&version().to_le_bytes());
    w.buf.extend_from_slice(&key_of(source));
    w.buf.extend_from_slice(&(source.len() as u64).to_le_bytes());
    w.buf.extend_from_slice(&compile_us.to_le_bytes());
    w.buf.extend_from_slice(&(n as u32).to_le_bytes());
    w.buf.extend_from_slice(&(strmap.order.len() as u32).to_le_bytes());
    for &s in &strmap.order {
        w.bytes(vm.str(s).as_bytes());
    }
    w.buf.extend_from_slice(&body.buf);
    let sum = hash64(&w.buf, 0xc0de_cace);
    w.buf.extend_from_slice(&sum.to_le_bytes());
    w.buf
}

// ---- decoding ----

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.at)?;
        self.at += 1;
        Some(v)
    }
    fn var(&mut self) -> Option<u64> {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = self.u8()?;
            if shift > 63 {
                return None;
            }
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
        }
    }
    fn f64(&mut self) -> Option<f64> {
        let s = self.b.get(self.at..self.at + 8)?;
        self.at += 8;
        Some(f64::from_bits(u64::from_le_bytes(s.try_into().ok()?)))
    }
    fn bytes(&mut self) -> Option<&[u8]> {
        let n = self.var()? as usize;
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
}

fn decode_op(r: &mut Reader, strs: &[StrId], nfuncs: u32) -> Option<Op> {
    Some(match r.u8()? {
        0 => Op::Undef,
        1 => Op::Null,
        2 => Op::True,
        3 => Op::False,
        4 => Op::Num(r.f64()?),
        5 => Op::Str(strs.get(r.var()? as usize).copied()?),
        6 => Op::Pop,
        7 => Op::Dup,
        8 => Op::GetLocal(r.var()? as u32),
        9 => Op::SetLocal(r.var()? as u32),
        10 => Op::GetUp(r.var()? as u32, r.var()? as u32),
        11 => Op::SetUp(r.var()? as u32, r.var()? as u32),
        12 => Op::GetGlobal(strs.get(r.var()? as usize).copied()?),
        13 => Op::SetGlobal(strs.get(r.var()? as usize).copied()?),
        14 => Op::Add,
        15 => Op::Sub,
        16 => Op::Mul,
        17 => Op::Div,
        18 => Op::Mod,
        19 => Op::Exp,
        20 => Op::Lt,
        21 => Op::Gt,
        22 => Op::Le,
        23 => Op::Ge,
        24 => Op::Eq,
        25 => Op::Ne,
        26 => Op::StrictEq,
        27 => Op::StrictNe,
        28 => Op::BitAnd,
        29 => Op::BitOr,
        30 => Op::BitXor,
        31 => Op::Shl,
        32 => Op::Shr,
        33 => Op::UShr,
        34 => Op::Neg,
        35 => Op::Plus,
        36 => Op::Not,
        37 => Op::BitNot,
        38 => Op::TypeOf,
        39 => Op::Inc,
        40 => Op::Dec,
        41 => Op::ToNum,
        42 => Op::Jump(r.var()? as u32),
        43 => Op::JumpIfFalse(r.var()? as u32),
        44 => Op::JumpIfNotLt(r.var()? as u32),
        45 => Op::JumpIfNotGt(r.var()? as u32),
        46 => Op::JumpIfNotLe(r.var()? as u32),
        47 => Op::JumpIfNotGe(r.var()? as u32),
        48 => Op::JumpIfNotStrictEq(r.var()? as u32),
        49 => Op::JumpIfNotStrictNe(r.var()? as u32),
        50 => Op::JumpIfFalseOrPop(r.var()? as u32),
        51 => Op::JumpIfTrueOrPop(r.var()? as u32),
        52 => Op::JumpIfNotNullishOrPop(r.var()? as u32),
        53 => Op::Call(r.var()? as u32),
        54 => Op::New(r.var()? as u32),
        55 => Op::Return,
        56 => { let t = r.var()? as u32; if t >= nfuncs { return None; } Op::Closure(t) }
        57 => Op::NewObject,
        58 => Op::NewArray(r.var()? as u32),
        59 => Op::SetProp(strs.get(r.var()? as usize).copied()?),
        60 => Op::GetProp(strs.get(r.var()? as usize).copied()?),
        61 => Op::GetMethod(strs.get(r.var()? as usize).copied()?),
        62 => Op::GetElem,
        63 => Op::SetElem,
        64 => Op::InitProp(strs.get(r.var()? as usize).copied()?),
        65 => Op::InitElem,
        66 => Op::JumpIfTrue(r.var()? as u32),
        67 => Op::InstanceOf,
        68 => Op::In,
        69 => Op::DeleteProp(strs.get(r.var()? as usize).copied()?),
        70 => Op::DeleteElem,
        71 => Op::Keys,
        72 => Op::TryStart(r.var()? as u32),
        73 => Op::TryEnd,
        74 => Op::Throw,
        75 => Op::TypeOfGlobal(strs.get(r.var()? as usize).copied()?),
        76 => Op::DeclareGlobal(strs.get(r.var()? as usize).copied()?),
        77 => Op::InitAccessor(strs.get(r.var()? as usize).copied()?, r.u8()? != 0),
        78 => Op::RegExp(strs.get(r.var()? as usize).copied()?, strs.get(r.var()? as usize).copied()?),
        _ => return None,
    })
}

fn jump_target(op: &Op) -> Option<u32> {
    match *op {
        Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfNotLt(t) | Op::JumpIfNotGt(t) | Op::JumpIfNotLe(t) | Op::JumpIfNotGe(t) | Op::JumpIfNotStrictEq(t) | Op::JumpIfNotStrictNe(t) | Op::JumpIfFalseOrPop(t) | Op::JumpIfTrueOrPop(t) | Op::JumpIfNotNullishOrPop(t) | Op::JumpIfTrue(t) | Op::TryStart(t) => Some(t),
        _ => None,
    }
}

/// The functions of a cache file (with `Closure` targets relative to the first one), or `None` when the file does not
/// belong to `source` / this version or is damaged. `Some((funcs, compile_us))`.
fn decode(vm: &mut Vm, data: &[u8], source: &str) -> Option<(Vec<FuncProto>, u32)> {
    if data.len() < HEADER + 8 || &data[..4] != MAGIC {
        return None;
    }
    let (payload, tail) = data.split_at(data.len() - 8);
    if hash64(payload, 0xc0de_cace).to_le_bytes() != tail {
        return None;
    }
    if payload[4..8] != version().to_le_bytes() || payload[8..24] != key_of(source) || payload[24..32] != (source.len() as u64).to_le_bytes() {
        return None;
    }
    let compile_us = u32::from_le_bytes(payload[32..36].try_into().ok()?);
    let nfuncs = u32::from_le_bytes(payload[36..40].try_into().ok()?);
    let nstrs = u32::from_le_bytes(payload[40..44].try_into().ok()?) as usize;
    let mut r = Reader { b: payload, at: HEADER };
    if nfuncs == 0 || nstrs > payload.len() {
        return None;
    }
    let mut strs = Vec::with_capacity(nstrs);
    for _ in 0..nstrs {
        strs.push(vm.intern(std::str::from_utf8(r.bytes()?).ok()?));
    }
    let mut funcs = Vec::with_capacity(nfuncs as usize);
    for _ in 0..nfuncs {
        let name = std::str::from_utf8(r.bytes()?).ok()?.to_string();
        let nslots = r.var()? as usize;
        let nparams = r.var()? as usize;
        let is_arrow = r.u8()? != 0;
        let args = r.var()?;
        let arguments_slot = if args == 0 { None } else { Some((args - 1) as u32) };
        let n = r.var()? as usize;
        if n > payload.len() || nslots > 1 << 24 {
            return None;
        }
        let mut code = Vec::with_capacity(n);
        for _ in 0..n {
            code.push(decode_op(&mut r, &strs, nfuncs)?);
        }
        if code.iter().any(|o| jump_target(o).is_some_and(|t| t as usize > code.len())) {
            return None;
        }
        funcs.push(FuncProto { name, code, nslots, nparams, is_arrow, arguments_slot, slot_names: Vec::new(), lazy: None, ic: Default::default(), jit: Default::default() });
    }
    if r.at != payload.len() {
        return None;
    }
    Some((funcs, compile_us))
}

// ---- files and the size cap ----

fn file_name(key: &[u8; 16]) -> String {
    let mut s = String::with_capacity(36);
    for b in key {
        s.push_str(&format!("{b:02x}"));
    }
    s.push_str(".nxc");
    s
}

fn write_file(dir: &Path, key: &[u8; 16], data: &[u8]) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".tmp-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
    let r = std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, dir.join(file_name(key))));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Deletes the oldest files until the directory is down to three quarters of the cap.
fn trim(dir: &Path, cap: usize) {
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    files.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), p));
                }
            }
        }
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    let goal = (cap as u64) / 4 * 3;
    for (_, len, p) in files {
        if total <= goal {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            EVICTED.fetch_add(1, Relaxed);
        }
        total = total.saturating_sub(len);
    }
    DIR_BYTES.store(total as usize, Relaxed);
}

fn account(dir: &Path, added: usize) {
    let cap = max_bytes();
    let known = DIR_BYTES.load(Relaxed);
    if known == usize::MAX {
        trim(dir, cap);
    } else {
        DIR_BYTES.store(known.saturating_add(added), Relaxed);
    }
    if DIR_BYTES.load(Relaxed) > cap {
        trim(dir, cap);
    }
}

/// Whether the large script with this key was seen before (this call counts as a sighting).
fn seen_before(dir: &Path, key: &[u8; 16]) -> bool {
    if std::env::var("NEXUS_CODE_CACHE_SEEN").is_ok_and(|v| v == "0") {
        return true;
    }
    let path = dir.join("seen.idx");
    let mut keys = std::fs::read(&path).unwrap_or_default();
    keys.truncate(keys.len() / 16 * 16);
    if keys.chunks_exact(16).any(|k| k == key) {
        return true;
    }
    keys.extend_from_slice(key);
    let skip = (keys.len() / 16).saturating_sub(SEEN_MAX) * 16;
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&path, &keys[skip..]);
    false
}

/// Compiles `source`, through the disk cache when there is one. Returns the index of the main function.
/// Is there a stored result for exactly this text? (Then nothing needs parsing.)
pub(crate) fn is_stored(source: &str) -> bool {
    if !enabled() || source.len() < MIN_SOURCE {
        return false;
    }
    cache_dir().map_or(false, |d| d.join(file_name(&key_of(source))).exists())
}

pub(crate) fn compile_cached(vm: &mut Vm, source: &str) -> Result<usize, String> {
    let dir = match cache_dir() {
        Some(d) if enabled() && source.len() >= MIN_SOURCE => d,
        _ => return crate::compile::compile(vm, source),
    };
    let key = key_of(source);
    let path = dir.join(file_name(&key));
    let t0 = Instant::now();
    if let Ok(data) = std::fs::read(&path) {
        match decode(vm, &data, source) {
            Some((funcs, compile_us)) => {
                let base = vm.func_count();
                let n = funcs.len();
                for mut f in funcs {
                    for op in &mut f.code {
                        if let Op::Closure(t) = op {
                            *t += base as u32;
                        }
                    }
                    vm.add_func(f);
                }
                let us = t0.elapsed().as_micros() as u64;
                HITS.fetch_add(1, Relaxed);
                LOAD_US.fetch_add(us, Relaxed);
                SAVED_US.fetch_add((compile_us as u64).saturating_sub(us), Relaxed);
                if report() {
                    eprintln!("code cache: hit  {} {:5} KB script, {:5} KB file, loaded in {:.1} ms (compiling took {:.1} ms)", &file_name(&key)[..8], source.len() / 1024, data.len() / 1024, us as f64 / 1000.0, compile_us as f64 / 1000.0);
                }
                // Keeps the file young for the size cap (oldest go first).
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                }
                return Ok(base + n - 1);
            }
            None => {
                STALE.fetch_add(1, Relaxed);
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    MISSES.fetch_add(1, Relaxed);
    let base = vm.func_count();
    // A large script is stored only the second time it is seen: some bundles (YouTube without cookies) differ on every
    // load and would only fill the disk with files nobody reads again. What is stored is compiled in full; what is
    // not may be compiled lazily (function bodies on their first call), which a file could not hold.
    let wrote = source.len() < LARGE || seen_before(&dir, &key);
    let t1 = Instant::now();
    let pre_us = t1.duration_since(t0).as_micros();
    let main = crate::compile::compile_mode(vm, source, !wrote && crate::compile::lazy_wanted(source.len()))?;
    let compile_us = t1.elapsed().as_micros().min(u32::MAX as u128) as u32;
    let data = if wrote { encode(vm, source, base, compile_us) } else { Vec::new() };
    if wrote {
        match write_file(&dir, &key, &data) {
            Ok(()) => {
                WRITTEN.fetch_add(1, Relaxed);
                account(&dir, data.len());
            }
            Err(e) => {
                if report() {
                    eprintln!("code cache: could not write {}: {e}", path.display());
                }
            }
        }
    }
    let us = t0.elapsed().as_micros() as u64;
    MISS_US.fetch_add(us, Relaxed);
    if report() {
        eprintln!("code cache: miss {} {:5} KB script, compiled in {:.1} ms (before {:.1} ms), {}, total {:.1} ms", &file_name(&key)[..8], source.len() / 1024, compile_us as f64 / 1000.0, pre_us as f64 / 1000.0, if wrote { format!("{:5} KB file written", data.len() / 1024) } else { "not stored (first sight of a large script)".to_string() }, us as f64 / 1000.0);
    }
    Ok(main)
}

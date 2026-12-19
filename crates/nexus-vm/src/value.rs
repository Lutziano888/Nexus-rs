/// A string in the arena of the [`crate::Vm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StrId(pub u32);

/// An object in the arena of the [`crate::Vm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjId(pub u32);

/// A JavaScript value: small, `Copy`, no pointers (strings and objects are handles).
/// `repr(u8)`: the tag is the first byte (Undefined 0, Null 1, Bool 2, Num 3, Str 4, Obj 5, Hole 6), a `Bool` follows at
/// offset 1, a `Str` / `Obj` handle at offset 4 and a `Num` at offset 8. The JIT (`jit.rs`) relies on it (test `value_layout`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(StrId),
    Obj(ObjId),
    /// An empty array slot (`Array(3)`): never seen by scripts, reads give `undefined`, iteration skips it.
    Hole,
}

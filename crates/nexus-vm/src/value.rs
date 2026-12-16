/// A string in the arena of the [`crate::Vm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StrId(pub u32);

/// An object in the arena of the [`crate::Vm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjId(pub u32);

/// A JavaScript value: small, `Copy`, no pointers (strings and objects are handles).
#[derive(Clone, Copy, Debug, PartialEq)]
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

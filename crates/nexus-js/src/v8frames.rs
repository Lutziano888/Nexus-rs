//! Frames: several script realms in one page (part of `v8host.rs`).
//!
//! The natives keep their state in thread locals (`ST`, `V`, the lent document), which belong to one realm: the active
//! one. When a script calls over a frame's border (`parent.document.body`), the state is exchanged for that call
//! ([`native`]). Who may cross is decided here by origin, not by the scripts. The frames themselves (documents, sizes,
//! loading) are the engine's, reached through [`FrameHost`]; a frame is named by its number, `0` is the page.

use std::cell::{Cell, RefCell};
use nexus_vm::{FxMap as HashMap, FxSet as HashSet};

use nexus_dom::{Document, NodeId};
use nexus_v8::v8;

use crate::frame_host::FrameHost;

use nexus_v8::v8::{ValueDeserializerHelper as _, ValueSerializerHelper as _};

use super::super::{dirty, LayoutOut, St, VmRealm, DOC, ST};
use super::{arg_str, def, mark, mark_of, node_of, string, wrap, Args, Ret, V8Realm, V8St, CE_NAMES, V};

/// The state of a realm that is not the active one.
struct Slot {
    st: St,
    v: V8St,
    doc: *mut Document,
    names: HashSet<String>,
}

struct Info {
    context: v8::Global<v8::Context>,
    frame: u32,
}

thread_local! {
    /// There is more than one realm: natives have to look whose they are.
    static MANY: Cell<bool> = const { Cell::new(false) };
    static ACTIVE: Cell<u32> = const { Cell::new(0) };
    /// The realm of the page itself.
    static MAIN: Cell<u32> = const { Cell::new(0) };
    static SLOTS: RefCell<HashMap<u32, Slot>> = RefCell::new(HashMap::default());
    static REALMS: RefCell<HashMap<u32, Info>> = RefCell::new(HashMap::default());
    /// Every realm made on this thread.
    static MADE: RefCell<HashSet<u32>> = RefCell::new(HashSet::default());
    /// The two realms each channel between windows leads to.
    static WIRES: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
    static HOST: Cell<Option<&'static dyn FrameHost>> = const { Cell::new(None) };
    /// Scripts run that Rust started and after which it puts its realm back (see [`Stay`]).
    static STAYS: Cell<bool> = const { Cell::new(false) };
    /// How often the state was exchanged.
    static SWITCHES: Cell<u64> = const { Cell::new(0) };
}

/// Where the frames are kept (once per thread).
pub fn set_frame_host(host: &'static dyn FrameHost) {
    HOST.with(|h| h.set(Some(host)));
}

fn host() -> Option<&'static dyn FrameHost> {
    HOST.with(Cell::get)
}

pub(super) fn active() -> u32 {
    ACTIVE.with(Cell::get)
}

pub(super) fn many() -> bool {
    MANY.with(Cell::get)
}

/// The number of the frame whose realm is active.
pub(super) fn active_frame() -> u32 {
    frame_of_realm(active())
}

/// 0 for the page itself; a realm that is gone is nobody's.
fn frame_of_realm(realm: u32) -> u32 {
    if realm == MAIN.with(Cell::get) {
        return 0;
    }
    REALMS.with(|r| r.borrow().get(&realm).map_or(0, |i| i.frame))
}

/// Whether the natives of `realm` still have a document.
pub(super) fn alive(realm: u32) -> bool {
    realm == active() || SLOTS.with(|s| s.borrow().contains_key(&realm))
}

/// Whether an answer from the network for `realm` may still be fetched by it. Realms of other threads (tests) count.
pub(super) fn waits(realm: u32) -> bool {
    alive(realm) || !MADE.with(|m| m.borrow().contains(&realm))
}

/// Another realm's state is in place until this is dropped.
pub(crate) struct Active {
    before: u32,
}

impl Drop for Active {
    fn drop(&mut self) {
        exchange(self.before);
    }
}

/// Diagnostics: how often another realm's state was put in place on this thread. It should follow the scripts from one
/// window into another, not every call.
pub fn switches() -> u64 {
    SWITCHES.with(Cell::get)
}

fn exchange(realm: u32) {
    let Some(slot) = SLOTS.with(|s| s.borrow_mut().remove(&realm)) else { return };
    SWITCHES.with(|n| n.set(n.get() + 1));
    let old = Slot {
        st: ST.with(|s| s.replace(slot.st)),
        v: V.with(|v| v.replace(slot.v)),
        doc: DOC.with(|d| d.replace(slot.doc)),
        names: CE_NAMES.with(|c| c.replace(slot.names)),
    };
    let before = ACTIVE.with(|a| a.replace(realm));
    SLOTS.with(|s| s.borrow_mut().insert(before, old));
}

/// Makes `realm` the active one; `None` when it is already (or is gone).
pub(crate) fn activate(realm: u32) -> Option<Active> {
    if realm == active() || !SLOTS.with(|s| s.borrow().contains_key(&realm)) {
        return None;
    }
    let before = active();
    exchange(realm);
    Some(Active { before })
}

/// While it lives, the state stays with the realm whose native was called last: a script that works on another window
/// calls the natives of that one a thousand times in a row, and to exchange the state twice for each of them costs more
/// than what they do. Rust holds one around every script it starts ([`stay`]); where a script runs without (the
/// `toString` of an argument), the natives put back what they found.
pub(super) struct Stay {
    before: u32,
    stayed: bool,
}

pub(super) fn stay() -> Stay {
    Stay { before: active(), stayed: STAYS.with(|s| s.replace(true)) }
}

impl Drop for Stay {
    fn drop(&mut self) {
        STAYS.with(|s| s.set(self.stayed));
        if active() != self.before {
            exchange(self.before);
        }
    }
}

/// [`activate`] for something that runs no scripts: where the state may stay, it does.
pub(super) fn reach(realm: u32) -> Option<Active> {
    if STAYS.with(Cell::get) {
        if realm != active() {
            exchange(realm);
        }
        return None;
    }
    activate(realm)
}

/// A new page: all that was of the page before is dropped, its frames included.
pub(super) fn begin_page(realm: u32) {
    let gone = SLOTS.with(|s| std::mem::take(&mut *s.borrow_mut()));
    REALMS.with(|r| r.borrow_mut().clear());
    ST.with(|s| s.replace(St::default()));
    V.with(|v| v.replace(V8St { owner: realm, ..V8St::default() }));
    CE_NAMES.with(|c| c.replace(HashSet::default()));
    WIRES.with(|w| w.borrow_mut().clear());
    MANY.with(|m| m.set(false));
    ACTIVE.with(|a| a.set(realm));
    MAIN.with(|m| m.set(realm));
    drop(gone);
}

/// A new realm for a frame beside the others; its document is `doc` from now on (the caller keeps it in place).
pub(super) fn begin_frame(realm: u32, doc: *mut Document, site: &str) {
    MANY.with(|m| m.set(true));
    let v = V8St { owner: realm, ..V8St::default() };
    SLOTS.with(|s| s.borrow_mut().insert(realm, Slot { st: St { site: Some(site.to_owned()), live: true, ..St::default() }, v, doc, names: HashSet::default() }));
}

/// The state of a frame's realm goes with the realm; a call into it afterwards throws.
pub(super) fn end_frame(realm: u32) {
    REALMS.with(|r| r.borrow_mut().remove(&realm));
    if realm == MAIN.with(Cell::get) {
        MAIN.with(|m| m.set(0));
        return;
    }
    let gone = SLOTS.with(|s| s.borrow_mut().remove(&realm));
    if active() == MAIN.with(Cell::get) {
        MANY.with(|m| m.set(SLOTS.with(|s| !s.borrow().is_empty())));
    }
    drop(gone);
}

pub(super) fn register(realm: u32, frame: u32, scope: &mut v8::PinScope) {
    MADE.with(|m| m.borrow_mut().insert(realm));
    let context = scope.get_current_context();
    // Read back by [`realm_of_context`]; the pointer is never followed.
    unsafe { context.set_aligned_pointer_in_embedder_data(0, ((realm as usize) << 2) as *mut std::ffi::c_void) };
    let context = v8::Global::new(scope, context);
    REALMS.with(|r| r.borrow_mut().insert(realm, Info { context, frame }));
}

fn realm_of_context(scope: &mut v8::PinScope) -> u32 {
    let context = scope.get_current_context();
    (context.get_aligned_pointer_from_embedder_data(0) as usize >> 2) as u32
}

/// The realm a node wrapper belongs to.
fn realm_of_node(v: v8::Local<v8::Value>) -> Option<u32> {
    mark_of(v).map(|(_, realm)| realm)
}

/// Whether a node wrapper is of another realm than the active one: its number means nothing here.
pub(super) fn foreign(v: v8::Local<v8::Value>) -> bool {
    many() && realm_of_node(v).is_some_and(|r| r != active())
}

/// The realm of the context V8 calls back in becomes the active one.
pub(super) fn follow(scope: &mut v8::PinScope) -> Option<Active> {
    if many() { activate(realm_of_context(scope)) } else { None }
}

/// Around every native: it works on the document of the node it is called on, else on the one of its own realm, not on
/// that of the script that happens to run.
pub(super) fn native<F>(scope: &mut v8::PinScope, a: Args, rv: Ret)
where
    F: Copy + for<'a, 'b, 'c> Fn(&mut v8::PinScope<'a, 'b>, v8::FunctionCallbackArguments<'c>, v8::ReturnValue<'c, v8::Value>),
{
    const { assert!(size_of::<F>() == 0, "natives are plain functions") };
    // A type without a size has one value.
    let f: F = unsafe { std::mem::MaybeUninit::<F>::uninit().assume_init() };
    // What scripts the native itself comes to run (a `toString`) must leave its realm in place.
    let stays = STAYS.with(|s| s.replace(false));
    if many() {
        let realm = realm_of_node(a.this().into()).unwrap_or_else(|| realm_of_context(scope));
        if alive(realm) {
            let before = active();
            if realm != before {
                exchange(realm);
            }
            f(scope, a, rv);
            if !stays && active() != before {
                exchange(before);
            }
        } else {
            super::throw(scope, "InvalidStateError", "the frame of this document is gone");
        }
    } else {
        f(scope, a, rv);
    }
    STAYS.with(|s| s.set(stays));
}

/// A node of another document that comes into the active one: it is copied over, and the wrappers scripts hold show the
/// copies from now on, as when a browser adopts a node.
pub(super) fn adopt(scope: &mut v8::PinScope, v: v8::Local<v8::Value>) -> Option<NodeId> {
    let (node, from) = mark_of(v)?;
    let here = DOC.with(Cell::get);
    let there = SLOTS.with(|s| s.borrow().get(&from).map(|s| s.doc))?;
    if here.is_null() || there.is_null() || here == there {
        return None;
    }
    // Two documents, both kept in place by their pages while scripts run.
    let (here, there) = unsafe { (&mut *here, &mut *there) };
    let new = here.import_node(there, node);
    let pairs: Vec<(NodeId, NodeId)> = std::iter::once((node, new)).chain(there.descendants(node).zip(here.descendants(new)).filter(|(a, _)| *a != node)).collect();
    if there.node(node).parent.is_some() {
        there.detach(node);
    }
    let to = active();
    for (old, new) in pairs {
        let held = SLOTS.with(|s| s.borrow_mut().get_mut(&from).and_then(|s| s.v.wrappers.remove(&(old.index() as u32))));
        let Some(held) = held else { continue };
        let w = v8::Local::new(scope, &held);
        mark(w, new, to);
        V.with(|v| v.borrow_mut().wrappers.insert(new.index() as u32, held));
    }
    let _there = activate(from);
    dirty();
    Some(new)
}

// ---- who may see whom ------------------------------------------------------------------------------------------

/// Reads the state of any realm.
fn with_st<R>(realm: u32, f: impl FnOnce(&St) -> R) -> Option<R> {
    if realm == active() {
        return Some(ST.with(|s| f(&s.borrow())));
    }
    SLOTS.with(|s| s.borrow().get(&realm).map(|s| f(&s.st)))
}

fn site_of(realm: u32) -> String {
    with_st(realm, |s| s.site.clone().unwrap_or_else(|| s.location.clone())).unwrap_or_default()
}

fn origin_of(realm: u32) -> String {
    let site = site_of(realm);
    match url::Url::parse(&site).map(|u| u.origin()) {
        Ok(o) if o.is_tuple() => o.ascii_serialization(),
        _ => "null".into(),
    }
}

fn same_origin(a: u32, b: u32) -> bool {
    a == b || same_site(&site_of(a), &site_of(b))
}

fn same_site(x: &str, y: &str) -> bool {
    key(x) == key(y)
}

/// What two addresses of one origin have in common. Without an origin (a file, a sandbox) only what inherited the very
/// same address belongs together.
fn key(site: &str) -> String {
    match url::Url::parse(site).map(|u| u.origin()) {
        Ok(o) if o.is_tuple() => o.ascii_serialization(),
        _ => site.to_owned(),
    }
}

/// Tells V8 which contexts may touch each other's globals: those with the same token.
pub(super) fn set_token(scope: &mut v8::PinScope) {
    let token = v8::String::new_from_utf8(scope, key(&site_of(active())).as_bytes(), v8::NewStringType::Internalized);
    if let Some(token) = token {
        scope.get_current_context().set_security_token(token.into());
    }
}

/// The realm of a frame by its number.
fn realm_of(frame: u32) -> Option<u32> {
    if frame == 0 {
        return Some(MAIN.with(Cell::get)).filter(|&r| r != 0);
    }
    host()?.realm(frame)
}

fn context_of<'s>(scope: &mut v8::PinScope<'s, '_>, realm: u32) -> Option<v8::Local<'s, v8::Context>> {
    REALMS.with(|r| r.borrow().get(&realm).map(|i| v8::Local::new(scope, &i.context)))
}

fn number(scope: &mut v8::PinScope, a: &Args, i: i32) -> Option<u32> {
    a.get(i).uint32_value(scope)
}

pub(super) fn install(scope: &mut v8::PinScope, g: v8::Local<v8::Object>) {
    def(scope, g, "__frameOf", frame_of);
    def(scope, g, "__frameMeta", frame_meta);
    def(scope, g, "__frameKids", frame_kids);
    def(scope, g, "__frameGlobal", frame_global);
    def(scope, g, "__frameElement", frame_element);
    def(scope, g, "__framePost", frame_post);
    def(scope, g, "__frameGo", frame_go);
    def(scope, g, "__frameCaller", frame_caller);
    def(scope, g, "__frameWire", frame_wire);
}

/// `__frameOf(iframe)`: the number of its frame, or `null`; below zero when it is on its way to another origin.
fn frame_of(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let found = node_of(a.get(0)).and_then(|n| host()?.frame_of(active_frame(), n));
    match found {
        Some((f, Some(to))) if !same_site(&site_of(active()), &to) => rv.set_int32(-(f as i32)),
        Some((f, _)) => rv.set_int32(f as i32),
        None => rv.set_null(),
    }
}

/// `__frameMeta(frame?)`: `[frame, the frame it is in (or -1), its name, its referrer, its origin, its base]` of a
/// frame, by default of this realm (only then all of it); `null` when it is gone.
fn frame_meta(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let me = if a.length() > 0 { number(scope, &a, 0).unwrap_or(0) } else { active_frame() };
    let up = host().and_then(|h| h.parent(me));
    if me != 0 && up.is_none() {
        return rv.set_null();
    }
    let own = a.length() == 0 && me != 0;
    let about = if own { host().map(|h| h.about(me)).unwrap_or_default() } else { Default::default() };
    let origin = if own { origin_of(active()) } else { String::new() };
    let parent = up.map_or(-1.0, |(p, _)| f64::from(p));
    let items = [v8::Number::new(scope, f64::from(me)).into(), v8::Number::new(scope, parent).into(), string(scope, &about.name), string(scope, &about.referrer), string(scope, &origin), string(scope, &about.base), v8::Boolean::new(scope, about.no_scripts).into()];
    rv.set(v8::Array::new_with_elements(scope, &items).into());
}

/// `__frameCaller()`: the frame of the script that runs, which may have called a function of this realm.
fn frame_caller(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set_uint32(frame_of_realm(caller(scope)));
}

/// The realm whose script runs (not the one of the function it called).
fn caller(scope: &mut v8::PinScope) -> u32 {
    let context = scope.get_entered_or_microtask_context();
    let realm = (context.get_aligned_pointer_from_embedder_data(0) as usize >> 2) as u32;
    if REALMS.with(|r| r.borrow().contains_key(&realm)) { realm } else { active() }
}

/// `__frameKids(frame?)`: the numbers of the frames in it.
fn frame_kids(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let me = if a.length() > 0 { number(scope, &a, 0).unwrap_or(0) } else { active_frame() };
    let kids = host().map(|h| h.children(me)).unwrap_or_default();
    let items: Vec<v8::Local<v8::Value>> = kids.into_iter().map(|k| v8::Integer::new_from_unsigned(scope, k).into()).collect();
    rv.set(v8::Array::new_with_elements(scope, &items).into());
}

/// `__frameGlobal(frame)`: its window, `null` when it is of another origin, `undefined` when it is gone.
fn frame_global(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(realm) = number(scope, &a, 0).and_then(realm_of) else { return };
    if !same_origin(active(), realm) {
        return rv.set_null();
    }
    if let Some(context) = context_of(scope, realm) {
        rv.set(context.global(scope).into());
    }
}

/// `__frameElement()`: the `<iframe>` this realm is in, if its page is of the same origin.
fn frame_element(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set_null();
    let Some((parent, node)) = host().and_then(|h| h.parent(active_frame())) else { return };
    let Some(realm) = realm_of(parent).filter(|&r| same_origin(active(), r)) else { return };
    let Some(context) = context_of(scope, realm) else { return };
    let _there = activate(realm);
    let scope = &mut v8::ContextScope::new(scope, context);
    rv.set(wrap(scope, node));
}

struct Plain;

impl v8::ValueSerializerImpl for Plain {
    fn throw_data_clone_error<'s>(&self, scope: &mut v8::PinScope<'s, '_>, message: v8::Local<'s, v8::String>) {
        let text = message.to_rust_string_lossy(scope);
        super::throw(scope, "DataCloneError", &text);
    }

    fn write_host_object<'s>(&self, scope: &mut v8::PinScope<'s, '_>, _object: v8::Local<'s, v8::Object>, _to: &dyn v8::ValueSerializerHelper) -> Option<bool> {
        super::throw(scope, "DataCloneError", "The object could not be cloned.");
        None
    }
}

impl v8::ValueDeserializerImpl for Plain {}

/// The bytes of `value`; `None`: an exception is pending.
fn pack(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> Option<Vec<u8>> {
    let to = v8::ValueSerializer::new(scope, Box::new(Plain));
    to.write_header();
    let context = scope.get_current_context();
    (to.write_value(context, value) == Some(true)).then(|| to.release())
}

fn unpack<'s>(scope: &mut v8::PinScope<'s, '_>, bytes: &[u8]) -> Option<v8::Local<'s, v8::Value>> {
    let context = scope.get_current_context();
    let read = v8::ValueDeserializer::new(scope, Box::new(Plain), bytes);
    read.read_header(context)?;
    read.read_value(context)
}

/// `__framePost(frame, data, targetOrigin, ports)`: sends a message to another window. It travels as bytes; the origin
/// it comes from is filled in here. Gives the numbers of the wires for its ports.
fn frame_post(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let (from, target) = (caller(scope), arg_str(scope, &a, 2));
    let Some(bytes) = pack(scope, a.get(1)) else { return };
    let Some(realm) = number(scope, &a, 0).and_then(realm_of) else { return };
    let sender = origin_of(from);
    let wanted = if target == "/" { sender.clone() } else { target };
    if wanted != "*" && wanted != origin_of(realm) {
        return;
    }
    let ids: Vec<u32> = (0..number(scope, &a, 3).unwrap_or(0).min(64))
        .map(|_| WIRES.with(|w| {
            let mut w = w.borrow_mut();
            w.push((from, realm));
            w.len() as u32
        }))
        .collect();
    let list = |scope: &mut v8::PinScope, ids: &[u32]| -> v8::Global<v8::Array> {
        let items: Vec<v8::Local<v8::Value>> = ids.iter().map(|&i| v8::Integer::new_from_unsigned(scope, i).into()).collect();
        let l = v8::Array::new_with_elements(scope, &items);
        v8::Global::new(scope, l)
    };
    let here = list(scope, &ids);
    let here = v8::Local::new(scope, here);
    rv.set(here.into());
    let Some(context) = context_of(scope, realm) else { return };
    let _there = activate(realm);
    let scope = &mut v8::ContextScope::new(scope, context);
    let Some(data) = unpack(scope, &bytes) else { return };
    let sender = string(scope, &sender);
    let source = v8::Integer::new_from_unsigned(scope, frame_of_realm(from));
    let ids = list(scope, &ids);
    let ids = v8::Local::new(scope, ids);
    V8Realm::call(scope, "__receive", &[data, sender, source.into(), ids.into()]);
}

/// `__frameWire(wire, data)`: what a port says to its other end in another window. Only the two windows a wire was laid
/// between can use it.
fn frame_wire(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(id) = number(scope, &a, 0) else { return };
    let me = active();
    let ends = WIRES.with(|w| w.borrow().get((id as usize).wrapping_sub(1)).copied());
    let realm = match ends {
        Some((x, y)) if x == me => y,
        Some((x, y)) if y == me => x,
        _ => return,
    };
    let Some(bytes) = pack(scope, a.get(1)) else { return };
    if !alive(realm) {
        return;
    }
    let Some(context) = context_of(scope, realm) else { return };
    let _there = activate(realm);
    let scope = &mut v8::ContextScope::new(scope, context);
    let Some(data) = unpack(scope, &bytes) else { return };
    let id = v8::Integer::new_from_unsigned(scope, id);
    V8Realm::call(scope, "__wire", &[id.into(), data]);
}

/// `__frameGo(frame, url)`: sends another window somewhere. A frame may send those inside it, and the page around it
/// when both are of one origin (a frame of another origin could take the page away from under the user).
fn frame_go(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(frame) = number(scope, &a, 0) else { return };
    let url = arg_str(scope, &a, 1);
    let Some(h) = host() else { return };
    let me = active_frame();
    let inside = std::iter::successors(Some(frame), |&f| h.parent(f).map(|(p, _)| p)).take(16).any(|f| f == me);
    let allowed = inside || (h.may_leave(me) && realm_of(frame).is_some_and(|r| same_origin(active(), r)));
    if !allowed || !(url.starts_with("http:") || url.starts_with("https:") || (frame != 0 && url == "about:blank")) {
        return super::throw(scope, "SecurityError", "The current window does not have permission to navigate the target frame.");
    }
    if frame == 0 {
        let _main = activate(MAIN.with(Cell::get));
        ST.with(|s| {
            let mut s = s.borrow_mut();
            if s.live {
                s.nav = Some(url);
            } else {
                s.early = Some(url);
            }
        });
    } else {
        h.navigate(frame, &url);
    }
}

// ---- for the host ----------------------------------------------------------------------------------------------

/// The layout for a measurement in a frame; `None` for the page itself (it has a layouter of its own).
pub(crate) fn frame_layout() -> Option<Option<LayoutOut>> {
    let frame = if many() { active_frame() } else { 0 };
    (frame != 0).then(|| host()?.layout(frame))
}

/// The same for a question about the page.
pub(crate) fn frame_answer(ask: &crate::Ask) -> Option<Option<crate::Answer>> {
    let frame = if many() { active_frame() } else { 0 };
    (frame != 0).then(|| host()?.answer(frame, ask))
}

/// The frames take their turn with the page (`frame` 0), not with each other.
pub(super) fn run_timers(frame: u32, budget: Option<std::time::Duration>) -> usize {
    if many() && frame == 0 { host().map_or(0, |h| h.run_timers(budget)) } else { 0 }
}

pub(super) fn next_timer(frame: u32, any: bool) -> Option<std::time::Instant> {
    if many() && frame == 0 { host()?.next_timer(any) } else { None }
}

/// Runs `f` on the page's document, if scripts have it at the moment.
pub fn with_lent<R>(f: impl FnOnce(&Document) -> R) -> Option<R> {
    let main = MAIN.with(Cell::get);
    let doc = if active() == main || main == 0 { DOC.with(Cell::get) } else { SLOTS.with(|s| s.borrow().get(&main).map(|s| s.doc))? };
    // Lent for the duration of the call into the scripts we are in.
    (!doc.is_null()).then(|| f(unsafe { &*doc }))
}

/// Runs `f` with the page's document lent to the scripts, so that those of a frame reach it (`parent.document`).
pub fn with_page<R>(doc: &mut Document, f: impl FnOnce() -> R) -> R {
    let _lend = VmRealm::enter(doc);
    f()
}

/// Sends the `<iframe>` `node` in the document of `frame` an event.
pub fn fire(frame: u32, node: NodeId, ty: &str) {
    let Some(realm) = realm_of_ready(frame) else { return };
    let Some(context) = REALMS.with(|r| r.borrow().get(&realm).map(|i| i.context.clone())) else { return };
    let mut r = V8Realm::borrowed(context, realm);
    let _there = activate(realm);
    r.fire(node, ty);
}

/// The window of a frame stays the same object when its document changes: that of its realm so far, taken off it.
pub(super) fn take_window(frame: u32, scope: &v8::PinScope<'_, '_, ()>) -> Option<v8::Global<v8::Object>> {
    let context = REALMS.with(|r| r.borrow().iter().filter(|(_, i)| i.frame == frame).max_by_key(|(realm, _)| **realm).map(|(_, i)| i.context.clone()))?;
    let context = v8::Local::new(scope, context);
    let window = context.global(scope);
    context.detach_global();
    Some(v8::Global::new(scope, window))
}

/// Like [`realm_of`], but never makes one.
fn realm_of_ready(frame: u32) -> Option<u32> {
    REALMS.with(|r| r.borrow().iter().filter(|(_, i)| i.frame == frame).map(|(&realm, _)| realm).max())
}

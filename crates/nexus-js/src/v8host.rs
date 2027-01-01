//! The page's scripts on V8 (`NEXUS_ENGINE=v8`, feature `v8`): the same DOM as `vmhost.rs`, written against V8's API.
//!
//! The DOM itself is the JS of `vmdom.js` (unchanged); here live the natives it stands on. A node wrapper is a V8
//! object with two internal fields (the arena index and a marker); everything a script reads or writes goes through
//! the [`Document`] that is lent to the engine while it runs (see `vmhost.rs`).

use std::cell::RefCell;
use nexus_vm::FxMap as HashMap;
use std::rc::Rc;

use nexus_css::{matches_in, parse_selector_list, MatchContext, SelectorList};
use nexus_dom::{Document, NodeData, NodeId};
use nexus_v8::v8;

use super::{dirty, dirty_if, kind_of, query, relayout_if_stale, VmRealm, DOC, ST};

#[path = "v8modules.rs"]
mod modules;
#[path = "v8std.rs"]
mod standards;
#[path = "v8frames.rs"]
mod frames;
#[path = "v8live.rs"]
mod live;

pub(crate) use frames::{activate, frame_answer, frame_layout, Active};
pub use frames::{fire, set_frame_host, switches, with_lent, with_page};

type Args<'s> = v8::FunctionCallbackArguments<'s>;
type Ret<'s> = v8::ReturnValue<'s, v8::Value>;

/// Elements of the document by `id` and `name`, as long as neither the tree nor such an attribute changes.
#[derive(Default)]
struct Named {
    at: (u64, u64),
    /// Answers already given, and how many of them needed a walk over the document.
    known: HashMap<String, Option<NodeId>>,
    walks: u32,
    /// Every `id`, once walking for each question no longer pays.
    all: Option<HashMap<String, NodeId>>,
}

impl Named {
    /// Forgets what a change of the document made old.
    fn check(&mut self, d: &Document) {
        let now = (d.tree_version(), d.name_version());
        if self.at != now {
            *self = Named { at: now, ..Named::default() };
        }
    }

    /// The first element that is a global by its `name`.
    fn by_name(&mut self, d: &Document, name: &str) -> Option<NodeId> {
        if !d.ever_named(name) {
            return None;
        }
        self.check(d);
        // No `id` a page asks for starts with a zero character.
        let key = format!("\0{name}");
        if let Some(&n) = self.known.get(&key) {
            return n;
        }
        let found = d.descendants(d.root()).find(|&n| matches!(d.local_name(n), Some("embed" | "form" | "iframe" | "img" | "object")) && d.attr(n, "name") == Some(name));
        self.known.insert(key, found);
        found
    }

    fn by_id(&mut self, d: &Document, id: &str) -> Option<NodeId> {
        if !d.ever_named(id) {
            return None;
        }
        self.check(d);
        if let Some(all) = &self.all {
            return all.get(id).copied();
        }
        if let Some(&n) = self.known.get(id) {
            return n;
        }
        self.walks += 1;
        if self.walks > 3 {
            let mut all = HashMap::default();
            for n in d.descendants(d.root()) {
                if let Some(id) = d.attr(n, "id") {
                    all.entry(id.to_owned()).or_insert(n);
                }
            }
            let found = all.get(id).copied();
            self.all = Some(all);
            return found;
        }
        let found = d.descendants(d.root()).find(|&n| d.attr(n, "id") == Some(id));
        self.known.insert(id.to_owned(), found);
        found
    }
}

/// The object scripts hold for each node, by the node's number (those are dense).
#[derive(Default)]
struct Wrappers(Vec<Option<v8::Global<v8::Object>>>);

impl Wrappers {
    fn get(&self, n: &u32) -> Option<&v8::Global<v8::Object>> {
        self.0.get(*n as usize)?.as_ref()
    }

    fn insert(&mut self, n: u32, object: v8::Global<v8::Object>) {
        let n = n as usize;
        if n >= self.0.len() {
            self.0.resize_with(n + 1, || None);
        }
        self.0[n] = Some(object);
    }

    fn remove(&mut self, n: &u32) -> Option<v8::Global<v8::Object>> {
        self.0.get_mut(*n as usize)?.take()
    }
}

/// What wrappers of one kind are made from: their prototype and, once there was one, a template whose objects have that
/// prototype from the start. (To give it to every object afterwards takes longer than all the rest.)
struct Shape {
    proto: v8::Global<v8::Object>,
    template: Option<v8::Global<v8::ObjectTemplate>>,
}

impl Shape {
    fn new(proto: v8::Global<v8::Object>) -> Shape {
        Shape { proto, template: None }
    }
}

/// See [`Shape::template`]; for the context `scope` is in.
fn shape_template(scope: &mut v8::PinScope, proto: v8::Local<v8::Object>) -> Option<v8::Global<v8::ObjectTemplate>> {
    let maker = v8::FunctionTemplate::builder(|_: &mut v8::PinScope, _: Args, _: Ret| {}).build(scope);
    let template = maker.instance_template(scope);
    template.set_internal_field_count(NODE_FIELDS);
    // Where vmdom.js keeps the listeners, `classList` and `style`; there from the start, for adding a property to an
    // object takes much longer than writing one, and events look for listeners in every node they pass.
    for place in ["__l", "__cl", "__st"] {
        let (place, none) = (v8::String::new(scope, place)?, v8::null(scope));
        template.set_with_attr(place.into(), none.into(), v8::PropertyAttribute::DONT_ENUM);
    }
    let key = v8::String::new(scope, "prototype")?;
    maker.get_function(scope)?.set(scope, key.into(), proto.into())?;
    Some(v8::Global::new(scope, template))
}

#[derive(Default)]
struct V8St {
    wrappers: Wrappers,
    lists: live::Lists,
    proto: Option<Shape>,
    cdata: Option<Shape>,
    list_proto: Option<v8::Global<v8::Object>>,
    named: Named,
    /// Promises rejected with nobody to hear of it yet; looked at when the jobs are done.
    rejected: Vec<(v8::Global<v8::Promise>, v8::Global<v8::Value>)>,
    /// Prototypes of the element types with properties of their own (`__tagProto`), by local name.
    tags: HashMap<String, Shape>,
    output: Vec<String>,
    modules: modules::Modules,
    owner: u32,
}

thread_local! {
    static V: RefCell<V8St> = RefCell::new(V8St::default());
    static NAMES: RefCell<Names> = RefCell::new(Names::default());
    static CE_NAMES: RefCell<nexus_vm::FxSet<String>> = RefCell::new(Default::default());
}

fn doc<R>(f: impl FnOnce(&mut Document) -> R) -> Option<R> {
    let p = DOC.with(std::cell::Cell::get);
    if p.is_null() {
        return None;
    }
    // Set by `VmRealm::enter` for the duration of a call; the document outlives it.
    Some(f(unsafe { &mut *p }))
}

fn throw(scope: &mut v8::PinScope, kind: &str, msg: &str) {
    let m = v8::String::new(scope, msg).unwrap();
    let e = match kind {
        "TypeError" => v8::Exception::type_error(scope, m),
        "Error" => v8::Exception::error(scope, m),
        // The rest are the names of the DOM's own errors.
        name => dom_exception(scope, name, m).unwrap_or_else(|| v8::Exception::error(scope, m)),
    };
    scope.throw_exception(e);
}

fn dom_exception<'s>(scope: &mut v8::PinScope<'s, '_>, name: &str, message: v8::Local<v8::String>) -> Option<v8::Local<'s, v8::Value>> {
    let key = v8::String::new(scope, "DOMException")?;
    let class = scope.get_current_context().global(scope).get(scope, key.into())?;
    let class = v8::Local::<v8::Function>::try_from(class).ok()?;
    let name = v8::String::new(scope, name)?;
    class.new_instance(scope, &[message.into(), name.into()]).map(Into::into)
}

fn no_doc(scope: &mut v8::PinScope) {
    throw(scope, "Error", "the document is not available outside a script run");
}

/// Runs `$e` with the document, or throws when none is lent.
macro_rules! dd {
    ($s:expr, |$d:ident| $e:expr) => {
        match doc(|$d| $e) {
            Some(v) => v,
            None => return no_doc($s),
        }
    };
}

fn string<'s>(scope: &mut v8::PinScope<'s, '_>, s: &str) -> v8::Local<'s, v8::Value> {
    match v8::String::new(scope, s) {
        Some(s) => s.into(),
        None => v8::undefined(scope).into(),
    }
}

/// The names of elements in V8, by what they are here.
type Names = HashMap<Box<str>, v8::Global<v8::String>>;

/// Like [`string`] for the name of an element: there are few, and scripts ask for them all the time.
fn name_string<'s>(scope: &mut v8::PinScope<'s, '_>, s: &str) -> v8::Local<'s, v8::Value> {
    // A page can make up as many names as it likes.
    const MOST: usize = 1000;
    NAMES.with(|names| {
        if let Some(known) = names.borrow().get(s) {
            return v8::Local::new(scope, known).into();
        }
        let Some(new) = v8::String::new_from_utf8(scope, s.as_bytes(), v8::NewStringType::Internalized) else { return v8::undefined(scope).into() };
        let mut names = names.borrow_mut();
        if names.len() >= MOST {
            names.clear();
        }
        names.insert(s.into(), v8::Global::new(scope, new));
        new.into()
    })
}

/// [`name_string`] of the name in capitals, as `tagName` has it.
fn upper_string<'s>(scope: &mut v8::PinScope<'s, '_>, s: &str) -> v8::Local<'s, v8::Value> {
    let mut short = [0; 24];
    match short.get_mut(..s.len()) {
        Some(room) if s.is_ascii() => {
            room.copy_from_slice(s.as_bytes());
            room.make_ascii_uppercase();
            name_string(scope, std::str::from_utf8(room).unwrap_or_default())
        }
        _ => name_string(scope, &s.to_uppercase()),
    }
}

fn arg_str(scope: &mut v8::PinScope, a: &Args, i: i32) -> String {
    a.get(i).to_rust_string_lossy(scope)
}

fn node_of(v: v8::Local<v8::Value>) -> Option<NodeId> {
    let (node, realm) = mark_of(v)?;
    // A node of another document has a number that means nothing here (see `frames::adopt`).
    (!frames::many() || realm == frames::active()).then_some(node)
}

/// How many internal fields a node wrapper has; no other object has as many.
const NODE_FIELDS: usize = 3;

/// Writes into a wrapper which node of which realm it stands for: as one number in the place of a pointer (which nobody
/// follows), for every native asks for it.
fn mark(o: v8::Local<v8::Object>, node: NodeId, realm: u32) {
    const { assert!(size_of::<usize>() == 8) };
    // V8 wants the lowest bit clear.
    let both = (u64::from(realm) << 33) | ((node.index() as u64) << 1);
    o.set_aligned_pointer_in_internal_field(0, both as usize as *const std::ffi::c_void, 0);
}

/// The node and the realm a wrapper stands for; `None` for anything else.
fn mark_of(v: v8::Local<v8::Value>) -> Option<(NodeId, u32)> {
    let o = v8::Local::<v8::Object>::try_from(v).ok()?;
    if o.internal_field_count() != NODE_FIELDS {
        return None;
    }
    // SAFETY: only `wrap` makes objects with that many fields, and marks them at once.
    let both = unsafe { o.get_aligned_pointer_from_internal_field(0, 0) } as usize as u64;
    Some((NodeId::from_index((both as u32 >> 1) as usize), (both >> 33) as u32))
}

fn this_node(scope: &mut v8::PinScope, a: &Args) -> Option<NodeId> {
    let t: v8::Local<v8::Value> = a.this().into();
    let n = node_of(t);
    if n.is_none() {
        throw(scope, "TypeError", "Illegal invocation");
    }
    n
}

fn arg_node(scope: &mut v8::PinScope, a: &Args, i: i32) -> Option<NodeId> {
    let n = if frames::foreign(a.get(i)) { frames::adopt(scope, a.get(i)) } else { node_of(a.get(i)) };
    if n.is_none() {
        let what = a.get(i).to_rust_string_lossy(scope);
        throw(scope, "TypeError", &format!("parameter {} is not of type 'Node' ({what})", i + 1));
    }
    n
}

fn wrap<'s>(scope: &mut v8::PinScope<'s, '_>, n: NodeId) -> v8::Local<'s, v8::Value> {
    let idx = n.index() as u32;
    if let Some(l) = V.with(|v| v.borrow().wrappers.get(&idx).map(|g| v8::Local::new(scope, g))) {
        return l.into();
    }
    fn shape<'v>(v: &'v mut V8St, d: Option<&Document>, n: NodeId) -> Option<&'v mut Shape> {
        if d.is_some_and(|d| matches!(kind_of(d, n), 3 | 8)) {
            return v.cdata.as_mut();
        }
        match d.and_then(|d| v.tags.get_mut(d.local_name(n)?)) {
            Some(typed) => Some(typed),
            None => v.proto.as_mut(),
        }
    }
    let with_shape = |f: &mut dyn FnMut(&mut Shape)| {
        V.with(|v| {
            let v = &mut *v.borrow_mut();
            let known = doc(|d| shape(v, Some(d), n).map(&mut *f).is_some());
            if known.is_none() {
                shape(v, None, n).map(f);
            }
        });
    };
    let mut found = None;
    with_shape(&mut |s| found = Some((v8::Local::new(scope, &s.proto), s.template.as_ref().map(|t| v8::Local::new(scope, t)))));
    let (proto, template) = found.expect("proto");
    let template = template.unwrap_or_else(|| {
        let made = shape_template(scope, proto).expect("template");
        let local = v8::Local::new(scope, &made);
        let mut made = Some(made);
        with_shape(&mut |s| s.template = made.take());
        local
    });
    let obj = template.new_instance(scope).expect("node wrapper");
    // The template knows it, except in another context than the one it was first used in.
    if obj.get_prototype(scope).is_none_or(|p| !p.strict_equals(proto.into())) {
        obj.set_prototype(scope, proto.into());
    }
    mark(obj, n, frames::active());
    let g = v8::Global::new(scope, obj);
    V.with(|v| v.borrow_mut().wrappers.insert(idx, g));
    obj.into()
}

fn opt_wrap<'s>(scope: &mut v8::PinScope<'s, '_>, n: Option<NodeId>) -> v8::Local<'s, v8::Value> {
    match n {
        Some(n) => wrap(scope, n),
        None => v8::null(scope).into(),
    }
}

fn wrap_list<'s>(scope: &mut v8::PinScope<'s, '_>, nodes: Vec<NodeId>) -> v8::Local<'s, v8::Value> {
    let items: Vec<v8::Local<v8::Value>> = nodes.into_iter().map(|n| wrap(scope, n)).collect();
    list_of(scope, &items).into()
}

/// A list of nodes as scripts get it: an array whose prototype has the methods of `NodeList` (`__listProto`).
fn list_of<'s>(scope: &mut v8::PinScope<'s, '_>, items: &[v8::Local<v8::Value>]) -> v8::Local<'s, v8::Array> {
    let list = v8::Array::new_with_elements(scope, items);
    if let Some(p) = V.with(|v| v.borrow().list_proto.as_ref().map(|p| v8::Local::new(scope, p))) {
        list.set_prototype(scope, p.into());
    }
    list
}

/// `__listProto(proto)`: lists of nodes get this prototype from now on.
fn list_proto(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    if let Ok(proto) = v8::Local::<v8::Object>::try_from(a.get(0)) {
        let proto = v8::Global::new(scope, proto);
        V.with(|v| v.borrow_mut().list_proto = Some(proto));
    }
}

/// At most this many selector texts are kept as read.
const MAX_SELECTORS: usize = 1024;

thread_local! {
    /// Scripts ask with the same few selectors over and over.
    static SELECTORS: RefCell<HashMap<String, Rc<SelectorList>>> = RefCell::new(HashMap::default());
}

fn selectors(scope: &mut v8::PinScope, text: &str) -> Option<Rc<SelectorList>> {
    if let Some(known) = SELECTORS.with(|s| s.borrow().get(text).cloned()) {
        return Some(known);
    }
    let Ok(list) = parse_selector_list(text) else {
        throw(scope, "SyntaxError", &format!("'{text}' is not a valid selector"));
        return None;
    };
    let list = Rc::new(list);
    SELECTORS.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() >= MAX_SELECTORS {
            s.clear();
        }
        s.insert(text.to_owned(), list.clone());
    });
    Some(list)
}

/// Defines a native: a plain `fn` becomes a property of `target`.
fn def<F>(scope: &mut v8::PinScope, target: v8::Local<v8::Object>, name: &str, _f: F)
where
    F: Copy + for<'a, 'b, 'c> Fn(&mut v8::PinScope<'a, 'b>, v8::FunctionCallbackArguments<'c>, v8::ReturnValue<'c, v8::Value>),
{
    let func = v8::Function::new(scope, frames::native::<F>).expect("function");
    let k = v8::String::new(scope, name).unwrap();
    target.set(scope, k.into(), func.into());
}

// ---- node natives --------------------------------------------------------------------------------------------

fn tag_name(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let name = dd!(scope, |d| match &d.node(n).data {
        NodeData::Element(_) => {
            let name = d.local_name(n).unwrap_or("");
            if space_of(d, n) == Some(HTML) { upper_string(scope, name) } else { name_string(scope, name) }
        }
        NodeData::Text(_) => name_string(scope, "#text"),
        NodeData::Comment(_) => name_string(scope, "#comment"),
        NodeData::Document => name_string(scope, if n == d.root() { "#document" } else { "#document-fragment" }),
        NodeData::Doctype { name } => name_string(scope, name),
    });
    rv.set(name);
}

fn is_connected(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let connected = dd!(scope, |d| d.is_connected(n));
    rv.set_bool(connected);
}

/// The document a node is of: another one after it moved to a frame's.
fn owner_document(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let root = dd!(scope, |d| Some(d.root()).filter(|&r| r != n));
    rv.set(opt_wrap(scope, root));
}

const HTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";

/// The namespace of element `n`: its own, or for one that came with HTML text the one its place in the tree gives it.
fn space_of(d: &Document, n: NodeId) -> Option<&str> {
    let own = |n| d.element(n).map(|e| &*e.name.ns);
    let ns = own(n)?;
    if ns != HTML {
        return Some(ns);
    }
    for (i, at) in std::iter::successors(Some(n), |&n| d.node(n).parent).enumerate() {
        match d.local_name(at) {
            Some("svg") => return Some(SVG),
            Some("math") => return Some(MATHML),
            Some("foreignobject" | "foreignObject") if i > 0 => break,
            Some(_) => {}
            None => break,
        }
    }
    Some(ns)
}

/// 0 for HTML, 1 for SVG, 2 for MathML, else its address or `null`; nothing for a node that is no element.
fn namespace(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let mut other = None;
    let known = dd!(scope, |d| space_of(d, n).and_then(|ns| match ns {
        HTML => Some(0),
        SVG => Some(1),
        MATHML => Some(2),
        ns => {
            other = Some(ns.to_owned());
            None
        }
    }));
    match (known, other) {
        (Some(known), _) => rv.set_uint32(known),
        (None, Some(ns)) if ns.is_empty() => rv.set_null(),
        (None, Some(ns)) => rv.set(string(scope, &ns)),
        (None, None) => {}
    }
}

/// `__rename(element, namespace, name)`: what `createElementNS` makes of a new element.
fn rename(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = arg_node(scope, &a, 0) else { return };
    let (ns, name) = (arg_str(scope, &a, 1), arg_str(scope, &a, 2));
    dd!(scope, |d| d.rename(n, &ns, &name));
}

/// `attrAt.call(element, i)`: the name of its attribute number `i`; without a number how many there are.
fn attr_at(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    if a.length() == 0 {
        return rv.set_uint32(dd!(scope, |d| d.element(n).map_or(0, |e| e.attrs.len())) as u32);
    }
    let i = a.get(0).uint32_value(scope).unwrap_or(u32::MAX) as usize;
    if let Some(name) = dd!(scope, |d| d.element(n).and_then(|e| e.attrs.get(i)).map(|a| a.name.local.to_string())) {
        rv.set(string(scope, &name));
    }
}

/// `having.call(node, attribute, up)`: the node and (`up`) those above it that have the attribute; nothing for none.
fn having(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let (name, up) = (arg_str(scope, &a, 0), a.get(1).boolean_value(scope));
    let found: Vec<NodeId> = dd!(scope, |d| {
        let path = std::iter::successors(Some(n), |&n| d.parent_or_host(n)).take(if up { usize::MAX } else { 1 });
        path.filter(|&n| d.attr(n, &name).is_some()).collect()
    });
    if !found.is_empty() {
        let items: Vec<v8::Local<v8::Value>> = found.into_iter().map(|n| wrap(scope, n)).collect();
        rv.set(v8::Array::new_with_elements(scope, &items).into());
    }
}

/// The slot `n` is shown in, in the page or not: the first one of its name in the shadow tree of its parent.
fn slot_of(d: &Document, n: NodeId) -> Option<NodeId> {
    let root = d.shadow_root(d.node(n).parent?)?;
    let name = match kind_of(d, n) {
        1 => d.attr(n, "slot").unwrap_or(""),
        3 => "",
        _ => return None,
    };
    d.descendants(root).find(|&s| d.local_name(s) == Some("slot") && d.attr(s, "name").unwrap_or("") == name)
}

/// The way of an event from `target` through shadow trees: from a slotted node into its slot, and from a root to its
/// host if the event is `composed`. Each place with what its own tree holds of the target. `None` if it stays in one tree.
fn shadow_way(d: &Document, target: NodeId, composed: bool) -> Option<Vec<(NodeId, NodeId)>> {
    let (mut path, mut seen, mut into, mut crossed) = (Vec::new(), target, 0, false);
    let mut at = Some(target);
    while let Some(n) = at {
        path.push((n, seen));
        at = if let Some(slot) = slot_of(d, n) {
            (crossed, into) = (true, into + 1);
            Some(slot)
        } else if let Some(parent) = d.node(n).parent {
            Some(parent)
        } else if let Some(host) = d.shadow_host(n) {
            crossed = true;
            if into > 0 {
                into -= 1;
            } else if composed {
                seen = host;
            } else {
                break;
            }
            Some(host)
        } else {
            None
        };
    }
    crossed.then_some(path)
}

/// `way.call(node, attribute, up, composed)`: the node and all above it, as an event passes them; those that have the
/// attribute (only what is the target itself without `up`) in a list `hit` of its own on the array, if there are any, and
/// what each place sees as the target in a list `seen`, if the way leads through shadow trees. Nothing for what is no node.
fn way(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = node_of(a.this().into()) else { return };
    let (name, up) = (arg_str(scope, &a, 0), a.get(1).boolean_value(scope));
    let mark = nexus_dom::mark_of_attr(&nexus_dom::LocalName::from(name.as_str()));
    let composed = a.get(2).boolean_value(scope);
    let (path, seen, hit) = dd!(scope, |d| {
        let through = if d.has_shadows() { shadow_way(d, n, composed) } else { None };
        let (path, seen): (Vec<NodeId>, Vec<NodeId>) = match through {
            Some(way) => way.into_iter().unzip(),
            None => (std::iter::successors(Some(n), |&n| d.node(n).parent).collect(), Vec::new()),
        };
        let itself = |i: usize| seen.get(i).map_or(i == 0, |&t| t == path[i]);
        let hit: Vec<NodeId> = path.iter().enumerate().filter(|&(i, &n)| (up || itself(i)) && d.may_have(n, mark) && d.attr(n, &name).is_some()).map(|(_, &n)| n).collect();
        (path, seen, hit)
    });
    let items: Vec<v8::Local<v8::Value>> = path.into_iter().map(|n| wrap(scope, n)).collect();
    let list = v8::Array::new_with_elements(scope, &items);
    if !hit.is_empty() {
        let items: Vec<v8::Local<v8::Value>> = hit.into_iter().map(|n| wrap(scope, n)).collect();
        let (k, hit) = (string(scope, "hit"), v8::Array::new_with_elements(scope, &items));
        list.set(scope, k, hit.into());
    }
    if !seen.is_empty() {
        let items: Vec<v8::Local<v8::Value>> = seen.into_iter().map(|n| wrap(scope, n)).collect();
        let (k, seen) = (string(scope, "seen"), v8::Array::new_with_elements(scope, &items));
        list.set(scope, k, seen.into());
    }
    rv.set(list.into());
}

/// `acting.call(node)`: the node itself or the nearest above it that does something when it is clicked: a button, an
/// `<input>` or a link.
fn acting(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let found = dd!(scope, |d| std::iter::successors(Some(n), |&n| d.node(n).parent).find(|&n| match d.local_name(n) {
        Some("button" | "input") => true,
        Some("a") => d.attr(n, "href").is_some(),
        _ => false,
    }));
    rv.set(opt_wrap(scope, found));
}

fn local_name(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    if let Some(name) = dd!(scope, |d| d.local_name(n).map(|name| name_string(scope, name))) {
        rv.set(name);
    }
}

fn node_type(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let k = dd!(scope, |d| kind_of(d, n));
    rv.set_uint32(k);
}

macro_rules! link {
    ($name:ident, |$d:ident, $n:ident| $e:expr) => {
        fn $name(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
            let Some($n) = this_node(scope, &a) else { return };
            let r = dd!(scope, |$d| $e);
            rv.set(opt_wrap(scope, r));
        }
    };
}
link!(parent_node, |d, n| d.node(n).parent);
link!(parent_element, |d, n| d.parent_element(n));
// `__root`: the node at the top of the tree this is in, itself if it is in none.
link!(root_of, |d, n| std::iter::successors(Some(n), |&n| d.node(n).parent).last());
link!(first_child, |d, n| d.node(n).first_child);
link!(last_child, |d, n| d.node(n).last_child);
link!(next_sibling, |d, n| d.node(n).next_sibling);
link!(prev_sibling, |d, n| d.node(n).prev_sibling);
link!(first_element_child, |d, n| d.element_children(n).next());

fn child_nodes(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    rv.set(live::list(scope, n, live::Kind::ChildNodes, ""));
}

fn children(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    rv.set(live::list(scope, n, live::Kind::Children, ""));
}

fn get_text(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let t = dd!(scope, |d| match &d.node(n).data {
        NodeData::Text(t) | NodeData::Comment(t) => t.clone(),
        _ => d.text_content(n),
    });
    rv.set(string(scope, &t));
}

fn set_text(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let t = arg_str(scope, &a, 0);
    let shows = dd!(scope, |d| {
        let connected = d.is_connected(n);
        let differs = match &d.node(n).data {
            NodeData::Text(x) | NodeData::Comment(x) => Some(*x != t),
            _ => None,
        };
        match differs {
            Some(new) => {
                d.set_text_data(n, &t);
                connected && new
            }
            None => {
                d.set_text_content(n, &t);
                connected
            }
        }
    });
    dirty_if(shows);
}

fn get_inner_html(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let t = dd!(scope, |d| d.inner_html(n));
    rv.set(string(scope, &t));
}

fn get_outer_html(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let t = dd!(scope, |d| d.outer_html(n));
    rv.set(string(scope, &t));
}

/// The scripts around it do not see what was made: 1 if a `<script>` is among it, 2 if an element the page defined, 3 for
/// both.
fn set_inner_html(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let html = arg_str(scope, &a, 0);
    let (shows, made) = dd!(scope, |d| {
        let target = d.element(n).and_then(|e| e.template_contents).unwrap_or(n);
        for n in [n, target] {
            while let Some(c) = d.node(n).first_child {
                d.detach(c);
            }
        }
        for k in crate::dom2::fragment_nodes(d, n, &html) {
            d.append(target, k);
        }
        let scripts = has_script(&html) && d.descendants(target).any(|n| d.local_name(n) == Some("script"));
        (d.is_connected(n), u32::from(scripts) | u32::from(defined_in(d, target)) << 1)
    });
    dirty_if(shows);
    rv.set_uint32(made);
}

/// Whether there is a `<script` in any spelling.
fn has_script(html: &str) -> bool {
    html.match_indices('<').any(|(i, _)| html.as_bytes()[i + 1..].get(..6).is_some_and(|name| name.eq_ignore_ascii_case(b"script")))
}

fn get_id(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let v = dd!(scope, |d| d.attr(n, "id").unwrap_or("").to_string());
    rv.set(string(scope, &v));
}

fn get_class(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let v = dd!(scope, |d| d.attr(n, "class").unwrap_or("").to_string());
    rv.set(string(scope, &v));
}

fn set_attr_named(scope: &mut v8::PinScope, a: &Args, name: &str, value: String) {
    let Some(n) = this_node(scope, a) else { return };
    let shows = dd!(scope, |d| {
        let new = d.attr(n, name) != Some(value.as_str());
        d.set_attr(n, name, &value);
        new && d.is_connected(n)
    });
    dirty_if(shows);
}

fn set_id(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let v = arg_str(scope, &a, 0);
    set_attr_named(scope, &a, "id", v);
}

fn set_class(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let v = arg_str(scope, &a, 0);
    set_attr_named(scope, &a, "class", v);
}

fn get_attribute(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let name = arg_str(scope, &a, 0);
    match dd!(scope, |d| d.attr(n, &d.attr_name(n, name)).map(str::to_string)) {
        Some(s) => rv.set(string(scope, &s)),
        None => rv.set_null(),
    }
}

fn set_attribute(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let name = arg_str(scope, &a, 0);
    let name = dd!(scope, |d| d.attr_name(n, name));
    let v = arg_str(scope, &a, 1);
    set_attr_named(scope, &a, &name, v);
}

fn remove_attribute(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let name = arg_str(scope, &a, 0);
    let shows = dd!(scope, |d| {
        let name = d.attr_name(n, name);
        let had = d.attr(n, &name).is_some();
        d.remove_attr(n, &name);
        had && d.is_connected(n)
    });
    dirty_if(shows);
}

fn has_attribute(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let name = arg_str(scope, &a, 0);
    rv.set_bool(dd!(scope, |d| d.attr(n, &d.attr_name(n, name)).is_some()));
}

fn attr_names(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let names = dd!(scope, |d| d.element(n).map(|e| e.attrs.iter().map(|a| a.name.local.to_string()).collect::<Vec<_>>()).unwrap_or_default());
    let items: Vec<v8::Local<v8::Value>> = names.iter().map(|s| string(scope, s)).collect();
    rv.set(v8::Array::new_with_elements(scope, &items).into());
}

fn append_child(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(p) = this_node(scope, &a) else { return };
    let Some(c) = arg_node(scope, &a, 0) else { return };
    let shows = dd!(scope, |d| {
        let shows = d.is_connected(p) || d.is_connected(c);
        if d.node(c).parent.is_some() {
            d.detach(c);
        }
        // A fragment hands over its children.
        if matches!(d.node(c).data, NodeData::Document) {
            let kids: Vec<_> = d.children(c).collect();
            for k in kids {
                d.detach(k);
                d.append(p, k);
            }
        } else {
            d.append(p, c);
        }
        shows
    });
    dirty_if(shows);
    rv.set(a.get(0));
}

/// Whether taking `c` into `p` is no more than that: nothing the scripts around the natives (vmdom.js, webstd.js) have to
/// do more, or to refuse. No shadow trees, no script comes in, `c` does not hold `p`, no scope of ShadyCSS.
fn is_plain(d: &Document, p: NodeId, c: NodeId) -> bool {
    let takes = match &d.node(p).data {
        NodeData::Element(_) => d.attr(p, "class").is_none_or(|class| !class.contains("style-scope")),
        NodeData::Document => p != d.root(),
        _ => false,
    };
    let comes = match &d.node(c).data {
        NodeData::Element(_) | NodeData::Text(_) | NodeData::Comment(_) => true,
        NodeData::Document => c != d.root(),
        NodeData::Doctype { .. } => false,
    };
    takes
        && comes
        && p != c
        && !d.has_shadows()
        && d.local_name(c) != Some("script")
        && !defined_in(d, c)
        && (d.node(c).first_child.is_none()
            || (std::iter::successors(d.node(p).parent, |&n| d.node(n).parent).all(|n| n != c) && d.descendants(c).all(|n| d.local_name(n) != Some("script"))))
}

/// Whether `n` or something in it is called like an element the page defined.
fn defined_in(d: &Document, n: NodeId) -> bool {
    CE_NAMES.with(|c| {
        let names = c.borrow();
        !names.is_empty() && d.descendants(n).any(|n| d.local_name(n).is_some_and(|t| t.contains('-') && names.contains(t)))
    })
}

/// `insertPlain.call(parent, node, before)`: `appendChild` and `insertBefore` where they are nothing special (see
/// [`is_plain`]); `false`: nothing happened, it goes the long way.
fn insert_plain(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    rv.set_bool(false);
    let (Some(p), Some(c)) = (node_of(a.this().into()), node_of(a.get(0))) else { return };
    let before = match a.get(1) {
        b if b.is_null_or_undefined() => None,
        b => match node_of(b) {
            Some(b) if b != c => Some(b),
            _ => return,
        },
    };
    let shows = doc(|d| {
        if !is_plain(d, p, c) || before.is_some_and(|b| d.node(b).parent != Some(p)) {
            return None;
        }
        let shows = d.is_connected(p) || d.is_connected(c);
        let put = |d: &mut Document, n| match before {
            Some(b) => d.insert_before(b, n),
            None => d.append(p, n),
        };
        if matches!(d.node(c).data, NodeData::Document) {
            // A fragment hands over its children.
            for n in d.children(c).collect::<Vec<_>>() {
                put(d, n);
            }
        } else {
            put(d, c);
        }
        Some(shows)
    });
    if let Some(shows) = shows.flatten() {
        dirty_if(shows);
        rv.set_bool(true);
    }
}

/// `removePlain.call(parent, node)`: the same for `removeChild`.
fn remove_plain(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    rv.set_bool(false);
    let (Some(p), Some(c)) = (node_of(a.this().into()), node_of(a.get(0))) else { return };
    let shows = doc(|d| {
        if d.node(c).parent != Some(p) || d.has_shadows() || defined_in(d, c) {
            return None;
        }
        let shows = d.is_connected(c);
        d.detach(c);
        Some(shows)
    });
    if let Some(shows) = shows.flatten() {
        dirty_if(shows);
        rv.set_bool(true);
    }
}

fn insert_before(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(p) = this_node(scope, &a) else { return };
    let Some(c) = arg_node(scope, &a, 0) else { return };
    let reference = node_of(a.get(1));
    let shows = dd!(scope, |d| {
        let shows = d.is_connected(p) || d.is_connected(c);
        if d.node(c).parent.is_some() {
            d.detach(c);
        }
        let nodes: Vec<_> = if matches!(d.node(c).data, NodeData::Document) { d.children(c).collect() } else { vec![c] };
        for k in nodes {
            if k != c {
                d.detach(k);
            }
            match reference {
                Some(r) => d.insert_before(r, k),
                None => d.append(p, k),
            }
        }
        shows
    });
    dirty_if(shows);
    rv.set(a.get(0));
}

fn remove_child(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    if this_node(scope, &a).is_none() {
        return;
    }
    let Some(c) = arg_node(scope, &a, 0) else { return };
    let shows = dd!(scope, |d| {
        let shows = d.is_connected(c);
        d.detach(c);
        shows
    });
    dirty_if(shows);
    rv.set(a.get(0));
}

fn remove_self(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let shows = dd!(scope, |d| {
        let shows = d.is_connected(n);
        d.detach(n);
        shows
    });
    dirty_if(shows);
}

fn replace_child(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    if this_node(scope, &a).is_none() {
        return;
    }
    let Some(new) = arg_node(scope, &a, 0) else { return };
    let Some(old) = arg_node(scope, &a, 1) else { return };
    let shows = dd!(scope, |d| {
        let shows = d.is_connected(old) || d.is_connected(new);
        if d.node(new).parent.is_some() {
            d.detach(new);
        }
        let nodes: Vec<_> = if matches!(d.node(new).data, NodeData::Document) { d.children(new).collect() } else { vec![new] };
        for k in nodes {
            if k != new {
                d.detach(k);
            }
            d.insert_before(old, k);
        }
        d.detach(old);
        shows
    });
    dirty_if(shows);
    rv.set(a.get(1));
}

fn clone_node(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let deep = a.get(0).boolean_value(scope);
    let c = dd!(scope, |d| d.clone_node(n, deep));
    rv.set(wrap(scope, c));
}

fn query_selector(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    let text = arg_str(scope, &a, 0);
    let Some(list) = selectors(scope, &text) else { return };
    let found = dd!(scope, |d| query(d, root, &list, true));
    rv.set(opt_wrap(scope, found.first().copied()));
}

fn query_selector_all(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    let text = arg_str(scope, &a, 0);
    let Some(list) = selectors(scope, &text) else { return };
    let found = dd!(scope, |d| query(d, root, &list, false));
    rv.set(wrap_list(scope, found));
}

fn ce_find(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    // `__ceFind(name)`: only those called so.
    let only = if a.length() > 0 { arg_str(scope, &a, 0) } else { String::new() };
    let found = dd!(scope, |d| CE_NAMES.with(|c| {
        let names = c.borrow();
        let fits = |t: &str| if only.is_empty() { t.contains('-') && names.contains(t) } else { t == only };
        // Those in shadow trees are in the document as well.
        d.descendants_deep(root).filter(|&n| n != root && d.local_name(n).is_some_and(fits)).collect::<Vec<_>>()
    }));
    rv.set(wrap_list(scope, found));
}

fn by_tag(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    let want = arg_str(scope, &a, 0).to_lowercase();
    rv.set(live::list(scope, root, live::Kind::Tag, &want));
}

fn by_class(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    let want = arg_str(scope, &a, 0);
    rv.set(live::list(scope, root, live::Kind::Class, &want));
}

fn by_id(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(root) = this_node(scope, &a) else { return };
    let id = arg_str(scope, &a, 0);
    if id.is_empty() {
        return rv.set_null();
    }
    let found = dd!(scope, |d| {
        if root == d.root() { V.with(|v| v.borrow_mut().named.by_id(d, &id)) } else { d.descendants(root).find(|&n| d.attr(n, "id") == Some(id.as_str())) }
    });
    rv.set(opt_wrap(scope, found));
}

fn by_name(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let name = arg_str(scope, &a, 0);
    let found = doc(|d| V.with(|v| v.borrow_mut().named.by_name(d, &name))).flatten();
    rv.set(opt_wrap(scope, found));
}

fn matches_sel(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let text = arg_str(scope, &a, 0);
    let Some(list) = selectors(scope, &text) else { return };
    let mut cx = MatchContext::scoped(n);
    rv.set_bool(dd!(scope, |d| d.element(n).is_some() && list.0.iter().any(|s| matches_in(s, d, n, &mut cx))));
}

fn closest(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let text = arg_str(scope, &a, 0);
    let Some(list) = selectors(scope, &text) else { return };
    let mut cx = MatchContext::scoped(n);
    let found = dd!(scope, |d| {
        let mut cur = Some(n);
        while let Some(c) = cur {
            if d.element(c).is_some() && list.0.iter().any(|s| matches_in(s, d, c, &mut cx)) {
                return Some(c);
            }
            cur = d.node(c).parent;
        }
        None
    });
    rv.set(opt_wrap(scope, found));
}

fn contains(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    let Some(other) = node_of(a.get(0)) else { return rv.set_bool(false) };
    rv.set_bool(dd!(scope, |d| d.is_inclusive_descendant(other, n)));
}

fn create_element(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let name = arg_str(scope, &a, 0).to_lowercase();
    let n = dd!(scope, |d| {
        let n = d.create_element(&name);
        if name == "template" {
            // A template keeps its content in a separate fragment.
            let frag = d.create(NodeData::Document);
            if let NodeData::Element(e) = &mut d.node_mut(n).data {
                e.template_contents = Some(frag);
            }
        }
        n
    });
    rv.set(wrap(scope, n));
}

fn create_text(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let t = arg_str(scope, &a, 0);
    let n = dd!(scope, |d| d.create(NodeData::Text(t)));
    rv.set(wrap(scope, n));
}

fn create_comment(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let t = arg_str(scope, &a, 0);
    let n = dd!(scope, |d| d.create(NodeData::Comment(t)));
    rv.set(wrap(scope, n));
}

fn create_fragment(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    let n = dd!(scope, |d| d.create(NodeData::Document));
    rv.set(wrap(scope, n));
}

fn doc_part(scope: &mut v8::PinScope, mut rv: Ret, which: u8) {
    let n = dd!(scope, |d| match which {
        0 => d.find_first("body"),
        1 => d.find_first("head"),
        _ => d.find_first("html"),
    });
    rv.set(opt_wrap(scope, n));
}
fn get_body(scope: &mut v8::PinScope, _a: Args, rv: Ret) {
    doc_part(scope, rv, 0)
}
fn get_head(scope: &mut v8::PinScope, _a: Args, rv: Ret) {
    doc_part(scope, rv, 1)
}
fn get_html(scope: &mut v8::PinScope, _a: Args, rv: Ret) {
    doc_part(scope, rv, 2)
}

fn template_content(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = this_node(scope, &a) else { return };
    match dd!(scope, |d| d.element(n).and_then(|e| e.template_contents)) {
        Some(c) => rv.set(wrap(scope, c)),
        None => {}
    }
}

// ---- globals -------------------------------------------------------------------------------------------------

thread_local! {
    /// What the next script is called in stack traces.
    static NEXT_NAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(crate) fn name_next_script(url: Option<&str>) {
    NEXT_NAME.with(|n| *n.borrow_mut() = url.map(str::to_owned));
}

fn location() -> String {
    ST.with(|s| s.borrow().location.clone())
}

/// The address that says which origin the page is of.
fn site() -> String {
    ST.with(|s| {
        let s = s.borrow();
        s.site.clone().unwrap_or_else(|| s.location.clone())
    })
}

fn location_href(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set(string(scope, &location()));
}

fn ce_name(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let n = arg_str(scope, &a, 0).to_lowercase();
    CE_NAMES.with(|c| c.borrow_mut().insert(n));
}

/// `__attachShadow(host, fragment)`: the fragment is the shadow root of the host from now on.
fn attach_shadow(scope: &mut v8::PinScope, a: Args, rv: Ret) {
    let (Some(host), Some(root)) = (node_of(a.get(0)), node_of(a.get(1))) else { return };
    dd!(scope, |d| d.attach_shadow(host, root));
    let _ = rv;
    dirty();
}

/// `__declared()`: the shadow trees the page's HTML brought, as host, root and the template that describes it in turn.
fn declared_shadows(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    let found: Vec<NodeId> = dd!(scope, |d| d.declared_shadows().into_iter().filter_map(|(h, t)| Some([h, d.shadow_root(h)?, t])).flatten().collect());
    rv.set(wrap_list(scope, found));
}

/// `__defined(el)`: the custom element is one (`:defined`).
fn defined(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    if let Some(n) = node_of(a.get(0)) {
        doc(|d| d.set_defined(n));
    }
}

/// `__sheetText(id, css)`: what the constructed sheet `id` says from now on.
fn sheet_text(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let (id, css) = (a.get(0).uint32_value(scope).unwrap_or(0), arg_str(scope, &a, 1));
    doc(|d| d.set_sheet_text(id, &css));
    dirty();
}

/// `__adoptSheets(root, [id, …])`: the constructed sheets of the document or shadow root `root`.
fn adopt_sheets(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(root) = node_of(a.get(0)) else { return };
    let mut ids = Vec::new();
    if let Ok(list) = v8::Local::<v8::Array>::try_from(a.get(1)) {
        for i in 0..list.length() {
            ids.extend(list.get_index(scope, i).and_then(|v| v.uint32_value(scope)));
        }
    }
    doc(|d| d.adopt_sheets(root, ids));
    dirty();
}

/// `__linkState(el)`: how loading the sheet of the `<link>` went when the page was loaded (1 or 2; told once), or 0.
fn link_state(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = node_of(a.get(0)) else { return };
    rv.set_uint32(match dd!(scope, |d| d.take_link_state(n)) {
        None => 0,
        Some(nexus_dom::LinkState::Loaded) => 1,
        Some(nexus_dom::LinkState::Failed) => 2,
    });
}

/// `__linkSheets(el, url, [address, css, …])`: the sheets loaded for the `<link>` from `url`.
fn link_sheets(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(n) = node_of(a.get(0)) else { return };
    let url = arg_str(scope, &a, 1);
    let mut texts = Vec::new();
    if let Ok(list) = v8::Local::<v8::Array>::try_from(a.get(2)) {
        for i in 0..list.length() {
            texts.push(list.get_index(scope, i).map(|v| v.to_rust_string_lossy(scope)).unwrap_or_default());
        }
    }
    let sheets = texts.chunks_exact(2).map(|c| (c[0].clone(), std::sync::Arc::from(c[1].as_str()))).collect();
    doc(|d| d.set_link_sheets(n, &url, sheets));
    dirty();
}

fn cookie_get(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set(string(scope, &crate::bridge::cookie_read(&site())));
}

fn cookie_set(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let text = arg_str(scope, &a, 0);
    crate::bridge::cookie_write(&site(), &text);
}

/// `__tagProto(name, proto)`: elements with this local name get `proto` (it inherits from the node prototype).
fn tag_proto(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let name = arg_str(scope, &a, 0);
    if let Ok(proto) = v8::Local::<v8::Object>::try_from(a.get(1)) {
        let proto = v8::Global::new(scope, proto);
        V.with(|v| v.borrow_mut().tags.insert(name, Shape::new(proto)));
    }
}

fn navigate(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let url = arg_str(scope, &a, 0);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.live {
            s.nav = Some(url);
        } else {
            s.early = Some(url);
        }
    });
}

fn submit_form(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let Some(form) = arg_node(scope, &a, 0) else { return };
    let pressed = node_of(a.get(1));
    let location = site();
    let sent = dd!(scope, |d| crate::modules::encode_form(d, &location, form, pressed));
    ST.with(|s| s.borrow_mut().form = sent);
}

fn fetch_text(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let url = arg_str(scope, &a, 0);
    match crate::modules::fetch_text(&url) {
        Some(t) => rv.set(string(scope, &t)),
        None => rv.set_null(),
    }
}

fn http_args(scope: &mut v8::PinScope, a: &Args) -> (String, String, Vec<(String, String)>, Vec<u8>) {
    let method = arg_str(scope, a, 0);
    let url = arg_str(scope, a, 1);
    let headers = super::parse_headers(&arg_str(scope, a, 2));
    let body = super::body_bytes(arg_str(scope, a, 3));
    (method, url, headers, body)
}

/// What the page asked for about origins and cookies: the fifth argument, `mode credentials`. Without it (a caller
/// that knows nothing of it) the strictest reading that still works across origins holds.
fn how(scope: &mut v8::PinScope, a: &Args) -> crate::cors::How {
    let text = if a.length() > 4 { arg_str(scope, a, 4) } else { String::new() };
    let (mode, credentials) = text.split_once(' ').unwrap_or(("cors", "same-origin"));
    crate::cors::How { page: site(), mode: mode.into(), credentials: credentials.into() }
}

fn http(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let (method, url, headers, body) = http_args(scope, &a);
    let how = how(scope, &a);
    match super::encode_http(crate::cors::exchange(&how, &method, &url, &headers, &body, &|m, u, h, b| crate::modules::http_fetch(&how.page, m, u, h, b))) {
        Some(t) => rv.set(string(scope, &t)),
        None => rv.set_null(),
    }
}

fn http_start(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    use std::sync::atomic::Ordering::SeqCst;
    let (method, url, headers, body) = http_args(scope, &a);
    let (method, bin) = super::split_bin(method);
    let how = how(scope, &a);
    let id = super::HTTP_NEXT.fetch_add(1, SeqCst);
    super::HTTP_OPEN.fetch_add(1, SeqCst);
    let realm = frames::active();
    let spawned = std::thread::Builder::new().spawn(move || {
        let r = if method == "@script" {
            crate::modules::fetch_text(&url).map(|t| ("200\n".to_string(), t))
        } else {
            super::encode_as(bin, crate::cors::exchange(&how, &method, &url, &headers, &body, &|m, u, h, b| crate::modules::http_fetch(&how.page, m, u, h, b)))
        };
        if let Ok(mut d) = super::HTTP_DONE.lock() {
            d.push((id, r, realm));
        }
    });
    if spawned.is_err() {
        if let Ok(mut d) = super::HTTP_DONE.lock() {
            d.push((id, None, realm));
        }
    }
    rv.set_double(f64::from(id));
}

fn http_take(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    let mine = frames::active();
    let item = super::HTTP_DONE.lock().ok().and_then(|mut d| {
        // What a page or frame asked for that is gone.
        let before = d.len();
        d.retain(|(_, _, realm)| *realm == mine || frames::waits(*realm));
        super::HTTP_OPEN.fetch_sub(before - d.len(), std::sync::atomic::Ordering::SeqCst);
        let at = d.iter().position(|(_, _, realm)| *realm == mine)?;
        Some(d.remove(at))
    });
    match item {
        Some((id, r, _)) => {
            super::HTTP_OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            let (head, body) = r.unwrap_or_default();
            let items = [v8::Number::new(scope, f64::from(id)).into(), string(scope, &head), string(scope, &body)];
            rv.set(v8::Array::new_with_elements(scope, &items).into());
        }
        None => rv.set_null(),
    }
}

/// Compiles and runs `$src` in the global scope; `Err` carries the error text.
macro_rules! run_checked {
    ($scope:expr, $src:expr, $name:expr) => {{
        v8::tc_scope!(let tc, $scope);
        let code = v8::String::new(tc, $src);
        let origin = v8::String::new(tc, $name).map(|n| v8::ScriptOrigin::new(tc, n.into(), 0, 0, false, 0, None, false, false, false, None));
        let script = code.and_then(|c| v8::Script::compile(tc, c, origin.as_ref()));
        let result = {
            let _stay = frames::stay();
            script.and_then(|s| s.run(tc))
        };
        match result {
            Some(v) => Ok(v),
            None => {
                let ex = tc.exception().map(|e| e.to_rust_string_lossy(tc)).unwrap_or_else(|| "script error".into());
                let line = tc.message().and_then(|m| m.get_line_number(tc));
                // The page's `error` listeners hear of it.
                if let Some(e) = tc.exception() {
                    tc.reset();
                    let k = v8::String::new(tc, "__scriptFailed").unwrap();
                    let f = tc.get_current_context().global(tc).get(tc, k.into());
                    if let Some(f) = f.and_then(|f| v8::Local::<v8::Function>::try_from(f).ok()) {
                        let recv: v8::Local<v8::Value> = v8::undefined(tc).into();
                        let _stay = frames::stay();
                        let _ = f.call(tc, recv, &[e]);
                    }
                }
                Err(match line {
                    Some(l) => format!("{ex} (line {l})"),
                    None => ex,
                })
            }
        }
    }};
}

fn run_script(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let text = arg_str(scope, &a, 0);
    let name = if a.length() > 1 { arg_str(scope, &a, 1) } else { String::new() };
    let msg = match run_checked!(scope, &text, &name) {
        Ok(_) => String::new(),
        Err(e) => e,
    };
    dirty();
    rv.set(string(scope, &msg));
}

fn node_rect(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = node_of(a.get(0)) else { return rv.set_null() };
    // What is not in the document has no box: no reason to lay the page out.
    if !dd!(scope, |d| d.is_connected(n)) {
        return rv.set_null();
    }
    relayout_if_stale();
    let r = ST.with(|s| s.borrow_mut().rects.get(n));
    match r {
        Some(r) => {
            let items: Vec<v8::Local<v8::Value>> = r.iter().map(|&v| v8::Number::new(scope, f64::from(v)).into()).collect();
            rv.set(v8::Array::new_with_elements(scope, &items).into());
        }
        None => rv.set_null(),
    }
}

/// `__placesOld()`: whether a question for the place of an element would lay the page out first.
fn places_old(_scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set_bool(super::would_relayout());
}

fn computed_all(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = node_of(a.get(0)) else { return rv.set_null() };
    let mut items: Vec<v8::Local<v8::Value>> = Vec::new();
    for (k, v) in super::computed_pairs(n) {
        items.push(string(scope, k).into());
        items.push(string(scope, &v).into());
    }
    rv.set(v8::Array::new_with_elements(scope, &items).into());
}

/// `__computed(el, name, pseudo)`: a computed value (1 for `::before`, 2 for `::after`); `null` if there is none,
/// nothing if there is nobody to ask.
fn computed(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let Some(n) = node_of(a.get(0)) else { return rv.set_null() };
    if !dd!(scope, |d| d.is_connected(n)) {
        return rv.set_null();
    }
    let name = arg_str(scope, &a, 1);
    let pseudo = match a.get(2).uint32_value(scope) {
        Some(1) => crate::Pseudo::Before,
        Some(2) => crate::Pseudo::After,
        _ => crate::Pseudo::None,
    };
    match super::computed(n, pseudo, &name) {
        Ok(Some(v)) => rv.set(string(scope, &v).into()),
        Ok(None) => rv.set_null(),
        Err(()) => {}
    }
}

/// The bytes of a typed array, a `DataView` or an `ArrayBuffer`.
fn bytes_of(scope: &mut v8::PinScope, v: v8::Local<v8::Value>) -> Option<Vec<u8>> {
    let view: v8::Local<v8::ArrayBufferView> = match v.try_into() {
        Ok(view) => view,
        Err(_) => {
            let b = v8::Local::<v8::ArrayBuffer>::try_from(v).ok()?;
            v8::Uint8Array::new(scope, b, 0, b.byte_length())?.into()
        }
    };
    let mut bytes = vec![0; view.byte_length()];
    view.copy_contents(&mut bytes);
    Some(bytes)
}

/// `__canvas(op, id, node, numbers, texts, bytes)`: see `CanvasAsk` (the numbers are a `Float64Array`). Nothing if
/// there is nobody to ask, `null` for no answer.
fn canvas(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let op = arg_str(scope, &a, 0);
    let id = a.get(1).uint32_value(scope).unwrap_or(0);
    let node = node_of(a.get(2));
    let nums: Vec<f64> = bytes_of(scope, a.get(3)).unwrap_or_default().as_chunks().0.iter().map(|b| f64::from_ne_bytes(*b)).collect();
    let mut texts = Vec::new();
    if let Ok(list) = v8::Local::<v8::Array>::try_from(a.get(4)) {
        for i in 0..list.length() {
            if let Some(v) = list.get_index(scope, i) {
                texts.push(v.to_rust_string_lossy(scope));
            }
        }
    }
    let bytes = bytes_of(scope, a.get(5)).unwrap_or_default();
    let ask = crate::Ask::Canvas(crate::CanvasAsk { op: &op, id, node, nums: &nums, texts: &texts, bytes: &bytes });
    let Some(crate::Answer::Canvas(out)) = super::answer(&ask) else { return };
    match out {
        crate::CanvasAnswer::Nothing => rv.set_null(),
        crate::CanvasAnswer::Text(t) => rv.set(string(scope, &t).into()),
        crate::CanvasAnswer::Nums(n) => {
            let items: Vec<v8::Local<v8::Value>> = n.iter().map(|&n| v8::Number::new(scope, n).into()).collect();
            rv.set(v8::Array::new_with_elements(scope, &items).into());
        }
        crate::CanvasAnswer::Bytes(b) => {
            let store = v8::ArrayBuffer::new_backing_store_from_vec(b).make_shared();
            rv.set(v8::ArrayBuffer::with_backing_store(scope, &store).into());
        }
    }
}

/// `__hit(x, y, scroll)`: the element at the point of the window when the page is scrolled by `scroll`.
fn hit(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let [x, y, scroll] = [0, 1, 2].map(|i| a.get(i).number_value(scope).unwrap_or(0.0) as f32);
    relayout_if_stale();
    let found = match super::answer(&crate::Ask::Hit { x, y: y + scroll, scroll }) {
        Some(crate::Answer::Node(n)) => n,
        _ => None,
    };
    rv.set(opt_wrap(scope, found));
}

fn prefers_dark(_scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    rv.set_bool(crate::prefers_dark());
}

fn viewport(scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    let (w, h) = ST.with(|s| s.borrow().viewport);
    let items = [v8::Number::new(scope, f64::from(w)).into(), v8::Number::new(scope, f64::from(h)).into()];
    rv.set(v8::Array::new_with_elements(scope, &items).into());
}

/// `__media(element, op, arg)`: asks the media host (see `media_host.rs`); the answer is a string.
fn media(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let node = node_of(a.get(0)).map_or(usize::MAX, |n| n.index());
    let (op, arg) = (arg_str(scope, &a, 1), arg_str(scope, &a, 2));
    let r = crate::media_host::media_call(node, &op, &arg);
    rv.set(string(scope, &r));
}

/// `__mediaBytes(buffer, data)`: `appendBuffer` with the bytes as they are (a typed array or `ArrayBuffer`).
fn media_bytes(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let arg = arg_str(scope, &a, 0);
    let data = a.get(1);
    let view = match v8::Local::<v8::ArrayBufferView>::try_from(data) {
        Ok(view) => Some(view),
        Err(_) => v8::Local::<v8::ArrayBuffer>::try_from(data)
            .ok()
            .and_then(|b| v8::Uint8Array::new(scope, b, 0, b.byte_length()))
            .map(Into::into),
    };
    // Anything else: the caller goes the way of the strings.
    let Some(view) = view else { return rv.set_bool(false) };
    let mut bytes = vec![0; view.byte_length()];
    view.copy_contents(&mut bytes);
    crate::media_host::media_append(&arg, bytes);
    rv.set_bool(true);
}

fn resolve_url(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let (rel, base) = (arg_str(scope, &a, 0), arg_str(scope, &a, 1));
    let joined = match url::Url::parse(&base) {
        Ok(b) => b.join(&rel).ok(),
        Err(_) => url::Url::parse(&rel).ok(),
    };
    rv.set(string(scope, &joined.map(|u| u.to_string()).unwrap_or_default()));
}

fn url_parts_of(href: &str) -> Option<Vec<(&'static str, String)>> {
    let u = url::Url::parse(href).ok()?;
    let host = u.host_str().map(|h| u.port().map_or(h.to_string(), |p| format!("{h}:{p}"))).unwrap_or_default();
    // An empty query or fragment (`/a?`) counts as none.
    let part = |mark: char, text: Option<&str>| text.filter(|t| !t.is_empty()).map(|t| format!("{mark}{t}")).unwrap_or_default();
    Some(vec![
        ("href", u.to_string()),
        ("protocol", format!("{}:", u.scheme())),
        ("host", host),
        ("hostname", u.host_str().unwrap_or("").to_string()),
        ("port", u.port().map(|p| p.to_string()).unwrap_or_default()),
        ("pathname", u.path().to_string()),
        ("search", part('?', u.query())),
        ("hash", part('#', u.fragment())),
        ("origin", u.origin().ascii_serialization()),
        ("username", u.username().to_string()),
        ("password", u.password().unwrap_or("").to_string()),
    ])
}

fn object_of<'s>(scope: &mut v8::PinScope<'s, '_>, parts: &[(&str, String)]) -> v8::Local<'s, v8::Object> {
    let o = v8::Object::new(scope);
    for (k, v) in parts {
        let k = v8::String::new(scope, k).unwrap();
        let v = string(scope, v);
        o.set(scope, k.into(), v);
    }
    o
}

fn url_parts(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let href = arg_str(scope, &a, 0);
    match url_parts_of(&href) {
        Some(p) => rv.set(object_of(scope, &p).into()),
        None => rv.set_null(),
    }
}

fn log_line(scope: &mut v8::PinScope, a: &Args) {
    let mut parts = Vec::new();
    for i in 0..a.length() {
        let v = a.get(i);
        let s = if v.is_native_error() {
            // An error prints its stack (JSON would say `{}`).
            let stack = v8::Local::<v8::Object>::try_from(v).ok().and_then(|o| {
                let k = v8::String::new(scope, "stack")?;
                o.get(scope, k.into())
            });
            match stack {
                Some(st) if st.is_string() => st.to_rust_string_lossy(scope),
                _ => v.to_rust_string_lossy(scope),
            }
        } else if v.is_object() && !v.is_function() {
            match v8::json::stringify(scope, v) {
                Some(j) => j.to_rust_string_lossy(scope),
                None => v.to_rust_string_lossy(scope),
            }
        } else {
            v.to_rust_string_lossy(scope)
        };
        parts.push(s);
    }
    V.with(|v| v.borrow_mut().output.push(parts.join(" ")));
}

fn console_log(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    log_line(scope, &a);
}

/// Diagnostics (`NEXUS_PERF`): the marks of a page stand between the steps of the work.
fn say_mark(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    eprintln!("mark: {} {:?}", a.get(0).to_rust_string_lossy(scope), std::time::Instant::now());
}

fn report(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let line = format!("uncaught: {}", a.get(0).to_rust_string_lossy(scope));
    V.with(|v| v.borrow_mut().output.push(line));
}

/// The time in steps of 0.1 ms, which never goes back; realms count from when they began (`performance.now()`).
fn now(_scope: &mut v8::PinScope, _a: Args, mut rv: Ret) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let steps = START.get_or_init(std::time::Instant::now).elapsed().as_micros() / 100;
    rv.set_double(steps as f64);
}

fn run_jobs(scope: &mut v8::PinScope, _a: Args, _rv: Ret) {
    run_queue(scope);
    tell_rejected(scope);
}

/// The promise jobs, of whatever realm they are.
fn run_queue(scope: &mut v8::PinScope) {
    let _stay = frames::stay();
    scope.perform_microtask_checkpoint();
}

/// `NEXUS_JS_CONSOLE=1`: a promise nobody handled is reported (pages swallow errors this way).
extern "C" fn promise_rejected(msg: v8::PromiseRejectMessage) {
    v8::callback_scope!(unsafe scope, &msg);
    let _active = frames::follow(scope);
    let promise = msg.get_promise();
    match msg.get_event() {
        v8::PromiseRejectEvent::PromiseRejectWithNoHandler => {
            let value = msg.get_value().unwrap_or_else(|| v8::undefined(scope).into());
            let entry = (v8::Global::new(scope, promise), v8::Global::new(scope, value));
            V.with(|v| v.borrow_mut().rejected.push(entry));
        }
        // A handler came in time, before the jobs were done.
        v8::PromiseRejectEvent::PromiseHandlerAddedAfterReject => {
            let promise = v8::Global::new(scope, promise);
            V.with(|v| v.borrow_mut().rejected.retain(|(p, _)| *p != promise));
        }
        _ => {}
    }
}

/// The jobs are done: rejections still without a handler go to the page (`unhandledrejection`), and to the console
/// unless the page takes care of them.
fn tell_rejected(scope: &mut v8::PinScope) {
    let list = V.with(|v| std::mem::take(&mut v.borrow_mut().rejected));
    for (promise, value) in list {
        let (promise, value) = (v8::Local::new(scope, promise), v8::Local::new(scope, value));
        let heard = V8Realm::call(scope, "__unhandled", &[promise.into(), value]).is_some_and(|v| v.is_true());
        if heard {
            continue;
        }
        let stack = v8::Local::<v8::Object>::try_from(value).ok().and_then(|o| {
            let k = v8::String::new(scope, "stack")?;
            o.get(scope, k.into()).filter(|s| s.is_string())
        });
        let text = stack.unwrap_or(value).to_rust_string_lossy(scope);
        V.with(|v| v.borrow_mut().output.push(format!("unhandled rejection: {text}")));
    }
}

// ---- the realm -----------------------------------------------------------------------------------------------

/// A scripting realm backed by V8.
pub(crate) struct V8Realm {
    // Dropped first: handles must not outlive their isolate (which is never dropped, see `thread_isolate`).
    context: v8::Global<v8::Context>,
    isolate: *mut v8::OwnedIsolate,
    /// Which realm the thread's host state (`V`) belongs to; a newer realm may have taken it over.
    id: u32,
    /// False for a handle on a realm that belongs to somebody else.
    owned: bool,
    /// The number of the frame it is in; 0 for the page itself.
    frame: u32,
    /// When the next one-shot timer is due (epoch ms); refreshed after every task.
    due: Option<f64>,
    /// The same, with intervals: what the window wakes for.
    wake: Option<f64>,
}

static REALM_IDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

thread_local! {
    /// How many calls into realms lie on top of each other.
    static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn earlier(a: Option<std::time::Instant>, b: Option<std::time::Instant>) -> Option<std::time::Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

impl Drop for V8Realm {
    fn drop(&mut self) {
        // A page that replaces another creates its realm first and drops the old one after: only the owner clears.
        if !self.owned {
            return;
        }
        frames::end_frame(self.id);
        V.with(|v| {
            let mut v = v.borrow_mut();
            if v.owner == self.id {
                *v = V8St::default();
            }
        });
    }
}

thread_local! {
    static ISOLATE: std::cell::Cell<*mut v8::OwnedIsolate> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

thread_local! {
    /// The context whose scripts run now, for [`print_stack`].
    static RUNNING: RefCell<Option<v8::Global<v8::Context>>> = const { RefCell::new(None) };
}

/// The isolate of the window's thread, for [`report_stuck_script`].
static STUCK: std::sync::OnceLock<v8::IsolateHandle> = std::sync::OnceLock::new();

/// For interrupting the scripts of this thread; `None` before the first one.
pub(crate) fn isolate_handle() -> Option<v8::IsolateHandle> {
    let isolate = ISOLATE.with(std::cell::Cell::get);
    // SAFETY: the pointer is null or valid for the life of the process, and only this thread uses it.
    unsafe { isolate.as_ref() }.map(|isolate| isolate.thread_safe_handle())
}

/// Asks the running script, from another thread, to print where it is (stderr, `hang:` lines) and go on. Nothing is
/// printed while no script runs.
pub(crate) fn report_stuck_script() {
    if let Some(isolate) = STUCK.get() {
        isolate.request_interrupt(print_stack, std::ptr::null_mut());
    }
}

unsafe extern "C" fn print_stack(isolate: v8::UnsafeRawIsolatePtr, _data: *mut std::ffi::c_void) {
    for (function, script, line, column) in unsafe { stack_of(isolate, 25) } {
        eprintln!("hang:   {function} ({script}:{line}:{column})");
    }
}

/// Function, script, line and column of what runs now, innermost first. V8 calls this on the isolate's thread between
/// two instructions of the script.
unsafe fn stack_of(isolate: v8::UnsafeRawIsolatePtr, most: usize) -> Vec<(String, String, usize, usize)> {
    let mut isolate = unsafe { v8::Isolate::from_raw_isolate_ptr(isolate) };
    v8::callback_scope!(unsafe scope, &mut isolate);
    v8::scope!(let hs, scope);
    let Some(context) = RUNNING.with(|r| r.borrow().as_ref().map(|c| v8::Local::new(hs, c))) else { return Vec::new() };
    let scope = &mut v8::ContextScope::new(hs, context);
    let Some(stack) = v8::StackTrace::current_stack_trace(scope, most) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..stack.get_frame_count() {
        let Some(frame) = stack.get_frame(scope, i) else { continue };
        let name = |s: Option<v8::Local<v8::String>>, scope: &mut v8::PinScope| s.map(|s| s.to_rust_string_lossy(scope)).unwrap_or_default();
        let function = name(frame.get_function_name(scope), scope);
        let script = name(frame.get_script_name(scope), scope);
        // Addresses without their query: it can hold data of the user.
        let script = script.split(['?', '#']).next().unwrap_or("").to_owned();
        out.push((function, script, frame.get_line_number(), frame.get_column()));
    }
    out
}

/// Diagnostics (`NEXUS_JS_SAMPLE=<seconds>`): looks every millisecond where the scripts are, and after that time says
/// in which functions they were most often: at the top, and anywhere on the stack.
fn sample_scripts(isolate: v8::IsolateHandle) {
    let Some(seconds) = std::env::var("NEXUS_JS_SAMPLE").ok().and_then(|s| s.parse::<f64>().ok()) else { return };
    let _ = std::thread::Builder::new().name("js-sample".into()).spawn(move || {
        let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds);
        while std::time::Instant::now() < end {
            if !SAMPLE_DUE.swap(true, std::sync::atomic::Ordering::SeqCst) {
                isolate.request_interrupt(take_sample, std::ptr::null_mut());
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let samples = SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
        for (at, what) in [(0, "at the top"), (1, "on the stack")] {
            let mut all: Vec<_> = samples.iter().map(|(name, n)| (n[at], name)).filter(|(n, _)| *n > 0).collect();
            all.sort_by(|a, b| b.cmp(a));
            all.iter().take(5000).for_each(|(n, name)| eprintln!("sample {what}: {n:5} {name}"));
        }
    });
}

static SAMPLE_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SAMPLES: std::sync::LazyLock<std::sync::Mutex<HashMap<String, [u32; 2]>>> = std::sync::LazyLock::new(Default::default);

unsafe extern "C" fn take_sample(isolate: v8::UnsafeRawIsolatePtr, _data: *mut std::ffi::c_void) {
    SAMPLE_DUE.store(false, std::sync::atomic::Ordering::SeqCst);
    let frames = unsafe { stack_of(isolate, 60) };
    let mut samples = SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = std::collections::HashSet::new();
    let short = |f: &(String, String, usize, usize)| format!("{} ({}:{})", f.0, f.1.rsplit('/').next().unwrap_or(""), f.2);
    if !frames.is_empty() {
        let path: Vec<String> = frames.iter().map(short).collect();
        samples.entry(path.join(" < ")).or_default()[0] += 1;
    }
    for (i, (function, script, line, _)) in frames.into_iter().enumerate() {
        let name = format!("{function} ({}:{line})", script.rsplit('/').next().unwrap_or(""));
        let count = samples.entry(name.clone()).or_default();
        count[0] += u32::from(i == 0);
        count[1] += u32::from(seen.insert(name));
    }
}

/// One isolate per thread, shared by all realms (contexts) of the thread. V8 enters an isolate when it is created and
/// wants isolates dropped in reverse order of creation; realms come and go in any order (a new page is built before
/// the old one is dropped), so the isolate is created once and lives as long as the process.
fn thread_isolate() -> *mut v8::OwnedIsolate {
    ISOLATE.with(|c| {
        if c.get().is_null() {
            nexus_v8::init();
            let mut isolate = v8::Isolate::new(v8::CreateParams::default());
            isolate.set_microtasks_policy(v8::MicrotasksPolicy::Explicit);
            isolate.set_promise_reject_callback(promise_rejected);
            modules::install(&mut isolate);
            nexus_v8::own_isolate(&isolate);
            let _ = STUCK.set(isolate.thread_safe_handle());
            sample_scripts(isolate.thread_safe_handle());
            c.set(Box::into_raw(Box::new(isolate)));
        }
        c.get()
    })
}

impl V8Realm {
    pub(crate) fn new() -> V8Realm {
        let isolate = thread_isolate();
        let context = {
            // The pointer is valid for the life of the process; only this thread uses it, one call at a time.
            v8::scope!(let hs, unsafe { &mut *isolate });
            let c = v8::Context::new(hs, Default::default());
            v8::Global::new(hs, c)
        };
        let id = REALM_IDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        frames::begin_page(id);
        let mut r = V8Realm { context, isolate, id, due: None, wake: None, owned: true, frame: 0 };
        r.boot();
        r
    }

    /// The realm of the document `doc` a frame shows, beside that of the page, with the origin of the address `site`
    /// (its own may be `about:blank`). The caller keeps the document in place
    /// for as long as the realm lives.
    pub(crate) fn for_frame(frame: u32, doc: *mut Document, site: &str) -> V8Realm {
        let isolate = thread_isolate();
        let context = {
            v8::scope!(let hs, unsafe { &mut *isolate });
            let window = frames::take_window(frame, hs).map(|w| v8::Local::new(hs, w).into());
            let c = v8::Context::new(hs, v8::ContextOptions { global_object: window, ..Default::default() });
            v8::Global::new(hs, c)
        };
        let id = REALM_IDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        frames::begin_frame(id, doc, site);
        let mut r = V8Realm { context, isolate, id, due: None, wake: None, owned: true, frame };
        r.boot();
        r
    }

    /// A handle on a realm that belongs to somebody else.
    fn borrowed(context: v8::Global<v8::Context>, id: u32) -> V8Realm {
        V8Realm { context, isolate: thread_isolate(), id, due: None, wake: None, owned: false, frame: 0 }
    }

    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    fn fire(&mut self, node: NodeId, ty: &str) {
        self.scoped(|scope| {
            let t = wrap(scope, node);
            let ty = string(scope, ty);
            let no: v8::Local<v8::Value> = v8::Boolean::new(scope, false).into();
            Self::call(scope, "__dispatch", &[t, ty, no]);
            Self::checkpoint(scope);
        });
    }

    /// Runs `f` with a scope inside the realm's context.
    fn scoped<R>(&mut self, f: impl FnOnce(&mut v8::PinScope) -> R) -> R {
        let _active = activate(self.id);
        v8::scope!(let hs, unsafe { &mut *self.isolate });
        let ctx = v8::Local::new(hs, &self.context);
        let before = RUNNING.with(|r| r.replace(Some(self.context.clone())));
        let scope = &mut v8::ContextScope::new(hs, ctx);
        let depth = DEPTH.with(|d| d.replace(d.get() + 1));
        let out = f(scope);
        DEPTH.with(|d| d.set(depth));
        RUNNING.with(|r| r.replace(before));
        out
    }

    fn boot(&mut self) {
        let (id, frame) = (self.id, self.frame);
        let errors = self.scoped(|scope| {
            frames::register(id, frame, scope);
            let proto = v8::Object::new(scope);
            let cdata = v8::Object::new(scope);
            cdata.set_prototype(scope, proto.into());
            let g = scope.get_current_context().global(scope);
            for (name, o) in [("__NodeProto", proto), ("__CDataProto", cdata)] {
                let k = v8::String::new(scope, name).unwrap();
                g.set(scope, k.into(), o.into());
            }
            let st = (v8::Global::new(scope, proto), v8::Global::new(scope, cdata));
            V.with(|v| {
                let mut v = v.borrow_mut();
                v.proto = Some(Shape::new(st.0));
                v.cdata = Some(Shape::new(st.1));
            });

            let n = v8::Object::new(scope);
            def(scope, n, "tagName", tag_name);
            def(scope, n, "nodeType", node_type);
            def(scope, n, "isConnected", is_connected);
            def(scope, n, "namespace", namespace);
            def(scope, n, "localName", local_name);
            def(scope, n, "rename", rename);
            def(scope, n, "attrAt", attr_at);
            def(scope, n, "having", having);
            def(scope, n, "way", way);
            def(scope, n, "acting", acting);
            def(scope, n, "ownerDocument", owner_document);
            def(scope, n, "parentNode", parent_node);
            def(scope, n, "__root", root_of);
            def(scope, n, "parentElement", parent_element);
            def(scope, n, "firstChild", first_child);
            def(scope, n, "lastChild", last_child);
            def(scope, n, "nextSibling", next_sibling);
            def(scope, n, "previousSibling", prev_sibling);
            def(scope, n, "firstElementChild", first_element_child);
            def(scope, n, "childNodes", child_nodes);
            def(scope, n, "children", children);
            def(scope, n, "text", get_text);
            def(scope, n, "set_text", set_text);
            def(scope, n, "innerHTML", get_inner_html);
            def(scope, n, "set_innerHTML", set_inner_html);
            def(scope, n, "outerHTML", get_outer_html);
            def(scope, n, "id", get_id);
            def(scope, n, "set_id", set_id);
            def(scope, n, "className", get_class);
            def(scope, n, "set_className", set_class);
            def(scope, n, "content", template_content);
            def(scope, n, "body", get_body);
            def(scope, n, "head", get_head);
            def(scope, n, "documentElement", get_html);
            def(scope, n, "getAttribute", get_attribute);
            def(scope, n, "setAttribute", set_attribute);
            def(scope, n, "removeAttribute", remove_attribute);
            def(scope, n, "hasAttribute", has_attribute);
            def(scope, n, "getAttributeNames", attr_names);
            def(scope, n, "appendChild", append_child);
            def(scope, n, "insertBefore", insert_before);
            def(scope, n, "removeChild", remove_child);
            def(scope, n, "insertPlain", insert_plain);
            def(scope, n, "removePlain", remove_plain);
            def(scope, n, "remove", remove_self);
            def(scope, n, "replaceChild", replace_child);
            def(scope, n, "cloneNode", clone_node);
            def(scope, n, "querySelector", query_selector);
            def(scope, n, "querySelectorAll", query_selector_all);
            def(scope, n, "getElementsByTagName", by_tag);
            def(scope, n, "__ceFind", ce_find);
            def(scope, n, "getElementsByClassName", by_class);
            def(scope, n, "getElementById", by_id);
            def(scope, n, "matches", matches_sel);
            def(scope, n, "closest", closest);
            def(scope, n, "contains", contains);
            def(scope, n, "createElement", create_element);
            def(scope, n, "createTextNode", create_text);
            def(scope, n, "createComment", create_comment);
            def(scope, n, "createDocumentFragment", create_fragment);
            def(scope, n, "locationHref", location_href);
            def(scope, n, "runJobs", run_jobs);
            def(scope, n, "report", report);
            def(scope, n, "now", now);
            if std::env::var_os("NEXUS_PERF").is_some() {
                def(scope, n, "sayMark", say_mark);
            }
            let k = v8::String::new(scope, "__natives").unwrap();
            g.set(scope, k.into(), n.into());

            let console = v8::Object::new(scope);
            for name in ["log", "warn", "error", "info", "debug"] {
                def(scope, console, name, console_log);
            }
            let k = v8::String::new(scope, "console").unwrap();
            g.set(scope, k.into(), console.into());
            def(scope, g, "__fetchText", fetch_text);
            def(scope, g, "__http", http);
            def(scope, g, "__ceName", ce_name);
            def(scope, g, "__computed", computed);
            def(scope, g, "__hit", hit);
            def(scope, g, "__canvas", canvas);
            def(scope, g, "__attachShadow", attach_shadow);
            def(scope, g, "__declared", declared_shadows);
            def(scope, g, "__defined", defined);
            def(scope, g, "__sheetText", sheet_text);
            def(scope, g, "__adoptSheets", adopt_sheets);
            def(scope, g, "__linkState", link_state);
            def(scope, g, "__linkSheets", link_sheets);
            def(scope, g, "__httpStart", http_start);
            def(scope, g, "__httpTake", http_take);
            def(scope, g, "__runScript", run_script);
            def(scope, g, "__addModule", modules::add_module);
            def(scope, g, "__moduleNeeds", modules::module_needs);
            def(scope, g, "__modulesWhole", modules::modules_whole);
            def(scope, g, "__rect", node_rect);
            def(scope, g, "__placesOld", places_old);
            def(scope, g, "__computedAll", computed_all);
            def(scope, g, "__cookieGet", cookie_get);
            def(scope, g, "__cookieSet", cookie_set);
            def(scope, g, "__tagProto", tag_proto);
            def(scope, g, "__listProto", list_proto);
            def(scope, g, "__listLength", live::length);
            def(scope, g, "__byName", by_name);
            def(scope, g, "__navigate", navigate);
            def(scope, g, "__submitForm", submit_form);
            def(scope, g, "__viewport", viewport);
            def(scope, g, "__prefersDark", prefers_dark);
            def(scope, g, "__media", media);
            def(scope, g, "__mediaBytes", media_bytes);
            def(scope, g, "__resolveUrl", resolve_url);
            def(scope, g, "__urlParts", url_parts);
            standards::install(scope, g);
            frames::install(scope, g);

            let mut errors = Vec::new();
            // Diagnostics: `NEXUS_V8_PRELUDE=<file>` runs a script of yours before the page's (to wrap and log things).
            let extra = std::env::var_os("NEXUS_V8_PRELUDE").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
            // `NEXUS_VMDOM_JS=<file>` replaces vmdom.js, `NEXUS_WEBSTD_JS=<file>` webstd.js (trying changes without building).
            let dom = std::env::var_os("NEXUS_VMDOM_JS").and_then(|f| std::fs::read_to_string(f).ok());
            let canvas_js = std::env::var_os("NEXUS_CANVAS_JS").and_then(|f| std::fs::read_to_string(f).ok());
            let std_js = std::env::var_os("NEXUS_WEBSTD_JS").and_then(|f| std::fs::read_to_string(f).ok());
            for (name, src) in [("v8boot.js", include_str!("v8boot.js")), ("vmdom.js", dom.as_deref().unwrap_or(include_str!("vmdom.js"))), ("media.js", include_str!("media.js")), ("webstd.js", std_js.as_deref().unwrap_or(include_str!("webstd.js"))), ("canvas.js", canvas_js.as_deref().unwrap_or(include_str!("canvas.js"))), ("NEXUS_V8_PRELUDE", extra.as_str())] {
                if src.is_empty() {
                    continue;
                }
                if let Err(e) = run_checked!(scope, src, &format!("nexus:{name}")) {
                    errors.push(format!("{name}: {e}"));
                }
            }
            errors
        });
        if !errors.is_empty() {
            panic!("DOM prelude failed: {}", errors.join("; "));
        }
    }

    /// Calls the global function `name`; `None` when it does not exist or threw (the error goes to the console).
    pub(super) fn call<'s>(scope: &mut v8::PinScope<'s, '_>, name: &str, args: &[v8::Local<v8::Value>]) -> Option<v8::Local<'s, v8::Value>> {
        v8::tc_scope!(let tc, scope);
        let g = tc.get_current_context().global(tc);
        let k = v8::String::new(tc, name)?;
        let f = v8::Local::<v8::Function>::try_from(g.get(tc, k.into())?).ok()?;
        let recv: v8::Local<v8::Value> = v8::undefined(tc).into();
        let r = {
            let _stay = frames::stay();
            f.call(tc, recv, args)
        };
        if r.is_none() {
            let ex = tc.exception().map(|e| e.to_rust_string_lossy(tc)).unwrap_or_default();
            V.with(|v| v.borrow_mut().output.push(format!("uncaught: {ex}")));
        }
        r
    }

    fn checkpoint(scope: &mut v8::PinScope) {
        // A script is running (it made a frame): its jobs wait for its end.
        if DEPTH.with(std::cell::Cell::get) > 1 {
            return;
        }
        run_queue(scope);
        tell_rejected(scope);
        // New `<link>`s, or others than before in them.
        let due = doc(|d| d.links_due()).unwrap_or_default();
        if !due.is_empty() {
            let list = wrap_list(scope, due);
            Self::call(scope, "__linksDue", &[list]);
        }
    }

    /// Layout moved things: what observers watch is looked at again.
    pub(crate) fn layout_done(&mut self) {
        self.scoped(|scope| {
            Self::call(scope, "__layoutDone", &[]);
        });
        self.refresh_due();
    }

    fn refresh_due(&mut self) {
        (self.due, self.wake) = self.scoped(|scope| {
            let mut time = |name| Self::call(scope, name, &[]).and_then(|v| v.number_value(scope)).filter(|&n| n >= 0.0);
            (time("__nextTimer"), time("__nextWake"))
        });
    }

    fn install_document(&mut self, d: &mut Document) {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let root = d.root();
        self.scoped(|scope| {
            let w = wrap(scope, root);
            let g = scope.get_current_context().global(scope);
            let k = v8::String::new(scope, "document").unwrap();
            g.set(scope, k.into(), w);
            Self::call(scope, "__bootDocument", &[w]);
            Self::checkpoint(scope);
        });
    }

    pub(crate) fn set_location(&mut self, href: &str) {
        let _active = activate(self.id);
        ST.with(|s| s.borrow_mut().location = href.to_string());
        let mut parts = vec![("href", href.to_string())];
        if let Some(p) = url_parts_of(href) {
            parts.extend(p.into_iter().filter(|(k, _)| *k != "href" && *k != "port" && *k != "username" && *k != "password"));
        }
        self.scoped(|scope| {
            frames::set_token(scope);
            let o = object_of(scope, &parts);
            Self::call(scope, "__setLocation", &[o.into()]);
        });
    }

    fn ensure_document(&mut self, d: &mut Document) {
        let has_doc = self.scoped(|scope| {
            let g = scope.get_current_context().global(scope);
            let k = v8::String::new(scope, "document").unwrap();
            g.get(scope, k.into()).is_some_and(|v| !v.is_undefined())
        });
        if !has_doc {
            self.install_document(d);
        }
    }

    pub(crate) fn set_current_script(&mut self, d: &mut Document, node: Option<usize>) {
        self.ensure_document(d);
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            let el: v8::Local<v8::Value> = match node {
                Some(n) => wrap(scope, NodeId::from_index(n)),
                None => v8::null(scope).into(),
            };
            Self::call(scope, "__setCurrentScript", &[el]);
        });
    }

    pub(crate) fn run(&mut self, d: &mut Document, source: &str) -> Result<(), String> {
        let has_doc = self.scoped(|scope| {
            let g = scope.get_current_context().global(scope);
            let k = v8::String::new(scope, "document").unwrap();
            g.get(scope, k.into()).is_some_and(|v| !v.is_undefined())
        });
        if !has_doc {
            self.install_document(d);
        }
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let r = self.scoped(|scope| {
            let name = NEXT_NAME.with(|n| n.borrow_mut().take()).unwrap_or_else(location);
            let r = run_checked!(scope, source, &name).map(|_| ());
            Self::checkpoint(scope);
            r
        });
        self.refresh_due();
        r
    }

    pub(crate) fn run_due_timers_within(&mut self, d: &mut Document, budget: Option<std::time::Duration>) -> usize {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let limit = budget.map(|b| now + b.as_secs_f64() * 1000.0);
        let n = self.scoped(|scope| {
            let mut n = 0;
            if super::http_open() > 0 {
                if let Some(k) = Self::call(scope, "__pumpHttp", &[]).and_then(|v| v.number_value(scope)) {
                    n += k as usize;
                }
                Self::checkpoint(scope);
            }
            let now_v: v8::Local<v8::Value> = v8::Number::new(scope, now).into();
            let limit_v: v8::Local<v8::Value> = match limit {
                Some(l) => v8::Number::new(scope, l).into(),
                None => v8::undefined(scope).into(),
            };
            if let Some(k) = Self::call(scope, "__runTimers", &[now_v, limit_v]).and_then(|v| v.number_value(scope)) {
                n += k as usize;
            }
            Self::checkpoint(scope);
            n
        });
        // The page's frames have their turn; their scripts may reach into this document.
        let n = n + frames::run_timers(self.frame, budget);
        self.refresh_due();
        n
    }

    /// Runs what V8 itself left to do on this thread; the callbacks of scripts among it may use the page. True when there
    /// was something.
    pub(crate) fn run_engine_tasks(&mut self, d: &mut Document) -> bool {
        if nexus_v8::next_task().is_none_or(|t| t > std::time::Instant::now()) {
            return false;
        }
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            {
                let _stay = frames::stay();
                nexus_v8::run_tasks();
            }
            Self::checkpoint(scope);
        });
        self.refresh_due();
        true
    }

    pub(crate) fn next_timer_due(&self) -> Option<std::time::Instant> {
        earlier(self.instant_of(self.due), frames::next_timer(self.frame, false))
    }

    pub(crate) fn next_wakeup(&self) -> Option<std::time::Instant> {
        earlier(self.instant_of(self.wake), frames::next_timer(self.frame, true))
    }

    fn instant_of(&self, at: Option<f64>) -> Option<std::time::Instant> {
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let mut wait = at.map(|at| (at - now_ms).max(0.0));
        if super::http_open() > 0 {
            let arrived = super::HTTP_DONE.lock().is_ok_and(|d| !d.is_empty());
            let poll = if arrived { 0.0 } else { 2.0 };
            wait = Some(wait.map_or(poll, |w| w.min(poll)));
        }
        wait.map(|ms| std::time::Instant::now() + std::time::Duration::from_secs_f64(ms / 1000.0))
    }

    pub(crate) fn next_timer_in(&mut self) -> Option<f64> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        self.refresh_due();
        let framed = frames::next_timer(self.frame, false).map(|at| at.saturating_duration_since(std::time::Instant::now()).as_secs_f64() * 1000.0);
        let timer = self.due.map(|at| (at - now).max(0.0));
        let timer = framed.map_or(timer, |f| Some(timer.map_or(f, |t| t.min(f))));
        if super::http_open() > 0 {
            return Some(timer.map_or(1.0, |t| t.min(1.0)));
        }
        timer
    }

    pub(crate) fn finish_loading(&mut self, d: &mut Document) {
        self.ensure_document(d);
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            Self::call(scope, "__finishLoading", &[]);
            Self::checkpoint(scope);
        });
        self.refresh_due();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            // What the page asked for while it loaded is kept apart; a frame is sent on at once.
            if s.site.is_none() {
                s.nav = None;
            }
            s.live = true;
        });
    }

    pub(crate) fn dispatch(&mut self, d: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool) -> bool {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let r = self.scoped(|scope| {
            let t = Self::target(scope, target, "document");
            let tyv = string(scope, ty);
            let b: v8::Local<v8::Value> = v8::Boolean::new(scope, bubbles).into();
            let r = Self::call(scope, "__dispatch", &[t, tyv, b]);
            Self::checkpoint(scope);
            !r.is_some_and(|v| v.is_false())
        });
        self.refresh_due();
        r
    }

    fn target<'s>(scope: &mut v8::PinScope<'s, '_>, target: Option<NodeId>, fallback: &str) -> v8::Local<'s, v8::Value> {
        match target {
            Some(n) => wrap(scope, n),
            None => {
                let g = scope.get_current_context().global(scope);
                let k = v8::String::new(scope, fallback).unwrap();
                g.get(scope, k.into()).unwrap_or_else(|| v8::undefined(scope).into())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch_ex(&mut self, d: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)], texts: &[(&str, &str)]) -> bool {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let r = self.scoped(|scope| {
            // `resize` is the window's event; everything else without a node goes to the document.
            let t = Self::target(scope, target, if ty == "resize" { "window" } else { "document" });
            let tyv = string(scope, ty);
            let b: v8::Local<v8::Value> = v8::Boolean::new(scope, bubbles).into();
            let cls = string(scope, class);
            let obj = Self::props(scope, props);
            for (k, v) in texts {
                let k = v8::String::new(scope, k).unwrap();
                let v = string(scope, v);
                obj.set(scope, k.into(), v);
            }
            let r = Self::call(scope, "__dispatchEx", &[t, tyv, b, cls, obj.into()]);
            Self::checkpoint(scope);
            !r.is_some_and(|v| v.is_false())
        });
        self.refresh_due();
        r
    }

    pub(crate) fn mouse(&mut self, d: &mut Document, kind: crate::MouseKind, node: Option<NodeId>, props: &[(&str, f64)]) -> bool {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        let r = self.scoped(|scope| {
            let kind = string(scope, kind.name());
            let node = opt_wrap(scope, node);
            let props = Self::props(scope, props);
            let r = Self::call(scope, "__mouse", &[kind, node, props.into()]);
            Self::checkpoint(scope);
            !r.is_some_and(|v| v.is_false())
        });
        self.refresh_due();
        r
    }

    pub(crate) fn fullscreen_is(&mut self, d: &mut Document, on: bool) {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            let on: v8::Local<v8::Value> = v8::Boolean::new(scope, on).into();
            Self::call(scope, "__fullscreenIs", &[on]);
            Self::checkpoint(scope);
        });
        self.refresh_due();
    }

    /// What an event carries, as an object.
    fn props<'s>(scope: &mut v8::PinScope<'s, '_>, props: &[(&str, f64)]) -> v8::Local<'s, v8::Object> {
        let obj = v8::Object::new(scope);
        for (name, v) in props {
            let k = v8::String::new(scope, name).unwrap();
            let v: v8::Local<v8::Value> = if crate::js::is_flag(name) { v8::Boolean::new(scope, *v != 0.0).into() } else { v8::Number::new(scope, *v).into() };
            obj.set(scope, k.into(), v);
        }
        obj
    }

    fn wrapper_of<'s>(scope: &mut v8::PinScope<'s, '_>, node: usize) -> Option<v8::Local<'s, v8::Value>> {
        V.with(|v| v.borrow().wrappers.get(&(node as u32)).map(|g| v8::Local::new(scope, g).into()))
    }

    pub(crate) fn has_listener(&mut self, node: usize, ty: &str) -> bool {
        self.scoped(|scope| {
            let Some(w) = Self::wrapper_of(scope, node) else { return false };
            let tyv = string(scope, ty);
            Self::call(scope, "__hasListener", &[w, tyv]).is_some_and(|v| v.is_true())
        })
    }

    pub(crate) fn listener_report(&mut self, d: &mut Document, node: usize) -> String {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            let Some(w) = Self::wrapper_of(scope, node) else { return String::new() };
            Self::call(scope, "__listenerReport", &[w]).map(|v| v.to_rust_string_lossy(scope)).unwrap_or_default()
        })
    }

    pub(crate) fn fragment(&mut self, d: &mut Document, href: &str) {
        let _active = activate(self.id);
        let _lend = VmRealm::enter(d);
        self.scoped(|scope| {
            let h = string(scope, href);
            Self::call(scope, "__fragment", &[h]);
            Self::checkpoint(scope);
        });
        self.refresh_due();
    }

    pub(crate) fn set_scroll(&mut self, y: f32) {
        self.scoped(|scope| {
            let g = scope.get_current_context().global(scope);
            for k in ["scrollY", "pageYOffset"] {
                let k = v8::String::new(scope, k).unwrap();
                let v = v8::Number::new(scope, f64::from(y));
                g.set(scope, k.into(), v.into());
            }
        });
    }

    pub(crate) fn take_console(&mut self) -> Vec<String> {
        let _active = activate(self.id);
        V.with(|v| std::mem::take(&mut v.borrow_mut().output))
    }
}

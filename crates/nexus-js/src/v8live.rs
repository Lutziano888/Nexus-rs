//! Live lists of nodes: `childNodes`, `children`, `getElementsByTagName` and `getElementsByClassName` answer with an
//! object that shows the tree as it is now, however long a script holds it. Pages rely on that: they empty a node with
//! `while (list.length) other.appendChild(list[0])`, which would never end on a list of then.
//!
//! What a list holds is found once and kept while the tree stands, so a loop over it costs one walk.

use std::rc::Rc;

use v8::Intercepted;

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    ChildNodes,
    Children,
    Tag,
    Class,
}

/// One list handed out: what it lists, and what that was when somebody last looked.
struct List {
    root: NodeId,
    kind: Kind,
    /// The name or the classes looked for.
    wanted: Box<str>,
    /// The object scripts hold: the same question gets the same one, as in a browser.
    object: v8::Global<v8::Object>,
    at: (u64, u64),
    nodes: Option<Rc<[NodeId]>>,
}

#[derive(Default)]
pub(super) struct Lists {
    all: Vec<List>,
    of_node: HashMap<(u32, Kind), u32>,
    of_name: HashMap<(u32, Kind, Box<str>), u32>,
    template: Option<v8::Global<v8::ObjectTemplate>>,
    /// Lists whose nodes are kept now.
    full: usize,
}

/// The nodes of this many lists are kept; then all are looked for anew.
const MAX_FULL: usize = 2048;
/// Nodes have three internal fields, lists two: their number and the realm.
const FIELDS: usize = 2;

fn find(d: &Document, root: NodeId, kind: Kind, wanted: &str) -> Rc<[NodeId]> {
    let below = || d.descendants(root).filter(|&n| n != root);
    match kind {
        Kind::ChildNodes => d.children(root).collect(),
        Kind::Children => d.element_children(root).collect(),
        Kind::Tag => below().filter(|&n| d.local_name(n).is_some_and(|t| wanted == "*" || t == wanted)).collect(),
        Kind::Class => {
            let want: Vec<&str> = wanted.split_ascii_whitespace().collect();
            let has = |n: NodeId| d.attr(n, "class").is_some_and(|c| want.iter().all(|w| c.split_ascii_whitespace().any(|x| x == *w)));
            if want.is_empty() { Rc::new([]) } else { below().filter(|&n| has(n)).collect() }
        }
    }
}

/// The nodes list `id` of the active realm shows now.
fn nodes(id: u32) -> Option<Rc<[NodeId]>> {
    doc(|d| {
        V.with(|v| {
            let lists = &mut v.borrow_mut().lists;
            let list = lists.all.get(id as usize)?;
            let at = (d.tree_version(), if list.kind == Kind::Class { d.class_version() } else { 0 });
            if let Some(nodes) = list.nodes.as_ref().filter(|_| list.at == at) {
                return Some(nodes.clone());
            }
            let nodes = find(d, list.root, list.kind, &list.wanted);
            if list.nodes.is_none() {
                if lists.full >= MAX_FULL {
                    lists.all.iter_mut().for_each(|l| l.nodes = None);
                    lists.full = 0;
                }
                lists.full += 1;
            }
            let list = &mut lists.all[id as usize];
            (list.at, list.nodes) = (at, Some(nodes.clone()));
            Some(nodes)
        })
    })?
}

/// The list of `kind` at `root`, for the lists of names with what they look for.
pub(super) fn list<'s>(scope: &mut v8::PinScope<'s, '_>, root: NodeId, kind: Kind, wanted: &str) -> v8::Local<'s, v8::Value> {
    let node = root.index() as u32;
    let named = matches!(kind, Kind::Tag | Kind::Class);
    let known = V.with(|v| {
        let lists = &v.borrow().lists;
        let id = if named { lists.of_name.get(&(node, kind, wanted.into())) } else { lists.of_node.get(&(node, kind)) };
        id.map(|&id| v8::Local::new(scope, &lists.all[id as usize].object))
    });
    if let Some(object) = known {
        return object.into();
    }
    let template = V.with(|v| v.borrow().lists.template.as_ref().map(|t| v8::Local::new(scope, t)));
    let template = template.unwrap_or_else(|| {
        let t = v8::ObjectTemplate::new(scope);
        t.set_internal_field_count(FIELDS);
        t.set_indexed_property_handler(v8::IndexedPropertyHandlerConfiguration::new().getter(item).query(has).enumerator(indices));
        V.with(|v| v.borrow_mut().lists.template = Some(v8::Global::new(scope, t)));
        t
    });
    let object = template.new_instance(scope).expect("list");
    if let Some(p) = V.with(|v| v.borrow().list_proto.as_ref().map(|p| v8::Local::new(scope, p))) {
        object.set_prototype(scope, p.into());
    }
    let kept = v8::Global::new(scope, object);
    let id = V.with(|v| {
        let lists = &mut v.borrow_mut().lists;
        let id = lists.all.len() as u32;
        lists.all.push(List { root, kind, wanted: wanted.into(), object: kept, at: (0, 0), nodes: None });
        if named {
            lists.of_name.insert((node, kind, wanted.into()), id);
        } else {
            lists.of_node.insert((node, kind), id);
        }
        id
    });
    for (field, value) in [(0, id), (1, frames::active())] {
        let value = v8::Integer::new_from_unsigned(scope, value);
        object.set_internal_field(field, value.into());
    }
    object.into()
}

/// The number and the realm of a list; `None` for any other object.
fn list_id(scope: &mut v8::PinScope, o: v8::Local<v8::Object>) -> Option<(u32, u32)> {
    if o.internal_field_count() != FIELDS {
        return None;
    }
    let field = |i| v8::Local::<v8::Value>::try_from(o.get_internal_field(scope, i)?).ok()?.uint32_value(scope);
    Some((field(0)?, field(1)?))
}

/// Runs `f` on the nodes of a list, with its realm the active one.
fn on<R>(scope: &mut v8::PinScope, o: v8::Local<v8::Object>, f: impl FnOnce(&mut v8::PinScope, &[NodeId]) -> R) -> Option<R> {
    let (id, realm) = list_id(scope, o)?;
    let _active = if realm == frames::active() { None } else if frames::alive(realm) { frames::activate(realm) } else { return None };
    let nodes = nodes(id)?;
    Some(f(scope, &nodes))
}

fn item<'s>(scope: &mut v8::PinScope<'s, '_>, i: u32, a: v8::PropertyCallbackArguments<'s>, mut rv: v8::ReturnValue<v8::Value>) -> Intercepted {
    let found = on(scope, a.holder(), |scope, nodes| match nodes.get(i as usize) {
        Some(&n) => {
            rv.set(wrap(scope, n));
            true
        }
        None => false,
    });
    if found == Some(true) { Intercepted::kYes } else { Intercepted::kNo }
}

fn has<'s>(scope: &mut v8::PinScope<'s, '_>, i: u32, a: v8::PropertyCallbackArguments<'s>, mut rv: v8::ReturnValue<v8::Integer>) -> Intercepted {
    if on(scope, a.holder(), |_, nodes| (i as usize) < nodes.len()) == Some(true) {
        rv.set_uint32(v8::PropertyAttribute::READ_ONLY.as_u32());
        return Intercepted::kYes;
    }
    Intercepted::kNo
}

fn indices<'s>(scope: &mut v8::PinScope<'s, '_>, a: v8::PropertyCallbackArguments<'s>, mut rv: v8::ReturnValue<v8::Array>) {
    let n = on(scope, a.holder(), |_, nodes| nodes.len()).unwrap_or(0);
    let all: Vec<v8::Local<v8::Value>> = (0..n as u32).map(|i| v8::Integer::new_from_unsigned(scope, i).into()).collect();
    rv.set(v8::Array::new_with_elements(scope, &all));
}

/// `__listLength.call(list)`: how many nodes the list shows now; `undefined` for anything else.
pub(super) fn length(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    if let Some(n) = on(scope, a.this(), |_, nodes| nodes.len()) {
        rv.set_uint32(n as u32);
    }
}

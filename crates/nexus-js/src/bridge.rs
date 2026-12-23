use std::rc::Rc;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;

use boa_engine::object::builtins::JsFunction;
use boa_engine::object::{FunctionObjectBuilder, ObjectInitializer};
use boa_engine::property::{Attribute, PropertyDescriptor};
use boa_engine::{js_string, Context, JsError, JsNativeError, JsObject, JsResult, JsValue, NativeFunction, Source};
use crate::dom2 as d2;
use nexus_css::{matches, parse_selector_list, SelectorList};
use nexus_dom::{Document, NodeData, NodeId};

/// Console lines kept per page.
const MAX_LOG: usize = 500;
/// Loop iterations one script may run before it is stopped.
const LOOP_LIMIT: u64 = 3_000_000;
const RECURSION_LIMIT: usize = 1200;
/// Slots of the JS value stack (Boa's default is 10 KiB; YouTube's deep call chains need more).
const STACK_LIMIT: usize = 256 * 1024;
/// Scripts longer than this are not run.
const MAX_SCRIPT: usize = 16 << 20;

thread_local! {
    static DOC: Cell<*mut Document> = const { Cell::new(ptr::null_mut()) };
}

/// What one realm keeps besides the engine: the wrapper of every node a script has seen (so `a === a`), the two
/// prototypes, the console and whether the document changed. It lives in the context, not in thread-locals, so
/// several realms can share a thread and drop in the right order.
pub(crate) struct State {
    wrappers: HashMap<usize, JsObject>,
    node_proto: Option<JsObject>,
    list_proto: Option<JsObject>,
    log: Vec<String>,
    dirty: bool,
    pub(crate) rects: HashMap<usize, [f32; 4]>,
    pub(crate) styles: HashMap<usize, std::sync::Arc<Vec<(&'static str, String)>>>,
    pub(crate) wants_styles: bool,
    pub(crate) net_out: Vec<crate::net::NetRequest>,
    pub(crate) base: String,
    pub(crate) events: crate::events::Events,
    /// The selection of the focused text control, and one a script asked for (`setSelectionRange`, `select`).
    pub(crate) selection: Option<(usize, usize, usize)>,
    pub(crate) pending_selection: Option<(usize, usize, usize)>,
}

pub(crate) fn st(cx: &Context) -> &RefCell<State> {
    cx.get_data::<RefCell<State>>().expect("realm state")
}

impl State {
    pub(crate) fn node_proto_clone(&self) -> Option<JsObject> {
        self.node_proto.clone()
    }
}

/// Whether the node hangs below the document root: only changes there can alter what is shown.
pub(crate) fn live(d: &Document, id: NodeId) -> bool {
    let mut cur = Some(id);
    while let Some(n) = cur {
        if n == d.root() {
            return true;
        }
        cur = d.node(n).parent;
    }
    false
}

/// Marks the page dirty when `changed`, i.e. when the change touched the live tree.
pub(crate) fn dirty_if(cx: &Context, changed: bool) {
    if changed {
        dirty(cx);
    }
}

pub(crate) fn dirty(cx: &Context) {
    st(cx).borrow_mut().dirty = true;
}

/// Runs `f` on the document lent to the running script. Never nest calls.
/// Lends `doc` to scripts until [`unlend`]; returns what was lent before.
pub(crate) fn lend(doc: &mut Document) -> *mut Document {
    DOC.with(|d| d.replace(doc as *mut Document))
}

pub(crate) fn unlend(prev: *mut Document) {
    DOC.with(|d| d.set(prev));
}

pub(crate) fn with_doc<R>(f: impl FnOnce(&mut Document) -> R) -> JsResult<R> {
    let p = DOC.with(Cell::get);
    if p.is_null() {
        return Err(JsNativeError::typ().with_message("the document is not available").into());
    }
    // SAFETY: the pointer is set only while `Scripting::run` holds the `&mut Document`, and every caller uses the
    // reference briefly without calling back into script code.
    Ok(f(unsafe { &mut *p }))
}

pub(crate) fn log(cx: &Context, line: String) {
    let mut s = st(cx).borrow_mut();
    if s.log.len() < MAX_LOG {
        s.log.push(line);
    }
}

pub(crate) fn arg_str(args: &[JsValue], i: usize, cx: &mut Context) -> JsResult<String> {
    match args.get(i) {
        Some(v) => Ok(v.to_string(cx)?.to_std_string_escaped()),
        None => Ok(String::new()),
    }
}

pub(crate) fn node_of(v: &JsValue, cx: &mut Context) -> JsResult<NodeId> {
    let o = v.as_object().ok_or_else(|| JsError::from(JsNativeError::typ().with_message("not a node")))?;
    let id = o.get(js_string!("__id"), cx)?;
    let i = id.as_number().ok_or_else(|| JsError::from(JsNativeError::typ().with_message("not a node")))?;
    Ok(NodeId::from_index(i as usize))
}

pub(crate) fn wrap(id: NodeId, cx: &mut Context) -> JsResult<JsValue> {
    if let Some(o) = st(cx).borrow().wrappers.get(&id.index()).cloned() {
        return Ok(o.into());
    }
    let proto = st(cx).borrow().node_proto.clone();
    let o = JsObject::with_object_proto(cx.intrinsics());
    o.set_prototype(proto);
    o.define_property_or_throw(
        js_string!("__id"),
        PropertyDescriptor::builder().value(id.index() as f64).writable(false).enumerable(false).configurable(false),
        cx,
    )?;
    st(cx).borrow_mut().wrappers.insert(id.index(), o.clone());
    Ok(o.into())
}

fn opt_wrap(id: Option<NodeId>, cx: &mut Context) -> JsResult<JsValue> {
    match id {
        Some(id) => wrap(id, cx),
        None => Ok(JsValue::null()),
    }
}

fn func(f: boa_engine::native_function::NativeFunctionPointer, cx: &mut Context) -> JsFunction {
    FunctionObjectBuilder::new(cx.realm(), NativeFunction::from_fn_ptr(f)).build()
}

pub(crate) fn selectors(text: &str) -> JsResult<SelectorList> {
    parse_selector_list(text).map_err(|_| JsNativeError::syntax().with_message(format!("'{text}' is not a valid selector")).into())
}

/// Elements below `root` (not `root` itself) that match `list`, in document order.
fn query(doc: &Document, root: NodeId, list: &SelectorList, first_only: bool) -> Vec<NodeId> {
    let mut out = Vec::new();
    for n in doc.descendants(root) {
        if n != root && doc.element(n).is_some() && list.0.iter().any(|s| matches(s, doc, n)) {
            out.push(n);
            if first_only {
                break;
            }
        }
    }
    out
}

fn array(ids: Vec<NodeId>, cx: &mut Context) -> JsResult<JsValue> {
    let items = ids.into_iter().map(|i| wrap(i, cx)).collect::<JsResult<Vec<_>>>()?;
    Ok(boa_engine::object::builtins::JsArray::from_iter(items, cx).into())
}

// ---------- document and element methods ----------

fn query_selector(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let root = node_of(this, cx)?;
    let list = selectors(&arg_str(args, 0, cx)?)?;
    let found = with_doc(|d| query(d, root, &list, true))?;
    opt_wrap(found.first().copied(), cx)
}

fn query_selector_all(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let root = node_of(this, cx)?;
    let list = selectors(&arg_str(args, 0, cx)?)?;
    let found = with_doc(|d| query(d, root, &list, false))?;
    array(found, cx)
}

fn get_element_by_id(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let root = node_of(this, cx)?;
    let id = arg_str(args, 0, cx)?;
    let found = with_doc(|d| d.descendants(root).find(|&n| d.attr(n, "id") == Some(id.as_str())))?;
    opt_wrap(found, cx)
}

fn get_elements_by_class_name(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let root = node_of(this, cx)?;
    let want = arg_str(args, 0, cx)?;
    let found = with_doc(|d| {
        d.descendants(root)
            .filter(|&n| n != root && d.attr(n, "class").is_some_and(|c| want.split_whitespace().all(|w| c.split_whitespace().any(|x| x == w))))
            .collect::<Vec<_>>()
    })?;
    array(found, cx)
}

fn get_elements_by_tag_name(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let root = node_of(this, cx)?;
    let tag = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let found = with_doc(|d| {
        d.descendants(root).filter(|&n| n != root && d.local_name(n).is_some_and(|t| tag == "*" || t == tag)).collect::<Vec<_>>()
    })?;
    array(found, cx)
}

fn create_element(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let tag = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let id = with_doc(|d| d.create_element(&tag))?;
    wrap(id, cx)
}

fn create_text_node(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let text = arg_str(args, 0, cx)?;
    let id = with_doc(|d| d.create(NodeData::Text(text)))?;
    wrap(id, cx)
}

fn get_attribute(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let name = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let v = with_doc(|d| d.attr(id, &name).map(str::to_string))?;
    Ok(v.map_or(JsValue::null(), |s| JsValue::from(boa_engine::JsString::from(s.as_str()))))
}

fn set_attribute(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let name = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let value = arg_str(args, 1, cx)?;
    let changed = with_doc(|d| {
        let changed = d.attr(id, &name) != Some(value.as_str()) && live(d, id);
        d.set_attr(id, &name, &value);
        changed
    })?;
    dirty_if(cx, changed);
    Ok(JsValue::undefined())
}

fn remove_attribute(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let name = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let changed = with_doc(|d| {
        let changed = d.attr(id, &name).is_some() && live(d, id);
        d.remove_attr(id, &name);
        changed
    })?;
    dirty_if(cx, changed);
    Ok(JsValue::undefined())
}

fn has_attribute(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let name = arg_str(args, 0, cx)?.to_ascii_lowercase();
    Ok(with_doc(|d| d.attr(id, &name).is_some())?.into())
}

fn append_child(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let parent = node_of(this, cx)?;
    let child = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    // A node cannot become its own ancestor.
    let cycle = with_doc(|d| d.descendants(child).any(|n| n == parent))?;
    if cycle {
        return Err(JsNativeError::typ().with_message("the new child contains the parent").into());
    }
    let changed = with_doc(|d| {
        let changed = live(d, parent) || live(d, child);
        for c in d2::expand(d, child) {
            d.append(parent, c);
        }
        changed
    })?;
    dirty_if(cx, changed);
    Ok(args[0].clone())
}

fn insert_before(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let parent = node_of(this, cx)?;
    let child = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    let reference = match args.get(1) {
        Some(v) if !v.is_null_or_undefined() => Some(node_of(v, cx)?),
        _ => None,
    };
    let cycle = with_doc(|d| d.descendants(child).any(|n| n == parent))?;
    if cycle {
        return Err(JsNativeError::typ().with_message("the new child contains the parent").into());
    }
    let changed = with_doc(|d| {
        let changed = live(d, parent) || live(d, child);
        for c in d2::expand(d, child) {
            match reference {
                Some(r) if d.node(r).parent == Some(parent) => d.insert_before(r, c),
                _ => d.append(parent, c),
            }
        }
        changed
    })?;
    dirty_if(cx, changed);
    Ok(args[0].clone())
}

fn remove_child(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let parent = node_of(this, cx)?;
    let child = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    let (ok, changed) = with_doc(|d| {
        let is_child = d.node(child).parent == Some(parent);
        let changed = is_child && live(d, child);
        if is_child {
            d.detach(child);
        }
        (is_child, changed)
    })?;
    if !ok {
        return Err(JsNativeError::typ().with_message("the node is not a child of this node").into());
    }
    dirty_if(cx, changed);
    Ok(args[0].clone())
}

fn remove_self(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let changed = with_doc(|d| {
        let changed = live(d, id);
        d.detach(id);
        changed
    })?;
    dirty_if(cx, changed);
    Ok(JsValue::undefined())
}

// ---------- accessors ----------

fn get_text(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let t = with_doc(|d| match &d.node(id).data {
        NodeData::Text(t) | NodeData::Comment(t) => t.clone(),
        _ => d.text_content(id),
    })?;
    Ok(boa_engine::JsString::from(t.as_str()).into())
}

fn set_text(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let text = arg_str(args, 0, cx)?;
    let changed = with_doc(|d| {
        let changed = live(d, id);
        d.set_text_content(id, &text);
        changed
    })?;
    dirty_if(cx, changed);
    Ok(JsValue::undefined())
}

// ---------- selection of a text control ----------

/// The selection the host handed over, when it belongs to `node`: (`selectionStart`, `selectionEnd`).
fn selection_of(cx: &Context, id: NodeId) -> Option<(usize, usize)> {
    match st(cx).borrow().selection {
        Some((node, start, end)) if node == id.index() => Some((start, end)),
        _ => None,
    }
}

/// Keeps a selection a script asks for: the getters show it at once, the window applies it after the script.
fn request_selection(cx: &mut Context, id: NodeId, start: usize, end: usize) {
    let (start, end) = (start.min(end), start.max(end));
    let mut s = st(cx).borrow_mut();
    s.selection = Some((id.index(), start, end));
    s.pending_selection = Some((id.index(), start, end));
}

fn selection_start(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(selection_of(cx, id).map_or(0.0, |(start, _)| start as f64).into())
}

fn selection_end(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(selection_of(cx, id).map_or(0.0, |(_, end)| end as f64).into())
}

/// A number argument; a script may also pass a string.
fn arg_usize(args: &[JsValue], i: usize, cx: &mut Context) -> JsResult<usize> {
    Ok(arg_str(args, i, cx)?.trim().parse::<usize>().unwrap_or(0))
}

fn set_selection_start(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let start = arg_usize(args, 0, cx)?;
    let end = selection_of(cx, id).map_or(start, |(_, end)| end.max(start));
    request_selection(cx, id, start, end);
    Ok(JsValue::undefined())
}

fn set_selection_end(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let end = arg_usize(args, 0, cx)?;
    let start = selection_of(cx, id).map_or(end, |(start, _)| start.min(end));
    request_selection(cx, id, start, end);
    Ok(JsValue::undefined())
}

fn set_selection_range(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let start = arg_usize(args, 0, cx)?;
    let end = if args.len() > 1 { arg_usize(args, 1, cx)? } else { start };
    request_selection(cx, id, start, end);
    Ok(JsValue::undefined())
}

/// The length of a control's value as the DOM holds it: a textarea's text, else the `value` attribute.
fn value_len(doc: &Document, id: NodeId) -> usize {
    if doc.local_name(id) == Some("textarea") {
        let raw = doc.text_content(id);
        let text = raw.strip_prefix("\r\n").or_else(|| raw.strip_prefix('\n')).unwrap_or(&raw);
        text.len()
    } else {
        doc.attr(id, "value").unwrap_or("").len()
    }
}

fn select_control(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let len = with_doc(|d| value_len(d, id))?;
    request_selection(cx, id, 0, len);
    Ok(JsValue::undefined())
}

fn attr_getter(name: &'static str) -> impl Fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue> + Copy {
    move |this, _, cx| {
        let id = node_of(this, cx)?;
        let v = with_doc(|d| d.attr(id, name).unwrap_or("").to_string())?;
        Ok(boa_engine::JsString::from(v.as_str()).into())
    }
}

fn attr_setter(name: &'static str) -> impl Fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue> + Copy {
    move |this, args, cx| {
        let id = node_of(this, cx)?;
        let v = arg_str(args, 0, cx)?;
        with_doc(|d| d.set_attr(id, name, &v))?;
        dirty(cx);
        Ok(JsValue::undefined())
    }
}

fn accessor_fn<F>(f: F, cx: &mut Context) -> JsFunction
where
    F: Fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue> + Copy + 'static,
{
    FunctionObjectBuilder::new(cx.realm(), NativeFunction::from_copy_closure(f)).build()
}

fn tag_name(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let t = with_doc(|d| d.local_name(id).map(str::to_ascii_uppercase))?;
    Ok(t.map_or(JsValue::undefined(), |s| boa_engine::JsString::from(s.as_str()).into()))
}

/// Moves the parsed contents of a `<template>` into the element itself (where `template.content` picks them up).
fn adopt_template(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    with_doc(|d| {
        if let Some(c) = d.element(id).and_then(|e| e.template_contents) {
            let kids: Vec<_> = d.children(c).collect();
            for k in kids {
                d.detach(k);
                d.append(id, k);
            }
        }
    })?;
    Ok(JsValue::undefined())
}

fn parent_node(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let p = with_doc(|d| d.node(id).parent)?;
    opt_wrap(p, cx)
}

fn children(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let c = with_doc(|d| d.element_children(id).collect::<Vec<_>>())?;
    array(c, cx)
}

fn child_nodes(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let c = with_doc(|d| d.children(id).collect::<Vec<_>>())?;
    array(c, cx)
}

fn sibling(f: fn(&Document, NodeId) -> Option<NodeId>) -> impl Fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue> + Copy {
    move |this, _, cx| {
        let id = node_of(this, cx)?;
        let n = with_doc(|d| f(d, id))?;
        opt_wrap(n, cx)
    }
}

// ---------- class list ----------

fn classes(id: NodeId) -> JsResult<Vec<String>> {
    with_doc(|d| d.attr(id, "class").unwrap_or("").split_whitespace().map(str::to_string).collect())
}

fn set_classes(cx: &Context, id: NodeId, list: &[String]) -> JsResult<()> {
    with_doc(|d| d.set_attr(id, "class", &list.join(" ")))?;
    dirty(cx);
    Ok(())
}

fn class_list(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let proto = st(cx).borrow().list_proto.clone();
    let o = JsObject::with_object_proto(cx.intrinsics());
    o.set_prototype(proto);
    o.define_property_or_throw(
        js_string!("__id"),
        PropertyDescriptor::builder().value(id.index() as f64).writable(false).enumerable(false).configurable(false),
        cx,
    )?;
    Ok(o.into())
}

fn cl_value(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(JsValue::from(boa_engine::JsString::from(classes(id)?.join(" ").as_str())))
}

fn cl_add(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let mut list = classes(id)?;
    for i in 0..args.len() {
        let c = arg_str(args, i, cx)?;
        if !c.is_empty() && !list.contains(&c) {
            list.push(c);
        }
    }
    set_classes(cx, id, &list)?;
    Ok(JsValue::undefined())
}

fn cl_remove(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let mut list = classes(id)?;
    for i in 0..args.len() {
        let c = arg_str(args, i, cx)?;
        list.retain(|x| *x != c);
    }
    set_classes(cx, id, &list)?;
    Ok(JsValue::undefined())
}

fn cl_contains(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let c = arg_str(args, 0, cx)?;
    Ok(classes(id)?.contains(&c).into())
}

fn cl_toggle(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let c = arg_str(args, 0, cx)?;
    let mut list = classes(id)?;
    let has = list.contains(&c);
    let want = match args.get(1) {
        Some(f) if !f.is_undefined() => f.to_boolean(),
        _ => !has,
    };
    if want && !has {
        list.push(c);
    } else if !want {
        list.retain(|x| *x != c);
    }
    set_classes(cx, id, &list)?;
    Ok(want.into())
}

// ---------- console ----------

fn console_line(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let mut parts = Vec::new();
    for i in 0..args.len() {
        parts.push(arg_str(args, i, cx)?);
    }
    log(cx, parts.join(" "));
    Ok(JsValue::undefined())
}

static STORAGE_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Where `localStorage` is kept between runs: one JSON file per origin. Without it storage lives in memory only.
pub fn set_storage_dir(dir: std::path::PathBuf) {
    crate::storage::set_storage_dir(dir.join("local"));
    let _ = STORAGE_DIR.set(dir);
}

impl Drop for Scripting {
    fn drop(&mut self) {
        self.flush_storage();
    }
}

type CookieGet = Box<dyn Fn(&str) -> String + Send + Sync>;
type CookieSet = Box<dyn Fn(&str, &str) + Send + Sync>;
static COOKIE_HOOKS: std::sync::OnceLock<(CookieGet, CookieSet)> = std::sync::OnceLock::new();

/// Connects `document.cookie` to the browser's cookie jar: `get(url)` gives the readable cookies, `set(url, cookie)`
/// stores one. Without it cookies live in the realm only.
pub fn set_cookie_hooks(get: CookieGet, set: CookieSet) {
    let _ = COOKIE_HOOKS.set((get, set));
}

/// The readable cookies of `base` for the other script engine (none without hooks or for a non-http page).
pub(crate) fn cookie_read(base: &str) -> String {
    match COOKIE_HOOKS.get() {
        Some((get, _)) if base.starts_with("http") => get(base),
        _ => String::new(),
    }
}

/// Stores a cookie a script of the page at `base` set through `document.cookie`.
pub(crate) fn cookie_write(base: &str, text: &str) {
    if let Some((_, set)) = COOKIE_HOOKS.get() {
        if base.starts_with("http") {
            set(base, text);
        }
    }
}

fn cookie_get(_: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let Some((get, _)) = COOKIE_HOOKS.get() else { return Ok(JsValue::undefined()) };
    let base = st(cx).borrow().base.clone();
    if !base.starts_with("http") {
        return Ok(JsValue::undefined());
    }
    Ok(boa_engine::JsString::from(get(&base).as_str()).into())
}

fn cookie_set(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let Some((_, set)) = COOKIE_HOOKS.get() else { return Ok(false.into()) };
    let base = st(cx).borrow().base.clone();
    if !base.starts_with("http") {
        return Ok(false.into());
    }
    let text = args.first().map(|v| v.to_string(cx)).transpose()?.map(|s| s.to_std_string_escaped()).unwrap_or_default();
    set(&base, &text);
    Ok(true.into())
}

thread_local! {
    /// Promises rejected with no handler yet; a handler added later removes them.
    static REJECTED: RefCell<Vec<boa_engine::JsObject<boa_engine::builtins::promise::Promise>>> = const { RefCell::new(Vec::new()) };
}

/// Notes promises rejected with nobody listening, so the console can report them as a browser does.
struct Hooks;

impl boa_engine::context::HostHooks for Hooks {
    fn promise_rejection_tracker(
        &self,
        promise: &boa_engine::JsObject<boa_engine::builtins::promise::Promise>,
        operation: boa_engine::builtins::promise::OperationType,
        _cx: &mut Context,
    ) {
        use boa_engine::builtins::promise::OperationType;
        REJECTED.with(|r| {
            let mut r = r.borrow_mut();
            match operation {
                OperationType::Reject if r.len() < 200 => r.push(promise.clone()),
                OperationType::Handle => r.retain(|p| p != promise),
                _ => {}
            }
        });
    }
}

/// Writes the rejections still unhandled to the console.
fn report_rejections(cx: &mut Context) {
    let pending = REJECTED.with(|r| std::mem::take(&mut *r.borrow_mut()));
    for p in pending {
        let Ok(js) = boa_engine::object::builtins::JsPromise::from_object(p.upcast()) else { continue };
        let boa_engine::builtins::promise::PromiseState::Rejected(v) = js.state() else { continue };
        let text = match v.as_object() {
            Some(o) => {
                let get = |k, cx: &mut Context| o.get(k, cx).ok().filter(|v| !v.is_undefined()).and_then(|v| v.to_string(cx).ok()).map(|s| s.to_std_string_escaped());
                let (name, msg) = (get(js_string!("name"), cx), get(js_string!("message"), cx));
                let stack = get(js_string!("stack"), cx).unwrap_or_default();
                format!("{}: {}\n{stack}", name.unwrap_or_default(), msg.unwrap_or_default())
            }
            None => v.to_string(cx).map(|s| s.to_std_string_escaped()).unwrap_or_default(),
        };
        log(cx, format!("unhandled rejection: {text}"));
    }
}

/// A JavaScript realm for one page.
pub struct Scripting {
    pub(crate) cx: Context,
    storage_file: Option<std::path::PathBuf>,
    modules: Rc<crate::modules::Loader>,
}

impl Default for Scripting {
    fn default() -> Self {
        Self::new()
    }
}

impl Scripting {
    pub fn new() -> Scripting {
        let modules = Rc::new(crate::modules::Loader::new());
        let mut cx = Context::builder().module_loader(modules.clone()).host_hooks(Rc::new(Hooks)).build().expect("a script context");
        cx.insert_data(RefCell::new(State { wrappers: HashMap::new(), node_proto: None, list_proto: None, log: Vec::new(), dirty: false, rects: HashMap::new(), styles: HashMap::new(), wants_styles: false, net_out: Vec::new(), base: String::new(), events: Default::default(), selection: None, pending_selection: None }));
        {
            let limits = cx.runtime_limits_mut();
            limits.set_loop_iteration_limit(LOOP_LIMIT);
            limits.set_recursion_limit(RECURSION_LIMIT);
            limits.set_stack_size_limit(STACK_LIMIT);
        }
        let attr = Attribute::all();

        // The shared prototype of element and text node wrappers.
        let get_text_f = func(get_text, &mut cx);
        let set_text_f = func(set_text, &mut cx);
        let id_g = accessor_fn(attr_getter("id"), &mut cx);
        let id_s = accessor_fn(attr_setter("id"), &mut cx);
        let class_g = accessor_fn(attr_getter("class"), &mut cx);
        let class_s = accessor_fn(attr_setter("class"), &mut cx);
        let tag_g = func(tag_name, &mut cx);
        let parent_g = func(parent_node, &mut cx);
        let children_g = func(children, &mut cx);
        let child_nodes_g = func(child_nodes, &mut cx);
        let class_list_g = func(class_list, &mut cx);
        let first_g = accessor_fn(sibling(|d, n| d.node(n).first_child), &mut cx);
        let last_g = accessor_fn(sibling(|d, n| d.node(n).last_child), &mut cx);
        let next_g = accessor_fn(sibling(|d, n| d.node(n).next_sibling), &mut cx);
        let prev_g = accessor_fn(sibling(|d, n| d.node(n).prev_sibling), &mut cx);
        let first_el = accessor_fn(sibling(|d, n| d.element_children(n).next()), &mut cx);
        let (ih_g, ih_s) = (func(d2::get_inner_html, &mut cx), func(d2::set_inner_html, &mut cx));
        let (oh_g, oh_s) = (func(d2::get_outer_html, &mut cx), func(d2::set_outer_html, &mut cx));
        let nt_g = func(d2::node_type, &mut cx);
        let ow_g = func(|t, _, c| d2::rect_part(t, c, 2), &mut cx);
        let oh2_g = func(|t, _, c| d2::rect_part(t, c, 3), &mut cx);
        let ot_g = func(|t, _, c| d2::rect_part(t, c, 1), &mut cx);
        let ol_g = func(|t, _, c| d2::rect_part(t, c, 0), &mut cx);
        let sel_start_g = func(selection_start, &mut cx);
        let sel_start_s = func(set_selection_start, &mut cx);
        let sel_end_g = func(selection_end, &mut cx);
        let sel_end_s = func(set_selection_end, &mut cx);
        let mut proto = ObjectInitializer::new(&mut cx);
        proto
            .function(NativeFunction::from_fn_ptr(query_selector), js_string!("querySelector"), 1)
            .function(NativeFunction::from_fn_ptr(query_selector_all), js_string!("querySelectorAll"), 1)
            .function(NativeFunction::from_fn_ptr(get_elements_by_class_name), js_string!("getElementsByClassName"), 1)
            .function(NativeFunction::from_fn_ptr(get_elements_by_tag_name), js_string!("getElementsByTagName"), 1)
            .function(NativeFunction::from_fn_ptr(get_attribute), js_string!("getAttribute"), 1)
            .function(NativeFunction::from_fn_ptr(set_attribute), js_string!("setAttribute"), 2)
            .function(NativeFunction::from_fn_ptr(remove_attribute), js_string!("removeAttribute"), 1)
            .function(NativeFunction::from_fn_ptr(has_attribute), js_string!("hasAttribute"), 1)
            .function(NativeFunction::from_fn_ptr(append_child), js_string!("appendChild"), 1)
            .function(NativeFunction::from_fn_ptr(insert_before), js_string!("insertBefore"), 2)
            .function(NativeFunction::from_fn_ptr(remove_child), js_string!("removeChild"), 1)
            .function(NativeFunction::from_fn_ptr(remove_self), js_string!("remove"), 0)
            .function(NativeFunction::from_fn_ptr(d2::insert_adjacent_html), js_string!("insertAdjacentHTML"), 2)
            .function(NativeFunction::from_fn_ptr(adopt_template), js_string!("__adoptTemplate"), 0)
            .function(NativeFunction::from_fn_ptr(d2::clone_node), js_string!("cloneNode"), 1)
            .function(NativeFunction::from_fn_ptr(d2::replace_child), js_string!("replaceChild"), 2)
            .function(NativeFunction::from_fn_ptr(d2::matches_sel), js_string!("matches"), 1)
            .function(NativeFunction::from_fn_ptr(d2::closest), js_string!("closest"), 1)
            .function(NativeFunction::from_fn_ptr(d2::contains), js_string!("contains"), 1)
            .function(NativeFunction::from_fn_ptr(d2::has_child_nodes), js_string!("hasChildNodes"), 0)
            .function(NativeFunction::from_fn_ptr(d2::bounding_rect), js_string!("getBoundingClientRect"), 0)
            .accessor(js_string!("offsetWidth"), Some(ow_g.clone()), None, attr)
            .accessor(js_string!("clientWidth"), Some(ow_g), None, attr)
            .accessor(js_string!("offsetHeight"), Some(oh2_g.clone()), None, attr)
            .accessor(js_string!("clientHeight"), Some(oh2_g), None, attr)
            .accessor(js_string!("offsetTop"), Some(ot_g), None, attr)
            .accessor(js_string!("offsetLeft"), Some(ol_g), None, attr)
            .accessor(js_string!("nodeType"), Some(nt_g), None, attr)
            .accessor(js_string!("innerHTML"), Some(ih_g), Some(ih_s), attr)
            .accessor(js_string!("outerHTML"), Some(oh_g), Some(oh_s), attr)
            .accessor(js_string!("textContent"), Some(get_text_f.clone()), Some(set_text_f.clone()), attr)
            .accessor(js_string!("innerText"), Some(get_text_f), Some(set_text_f), attr)
            .accessor(js_string!("id"), Some(id_g), Some(id_s), attr)
            .accessor(js_string!("className"), Some(class_g), Some(class_s), attr)
            .accessor(js_string!("tagName"), Some(tag_g.clone()), None, attr)
            .accessor(js_string!("nodeName"), Some(tag_g), None, attr)
            .accessor(js_string!("parentNode"), Some(parent_g.clone()), None, attr)
            .accessor(js_string!("parentElement"), Some(parent_g), None, attr)
            .accessor(js_string!("children"), Some(children_g), None, attr)
            .accessor(js_string!("childNodes"), Some(child_nodes_g), None, attr)
            .accessor(js_string!("classList"), Some(class_list_g), None, attr)
            .accessor(js_string!("firstChild"), Some(first_g), None, attr)
            .accessor(js_string!("lastChild"), Some(last_g), None, attr)
            .accessor(js_string!("nextSibling"), Some(next_g), None, attr)
            .accessor(js_string!("previousSibling"), Some(prev_g), None, attr)
            .accessor(js_string!("firstElementChild"), Some(first_el), None, attr)
            .accessor(js_string!("selectionStart"), Some(sel_start_g), Some(sel_start_s), attr)
            .accessor(js_string!("selectionEnd"), Some(sel_end_g), Some(sel_end_s), attr)
            .function(NativeFunction::from_fn_ptr(set_selection_range), js_string!("setSelectionRange"), 2)
            .function(NativeFunction::from_fn_ptr(select_control), js_string!("select"), 0);
        let proto = proto.build();

        let cl_value_g = func(cl_value, &mut cx);
        let mut cl = ObjectInitializer::new(&mut cx);
        cl.accessor(js_string!("value"), Some(cl_value_g), None, Attribute::CONFIGURABLE)
            .function(NativeFunction::from_fn_ptr(cl_add), js_string!("add"), 1)
            .function(NativeFunction::from_fn_ptr(cl_remove), js_string!("remove"), 1)
            .function(NativeFunction::from_fn_ptr(cl_toggle), js_string!("toggle"), 2)
            .function(NativeFunction::from_fn_ptr(cl_contains), js_string!("contains"), 1);
        let cl = cl.build();
        {
            let mut s = st(&cx).borrow_mut();
            s.node_proto = Some(proto);
            s.list_proto = Some(cl.clone());
        }
        cx.global_object().define_property_or_throw(
            js_string!("__DOMTokenListProto"),
            PropertyDescriptor::builder().value(cl).writable(true).enumerable(false).configurable(true),
            &mut cx,
        )
        .ok();

        let console_f = |cx: &mut Context| {
            let mut c = ObjectInitializer::new(cx);
            for name in ["log", "info", "warn", "error", "debug"] {
                c.function(NativeFunction::from_fn_ptr(console_line), boa_engine::JsString::from(name), 0);
            }
            c.build()
        };
        let console = console_f(&mut cx);
        cx.register_global_property(js_string!("console"), console, attr).ok();

        // `document` is a wrapper of the arena root, so the query methods work on it as on an element; the document
        // specific methods go on top.
        let doc_proto = st(&cx).borrow().node_proto.clone();
        let mut doc = ObjectInitializer::new(&mut cx);
        doc.function(NativeFunction::from_fn_ptr(get_element_by_id), js_string!("getElementById"), 1)
            .function(NativeFunction::from_fn_ptr(create_element), js_string!("createElement"), 1)
            .function(NativeFunction::from_fn_ptr(create_text_node), js_string!("createTextNode"), 1)
            .function(NativeFunction::from_fn_ptr(d2::create_fragment), js_string!("createDocumentFragment"), 0)
            .function(NativeFunction::from_fn_ptr(d2::create_comment), js_string!("createComment"), 1)
            .property(js_string!("__id"), 0.0, Attribute::empty());
        let doc = doc.build();
        doc.set_prototype(doc_proto);
        let body_g = accessor_fn(
            |_, _, cx| {
                let b = with_doc(|d| d.find_first("body"))?;
                opt_wrap(b, cx)
            },
            &mut cx,
        );
        let head_g = accessor_fn(
            |_, _, cx| {
                let b = with_doc(|d| d.find_first("head"))?;
                opt_wrap(b, cx)
            },
            &mut cx,
        );
        let html_g = accessor_fn(
            |_, _, cx| {
                let b = with_doc(|d| d.find_first("html"))?;
                opt_wrap(b, cx)
            },
            &mut cx,
        );
        let title_g = accessor_fn(
            |_, _, _| {
                let t = with_doc(|d| d.find_first("title").map(|n| d.text_content(n)).unwrap_or_default())?;
                Ok(boa_engine::JsString::from(t.trim()).into())
            },
            &mut cx,
        );
        for (name, g) in [("body", body_g), ("head", head_g), ("documentElement", html_g), ("title", title_g)] {
            doc.define_property_or_throw(
                boa_engine::JsString::from(name),
                PropertyDescriptor::builder().get(g).enumerable(true).configurable(true),
                &mut cx,
            )
            .ok();
        }
        // The document wrapper is the one for the arena root.
        st(&cx).borrow_mut().wrappers.insert(0, doc.clone());
        cx.register_global_property(js_string!("document"), doc, attr).ok();
        crate::events::install(&mut cx);
        cx.register_global_builtin_callable(js_string!("__runScript"), 1, NativeFunction::from_fn_ptr(d2::run_script)).ok();
        cx.register_global_builtin_callable(js_string!("__attrNames"), 1, NativeFunction::from_fn_ptr(d2::attr_names)).ok();
        cx.register_global_builtin_callable(js_string!("__cookieGet"), 0, NativeFunction::from_fn_ptr(cookie_get)).ok();
        cx.register_global_builtin_callable(js_string!("__cookieSet"), 1, NativeFunction::from_fn_ptr(cookie_set)).ok();
        cx.register_global_builtin_callable(js_string!("__netSend"), 5, NativeFunction::from_fn_ptr(crate::net::net_send)).ok();
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("compat.js"))) {
            log(&cx, format!("compat: {e}"));
        }
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("net.js"))) {
            log(&cx, format!("net: {e}"));
        }
        cx.register_global_builtin_callable(js_string!("__computedValue"), 2, NativeFunction::from_fn_ptr(d2::computed_value)).ok();
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("prelude_dom.js"))) {
            log(&cx, format!("prelude_dom: {e}"));
        }
        let dark = NativeFunction::from_fn_ptr(|_, _, _| Ok(boa_engine::JsValue::from(crate::prefers_dark())));
        cx.register_global_builtin_callable(js_string!("__prefersDark"), 0, dark).ok();
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("media.js"))) {
            log(&cx, format!("media: {e}"));
        }
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("observers.js"))) {
            log(&cx, format!("observers: {e}"));
        }
        if let Err(e) = cx.eval(boa_engine::Source::from_bytes(include_str!("web.js"))) {
            log(&cx, format!("web: {e}"));
        }
        let global = cx.global_object();
        cx.register_global_property(js_string!("window"), global.clone(), attr).ok();
        cx.register_global_property(js_string!("self"), global, attr).ok();
        Scripting { cx, modules, storage_file: None }
    }

    /// Runs `source` against `doc`. A script that throws, is too long or runs too long is stopped and reported on the
    /// console; the error text is also returned.
    pub fn run(&mut self, doc: &mut Document, source: &str) -> Result<(), String> {
        if source.len() > MAX_SCRIPT {
            let e = "script too long".to_string();
            log(&self.cx, format!("error: {e}"));
            return Err(e);
        }
        let prev = lend(doc);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.cx.eval(Source::from_bytes(source))))
            .unwrap_or_else(|_| Err(JsNativeError::error().with_message("the script engine failed on this script").into()));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.cx.run_jobs()));
        unlend(prev);
        match result {
            Ok(_) => Ok(()),
            Err(e) => {
                let text = e.to_string();
                log(&self.cx, format!("error: {text}"));
                if let Some(ctx) = error_context(source, &text) {
                    log(&self.cx, format!("  source near the trace positions:{ctx}"));
                }
                Err(text)
            }
        }
    }

    /// Runs the page's module scripts (entries in order) after their sources were fetched. Errors reach the console;
    /// each entry's error text is returned.
    pub fn run_modules(&mut self, doc: &mut Document, set: crate::ModuleSet, base: Option<url::Url>) -> Vec<(String, Result<(), String>)> {
        let entries = set.entries.clone();
        self.modules.install(set, base);
        let mut out = Vec::new();
        for key in entries {
            let prev = lend(doc);
            let modules = self.modules.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
                let m = modules.module(&key, false, &mut self.cx).map_err(|e| e.to_string())?;
                let p = m.load_link_evaluate(&mut self.cx);
                let _ = self.cx.run_jobs();
                match p.state() {
                    boa_engine::builtins::promise::PromiseState::Rejected(v) => {
                        let mut text = boa_engine::JsError::from_opaque(v.clone()).to_string();
                        text.push_str(&modules.context(&text));
                        Err(text)
                    },
                    _ => Ok(()),
                }
            }))
            .unwrap_or_else(|_| Err("the script engine failed on this module".to_string()));
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.cx.run_jobs()));
            unlend(prev);
            if let Err(e) = &result {
                log(&self.cx, format!("error: {e}"));
            }
            out.push((key, result));
        }
        out
    }

    /// Gives the page a `location` for `href` (an absolute URL).
    pub fn set_location(&mut self, href: &str) {
        let Ok(u) = url::Url::parse(href) else { return };
        self.open_storage(&u);
        st(&self.cx).borrow_mut().base = href.to_string();
        let s = |v: &str| boa_engine::JsString::from(v);
        let origin = match u.origin() {
            url::Origin::Tuple(..) => u.origin().ascii_serialization(),
            url::Origin::Opaque(_) => "null".to_string(),
        };
        let host = match u.port() {
            Some(p) => format!("{}:{p}", u.host_str().unwrap_or("")),
            None => u.host_str().unwrap_or("").to_string(),
        };
        let mut o = ObjectInitializer::new(&mut self.cx);
        o.property(js_string!("href"), s(u.as_str()), Attribute::all())
            .property(js_string!("origin"), s(&origin), Attribute::all())
            .property(js_string!("protocol"), s(&format!("{}:", u.scheme())), Attribute::all())
            .property(js_string!("host"), s(&host), Attribute::all())
            .property(js_string!("hostname"), s(u.host_str().unwrap_or("")), Attribute::all())
            .property(js_string!("pathname"), s(u.path()), Attribute::all())
            .property(js_string!("search"), s(&u.query().map(|q| format!("?{q}")).unwrap_or_default()), Attribute::all())
            .property(js_string!("hash"), s(&u.fragment().map(|q| format!("#{q}")).unwrap_or_default()), Attribute::all());
        let loc = o.build();
        let doc = self.cx.global_object().get(js_string!("document"), &mut self.cx).ok().and_then(|d| d.as_object());
        self.cx.register_global_property(js_string!("location"), loc.clone(), Attribute::all()).ok();
        if let Some(doc) = doc {
            let _ = doc.set(js_string!("location"), loc, false, &mut self.cx);
        }
        let _ = self.cx.eval(boa_engine::Source::from_bytes(
            "Object.defineProperty(location,'toString',{value:function(){return this.href},configurable:true,writable:true});\
             ['assign','replace'].forEach(function(k){if(!location[k])Object.defineProperty(location,k,{value:function(u){if(globalThis.__setLocation)globalThis.__setLocation(String(u))},configurable:true,writable:true})});\
             if(!location.reload)Object.defineProperty(location,'reload',{value:function(){},configurable:true,writable:true});",
        ));
    }

    /// Hands the realm the selection of the focused text control: `selectionStart` and `selectionEnd` read it.
    pub fn set_selection(&mut self, node: Option<NodeId>, anchor: usize, head: usize) {
        st(&self.cx).borrow_mut().selection = node.map(|n| (n.index(), anchor.min(head), anchor.max(head)));
    }

    /// The selection a script asked for (`setSelectionRange`, `select`, `selectionStart =`), for the window to apply.
    pub fn take_selection(&mut self) -> Option<(NodeId, usize, usize)> {
        let taken = st(&self.cx).borrow_mut().pending_selection.take();
        taken.map(|(node, start, end)| (NodeId::from_index(node), start, end))
    }

    /// Hands the realm the boxes of the last layout (`[x, y, width, height]` per node index) and the viewport size.
    pub fn set_layout(&mut self, rects: Vec<(usize, [f32; 4])>, viewport: (f32, f32)) {
        st(&self.cx).borrow_mut().rects = rects.into_iter().collect();
        let g = self.cx.global_object();
        for (k, v) in [("innerWidth", viewport.0), ("innerHeight", viewport.1)] {
            g.set(boa_engine::JsString::from(k), f64::from(v), false, &mut self.cx).ok();
        }
        // Observers (`ResizeObserver`, `IntersectionObserver`, `matchMedia`) look at the new boxes.
        if let Ok(f) = g.get(boa_engine::JsString::from("__layoutChanged"), &mut self.cx) {
            if let Some(f) = f.as_callable() {
                f.call(&boa_engine::JsValue::undefined(), &[], &mut self.cx).ok();
            }
        }
    }

    /// Whether a script asked for computed styles: the host then supplies them with [`Scripting::set_styles`].
    pub fn wants_styles(&self) -> bool {
        st(&self.cx).borrow().wants_styles
    }

    /// Whether computed values were handed over already.
    pub fn has_styles(&self) -> bool {
        !st(&self.cx).borrow().styles.is_empty()
    }

    /// Hands the realm the computed values for `getComputedStyle` (see `Page::style_snapshot`).
    pub fn set_styles(&mut self, styles: Vec<(usize, std::sync::Arc<Vec<(&'static str, String)>>)>) {
        st(&self.cx).borrow_mut().styles = styles.into_iter().collect();
    }

    /// Loads this origin's saved `localStorage` (when a storage directory is set and the page has a real origin).
    fn open_storage(&mut self, u: &url::Url) {
        let Some(dir) = STORAGE_DIR.get() else { return };
        if !matches!(u.scheme(), "http" | "https") {
            return;
        }
        let name: String = u.origin().ascii_serialization().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let file = dir.join(format!("{name}.json"));
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Some(ls) = self.local_storage() {
                if let Ok(f) = ls.get(js_string!("__load"), &mut self.cx) {
                    if let Some(f) = f.as_callable() {
                        let _ = f.call(&ls.clone().into(), &[boa_engine::JsString::from(text.as_str()).into()], &mut self.cx);
                    }
                }
            }
        }
        self.storage_file = Some(file);
    }

    fn local_storage(&mut self) -> Option<boa_engine::JsObject> {
        let g = self.cx.global_object();
        g.get(js_string!("localStorage"), &mut self.cx).ok()?.as_object()
    }

    /// Writes `localStorage` to its file when a script changed it since the last write.
    pub fn flush_storage(&mut self) {
        let Some(file) = self.storage_file.clone() else { return };
        let g = self.cx.global_object();
        let dirty = g.get(js_string!("__lsDirty"), &mut self.cx).map(|v| v.to_boolean()).unwrap_or(false);
        if !dirty {
            return;
        }
        let _ = g.set(js_string!("__lsDirty"), false, false, &mut self.cx);
        let Some(ls) = self.local_storage() else { return };
        let Ok(f) = ls.get(js_string!("__dump"), &mut self.cx) else { return };
        let Some(f) = f.as_callable() else { return };
        if let Ok(v) = f.call(&ls.clone().into(), &[], &mut self.cx) {
            if let Ok(s) = v.to_string(&mut self.cx) {
                let text = s.to_std_string_escaped();
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let tmp = file.with_extension("tmp");
                if std::fs::write(&tmp, text).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
            }
        }
    }

    /// Whether a script changed the document since the last call.
    pub fn take_dirty(&mut self) -> bool {
        self.flush_storage();
        std::mem::take(&mut st(&self.cx).borrow_mut().dirty)
    }

    /// The console lines written since the last call (the log is emptied).
    pub fn take_console(&mut self) -> Vec<String> {
        report_rejections(&mut self.cx);
        std::mem::take(&mut st(&self.cx).borrow_mut().log)
    }

    /// The console lines written so far (at most 500).
    pub fn console(&self) -> Vec<String> {
        st(&self.cx).borrow().log.clone()
    }
}

/// The source text around each `:line:column` position of an error trace (for minified scripts), innermost frame
/// first; positions beyond this source (other scripts) are skipped.
fn error_context(source: &str, trace: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = trace;
    while let Some(i) = rest.find("(unknown at :") {
        rest = &rest[i + "(unknown at :".len()..];
        let Some(end) = rest.find(')') else { break };
        let pos = &rest[..end];
        if out.iter().any(|(p, _): &(String, String)| p == pos) || out.len() >= 6 {
            continue;
        }
        let Some((line, col)) = pos.split_once(':') else { continue };
        let (Ok(line), Ok(col)) = (line.parse::<usize>(), col.parse::<usize>()) else { continue };
        let Some(text) = line.checked_sub(1).and_then(|l| source.lines().nth(l)) else { continue };
        let chars: Vec<char> = text.chars().collect();
        let c = col.saturating_sub(1).min(chars.len());
        let (from, to) = (c.saturating_sub(100), (c + 60).min(chars.len()));
        let (before, after) = (chars[from..c].iter().collect::<String>(), chars[c..to].iter().collect::<String>());
        out.push((pos.to_string(), format!("{before}⟦HERE⟧{after}")));
    }
    (!out.is_empty()).then(|| out.iter().map(|(p, t)| format!("\n  [{p}] {t}")).collect())
}

/// Runs `f`; a panic of the script engine (Boa has some on odd scripts) is caught and gives `None`.
pub(crate) fn guarded<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

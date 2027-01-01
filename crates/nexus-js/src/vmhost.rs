//! The DOM for the Nexus engine (`nexus-vm`): the same arena document, exposed to scripts as host objects.
//!
//! A node wrapper is a `Kind::Host` object whose payload is the arena index; everything a script reads or writes goes
//! through the [`Document`] that is lent to the engine while it runs (a thread-local pointer, set only then).

use std::cell::{Cell, RefCell};
use nexus_vm::FxMap as HashMap;

use nexus_css::{matches, matches_in, parse_selector_list, MatchContext, SelectorList};
use nexus_dom::{Document, NodeData, NodeId, NodeMap};
use nexus_vm::{NativeFn, ObjId, Res, Throw, Value, Vm};

/// Where the boxes of a layout are. Scripts measure one element, change something and measure again: most layouts are
/// asked for very few, and sorting all of them in would take longer than looking for these.
#[derive(Default)]
struct Rects {
    /// The last of a node counts.
    all: Vec<(usize, [f32; 4])>,
    asked: u32,
    /// By node, once there were many questions.
    sorted: NodeMap<[f32; 4]>,
}

impl Rects {
    /// Worth about as much as sorting them in.
    const FEW: u32 = 6;

    fn new(all: Vec<(usize, [f32; 4])>) -> Rects {
        Rects { all, ..Rects::default() }
    }

    fn get(&mut self, n: NodeId) -> Option<[f32; 4]> {
        self.asked = self.asked.saturating_add(1);
        if self.asked <= Rects::FEW {
            return self.all.iter().rev().find(|(i, _)| *i == n.index()).map(|(_, r)| *r);
        }
        if self.asked == Rects::FEW + 1 {
            self.sorted = self.all.iter().map(|&(i, r)| (NodeId::from_index(i), r)).collect();
        }
        self.sorted.get(&n).copied()
    }
}

struct St {
    wrappers: HashMap<u32, Value>,
    proto: Option<ObjId>,
    /// Prototype of text and comment nodes: the node prototype plus `data`.
    cdata_proto: Option<ObjId>,
    /// Prototypes of the element types with properties of their own (`__tagProto`), by local name.
    tag_protos: HashMap<String, ObjId>,
    dirty: bool,
    location: String,
    rects: Rects,
    /// Which places these are, if a layouter said so, and that it has no others now (see [`same_places`]).
    places: u64,
    same: bool,
    viewport: (f32, f32),
    /// The document changed since the last layout the scripts were given.
    stale: bool,
    /// A measurement laid the page out and nothing that shows changed since.
    measured: bool,
    /// Set once the page finished loading: from then on a script may navigate (`location.reload()`, `location.href = …`).
    live: bool,
    /// The address a script asked to go to; the browser takes it with [`VmScripting::take_navigation`].
    nav: Option<String>,
    /// The same, asked for before `live`.
    early: Option<String>,
    /// The form a script sent; the browser takes it with [`VmScripting::take_form`].
    form: Option<crate::modules::FormData>,
    /// The address the page gave itself without leaving (`history.pushState`), and where it scrolled itself to.
    address: Option<String>,
    scroll_to: Option<f32>,
    /// The page asked to have the screen for itself, or to give it back.
    fullscreen: Option<bool>,
    /// How long the layouts the scripts ask for in this call may still take, in ms (see [`install_layouter`]).
    on_demand: f64,
    /// The document changed since styles were computed; how long scripts may still have them computed in this call.
    restyle: bool,
    restyle_for: std::time::Duration,
    /// Nobody asked for styles or for places yet: having them the first time is not charged to a script.
    first_styles: bool,
    first_places: bool,
    /// Computed values for `getComputedStyle` (see [`VmScripting::set_styles`]) and whether a script asked for them.
    styles: HashMap<u32, std::sync::Arc<Vec<(&'static str, String)>>>,
    wants_styles: bool,
    /// The address whose origin the page has, where that is not its own (`about:blank` in a frame).
    site: Option<String>,
}

impl Default for St {
    fn default() -> St {
        St {
            wrappers: HashMap::default(),
            proto: None,
            cdata_proto: None,
            tag_protos: HashMap::default(),
            dirty: false,
            location: "about:blank".into(),
            rects: Rects::default(),
            places: 0,
            same: false,
            viewport: (1280.0, 800.0),
            stale: false,
            measured: false,
            live: false,
            nav: None,
            early: None,
            form: None,
            address: None,
            scroll_to: None,
            fullscreen: None,
            on_demand: 0.0,
            restyle: false,
            restyle_for: std::time::Duration::ZERO,
            first_styles: false,
            first_places: false,
            styles: HashMap::default(),
            wants_styles: false,
            site: None,
        }
    }
}

thread_local! {
    static DOC: Cell<*mut Document> = const { Cell::new(std::ptr::null_mut()) };
    static ST: RefCell<St> = RefCell::new(St::default());
    static STYLER: Cell<Option<*mut Styler<'static>>> = const { Cell::new(None) };
    static LAYOUTER: Cell<Option<*mut (dyn FnMut(&mut Document) -> LayoutOut + 'static)>> = const { Cell::new(None) };
}

/// The layout of the page for the scripts: the boxes (`(node index, [x, y, width, height])`) and the viewport.
pub type LayoutOut = (Vec<(usize, [f32; 4])>, (f32, f32));

/// While it lives, scripts of the Nexus VM can ask for a fresh layout: a measurement (`getBoundingClientRect`,
/// `offsetWidth`) after the document changed calls the layouter (until all of them took [`LAYOUT_BUDGET_MS`]), as browsers do. The layouter lays
/// the page out for the document it is given (the one the scripts work on) and hands it back.
pub struct LayouterGuard<'a>(std::marker::PhantomData<&'a mut ()>);

/// For a layouter: whether the scripts have the places number `now` already (any number but 0, another one for each
/// layout that moved something). Then they keep them, whatever the layouter returns: to collect the places of a large
/// page takes longer than most changes that move nothing.
pub fn same_places(now: u64) -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.same = s.places == now;
        s.places = now;
        s.same
    })
}

/// A page that changes and measures in a loop gets the old places after this long, so that the window stays alive.
const LAYOUT_BUDGET_MS: f64 = 1000.0;

pub fn install_layouter<'a>(layouter: &'a mut (dyn FnMut(&mut Document) -> LayoutOut + 'a)) -> LayouterGuard<'a> {
    // The pointer is only used while the guard lives (it borrows the layouter), and the guard clears it.
    let ptr: *mut (dyn FnMut(&mut Document) -> LayoutOut + 'a) = layouter;
    let ptr: *mut (dyn FnMut(&mut Document) -> LayoutOut + 'static) = unsafe { std::mem::transmute(ptr) };
    LAYOUTER.with(|l| l.set(Some(ptr)));
    ST.with(|s| s.borrow_mut().on_demand = LAYOUT_BUDGET_MS);
    LayouterGuard(std::marker::PhantomData)
}

impl Drop for LayouterGuard<'_> {
    fn drop(&mut self) {
        LAYOUTER.with(|l| l.set(None));
        ST.with(|s| s.borrow_mut().on_demand = 0.0);
    }
}

/// What a computed value is asked of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pseudo {
    None,
    Before,
    After,
}

/// A question of `getComputedStyle`.
pub struct StyleAsk<'a> {
    pub node: NodeId,
    pub pseudo: Pseudo,
    pub name: &'a str,
    /// The document changed since styles were computed last.
    pub stale: bool,
}

/// What scripts ask of the page while they run.
pub enum Ask<'a> {
    Style(StyleAsk<'a>),
    /// The element at a point of the page scrolled to `scroll`, as it was laid out last.
    Hit { x: f32, y: f32, scroll: f32 },
    /// Something for a canvas, or the pictures it draws.
    Canvas(CanvasAsk<'a>),
}

/// An operation on canvases; what it does and takes is up to the engine and `canvas.js`.
pub struct CanvasAsk<'a> {
    pub op: &'a str,
    pub id: u32,
    pub node: Option<NodeId>,
    pub nums: &'a [f64],
    pub texts: &'a [String],
    pub bytes: &'a [u8],
}

#[derive(Debug, PartialEq)]
pub enum CanvasAnswer {
    Nothing,
    Nums(Vec<f64>),
    Text(String),
    Bytes(Vec<u8>),
}

pub enum Answer {
    Text(Option<String>),
    Node(Option<NodeId>),
    Canvas(CanvasAnswer),
}

/// Answers an [`Ask`] for the document the scripts work on.
type Styler<'a> = dyn FnMut(&mut Document, &Ask) -> Answer + 'a;

/// While it lives, scripts can ask for computed values that are up to date (V8 only; see [`install_layouter`]).
pub struct StylerGuard<'a>(std::marker::PhantomData<&'a mut ()>);

pub fn install_styler<'a>(styler: &'a mut Styler<'a>) -> StylerGuard<'a> {
    // As above: only used while the guard lives.
    let ptr: *mut Styler<'a> = styler;
    let ptr: *mut Styler<'static> = unsafe { std::mem::transmute(ptr) };
    STYLER.with(|l| l.set(Some(ptr)));
    ST.with(|s| s.borrow_mut().restyle_for = std::time::Duration::from_millis(40));
    StylerGuard(std::marker::PhantomData)
}

impl Drop for StylerGuard<'_> {
    fn drop(&mut self) {
        STYLER.with(|l| l.set(None));
    }
}

/// Asks the page or frame whose scripts run; `None` if it is not to be asked now.
#[cfg(feature = "v8")]
fn answer(ask: &Ask) -> Option<Answer> {
    if let Some(out) = v8host::frame_answer(ask) {
        return out;
    }
    let (f, doc) = (STYLER.with(Cell::get)?, DOC.with(Cell::get));
    // Both pointers are set for the duration of one call into the realm, like those of `relayout_if_stale`.
    (!doc.is_null()).then(|| unsafe { (*f)(&mut *doc, ask) })
}

/// The computed value of `name` for a script; `Err` if there is nobody to ask (then [`computed_pairs`] has the values
/// of the last layout).
#[cfg(feature = "v8")]
fn computed(node: NodeId, pseudo: Pseudo, name: &str) -> Result<Option<String>, ()> {
    let stale = ST.with(|s| {
        let s = s.borrow();
        s.restyle && (s.site.is_some() || !s.restyle_for.is_zero())
    });
    let ask = Ask::Style(StyleAsk { node, pseudo, name, stale });
    let started = std::time::Instant::now();
    let out = match answer(&ask) {
        Some(Answer::Text(t)) => t,
        _ => return Err(()),
    };
    if stale {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.restyle = false;
            // A script that changes and asks in turns for long goes on with older values.
            if !std::mem::take(&mut s.first_styles) {
                s.restyle_for = s.restyle_for.saturating_sub(started.elapsed());
            }
        });
    }
    Ok(out)
}

fn with_doc<R>(vm: &mut Vm, f: impl FnOnce(&mut Document) -> R) -> Res<R> {
    let p = DOC.with(Cell::get);
    if p.is_null() {
        return Err(vm.throw_error("Error", "the document is not available outside a script run"));
    }
    // The pointer is set by `VmScripting::enter` for the duration of a call and the document outlives it.
    Ok(f(unsafe { &mut *p }))
}

fn dirty_if(shows: bool) {
    // A change outside the document, or to the same value, needs no new styles.
    if shows {
        dirty();
    }
}

fn dirty() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.dirty = true;
        s.stale = true;
        s.restyle = true;
        s.measured = false;
    });
}

fn arg(args: &[Value], i: usize) -> Value {
    args.get(i).copied().unwrap_or(Value::Undefined)
}

fn arg_str(vm: &Vm, args: &[Value], i: usize) -> String {
    vm.display(arg(args, i))
}

fn node_of(vm: &Vm, v: Value) -> Option<NodeId> {
    vm.host_id(v).map(|i| NodeId::from_index(i as usize))
}

fn this_node(vm: &mut Vm, this: Value) -> Res<NodeId> {
    node_of(vm, this).ok_or_else(|| vm.throw_error("TypeError", "Illegal invocation"))
}

fn arg_node(vm: &mut Vm, args: &[Value], i: usize) -> Res<NodeId> {
    match node_of(vm, arg(args, i)) {
        Some(n) => Ok(n),
        None => {
            let what = vm.display(arg(args, i));
            Err(vm.throw_error("TypeError", &format!("parameter {} is not of type 'Node' ({what})", i + 1)))
        }
    }
}

fn wrap(vm: &mut Vm, n: NodeId) -> Value {
    let idx = n.index() as u32;
    if let Some(v) = ST.with(|s| s.borrow().wrappers.get(&idx).copied()) {
        return v;
    }
    let proto = ST.with(|s| s.borrow().proto).expect("node prototype");
    let own = with_doc(vm, |d| match kind_of(d, n) {
        3 | 8 => ST.with(|s| s.borrow().cdata_proto),
        1 => d.local_name(n).and_then(|name| ST.with(|s| s.borrow().tag_protos.get(name).copied())),
        _ => None,
    });
    let v = vm.new_host(own.ok().flatten().unwrap_or(proto), idx);
    ST.with(|s| s.borrow_mut().wrappers.insert(idx, v));
    v
}

fn opt_wrap(vm: &mut Vm, n: Option<NodeId>) -> Value {
    match n {
        Some(n) => wrap(vm, n),
        None => Value::Null,
    }
}

fn wrap_list(vm: &mut Vm, nodes: Vec<NodeId>) -> Value {
    let items = nodes.into_iter().map(|n| wrap(vm, n)).collect();
    vm.array_value(items)
}

fn selectors(vm: &mut Vm, text: &str) -> Res<SelectorList> {
    parse_selector_list(text).map_err(|_| vm.throw_error("SyntaxError", &format!("'{text}' is not a valid selector")))
}

fn query(doc: &mut Document, root: NodeId, list: &SelectorList, first_only: bool) -> Vec<NodeId> {
    // One element at most can fit: no need to look at the others.
    if let [s] = &list.0[..]
        && let Some((name, value)) = s.data_value()
        && let Some(found) = doc.one_with_value(root, name, value)
    {
        let mut cx = if doc.element(root).is_some() { MatchContext::scoped(root) } else { MatchContext::new() };
        return found.into_iter().filter(|&n| matches_in(s, doc, n, &mut cx)).collect();
    }
    let doc = &*doc;
    let mut out = Vec::new();
    let id = list.single_id();
    // One context for the whole query: what `:nth-child` and `:is()` find out is kept from element to element.
    let mut cx = if doc.element(root).is_some() { MatchContext::scoped(root) } else { MatchContext::new() };
    let marks: Vec<u64> = list.0.iter().map(|s| s.marks()).collect();
    // Asked of every node of the page, so the most common case comes first.
    let only = if let ([s], [m]) = (&list.0[..], &marks[..]) { Some((s, *m)) } else { None };
    for n in doc.descendants(root) {
        if only.is_some_and(|(_, m)| !doc.may_have(n, m)) {
            continue;
        }
        let fits = match (id, only) {
            (Some(id), _) => doc.id_of(n) == Some(id),
            (None, Some((s, _))) => doc.element(n).is_some() && matches_in(s, doc, n, &mut cx),
            (None, None) => list.0.iter().zip(&marks).any(|(s, &m)| doc.may_have(n, m) && doc.element(n).is_some() && matches_in(s, doc, n, &mut cx)),
        };
        if fits && n != root {
            out.push(n);
            if first_only {
                break;
            }
        }
    }
    out
}

fn kind_of(doc: &Document, n: NodeId) -> u32 {
    match &doc.node(n).data {
        NodeData::Element(_) => 1,
        NodeData::Text(_) => 3,
        NodeData::Comment(_) => 8,
        NodeData::Document => if n == doc.root() { 9 } else { 11 },
        NodeData::Doctype { .. } => 10,
    }
}

macro_rules! getter {
    ($name:ident, |$vm:ident, $d:ident, $n:ident| $body:expr) => {
        fn $name($vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
            let $n = this_node($vm, this)?;
            with_doc($vm, |$d| $body).and_then(|r| r)
        }
    };
}

fn str_result(vm: &mut Vm, s: String) -> Res<Value> {
    Ok(vm.str_value(&s))
}

fn tag_name(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let name = with_doc(vm, |d| match &d.node(n).data {
        NodeData::Element(_) => d.local_name(n).unwrap_or("").to_uppercase(),
        NodeData::Text(_) => "#text".into(),
        NodeData::Comment(_) => "#comment".into(),
        NodeData::Document => if n == d.root() { "#document".into() } else { "#document-fragment".into() },
        NodeData::Doctype { name } => name.clone(),
    })?;
    str_result(vm, name)
}

fn node_type(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let k = with_doc(vm, |d| kind_of(d, n))?;
    Ok(Value::Num(k as f64))
}

fn link(vm: &mut Vm, this: Value, pick: impl FnOnce(&Document, NodeId) -> Option<NodeId>) -> Res<Value> {
    let n = this_node(vm, this)?;
    let r = with_doc(vm, |d| pick(d, n))?;
    Ok(opt_wrap(vm, r))
}

fn parent_node(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.node(n).parent)
}
/// `node.__root`: the node at the top of the tree this is in, itself if it is in none.
fn root_of(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| std::iter::successors(Some(n), |&n| d.node(n).parent).last())
}
fn parent_element(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.parent_element(n))
}
fn first_child(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.node(n).first_child)
}
fn last_child(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.node(n).last_child)
}
fn next_sibling(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.node(n).next_sibling)
}
fn prev_sibling(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.node(n).prev_sibling)
}
fn first_element_child(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    link(vm, this, |d, n| d.element_children(n).next())
}

fn child_nodes(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let kids = with_doc(vm, |d| d.children(n).collect::<Vec<_>>())?;
    Ok(wrap_list(vm, kids))
}

fn children(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let kids = with_doc(vm, |d| d.element_children(n).collect::<Vec<_>>())?;
    Ok(wrap_list(vm, kids))
}

fn get_text(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let t = with_doc(vm, |d| match &d.node(n).data {
        NodeData::Text(t) | NodeData::Comment(t) => t.clone(),
        _ => d.text_content(n),
    })?;
    str_result(vm, t)
}

fn set_text(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let t = arg_str(vm, a, 0);
    let shows = with_doc(vm, |d| {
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
    })?;
    dirty_if(shows);
    Ok(Value::Undefined)
}

fn get_inner_html(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let t = with_doc(vm, |d| d.inner_html(n))?;
    str_result(vm, t)
}

fn get_outer_html(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let t = with_doc(vm, |d| d.outer_html(n))?;
    str_result(vm, t)
}

fn set_inner_html(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let html = arg_str(vm, a, 0);
    let shows = with_doc(vm, |d| {
        let target = d.element(n).and_then(|e| e.template_contents).unwrap_or(n);
        for n in [n, target] {
            while let Some(c) = d.node(n).first_child {
                d.detach(c);
            }
        }
        for k in crate::dom2::fragment_nodes(d, n, &html) {
            d.append(target, k);
        }
        d.is_connected(n)
    })?;
    dirty_if(shows);
    Ok(Value::Undefined)
}

fn attr_getter(name: &'static str) -> NativeFn {
    // A plain `fn` pointer per attribute is not possible with a captured name; the common ones are spelled out below.
    match name {
        "id" => |vm, this, _a| {
            let n = this_node(vm, this)?;
            let v = with_doc(vm, |d| d.attr(n, "id").unwrap_or("").to_string())?;
            str_result(vm, v)
        },
        _ => |vm, this, _a| {
            let n = this_node(vm, this)?;
            let v = with_doc(vm, |d| d.attr(n, "class").unwrap_or("").to_string())?;
            str_result(vm, v)
        },
    }
}

fn set_id(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    set_attr_named(vm, this, "id", arg_str(vm, a, 0))
}
fn set_class(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    set_attr_named(vm, this, "class", arg_str(vm, a, 0))
}
fn set_attr_named(vm: &mut Vm, this: Value, name: &str, value: String) -> Res<Value> {
    let n = this_node(vm, this)?;
    let shows = with_doc(vm, |d| {
        let new = d.attr(n, name) != Some(value.as_str());
        d.set_attr(n, name, &value);
        new && d.is_connected(n)
    })?;
    dirty_if(shows);
    Ok(Value::Undefined)
}

fn get_attribute(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let name = arg_str(vm, a, 0);
    let v = with_doc(vm, |d| d.attr(n, &d.attr_name(n, name)).map(str::to_string))?;
    Ok(match v {
        Some(s) => vm.str_value(&s),
        None => Value::Null,
    })
}

fn set_attribute(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let (n, name) = (this_node(vm, this)?, arg_str(vm, a, 0));
    let name = with_doc(vm, |d| d.attr_name(n, name))?;
    set_attr_named(vm, this, &name, arg_str(vm, a, 1))
}

fn remove_attribute(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let name = arg_str(vm, a, 0);
    let shows = with_doc(vm, |d| {
        let name = d.attr_name(n, name);
        let had = d.attr(n, &name).is_some();
        d.remove_attr(n, &name);
        had && d.is_connected(n)
    })?;
    dirty_if(shows);
    Ok(Value::Undefined)
}

fn has_attribute(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let name = arg_str(vm, a, 0);
    Ok(Value::Bool(with_doc(vm, |d| d.attr(n, &d.attr_name(n, name)).is_some())?))
}

fn attr_names(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let names = with_doc(vm, |d| d.element(n).map(|e| e.attrs.iter().map(|a| a.name.local.to_string()).collect::<Vec<_>>()).unwrap_or_default())?;
    let items = names.iter().map(|s| vm.str_value(s)).collect();
    Ok(vm.array_value(items))
}

fn append_child(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let (p, c) = (this_node(vm, this)?, arg_node(vm, a, 0)?);
    let shows = with_doc(vm, |d| {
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
    })?;
    dirty_if(shows);
    Ok(arg(a, 0))
}

fn insert_before(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let (p, c) = (this_node(vm, this)?, arg_node(vm, a, 0)?);
    let reference = node_of(vm, arg(a, 1));
    let shows = with_doc(vm, |d| {
        let shows = d.is_connected(p) || d.is_connected(c);
        if d.node(c).parent.is_some() {
            d.detach(c);
        }
        // A fragment hands over its children.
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
    })?;
    dirty_if(shows);
    Ok(arg(a, 0))
}

fn remove_child(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let _ = this_node(vm, this)?;
    let c = arg_node(vm, a, 0)?;
    let shows = with_doc(vm, |d| {
        let shows = d.is_connected(c);
        d.detach(c);
        shows
    })?;
    dirty_if(shows);
    Ok(arg(a, 0))
}

fn remove_self(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let shows = with_doc(vm, |d| {
        let shows = d.is_connected(n);
        d.detach(n);
        shows
    })?;
    dirty_if(shows);
    Ok(Value::Undefined)
}

fn replace_child(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let _ = this_node(vm, this)?;
    let (new, old) = (arg_node(vm, a, 0)?, arg_node(vm, a, 1)?);
    let shows = with_doc(vm, |d| {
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
    })?;
    dirty_if(shows);
    Ok(arg(a, 1))
}

fn clone_node(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let deep = vm.is_truthy(arg(a, 0));
    let c = with_doc(vm, |d| d.clone_node(n, deep))?;
    Ok(wrap(vm, c))
}

fn query_selector(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let list = selectors(vm, &arg_str(vm, a, 0))?;
    let found = with_doc(vm, |d| query(d, root, &list, true))?;
    Ok(opt_wrap(vm, found.first().copied()))
}

fn query_selector_all(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let list = selectors(vm, &arg_str(vm, a, 0))?;
    let found = with_doc(vm, |d| query(d, root, &list, false))?;
    Ok(wrap_list(vm, found))
}

thread_local! {
    /// Names of the defined custom elements (see `__ceName`).
    static CE_NAMES: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
}

/// `__ceName(name)`: remembers a defined custom element name.
fn ce_name(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let n = arg_str(vm, a, 0).to_lowercase();
    CE_NAMES.with(|c| c.borrow_mut().insert(n));
    Ok(Value::Undefined)
}

/// `node.__ceFind()`: the descendants whose tag is a defined custom element (one pass, no selector matching).
fn ce_find(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let found = with_doc(vm, |d| {
        CE_NAMES.with(|c| {
            let names = c.borrow();
            d.descendants(root).filter(|&n| n != root && d.local_name(n).is_some_and(|t| t.contains('-') && names.contains(t))).collect::<Vec<_>>()
        })
    })?;
    Ok(wrap_list(vm, found))
}

fn by_tag(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let want = arg_str(vm, a, 0).to_lowercase();
    let found = with_doc(vm, |d| d.descendants(root).filter(|&n| n != root && d.local_name(n).is_some_and(|t| want == "*" || t == want)).collect::<Vec<_>>())?;
    Ok(wrap_list(vm, found))
}

fn by_class(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let want = arg_str(vm, a, 0);
    let found = with_doc(vm, |d| {
        d.descendants(root)
            .filter(|&n| n != root && d.attr(n, "class").is_some_and(|c| want.split_whitespace().all(|w| c.split_whitespace().any(|x| x == w))))
            .collect::<Vec<_>>()
    })?;
    Ok(wrap_list(vm, found))
}

fn by_id(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let root = this_node(vm, this)?;
    let id = arg_str(vm, a, 0);
    let found = with_doc(vm, |d| d.descendants(root).find(|&n| d.attr(n, "id") == Some(id.as_str())))?;
    Ok(opt_wrap(vm, found))
}

fn matches_sel(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let list = selectors(vm, &arg_str(vm, a, 0))?;
    Ok(Value::Bool(with_doc(vm, |d| d.element(n).is_some() && list.0.iter().any(|s| matches(s, d, n)))?))
}

fn closest(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let list = selectors(vm, &arg_str(vm, a, 0))?;
    let found = with_doc(vm, |d| {
        let mut cur = Some(n);
        while let Some(c) = cur {
            if d.element(c).is_some() && list.0.iter().any(|s| matches(s, d, c)) {
                return Some(c);
            }
            cur = d.node(c).parent;
        }
        None
    })?;
    Ok(opt_wrap(vm, found))
}

fn contains(vm: &mut Vm, this: Value, a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let Some(other) = node_of(vm, arg(a, 0)) else { return Ok(Value::Bool(false)) };
    Ok(Value::Bool(with_doc(vm, |d| d.is_inclusive_descendant(other, n))?))
}

fn create_element(vm: &mut Vm, _this: Value, a: &[Value]) -> Res<Value> {
    let name = arg_str(vm, a, 0).to_lowercase();
    let n = with_doc(vm, |d| {
        let n = d.create_element(&name);
        if name == "template" {
            // A template keeps its content in a separate fragment.
            let frag = d.create(NodeData::Document);
            if let NodeData::Element(e) = &mut d.node_mut(n).data {
                e.template_contents = Some(frag);
            }
        }
        n
    })?;
    Ok(wrap(vm, n))
}

fn create_text(vm: &mut Vm, _this: Value, a: &[Value]) -> Res<Value> {
    let t = arg_str(vm, a, 0);
    let n = with_doc(vm, |d| d.create(NodeData::Text(t)))?;
    Ok(wrap(vm, n))
}

fn create_comment(vm: &mut Vm, _this: Value, a: &[Value]) -> Res<Value> {
    let t = arg_str(vm, a, 0);
    let n = with_doc(vm, |d| d.create(NodeData::Comment(t)))?;
    Ok(wrap(vm, n))
}

fn create_fragment(vm: &mut Vm, _this: Value, _a: &[Value]) -> Res<Value> {
    let n = with_doc(vm, |d| d.create(NodeData::Document))?;
    Ok(wrap(vm, n))
}

fn doc_part(vm: &mut Vm, which: u8) -> Res<Value> {
    let n = with_doc(vm, |d| match which {
        0 => d.find_first("body"),
        1 => d.find_first("head"),
        _ => d.find_first("html"),
    })?;
    Ok(opt_wrap(vm, n))
}

fn get_body(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    doc_part(vm, 0)
}
fn get_head(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    doc_part(vm, 1)
}
fn get_html(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    doc_part(vm, 2)
}

fn template_content(vm: &mut Vm, this: Value, _a: &[Value]) -> Res<Value> {
    let n = this_node(vm, this)?;
    let c = with_doc(vm, |d| d.element(n).and_then(|e| e.template_contents))?;
    Ok(match c {
        Some(c) => wrap(vm, c),
        None => Value::Undefined,
    })
}

fn get_href(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    let h = ST.with(|s| s.borrow().location.clone());
    str_result(vm, h)
}

/// `__cookieGet()`: the cookies of the page's address, shared with the browser's jar.
fn cookie_get_native(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    let base = ST.with(|s| s.borrow().location.clone());
    str_result(vm, crate::bridge::cookie_read(&base))
}

/// `__tagProto(name, proto)`: elements with this local name get `proto` (it inherits from the node prototype).
fn tag_proto_native(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let name = arg_str(vm, a, 0);
    if let Value::Obj(proto) = arg(a, 1) {
        ST.with(|s| s.borrow_mut().tag_protos.insert(name, proto));
    }
    Ok(Value::Undefined)
}

/// `__cookieSet(text)`: `document.cookie = text`.
fn cookie_set_native(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let base = ST.with(|s| s.borrow().location.clone());
    let text = arg_str(vm, a, 0);
    crate::bridge::cookie_write(&base, &text);
    Ok(Value::Undefined)
}

/// `__navigate(url)`: a script asks to go to `url` (`location.href = …`, `assign`, `replace`, `reload`). Only honoured
/// once the page is loaded; the last request wins.
fn navigate_native(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let url = arg_str(vm, a, 0);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.live {
            s.nav = Some(url);
        } else {
            s.early = Some(url);
        }
    });
    Ok(Value::Undefined)
}

/// `__submitForm(form, button)`: a script sends `form`. Unlike an address it also counts while the page loads: pages
/// that only pass data on to the next one send their form at once.
fn submit_form(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let form = arg_node(vm, a, 0)?;
    let pressed = node_of(vm, arg(a, 1));
    let location = ST.with(|s| s.borrow().location.clone());
    let sent = with_doc(vm, |d| crate::modules::encode_form(d, &location, form, pressed))?;
    ST.with(|s| s.borrow_mut().form = sent);
    Ok(Value::Undefined)
}

fn fetch_text(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let url = arg_str(vm, a, 0);
    Ok(match crate::modules::fetch_text(&url) {
        Some(t) => vm.str_value(&t),
        None => Value::Null,
    })
}

/// Encodes an exchange as `"status\nName: value\n…\n\u{1}body"`.
fn encode_http(r: Option<(u16, Vec<(String, String)>, Vec<u8>)>) -> Option<String> {
    encode_http_parts(r).map(|(mut head, body)| {
        head.push('\u{1}');
        head.push_str(&body);
        head
    })
}

/// The same exchange as `(status and headers, body)`: the body is never copied into one string with the head
/// (a 10 MB script would be copied and then sliced apart again by the page code).
fn encode_http_parts(r: Option<(u16, Vec<(String, String)>, Vec<u8>)>) -> Option<(String, String)> {
    r.map(|(status, hs, b)| {
        let mut out = format!("{status}\n");
        for (k, v) in hs {
            out.push_str(&format!("{k}: {}\n", v.replace('\n', " ")));
        }
        let body = match String::from_utf8(b) {
            Ok(s) => s,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        };
        (out, body)
    })
}

/// Like [`encode_http_parts`], but the body is one char per byte (code points 0 to 255), so binary data (video
/// segments) survives the trip into a script string. The status line says so (`200\tbin`).
fn encode_http_parts_bin(r: Option<(u16, Vec<(String, String)>, Vec<u8>)>) -> Option<(String, String)> {
    r.map(|(status, hs, b)| {
        let mut out = format!("{status}\tbin\n");
        for (k, v) in hs {
            out.push_str(&format!("{k}: {}\n", v.replace('\n', " ")));
        }
        (out, b.iter().map(|&c| c as char).collect())
    })
}

/// For `fetch`, which learns only later what the page wants: text stays text (`arrayBuffer()` encodes it again),
/// anything that neither is nor claims to be text goes as bytes.
fn encode_http_parts_auto(r: Option<(u16, Vec<(String, String)>, Vec<u8>)>) -> Option<(String, String)> {
    let textual = r.as_ref().is_some_and(|(_, hs, b)| {
        let kind = hs.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map_or("", |(_, v)| v.as_str()).to_ascii_lowercase();
        ["text/", "json", "xml", "javascript", "x-www-form-urlencoded"].iter().any(|t| kind.contains(t)) || std::str::from_utf8(b).is_ok()
    });
    if textual { encode_http_parts(r) } else { encode_http_parts_bin(r) }
}

/// What the caller of an exchange reads the body as; written behind the method (`"POST#bin"`).
#[derive(Clone, Copy, PartialEq)]
enum BodyAs {
    Text,
    Bytes,
    Either,
}

fn split_bin(method: String) -> (String, BodyAs) {
    if let Some(m) = method.strip_suffix("#bin") {
        (m.to_owned(), BodyAs::Bytes)
    } else if let Some(m) = method.strip_suffix("#auto") {
        (m.to_owned(), BodyAs::Either)
    } else {
        (method, BodyAs::Text)
    }
}

fn encode_as(kind: BodyAs, r: Option<(u16, Vec<(String, String)>, Vec<u8>)>) -> Option<(String, String)> {
    match kind {
        BodyAs::Text => encode_http_parts(r),
        BodyAs::Bytes => encode_http_parts_bin(r),
        BodyAs::Either => encode_http_parts_auto(r),
    }
}

/// A request body: text, or `"\0BIN:"` followed by one char per byte for binary data.
fn body_bytes(s: String) -> Vec<u8> {
    match s.strip_prefix("\0BIN:") {
        Some(rest) => rest.chars().map(|c| c as u32 as u8).collect(),
        None => s.into_bytes(),
    }
}

fn parse_headers(lines: &str) -> Vec<(String, String)> {
    lines.lines().filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect()
}

/// `__http(method, url, headerLines, body)`: blocks; the encoded exchange, or null when it failed.
fn http(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let method = arg_str(vm, a, 0);
    let url = arg_str(vm, a, 1);
    let headers = parse_headers(&arg_str(vm, a, 2));
    let body = body_bytes(arg_str(vm, a, 3));
    Ok(match encode_http(crate::modules::http_fetch("", &method, &url, &headers, &body)) {
        Some(t) => vm.str_value(&t),
        None => Value::Null,
    })
}

/// Exchanges that finished on a background thread: `(id, encoded result)`.
static HTTP_DONE: std::sync::Mutex<Vec<(u32, Option<(String, String)>, u32)>> = std::sync::Mutex::new(Vec::new());
/// Started exchanges whose result `__httpTake` has not handed out yet.
static HTTP_OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static HTTP_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// Number of exchanges still running or waiting to be collected.
pub fn http_open() -> usize {
    HTTP_OPEN.load(std::sync::atomic::Ordering::SeqCst)
}

/// `__httpStart(method, url, headerLines, body)`: starts the exchange on its own thread, returns its id.
fn http_start(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    use std::sync::atomic::Ordering::SeqCst;
    let (method, bin) = split_bin(arg_str(vm, a, 0));
    let url = arg_str(vm, a, 1);
    let headers = parse_headers(&arg_str(vm, a, 2));
    let body = body_bytes(arg_str(vm, a, 3));
    let id = HTTP_NEXT.fetch_add(1, SeqCst);
    HTTP_OPEN.fetch_add(1, SeqCst);
    let spawned = std::thread::Builder::new().spawn(move || {
        // "@script" fetches script text through the module loader (its cache and limits).
        let r = if method == "@script" {
            crate::modules::fetch_text(&url).map(|t| {
                // Big scripts are parsed here, beside the script thread, which compiles them from the finished tree.
                nexus_vm::preparse(&t);
                ("200\n".to_string(), t)
            })
        } else {
            encode_as(bin, crate::modules::http_fetch("", &method, &url, &headers, &body))
        };
        if let Ok(mut d) = HTTP_DONE.lock() {
            d.push((id, r, 0));
        }
    });
    if spawned.is_err() {
        if let Ok(mut d) = HTTP_DONE.lock() {
            d.push((id, None, 0));
        }
    }
    Ok(Value::Num(id as f64))
}

/// `__httpTake()`: `"id\u{2}encoded"` (`"id\u{2}"` for a failed exchange) of one finished exchange, or null.
fn http_take(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    let item = HTTP_DONE.lock().ok().and_then(|mut d| if d.is_empty() { None } else { Some(d.remove(0)) });
    Ok(match item {
        Some((id, r, _)) => {
            HTTP_OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            // `[id, head, body]` (head and body are '' for a failed exchange).
            let (head, body) = r.unwrap_or_default();
            let items = vec![Value::Num(id as f64), vm.string_value(head), vm.string_value(body)];
            vm.array_value(items)
        }
        None => Value::Null,
    })
}

/// `__runScript(text)`: runs a script in the global scope; the error text, or `''`.
fn run_script(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let text = arg_str(vm, a, 0);
    let msg = match vm.eval(&text) {
        Ok(_) => String::new(),
        Err(e) => e,
    };
    dirty();
    Ok(vm.str_value(&msg))
}

/// Indirect `eval`: runs the text in the global scope and returns its completion value.
fn global_eval(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    match a.first() {
        Some(v) if matches!(v, Value::Str(_)) => {
            let text = arg_str(vm, a, 0);
            match vm.eval(&text) {
                Ok(v) => Ok(v),
                Err(e) => Err(vm.throw_error("Error", &e)),
            }
        }
        Some(v) => Ok(*v),
        None => Ok(Value::Undefined),
    }
}

/// Whether the places are those of before a change and a new layout may be asked for.
fn would_relayout() -> bool {
    ST.with(|s| {
        let s = s.borrow();
        // (Frames are small: their layouts are not counted.)
        s.stale && (s.on_demand > 0.0 || s.site.is_some())
    })
}

/// When the scripts changed the document since the last layout and the host gave them a layouter, lays the page out
/// again, so a measurement right after a change (a dialog that was just shown) sees the real boxes.
fn relayout_if_stale() {
    let go = would_relayout();
    #[cfg(feature = "v8")]
    let framed = if go { v8host::frame_layout() } else { None };
    #[cfg(not(feature = "v8"))]
    let framed: Option<Option<LayoutOut>> = None;
    let out = match framed {
        // The scripts of a frame measure in their own document.
        Some(out) => match out.filter(|_| go) {
            Some(out) => out,
            None => return,
        },
        None => {
            let (Some(f), doc) = (LAYOUTER.with(Cell::get), DOC.with(Cell::get)) else { return };
            if !go || doc.is_null() {
                return;
            }
            // Both pointers are set for the duration of one call into the realm (see `with_layouter`); the layouter
            // works on the document the scripts work on and hands it back.
            let t = std::time::Instant::now();
            let out = unsafe { (*f)(&mut *doc) };
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.first_styles = false;
                if !std::mem::take(&mut s.first_places) {
                    s.on_demand -= t.elapsed().as_secs_f64() * 1000.0;
                }
            });
            out
        }
    };
    let (rects, viewport) = out;
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if !std::mem::take(&mut s.same) {
            s.rects = Rects::new(rects);
        }
        s.viewport = viewport;
        s.stale = false;
        s.restyle = false;
        s.measured = true;
    });
}

/// `__rect(node)`: `[x, y, width, height]` of the last layout, or `null` for a node without a box.
fn node_rect(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let Some(n) = node_of(vm, arg(a, 0)) else { return Ok(Value::Null) };
    // What is not in the document has no box: no reason to lay the page out.
    if !with_doc(vm, |d| d.is_connected(n))? {
        return Ok(Value::Null);
    }
    relayout_if_stale();
    let r = ST.with(|s| s.borrow_mut().rects.get(n));
    Ok(match r {
        Some(r) => {
            let items: Vec<Value> = r.iter().map(|&v| Value::Num(v as f64)).collect();
            vm.array_value(items)
        }
        None => Value::Null,
    })
}

/// The computed values of node `n` as `[name, value, name, value, …]` (empty when none were handed over); marks that
/// a script asked for them, so the host supplies them (see `VmScripting::wants_styles`).
pub(crate) fn computed_pairs(n: NodeId) -> Vec<(&'static str, String)> {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.wants_styles = true;
        s.styles.get(&(n.index() as u32)).map(|v| (**v).clone()).unwrap_or_default()
    })
}

/// `__computedAll(node)`: the script-visible computed values of the node as `[name, value, …]`.
fn computed_all(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let Some(n) = node_of(vm, arg(a, 0)) else { return Ok(Value::Null) };
    let items: Vec<Value> = computed_pairs(n).into_iter().flat_map(|(k, v)| [vm.str_value(k), vm.str_value(&v)]).collect();
    Ok(vm.array_value(items))
}

/// `__media(element, op, arg)`: asks the media host (see `media_host.rs`); the answer is a string.
fn media(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let node = node_of(vm, arg(a, 0)).map_or(usize::MAX, |n| n.index());
    let (op, arg) = (arg_str(vm, a, 1), arg_str(vm, a, 2));
    let r = crate::media_host::media_call(node, &op, &arg);
    Ok(vm.str_value(&r))
}

/// `__prefersDark()`: whether the user prefers dark pages.
fn prefers_dark(_vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    Ok(Value::Bool(crate::prefers_dark()))
}

/// `__viewport()`: `[width, height]`.
fn viewport(vm: &mut Vm, _t: Value, _a: &[Value]) -> Res<Value> {
    let (w, h) = ST.with(|s| s.borrow().viewport);
    Ok(vm.array_value(vec![Value::Num(w as f64), Value::Num(h as f64)]))
}

/// `__resolveUrl(relative, base)`: the absolute URL, or `''`.
fn resolve_url(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let (rel, base) = (arg_str(vm, a, 0), arg_str(vm, a, 1));
    let joined = match url::Url::parse(&base) {
        Ok(b) => b.join(&rel).ok(),
        Err(_) => url::Url::parse(&rel).ok(),
    };
    let s = joined.map(|u| u.to_string()).unwrap_or_default();
    Ok(vm.str_value(&s))
}

/// `__urlParts(href)`: the pieces of a URL as an object.
fn url_parts(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let href = arg_str(vm, a, 0);
    let Ok(u) = url::Url::parse(&href) else { return Ok(Value::Null) };
    let o = vm.plain_object();
    let host = u.host_str().map(|h| u.port().map_or(h.to_string(), |p| format!("{h}:{p}"))).unwrap_or_default();
    for (k, v) in [
        ("href", u.to_string()),
        ("protocol", format!("{}:", u.scheme())),
        ("host", host),
        ("hostname", u.host_str().unwrap_or("").to_string()),
        ("port", u.port().map(|p| p.to_string()).unwrap_or_default()),
        ("pathname", u.path().to_string()),
        ("search", u.query().map(|q| format!("?{q}")).unwrap_or_default()),
        ("hash", u.fragment().map(|q| format!("#{q}")).unwrap_or_default()),
        ("origin", u.origin().ascii_serialization()),
    ] {
        let v = vm.str_value(&v);
        vm.set_field(o, k, v);
    }
    Ok(Value::Obj(o))
}

/// `console.log` and friends: the arguments joined by spaces.
fn log(vm: &mut Vm, _t: Value, a: &[Value]) -> Res<Value> {
    let line = a.iter().map(|&x| vm.display(x)).collect::<Vec<_>>().join(" ");
    vm.output.push(line);
    Ok(Value::Undefined)
}

/// A scripting realm backed by the Nexus engine. Mirrors the parts of [`crate::Scripting`] the page code uses.
pub(crate) struct VmRealm {
    vm: Vm,
    /// When the next one-shot timer is due (epoch ms); refreshed after every task so [`Self::next_timer_due`] needs no VM.
    due: Option<f64>,
    /// The same, with intervals: what the window wakes for.
    wake: Option<f64>,
}


pub(crate) struct Lend {
    before: *mut Document,
}
impl Drop for Lend {
    fn drop(&mut self) {
        DOC.with(|p| p.set(self.before));
    }
}

#[allow(dead_code)]
impl VmRealm {
    pub fn new() -> VmRealm {
        let mut vm = Vm::new();
        ST.with(|s| *s.borrow_mut() = St::default());
        let proto = vm.plain_object();
        ST.with(|s| s.borrow_mut().proto = Some(proto));
        let getters: [(&str, NativeFn, Option<NativeFn>); 18] = [
            ("tagName", tag_name, None),
            ("nodeName", tag_name, None),
            ("nodeType", node_type, None),
            ("parentNode", parent_node, None),
            ("__root", root_of, None),
            ("parentElement", parent_element, None),
            ("firstChild", first_child, None),
            ("lastChild", last_child, None),
            ("nextSibling", next_sibling, None),
            ("previousSibling", prev_sibling, None),
            ("firstElementChild", first_element_child, None),
            ("childNodes", child_nodes, None),
            ("children", children, None),
            ("textContent", get_text, Some(set_text)),
            ("innerHTML", get_inner_html, Some(set_inner_html)),
            ("outerHTML", get_outer_html, None),
            ("id", attr_getter("id"), Some(set_id)),
            ("className", attr_getter("class"), Some(set_class)),
        ];
        for (name, g, s) in getters {
            vm.def_accessor(proto, name, Some(g), s);
        }
        vm.def_accessor(proto, "content", Some(template_content), None);
        vm.def_accessor(proto, "nodeValue", Some(get_text), Some(set_text));
        // Only text and comment nodes have `data` (page code probes `'data' in element`).
        let cdata = vm.object_with_proto(proto);
        vm.def_accessor(cdata, "data", Some(get_text), Some(set_text));
        ST.with(|s| s.borrow_mut().cdata_proto = Some(cdata));
        vm.set_global("__CDataProto", Value::Obj(cdata));
        vm.def_accessor(proto, "innerText", Some(get_text), Some(set_text));
        let methods: [(&str, NativeFn); 23] = [
            ("getAttribute", get_attribute),
            ("setAttribute", set_attribute),
            ("removeAttribute", remove_attribute),
            ("hasAttribute", has_attribute),
            ("getAttributeNames", attr_names),
            ("appendChild", append_child),
            ("insertBefore", insert_before),
            ("removeChild", remove_child),
            ("remove", remove_self),
            ("replaceChild", replace_child),
            ("cloneNode", clone_node),
            ("querySelector", query_selector),
            ("querySelectorAll", query_selector_all),
            ("getElementsByTagName", by_tag),
            ("__ceFind", ce_find),
            ("getElementsByClassName", by_class),
            ("getElementById", by_id),
            ("matches", matches_sel),
            ("closest", closest),
            ("contains", contains),
            ("createElement", create_element),
            ("createTextNode", create_text),
            ("createComment", create_comment),
        ];
        for (name, f) in methods {
            vm.def_fn(proto, name, f);
        }
        vm.def_fn(proto, "createDocumentFragment", create_fragment);
        vm.def_accessor(proto, "body", Some(get_body), None);
        vm.def_accessor(proto, "head", Some(get_head), None);
        vm.def_accessor(proto, "documentElement", Some(get_html), None);
        vm.set_global("__NodeProto", Value::Obj(proto));
        let console = vm.plain_object();
        for n in ["log", "warn", "error", "info", "debug"] {
            vm.def_fn(console, n, log);
        }
        vm.set_global("console", Value::Obj(console));
        let gl = vm.global_object();
        vm.def_fn(gl, "__fetchText", fetch_text);
        vm.def_fn(gl, "__http", http);
        vm.def_fn(gl, "__ceName", ce_name);
        vm.def_fn(gl, "__httpStart", http_start);
        vm.def_fn(gl, "__httpTake", http_take);
        vm.def_fn(gl, "__runScript", run_script);
        vm.def_fn(gl, "eval", global_eval);
        vm.def_fn(gl, "__rect", node_rect);
        vm.def_fn(gl, "__computedAll", computed_all);
        vm.def_fn(gl, "__cookieGet", cookie_get_native);
        vm.def_fn(gl, "__cookieSet", cookie_set_native);
        vm.def_fn(gl, "__tagProto", tag_proto_native);
        vm.def_fn(gl, "__navigate", navigate_native);
        vm.def_fn(gl, "__submitForm", submit_form);
        vm.def_fn(gl, "__viewport", viewport);
        vm.def_fn(gl, "__prefersDark", prefers_dark);
        vm.def_fn(gl, "__media", media);
        vm.def_fn(gl, "__resolveUrl", resolve_url);
        vm.def_fn(gl, "__urlParts", url_parts);
        let loc = vm.plain_object();
        vm.def_accessor(loc, "href", Some(get_href), None);
        vm.set_global("__location", Value::Obj(loc));
        let mut s = VmRealm { vm, due: None, wake: None };
        s.vm.eval(include_str!("vmdom.js")).unwrap_or_else(|e| panic!("DOM prelude failed: {e}"));
        s.vm.eval(include_str!("media.js")).unwrap_or_else(|e| panic!("media.js failed: {e}"));
        s
    }

    pub(crate) fn enter(doc: &mut Document) -> Lend {
        Lend { before: DOC.with(|p| p.replace(doc as *mut Document)) }
    }

    /// Wraps the document root once so scripts can see `document`.
    fn install_document(&mut self, doc: &mut Document) {
        let _lend = Self::enter(doc);
        let root = doc.root();
        let d = wrap(&mut self.vm, root);
        self.vm.set_global("document", d);
        if let Ok(f) = self.vm.eval("__bootDocument") {
            let _ = self.vm.call(f, Value::Undefined, &[d]);
        }
    }

    pub fn set_location(&mut self, href: &str) {
        ST.with(|s| s.borrow_mut().location = href.to_string());
        let mut parts = vec![("href", href.to_string())];
        if let Ok(u) = url::Url::parse(href) {
            parts.push(("protocol", format!("{}:", u.scheme())));
            parts.push(("host", u.host_str().map(|h| u.port().map_or(h.to_string(), |p| format!("{h}:{p}"))).unwrap_or_default()));
            parts.push(("hostname", u.host_str().unwrap_or("").to_string()));
            parts.push(("pathname", u.path().to_string()));
            parts.push(("search", u.query().map(|q| format!("?{q}")).unwrap_or_default()));
            parts.push(("hash", u.fragment().map(|q| format!("#{q}")).unwrap_or_default()));
            parts.push(("origin", u.origin().ascii_serialization()));
        }
        if let Ok(f) = self.vm.eval("__setLocation") {
            let obj = self.vm.plain_object();
            for (k, v) in parts {
                let v = self.vm.str_value(&v);
                self.vm.set_field(obj, k, v);
            }
            let _ = self.vm.call(f, Value::Undefined, &[Value::Obj(obj)]);
        }
    }

    pub fn set_current_script(&mut self, doc: &mut Document, node: Option<usize>) {
        if self.vm.get_global("document") == Value::Undefined {
            self.install_document(doc);
        }
        let _lend = Self::enter(doc);
        let el = match node {
            Some(n) => wrap(&mut self.vm, NodeId::from_index(n)),
            None => Value::Null,
        };
        if let Ok(f) = self.vm.eval("__setCurrentScript") {
            let _ = self.vm.call(f, Value::Undefined, &[el]);
        }
    }

    /// Runs one classic script. Errors are returned; what it logged is in [`Self::take_console`].
    pub fn run(&mut self, doc: &mut Document, source: &str) -> Result<(), String> {
        if self.vm.get_global("document") == Value::Undefined {
            self.install_document(doc);
        }
        let _lend = Self::enter(doc);
        self.collect_garbage();
        let r = self.vm.eval(source);
        self.vm.run_jobs();
        self.refresh_due();
        r.map(|_| ())
    }

    /// Timers whose time has come; how many ran.
    pub fn run_due_timers(&mut self, doc: &mut Document) -> usize {
        self.run_due_timers_within(doc, None)
    }

    /// Like [`Self::run_due_timers`]; once `budget` has passed no further timer starts (the rest is due next time).
    pub fn run_due_timers_within(&mut self, doc: &mut Document, budget: Option<std::time::Duration>) -> usize {
        let _lend = Self::enter(doc);
        self.collect_garbage();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let mut n = 0;
        if http_open() > 0 {
            if let Ok(f) = self.vm.eval("__pumpHttp") {
                if let Ok(Value::Num(k)) = self.vm.call(f, Value::Undefined, &[]) {
                    n += k as usize;
                }
            }
            self.vm.run_jobs();
        }
        n += self.vm.run_timers_until(now, budget.map(|b| now + b.as_secs_f64() * 1000.0));
        self.vm.run_jobs();
        self.refresh_due();
        n
    }

    /// Layout moved things: what observers watch is looked at again.
    pub fn layout_done(&mut self) {
        let f = self.vm.get_global("__layoutDone");
        let _ = self.vm.call(f, Value::Undefined, &[]);
        self.refresh_due();
    }

    fn refresh_due(&mut self) {
        self.due = self.vm.next_timer();
        self.wake = self.vm.next_wake();
    }

    /// When the next one-shot timer (or a running exchange's delivery) is due; no script runs for the answer.
    pub fn next_timer_due(&self) -> Option<std::time::Instant> {
        self.instant_of(self.due)
    }

    /// Like [`Self::next_timer_due`], with intervals: when the window has to run tasks next.
    pub fn next_wakeup(&self) -> Option<std::time::Instant> {
        self.instant_of(self.wake)
    }

    fn instant_of(&self, at: Option<f64>) -> Option<std::time::Instant> {
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let mut wait = at.map(|at| (at - now_ms).max(0.0));
        if http_open() > 0 {
            // An answer that has arrived is due at once. "In 2 ms" counts from this call, so a caller that waits
            // for the moment to pass would never see it pass and the answer would sit until a timer fired.
            let arrived = HTTP_DONE.lock().is_ok_and(|d| !d.is_empty());
            let poll = if arrived { 0.0 } else { 2.0 };
            wait = Some(wait.map_or(poll, |w| w.min(poll)));
        }
        wait.map(|ms| std::time::Instant::now() + std::time::Duration::from_secs_f64(ms / 1000.0))
    }

    /// Frees the objects nothing reaches any more. Runs between tasks, when no script holds values; the host's own
    /// references (node wrappers, prototypes) are roots. `NEXUS_VM_GC=0` turns it off.
    fn collect_garbage(&mut self) {
        static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !self.vm.gc_wanted() || *OFF.get_or_init(|| std::env::var_os("NEXUS_VM_GC").is_some_and(|v| v == "0")) {
            return;
        }
        let roots: Vec<Value> = ST.with(|s| {
            let s = s.borrow();
            let mut v: Vec<Value> = s.wrappers.values().copied().collect();
            v.extend(s.proto.map(Value::Obj));
            v.extend(s.cdata_proto.map(Value::Obj));
            v.extend(s.tag_protos.values().copied().map(Value::Obj));
            v
        });
        let t = std::time::Instant::now();
        let majors_before = self.vm.gc_stats.majors;
        let (o, st) = self.vm.collect(&roots);
        if std::env::var_os("NEXUS_VM_GCLOG").is_some() {
            let rss = std::fs::read_to_string("/proc/self/statm").ok().and_then(|t| t.split_whitespace().nth(1).and_then(|x| x.parse::<usize>().ok())).unwrap_or(0) * 4 / 1024;
            let gs = self.vm.gc_stats;
            eprintln!("gc: {} (minor {}/{:.0} ms total, major {}/{:.0} ms total)", if gs.majors > majors_before { "full" } else { "young" }, gs.minors, gs.minor_us as f64 / 1000.0, gs.majors, gs.major_us as f64 / 1000.0);
            eprintln!("gc: rss {rss} MB; freed {o} objects, {st} strings in {:.1} ms; {} objects live {:?} (plain, arrays, fns, props, slots)", t.elapsed().as_secs_f64() * 1000.0, self.vm.live_objects(), self.vm.census());
        }
    }

    /// Milliseconds until the next one-shot timer is due (0 when overdue); `None` without pending timers.
    pub fn next_timer_in(&mut self) -> Option<f64> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let timer = self.vm.next_timer().map(|at| (at - now).max(0.0));
        // Running exchanges deliver within moments: poll for them.
        if http_open() > 0 {
            return Some(timer.map_or(1.0, |t| t.min(1.0)));
        }
        timer
    }

    /// Sends `DOMContentLoaded` and `load`.
    pub fn finish_loading(&mut self, doc: &mut Document) {
        let _lend = Self::enter(doc);
        if let Ok(f) = self.vm.eval("__finishLoading") {
            let _ = self.vm.call(f, Value::Undefined, &[]);
        }
        self.vm.run_jobs();
        self.refresh_due();
        // From here on the page may navigate; what it asked for while loading is kept apart.
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.live = true;
            s.nav = None;
        });
    }

    /// Dispatches an event at `target` (or the document); true unless a listener called `preventDefault`.
    pub fn dispatch(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool) -> bool {
        let _lend = Self::enter(doc);
        let t = match target {
            Some(n) => wrap(&mut self.vm, n),
            None => self.vm.get_global("document"),
        };
        let f = self.vm.get_global("__dispatch");
        let tyv = self.vm.str_value(ty);
        let r = self.vm.call(f, Value::Undefined, &[t, tyv, Value::Bool(bubbles)]);
        self.vm.run_jobs();
        self.refresh_due();
        !matches!(r, Ok(Value::Bool(false)))
    }

    /// Like [`Self::dispatch`] with an event of `class` carrying numbers and strings (`clientX`, `key`, ...).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_ex(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)], texts: &[(&str, &str)]) -> bool {
        let _lend = Self::enter(doc);
        let t = match target {
            Some(n) => wrap(&mut self.vm, n),
            // `resize` is the window's event; everything else without a node goes to the document.
            None => self.vm.get_global(if ty == "resize" { "window" } else { "document" }),
        };
        let f = self.vm.get_global("__dispatchEx");
        let tyv = self.vm.str_value(ty);
        let cls = self.vm.str_value(class);
        let obj = self.vm.plain_object();
        for (k, v) in props {
            self.vm.set_field(obj, k, if crate::js::is_flag(k) { Value::Bool(*v != 0.0) } else { Value::Num(*v) });
        }
        for (k, v) in texts {
            let v = self.vm.str_value(v);
            self.vm.set_field(obj, k, v);
        }
        let r = self.vm.call(f, Value::Undefined, &[t, tyv, Value::Bool(bubbles), cls, Value::Obj(obj)]);
        self.vm.run_jobs();
        self.refresh_due();
        !matches!(r, Ok(Value::Bool(false)))
    }

    /// Whether a script listens for `ty` on the node itself.
    pub fn has_listener(&mut self, node: usize, ty: &str) -> bool {
        let Some(w) = ST.with(|s| s.borrow().wrappers.get(&(node as u32)).copied()) else { return false };
        let f = self.vm.get_global("__hasListener");
        let tyv = self.vm.str_value(ty);
        matches!(self.vm.call(f, Value::Undefined, &[w, tyv]), Ok(Value::Bool(true)))
    }

    /// Diagnostics: the listeners on `node` and its ancestors.
    pub fn listener_report(&mut self, doc: &mut Document, node: usize) -> String {
        let _lend = Self::enter(doc);
        let Some(w) = ST.with(|s| s.borrow().wrappers.get(&(node as u32)).copied()) else { return String::new() };
        let f = self.vm.get_global("__listenerReport");
        match self.vm.call(f, Value::Undefined, &[w]) {
            Ok(v) => self.vm.display(v),
            Err(_) => String::new(),
        }
    }

    /// The page's vertical scroll offset, for `scrollY`.
    pub fn set_scroll(&mut self, y: f32) {
        for k in ["scrollY", "pageYOffset"] {
            self.vm.set_global(k, Value::Num(f64::from(y)));
        }
    }

    /// Hands the script realm the boxes of the last layout (`(node index, [x, y, width, height])`) and the viewport.
    pub fn set_layout(&mut self, rects: Vec<(usize, [f32; 4])>, viewport: (f32, f32)) {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.rects = Rects::new(rects);
            s.places = 0;
            s.viewport = viewport;
            s.stale = false;
            s.restyle = false;
        });
    }

    pub fn take_dirty(&mut self) -> bool {
        ST.with(|s| std::mem::take(&mut s.borrow_mut().dirty))
    }

    /// The address a script asked to navigate to since the last call.
    pub fn take_navigation(&mut self) -> Option<String> {
        ST.with(|s| s.borrow_mut().nav.take())
    }

    /// The form a script sent since the last call.
    pub fn take_form(&mut self) -> Option<crate::modules::FormData> {
        ST.with(|s| s.borrow_mut().form.take())
    }

    pub fn take_console(&mut self) -> Vec<String> {
        std::mem::take(&mut self.vm.output)
    }
}

fn _unused(_: Throw) {}

#[cfg(feature = "v8")]
#[path = "v8host.rs"]
pub(crate) mod v8host;

enum Inner {
    Nexus(Box<VmRealm>),
    #[cfg(feature = "v8")]
    V8(Box<v8host::V8Realm>),
}

/// A scripting realm of the page: the Nexus engine, or V8 (`NEXUS_ENGINE=v8`, built with the `v8` feature).
/// Mirrors the parts of [`crate::Scripting`] the page code uses.
pub struct VmScripting {
    inner: Inner,
}

impl Default for VmScripting {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! each {
    ($self:ident, $r:ident => $e:expr) => {
        match &mut $self.inner {
            Inner::Nexus($r) => $e,
            #[cfg(feature = "v8")]
            Inner::V8($r) => $e,
        }
    };
}

impl VmScripting {
    /// The scripts of the document `doc` that frame `frame` shows, beside those of the page; only on V8. `site` is the
    /// address whose origin it has (its own may be `about:blank`, or it has none of its own in a sandbox). The document
    /// stays where it is for as long as this lives.
    #[allow(unused_variables)]
    pub fn for_frame(frame: u32, doc: *mut Document, site: &str) -> Option<VmScripting> {
        #[cfg(feature = "v8")]
        if Self::runs_modules() {
            return Some(VmScripting { inner: Inner::V8(Box::new(v8host::V8Realm::for_frame(frame, doc, site))) });
        }
        None
    }

    /// The number of the realm, for the frames of a page.
    pub fn realm(&self) -> u32 {
        match &self.inner {
            Inner::Nexus(_) => 0,
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.id(),
        }
    }

    /// The state behind the following calls is that of this realm until the guard goes.
    #[cfg(feature = "v8")]
    fn active(&self) -> Option<v8host::Active> {
        v8host::activate(self.realm())
    }

    #[cfg(not(feature = "v8"))]
    fn active(&self) {}

    pub fn new() -> VmScripting {
        if std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8") {
            #[cfg(feature = "v8")]
            return VmScripting { inner: Inner::V8(Box::new(v8host::V8Realm::new())) };
            #[cfg(not(feature = "v8"))]
            {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| eprintln!("NEXUS_ENGINE=v8: this build has no V8 (build with --features v8); using the Nexus engine"));
            }
        }
        VmScripting { inner: Inner::Nexus(Box::new(VmRealm::new())) }
    }

    /// Whether pages' module scripts run: on V8, the engine of our own has no modules.
    pub fn runs_modules() -> bool {
        cfg!(feature = "v8") && std::env::var("NEXUS_ENGINE").is_ok_and(|v| v == "v8")
    }

    /// The modules of the page and what `import` resolves against; before the first script runs.
    #[allow(unused_variables)]
    pub fn set_modules(&mut self, set: &mut crate::ModuleSet, base: Option<url::Url>) {
        match &mut self.inner {
            Inner::Nexus(_) => {}
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.set_modules(set, base),
        }
    }

    /// Runs the module script `key` (an entry of [`crate::ModuleSet`]).
    #[allow(unused_variables)]
    pub fn run_module(&mut self, doc: &mut Document, key: &str) -> Result<(), String> {
        match &mut self.inner {
            Inner::Nexus(_) => Err("modules need V8".into()),
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.run_module(doc, key),
        }
    }

    /// Which engine runs the page's scripts.
    pub fn engine_name(&self) -> &'static str {
        match &self.inner {
            Inner::Nexus(_) => "Nexus-VM",
            #[cfg(feature = "v8")]
            Inner::V8(_) => "V8",
        }
    }

    pub fn set_location(&mut self, href: &str) {
        each!(self, r => r.set_location(href))
    }

    /// Runs one classic script. Errors are returned; what it logged is in [`Self::take_console`].
    pub fn run(&mut self, doc: &mut Document, source: &str) -> Result<(), String> {
        each!(self, r => r.run(doc, source))
    }

    /// The page is parsed: `document.readyState` becomes `interactive`, before the deferred scripts run.
    pub fn parsed(&mut self, doc: &mut Document) {
        let _ = self.run(doc, "__parsed()");
    }

    /// Like [`Self::run_script`]; `url` names the script in stack traces (V8).
    pub fn run_script_at(&mut self, doc: &mut Document, source: &str, node: Option<usize>, url: Option<&str>) -> Result<(), String> {
        #[cfg(feature = "v8")]
        v8host::name_next_script(url);
        #[cfg(not(feature = "v8"))]
        let _ = url;
        self.run_script(doc, source, node)
    }

    /// Like [`Self::run`] for the script of the element `node` (an arena index): while it runs,
    /// `document.currentScript` is that element.
    pub fn run_script(&mut self, doc: &mut Document, source: &str, node: Option<usize>) -> Result<(), String> {
        let Some(n) = node else { return self.run(doc, source) };
        each!(self, r => r.set_current_script(doc, Some(n)));
        let res = self.run(doc, source);
        each!(self, r => r.set_current_script(doc, None));
        res
    }

    /// Timers whose time has come; how many ran.
    pub fn run_due_timers(&mut self, doc: &mut Document) -> usize {
        self.run_due_timers_within(doc, None)
    }

    /// Like [`Self::run_due_timers`]; once `budget` has passed no further timer starts (the rest is due next time).
    pub fn run_due_timers_within(&mut self, doc: &mut Document, budget: Option<std::time::Duration>) -> usize {
        each!(self, r => r.run_due_timers_within(doc, budget))
    }

    /// Runs what the engine itself left to do (collecting garbage, compiled WebAssembly), for a moment when nothing else
    /// is. True when scripts may have run.
    #[allow(unused_variables)]
    pub fn run_engine_tasks(&mut self, doc: &mut Document) -> bool {
        match &mut self.inner {
            Inner::Nexus(_) => false,
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.run_engine_tasks(doc),
        }
    }

    /// When [`Self::run_engine_tasks`] has something to do next.
    pub fn next_engine_task(&self) -> Option<std::time::Instant> {
        match &self.inner {
            Inner::Nexus(_) => None,
            #[cfg(feature = "v8")]
            Inner::V8(_) => nexus_v8::next_task(),
        }
    }

    /// When the next one-shot timer (or a running exchange's delivery) is due; no script runs for the answer.
    pub fn next_timer_due(&self) -> Option<std::time::Instant> {
        match &self.inner {
            Inner::Nexus(r) => r.next_timer_due(),
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.next_timer_due(),
        }
    }

    /// Like [`Self::next_timer_due`], with intervals: when the window has to run tasks next.
    pub fn next_wakeup(&self) -> Option<std::time::Instant> {
        match &self.inner {
            Inner::Nexus(r) => r.next_wakeup(),
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.next_wakeup(),
        }
    }

    /// Milliseconds until the next one-shot timer is due (0 when overdue); `None` without pending timers.
    pub fn next_timer_in(&mut self) -> Option<f64> {
        each!(self, r => r.next_timer_in())
    }

    /// Sends `DOMContentLoaded` and `load`.
    pub fn finish_loading(&mut self, doc: &mut Document) {
        each!(self, r => r.finish_loading(doc))
    }

    /// Dispatches an event at `target` (or the document); true unless a listener called `preventDefault`.
    pub fn dispatch(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool) -> bool {
        each!(self, r => r.dispatch(doc, target, ty, bubbles))
    }

    /// Like [`Self::dispatch`] with an event of `class` carrying numbers and strings (`clientX`, `key`, ...).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_ex(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)], texts: &[(&str, &str)]) -> bool {
        each!(self, r => r.dispatch_ex(doc, target, ty, bubbles, class, props, texts))
    }

    /// Whether a script listens for `ty` on the node itself.
    pub fn has_listener(&mut self, node: usize, ty: &str) -> bool {
        each!(self, r => r.has_listener(node, ty))
    }

    /// Diagnostics: the listeners on `node` and its ancestors.
    pub fn listener_report(&mut self, doc: &mut Document, node: usize) -> String {
        each!(self, r => r.listener_report(doc, node))
    }

    /// The page's vertical scroll offset, for `scrollY`.
    pub fn set_scroll(&mut self, y: f32) {
        each!(self, r => r.set_scroll(y))
    }

    /// Hands the script realm the boxes of the last layout (`(node index, [x, y, width, height])`) and the viewport.
    /// Whether a script asked for computed values (`getComputedStyle`); the host then calls [`Self::set_styles`].
    pub fn wants_styles(&self) -> bool {
        let _active = self.active();
        ST.with(|s| s.borrow().wants_styles)
    }

    /// Whether computed values were handed over already.
    pub fn has_styles(&self) -> bool {
        let _active = self.active();
        ST.with(|s| !s.borrow().styles.is_empty())
    }

    /// Hands the realm the computed values for `getComputedStyle` (see `Page::style_snapshot`).
    pub fn set_styles(&mut self, styles: Vec<(usize, std::sync::Arc<Vec<(&'static str, String)>>)>) {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().styles = styles.into_iter().map(|(n, v)| (n as u32, v)).collect());
    }

    /// Whether a measurement of the scripts laid this very document out: the layouter restyled and nothing that shows
    /// changed since, so the host does not have to restyle and lay out again before painting.
    pub fn measured_layout_is_current(&self) -> bool {
        let _active = self.active();
        ST.with(|s| s.borrow().measured)
    }

    /// Tells the realm the size of the window before the page was laid out: the first measurement has that done.
    pub fn set_viewport(&mut self, viewport: (f32, f32)) {
        let _active = self.active();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.viewport = viewport;
            s.stale = true;
            s.restyle = true;
            s.first_styles = true;
            s.first_places = true;
        });
    }

    pub fn set_layout(&mut self, rects: Vec<(usize, [f32; 4])>, viewport: (f32, f32)) {
        let _active = self.active();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.rects = Rects::new(rects);
            s.places = 0;
            s.viewport = viewport;
            s.stale = false;
            s.restyle = false;
            s.first_styles = false;
            s.first_places = false;
        });
        each!(self, r => r.layout_done());
    }

    pub fn take_dirty(&mut self) -> bool {
        let _active = self.active();
        ST.with(|s| std::mem::take(&mut s.borrow_mut().dirty))
    }

    /// The address a script asked to navigate to since the last call.
    /// The user followed a link to a place on this page (`#part`): the page's scripts hear of the new address.
    pub fn fragment(&mut self, d: &mut Document, href: &str) {
        match &mut self.inner {
            Inner::Nexus(_) => {}
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.fragment(d, href),
        }
    }

    /// The address the page gave itself without leaving it (`history.pushState`), if any.
    pub fn take_address(&mut self) -> Option<String> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().address.take())
    }

    /// Where the page scrolled itself to (`scrollTo`, `scrollIntoView`), if anywhere.
    pub fn take_scroll(&mut self) -> Option<f32> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().scroll_to.take())
    }

    /// Whether the page asked to be shown alone on the screen (`requestFullscreen`), or no longer, since the last call.
    pub fn take_fullscreen(&mut self) -> Option<bool> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().fullscreen.take())
    }

    /// The window shows the page alone on the screen now, or no longer.
    pub fn fullscreen_is(&mut self, d: &mut Document, on: bool) {
        match &mut self.inner {
            Inner::Nexus(_) => {}
            #[cfg(feature = "v8")]
            Inner::V8(r) => r.fullscreen_is(d, on),
        }
    }

    /// What the mouse did over `node` (`None`: not over the page), as the events that makes; see [`crate::MouseKind`].
    /// `None` where the engine does not know the mouse.
    pub(crate) fn mouse(&mut self, d: &mut Document, kind: crate::MouseKind, node: Option<NodeId>, props: &[(&str, f64)]) -> Option<bool> {
        match &mut self.inner {
            Inner::Nexus(_) => None,
            #[cfg(feature = "v8")]
            Inner::V8(r) => Some(r.mouse(d, kind, node, props)),
        }
    }

    /// The address a script asked to navigate to while the page was still loading; the last one counts.
    pub fn take_early_navigation(&mut self) -> Option<String> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().early.take())
    }

    pub fn take_navigation(&mut self) -> Option<String> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().nav.take())
    }

    /// The form a script sent since the last call.
    pub fn take_form(&mut self) -> Option<crate::modules::FormData> {
        let _active = self.active();
        ST.with(|s| s.borrow_mut().form.take())
    }

    pub fn take_console(&mut self) -> Vec<String> {
        each!(self, r => r.take_console())
    }
}

#[cfg(test)]
mod rects_tests {
    use super::{NodeId, Rects};

    #[test]
    fn a_place_is_the_same_however_often_scripts_ask() {
        let at = |x: f32| [x, 0.0, 1.0, 1.0];
        // The box of an element comes after what its inline parts gave.
        let mut rects = Rects::new(vec![(3, at(1.0)), (5, at(2.0)), (3, at(3.0))]);
        for _ in 0..3 * Rects::FEW {
            assert_eq!(rects.get(NodeId::from_index(3)), Some(at(3.0)));
            assert_eq!(rects.get(NodeId::from_index(5)), Some(at(2.0)));
            assert_eq!(rects.get(NodeId::from_index(4)), None);
        }
    }
}

//! Events, timers and the page life cycle.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use boa_engine::property::{Attribute, PropertyDescriptor};
use boa_engine::{js_string, Context, JsNativeError, JsObject, JsResult, JsString, JsValue, NativeFunction, Source};
use nexus_dom::{Document, NodeId};

use crate::bridge::{arg_str, log, node_of, st, with_doc, wrap, Scripting};

/// Key of the window in the listener table (nodes use their arena index).
const WINDOW: usize = usize::MAX;
const MAX_TIMERS: usize = 200;
const MAX_FIRED: usize = 100;
const MAX_LISTENERS: usize = 1000;

pub(crate) struct Listener {
    f: JsObject,
    capture: bool,
    once: bool,
}

pub(crate) struct Timer {
    id: u32,
    due: Instant,
    interval: Option<Duration>,
    f: JsObject,
    args: Vec<JsValue>,
    raf: bool,
}

impl Events {
    pub(crate) fn has_listener(&self, node: usize, ty: &str) -> bool {
        self.listeners.get(&(node, ty.to_string())).is_some_and(|l| !l.is_empty())
    }
}

pub(crate) struct Events {
    listeners: HashMap<(usize, String), Vec<Listener>>,
    count: usize,
    timers: Vec<Timer>,
    next_timer: u32,
    start: Instant,
    ready: &'static str,
}

impl Default for Events {
    fn default() -> Self {
        Events { listeners: HashMap::new(), count: 0, timers: Vec::new(), next_timer: 1, start: Instant::now(), ready: "loading" }
    }
}

/// The JS side of events: the constructors are plain script so they behave like ordinary objects.
const PRELUDE: &str = r#"
(function (g) {
  function Event(type, init) {
    init = init || {};
    this.type = String(type); this.bubbles = !!init.bubbles; this.cancelable = !!init.cancelable; if (init.composed) this.composed = true;
    this.defaultPrevented = false; this.target = null; this.currentTarget = null; this.timeStamp = 0;
  }
  Event.prototype.preventDefault = function () { this.defaultPrevented = true; };
  Event.prototype.composedPath = function () {
    var out = [], n = this.target;
    while (n) { out.push(n); n = n.parentNode || (n === g.document ? g : null); }
    return out;
  };
  Object.defineProperty(Event.prototype, 'composed', { configurable: true, enumerable: true, get: function () { return this.__nxComposed === true; }, set: function (v) { Object.defineProperty(this, '__nxComposed', { value: !!v, writable: true, configurable: true, enumerable: false }); } }); Event.prototype.isTrusted = false; Event.prototype.eventPhase = 0;
  Event.prototype.stopPropagation = function () { this.__stop = true; };
  Event.prototype.stopImmediatePropagation = function () { this.__stop = true; this.__stopImm = true; };
  function sub(name, fields) {
    var C = function (type, init) {
      Event.call(this, type, init); init = init || {};
      for (var k in fields) this[k] = init[k] === undefined ? fields[k] : init[k];
    };
    C.prototype = Object.create(Event.prototype); C.prototype.constructor = C;
    Object.defineProperty(C, 'name', { value: name }); g[name] = C;
  }
  g.Event = Event;
  sub('CustomEvent', { detail: null });
  sub('UIEvent', { detail: 0 });
  sub('MouseEvent', { clientX: 0, clientY: 0, pageX: 0, pageY: 0, button: 0, buttons: 0, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false });
  sub('KeyboardEvent', { key: '', code: '', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false });
  sub('FocusEvent', {});
  g.__ev = function (type, bubbles, props) {
    var e = new (g[props && props.__class || 'Event'])(type, { bubbles: bubbles, cancelable: true });
    for (var k in props) if (k !== '__class') e[k] = /Key$/.test(k) ? !!props[k] : props[k];
    return e;
  };
  g.navigator = { userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1', language: 'de-DE', languages: ['de-DE', 'de', 'en'], platform: 'Win32', cookieEnabled: true, onLine: true };
  g.innerWidth = 1280; g.innerHeight = 800;
  (function () {
    var jar = {};
    Object.defineProperty(g.document, 'cookie', { configurable: true,
      get: function () { var r = g.__cookieGet(); if (r !== undefined) return r; return Object.keys(jar).map(function (k) { return k + '=' + jar[k]; }).join('; '); },
      set: function (v) { v = String(v); if (g.__cookieSet(v)) return; var kv = v.split(';')[0], i = kv.indexOf('='); if (i < 0) return; var k = kv.slice(0, i).trim(), val = kv.slice(i + 1).trim();
        var m = /;\s*max-age\s*=\s*(-?\d+)/i.exec(v); if ((m && +m[1] <= 0) || /;\s*expires\s*=\s*[^;]*(1970|19[0-6]\d)/i.test(v)) delete jar[k]; else jar[k] = val; } });
  })();
  function Storage(persist) { var d = Object.create(null), n = 0, self = this;
    function touch() { if (persist) g.__lsDirty = true; }
    function bytes() { var t = 0; for (var k in d) t += k.length + d[k].length; return t; }
    this.getItem = function (k) { k = String(k); return k in d ? d[k] : null; };
    this.setItem = function (k, v) { k = String(k); v = String(v); if (!(k in d)) { if (n >= 500) throw new DOMException('The quota has been exceeded.', 'QuotaExceededError'); n++; }
      if (bytes() + k.length + v.length > 2500000) throw new DOMException('The quota has been exceeded.', 'QuotaExceededError'); d[k] = v; touch(); };
    this.removeItem = function (k) { k = String(k); if (k in d) { delete d[k]; n--; touch(); } };
    this.clear = function () { d = Object.create(null); n = 0; touch(); };
    this.key = function (i) { var ks = Object.keys(d); return ks[i] === undefined ? null : ks[i]; };
    Object.defineProperty(this, 'length', { get: function () { return n; }, configurable: true });
    if (persist) {
      Object.defineProperty(this, '__dump', { value: function () { return JSON.stringify(d); }, configurable: true });
      Object.defineProperty(this, '__load', { value: function (j) { try { var o = JSON.parse(j); d = Object.create(null); n = 0; for (var k in o) if (typeof o[k] === 'string') { d[k] = o[k]; n++; } } catch (e) {} }, configurable: true });
    }
    if (typeof Proxy === 'function') return new Proxy(this, {
      get: function (t, k) { return k in t ? t[k] : (typeof k === 'string' && k in d ? d[k] : undefined); },
      set: function (t, k, v) { if (typeof k === 'string' && !(k in t)) t.setItem(k, v); else t[k] = v; return true; },
      has: function (t, k) { return k in t || (typeof k === 'string' && k in d); },
      deleteProperty: function (t, k) { if (typeof k === 'string') t.removeItem(k); return true; },
      ownKeys: function (t) { return Object.keys(d); },
      getOwnPropertyDescriptor: function (t, k) { return typeof k === 'string' && k in d ? { value: d[k], enumerable: true, configurable: true, writable: true } : Reflect.getOwnPropertyDescriptor(t, k); } });
  }
  g.localStorage = new Storage(true); g.sessionStorage = new Storage(false);
  g.getComputedStyle = function (el) {
    var kebab = function (n) { return n.replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }); };
    var get = function (n) {
      var v = __computedValue(el, n);
      return v !== '' ? v : (el.style ? el.style.getPropertyValue(n) : '');
    };
    return new Proxy({}, { get: function (_, k) {
      if (typeof k !== 'string') return undefined;
      if (k === 'getPropertyValue') return function (n) { return get(String(n)); };
      return get(k === 'cssFloat' ? 'float' : kebab(k));
    } });
  };
  g.scrollTo = g.scroll = g.scrollBy = function () {};
  g.devicePixelRatio = 1; g.pageYOffset = g.scrollY = 0; g.pageXOffset = g.scrollX = 0;
  g.requestIdleCallback = function (f) { return setTimeout(function () { f({ didTimeout: false, timeRemaining: function () { return 10; } }); }, 1); };
  g.cancelIdleCallback = g.clearTimeout;
  g.queueMicrotask = g.queueMicrotask || function (f) { Promise.resolve().then(f); };
})(globalThis);
"#;

fn key_of(this: &JsValue, cx: &mut Context) -> usize {
    match this.as_object() {
        Some(o) => match o.get(js_string!("__id"), cx).ok().and_then(|v| v.as_number()) {
            Some(i) => i as usize,
            None => WINDOW,
        },
        None => WINDOW,
    }
}

fn target_value(key: usize, cx: &mut Context) -> JsResult<JsValue> {
    if key == WINDOW { Ok(cx.global_object().into()) } else { wrap(NodeId::from_index(key), cx) }
}

fn add_event_listener(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let key = key_of(this, cx);
    let ty = arg_str(args, 0, cx)?;
    let Some(f) = args.get(1).and_then(JsValue::as_callable) else { return Ok(JsValue::undefined()) };
    let (mut capture, mut once) = (false, false);
    match args.get(2) {
        Some(v) if v.is_object() => {
            let o = v.as_object().expect("object");
            capture = o.get(js_string!("capture"), cx)?.to_boolean();
            once = o.get(js_string!("once"), cx)?.to_boolean();
        }
        Some(v) => capture = v.to_boolean(),
        None => {}
    }
    let mut s = st(cx).borrow_mut();
    if s.events.count >= MAX_LISTENERS {
        return Ok(JsValue::undefined());
    }
    let list = s.events.listeners.entry((key, ty)).or_default();
    if !list.iter().any(|l| l.capture == capture && JsObject::equals(&l.f, &f)) {
        list.push(Listener { f, capture, once });
        s.events.count += 1;
    }
    Ok(JsValue::undefined())
}

fn remove_event_listener(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let key = key_of(this, cx);
    let ty = arg_str(args, 0, cx)?;
    let Some(f) = args.get(1).and_then(JsValue::as_callable) else { return Ok(JsValue::undefined()) };
    let capture = match args.get(2) {
        Some(v) if v.is_object() => v.as_object().expect("object").get(js_string!("capture"), cx)?.to_boolean(),
        Some(v) => v.to_boolean(),
        None => false,
    };
    let mut s = st(cx).borrow_mut();
    if let Some(list) = s.events.listeners.get_mut(&(key, ty)) {
        let before = list.len();
        list.retain(|l| !(l.capture == capture && JsObject::equals(&l.f, &f)));
        let removed = before - list.len();
        s.events.count -= removed;
    }
    Ok(JsValue::undefined())
}

fn dispatch_event(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let key = key_of(this, cx);
    let Some(evt) = args.first().and_then(JsValue::as_object) else {
        return Err(JsNativeError::typ().with_message("dispatchEvent needs an Event").into());
    };
    Ok(run_dispatch(cx, key, &evt)?.into())
}

/// Calls one handler; an exception is reported and does not stop the others.
fn call(cx: &mut Context, f: &JsObject, this: &JsValue, args: &[JsValue]) {
    if let Err(e) = f.call(this, args, cx) {
        log(cx, format!("error: {e}"));
    }
}

/// An `on<type>` handler: the property of the target if it is a function, else the compiled attribute text.
fn inline_handler(cx: &mut Context, key: usize, ty: &str, this: &JsValue) -> Option<JsObject> {
    let name = format!("on{ty}");
    if let Some(o) = this.as_object() {
        if let Ok(v) = o.get(JsString::from(name.as_str()), cx) {
            if let Some(f) = v.as_callable() {
                return Some(f);
            }
        }
    }
    if key == WINDOW {
        return None;
    }
    let code = with_doc(|d| d.attr(NodeId::from_index(key), &name).map(str::to_string)).ok()??;
    if code.len() > 16 << 10 {
        return None;
    }
    let src = format!("(function(event){{{code}\n}})");
    match cx.eval(Source::from_bytes(src.as_str())) {
        Ok(v) => v.as_callable(),
        Err(e) => {
            log(cx, format!("error: {e}"));
            None
        }
    }
}

/// Fires the handlers of node `key` for `evt`; `capture`: only capturing ones, `Some(false)`: only the others,
/// `None`: all (at the target).
fn fire(cx: &mut Context, key: usize, evt: &JsObject, ty: &str, phase: Option<bool>) -> JsResult<()> {
    let this = target_value(key, cx)?;
    evt.set(js_string!("currentTarget"), this.clone(), false, cx)?;
    let handlers: Vec<(JsObject, bool, bool)> = st(cx)
        .borrow()
        .events
        .listeners
        .get(&(key, ty.to_string()))
        .map(|l| l.iter().map(|l| (l.f.clone(), l.capture, l.once)).collect())
        .unwrap_or_default();
    if phase != Some(true) {
        if let Some(h) = inline_handler(cx, key, ty, &this) {
            call(cx, &h, &this, &[evt.clone().into()]);
        }
    }
    for (f, capture, once) in handlers {
        if phase.is_some_and(|p| p != capture) {
            continue;
        }
        if once {
            let mut s = st(cx).borrow_mut();
            if let Some(list) = s.events.listeners.get_mut(&(key, ty.to_string())) {
                list.retain(|l| !JsObject::equals(&l.f, &f));
                s.events.count = s.events.count.saturating_sub(1);
            }
        }
        call(cx, &f, &this, &[evt.clone().into()]);
        if evt.get(js_string!("__stopImm"), cx)?.to_boolean() {
            break;
        }
    }
    Ok(())
}

/// Capture, target and bubble phases for `evt` at `key`; false when a handler called `preventDefault`.
fn run_dispatch(cx: &mut Context, key: usize, evt: &JsObject) -> JsResult<bool> {
    let ty = evt.get(js_string!("type"), cx)?.to_string(cx)?.to_std_string_escaped();
    let bubbles = evt.get(js_string!("bubbles"), cx)?.to_boolean();
    let mut path = Vec::new();
    if key != WINDOW {
        let mut n = NodeId::from_index(key);
        while let Some(p) = with_doc(|d| d.node(n).parent)? {
            path.push(p.index());
            n = p;
        }
        path.push(WINDOW);
    }
    let target = target_value(key, cx)?;
    evt.set(js_string!("target"), target, false, cx)?;
    let stopped = |cx: &mut Context| -> JsResult<bool> { Ok(evt.get(js_string!("__stop"), cx)?.to_boolean()) };
    for &k in path.iter().rev() {
        fire(cx, k, evt, &ty, Some(true))?;
        if stopped(cx)? {
            break;
        }
    }
    if !stopped(cx)? {
        fire(cx, key, evt, &ty, None)?;
    }
    if bubbles && !stopped(cx)? {
        for &k in &path {
            fire(cx, k, evt, &ty, Some(false))?;
            if stopped(cx)? {
                break;
            }
        }
    }
    evt.set(js_string!("currentTarget"), JsValue::null(), false, cx)?;
    Ok(!evt.get(js_string!("defaultPrevented"), cx)?.to_boolean())
}

fn add_timer(args: &[JsValue], cx: &mut Context, repeat: bool, raf: bool) -> JsResult<JsValue> {
    let Some(f) = args.first().and_then(JsValue::as_callable) else { return Ok(0.into()) };
    let delay = if raf { 16.0 } else { args.get(1).map_or(0.0, |v| v.as_number().unwrap_or(0.0)) };
    let delay = if delay.is_finite() { delay.clamp(0.0, 3.6e6) } else { 0.0 };
    let d = Duration::from_micros((delay * 1000.0) as u64).max(if repeat { Duration::from_millis(4) } else { Duration::ZERO });
    let extra = if raf { Vec::new() } else { args.iter().skip(2).cloned().collect() };
    let mut s = st(cx).borrow_mut();
    if s.events.timers.len() >= MAX_TIMERS {
        return Ok(0.into());
    }
    let id = s.events.next_timer;
    s.events.next_timer += 1;
    s.events.timers.push(Timer { id, due: Instant::now() + d, interval: repeat.then_some(d), f, args: extra, raf });
    Ok(id.into())
}

fn clear_timer(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    if let Some(id) = args.first().and_then(JsValue::as_number) {
        st(cx).borrow_mut().events.timers.retain(|t| t.id as f64 != id);
    }
    Ok(JsValue::undefined())
}

fn performance_now(_: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    Ok((st(cx).borrow().events.start.elapsed().as_secs_f64() * 1000.0).into())
}

fn ready_state(_: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    Ok(JsString::from(st(cx).borrow().events.ready).into())
}

pub(crate) fn install(cx: &mut Context) {
    let global = cx.global_object();
    let fns: [(&str, boa_engine::native_function::NativeFunctionPointer, usize); 8] = [
        ("addEventListener", add_event_listener, 2),
        ("removeEventListener", remove_event_listener, 2),
        ("dispatchEvent", dispatch_event, 1),
        ("setTimeout", |_, a, c| add_timer(a, c, false, false), 2),
        ("setInterval", |_, a, c| add_timer(a, c, true, false), 2),
        ("requestAnimationFrame", |_, a, c| add_timer(a, c, false, true), 1),
        ("clearTimeout", clear_timer, 1),
        ("clearInterval", clear_timer, 1),
    ];
    for (name, f, n) in fns {
        let func = boa_engine::object::FunctionObjectBuilder::new(cx.realm(), NativeFunction::from_fn_ptr(f)).name(JsString::from(name)).length(n).build();
        global.insert_property(
            JsString::from(name),
            PropertyDescriptor::builder().value(func).writable(true).enumerable(false).configurable(true),
        );
    }
    let cancel = boa_engine::object::FunctionObjectBuilder::new(cx.realm(), NativeFunction::from_fn_ptr(clear_timer)).build();
    global.insert_property(js_string!("cancelAnimationFrame"), PropertyDescriptor::builder().value(cancel).writable(true).enumerable(false).configurable(true));
    // Nodes get the same methods through their shared prototype.
    let proto = st(cx).borrow().node_proto_clone();
    if let Some(proto) = proto {
        for name in ["addEventListener", "removeEventListener", "dispatchEvent"] {
            if let Ok(v) = global.get(JsString::from(name), cx) {
                proto.insert_property(JsString::from(name), PropertyDescriptor::builder().value(v).writable(true).enumerable(false).configurable(true));
            }
        }
    }
    let mut perf = boa_engine::object::ObjectInitializer::new(cx);
    perf.function(NativeFunction::from_fn_ptr(performance_now), js_string!("now"), 0);
    let perf = perf.build();
    cx.register_global_property(js_string!("performance"), perf, Attribute::all()).ok();
    let ready = boa_engine::object::FunctionObjectBuilder::new(cx.realm(), NativeFunction::from_fn_ptr(ready_state)).build();
    if let Ok(doc) = global.get(js_string!("document"), cx) {
        if let Some(doc) = doc.as_object() {
            let _ = doc.define_property_or_throw(js_string!("readyState"), PropertyDescriptor::builder().get(ready).enumerable(true).configurable(true), cx);
        }
    }
    if let Err(e) = cx.eval(Source::from_bytes(PRELUDE)) {
        log(cx, format!("error: prelude: {e}"));
    }
    let _ = node_of; // (kept for symmetry with the bridge helpers)
}

impl Scripting {
    /// Tells the page that the focus moves from `old` to `new`: `blur`, `focusout`, `focusin` and `focus`, in that
    /// order, as `FocusEvent`. A `None` side is skipped.
    pub fn focus_change(&mut self, doc: &mut Document, old: Option<NodeId>, new: Option<NodeId>) {
        let steps = [(old, "blur", false), (old, "focusout", true), (new, "focusin", true), (new, "focus", false)];
        for (node, ty, bubbles) in steps {
            if let Some(node) = node {
                self.dispatch(doc, Some(node), ty, bubbles, "FocusEvent", &[]);
            }
        }
    }

    /// Sends an event of type `ty` to `target` (`None`: the window), with `props` as extra fields of the event
    /// object (`class`: the constructor, e.g. `MouseEvent`). False when a handler called `preventDefault`.
    pub fn dispatch(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)]) -> bool {
        self.dispatch_ex(doc, target, ty, bubbles, class, props, &[])
    }

    /// [`Scripting::dispatch`] with text fields as well (e.g. `key` of a `KeyboardEvent`).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_ex(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)], texts: &[(&str, &str)]) -> bool {
        let prev = crate::bridge::lend(doc);
        let result = crate::bridge::guarded(|| (|| -> JsResult<bool> {
            let global = self.cx.global_object();
            let mk = global.get(js_string!("__ev"), &mut self.cx)?;
            let mk = mk.as_callable().ok_or_else(|| JsNativeError::typ().with_message("no __ev"))?;
            let p = JsObject::with_object_proto(self.cx.intrinsics());
            p.set(js_string!("__class"), JsString::from(class), false, &mut self.cx)?;
            for (k, v) in props {
                let v: JsValue = if crate::js::is_flag(k) { (*v != 0.0).into() } else { (*v).into() };
                p.set(JsString::from(*k), v, false, &mut self.cx)?;
            }
            for (k, v) in texts {
                p.set(JsString::from(*k), JsString::from(*v), false, &mut self.cx)?;
            }
            let evt = mk.call(&JsValue::undefined(), &[JsString::from(ty).into(), bubbles.into(), p.into()], &mut self.cx)?;
            let evt = evt.as_object().ok_or_else(|| JsNativeError::typ().with_message("no event"))?;
            run_dispatch(&mut self.cx, target.map_or(WINDOW, NodeId::index), &evt)
        })()).unwrap_or(Ok(true));
        let _ = crate::bridge::guarded(|| self.cx.run_jobs());
        crate::bridge::unlend(prev);
        result.unwrap_or_else(|e| {
            log(&self.cx, format!("error: {e}"));
            true
        })
    }

    /// Whether a listener for `ty` is registered on the node with arena index `node`.
    pub fn has_listener(&self, node: usize, ty: &str) -> bool {
        let state = crate::bridge::st(&self.cx).borrow();
        state.events.has_listener(node, ty)
    }

    /// Sets `scrollY`/`pageYOffset` (CSS px).
    pub fn set_scroll(&mut self, y: f32) {
        let g = self.cx.global_object();
        for k in ["scrollY", "pageYOffset"] {
            g.set(JsString::from(k), f64::from(y), false, &mut self.cx).ok();
        }
    }

    /// Runs the timers that are due at `now`, at most 100 of them; returns how many ran.
    pub fn run_due_timers(&mut self, doc: &mut Document, now: Instant) -> usize {
        self.run_due_timers_within(doc, now, None)
    }

    /// [`Scripting::run_due_timers`], stopping once `budget` is used up (a callback is never cut short): the timers
    /// still due stay due, so a window can handle input and paint between two batches.
    pub fn run_due_timers_within(&mut self, doc: &mut Document, now: Instant, budget: Option<std::time::Duration>) -> usize {
        let prev = crate::bridge::lend(doc);
        let mut ran = 0;
        let began = Instant::now();
        while ran < MAX_FIRED {
            if ran > 0 && budget.is_some_and(|b| began.elapsed() >= b) {
                break;
            }
            let next = {
                let mut s = st(&self.cx).borrow_mut();
                let idx = s.events.timers.iter().enumerate().filter(|(_, t)| t.due <= now).min_by_key(|(_, t)| (t.due, t.id)).map(|(i, _)| i);
                idx.map(|i| {
                    let t = &mut s.events.timers[i];
                    let fired = (t.f.clone(), t.args.clone(), t.raf, t.interval.is_some());
                    match t.interval {
                        Some(d) => t.due = now.max(t.due) + d,
                        None => {
                            s.events.timers.remove(i);
                        }
                    }
                    fired
                })
            };
            let Some((f, mut args, raf, interval)) = next else { break };
            if raf {
                args = vec![(st(&self.cx).borrow().events.start.elapsed().as_secs_f64() * 1000.0).into()];
            }
            let t0 = profiling().then(Instant::now);
            let _ = crate::bridge::guarded(|| call(&mut self.cx, &f, &JsValue::undefined(), &args));
            if let Some(t0) = t0 {
                let took = t0.elapsed().as_secs_f64() * 1000.0;
                let name = JsValue::from(f.clone()).to_string(&mut self.cx).map(|t| t.to_std_string_escaped()).unwrap_or_default();
                let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect();
                let kind = if raf { "raf " } else if interval { "interval " } else { "timeout " };
                PROFILE.with(|p| {
                    let mut p = p.borrow_mut();
                    let e = p.entry(format!("{kind}{name}")).or_insert((0, 0.0));
                    e.0 += 1;
                    e.1 += took;
                });
            }
            ran += 1;
        }
        let _ = crate::bridge::guarded(|| self.cx.run_jobs());
        crate::bridge::unlend(prev);
        ran
    }

    /// When the next timer is due.
    pub fn next_timer_due(&self) -> Option<Instant> {
        st(&self.cx).borrow().events.timers.iter().map(|t| t.due).min()
    }

    /// The page has been parsed and its scripts have run: `DOMContentLoaded` on the document, then `load` on the window.
    pub fn finish_loading(&mut self, doc: &mut Document) {
        let root = doc.root();
        st(&self.cx).borrow_mut().events.ready = "interactive";
        self.dispatch(doc, Some(root), "DOMContentLoaded", true, "Event", &[]);
        st(&self.cx).borrow_mut().events.ready = "complete";
        self.dispatch(doc, None, "load", false, "Event", &[]);
    }
}

thread_local! {
    /// `NEXUS_JS_PROFILE`: per timer callback source, the number of calls and the milliseconds they took.
    static PROFILE: std::cell::RefCell<std::collections::HashMap<String, (u32, f64)>> = Default::default();
}

fn profiling() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NEXUS_JS_PROFILE").is_some())
}

/// The slowest timer callbacks so far (`NEXUS_JS_PROFILE=1`): (milliseconds, calls, kind and source).
pub fn timer_profile(top: usize) -> Vec<(f64, u32, String)> {
    let mut v: Vec<_> = PROFILE.with(|p| p.borrow().iter().map(|(k, (n, ms))| (*ms, *n, k.clone())).collect());
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.truncate(top);
    v
}

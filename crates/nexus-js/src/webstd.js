// The browser surface as the standards describe it, for V8 (which has everything modern scripts are written in). Runs
// after vmdom.js and media.js, takes over what those only sketch and adds what they lack. The Nexus engine keeps
// vmdom.js alone: it has no classes, proxies or generators.
(function (g) {
  'use strict';
  const NP = g.Node.prototype, CP = g.__CDataProto, typeProto = g.__typeProto, only = g.__only, dispatch = g.__fireAt;
  delete g.__typeProto; delete g.__only; delete g.__fireAt;
  const setTimeout = g.setTimeout, report = (e) => g.__reportError(e);
  const hide = (o, k, v) => Object.defineProperty(o, k, { value: v, writable: true, configurable: true, enumerable: false });
  const prop = (o, k, get, set) => Object.defineProperty(o, k, { get, set, configurable: true, enumerable: true });
  const methods = (o, list) => { for (const k of Object.keys(list)) hide(o, k, list[k]); };
  const DOMException = g.DOMException;
  Object.defineProperty(DOMException.prototype, Symbol.toStringTag, { value: 'DOMException', configurable: true });
  // Listeners of our own on the window; `__listenerReport` leaves them out.
  const own = (type, f) => { hide(f, '__own', true); g.addEventListener(type, f); };
  const task = (f, ms) => setTimeout(f, ms || 0);
  const tag = (C, name) => Object.defineProperty(C.prototype, Symbol.toStringTag, { value: name, configurable: true });
  // This window: its number, that of the one around it (or -1), its name, the page it was opened from, and
  // for a frame its origin and what addresses in it are relative to when its own says nothing (`about:blank`).
  const ME = g.__frameMeta(), originNow = () => ME[4] || (here ? here.origin : 'null');
  if (ME[5]) g.__baseHref = ME[5];
  if (ME[6]) Object.defineProperty(g, '__noScripts', { value: true });
  const isNode = (v) => { try { return v !== null && typeof v === 'object' && typeof v.nodeType === 'number'; } catch (e) { return false; } };
  const need = (v, what) => { if (!isNode(v)) throw new TypeError(`${what}: parameter 1 is not of type 'Node'.`); return v; };
  const toNode = (v) => isNode(v) ? v : g.document.createTextNode(String(v));

  // ---- EventTarget: every node, the window and anything a page derives from it ----
  // Only a node may be the element that is being upgraded: `new AbortController()` in its constructor is an object of
  // its own.
  const PageEvent = g.Event, ET = function EventTarget() { if (g.__pending && g.Node.prototype.isPrototypeOf(this)) return g.__pending; };
  methods(ET.prototype, { addEventListener: NP.addEventListener, removeEventListener: NP.removeEventListener,
    dispatchEvent(ev) {
      // An event may come from another window of the same origin, which has an `Event` of its own.
      if (!(ev instanceof PageEvent) && !(ev && typeof ev.type === 'string' && typeof ev.composedPath === 'function' && 'eventPhase' in ev)) throw new TypeError("Failed to execute 'dispatchEvent' on 'EventTarget': parameter 1 is not of type 'Event'.");
      return dispatch(this == null ? g : this, ev);
    } });
  hide(ET.prototype, 'constructor', ET); tag(ET, 'EventTarget');
  delete NP.addEventListener; delete NP.removeEventListener; delete NP.dispatchEvent;
  Object.setPrototypeOf(NP, ET.prototype);
  g.EventTarget = ET;
  // `on…` attributes of the objects that are no nodes: one listener that keeps its place, like on elements.
  const handlers = (proto, types) => {
    for (const t of types.split(' ')) prop(proto, 'on' + t, function () { const h = this.__on && this.__on[t]; return h ? h.fn : null; }, function (v) {
      if (!this.__on) hide(this, '__on', {});
      let h = this.__on[t];
      if (!h) { h = this.__on[t] = { fn: null }; this.addEventListener(t, function (ev) { if (h.fn) return h.fn.call(this, ev); }); }
      h.fn = typeof v === 'function' ? v : null;
    });
  };
  const fireAt = (target, type, C, init) => { const ev = new (C || g.Event)(type, init); ev.isTrusted = true; return dispatch(target, ev); };

  // ---- events: what a constructor's init leaves out has the value of the standard ----
  const EP = g.Event.prototype;
  for (const [i, k] of ['NONE', 'CAPTURING_PHASE', 'AT_TARGET', 'BUBBLING_PHASE'].entries()) { EP[k] = i; g.Event[k] = i; }
  prop(EP, 'srcElement', function () { return this.target; });
  prop(EP, 'returnValue', function () { return !this.defaultPrevented; }, function (v) { if (v === false) this.preventDefault(); });
  prop(EP, 'cancelBubble', function () { return !!this._stop; }, function (v) { if (v) this.stopPropagation(); });
  tag(g.Event, 'Event');
  // The defaults are on the prototypes; an event has of its own what its init says.
  const filled = (ev, init) => {
    const names = ev.__init, like = Object.getPrototypeOf(init), plain = hasOwn.call(Object.getPrototypeOf(ev), '__init');
    // An init that is no plain object may hide what it has from a loop over it (an event given as the init of another).
    if (like !== null && like !== Object.prototype) for (const k in names) { const v = init[k]; if (v !== undefined) give(ev, k, v, plain); }
    for (const k in init) {
      if (hasOwn.call(names, k)) { const v = init[k]; if (v !== undefined) give(ev, k, v, plain); }
      // What the host tells beyond the standard's list (`which`, `pageX`) stays readable.
      else if (!(k in ev)) ev[k] = init[k];
    }
  };
  const hasOwn = Object.prototype.hasOwnProperty;
  const give = (ev, k, v, plain) => { if (plain) ev[k] = v; else Object.defineProperty(ev, k, { value: v, writable: true, configurable: true, enumerable: true }); };
  const eventClass = (name, parent, defaults, more) => {
    const first = parent === BaseEvent;
    const C = { [name]: class extends parent {
      constructor(type, init) {
        if (!arguments.length) throw new TypeError(`Failed to construct '${name}': 1 argument required, but only 0 present.`);
        super(type, init);
        if (first && init) filled(this, init);
      }
    } }[name];
    for (const k of Object.keys(defaults)) Object.defineProperty(C.prototype, k, { value: defaults[k], writable: true, configurable: true, enumerable: true });
    hide(C.prototype, '__init', { ...parent.prototype.__init, ...defaults });
    if (more) methods(C.prototype, more);
    tag(C, name); hide(g, name, C);
    return C;
  };
  // vmdom.js calls `Event` as a function; a class needs a constructor it can extend.
  const BaseEvent = g.Event; hide(EP, '__init', {});
  eventClass('CustomEvent', BaseEvent, { detail: null }, { initCustomEvent(t, b, c, d) { this.initEvent(t, b, c); this.detail = d; } });
  const UIEvent = eventClass('UIEvent', BaseEvent, { view: null, detail: 0, sourceCapabilities: null }, { initUIEvent(t, b, c, v, d) { this.initEvent(t, b, c); this.view = v; this.detail = d; } });
  const keys = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  const getModifierState = function (k) { return !!{ Control: this.ctrlKey, Shift: this.shiftKey, Alt: this.altKey, Meta: this.metaKey }[k]; };
  const MouseEvent = eventClass('MouseEvent', UIEvent, { ...keys, screenX: 0, screenY: 0, clientX: 0, clientY: 0, button: 0, buttons: 0, relatedTarget: null, movementX: 0, movementY: 0 }, { getModifierState,
    initMouseEvent(t, b, c, v, d, sx, sy, cx, cy, ctrl, alt, shift, meta, button, rel) { this.initUIEvent(t, b, c, v, d); Object.assign(this, { screenX: sx, screenY: sy, clientX: cx, clientY: cy, ctrlKey: !!ctrl, altKey: !!alt, shiftKey: !!shift, metaKey: !!meta, button, relatedTarget: rel || null }); } });
  const derived = (P, k, f) => prop(P, k, f, function (v) { Object.defineProperty(this, k, { value: v, writable: true, configurable: true, enumerable: true }); });
  derived(MouseEvent.prototype, 'x', function () { return this.clientX; }); derived(MouseEvent.prototype, 'y', function () { return this.clientY; });
  derived(MouseEvent.prototype, 'pageX', function () { return this.clientX + (g.scrollX || 0); }); derived(MouseEvent.prototype, 'pageY', function () { return this.clientY + (g.scrollY || 0); });
  const offset = (ev, side) => { const t = ev.target; if (!isNode(t) || t.nodeType !== 1) return side === 'left' ? ev.clientX : ev.clientY; return (side === 'left' ? ev.clientX : ev.clientY) - t.getBoundingClientRect()[side]; };
  derived(MouseEvent.prototype, 'offsetX', function () { return offset(this, 'left'); }); derived(MouseEvent.prototype, 'offsetY', function () { return offset(this, 'top'); });
  derived(MouseEvent.prototype, 'which', function () { return this.button + 1; });
  eventClass('PointerEvent', MouseEvent, { pointerId: 1, width: 1, height: 1, pressure: 0, tangentialPressure: 0, tiltX: 0, tiltY: 0, twist: 0, pointerType: 'mouse', isPrimary: true }, { getCoalescedEvents() { return []; }, getPredictedEvents() { return []; } });
  eventClass('WheelEvent', MouseEvent, { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 });
  eventClass('DragEvent', MouseEvent, { dataTransfer: null });
  const KeyboardEvent = eventClass('KeyboardEvent', UIEvent, { ...keys, key: '', code: '', location: 0, repeat: false, isComposing: false, keyCode: 0, charCode: 0 }, { getModifierState });
  derived(KeyboardEvent.prototype, 'which', function () { return this.keyCode || this.charCode; });
  eventClass('FocusEvent', UIEvent, { relatedTarget: null });
  eventClass('InputEvent', UIEvent, { data: null, isComposing: false, inputType: '', dataTransfer: null }, { getTargetRanges() { return []; } });
  eventClass('CompositionEvent', UIEvent, { data: '' });
  eventClass('TouchEvent', UIEvent, { ...keys, touches: [], targetTouches: [], changedTouches: [] });
  eventClass('MessageEvent', BaseEvent, { data: null, origin: '', lastEventId: '', source: null, ports: [] });
  eventClass('ErrorEvent', BaseEvent, { message: '', filename: '', lineno: 0, colno: 0, error: undefined });
  eventClass('PromiseRejectionEvent', BaseEvent, { promise: undefined, reason: undefined });
  eventClass('ProgressEvent', BaseEvent, { lengthComputable: false, loaded: 0, total: 0 });
  eventClass('PopStateEvent', BaseEvent, { state: null, hasUAVisualTransition: false });
  eventClass('HashChangeEvent', BaseEvent, { oldURL: '', newURL: '' });
  eventClass('PageTransitionEvent', BaseEvent, { persisted: false });
  eventClass('BeforeUnloadEvent', BaseEvent, {});
  eventClass('AnimationEvent', BaseEvent, { animationName: '', elapsedTime: 0, pseudoElement: '' });
  eventClass('TransitionEvent', BaseEvent, { propertyName: '', elapsedTime: 0, pseudoElement: '' });
  eventClass('ClipboardEvent', BaseEvent, { clipboardData: null });
  eventClass('StorageEvent', BaseEvent, { key: null, oldValue: null, newValue: null, url: '', storageArea: null });
  eventClass('SubmitEvent', BaseEvent, { submitter: null });
  eventClass('FormDataEvent', BaseEvent, { formData: null });
  eventClass('CloseEvent', BaseEvent, { wasClean: false, code: 0, reason: '' });
  eventClass('ToggleEvent', BaseEvent, { oldState: '', newState: '' });
  eventClass('MediaQueryListEvent', BaseEvent, { media: '', matches: false });
  eventClass('SecurityPolicyViolationEvent', BaseEvent, {});

  // ---- AbortSignal, AbortController ----
  let making = false;
  class AbortSignal extends ET {
    constructor() { if (!making) throw new TypeError("Failed to construct 'AbortSignal': Illegal constructor"); super(); hide(this, '_a', false); hide(this, '_r', undefined); }
    get aborted() { return this._a; }
    get reason() { return this._r; }
    throwIfAborted() { if (this._a) throw this._r; }
    static abort(reason) { const s = signal(); abortSignal(s, reason); return s; }
    static timeout(ms) { const s = signal(); task(() => abortSignal(s, new DOMException('signal timed out', 'TimeoutError')), ms); return s; }
    static any(list) {
      const s = signal(), all = [...list], gone = all.find((x) => x.aborted);
      if (gone) abortSignal(s, gone.reason); else for (const x of all) x.addEventListener('abort', () => abortSignal(s, x.reason), { once: true });
      return s;
    }
  }
  const signal = () => { making = true; try { return new AbortSignal(); } finally { making = false; } };
  const abortSignal = (s, reason) => { if (s._a) return; s._a = true; s._r = reason === undefined ? new DOMException('signal is aborted without reason', 'AbortError') : reason; fireAt(s, 'abort'); };
  handlers(AbortSignal.prototype, 'abort'); tag(AbortSignal, 'AbortSignal');
  class AbortController { constructor() { const s = signal(); prop(this, 'signal', () => s); } abort(reason) { abortSignal(this.signal, reason); } }
  tag(AbortController, 'AbortController');
  Object.assign(g, { AbortSignal, AbortController });

  // ---- bytes: Blob, File, FileReader, FormData, encoders ----
  const latin = (u) => { let s = ''; for (let i = 0; i < u.length; i += 8192) s += String.fromCharCode.apply(null, u.subarray(i, i + 8192)); return s; };
  const unlatin = (s) => { const u = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i); return u; };
  const utf8 = (s) => {
    s = String(s); const u = new Uint8Array(s.length * 3); let k = 0;
    for (let i = 0; i < s.length; i++) {
      let c = s.charCodeAt(i);
      if (c < 0x80) { u[k++] = c; continue; }
      if (c < 0x800) { u[k++] = 0xc0 | c >> 6; u[k++] = 0x80 | c & 63; continue; }
      if (c >= 0xd800 && c < 0xe000) { const d = s.charCodeAt(i + 1); if (c < 0xdc00 && (d & 0xfc00) === 0xdc00) { c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00); i++; } else c = 0xfffd; }
      if (c > 0xffff) { u[k++] = 0xf0 | c >> 18; u[k++] = 0x80 | c >> 12 & 63; } else u[k++] = 0xe0 | c >> 12;
      u[k++] = 0x80 | c >> 6 & 63; u[k++] = 0x80 | c & 63;
    }
    return u.slice(0, k);
  };
  const bytesOf = (v) => v instanceof ArrayBuffer ? new Uint8Array(v) : ArrayBuffer.isView(v) ? new Uint8Array(v.buffer, v.byteOffset, v.byteLength) : null;
  class TextEncoder {
    get encoding() { return 'utf-8'; }
    encode(s) { return s === undefined ? new Uint8Array(0) : utf8(s); }
    encodeInto(s, to) { let read = 0, written = 0; for (const c of String(s)) { const b = utf8(c); if (written + b.length > to.length) break; to.set(b, written); written += b.length; read += c.length; } return { read, written }; }
  }
  // UTF-8 bytes to text; `state.left` keeps an unfinished character for the next piece of a stream.
  const decodeUtf8 = (u, fatal, stream, state) => {
    if (state && state.left && state.left.length) { const j = new Uint8Array(state.left.length + u.length); j.set(state.left); j.set(u, state.left.length); u = j; state.left = null; }
    const out = []; let s = '', i = 0;
    const bad = () => { if (fatal) throw new TypeError("Failed to execute 'decode' on 'TextDecoder': The encoded data was not valid."); s += '\ufffd'; };
    while (i < u.length) {
      const c = u[i];
      if (c < 0x80) { s += String.fromCharCode(c); i++; }
      else {
        const n = c >= 0xc2 && c < 0xe0 ? 1 : c >= 0xe0 && c < 0xf0 ? 2 : c >= 0xf0 && c < 0xf5 ? 3 : 0;
        if (!n) { bad(); i++; continue; }
        let p = c & (0x3f >> n), k = 1;
        for (; k <= n; k++) {
          const d = u[i + k];
          const lo = k === 1 ? (c === 0xe0 ? 0xa0 : c === 0xf0 ? 0x90 : 0x80) : 0x80, hi = k === 1 ? (c === 0xed ? 0x9f : c === 0xf4 ? 0x8f : 0xbf) : 0xbf;
          if (d === undefined || d < lo || d > hi) break;
          p = p << 6 | d & 0x3f;
        }
        if (k <= n) { if (i + k >= u.length && stream && state) { state.left = u.slice(i); break; } bad(); i += k; continue; }
        s += String.fromCodePoint(p); i += n + 1;
      }
      if (s.length > 8192) { out.push(s); s = ''; }
    }
    out.push(s);
    return out.join('');
  };
  const LATIN = /^(latin1|iso-?8859-?1|windows-1252|ascii|us-ascii|cp1252|l1)$/, CP1252 = '\u20ac\x81\u201a\u0192\u201e\u2026\u2020\u2021\u02c6\u2030\u0160\u2039\u0152\x8d\u017d\x8f\x90\u2018\u2019\u201c\u201d\u2022\u2013\u2014\u02dc\u2122\u0161\u203a\u0153\x9d\u017e\u0178';
  class TextDecoder {
    constructor(label, o) {
      const l = String(label === undefined ? 'utf-8' : label).trim().toLowerCase();
      const name = /^(utf-?8|unicode-1-1-utf-8)$/.test(l) ? 'utf-8' : LATIN.test(l) ? 'windows-1252' : /^utf-?16(le)?$/.test(l) ? 'utf-16le' : l === 'utf-16be' ? l : null;
      if (!name) throw new RangeError(`Failed to construct 'TextDecoder': The encoding label provided ('${label}') is invalid.`);
      this.encoding = name; this.fatal = !!(o && o.fatal); this.ignoreBOM = !!(o && o.ignoreBOM); hide(this, '_s', { left: null, begun: false });
    }
    decode(b, o) {
      const stream = !!(o && o.stream), st = this._s;
      let u = b === undefined ? new Uint8Array(0) : bytesOf(b), s;
      if (!u) throw new TypeError("Failed to execute 'decode' on 'TextDecoder': parameter 1 is not of type 'ArrayBuffer'.");
      if (this.encoding === 'utf-8') s = decodeUtf8(u, this.fatal, stream, st);
      else if (this.encoding === 'windows-1252') s = latin(u).replace(/[\x80-\x9f]/g, (c) => CP1252[c.charCodeAt(0) - 128]);
      else { const be = this.encoding === 'utf-16be', a = []; for (let i = 0; i + 1 < u.length; i += 2) a.push(String.fromCharCode(be ? u[i] << 8 | u[i + 1] : u[i] | u[i + 1] << 8)); s = a.join(''); }
      if (!st.begun && !this.ignoreBOM && s[0] === '\ufeff') s = s.slice(1);
      st.begun = stream && (st.begun || s.length > 0); if (!stream) st.left = null;
      return s;
    }
  }
  tag(TextEncoder, 'TextEncoder'); tag(TextDecoder, 'TextDecoder');
  const blobUrls = new Map(); let blobId = 0;
  class Blob {
    constructor(parts, o) {
      const list = parts === undefined ? [] : [...parts].map((p) => p instanceof Blob ? p._u : bytesOf(p) ? bytesOf(p).slice() : utf8(p));
      const u = new Uint8Array(list.reduce((n, p) => n + p.length, 0)); let at = 0;
      for (const p of list) { u.set(p, at); at += p.length; }
      hide(this, '_u', u); hide(this, '_t', o && o.type !== undefined ? String(o.type).toLowerCase() : '');
    }
    get size() { return this._u.length; }
    get type() { return this._t; }
    slice(a, b, type) { const r = new Blob([], { type: type || '' }); r._u = this._u.slice(a, b); return r; }
    arrayBuffer() { return Promise.resolve(this._u.slice().buffer); }
    bytes() { return Promise.resolve(this._u.slice()); }
    text() { return Promise.resolve(decodeUtf8(this._u)); }
    stream() { return streamOf(this._u); }
  }
  class File extends Blob {
    constructor(parts, name, o) { super(parts, o); hide(this, '_n', String(name)); hide(this, '_d', o && o.lastModified !== undefined ? +o.lastModified : Date.now()); }
    get name() { return this._n; } get lastModified() { return this._d; } get webkitRelativePath() { return ''; }
  }
  class FileList extends Array { item(i) { return this[i] || null; } }
  tag(Blob, 'Blob'); tag(File, 'File');
  class FileReader extends ET {
    constructor() { super(); this.readyState = 0; this.result = null; this.error = null; }
    _read(blob, make) {
      if (!(blob instanceof Blob)) throw new TypeError("Failed to execute 'read' on 'FileReader': parameter 1 is not of type 'Blob'.");
      if (this.readyState === 1) throw new DOMException('The object is already busy reading Blobs.', 'InvalidStateError');
      this.readyState = 1; const run = this._run = {}, n = { lengthComputable: true, loaded: blob.size, total: blob.size };
      task(() => { if (this._run !== run) return; fireAt(this, 'loadstart', g.ProgressEvent, n); this.readyState = 2; this.result = make(blob); fireAt(this, 'progress', g.ProgressEvent, n); fireAt(this, 'load', g.ProgressEvent, n); fireAt(this, 'loadend', g.ProgressEvent, n); });
    }
    readAsText(b, enc) { this._read(b, (x) => new TextDecoder(enc || 'utf-8').decode(x._u)); }
    readAsArrayBuffer(b) { this._read(b, (x) => x._u.slice().buffer); }
    readAsBinaryString(b) { this._read(b, (x) => latin(x._u)); }
    readAsDataURL(b) { this._read(b, (x) => `data:${x.type || 'application/octet-stream'};base64,${g.btoa(latin(x._u))}`); }
    abort() { if (this.readyState !== 1) return; this._run = null; this.readyState = 2; this.result = null; fireAt(this, 'abort', g.ProgressEvent); fireAt(this, 'loadend', g.ProgressEvent); }
  }
  handlers(FileReader.prototype, 'loadstart progress load abort error loadend'); tag(FileReader, 'FileReader');
  for (const [i, k] of ['EMPTY', 'LOADING', 'DONE'].entries()) { FileReader[k] = i; FileReader.prototype[k] = i; }
  const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  hide(g, 'btoa', function btoa(s) {
    s = String(s); let o = '';
    for (let i = 0; i < s.length; i += 3) {
      const a = s.charCodeAt(i), b = s.charCodeAt(i + 1), c = s.charCodeAt(i + 2);
      if (a > 255 || b > 255 || c > 255) throw new DOMException("Failed to execute 'btoa' on 'Window': The string to be encoded contains characters outside of the Latin1 range.", 'InvalidCharacterError');
      o += B64[a >> 2] + B64[(a & 3) << 4 | b >> 4] + (i + 1 < s.length ? B64[(b & 15) << 2 | c >> 6] : '=') + (i + 2 < s.length ? B64[c & 63] : '=');
    }
    return o;
  });
  hide(g, 'atob', function atob(s) {
    s = String(s).replace(/[\t\n\f\r ]/g, ''); if (s.length % 4 === 0) s = s.replace(/={1,2}$/, '');
    if (s.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(s)) throw new DOMException("Failed to execute 'atob' on 'Window': The string to be decoded is not correctly encoded.", 'InvalidCharacterError');
    let o = '', b = 0, n = 0;
    for (let i = 0; i < s.length; i++) { b = (b << 6 | B64.indexOf(s[i])) & 0xffffff; n += 6; if (n >= 8) { n -= 8; o += String.fromCharCode(b >> n & 255); } }
    return o;
  });
  // The data set of a form, in tree order (what `new FormData(form)` sees).
  const formEntries = (form, submitter) => {
    const out = [];
    for (const el of form.elements) {
      const name = el.getAttribute('name'), n = el.localName, t = (el.getAttribute('type') || '').toLowerCase();
      if (el.matches(':disabled') || el.closest('datalist')) continue;
      if ((n === 'button' || (n === 'input' && /^(submit|image|button|reset)$/.test(t))) && el !== submitter) continue;
      if (!name || n === 'fieldset' || n === 'output' || n === 'object') continue;
      if (n === 'input' && (t === 'checkbox' || t === 'radio')) { if (el.checked) out.push([name, el.getAttribute('value') === null ? 'on' : el.value]); }
      else if (n === 'input' && t === 'file') out.push([name, new File([], '', { type: 'application/octet-stream' })]);
      else if (n === 'select') { for (const o of el.selectedOptions) if (!o.disabled) out.push([name, o.value]); }
      else out.push([name, el.value]);
    }
    return out;
  };
  const pairs = (C, get) => {
    const it = (map) => function* () { for (const e of get(this)) yield map(e); };
    methods(C.prototype, { entries: it((e) => [e[0], e[1]]), keys: it((e) => e[0]), values: it((e) => e[1]), forEach(f, self) { for (const e of get(this)) f.call(self, e[1], e[0], this); } });
    hide(C.prototype, Symbol.iterator, C.prototype.entries);
  };
  class FormData {
    constructor(form, submitter) {
      hide(this, '_l', []);
      if (form === undefined || form === null) return;
      if (!isNode(form) || form.localName !== 'form') throw new TypeError("Failed to construct 'FormData': parameter 1 is not of type 'HTMLFormElement'.");
      this._l = formEntries(form, submitter);
      fireAt(form, 'formdata', g.FormDataEvent, { formData: this, bubbles: true });
    }
    append(k, v, name) { this._l.push([String(k), entryValue(v, name)]); }
    set(k, v, name) { k = String(k); const i = this._l.findIndex((e) => e[0] === k), e = [k, entryValue(v, name)]; if (i < 0) { this._l.push(e); return; } this._l = this._l.filter((x, j) => j <= i || x[0] !== k); this._l[i] = e; }
    delete(k) { this._l = this._l.filter((e) => e[0] !== String(k)); }
    get(k) { const e = this._l.find((x) => x[0] === String(k)); return e ? e[1] : null; }
    getAll(k) { return this._l.filter((e) => e[0] === String(k)).map((e) => e[1]); }
    has(k) { return this._l.some((e) => e[0] === String(k)); }
  }
  const entryValue = (v, name) => v instanceof File && name === undefined ? v : v instanceof Blob ? new File([v], name === undefined ? 'blob' : name, { type: v.type }) : String(v);
  pairs(FormData, (f) => f._l); tag(FormData, 'FormData');
  const multipart = (fd) => {
    const mark = '----NexusFormBoundary' + Math.random().toString(36).slice(2, 18), esc = (s) => s.replace(/\r?\n|\r/g, '%0D%0A').replace(/"/g, '%22'), parts = [];
    for (const [k, v] of fd) {
      if (v instanceof File) parts.push(`--${mark}\r\nContent-Disposition: form-data; name="${esc(k)}"; filename="${esc(v.name)}"\r\nContent-Type: ${v.type || 'application/octet-stream'}\r\n\r\n`, v, '\r\n');
      else parts.push(`--${mark}\r\nContent-Disposition: form-data; name="${esc(k)}"\r\n\r\n${String(v).replace(/\r?\n|\r/g, '\r\n')}\r\n`);
    }
    parts.push(`--${mark}--\r\n`);
    return { bytes: new Blob(parts)._u, type: 'multipart/form-data; boundary=' + mark };
  };
  Object.assign(g, { TextEncoder, TextDecoder, Blob, File, FileList, FileReader, FormData });

  // ---- URL, URLSearchParams ----
  const encodeForm = (s) => encodeURIComponent(s).replace(/%20/g, '+').replace(/[!'()~]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  const decodeForm = (s) => { s = s.replace(/\+/g, ' '); if (s.indexOf('%') < 0) return s; return decodeUtf8(utf8(s).reduce((o, c, i, u) => { if (o.skip) { o.skip--; return o; } if (c === 37) { const h = parseInt(String.fromCharCode(u[i + 1], u[i + 2]), 16); if (/^[0-9a-f]{2}$/i.test(String.fromCharCode(u[i + 1] || 0, u[i + 2] || 0))) { o.push(h); o.skip = 2; return o; } } o.push(c); return o; }, Object.assign([], { skip: 0 }))); };
  const parseQuery = (s) => s.split('&').filter(Boolean).map((p) => { const i = p.indexOf('='); return i < 0 ? [decodeForm(p), ''] : [decodeForm(p.slice(0, i)), decodeForm(p.slice(i + 1))]; });
  class URLSearchParams {
    constructor(init) {
      hide(this, '_l', []); hide(this, '_url', null);
      if (init === undefined || init === null) return;
      if (typeof init === 'object' || typeof init === 'function') {
        if (typeof init[Symbol.iterator] === 'function') for (const p of init) { const e = [...p]; if (e.length !== 2) throw new TypeError("Failed to construct 'URLSearchParams': Sequence initializer must only contain pair elements"); this._l.push([String(e[0]), String(e[1])]); }
        else for (const k of Object.keys(init)) this._l.push([k, String(init[k])]);
      } else this._l = parseQuery(String(init).replace(/^\?/, ''));
    }
    _changed() { if (this._url) this._url._query(this.toString()); }
    get size() { return this._l.length; }
    append(k, v) { this._l.push([String(k), String(v)]); this._changed(); }
    delete(k, v) { this._l = this._l.filter((e) => e[0] !== String(k) || (v !== undefined && e[1] !== String(v))); this._changed(); }
    get(k) { const e = this._l.find((x) => x[0] === String(k)); return e ? e[1] : null; }
    getAll(k) { return this._l.filter((e) => e[0] === String(k)).map((e) => e[1]); }
    has(k, v) { return this._l.some((e) => e[0] === String(k) && (v === undefined || e[1] === String(v))); }
    set(k, v) { k = String(k); v = String(v); const i = this._l.findIndex((e) => e[0] === k); if (i < 0) this._l.push([k, v]); else { this._l[i] = [k, v]; this._l = this._l.filter((e, j) => j <= i || e[0] !== k); } this._changed(); }
    sort() { this._l = this._l.map((e, i) => [e, i]).sort((a, b) => a[0][0] < b[0][0] ? -1 : a[0][0] > b[0][0] ? 1 : a[1] - b[1]).map((x) => x[0]); this._changed(); }
    toString() { return this._l.map((e) => encodeForm(e[0]) + '=' + encodeForm(e[1])).join('&'); }
  }
  pairs(URLSearchParams, (s) => s._l); tag(URLSearchParams, 'URLSearchParams');
  const resolveUrl = g.__resolveUrl, urlParts = g.__urlParts, urlSet = g.__urlSet;
  const parseUrl = (u, base) => { const abs = resolveUrl(String(u), base === undefined ? '' : String(base)); return abs ? urlParts(abs) : null; };
  class URL {
    constructor(u, base) {
      if (!arguments.length) throw new TypeError("Failed to construct 'URL': 1 argument required, but only 0 present.");
      const p = parseUrl(u, base);
      if (!p) throw new TypeError("Failed to construct 'URL': Invalid URL");
      hide(this, '_p', p); hide(this, '_sp', null);
    }
    _take(p) { if (!p) return; this._p = p; if (this._sp) this._sp._l = parseQuery(p.search.slice(1)); }
    _query(q) { const p = urlSet(this._p.href, 'search', q); if (p) this._p = p; }
    get href() { return this._p.href; }
    set href(v) { const p = parseUrl(v); if (!p) throw new TypeError("Failed to set the 'href' property on 'URL': Invalid URL"); this._take(p); }
    get origin() { return this._p.origin; }
    get searchParams() { if (!this._sp) { const s = new URLSearchParams(this._p.search); s._url = this; this._sp = s; } return this._sp; }
    toString() { return this._p.href; } toJSON() { return this._p.href; }
    static canParse(u, base) { return !!parseUrl(u, base); }
    static parse(u, base) { return parseUrl(u, base) ? new URL(u, base) : null; }
    static createObjectURL(o) {
      if (o instanceof g.MediaSource) return g.__mseUrl(o);
      if (!(o instanceof Blob)) throw new TypeError("Failed to execute 'createObjectURL' on 'URL': Overload resolution failed.");
      const u = `blob:${originNow()}/nexus-${++blobId}`; blobUrls.set(u, o); if (g.__blobUrl) g.__blobUrl(u, o._u, o.type); return u;
    }
    static revokeObjectURL(u) { u = String(u); if (blobUrls.delete(u) && g.__blobUrl) task(() => g.__blobUrl(u, null, ''), 10000); }
  }
  for (const k of ['protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'])
    prop(URL.prototype, k, function () { return this._p[k]; }, function (v) { this._take(urlSet(this._p.href, k, String(v))); });
  tag(URL, 'URL');
  g.URL = URL; g.URLSearchParams = URLSearchParams; g.webkitURL = URL;
  const baseUrl = () => (g.document && g.document.baseURI) || (g.location && g.location.href) || '';
  const absUrl = (u) => { const p = parseUrl(u, baseUrl()); if (!p) throw new TypeError(`Failed to parse URL from ${u}`); return p.href; };

  // ---- streams: enough of them for bodies that are read in pieces ----
  class ReadableStream {
    constructor(source, strategy) {
      source = source || {};
      hide(this, '_q', []); hide(this, '_state', 'readable'); hide(this, '_err', undefined); hide(this, '_wait', []); hide(this, '_reader', null); hide(this, '_src', source);
      hide(this, '_hwm', strategy && strategy.highWaterMark !== undefined ? +strategy.highWaterMark : 1); hide(this, '_pulling', false); hide(this, '_again', false); hide(this, '_started', false); hide(this, '_closing', false);
      const self = this;
      const c = this._c = {
        get desiredSize() { return self._state === 'errored' ? null : self._state === 'closed' ? 0 : self._hwm - self._q.length; },
        enqueue(v) { if (self._state !== 'readable' || self._closing) throw new TypeError('The stream is not in a state that permits enqueue'); if (self._wait.length) self._wait.shift().ok({ value: v, done: false }); else self._q.push(v); self._pull(); },
        close() { if (self._state !== 'readable' || self._closing) throw new TypeError('The stream is not in a state that permits close'); self._closing = true; if (!self._q.length) self._close(); },
        error(e) { self._error(e); }, byobRequest: null
      };
      const begun = source.start ? source.start(c) : undefined;
      Promise.resolve(begun).then(() => { self._started = true; self._pull(); }, (e) => self._error(e));
    }
    _pull() {
      if (!this._started || this._state !== 'readable' || this._closing || !this._src.pull) return;
      if (this._q.length >= this._hwm && !this._wait.length) return;
      if (this._pulling) { this._again = true; return; }
      this._pulling = true;
      Promise.resolve().then(() => this._src.pull(this._c)).then(() => { this._pulling = false; if (this._again) { this._again = false; this._pull(); } }, (e) => this._error(e));
    }
    _close() { this._state = 'closed'; for (const w of this._wait.splice(0)) w.ok({ value: undefined, done: true }); if (this._reader) this._reader._ok(); }
    _error(e) { if (this._state !== 'readable') return; this._state = 'errored'; this._err = e; this._q = []; for (const w of this._wait.splice(0)) w.no(e); if (this._reader) this._reader._no(e); }
    _read() {
      if (this._q.length) { const value = this._q.shift(); if (this._closing && !this._q.length) this._close(); else this._pull(); return Promise.resolve({ value, done: false }); }
      if (this._state === 'closed') return Promise.resolve({ value: undefined, done: true });
      if (this._state === 'errored') return Promise.reject(this._err);
      return new Promise((ok, no) => { this._wait.push({ ok, no }); this._pull(); });
    }
    _cancel(r) { if (this._state === 'errored') return Promise.reject(this._err); if (this._state === 'closed') return Promise.resolve(); this._q = []; this._close(); return Promise.resolve(this._src.cancel ? this._src.cancel(r) : undefined).then(() => undefined); }
    get locked() { return !!this._reader; }
    getReader() { return new ReadableStreamDefaultReader(this); }
    cancel(r) { return this.locked ? Promise.reject(new TypeError('Cannot cancel a locked stream')) : this._cancel(r); }
    tee() {
      const r = this.getReader(), cs = []; let busy = false;
      const pull = () => { if (busy) return; busy = true; return r.read().then(({ value, done }) => { busy = false; for (const c of cs) try { done ? c.close() : c.enqueue(value); } catch (e) {} }, (e) => cs.forEach((c) => c.error(e))); };
      const make = () => new ReadableStream({ start(c) { cs.push(c); }, pull });
      return [make(), make()];
    }
    pipeTo(dest, o) {
      const r = this.getReader(), w = dest.getWriter(), keep = o || {};
      const step = () => { if (keep.signal && keep.signal.aborted) throw keep.signal.reason; return w.ready.then(() => r.read()).then(({ value, done }) => done ? (keep.preventClose ? undefined : w.close()) : w.write(value).then(step)); };
      return Promise.resolve().then(step).catch((e) => { if (!keep.preventAbort) w.abort(e).catch(() => {}); if (!keep.preventCancel) this._cancel(e).catch(() => {}); throw e; }).finally(() => { r.releaseLock(); w.releaseLock(); });
    }
    pipeThrough(t, o) { this.pipeTo(t.writable, o).catch(() => {}); return t.readable; }
    values(o) { const r = this.getReader(); return { next: () => r.read(), return: (v) => { const p = o && o.preventCancel ? Promise.resolve() : this._cancel(v); r.releaseLock(); return p.then(() => ({ value: v, done: true })); }, [Symbol.asyncIterator]() { return this; } }; }
    [Symbol.asyncIterator](o) { return this.values(o); }
    static from(src) { const it = src[Symbol.asyncIterator] ? src[Symbol.asyncIterator]() : src[Symbol.iterator](); return new ReadableStream({ async pull(c) { const { value, done } = await it.next(); done ? c.close() : c.enqueue(await value); }, cancel(r) { return it.return && it.return(r); } }, { highWaterMark: 0 }); }
  }
  class ReadableStreamDefaultReader {
    constructor(s) {
      if (!(s instanceof ReadableStream)) throw new TypeError("parameter 1 is not of type 'ReadableStream'"); if (s._reader) throw new TypeError('ReadableStreamDefaultReader constructor can only accept readable streams that are not yet locked to a reader');
      hide(this, '_s', s); s._reader = this;
      this.closed = new Promise((ok, no) => { hide(this, '_ok', ok); hide(this, '_no', no); }); this.closed.catch(() => {});
      if (s._state === 'closed') this._ok(); else if (s._state === 'errored') this._no(s._err);
    }
    read() { return this._s ? this._s._read() : Promise.reject(new TypeError('This readable stream reader has been released')); }
    cancel(r) { return this._s ? this._s._cancel(r) : Promise.reject(new TypeError('This readable stream reader has been released')); }
    releaseLock() { if (!this._s) return; const s = this._s, e = new TypeError('Releasing reader'); for (const w of s._wait.splice(0)) w.no(e); s._reader = null; this._s = null; this._no(e); }
  }
  class WritableStream {
    constructor(sink) {
      hide(this, '_k', sink || {}); hide(this, '_w', null); hide(this, '_err', undefined); hide(this, '_state', 'writable');
      hide(this, '_c', { error: (e) => { this._state = 'errored'; this._err = e; }, signal: signal() });
      hide(this, '_last', Promise.resolve().then(() => this._k.start && this._k.start(this._c)));
      this._last.catch((e) => this._c.error(e));
    }
    get locked() { return !!this._w; }
    _do(f) { const p = this._last.then(() => { if (this._state === 'errored') throw this._err; return f(); }); this._last = p.catch((e) => { this._c.error(e); throw e; }); this._last.catch(() => {}); return p.then(() => undefined); }
    getWriter() { if (this._w) throw new TypeError('Cannot create writer when WritableStream is locked'); return new WritableStreamDefaultWriter(this); }
    close() { this._state = 'closed'; return this._do(() => this._k.close && this._k.close()); }
    abort(e) { this._c.error(e); return Promise.resolve(this._k.abort && this._k.abort(e)).then(() => undefined); }
  }
  class WritableStreamDefaultWriter {
    constructor(s) { hide(this, '_s', s); s._w = this; this.closed = new Promise((ok, no) => { hide(this, '_ok', ok); hide(this, '_no', no); }); this.closed.catch(() => {}); }
    get ready() { return this._s ? this._s._last.catch(() => {}).then(() => undefined) : Promise.reject(new TypeError('released')); }
    get desiredSize() { return this._s && this._s._state === 'writable' ? 1 : 0; }
    write(v) { return this._s._state === 'closed' ? Promise.reject(new TypeError('Cannot write to a closed stream')) : this._s._do(() => this._s._k.write && this._s._k.write(v, this._s._c)); }
    close() { const p = this._s.close(); p.then(this._ok, this._no); return p; }
    abort(e) { const p = this._s.abort(e); this._no(e); return p; }
    releaseLock() { if (this._s) { this._s._w = null; hide(this, '_s', null); } }
  }
  class TransformStream {
    constructor(t) {
      t = t || {}; let c;
      this.readable = new ReadableStream({ start(x) { c = x; } });
      const ctl = { enqueue: (v) => c.enqueue(v), error: (e) => c.error(e), terminate: () => c.close(), get desiredSize() { return c.desiredSize; } };
      this.writable = new WritableStream({ start: () => t.start && t.start(ctl), write: (v) => t.transform ? t.transform(v, ctl) : ctl.enqueue(v),
        close: () => Promise.resolve(t.flush && t.flush(ctl)).then(() => { try { c.close(); } catch (e) {} }), abort: (e) => c.error(e) });
    }
  }
  class TextDecoderStream extends TransformStream { constructor(l, o) { const d = new TextDecoder(l, o); super({ transform(v, c) { const s = d.decode(v, { stream: true }); if (s) c.enqueue(s); }, flush(c) { const s = d.decode(); if (s) c.enqueue(s); } }); this.encoding = d.encoding; } }
  class TextEncoderStream extends TransformStream { constructor() { super({ transform(v, c) { c.enqueue(utf8(v)); } }); this.encoding = 'utf-8'; } }
  class CountQueuingStrategy { constructor(o) { this.highWaterMark = o.highWaterMark; } size() { return 1; } }
  class ByteLengthQueuingStrategy { constructor(o) { this.highWaterMark = o.highWaterMark; } size(v) { return v.byteLength; } }
  Object.assign(g, { ReadableStream, ReadableStreamDefaultReader, WritableStream, WritableStreamDefaultWriter, TransformStream, TextDecoderStream, TextEncoderStream, CountQueuingStrategy, ByteLengthQueuingStrategy });
  for (const n of ['ReadableStream', 'WritableStream', 'TransformStream']) tag(g[n], n);
  const streamOf = (u) => new ReadableStream({ start(c) { for (let i = 0; i < u.length; i += 65536) c.enqueue(u.slice(i, i + 65536)); c.close(); } });

  // ---- Headers, Request, Response, fetch ----
  const TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
  const hname = (k) => { k = String(k); if (!TOKEN.test(k)) throw new TypeError(`Invalid header name: ${k}`); return k.toLowerCase(); };
  class Headers {
    constructor(init) {
      hide(this, '_h', {});
      if (init === undefined || init === null) return;
      if (typeof init !== 'object' && typeof init !== 'function') throw new TypeError("Failed to construct 'Headers': The provided value is not of type '(record<ByteString, ByteString> or sequence<sequence<ByteString>>)'.");
      if (typeof init[Symbol.iterator] === 'function') for (const p of init) { const e = [...p]; if (e.length !== 2) throw new TypeError("Failed to construct 'Headers': Invalid value"); this.append(e[0], e[1]); }
      else for (const k of Object.keys(init)) this.append(k, init[k]);
    }
    append(k, v) { k = hname(k); v = String(v).trim(); this._h[k] = k in this._h ? this._h[k] + ', ' + v : v; }
    set(k, v) { this._h[hname(k)] = String(v).trim(); }
    get(k) { const v = this._h[hname(k)]; return v === undefined ? null : v; }
    has(k) { return hname(k) in this._h; }
    delete(k) { delete this._h[hname(k)]; }
    getSetCookie() { return []; }
  }
  pairs(Headers, (h) => Object.keys(h._h).sort().map((k) => [k, h._h[k]])); tag(Headers, 'Headers');
  // A body as it was given (`{ bytes | text | stream }`) and the content type that goes with it.
  const extract = (b) => {
    if (b === undefined || b === null) return null;
    if (b instanceof ReadableStream) return { stream: b };
    if (b instanceof Blob) return { bytes: b._u, type: b.type || undefined };
    if (b instanceof FormData) return multipart(b);
    if (b instanceof URLSearchParams) return { text: b.toString(), type: 'application/x-www-form-urlencoded;charset=UTF-8' };
    const u = bytesOf(b); if (u) return { bytes: u.slice() };
    return { text: String(b), type: 'text/plain;charset=UTF-8' };
  };
  const drain = async (s) => { const r = s.getReader(), l = []; let n = 0; for (;;) { const { value, done } = await r.read(); if (done) break; const u = typeof value === 'string' ? utf8(value) : bytesOf(value); if (!u) throw new TypeError('Received non-Uint8Array chunk'); l.push(u); n += u.length; } const o = new Uint8Array(n); let at = 0; for (const u of l) { o.set(u, at); at += u.length; } return o; };
  const bodyBytes = (b) => !b ? new Uint8Array(0) : b.bytes ? b.bytes : utf8(b.text);
  const Body = (C) => {
    const use = function (self, f) {
      if (self.bodyUsed) return Promise.reject(new TypeError(`Failed to execute on '${C.name}': body stream already read`));
      const b = self._b; self._used = true;
      if (!b) return Promise.resolve().then(() => f({ text: '' }));
      if (b.view) return drain(b.view).then((bytes) => f({ bytes }));
      if (b.stream) return drain(b.stream).then((bytes) => f({ bytes }));
      return Promise.resolve().then(() => f(b));
    };
    const text = (b) => b.text !== undefined ? (b.text.charCodeAt(0) === 0xfeff ? b.text.slice(1) : b.text) : new TextDecoder().decode(b.bytes);
    methods(C.prototype, {
      text() { return use(this, text); }, json() { return use(this, (b) => JSON.parse(text(b))); },
      arrayBuffer() { return use(this, (b) => { const u = bodyBytes(b); return u.buffer.byteLength === u.length ? u.buffer : u.slice().buffer; }); },
      bytes() { return use(this, (b) => bodyBytes(b)); },
      blob() { return use(this, (b) => new Blob([bodyBytes(b)], { type: this.headers.get('content-type') || '' })); },
      formData() {
        const type = this.headers.get('content-type') || '';
        return use(this, (b) => {
          const fd = new FormData();
          if (/^application\/x-www-form-urlencoded/i.test(type)) { for (const [k, v] of parseQuery(text(b))) fd.append(k, v); return fd; }
          const m = /boundary="?([^";]+)"?/i.exec(type); if (!m) throw new TypeError('Failed to fetch');
          for (const part of latin(bodyBytes(b)).split('--' + m[1]).slice(1, -1)) {
            const at = part.indexOf('\r\n\r\n'), head = decodeUtf8(unlatin(part.slice(0, at))), data = unlatin(part.slice(at + 4, -2)), name = /name="([^"]*)"/i.exec(head), file = /filename="([^"]*)"/i.exec(head), t = /content-type:\s*(\S+)/i.exec(head);
            if (name) fd.append(name[1], file ? new File([data], file[1], { type: t ? t[1] : '' }) : decodeUtf8(data));
          }
          return fd;
        });
      }
    });
    prop(C.prototype, 'body', function () { const b = this._b; if (!b) return null; if (b.stream) return b.stream; if (!b.view) b.view = streamOf(bodyBytes(b)); return b.view; });
    prop(C.prototype, 'bodyUsed', function () { return this._used || !!(this._b && (this._b.view || this._b.stream) && (this._b.view || this._b.stream).locked); });
  };
  const copyBody = (self) => {
    if (self.bodyUsed) throw new TypeError(`Failed to execute 'clone' on '${self.constructor.name}': body is already used`);
    const b = self._b; if (!b) return null;
    const s = b.stream || b.view; if (!s) return { ...b };
    const [x, y] = s.tee(); self._b = { ...b, bytes: undefined, text: undefined, view: undefined, stream: x }; return { ...self._b, stream: y };
  };
  class Request {
    constructor(input, o) {
      o = o || {}; const from = input instanceof Request ? input : null;
      const pick = (k, d) => o[k] !== undefined ? o[k] : from ? from[k] : d;
      this.url = from ? from.url : absUrl(input);
      const m = String(pick('method', 'GET')); if (!TOKEN.test(m)) throw new TypeError(`Failed to construct 'Request': '${m}' is not a valid HTTP method.`);
      this.method = /^(get|head|post|put|delete|options)$/i.test(m) ? m.toUpperCase() : m;
      this.headers = new Headers(o.headers !== undefined ? o.headers : from ? from.headers : undefined);
      this.mode = pick('mode', 'cors'); this.credentials = pick('credentials', 'same-origin'); this.cache = pick('cache', 'default'); this.redirect = pick('redirect', 'follow');
      this.referrer = pick('referrer', 'about:client'); this.referrerPolicy = pick('referrerPolicy', ''); this.integrity = pick('integrity', ''); this.keepalive = !!pick('keepalive', false); this.destination = '';
      this.signal = o.signal || (from && from.signal) || signal();
      let b = null;
      if (o.body !== undefined && o.body !== null) { if (this.method === 'GET' || this.method === 'HEAD') throw new TypeError("Failed to construct 'Request': Request with GET/HEAD method cannot have body."); b = extract(o.body); }
      else if (from && o.body === undefined) { if (from._b && from.bodyUsed) throw new TypeError("Failed to construct 'Request': Cannot construct a Request with a Request object that has already been used."); b = from._b; if (b) from._used = true; }
      hide(this, '_b', b); hide(this, '_used', false);
      if (b && b.type && !this.headers.has('content-type')) this.headers.set('content-type', b.type);
    }
    clone() { const b = copyBody(this), r = new Request(this.url, { method: this.method, headers: this.headers, mode: this.mode, credentials: this.credentials, cache: this.cache, redirect: this.redirect, signal: this.signal }); r._b = b; return r; }
  }
  Body(Request); tag(Request, 'Request');
  class Response {
    constructor(body, o) {
      o = o || {}; const status = o.status === undefined ? 200 : +o.status;
      if (!(status >= 200 && status <= 599)) throw new RangeError(`Failed to construct 'Response': The status provided (${o.status}) is outside the range [200, 599].`);
      const b = extract(body); if (b && [204, 205, 304].includes(status)) throw new TypeError("Failed to construct 'Response': Response with null body status cannot have body");
      this._set(status, o.statusText === undefined ? '' : String(o.statusText), new Headers(o.headers), b, '', 'default');
      if (b && b.type && !this.headers.has('content-type')) this.headers.set('content-type', b.type);
    }
    _set(status, statusText, headers, b, url, type) { this.status = status; this.statusText = statusText; this.headers = headers; this.url = url; this.type = type; this.redirected = false; hide(this, '_b', b); hide(this, '_used', false); return this; }
    get ok() { return this.status >= 200 && this.status < 300; }
    clone() { const b = copyBody(this), r = Object.create(Response.prototype)._set(this.status, this.statusText, new Headers(this.headers), b, this.url, this.type); r.redirected = this.redirected; return r; }
    static error() { return Object.create(Response.prototype)._set(0, '', new Headers(), null, '', 'error'); }
    static json(v, o) { const r = new Response(JSON.stringify(v), o); if (!(o && o.headers && new Headers(o.headers).has('content-type'))) r.headers.set('content-type', 'application/json'); return r; }
    static redirect(u, status) { return Object.create(Response.prototype)._set(status || 302, '', new Headers({ location: absUrl(u) }), null, '', 'default'); }
  }
  Body(Response); tag(Response, 'Response');
  const STATUS = { 200: 'OK', 201: 'Created', 202: 'Accepted', 204: 'No Content', 206: 'Partial Content', 301: 'Moved Permanently', 302: 'Found', 304: 'Not Modified', 400: 'Bad Request', 401: 'Unauthorized', 403: 'Forbidden', 404: 'Not Found', 405: 'Method Not Allowed', 409: 'Conflict', 410: 'Gone', 422: 'Unprocessable Entity', 429: 'Too Many Requests', 500: 'Internal Server Error', 502: 'Bad Gateway', 503: 'Service Unavailable', 504: 'Gateway Timeout' };
  const send = g.__httpAsync; delete g.__httpAsync;
  const sendSync = g.__httpSync; delete g.__httpSync;
  const wire = (b) => !b ? null : b.text !== undefined ? b.text : b.bytes;
  const localUrl = (u) => {
    if (u.startsWith('blob:')) { const b = blobUrls.get(u.split('#')[0]); return b ? { bytes: b._u, type: b.type } : null; }
    const m = /^data:([^,]*),([\s\S]*)$/.exec(u); if (!m) return null;
    const b64 = /;\s*base64\s*$/i.test(m[1]), type = m[1].replace(/;\s*base64\s*$/i, '') || 'text/plain;charset=US-ASCII', raw = latin(utf8(m[2].split('#')[0])).replace(/%([0-9a-f]{2})/gi, (x, h) => String.fromCharCode(parseInt(h, 16)));
    return { bytes: unlatin(b64 ? g.atob(raw) : raw), type };
  };
  hide(g, '__localText', (u) => { const r = localUrl(u); return r ? new g.TextDecoder().decode(r.bytes) : null; });
  g.fetch = function fetch(input, o) {
    let req; try { req = new Request(input, o); } catch (e) { return Promise.reject(e); }
    return new Promise((ok, no) => {
      const sig = req.signal;
      if (sig.aborted) return no(sig.reason);
      let over = false;
      const stop = () => { over = true; no(sig.reason); };
      sig.addEventListener('abort', stop, { once: true });
      const done = (r) => {
        if (over) return; sig.removeEventListener('abort', stop);
        if (!r) return no(new TypeError('Failed to fetch'));
        const none = [204, 205, 304].includes(r.status) || req.method === 'HEAD', h = new Headers(); Object.assign(h._h, r.headers); delete h._h['set-cookie'];
        const url = h._h['x-nexus-url'] || req.url; delete h._h['x-nexus-url'];
        const type = h._h['x-nexus-type'] || 'basic'; delete h._h['x-nexus-type'];
        const res = Object.create(Response.prototype)._set(r.status, STATUS[r.status] || '', h, none ? null : r.bin ? { bytes: unlatin(r.text) } : { text: r.text }, type === 'opaque' ? '' : url, type);
        res.redirected = url.split('#')[0] !== req.url.split('#')[0]; ok(res);
      };
      if (/^(blob|data):/.test(req.url)) { const l = localUrl(req.url); return task(() => done(l && { status: 200, headers: l.type ? { 'content-type': l.type } : {}, bin: true, text: latin(l.bytes) })); }
      const go = (b) => send(req.method, req.url, req.headers._h, b, done, 'auto', { mode: req.mode, credentials: req.credentials });
      const b = req._b;
      if (b && (b.stream || b.view)) drain(b.stream || b.view).then(go, no); else go(wire(b));
    });
  };
  Object.assign(g, { Headers, Request, Response });

  // ---- XMLHttpRequest ----
  class XMLHttpRequestEventTarget extends ET {}
  handlers(XMLHttpRequestEventTarget.prototype, 'loadstart progress abort error load timeout loadend');
  class XMLHttpRequestUpload extends XMLHttpRequestEventTarget {}
  const textOf = (r) => r.bin ? decodeUtf8(unlatin(r.text)) : r.text;
  class XMLHttpRequest extends XMLHttpRequestEventTarget {
    constructor() { super(); hide(this, '_x', { state: 0, h: {}, async: true, type: '', run: null, r: null, mime: null }); hide(this, '_up', new XMLHttpRequestUpload()); this.timeout = 0; this.withCredentials = false; }
    get readyState() { return this._x.state; }
    get upload() { return this._up; }
    get status() { return this._x.r ? this._x.r.status : 0; }
    get statusText() { return this._x.r ? STATUS[this._x.r.status] || '' : ''; }
    get responseURL() { const x = this._x; return x.r ? (x.r.headers['x-nexus-url'] || x.url).split('#')[0] : ''; }
    get responseType() { return this._x.type; }
    set responseType(v) { if (this._x.state >= 3) throw new DOMException("Failed to set the 'responseType' property on 'XMLHttpRequest': The response type cannot be set if the object's state is LOADING or DONE.", 'InvalidStateError'); if (['', 'text', 'json', 'blob', 'arraybuffer', 'document'].includes(v)) this._x.type = v; }
    get responseText() { const x = this._x; if (x.type && x.type !== 'text') throw new DOMException("Failed to read the 'responseText' property from 'XMLHttpRequest': The value is only accessible if the object's 'responseType' is '' or 'text'", 'InvalidStateError'); return x.state >= 3 && x.r ? textOf(x.r) : ''; }
    get responseXML() { const x = this._x; if (x.state !== 4 || !x.r || (x.type && x.type !== 'document')) return null; const m = x.mime || x.r.headers['content-type'] || ''; return x.type === 'document' || /xml/.test(m) ? new g.DOMParser().parseFromString(textOf(x.r), /xml/.test(m) ? 'application/xml' : 'text/html') : null; }
    get response() {
      const x = this._x; if (!x.type || x.type === 'text') return this.responseText;
      if (x.state !== 4 || !x.r) return null;
      if ('res' in x) return x.res;
      const bytes = () => x.r.bin ? unlatin(x.r.text) : utf8(x.r.text);
      if (x.type === 'json') { try { x.res = JSON.parse(textOf(x.r)); } catch (e) { x.res = null; } }
      else x.res = x.type === 'arraybuffer' ? bytes().buffer : x.type === 'blob' ? new Blob([bytes()], { type: x.mime || x.r.headers['content-type'] || 'text/xml' }) : this.responseXML;
      return x.res;
    }
    open(method, url, async, user, pass) {
      const x = this._x; x.run = null; x.method = String(method).toUpperCase();
      try { x.url = absUrl(url); } catch (e) { throw new DOMException("Failed to execute 'open' on 'XMLHttpRequest': Invalid URL", 'SyntaxError'); }
      x.async = arguments.length < 3 || !!async; x.h = {}; x.r = null; delete x.res; this._to(1);
    }
    _to(s) { this._x.state = s; fireAt(this, 'readystatechange'); }
    setRequestHeader(k, v) { const x = this._x; if (x.state !== 1 || x.run) throw new DOMException("Failed to execute 'setRequestHeader' on 'XMLHttpRequest': The object's state must be OPENED.", 'InvalidStateError'); k = hname(k); v = String(v).trim(); x.h[k] = k in x.h ? x.h[k] + ', ' + v : v; }
    overrideMimeType(m) { this._x.mime = String(m); }
    getResponseHeader(k) { const x = this._x; if (!x.r) return null; k = String(k).toLowerCase(); const v = k.startsWith('x-nexus-') || k === 'set-cookie' ? undefined : x.r.headers[k]; return v === undefined ? null : v; }
    getAllResponseHeaders() { const x = this._x; return x.r ? Object.keys(x.r.headers).filter((k) => !k.startsWith('x-nexus-') && k !== 'set-cookie').sort().map((k) => `${k}: ${x.r.headers[k]}\r\n`).join('') : ''; }
    _end(run, r, type) {
      const x = this._x; if (x.run !== run) return; x.run = null;
      if (!r) { x.r = null; this._to(4); fireAt(this, type, g.ProgressEvent); fireAt(this, 'loadend', g.ProgressEvent); return; }
      x.r = r; const n = r.text.length, p = { lengthComputable: true, loaded: n, total: n };
      this._to(2); if (x.r !== r) return; this._to(3); if (x.r !== r) return; fireAt(this, 'progress', g.ProgressEvent, p); this._to(4); if (x.r !== r) return;
      fireAt(this, 'load', g.ProgressEvent, p); fireAt(this, 'loadend', g.ProgressEvent, p);
    }
    send(body) {
      const x = this._x; if (x.state !== 1 || x.run) throw new DOMException("Failed to execute 'send' on 'XMLHttpRequest': The object's state must be OPENED.", 'InvalidStateError');
      const run = x.run = {};
      if (isNode(body)) body = body.nodeType === 9 ? body.documentElement.outerHTML : body.outerHTML;
      const b = x.method === 'GET' || x.method === 'HEAD' ? null : extract(body);
      if (b && b.type && !('content-type' in x.h)) x.h['content-type'] = b.type;
      const how = { mode: 'cors', credentials: this.withCredentials ? 'include' : 'same-origin' };
      if (/^(blob|data):/.test(x.url)) { const l = localUrl(x.url), r = l && { status: 200, headers: l.type ? { 'content-type': l.type } : {}, bin: true, text: latin(l.bytes) }; if (x.async) task(() => this._end(run, r, 'error')); else { x.run = null; x.r = r; x.state = 4; } return; }
      if (!x.async) {
        x.r = sendSync(x.method, x.url, x.h, wire(b), how); x.run = null;
        if (!x.r) { x.state = 4; throw new DOMException(`Failed to execute 'send' on 'XMLHttpRequest': Failed to load '${x.url}'.`, 'NetworkError'); }
        this._to(4); fireAt(this, 'load', g.ProgressEvent); fireAt(this, 'loadend', g.ProgressEvent); return;
      }
      fireAt(this, 'loadstart', g.ProgressEvent);
      if (x.run !== run) return;
      if (this.timeout > 0) task(() => { this._end(run, null, 'timeout'); }, this.timeout);
      send(x.method, x.url, x.h, wire(b), (r) => { if (r && b && x.run === run) fireAt(this._up, 'load', g.ProgressEvent); this._end(run, r, 'error'); }, x.type === 'arraybuffer' || x.type === 'blob' ? true : /x-user-defined/i.test(x.mime || '') ? true : false, how);
    }
    abort() { const x = this._x, run = x.run; if (run) { this._end(run, null, 'abort'); } x.r = null; if (x.state === 4) x.state = 0; }
  }
  handlers(XMLHttpRequest.prototype, 'readystatechange'); tag(XMLHttpRequest, 'XMLHttpRequest');
  for (const [i, k] of ['UNSENT', 'OPENED', 'HEADERS_RECEIVED', 'LOADING', 'DONE'].entries()) { XMLHttpRequest[k] = i; XMLHttpRequest.prototype[k] = i; }
  Object.assign(g, { XMLHttpRequest, XMLHttpRequestUpload, XMLHttpRequestEventTarget });
  g.navigator.sendBeacon = function (u, data) { let url; try { url = absUrl(u); } catch (e) { return false; } const b = extract(data); send('POST', url, b && b.type ? { 'content-type': b.type } : {}, wire(b), () => {}, 'auto', { mode: 'no-cors', credentials: 'include' }); return true; };

  // Sockets are not spoken yet: a connection fails the way a refused one does, so pages fall back or go on without.
  class WebSocket extends ET {
    constructor(url) {
      super(); const p = parseUrl(url, baseUrl());
      if (!p || !/^(wss?|https?):$/.test(p.protocol)) throw new DOMException(`Failed to construct 'WebSocket': The URL '${url}' is invalid.`, 'SyntaxError');
      this.url = p.href.replace(/^http/, 'ws'); this.readyState = 0; this.bufferedAmount = 0; this.protocol = ''; this.extensions = ''; this.binaryType = 'blob';
      task(() => { if (this.readyState === 3) return; this.readyState = 3; fireAt(this, 'error'); fireAt(this, 'close', g.CloseEvent, { code: 1006 }); }, 50);
    }
    send() { if (this.readyState === 0) throw new DOMException("Failed to execute 'send' on 'WebSocket': Still in CONNECTING state.", 'InvalidStateError'); }
    close() { if (this.readyState >= 2) return; this.readyState = 2; task(() => { this.readyState = 3; fireAt(this, 'close', g.CloseEvent, { code: 1006 }); }); }
  }
  handlers(WebSocket.prototype, 'open message error close');
  for (const [i, k] of ['CONNECTING', 'OPEN', 'CLOSING', 'CLOSED'].entries()) { WebSocket[k] = i; WebSocket.prototype[k] = i; }
  class EventSource extends ET {
    constructor(url, o) { super(); this.url = absUrl(url); this.withCredentials = !!(o && o.withCredentials); this.readyState = 0; task(() => { if (this.readyState === 2) return; this.readyState = 2; fireAt(this, 'error'); }, 50); }
    close() { this.readyState = 2; }
  }
  handlers(EventSource.prototype, 'open message error');
  for (const [i, k] of ['CONNECTING', 'OPEN', 'CLOSED'].entries()) { EventSource[k] = i; EventSource.prototype[k] = i; }
  // No worker threads: the constructor works (pages probe for it), the worker reports that its script did not load.
  class Worker extends ET { constructor() { super(); task(() => fireAt(this, 'error', g.ErrorEvent, { message: 'Workers are not supported' })); } postMessage() {} terminate() {} }
  handlers(Worker.prototype, 'message messageerror error');
  Object.assign(g, { WebSocket, EventSource, Worker });

  // ---- nodes: interfaces, attributes, tree methods ----
  const SVGNS = 'http://www.w3.org/2000/svg', HTMLNS = 'http://www.w3.org/1999/xhtml', MATHNS = 'http://www.w3.org/1998/Math/MathML', XLINK = 'http://www.w3.org/1999/xlink';
  const isEl = (n) => n.nodeType === 1;
  const mustEl = (n) => { if (!isNode(n) || n.nodeType !== 1) throw new TypeError('Illegal invocation'); return n; };
  // The interface of every element type; a name of several types answers `instanceof` for all of them.
  const TAGS = { Anchor: 'a', Area: 'area', Audio: 'audio', BR: 'br', Base: 'base', Body: 'body', Button: 'button', Canvas: 'canvas', DList: 'dl', Data: 'data', DataList: 'datalist', Details: 'details', Dialog: 'dialog', Div: 'div', Embed: 'embed', FieldSet: 'fieldset', Form: 'form', HR: 'hr', Head: 'head', Heading: 'h1 h2 h3 h4 h5 h6', Html: 'html', IFrame: 'iframe', Image: 'img', Input: 'input', LI: 'li', Label: 'label', Legend: 'legend', Link: 'link', Map: 'map', Media: 'audio video', Menu: 'menu', Meta: 'meta', Meter: 'meter', Mod: 'ins del', OList: 'ol', Object: 'object', OptGroup: 'optgroup', Option: 'option', Output: 'output', Paragraph: 'p', Param: 'param', Picture: 'picture', Pre: 'pre', Progress: 'progress', Quote: 'q blockquote', Script: 'script', Select: 'select', Slot: 'slot', Source: 'source', Span: 'span', Style: 'style', TableCaption: 'caption', TableCell: 'td th', TableCol: 'col colgroup', Table: 'table', TableRow: 'tr', TableSection: 'thead tbody tfoot', Template: 'template', TextArea: 'textarea', Time: 'time', Title: 'title', Track: 'track', UList: 'ul', Video: 'video' };
  const byTag = Object.create(null);
  const instance = (C, test) => Object.defineProperty(C, Symbol.hasInstance, { configurable: true, value(v) {
    if (v === null || (typeof v !== 'object' && typeof v !== 'function')) return false;
    // A class of the page that extends this one asks about its own prototype; a function that only stands in for it (it
    // has the same one) asks as this one does.
    if (this !== C && !(typeof this === 'function' && this.prototype === C.prototype)) return typeof this === 'function' && !!this.prototype && Object.prototype.isPrototypeOf.call(this.prototype, v);
    return isNode(v) ? test(v) : Object.prototype.isPrototypeOf.call(C.prototype, v) && v !== C.prototype;
  } });
  const newElement = g.__newElement; delete g.__newElement;
  const HTMLElement = function HTMLElement() {
    const p = g.__pending, t = new.target;
    // The element that is being upgraded, unless its constructor makes one of another class.
    if (p && (!t || Object.getPrototypeOf(p) === t.prototype)) return p;
    const el = t && t !== HTMLElement ? newElement(t) || p : null;
    if (!el) throw new TypeError("Failed to construct 'HTMLElement': Illegal constructor");
    return el;
  };
  HTMLElement.prototype = g.HTMLElement.prototype; hide(g, 'HTMLElement', HTMLElement);
  // `Element` is an interface of its own (vmdom.js has one function for both names).
  const Element = function Element() { if (g.__pending) return g.__pending; throw new TypeError("Failed to construct 'Element': Illegal constructor"); }; Element.prototype = NP; instance(Element, isEl); hide(g, 'Element', Element);
  for (const k of Object.keys(TAGS)) {
    const name = `HTML${k}Element`, tags = TAGS[k].split(' ');
    // A class of the page may extend it (customized built-ins); alone it cannot be constructed.
    const C = { [name]: function () { if (g.__pending) return g.__pending; throw new TypeError(`Failed to construct '${name}': Illegal constructor`); } }[name];
    C.prototype = tags.length === 1 ? typeProto(tags[0]) : NP;
    if (tags.length === 1) { hide(C.prototype, 'constructor', C); tag(C, name); }
    Object.setPrototypeOf(C, HTMLElement);
    instance(C, (v) => isEl(v) && tags.includes(v.localName) && v.namespaceURI === HTMLNS);
    for (const t of tags) if (!(t in byTag) || k !== 'Media') byTag[t] = C;
    hide(g, name, C);
  }
  const plainInterface = (name, test, parent) => { const C = { [name]: function () { if (g.__pending) return g.__pending; throw new TypeError(`Failed to construct '${name}': Illegal constructor`); } }[name]; C.prototype = parent === CP ? CP : NP; if (test) instance(C, test); hide(g, name, C); return C; };
  hide(g, 'HTMLDocument', g.Document);
  plainInterface('HTMLUnknownElement', (v) => isEl(v) && v.namespaceURI === HTMLNS && !(v.localName in byTag) && !v.localName.includes('-'));
  plainInterface('SVGElement', (v) => isEl(v) && v.namespaceURI === SVGNS); plainInterface('MathMLElement', (v) => isEl(v) && v.namespaceURI === MATHNS);
  plainInterface('SVGGraphicsElement', (v) => isEl(v) && v.namespaceURI === SVGNS);
  for (const [n, t] of [['SVGSVGElement', 'svg'], ['SVGPathElement', 'path'], ['SVGUseElement', 'use'], ['SVGGElement', 'g'], ['SVGCircleElement', 'circle'], ['SVGRectElement', 'rect'], ['SVGLineElement', 'line'], ['SVGTextElement', 'text'], ['SVGImageElement', 'image']]) plainInterface(n, (v) => isEl(v) && v.localName === t && v.namespaceURI === SVGNS);
  plainInterface('DocumentType', (v) => v.nodeType === 10); plainInterface('ProcessingInstruction', (v) => v.nodeType === 7, CP); plainInterface('CDATASection', (v) => v.nodeType === 4, CP);
  instance(g.HTMLElement, (v) => isEl(v) && v.namespaceURI === HTMLNS);
  // `new Text('x')`, `new Comment('x')`, `new DocumentFragment()`.
  const maker = (name, make, test, proto) => { const C = { [name]: function (v) { return make(v === undefined ? '' : String(v)); } }[name]; C.prototype = proto; instance(C, test); hide(g, name, C); };
  maker('Text', (s) => g.document.createTextNode(s), (v) => v.nodeType === 3, CP); maker('Comment', (s) => g.document.createComment(s), (v) => v.nodeType === 8, CP);
  maker('DocumentFragment', () => g.document.createDocumentFragment(), (v) => v.nodeType === 11, NP);
  for (const C of [g.Document, g.DocumentFragment, g.Element]) Object.setPrototypeOf(C, g.Node);
  Object.setPrototypeOf(g.HTMLElement, g.Element); Object.setPrototypeOf(g.Node, ET);
  const interfaceOf = (n) => { switch (n.nodeType) { case 1: return n.namespaceURI === SVGNS ? g.SVGElement : byTag[n.localName] || (n.localName.includes('-') ? g.HTMLElement : g.HTMLUnknownElement === undefined ? g.HTMLElement : /^(abbr|address|article|aside|b|bdi|bdo|cite|code|dd|dfn|dt|em|figcaption|figure|footer|header|hgroup|i|kbd|main|mark|nav|noscript|rp|rt|ruby|s|samp|search|section|small|strong|sub|summary|sup|u|var|wbr)$/.test(n.localName) ? g.HTMLElement : g.HTMLUnknownElement); case 3: return g.Text; case 8: return g.Comment; case 9: return g.HTMLDocument; case 11: return g.DocumentFragment; } return g.Node; };
  Object.defineProperty(NP, 'constructor', { configurable: true, get() { return isNode(this) ? interfaceOf(this) : g.HTMLElement; }, set(v) { hide(this, 'constructor', v); } });
  Object.defineProperty(NP, Symbol.toStringTag, { configurable: true, get() { return isNode(this) ? interfaceOf(this).name : 'HTMLElement'; }, set(v) { hide(this, Symbol.toStringTag, v); } });

  // Namespaces: an element is what its place in the parsed tree says, or what `createElementNS` was told.
  const placeOf = g.__nodeBasics.namespace, SPACES = [HTMLNS, SVGNS, MATHNS], { rename, attrAt, having, insertPlain, removePlain, sayMark, setAttribute: setPlain, removeAttribute: removeAttr, set_innerHTML: setHtml } = g.__nodeBasics;
  prop(NP, 'namespaceURI', function () { const n = placeOf.call(this); return typeof n === 'number' ? SPACES[n] : n; });
  prop(NP, 'prefix', function () { return null; });
  prop(NP, 'localName', g.__nodeBasics.localName);
  const kindTag = Object.getOwnPropertyDescriptor(NP, 'tagName').get; prop(NP, 'nodeName', kindTag);
  prop(NP, 'tagName', function () { return this.nodeType === 1 ? kindTag.call(this) : undefined; });

  // Asked of the node's own document, which may be a frame's by now.
  { const N = g.__nodeBasics; delete g.__nodeBasics; prop(NP, 'isConnected', N.isConnected); prop(NP, 'ownerDocument', N.ownerDocument); }

  // Attributes are nodes of their own: `el.attributes` is the live view of what the element has now.
  class Attr extends ET {
    constructor(name, value, owner) { super(); hide(this, '_n', name); hide(this, '_v', value); hide(this, '_o', owner || null); }
    get name() { return this._n; } get nodeName() { return this._n; } get localName() { const i = this._n.indexOf(':'); return i < 0 ? this._n : this._n.slice(i + 1); } get prefix() { const i = this._n.indexOf(':'); return i < 0 ? null : this._n.slice(0, i); }
    get namespaceURI() { return /^xlink:/.test(this._n) ? XLINK : null; }
    get value() { const v = this._o ? this._o.getAttribute(this._n) : this._v; return v === null ? '' : v; }
    set value(v) { if (this._o) this._o.setAttribute(this._n, v); else this._v = String(v); }
    get nodeValue() { return this.value; } set nodeValue(v) { this.value = v; } get textContent() { return this.value; } set textContent(v) { this.value = v; }
    get ownerElement() { return this._o; } get ownerDocument() { return g.document; } get specified() { return true; } get nodeType() { return 2; } get isConnected() { return false; }
    cloneNode() { return new Attr(this._n, this.value); }
  }
  tag(Attr, 'Attr'); g.Attr = Attr;
  class NamedNodeMap {
    constructor(el) {
      hide(this, '_e', el);
      return new Proxy(this, {
        get: (t, k) => { if (typeof k === 'string') { const c = k.charCodeAt(0); if (c >= 48 && c <= 57 && /^\d+$/.test(k)) return t.item(+k) || undefined; if (k === 'length') return attrAt.call(t._e); } if (k in t) return Reflect.get(t, k); return typeof k === 'string' ? t.getNamedItem(k) || undefined : undefined; },
        has: (t, k) => k in t || (typeof k === 'string' && (/^\d+$/.test(k) ? +k < t.length : t._e.hasAttribute(k))),
        ownKeys: (t) => [...Array(t.length).keys()].map(String), getOwnPropertyDescriptor: (t, k) => { const v = typeof k === 'string' && /^\d+$/.test(k) ? t.item(+k) : null; return v ? { value: v, configurable: true, enumerable: true, writable: false } : undefined; }
      });
    }
    get length() { return attrAt.call(this._e); }
    item(i) { const n = attrAt.call(this._e, i); return n === undefined ? null : attrNode(this._e, n); }
    getNamedItem(n) { n = String(n); return this._e.hasAttribute(n) ? attrNode(this._e, n) : null; }
    getNamedItemNS(ns, n) { return this.getNamedItem(n); }
    setNamedItem(a) { return this._e.setAttributeNode(a); } setNamedItemNS(a) { return this._e.setAttributeNode(a); }
    removeNamedItem(n) { const a = this.getNamedItem(n); if (!a) throw new DOMException("Failed to execute 'removeNamedItem' on 'NamedNodeMap': No item with name '" + n + "' was found.", 'NotFoundError'); const v = a.value; this._e.removeAttribute(n); a._o = null; a._v = v; return a; }
  }
  hide(NamedNodeMap.prototype, Symbol.iterator, Array.prototype.values);
  tag(NamedNodeMap, 'NamedNodeMap'); g.NamedNodeMap = NamedNodeMap;
  const attrNode = (el, n) => { let m = el.__attrs; if (!m) { m = new Map(); hide(el, '__attrs', m); } let a = m.get(n); if (!a || a._o !== el) m.set(n, a = new Attr(n, '', el)); return a; };
  prop(NP, 'attributes', function () { if (this.nodeType !== 1) return undefined; let m = this.__nnm; if (!m) hide(this, '__nnm', m = new NamedNodeMap(this)); return m; });
  methods(NP, {
    getAttributeNode(n) { return this.hasAttribute(n) ? attrNode(this, String(n).toLowerCase()) : null; },
    setAttributeNode(a) { const old = this.getAttributeNode(a.name), v = a.value; let was = null; if (old && old !== a) { was = new Attr(a.name, old.value); } a._o = this; this.setAttribute(a.name, v); let m = this.__attrs; if (!m) hide(this, '__attrs', m = new Map()); m.set(a.name, a); return was; },
    removeAttributeNode(a) { const v = a.value; this.removeAttribute(a.name); a._o = null; a._v = v; return a; },
    setAttributeNS(ns, n, v) { this.setAttribute(n, v); }, getAttributeNS(ns, n) { const v = this.getAttribute(n); return v === null && ns === XLINK ? this.getAttribute('xlink:' + n) : v; },
    hasAttributeNS(ns, n) { return this.hasAttribute(n) || (ns === XLINK && this.hasAttribute('xlink:' + n)); }, removeAttributeNS(ns, n) { this.removeAttribute(n); if (ns === XLINK) this.removeAttribute('xlink:' + n); },
    getAttributeNodeNS(ns, n) { return this.getAttributeNode(n); }, setAttributeNodeNS(a) { return this.setAttributeNode(a); }
  });

  // `el.dataset`: the `data-…` attributes under their camel-case names.
  const dataName = (k) => { if (/-[a-z]/.test(k)) throw new DOMException(`Failed to set a named property on 'DOMStringMap': '${k}' is not a valid property name.`, 'SyntaxError'); return 'data-' + k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase()); };
  const dataKeys = (el) => el.getAttributeNames().filter((n) => n.startsWith('data-')).map((n) => n.slice(5).replace(/-([a-z])/g, (m, c) => c.toUpperCase()));
  const DOMStringMap = function DOMStringMap() { throw new TypeError('Illegal constructor'); }; g.DOMStringMap = DOMStringMap; tag(DOMStringMap, 'DOMStringMap');
  const dataHandler = (el) => ({
    get(t, k) { if (typeof k !== 'string') return Reflect.get(t, k); if (!/-[a-z]/.test(k)) { const v = el.getAttribute(dataName(k)); if (v !== null) return v; } return Reflect.get(t, k); },
    set(t, k, v) { el.setAttribute(dataName(String(k)), v); return true; }, has(t, k) { return typeof k === 'string' && !/-[a-z]/.test(k) && el.hasAttribute(dataName(k)) || k in t; },
    deleteProperty(t, k) { if (typeof k === 'string' && !/-[a-z]/.test(k)) el.removeAttribute(dataName(k)); return true; }, ownKeys() { return dataKeys(el); },
    defineProperty(t, k, d) { el.setAttribute(dataName(String(k)), d.value); return true; },
    getOwnPropertyDescriptor(t, k) { const v = typeof k === 'string' && !/-[a-z]/.test(k) ? el.getAttribute(dataName(k)) : null; return v === null ? undefined : { value: v, writable: true, enumerable: true, configurable: true }; }
  });
  prop(NP, 'dataset', function () { if (this.nodeType !== 1) return undefined; let d = this.__ds; if (!d) hide(this, '__ds', d = new Proxy(Object.create(DOMStringMap.prototype), dataHandler(this))); return d; });

  // Properties that show an attribute.
  const text = (name, attr, tags) => { const get = function () { const v = this.getAttribute(attr); return v === null ? '' : v; }, set = function (v) { this.setAttribute(attr, v); }; tags ? only(name, tags, get, set) : prop(NP, name, get, set); };
  const bool = (name, attr, tags) => { const get = function () { return this.hasAttribute(attr); }, set = function (v) { if (v) this.setAttribute(attr, ''); else this.removeAttribute(attr); }; tags ? only(name, tags, get, set) : prop(NP, name, get, set); };
  const num = (name, attr, tags, dflt) => { const get = function () { const v = parseInt(this.getAttribute(attr), 10); return v === v ? v : typeof dflt === 'function' ? dflt.call(this) : dflt; }, set = function (v) { this.setAttribute(attr, String(Math.trunc(+v) || 0)); }; tags ? only(name, tags, get, set) : prop(NP, name, get, set); };
  const urlAttr = (name, attr, tags) => only(name, tags, function () { const v = this.getAttribute(attr); if (v === null) return ''; const p = parseUrl(v.trim(), baseUrl()); return p ? p.href : v; }, function (v) { this.setAttribute(attr, v); });
  // One of a few words; anything else reads as the default.
  const word = (name, attr, tags, words, dflt) => { const get = function () { const v = (this.getAttribute(attr) || '').toLowerCase(); return words.split(' ').includes(v) ? v : dflt; }, set = function (v) { this.setAttribute(attr, v); }; tags ? only(name, tags, get, set) : prop(NP, name, get, set); };
  for (const [n, a] of [['title', 'title'], ['lang', 'lang'], ['accessKey', 'accesskey'], ['slot', 'slot'], ['nonce', 'nonce'], ['enterKeyHint', 'enterkeyhint'], ['inputMode', 'inputmode']]) text(n, a);
  word('dir', 'dir', null, 'ltr rtl auto', '');
  num('tabIndex', 'tabindex', null, function () { return this.nodeType === 1 && (/^(input|select|textarea|button|iframe|summary)$/.test(this.localName) || (/^(a|area)$/.test(this.localName) && this.hasAttribute('href'))) ? 0 : -1; });
  prop(NP, 'draggable', function () { const v = this.getAttribute('draggable'); return v === 'true' || (v === null && (this.localName === 'img' || (this.localName === 'a' && this.hasAttribute('href')))); }, function (v) { this.setAttribute('draggable', !!v); });
  prop(NP, 'spellcheck', function () { return this.getAttribute('spellcheck') !== 'false'; }, function (v) { this.setAttribute('spellcheck', !!v); });
  prop(NP, 'translate', function () { return this.getAttribute('translate') !== 'no'; }, function (v) { this.setAttribute('translate', v ? 'yes' : 'no'); });
  prop(NP, 'contentEditable', function () { const v = this.getAttribute('contenteditable'); return v === null ? 'inherit' : v === '' ? 'true' : v; }, function (v) { if (v === 'inherit') this.removeAttribute('contenteditable'); else this.setAttribute('contenteditable', v); });
  prop(NP, 'isContentEditable', function () { for (let n = this; n && n.nodeType === 1; n = n.parentNode) { const v = n.getAttribute('contenteditable'); if (v !== null) return v !== 'false'; } return false; });
  bool('inert', 'inert');
  // ARIA and `role`: null without the attribute.
  for (const k of ['role', ...'Atomic AutoComplete Busy Checked ColCount ColIndex ColSpan Current Description Disabled Expanded HasPopup Hidden Invalid KeyShortcuts Label Level Live Modal MultiLine MultiSelectable Orientation Placeholder PosInSet Pressed ReadOnly Required RoleDescription RowCount RowIndex RowSpan Selected SetSize Sort ValueMax ValueMin ValueNow ValueText'.split(' ').map((k) => 'aria' + k)]) {
    const a = k === 'role' ? k : 'aria-' + k.slice(4).toLowerCase();
    prop(NP, k, function () { return this.nodeType === 1 ? this.getAttribute(a) : undefined; }, function (v) { if (v === null || v === undefined) this.removeAttribute(a); else this.setAttribute(a, v); });
  }
  text('alt', 'alt', 'img input area'); text('srcset', 'srcset', 'img source'); text('sizes', 'sizes', 'img source link'); text('useMap', 'usemap', 'img'); word('decoding', 'decoding', 'img', 'sync async', 'auto'); word('loading', 'loading', 'img iframe', 'lazy eager', 'eager'); word('fetchPriority', 'fetchpriority', 'img link script', 'high low', 'auto');
  text('media', 'media', 'link source style meta'); text('rel', 'rel', 'a area link form'); text('target', 'target', 'a area base form link'); text('download', 'download', 'a area'); text('hreflang', 'hreflang', 'a area link'); text('ping', 'ping', 'a area'); text('referrerPolicy', 'referrerpolicy', 'a area img iframe link script'); text('as', 'as', 'link'); text('integrity', 'integrity', 'link script'); text('charset', 'charset', 'script'); text('event', 'event', 'script'); text('httpEquiv', 'http-equiv', 'meta'); text('property', 'property', 'meta'); text('htmlFor', 'for', 'label output script');
  bool('defer', 'defer', 'script'); bool('noModule', 'nomodule', 'script'); bool('allowFullscreen', 'allowfullscreen', 'iframe'); bool('isMap', 'ismap', 'img'); bool('reversed', 'reversed', 'ol');
  // A script a page makes is asynchronous until it says otherwise.
  only('async', 'script', function () { return this.__async === undefined ? this.hasAttribute('async') || !!this.__made : this.__async; }, function (v) { hide(this, '__async', !!v); if (v) this.setAttribute('async', ''); else this.removeAttribute('async'); });
  only('crossOrigin', 'img script link', function () { const v = this.getAttribute('crossorigin'); return v === null ? null : v === 'use-credentials' ? v : 'anonymous'; }, function (v) { if (v === null || v === undefined) this.removeAttribute('crossorigin'); else this.setAttribute('crossorigin', v); });
  text('placeholder', 'placeholder', 'input textarea'); text('pattern', 'pattern', 'input'); text('min', 'min', 'input meter'); text('max', 'max', 'input'); text('step', 'step', 'input'); text('accept', 'accept', 'input'); text('autocomplete', 'autocomplete', 'input textarea select form'); text('dirName', 'dirname', 'input textarea'); text('wrap', 'wrap', 'textarea');
  num('maxLength', 'maxlength', 'input textarea', -1); num('minLength', 'minlength', 'input textarea', -1); num('size', 'size', 'input', 20); num('size', 'size', 'select', 0); num('rows', 'rows', 'textarea', 2); num('cols', 'cols', 'textarea', 20); num('start', 'start', 'ol', 1); num('colSpan', 'colspan', 'td th', 1); num('rowSpan', 'rowspan', 'td th', 1); num('span', 'span', 'col colgroup', 1);
  text('formAction', 'formaction', 'input button'); text('formMethod', 'formmethod', 'input button'); text('formTarget', 'formtarget', 'input button'); text('formEnctype', 'formenctype', 'input button');
  word('enctype', 'enctype', 'form', 'multipart/form-data text/plain', 'application/x-www-form-urlencoded'); word('encoding', 'enctype', 'form', 'multipart/form-data text/plain', 'application/x-www-form-urlencoded'); text('acceptCharset', 'accept-charset', 'form');
  text('dateTime', 'datetime', 'time ins del'); text('cite', 'cite', 'q blockquote ins del'); text('scope', 'scope', 'th'); text('headers', 'headers', 'td th'); text('label', 'label', 'option optgroup track'); text('kind', 'kind', 'track'); text('srclang', 'srclang', 'track'); bool('default', 'default', 'track');
  text('allow', 'allow', 'iframe'); text('srcdoc', 'srcdoc', 'iframe'); text('frameBorder', 'frameborder', 'iframe'); text('scrolling', 'scrolling', 'iframe'); text('width', 'width', 'iframe td th table object embed'); text('height', 'height', 'iframe td th object embed'); text('align', 'align', 'div p table td th tr img iframe'); text('border', 'border', 'table img'); text('bgColor', 'bgcolor', 'body table td th tr');
  urlAttr('action', 'action', 'x-none'); urlAttr('data', 'data', 'object');
  word('kind', 'kind', 'track', 'captions descriptions chapters metadata', 'subtitles');
  // An input's type is one the browser knows; a button submits unless told otherwise.
  const TYPES = 'hidden text search tel url email password date month week time datetime-local number range color checkbox radio file submit image reset button';
  word('type', 'type', 'input', TYPES, 'text'); word('type', 'type', 'button', 'submit reset button', 'submit');
  only('type', 'select', function () { return this.multiple ? 'select-multiple' : 'select-one'; }); only('type', 'textarea', () => 'textarea'); only('type', 'fieldset', () => 'fieldset'); only('type', 'output', () => 'output');
  // Pictures: the size laid out, else the attribute.
  for (const [k, side] of [['width', 'width'], ['height', 'height']]) {
    only(k, 'img', function () { const r = this.isConnected ? this.getBoundingClientRect()[side] : 0; return Math.round(r) || parseInt(this.getAttribute(k), 10) || (this.isConnected ? 0 : side === 'width' ? this.naturalWidth : this.naturalHeight) || 0; }, function (v) { this.setAttribute(k, v); });
    num(k, k, 'canvas', k === 'width' ? 300 : 150); num(k, k, 'video source', 0);
  }
  only('decode', 'img', function () { return () => imageReady(this); }); // a method, see below
  const imageReady = (el) => new Promise((ok, no) => { if (el.complete) return el.__imgOk === false ? no(new DOMException('The source image cannot be decoded.', 'EncodingError')) : ok(); el.addEventListener('load', () => ok(), { once: true }); el.addEventListener('error', () => no(new DOMException('The source image cannot be decoded.', 'EncodingError')), { once: true }); });
  // Token lists of other attributes than `class`.
  const tokens = (el, attr) => {
    const cur = () => { const v = el.getAttribute(attr); return v ? [...new Set(v.split(/[\t\n\f\r ]+/).filter(Boolean))] : []; }, set = (a) => el.setAttribute(attr, a.join(' '));
    const o = { add(...t) { set([...new Set([...cur(), ...t.map(String)])]); }, remove(...t) { set(cur().filter((x) => !t.map(String).includes(x))); }, contains: (t) => cur().includes(String(t)), toggle(t, f) { const has = cur().includes(t), want = f === undefined ? !has : !!f; if (want !== has) want ? o.add(t) : o.remove(t); return want; }, replace(a, b) { const l = cur(), i = l.indexOf(a); if (i < 0) return false; l[i] = b; set([...new Set(l)]); return true; }, item: (i) => cur()[i] || null, supports: (t) => attr !== 'rel' || /^(stylesheet|preload|modulepreload|prefetch|preconnect|dns-prefetch|icon|manifest|noopener|noreferrer|opener)$/i.test(t), forEach: (f, s) => cur().forEach(f, s), get length() { return cur().length; }, get value() { return el.getAttribute(attr) || ''; }, set value(v) { el.setAttribute(attr, v); }, toString: () => el.getAttribute(attr) || '', [Symbol.iterator]: () => cur()[Symbol.iterator]() };
    return o;
  };
  only('relList', 'a area link form', function () { let t = this.__rl; if (!t) hide(this, '__rl', t = tokens(this, 'rel')); return t; }, function (v) { this.setAttribute('rel', v); });
  only('sandbox', 'iframe', function () { let t = this.__sbx; if (!t) hide(this, '__sbx', t = tokens(this, 'sandbox')); return t; }, function (v) { this.setAttribute('sandbox', v); });
  prop(NP, 'part', function () { let t = this.__pt; if (!t) hide(this, '__pt', t = tokens(this, 'part')); return t; }, function (v) { this.setAttribute('part', v); });
  // `el.classList = 'a b'` writes the attribute.
  // What a page defines over `className` on an element of its own is not the class list's business.
  const { get: classOf, set: setClass } = Object.getOwnPropertyDescriptor(NP, 'className');
  let listing = false;
  class DOMTokenList {
    #el; #text = ''; #all = [];
    constructor(el) { if (!listing) throw new TypeError('Illegal constructor'); this.#el = el; }
    // The names as the attribute has them now, each once; read again only when it says something else.
    #now() {
      const s = classOf.call(this.#el);
      if (s !== this.#text) { this.#all = [...new Set(s.split(/[\t\n\f\r ]+/))].filter((x) => x); this.#text = s; }
      return this.#all;
    }
    #set(all) { const s = all.join(' '); if (s || this.#el.hasAttribute('class')) { setClass.call(this.#el, s); this.#text = s; this.#all = all; } }
    #check(what, t) {
      t = String(t);
      if (t === '') throw new DOMException(`Failed to execute '${what}' on 'DOMTokenList': The token provided must not be empty.`, 'SyntaxError');
      if (/[\t\n\f\r ]/.test(t)) throw new DOMException(`Failed to execute '${what}' on 'DOMTokenList': The token provided ('${t}') contains HTML space characters, which are not valid in tokens.`, 'InvalidCharacterError');
      return t;
    }
    get length() { return this.#now().length; }
    get value() { return classOf.call(this.#el); }
    set value(v) { setClass.call(this.#el, v); }
    item(i) { const v = this.#now()[i >>> 0]; return v === undefined ? null : v; }
    contains(t) { return this.#now().includes(String(t)); }
    add(...t) { for (let i = 0; i < t.length; i++) t[i] = this.#check('add', t[i]); const all = this.#now().slice(); for (const x of t) if (!all.includes(x)) all.push(x); this.#set(all); }
    remove(...t) { for (let i = 0; i < t.length; i++) t[i] = this.#check('remove', t[i]); this.#set(this.#now().filter((x) => !t.includes(x))); }
    toggle(t, force) {
      t = this.#check('toggle', t); const all = this.#now(), has = all.includes(t);
      if (has) { if (force) return true; this.#set(all.filter((x) => x !== t)); return false; }
      if (force !== undefined && !force) return false;
      this.#set([...all, t]); return true;
    }
    replace(a, b) { a = this.#check('replace', a); b = this.#check('replace', b); const all = this.#now(); if (!all.includes(a)) return false; this.#set([...new Set(all.map((x) => x === a ? b : x))]); return true; }
    supports() { return true; }
    forEach(f, self) { this.#now().slice().forEach((x, i) => f.call(self, x, i, this)); }
    keys() { return this.#now().slice().keys(); }
    values() { return this.#now().slice().values(); }
    entries() { return this.#now().slice().entries(); }
    toString() { return classOf.call(this.#el); }
  }
  hide(DOMTokenList.prototype, Symbol.iterator, DOMTokenList.prototype.values); tag(DOMTokenList, 'DOMTokenList'); hide(g, 'DOMTokenList', DOMTokenList);
  // `classList[0]`: only what nothing else on the way up answers gets here.
  const nth = (k) => typeof k === 'string' && k.charCodeAt(0) - 48 >>> 0 < 10 && /^(0|[1-9]\d*)$/.test(k);
  Object.setPrototypeOf(DOMTokenList.prototype, new Proxy(Object.create(Object.prototype), {
    get(t, k, r) { if (nth(k)) { const v = r.item(+k); return v === null ? undefined : v; } return Reflect.get(t, k, r); }
  }));
  const listFor = (el) => { if (el.nodeType !== 1) return undefined; listing = true; try { const l = new DOMTokenList(el); if (el.__cl === null) el.__cl = l; else hide(el, '__cl', l); return l; } finally { listing = false; } };
  Object.defineProperty(NP, 'classList', { configurable: true, enumerable: true, get() { return this.__cl || listFor(this); }, set(v) { setClass.call(this, v); } });

  // An address in pieces, on links.
  for (const k of ['protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'])
    only(k, 'a area', function () { const p = this.hasAttribute('href') && parseUrl(this.getAttribute('href').trim(), baseUrl()); return p ? p[k] : k === 'protocol' ? ':' : ''; }, function (v) { const p = urlSet(this.href, k, String(v)); if (p) this.setAttribute('href', p.href); });
  only('origin', 'a area', function () { const p = parseUrl(this.href); return p ? p.origin : ''; });
  only('toString', 'a area', function () { return () => this.href; });

  // Collections: arrays or live lists (the host makes them) with the methods of `NodeList` and `HTMLCollection` on a
  // prototype of theirs. An array has its own `length`. They are no `Array` for pages (`instanceof`); what reads one is
  // there all the same, for our own scripts.
  const LP = {}, listLength = g.__listLength; delete g.__listLength;
  Object.defineProperty(LP, 'length', { configurable: true, enumerable: true, get() { return listLength.call(this); }, set() {} });
  for (const k of ['at', 'concat', 'every', 'filter', 'find', 'findIndex', 'findLast', 'flatMap', 'forEach', 'includes', 'indexOf', 'join', 'lastIndexOf', 'map', 'reduce', 'slice', 'some', 'entries', 'keys', 'values', Symbol.iterator]) hide(LP, k, Array.prototype[k]);
  methods(LP, { item(i) { const v = this[i >>> 0]; return v === undefined ? null : v; }, namedItem(n) { n = String(n); if (n) for (const e of this) if (e.nodeType === 1 && (e.id === n || e.getAttribute('name') === n)) return e; return null; } });
  if (g.__listProto) { g.__listProto(LP); delete g.__listProto; }
  const asList = (a) => Object.setPrototypeOf(a, LP);
  for (const name of ['NodeList', 'HTMLCollection', 'RadioNodeList', 'HTMLOptionsCollection', 'HTMLFormControlsCollection']) {
    const C = { [name]: function () { throw new TypeError('Illegal constructor'); } }[name];
    C.prototype = LP; Object.defineProperty(C, Symbol.hasInstance, { configurable: true, value: (v) => v !== null && typeof v === 'object' && Object.getPrototypeOf(v) === LP }); hide(g, name, C);
  }
  tag({ prototype: LP }, 'NodeList');

  // `document.body` and the like are on the prototype all nodes share here. An element of the page that keeps something
  // of its own under such a name gets a property, as it would in a browser.
  for (const k of ['body', 'head', 'documentElement']) {
    const { get, set } = Object.getOwnPropertyDescriptor(NP, k);
    prop(NP, k, function () { return isNode(this) && this.nodeType === 9 ? get.call(this) : undefined; }, function (v) { if (isNode(this) && this.nodeType === 9) { if (set) set.call(this, v); } else Object.defineProperty(this, k, { value: v, configurable: true, enumerable: true, writable: true }); });
  }

  // ---- tree methods ----
  const inserted = (nodes) => { if (nodes.length === 1) return toNode(nodes[0]); const f = g.document.createDocumentFragment(); for (const n of nodes) f.appendChild(toNode(n)); return f; };
  const nativeInsert = NP.insertBefore, nativeAppend = NP.appendChild, nativeReplace = NP.replaceChild, nativeRemove = NP.removeChild;
  const check = (parent, node, what) => {
    if (!isNode(node)) throw new TypeError(`Failed to execute '${what}' on 'Node': parameter 1 is not of type 'Node'.`);
    if (parent.nodeType === 3 || parent.nodeType === 8) throw new DOMException(`Failed to execute '${what}' on 'Node': This node type does not support this method.`, 'HierarchyRequestError');
    if (node === parent || (node.firstChild && node.contains(parent))) throw new DOMException(`Failed to execute '${what}' on 'Node': The new child element contains the parent.`, 'HierarchyRequestError');
  };
  methods(NP, {
    appendChild(n) { check(this, n, 'appendChild'); return nativeAppend.call(this, n); },
    insertBefore(n, ref) {
      check(this, n, 'insertBefore');
      if (ref === null || ref === undefined) return nativeAppend.call(this, n);
      if (!isNode(ref) || ref.parentNode !== this) throw new DOMException("Failed to execute 'insertBefore' on 'Node': The node before which the new node is to be inserted is not a child of this node.", 'NotFoundError');
      if (ref === n) return n;
      return nativeInsert.call(this, n, ref);
    },
    replaceChild(n, old) { check(this, n, 'replaceChild'); if (!isNode(old) || old.parentNode !== this) throw new DOMException("Failed to execute 'replaceChild' on 'Node': The node to be replaced is not a child of this node.", 'NotFoundError'); return n === old ? old : nativeReplace.call(this, n, old); },
    removeChild(n) { if (!isNode(n)) throw new TypeError("Failed to execute 'removeChild' on 'Node': parameter 1 is not of type 'Node'."); if (n.parentNode !== this) throw new DOMException("Failed to execute 'removeChild' on 'Node': The node to be removed is not a child of this node.", 'NotFoundError'); return nativeRemove.call(this, n); },
    append(...n) { if (n.length) this.appendChild(inserted(n)); },
    prepend(...n) { if (n.length) this.insertBefore(inserted(n), this.firstChild); },
    before(...n) { const p = this.parentNode; if (!p || !n.length) return; let ref = this.previousSibling; while (ref && n.includes(ref)) ref = ref.previousSibling; const f = inserted(n); p.insertBefore(f, ref ? ref.nextSibling : p.firstChild); },
    after(...n) { const p = this.parentNode; if (!p || !n.length) return; let ref = this.nextSibling; while (ref && n.includes(ref)) ref = ref.nextSibling; p.insertBefore(inserted(n), ref); },
    replaceWith(...n) { const p = this.parentNode; if (!p) return; let ref = this.nextSibling; while (ref && n.includes(ref)) ref = ref.nextSibling; const f = n.length ? inserted(n) : null; if (this.parentNode === p) p.removeChild(this); if (f) p.insertBefore(f, ref); },
    replaceChildren(...n) { const f = n.length ? inserted(n) : null; while (this.firstChild) this.removeChild(this.firstChild); if (f) this.appendChild(f); },
    insertAdjacentElement(pos, el) { return adjacent(this, pos, el); },
    insertAdjacentText(pos, t) { adjacent(this, pos, g.document.createTextNode(String(t))); },
    insertAdjacentHTML(pos, html) {
      const p = String(pos).toLowerCase(), around = p === 'beforebegin' || p === 'afterend';
      if (around && (!this.parentNode || this.parentNode.nodeType === 9)) throw new DOMException("Failed to execute 'insertAdjacentHTML' on 'Element': The element has no parent.", 'NoModificationAllowedError');
      adjacent(this, pos, parseIn(around ? this.parentNode : this, html));
    },
    webkitMatchesSelector(s) { return this.matches(s); },
    getRootNode(o) { let n = this; for (;;) { n = n.__root; if (o && o.composed && n.host) n = n.host; else return n; } },
    normalize() { for (let c = this.firstChild; c;) { const next = c.nextSibling; if (c.nodeType === 3) { if (!c.nodeValue) this.removeChild(c); else if (next && next.nodeType === 3) { c.nodeValue += next.nodeValue; this.removeChild(next); continue; } } else c.normalize(); c = next; } },
    isEqualNode(o) {
      if (!o || this.nodeType !== o.nodeType) return false; if (this === o) return true;
      if (this.nodeType === 3 || this.nodeType === 8) return this.nodeValue === o.nodeValue;
      if (this.nodeType === 1) { if (this.localName !== o.localName) return false; const a = this.getAttributeNames(); if (a.length !== o.getAttributeNames().length || a.some((n) => this.getAttribute(n) !== o.getAttribute(n))) return false; }
      const x = this.childNodes, y = o.childNodes; return x.length === y.length && x.every((c, i) => c.isEqualNode(y[i]));
    },
    compareDocumentPosition(o) {
      if (this === o) return 0;
      const path = (n) => { const p = []; for (; n; n = n.parentNode) p.unshift(n); return p; }, a = path(this), b = path(o);
      if (a[0] !== b[0]) return 1 | 32 | 2;
      let i = 0; while (a[i] && a[i] === b[i]) i++;
      if (!a[i]) return 16 | 4; if (!b[i]) return 8 | 2;
      for (let n = a[i]; n; n = n.nextSibling) if (n === b[i]) return 4;
      return 2;
    },
    getElementsByTagNameNS(ns, n) { return this.getElementsByTagName(n); },
    checkVisibility() { return this.isConnected && !!g.__rect(this) && g.getComputedStyle(this).visibility !== 'hidden'; },
    getAnimations() { return (this.__anims || []).slice(); },
    setHTMLUnsafe(h) { this.innerHTML = h; }, getHTML() { return this.innerHTML; },
    requestPointerLock() {}, attachInternals() { return internals(this); },
    showPopover() { popover(this, true); }, hidePopover() { popover(this, false); }, togglePopover(f) { const want = f === undefined ? !this.__pop : !!(typeof f === 'object' ? f.force : f); popover(this, want); return want; }
  });
  for (const [k, v] of Object.entries({ DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16, DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32 })) { g.Node[k] = v; NP[k] = v; }
  const adjacent = (el, pos, node) => {
    switch (String(pos).toLowerCase()) {
      case 'beforebegin': if (!el.parentNode) return null; el.parentNode.insertBefore(node, el); break;
      case 'afterbegin': el.insertBefore(node, el.firstChild); break;
      case 'beforeend': el.appendChild(node); break;
      case 'afterend': if (!el.parentNode) return null; el.parentNode.insertBefore(node, el.nextSibling); break;
      default: throw new DOMException(`Failed to execute 'insertAdjacent' on 'Element': The value provided ('${pos}') is not one of 'beforeBegin', 'afterBegin', 'beforeEnd', or 'afterEnd'.`, 'SyntaxError');
    }
    return node;
  };
  // HTML parsed as the content of `context`, in a fragment. Scripts from a string never run.
  const parseIn = (context, html) => {
    const holder = g.document.createElement(context.nodeType === 1 && context.localName !== 'template' && !context.localName.includes('-') ? context.localName : 'div'), f = g.document.createDocumentFragment();
    holder.innerHTML = String(html);
    for (const s of holder.querySelectorAll('script')) hide(s, '__ran', true);
    while (holder.firstChild) f.appendChild(holder.firstChild);
    return f;
  };
  const inner = Object.getOwnPropertyDescriptor(NP, 'innerHTML'), watches = g.__watches || (() => true), htmlCame = g.__htmlCame; delete g.__watches; delete g.__htmlCame;
  prop(NP, 'innerHTML', inner.get, function (v) {
    v = v === null ? '' : String(v);
    if (!watches()) {
      const made = setHtml.call(this, v);
      if (made & 2) htmlCame(this);
      if (made & 1) for (const s of (this.localName === 'template' ? this.content : this).querySelectorAll('script')) hide(s, '__ran', true);
      return;
    }
    inner.set.call(this, v);
    if (v.includes('<script') || v.includes('<SCRIPT')) for (const s of (this.localName === 'template' ? this.content : this).querySelectorAll('script')) hide(s, '__ran', true);
  });
  const outer = Object.getOwnPropertyDescriptor(NP, 'outerHTML');
  prop(NP, 'outerHTML', outer.get, function (v) { const p = this.parentNode; if (!p) return; p.replaceChild(parseIn(p, v), this); });
  const tc = Object.getOwnPropertyDescriptor(NP, 'textContent');
  prop(NP, 'textContent', function () { return this.nodeType === 9 ? null : tc.get.call(this); }, function (v) { if (this.nodeType !== 9) tc.set.call(this, v === null || v === undefined ? '' : String(v)); });
  const nv = Object.getOwnPropertyDescriptor(NP, 'nodeValue');
  prop(NP, 'nodeValue', function () { return this.nodeType === 3 || this.nodeType === 8 ? nv.get.call(this) : null; }, function (v) { if (this.nodeType === 3 || this.nodeType === 8) nv.set.call(this, v === null || v === undefined ? '' : String(v)); });
  // `innerText`: what a reader sees, with line breaks where blocks and `<br>` make them.
  const BLOCK = /^(address|article|aside|blockquote|body|center|dd|details|dialog|div|dl|dt|fieldset|figcaption|figure|footer|form|h[1-6]|header|hr|li|main|nav|ol|p|pre|section|table|tbody|tfoot|thead|tr|ul)$/;
  const seenText = (el) => {
    let out = '', gap = 0;
    const br = (n) => { if (out) gap = Math.max(gap, n); };
    const walk = (n, pre) => {
      for (let c = n.firstChild; c; c = c.nextSibling) {
        if (c.nodeType === 3) { let t = c.nodeValue; if (!pre) t = t.replace(/[ \t\n\r\f]+/g, ' '); if (!pre && (!out || gap || /[ \n\t]$/.test(out))) t = t.replace(/^ /, ''); if (!t) continue; if (gap) { out = out.replace(/ $/, '') + '\n'.repeat(gap); gap = 0; } out += t; continue; }
        if (c.nodeType !== 1) continue;
        const t = c.localName; if (/^(script|style|noscript|template|head|title)$/.test(t)) continue;
        if (t === 'br') { out = out.replace(/ $/, '') + '\n'; continue; }
        const st = g.__computedAll ? g.getComputedStyle(c) : null, d = st && st.display;
        if (d === 'none' || (st && st.visibility === 'hidden')) continue;
        const block = BLOCK.test(t) ? !(d && /^inline/.test(d)) : !!d && /^(block|flex|grid|table|list-item|flow-root)/.test(d) && !!g.__rect(c), n = t === 'p' ? 2 : 1;
        if (block) br(n); walk(c, pre || t === 'pre' || t === 'textarea'); if (block) br(n);
        if ((t === 'td' || t === 'th') && c.nextElementSibling) out += '\t';
      }
    };
    walk(el, el.localName === 'pre'); return out.replace(/ $/, '');
  };
  const setText = function (v) { const lines = String(v === null ? '' : v).split(/\r\n?|\n/); if (lines.length === 1) { this.textContent = lines[0]; return; } const f = []; lines.forEach((l, i) => { if (i) f.push(g.document.createElement('br')); if (l) f.push(l); }); this.replaceChildren(...f); };
  // An element that is not drawn answers with its `textContent`, by the standard.
  prop(NP, 'innerText', function () { return this.nodeType !== 1 ? undefined : g.__rect(this) ? seenText(this) : this.textContent; }, setText);
  prop(NP, 'outerText', function () { return this.innerText; }, function (v) { this.replaceWith(String(v)); });
  prop(NP, 'offsetParent', function () {
    if (this.nodeType !== 1 || !g.__rect(this) || /^(body|html)$/.test(this.localName)) return null;
    if (g.getComputedStyle(this).position === 'fixed') return null;
    for (let n = this.parentNode; n && n.nodeType === 1; n = n.parentNode) if (n.localName === 'body' || g.getComputedStyle(n).position !== 'static' || /^(td|th|table)$/.test(n.localName)) return n;
    return null;
  });
  const top = Object.getOwnPropertyDescriptor(NP, 'offsetTop').get, left = Object.getOwnPropertyDescriptor(NP, 'offsetLeft').get;
  prop(NP, 'offsetTop', function () { const p = this.offsetParent; return p && p.localName !== 'body' ? Math.round(this.getBoundingClientRect().top - p.getBoundingClientRect().top) : top.call(this); });
  prop(NP, 'offsetLeft', function () { const p = this.offsetParent; return p && p.localName !== 'body' ? Math.round(this.getBoundingClientRect().left - p.getBoundingClientRect().left) : left.call(this); });

  // Text nodes.
  const inRange = (n, at) => { if (at > n.data.length) throw new DOMException('The offset is larger than the length of the node.', 'IndexSizeError'); };
  prop(CP, 'length', function () { return this.data.length; });
  methods(CP, { substringData(a, n) { inRange(this, a); return this.data.substr(a, n); }, appendData(s) { this.data += s; }, insertData(a, s) { this.replaceData(a, 0, s); }, deleteData(a, n) { this.replaceData(a, n, ''); }, replaceData(a, n, s) { inRange(this, a); const d = this.data; this.data = d.slice(0, a) + s + d.slice(a + n); },
    splitText(at) { inRange(this, at); const rest = g.document.createTextNode(this.data.slice(at)); this.data = this.data.slice(0, at); if (this.parentNode) this.parentNode.insertBefore(rest, this.nextSibling); return rest; } });
  prop(CP, 'wholeText', function () { let a = this, s = ''; while (a.previousSibling && a.previousSibling.nodeType === 3) a = a.previousSibling; for (; a && a.nodeType === 3; a = a.nextSibling) s += a.data; return s; });

  // ---- forms ----
  const LISTED = 'button,fieldset,input,object,output,select,textarea';
  only('elements', 'form', function () {
    const own = [...this.querySelectorAll(LISTED)].filter((e) => e.form === this), id = this.getAttribute('id');
    if (id) for (const e of g.document.querySelectorAll(`[form="${g.CSS.escape(id)}"]`)) if (!own.includes(e) && e.matches(LISTED)) own.push(e);
    const l = asList(own.filter((e) => !(e.localName === 'input' && (e.getAttribute('type') || '').toLowerCase() === 'image')));
    for (const e of l) for (const k of [e.id, e.getAttribute('name')]) if (k && !(k in l)) hide(l, k, e);
    return l;
  });
  only('elements', 'fieldset', function () { return asList([...this.querySelectorAll(LISTED)]); });
  only('length', 'form', function () { return this.elements.length; });
  only('length', 'select', function () { return this.options.length; });
  only('form', 'button fieldset input label object output select textarea option legend', function () {
    const id = this.getAttribute('form'); if (id !== null && this.localName !== 'label') { const f = g.document.getElementById(id); return f && f.localName === 'form' ? f : null; }
    if (this.localName === 'label') { const c = this.control; return c ? c.form : null; }
    return this.parentNode && this.parentNode.nodeType === 1 ? this.parentNode.closest('form') : null;
  });
  // `form.q` and `form.elements.q`: controls by name.
  const FP = typeProto('form');
  only('reset', 'form', () => function () {
    if (!fireAt(this, 'reset', null, { bubbles: true, cancelable: true })) return;
    for (const e of this.elements) { if (e.__dv !== undefined) e.value = e.__dv; if (e.__dc !== undefined) e.checked = e.__dc; }
  });
  only('control', 'label', function () { const f = this.getAttribute('for'); if (f !== null) return g.document.getElementById(f); return this.querySelector('button,input:not([type=hidden]),meter,output,progress,select,textarea'); });
  only('labels', 'button input meter output progress select textarea', function () { const l = [...g.document.getElementsByTagName('label')].filter((x) => x.control === this); return asList(l); });
  only('add', 'select', () => function (o, before) { const ref = typeof before === 'number' ? this.options[before] : before; if (ref && ref.parentNode) ref.parentNode.insertBefore(o, ref); else this.appendChild(o); });
  const selOptions = Object.getOwnPropertyDescriptor(typeProto('select'), 'options').get;
  only('options', 'select', function () { const l = asList(selOptions.call(this)), sel = this; hide(l, 'add', (o, b) => sel.add(o, b)); hide(l, 'remove', (i) => { const o = l[i]; if (o) o.remove(); }); prop(l, 'selectedIndex', () => sel.selectedIndex, (v) => { sel.selectedIndex = v; }); return l; });
  only('item', 'select', () => function (i) { return this.options[i] || null; });
  only('index', 'option', function () { const s = this.closest('select'); return s ? [...s.options].indexOf(this) : 0; });
  only('list', 'input', function () { const id = this.getAttribute('list'); return id ? g.document.getElementById(id) : null; });
  only('files', 'input', function () { return (this.getAttribute('type') || '').toLowerCase() === 'file' ? this.__files || (hide(this, '__files', new FileList()), this.__files) : null; }, function (v) { hide(this, '__files', v); });
  only('indeterminate', 'input', function () { return !!this.__ind; }, function (v) { hide(this, '__ind', !!v); });
  only('valueAsNumber', 'input', function () { const t = this.type, v = this.value; return /^(number|range)$/.test(t) ? (v === '' ? NaN : +v) : /^(date|month|datetime-local)$/.test(t) ? Date.parse(v + (t === 'datetime-local' ? 'Z' : '')) : NaN; }, function (v) { this.value = Number.isFinite(v) ? String(v) : ''; });
  only('valueAsDate', 'input', function () { const n = this.valueAsNumber; return n === n && this.type === 'date' ? new Date(n) : null; }, function (d) { this.value = d ? d.toISOString().slice(0, 10) : ''; });
  // A value a page sets shows, but `defaultValue` (what a reset goes back to) is what the attribute said.
  const keepDefault = (el) => { if (el.__dv === undefined) hide(el, '__dv', el.localName === 'textarea' ? el.textContent : el.getAttribute('value') || ''); };
  const valueOf = Object.getOwnPropertyDescriptor(typeProto('input'), 'value');
  only('value', 'input textarea', valueOf.get, function (v) { keepDefault(this); valueOf.set.call(this, v); });
  const checkedOf = Object.getOwnPropertyDescriptor(typeProto('input'), 'checked');
  only('checked', 'input', checkedOf.get, function (v) {
    if (this.__dc === undefined) hide(this, '__dc', this.hasAttribute('checked'));
    if (v && (this.getAttribute('type') || '').toLowerCase() === 'radio' && this.getAttribute('name')) for (const o of (this.form || g.document).querySelectorAll('input')) if (o !== this && o.hasAttribute('checked') && o.type === 'radio' && o.name === this.name && o.form === this.form) checkedOf.set.call(o, false);
    checkedOf.set.call(this, v);
  });
  only('textLength', 'textarea', function () { return this.value.length; });
  only('willValidate', 'input select textarea button', function () { return !this.matches(':disabled') && !this.readOnly && this.type !== 'hidden' && this.type !== 'button' && this.type !== 'reset'; });
  const EMAIL = /^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/;
  const validity = (el) => {
    const v = el.value || '', t = el.type, f = { valueMissing: false, typeMismatch: false, patternMismatch: false, tooLong: false, tooShort: false, rangeUnderflow: false, rangeOverflow: false, stepMismatch: false, badInput: false, customError: !!el.__cv };
    if (el.willValidate) {
      if (el.required) f.valueMissing = t === 'checkbox' ? !el.checked : t === 'radio' ? ![...(el.form || g.document).querySelectorAll('input')].some((o) => o.type === 'radio' && o.name === el.name && o.checked) : v === '';
      if (v !== '') {
        if (t === 'email') f.typeMismatch = !(el.multiple ? v.split(',').every((x) => EMAIL.test(x.trim())) : EMAIL.test(v)); if (t === 'url') f.typeMismatch = !parseUrl(v);
        const p = el.getAttribute('pattern'); if (p) try { f.patternMismatch = !new RegExp(`^(?:${p})$`, 'v').test(v); } catch (e) {}
        if (el.__typed) { if (el.maxLength >= 0) f.tooLong = v.length > el.maxLength; if (el.minLength >= 0) f.tooShort = v.length < el.minLength; }
        if (t === 'number' || t === 'range') { const n = +v, lo = el.getAttribute('min'), hi = el.getAttribute('max'); f.badInput = n !== n; if (lo) f.rangeUnderflow = n < +lo; if (hi) f.rangeOverflow = n > +hi; }
      }
    }
    f.valid = !Object.values(f).some(Boolean); return f;
  };
  const FIELDS = 'input select textarea button output fieldset object';
  only('validity', FIELDS, function () { return validity(this); });
  only('validationMessage', FIELDS, function () { const v = validity(this); return v.valid ? '' : this.__cv || (v.valueMissing ? 'Please fill out this field.' : 'Please match the requested format.'); });
  only('setCustomValidity', FIELDS, () => function (m) { hide(this, '__cv', String(m)); });
  only('checkValidity', FIELDS, () => function () { const ok = validity(this).valid; if (!ok) fireAt(this, 'invalid', null, { cancelable: true }); return ok; });
  only('reportValidity', FIELDS, () => function () { const ok = this.checkValidity(); if (!ok) this.focus(); return ok; });
  only('checkValidity', 'form', () => function () { return [...this.elements].map((e) => e.checkValidity()).every(Boolean); });
  only('reportValidity', 'form', () => function () { const bad = [...this.elements].filter((e) => !e.checkValidity()); if (bad.length) bad[0].focus(); return !bad.length; });
  const send0 = FP.requestSubmit;
  hide(FP, 'requestSubmit', function (button) { if (!this.noValidate && !(button && button.formNoValidate) && !this.reportValidity()) return; send0.call(this, button); });
  // `<option>` text, `new Option(…)`.
  hide(g, 'Option', function Option(text, value, dflt, selected) { const o = g.document.createElement('option'); if (text !== undefined) o.textContent = text; if (value !== undefined) o.setAttribute('value', value); if (dflt || selected) o.setAttribute('selected', ''); return o; });
  g.Option.prototype = g.HTMLOptionElement.prototype; g.Image.prototype = g.HTMLImageElement.prototype; g.Audio.prototype = g.HTMLAudioElement.prototype;

  // Tables.
  const kids = (el, names) => asList([...el.children].filter((c) => names.includes(c.localName)));
  only('rows', 'table', function () { const l = kids(this, ['thead', 'tbody', 'tfoot', 'tr']), out = []; for (const w of ['thead', 'tbody', 'tfoot']) for (const s of l) { if (s.localName === w) out.push(...kids(s, ['tr'])); else if (w === 'tbody' && s.localName === 'tr') out.push(s); } return asList(out); });
  only('rows', 'thead tbody tfoot', function () { return kids(this, ['tr']); }); only('cells', 'tr', function () { return kids(this, ['td', 'th']); }); only('tBodies', 'table', function () { return kids(this, ['tbody']); });
  for (const [k, t] of [['tHead', 'thead'], ['tFoot', 'tfoot'], ['caption', 'caption']]) only(k, 'table', function () { return kids(this, [t])[0] || null; });
  only('rowIndex', 'tr', function () { const t = this.closest('table'); return t ? [...t.rows].indexOf(this) : -1; }); only('sectionRowIndex', 'tr', function () { return this.parentNode ? [...kids(this.parentNode, ['tr'])].indexOf(this) : -1; }); only('cellIndex', 'td th', function () { return this.parentNode ? [...this.parentNode.cells || []].indexOf(this) : -1; });
  const put = (parent, name, list, i) => { if (i === undefined) i = -1; if (i < -1 || i > list.length) throw new DOMException('The index is out of range.', 'IndexSizeError'); const n = g.document.createElement(name), ref = i < 0 ? null : list[i] || null; (ref ? ref.parentNode : parent).insertBefore(n, ref); return n; };
  only('insertRow', 'table', () => function (i) { let to = this; if (!this.rows.length) { to = this.tBodies[0] || this.appendChild(g.document.createElement('tbody')); } else if (i === undefined || i < 0 || i >= this.rows.length) to = this.rows[this.rows.length - 1].parentNode; return put(to, 'tr', this.rows, i); });
  only('insertRow', 'thead tbody tfoot', () => function (i) { return put(this, 'tr', this.rows, i); }); only('insertCell', 'tr', () => function (i) { return put(this, 'td', this.cells, i); });
  only('deleteRow', 'table thead tbody tfoot', () => function (i) { const r = this.rows, x = r[i < 0 ? r.length - 1 : i]; if (x) x.remove(); }); only('deleteCell', 'tr', () => function (i) { const r = this.cells, x = r[i < 0 ? r.length - 1 : i]; if (x) x.remove(); });
  for (const [k, t] of [['createTHead', 'thead'], ['createTFoot', 'tfoot'], ['createTBody', 'tbody'], ['createCaption', 'caption']]) only(k, 'table', () => function () { const have = t !== 'tbody' && kids(this, [t])[0]; if (have) return have; const n = g.document.createElement(t); if (t === 'thead' || t === 'caption') this.insertBefore(n, this.firstChild); else this.appendChild(n); return n; });

  // `<dialog>` and popovers: shown by their attribute; the standard style sheet of the browser does the rest.
  const stack = [];
  const closeDialog = (d, v) => { if (!d.hasAttribute('open')) return; d.removeAttribute('open'); d.removeAttribute('data-nexus-modal'); const i = stack.indexOf(d); if (i >= 0) stack.splice(i, 1); if (v !== undefined) hide(d, '__rv', String(v)); task(() => fireAt(d, 'close')); };
  only('show', 'dialog', () => function () { if (!this.open) this.setAttribute('open', ''); });
  only('showModal', 'dialog', () => function () { if (this.open) throw new DOMException("Failed to execute 'showModal' on 'HTMLDialogElement': The element already has an 'open' attribute, and therefore cannot be opened modally.", 'InvalidStateError'); if (!this.isConnected) throw new DOMException("Failed to execute 'showModal' on 'HTMLDialogElement': The element is not in a Document.", 'InvalidStateError'); this.setAttribute('data-nexus-modal', ''); this.setAttribute('open', ''); stack.push(this); const f = this.querySelector('[autofocus]') || this.querySelector('button,[href],input,select,textarea'); if (f) f.focus(); });
  only('close', 'dialog', () => function (v) { closeDialog(this, v); }); only('requestClose', 'dialog', () => function (v) { if (fireAt(this, 'cancel', null, { cancelable: true })) closeDialog(this, v); });
  only('returnValue', 'dialog', function () { return this.__rv || ''; }, function (v) { hide(this, '__rv', String(v)); });
  own('keydown', (e) => { if (e.key === 'Escape' && stack.length && !e.defaultPrevented) stack[stack.length - 1].requestClose(); });
  text('popover', 'popover'); prop(NP, 'popover', function () { const v = this.getAttribute('popover'); return v === null ? null : v === 'manual' ? v : 'auto'; }, function (v) { if (v === null) this.removeAttribute('popover'); else this.setAttribute('popover', v); });
  const shownPopovers = new Set();
  const popover = (el, show) => {
    if (!el.hasAttribute('popover')) throw new DOMException("Failed to execute 'showPopover' on 'HTMLElement': Not supported on elements that do not have a valid value for the 'popover' attribute.", 'NotSupportedError');
    if (!!el.__pop === show) return; const n = { oldState: show ? 'closed' : 'open', newState: show ? 'open' : 'closed' };
    if (!fireAt(el, 'beforetoggle', g.ToggleEvent, { ...n, cancelable: show })) return;
    hide(el, '__pop', show); if (show) shownPopovers.add(el); else shownPopovers.delete(el); if (show) el.setAttribute('data-nexus-popover', ''); else el.removeAttribute('data-nexus-popover'); task(() => fireAt(el, 'toggle', g.ToggleEvent, n));
  };
  // `popovertarget`, and a click elsewhere closes what was open.
  own('click', (e) => {
    const t = isNode(e.target) && e.target.nodeType === 1 ? e.target : null, b = t && t.closest('button[popovertarget],input[popovertarget]');
    const goal = b && g.document.getElementById(b.getAttribute('popovertarget'));
    if (shownPopovers.size) for (const p of g.document.querySelectorAll('[data-nexus-popover]')) if (p !== goal && p.popover === 'auto' && !(t && p.contains(t))) popover(p, false);
    if (goal && goal.hasAttribute('popover') && !e.defaultPrevented) { const a = (b.getAttribute('popovertargetaction') || 'toggle').toLowerCase(); popover(goal, a === 'show' ? true : a === 'hide' ? false : !goal.__pop); }
  });
  const internals = (el) => { if (el.__int) throw new DOMException("Failed to execute 'attachInternals' on 'HTMLElement': ElementInternals for the specified element was already attached.", 'NotSupportedError'); const o = { get shadowRoot() { return el.__sr || null; }, get form() { return el.closest('form'); }, states: new Set(), setFormValue() {}, setValidity() {}, checkValidity: () => true, reportValidity: () => true, willValidate: true, validity: { valid: true }, validationMessage: '', labels: asList([]) }; hide(el, '__int', o); return o; };
  hide(g, 'ElementInternals', function ElementInternals() { throw new TypeError('Illegal constructor'); });

  // ---- shadow trees ----
  const attach = (host) => { const r = g.document.createDocumentFragment(); linkShadow(host, r); return r; }, linkShadow = g.__attachShadow; delete g.__attachShadow;
  const shadowHost = (r) => r.__host;
  const HOSTS = /^(article|aside|blockquote|body|div|footer|h[1-6]|header|main|nav|p|section|span)$/;
  hide(NP, 'attachShadow', function (init) {
    mustEl(this);
    if (!init || !/^(open|closed)$/.test(init.mode)) throw new TypeError("Failed to execute 'attachShadow' on 'Element': The provided value is not of type 'ShadowRootInit'.");
    if (!HOSTS.test(this.localName) && !this.localName.includes('-')) throw new DOMException("Failed to execute 'attachShadow' on 'Element': This element does not support attachShadow", 'NotSupportedError');
    if (this.__sr) {
      // A root that came with the page's HTML is taken over by the first call, emptied.
      if (!this.__sr.__declared) throw new DOMException("Failed to execute 'attachShadow' on 'Element': Shadow root cannot be created on a host which already hosts a shadow tree.", 'NotSupportedError');
      hide(this.__sr, '__declared', false); this.__sr.replaceChildren(); return this.__sr;
    }
    return rootFor(this, attach(this), init);
  });
  const rootFor = (host, r, init) => {
    hide(r, '__host', host); hide(r, '__shadow', true); hide(host, '__sr', r);
    for (const [k, v] of [['mode', init.mode], ['delegatesFocus', !!init.delegatesFocus], ['slotAssignment', init.slotAssignment || 'named'], ['clonable', !!init.clonable], ['serializable', !!init.serializable]]) hide(r, k, v); hide(r, 'host', host);
    return r;
  };
  prop(NP, 'shadowRoot', function () { const r = this.__sr; return r && r.mode === 'open' ? r : this.nodeType === 1 ? null : undefined; });
  instance(g.ShadowRoot, (v) => v.nodeType === 11 && !!v.__host);
  Object.setPrototypeOf(g.ShadowRoot, g.DocumentFragment);
  // `<template shadowrootmode>` in the page's HTML is the shadow root of its parent.
  g.__declaredShadows = (root) => {
    // Those of the page itself are in place already.
    if (root === g.document) {
      const l = __declared();
      for (let i = 0; i + 2 < l.length; i += 3) { anyShadow = true; hide(rootFor(l[i], l[i + 1], { mode: (l[i + 2].getAttribute('shadowrootmode') || '').toLowerCase(), delegatesFocus: l[i + 2].hasAttribute('shadowrootdelegatesfocus') }), '__declared', true); }
      return;
    }
    for (const t of [...root.querySelectorAll('template[shadowrootmode]')]) {
      const host = t.parentNode, mode = (t.getAttribute('shadowrootmode') || '').toLowerCase();
      if (!host || host.nodeType !== 1 || !/^(open|closed)$/.test(mode) || host.__sr) continue;
      anyShadow = true; const r = rootFor(host, attach(host), { mode, delegatesFocus: t.hasAttribute('shadowrootdelegatesfocus') }); hide(r, '__declared', true);
      r.appendChild(t.content); t.remove(); g.__declaredShadows(r);
    }
  };
  const slotOf = (n) => { const h = n.parentNode, r = h && h.nodeType === 1 && h.__sr; if (!r || (n.nodeType !== 1 && n.nodeType !== 3)) return null; const name = n.nodeType === 1 ? n.getAttribute('slot') || '' : ''; for (const s of r.querySelectorAll('slot')) if ((s.getAttribute('name') || '') === name) return s; return null; };
  g.__slotOf = slotOf;
  prop(NP, 'assignedSlot', function () { const s = slotOf(this); return s && s.getRootNode().mode === 'open' ? s : null; });
  const assigned = (s, flat) => {
    const r = s.getRootNode(), h = r.__host, l = h ? [...h.childNodes].filter((n) => (n.nodeType === 1 || n.nodeType === 3) && slotOf(n) === s) : [];
    if (!flat) return l;
    return (l.length ? l : [...s.childNodes].filter((n) => n.nodeType === 1 || n.nodeType === 3)).flatMap((n) => n.localName === 'slot' && n.getRootNode().__host ? assigned(n, true) : [n]);
  };
  only('assignedNodes', 'slot', () => function (o) { return assigned(this, !!(o && o.flatten)); }); only('assignedElements', 'slot', () => function (o) { return assigned(this, !!(o && o.flatten)).filter(isEl); }); only('assign', 'slot', () => function () {});
  // `slotchange`: looked at after the tree under a host changed.
  const watched = new Set(); let slotCheck = false;
  g.__slotsChanged = (host) => { watched.add(host); if (slotCheck) return; slotCheck = true; Promise.resolve().then(() => { slotCheck = false; for (const h of watched) if (h.__sr) for (const s of h.__sr.querySelectorAll('slot')) { const now = assigned(s, false), was = s.__was; if (!was ? now.length : now.length !== was.length || now.some((n, i) => n !== was[i])) { hide(s, '__was', now); fireAt(s, 'slotchange', null, { bubbles: true }); } } watched.clear(); }); };
  for (const name of ['appendChild', 'insertBefore', 'removeChild', 'replaceChild']) {
    const orig = NP[name];
    hide(NP, name, function (n, ref) { const r = orig.call(this, n, ref); if (this.__sr) g.__slotsChanged(this); else if (this.nodeType === 11 || this.nodeType === 1) { const root = this.__shadow ? this : anyShadow && this.getRootNode(); if (root && root.__host) g.__slotsChanged(root.__host); } return r; });
  }
  // Where nobody watches the tree and nothing special comes in, all of the above is one call.
  // An attribute is one call where nobody watches, no element of the page's own making hears of it and no picture starts
  // to load.
  { const set = NP.setAttribute, remove = NP.removeAttribute;
    methods(NP, {
      setAttribute(n, v) { if (arguments.length < 2) throw new TypeError(`Failed to execute 'setAttribute' on 'Element': 2 arguments required, but only ${arguments.length} present.`); if (n !== 'src' && this.__ce === undefined && !watches()) setPlain.call(this, n, v); else set.apply(this, arguments); },
      removeAttribute(n) { if (this.__ce === undefined && !watches() && arguments.length) removeAttr.call(this, n); else remove.apply(this, arguments); },
    }); }
  if (insertPlain) {
    const append = NP.appendChild, insert = NP.insertBefore, remove = NP.removeChild;
    methods(NP, {
      appendChild(n) { return !watches() && insertPlain.call(this, n, null) ? n : append.call(this, n); },
      insertBefore(n, ref) { return !watches() && insertPlain.call(this, n, ref) ? n : insert.call(this, n, ref); },
      removeChild(n) { return !watches() && removePlain.call(this, n) ? n : remove.call(this, n); },
    });
  }
  let anyShadow = false;
  const attach0 = NP.attachShadow; hide(NP, 'attachShadow', function attachShadow(init) { anyShadow = true; return attach0.call(this, init); });
  const activeOf = function () { const a = g.document.__active; if (this === g.document) { let e = a && a.isConnected ? a : g.document.body; while (e) { const r = e.getRootNode(); if (r.__host) e = r.__host; else break; } return e; } if (!this.__host || !a) return this.nodeType === 11 ? null : undefined; for (let e = a; e; e = e.getRootNode().__host) if (e.getRootNode() === this) return e; return null; };
  prop(NP, 'activeElement', activeOf, function (v) { hide(this, '__active', v); });
  // The way of an event through shadow trees: from a slotted node into its slot, from a root to its host. Each place
  // sees as the target what its own tree holds of it.
  // What the tree of `place` holds of `node`: what lies in a shadow tree next door is seen as its host.
  const heldIn = (node, place) => {
    if (!anyShadow || !isNode(node)) return node;
    const roots = []; for (let t = place; t; t = t.getRootNode().__host) roots.push(t.getRootNode());
    while (node && !roots.includes(node.getRootNode())) node = node.getRootNode().__host || null;
    return node;
  };
  g.__shadowPath = (target, ev) => {
    if (!anyShadow || !isNode(target)) return null;
    const path = [], targets = []; let seen = target, into = 0, crossed = false;
    for (let n = target; n;) {
      path.push(n); targets.push(seen);
      if (n === g.document) { if (ev.type !== 'load') { path.push(g); targets.push(seen); } break; }
      const slot = slotOf(n);
      if (slot) { crossed = true; into++; n = slot; continue; }
      if (n.parentNode) { n = n.parentNode; continue; }
      const host = n.__host; if (!host) break;
      crossed = true;
      if (into) into--; else { if (!ev.composed) break; seen = host; if (ev.relatedTarget && heldIn(ev.relatedTarget, host) === host) break; }
      n = host;
    }
    return crossed ? { path, targets } : null;
  };

  // ---- getComputedStyle ----
  // Each value is asked of the engine when a script reads it, for the document as it is then.
  const SIDES = ['top', 'right', 'bottom', 'left'], each4 = (a, b) => SIDES.map((s) => a + '-' + s + (b || ''));
  const CORNERS = ['top-left', 'top-right', 'bottom-right', 'bottom-left'].map((c) => `border-${c}-radius`);
  const ASKED = ('accent-color align-content align-items align-self animation-delay animation-duration animation-iteration-count animation-name animation-timing-function appearance aspect-ratio ' +
    'background-color background-image border-collapse border-spacing bottom box-shadow box-sizing caret-color clear color column-count column-gap content cursor display flex-basis flex-direction flex-grow flex-shrink flex-wrap float ' +
    'font-family font-size font-style font-variant-caps font-weight grid-auto-flow height hyphens justify-content justify-items justify-self left letter-spacing line-height list-style-position list-style-type max-height max-width min-height min-width mix-blend-mode ' +
    'object-fit object-position opacity order outline-color outline-offset outline-style outline-width overflow-wrap overflow-x overflow-y pointer-events position right row-gap tab-size table-layout text-align text-decoration-color text-decoration-line text-decoration-style ' +
    'text-indent text-overflow text-shadow text-transform top transform transition-delay transition-duration transition-property transition-timing-function user-select vertical-align visibility white-space width word-break word-spacing z-index').split(' ')
    .concat(each4('margin'), each4('padding'), each4('border', '-width'), each4('border', '-style'), each4('border', '-color'), CORNERS);
  // What the engine has no say in is as it is in every document that says nothing about it.
  const FIXED = { direction: 'ltr', 'unicode-bidi': 'normal', 'writing-mode': 'horizontal-tb', 'will-change': 'auto', 'animation-direction': 'normal', 'animation-fill-mode': 'none', 'animation-play-state': 'running', 'background-attachment': 'scroll', 'background-clip': 'border-box',
    'background-origin': 'padding-box', 'background-position': '0% 0%', 'background-repeat': 'repeat', 'background-size': 'auto', 'backdrop-filter': 'none', 'backface-visibility': 'visible', 'clip-path': 'none', contain: 'none', 'container-name': 'none', 'container-type': 'normal', filter: 'none', 'font-stretch': '100%', isolation: 'auto',
    'list-style-image': 'none', 'mask-image': 'none', perspective: 'none', resize: 'none', rotate: 'none', scale: 'none', translate: 'none', 'scroll-behavior': 'auto', 'scroll-snap-type': 'none', 'scroll-margin-top': '0px', 'scroll-padding-top': 'auto', 'scrollbar-width': 'auto', 'scrollbar-gutter': 'auto', 'text-rendering': 'auto', 'touch-action': 'auto', 'overflow-anchor': 'auto', 'overscroll-behavior': 'auto', 'content-visibility': 'visible', 'transform-style': 'flat', zoom: '1' };
  const sides = (v) => v[1] === v[3] ? v[0] === v[2] ? v[0] === v[1] ? v[0] : `${v[0]} ${v[1]}` : `${v[0]} ${v[1]} ${v[2]}` : v.join(' ');
  const SHORT = {
    overflow: (s) => { const x = s('overflow-x'), y = s('overflow-y'); return x === y ? x : `${x} ${y}`; }, gap: (s) => { const x = s('row-gap'), y = s('column-gap'); return x === y ? x : `${x} ${y}`; },
    'border-radius': (s) => { const c = CORNERS.map((k) => s(k).split(' ')), h = sides(c.map((p) => p[0])), v = sides(c.map((p) => p[1] || p[0])); return h === v ? h : `${h} / ${v}`; }, inset: (s) => sides(SIDES.map(s)), flex: (s) => `${s('flex-grow')} ${s('flex-shrink')} ${s('flex-basis')}`, 'flex-flow': (s) => `${s('flex-direction')} ${s('flex-wrap')}`,
    outline: (s) => `${s('outline-color')} ${s('outline-style')} ${s('outline-width')}`, 'text-decoration': (s) => `${s('text-decoration-line')} ${s('text-decoration-style')} ${s('text-decoration-color')}`.replace(/^none .*/, 'none'),
    font: (s) => `${s('font-style') === 'normal' ? '' : s('font-style') + ' '}${s('font-weight') === '400' ? '' : s('font-weight') + ' '}${s('font-size')} / ${s('line-height')} ${s('font-family')}`,
    transition: (s) => `${s('transition-property')} ${s('transition-duration')} ${s('transition-timing-function')} ${s('transition-delay')}`, 'list-style': (s) => `${s('list-style-position')} none ${s('list-style-type')}`,
    background: (s) => `${s('background-color')} ${s('background-image')} repeat scroll 0% 0% / auto padding-box border-box`,
  };
  for (const k of ['margin', 'padding']) SHORT[k] = (s) => sides(each4(k).map(s));
  for (const k of ['width', 'style', 'color']) SHORT['border-' + k] = (s) => sides(each4('border', '-' + k).map(s));
  for (const p of ['border', ...each4('border')]) SHORT[p] = (s) => { const q = p === 'border' ? 'border-top' : p; return `${s(q + '-width')} ${s(q + '-style')} ${s(q + '-color')}`; };
  const inlineStyle = Object.getOwnPropertyDescriptor(NP, 'style').get;
  const olderStyle = g.getComputedStyle, numOf = (v) => parseFloat(v) || 0;
  // Chrome's boxes have edges at 64ths of a pixel; numbers in styles have six digits.
  const laidOut = (n) => +(Math.floor(n * 64 + 0.01) / 64).toPrecision(6) + 'px';
  // `width` and `height` are what the box really has.
  const usedSize = (el, k, ask, v) => {
    const d = ask('display'); if (d === 'none' || d === 'inline' || d === 'contents') return v;
    const r = g.__rect(el); if (!r) return v;
    const size = r[k === 'width' ? 2 : 3]; if (ask('box-sizing') === 'border-box') return laidOut(size);
    const wide = el.parentElement && g.__rect(el.parentElement), pad = (s) => { const p = ask('padding-' + s); return /%$/.test(p) ? numOf(p) / 100 * (wide ? wide[2] : 0) : numOf(p); };
    const [a, b] = k === 'width' ? ['left', 'right'] : ['top', 'bottom'];
    return laidOut(Math.max(0, size - pad(a) - pad(b) - numOf(ask(`border-${a}-width`)) - numOf(ask(`border-${b}-width`))));
  };
  const readOnly = (p) => { throw new DOMException(`Failed to set the '${p}' property on 'CSSStyleDeclaration': These styles are computed, and therefore the '${p}' property is read-only.`, 'NoModificationAllowedError'); };
  class ComputedStyle {
    getPropertyValue(k) {
      k = String(k); if (!k.startsWith('--')) k = k.toLowerCase();
      if (SHORT[k]) { const s = (x) => this.getPropertyValue(x); return s('display') ? SHORT[k](s) : ''; }
      const v = __computed(this._el, k, this._pseudo); if (v === undefined) return this._older(k);
      if (v === null) return this._pseudo && k === 'content' ? 'none' : k in FIXED && __computed(this._el, 'display', this._pseudo) ? FIXED[k] : '';
      return !this._pseudo && (k === 'width' || k === 'height') ? usedSize(this._el, k, (x) => __computed(this._el, x), v) : v;
    }
    // Nobody to ask: the values of the last layout.
    _older(k) { const v = this._pseudo ? '' : olderStyle(this._el).getPropertyValue(k); return v === '' && k in FIXED ? FIXED[k] : v; }
    getPropertyPriority() { return ''; } setProperty(k) { readOnly(k); } removeProperty(k) { readOnly(k); }
    get length() { return ASKED.length; } item(i) { return ASKED[i] || ''; } get cssText() { return ''; } set cssText(v) { readOnly('cssText'); } get parentRule() { return null; }
    [Symbol.iterator]() { return ASKED[Symbol.iterator](); }
  }
  // The names are put on when the first script asks.
  let named = () => {
    named = null;
    ASKED.sort(); ASKED.forEach((n, i) => Object.defineProperty(ComputedStyle.prototype, i, { value: n, enumerable: true }));
    for (const k of new Set([...ASKED, ...Object.keys(FIXED), ...Object.keys(SHORT)])) {
      const camel = k.replace(/-([a-z])/g, (_, x) => x.toUpperCase()), names = new Set([k, camel, k === 'float' ? 'cssFloat' : k, /^(appearance|user-select|transform|transition|animation|filter|box-shadow|mask-image)/.test(k) ? 'webkit' + camel[0].toUpperCase() + camel.slice(1) : k]);
      for (const n of names) Object.defineProperty(ComputedStyle.prototype, n, { get() { return this.getPropertyValue(k); }, set() { readOnly(n); }, configurable: true, enumerable: true });
    }
  };
  if (g.CSSStyleDeclaration && g.CSSStyleDeclaration.prototype) Object.setPrototypeOf(ComputedStyle.prototype, g.CSSStyleDeclaration.prototype);
  g.getComputedStyle = function getComputedStyle(el, pseudo) {
    if (!isNode(el) || el.nodeType !== 1) throw new TypeError("Failed to execute 'getComputedStyle' on 'Window': parameter 1 is not of type 'Element'.");
    if (named) named();
    const m = pseudo ? /^::?(before|after)$/i.exec(pseudo) : null, s = new ComputedStyle();
    hide(s, '_el', el); hide(s, '_pseudo', m ? m[1].toLowerCase() === 'before' ? 1 : 2 : 0); return s;
  };

  // ---- style sheets ----
  // The rules of a sheet are read from its text when a script asks for them; what a script changes is written back.
  const ruleTexts = (t) => {
    const out = []; let from = 0, depth = 0;
    for (let i = 0; i < t.length; i++) {
      const c = t[i];
      if (c === '/' && t[i + 1] === '*') { const e = t.indexOf('*/', i + 2), end = e < 0 ? t.length : e + 2; if (!depth && !t.slice(from, i).trim()) from = end; i = end - 1; }
      else if (c === '\\') i++;
      else if (c === '"' || c === "'") { for (i++; i < t.length && t[i] !== c; i++) if (t[i] === '\\') i++; }
      else if (c === '{') depth++;
      else if (c === '}' && depth && !--depth || c === ';' && !depth) { const r = t.slice(from, i + 1).trim(); if (r.length > 1) out.push(r); from = i + 1; }
    }
    if (depth) out.push(t.slice(from).trim() + '}'.repeat(depth));
    return out;
  };
  const pushTo = (l, v) => Array.prototype.push.call(l, v);
  const secret = {}, only1 = (k) => { if (k !== secret) throw new TypeError('Illegal constructor'); };
  const asRules = (list) => Object.setPrototypeOf(list, CSSRuleList.prototype);
  class CSSRuleList { constructor(k) { only1(k); } item(i) { return this[i] || null; } }
  hide(CSSRuleList.prototype, Symbol.iterator, Array.prototype.values);
  class MediaList {
    constructor(k, get, set) { only1(k); hide(this, '_g', get); hide(this, '_s', set); }
    get mediaText() { return this._g(); } set mediaText(v) { this._s(String(v)); }
    get length() { return this._l().length; } _l() { return this._g().split(',').map((x) => x.trim()).filter(Boolean); }
    item(i) { return this._l()[i] || null; } appendMedium(m) { this._s([...this._l(), m].join(', ')); } deleteMedium(m) { this._s(this._l().filter((x) => x !== m).join(', ')); } toString() { return this.mediaText; }
  }
  class CSSRule {
    constructor(k, sheet, up) { only1(k); hide(this, '_sheet', sheet); hide(this, '_up', up || null); }
    get parentStyleSheet() { return this._sheet; } get parentRule() { return this._up; } get type() { return 0; } get cssText() { return this._t(); } set cssText(v) {}
  }
  ['STYLE_RULE', 'CHARSET_RULE', 'IMPORT_RULE', 'MEDIA_RULE', 'FONT_FACE_RULE', 'PAGE_RULE', 'KEYFRAMES_RULE', 'KEYFRAME_RULE', , 'NAMESPACE_RULE', 'COUNTER_STYLE_RULE', 'SUPPORTS_RULE'].forEach((n, i) => { CSSRule[n] = CSSRule.prototype[n] = i + 1; });
  const block = (t) => { const i = t.indexOf('{'); return [t.slice(0, i).trim(), t.slice(i + 1, t.lastIndexOf('}')).trim()]; };
  const styled = (C) => class extends C {
    get style() {
      if (!this._st) {
        // The declarations live on an element of no document, whose `style` knows all there is to know about them.
        const el = g.document.createElement('span'), r = this; el.setAttribute('style', this._body);
        const save = (v) => { r._body = el.getAttribute('style') || ''; r._sheet._write(); return v; };
        hide(this, '_st', new Proxy(el.style, { get: (s, k) => { const v = s[k]; return typeof v !== 'function' ? v : /^(set|remove)/.test(k) ? (...a) => save(v.apply(s, a)) : v.bind(s); }, set: (s, k, v) => { s[k] = v; save(); return true; } }));
      }
      return this._st;
    }
    set style(v) { this.style.cssText = v; }
  };
  const rulesIn = (r, inner) => { const l = asRules([]); inner.forEach((t) => pushTo(l, ruleOf(t, r._sheet, r))); return l; };
  class CSSStyleRule extends styled(CSSRule) { get type() { return 1; } get selectorText() { return this._sel; } set selectorText(v) { this._sel = String(v); this._sheet._write(); } _t() { return `${this._sel} { ${this._body}${this._body && !/;$/.test(this._body) ? ';' : ''} }`; } }
  class CSSGroupingRule extends CSSRule {
    get cssRules() { return this._l || (hide(this, '_l', rulesIn(this, ruleTexts(this._body))), this._l); }
    insertRule(t, i = 0) { return insert(this, t, i); } deleteRule(i) { remove(this, i); }
    _t() { return `${this._head} {\n  ${this._l ? [...this._l].map((r) => r.cssText).join('\n  ') : this._body}\n}`; }
  }
  class CSSConditionRule extends CSSGroupingRule { get conditionText() { return this._head.replace(/^@[\w-]+\s*/, ''); } }
  class CSSMediaRule extends CSSConditionRule { get type() { return 4; } get media() { return new MediaList(secret, () => this.conditionText, (v) => { this._head = '@media ' + v; this._sheet._write(); }); } }
  class CSSSupportsRule extends CSSConditionRule { get type() { return 12; } }
  class CSSContainerRule extends CSSConditionRule {}
  class CSSLayerBlockRule extends CSSGroupingRule { get name() { return this._head.replace(/^@layer\s*/i, ''); } }
  class CSSKeyframeRule extends styled(CSSRule) { get type() { return 8; } get keyText() { return this._sel; } _t() { return `${this._sel} { ${this._body} }`; } }
  class CSSKeyframesRule extends CSSGroupingRule { get type() { return 7; } get name() { return this._head.replace(/^@[\w-]+\s*/, '').replace(/^["']|["']$/g, ''); } get length() { return this.cssRules.length; } appendRule(t) { insert(this, t, this.cssRules.length); } findRule(k) { return [...this.cssRules].find((r) => r.keyText === k) || null; } }
  class CSSFontFaceRule extends styled(CSSRule) { get type() { return 5; } _t() { return `@font-face { ${this._body} }`; } }
  class CSSImportRule extends CSSRule { get type() { return 3; } get href() { const m = /^@import\s+(?:url\(\s*)?["']?([^"')\s;]+)/i.exec(this._body); return m ? m[1] : ''; } get media() { return new MediaList(secret, () => '', () => {}); } _t() { return this._body; } }
  class CSSOtherRule extends CSSRule { _t() { return this._body; } }
  const KINDS = [[/^@media\b/i, CSSMediaRule], [/^@supports\b/i, CSSSupportsRule], [/^@container\b/i, CSSContainerRule], [/^@layer\b[^;]*\{/i, CSSLayerBlockRule], [/^@(-\w+-)?keyframes\b/i, CSSKeyframesRule], [/^@font-face\b/i, CSSFontFaceRule], [/^@import\b/i, CSSImportRule], [/^@/, CSSOtherRule]];
  const ruleOf = (t, sheet, up) => {
    const kind = KINDS.find(([re]) => re.test(t)), C = kind ? kind[1] : up instanceof CSSKeyframesRule ? CSSKeyframeRule : CSSStyleRule, r = new C(secret, sheet, up);
    const [head, body] = block(t), whole = C === CSSImportRule || C === CSSOtherRule;
    for (const [k, v] of [['_head', head], ['_sel', head], ['_body', whole ? t : body], ['_l', null], ['_st', null]]) hide(r, k, v);
    return r;
  };
  const insert = (o, t, i) => {
    const l = o.cssRules, [text] = ruleTexts(String(t)); i = i >>> 0;
    if (!text || !/[{;]/.test(text)) throw new DOMException(`Failed to execute 'insertRule' on 'CSSStyleSheet': Failed to parse the rule '${t}'.`, 'SyntaxError');
    if (i > l.length) throw new DOMException(`Failed to execute 'insertRule' on 'CSSStyleSheet': The index provided (${i}) is larger than the maximum index (${l.length}).`, 'IndexSizeError');
    const r = ruleOf(text, o._sheet || o, o._sheet ? o : null); Array.prototype.splice.call(l, i, 0, r);
    (o._sheet || o)._write(o === (o._sheet || o) && i === l.length - 1 ? text : null); return i;
  };
  const remove = (o, i) => { const l = o.cssRules; if (!(i >>> 0 < l.length)) throw new DOMException(`Failed to execute 'deleteRule' on 'CSSStyleSheet': The index provided (${i}) is larger than the maximum index (${l.length - 1}).`, 'IndexSizeError'); Array.prototype.splice.call(l, i >>> 0, 1); (o._sheet || o)._write(); };
  class StyleSheet { constructor(k) { only1(k); } get type() { return 'text/css'; } get href() { return null; } get ownerNode() { return null; } get parentStyleSheet() { return null; } get title() { return null; } }
  let sheetId = 0;
  class CSSStyleSheet extends StyleSheet {
    constructor(o) {
      super(secret); hide(this, '_id', ++sheetId); hide(this, '_text', ''); hide(this, '_rules', null); hide(this, '_roots', new Set()); hide(this, '_off', !!(o && o.disabled)); hide(this, '_media', o && o.media ? String(o.media.mediaText || o.media) : '');
    }
    get cssRules() { return this._rules || (hide(this, '_rules', asRules([])), ruleTexts(this._text).forEach((t) => pushTo(this._rules, ruleOf(t, this, null))), this._rules); }
    get rules() { return this.cssRules; } get ownerRule() { return null; }
    get media() { return new MediaList(secret, () => this._media, (v) => { this._media = v; this._put(); }); }
    get disabled() { return this._off; } set disabled(v) { this._off = !!v; for (const r of this._roots) adopt(r); }
    insertRule(t, i = 0) { return insert(this, t, i); } deleteRule(i) { remove(this, i); }
    addRule(sel, body, i) { insert(this, `${sel} { ${body} }`, i === undefined ? this.cssRules.length : i); return -1; } removeRule(i = 0) { remove(this, i); }
    replaceSync(t) { this._text = String(t).replace(/@import[^;]*;/gi, ''); this._rules = null; this._put(); }
    replace(t) { this.replaceSync(t); return Promise.resolve(this); }
    _write(added) { this._text = added ? `${this._text}\n${added}` : [...this.cssRules].map((r) => r.cssText).join('\n'); this._put(); }
    _put() { if (this._roots.size) say(this); else this._said = false; }
  }
  const say = (s) => { __sheetText(s._id, s._media ? `@media ${s._media}{${s._text}}` : s._text); hide(s, '_said', true); };
  // The sheet of a `<style>` or a loaded `<link>`.
  class ElementSheet extends CSSStyleSheet {
    constructor(el) { super(); hide(this, '_el', el); hide(this, '_from', null); }
    get ownerNode() { return this._el; } get href() { return this._el.localName === 'link' ? this._el.href : null; } get title() { return this._el.getAttribute('title'); }
    get cssRules() { const t = this._el.localName === 'link' ? linkText(this._el) : this._el.textContent; if (t !== this._from) { this._from = this._text = t; this._rules = null; } return super.cssRules; }
    get media() { const el = this._el; return new MediaList(secret, () => el.getAttribute('media') || '', (v) => el.setAttribute('media', v)); }
    get disabled() { return this._off; } set disabled(v) { v = !!v; if (v === this._off) return; this._off = v; const el = this._el; if (v) { hide(this, '_was', el.getAttribute('media')); el.setAttribute('media', 'not all'); } else if (this._was === null) el.removeAttribute('media'); else el.setAttribute('media', this._was); }
    // A rule at the end, as style libraries add them by the thousand, leaves the text before it alone.
    _write(added) {
      const el = this._el, t = added ? (this._text ? '\n' : '') + added : [...this.cssRules].map((r) => r.cssText).join('\n');
      if (el.localName === 'link') { this._from = this._text = added ? this._text + t : t; __linkSheets(el, el.href, [el.href, this._text]); linkTexts.set(el, this._text); return; }
      if (added) { el.appendChild(g.document.createTextNode(t)); this._from = this._text += t; } else { this._from = this._text = t; el.textContent = t; }
    }
    replaceSync() { throw new DOMException("Failed to execute 'replaceSync' on 'CSSStyleSheet': Can't call replaceSync on non-constructed CSSStyleSheets.", 'NotAllowedError'); }
    _put() {}
  }
  hide(ElementSheet.prototype, 'constructor', CSSStyleSheet);
  for (const C of [CSSRuleList, MediaList, CSSRule, CSSStyleRule, CSSGroupingRule, CSSConditionRule, CSSMediaRule, CSSSupportsRule, CSSContainerRule, CSSLayerBlockRule, CSSKeyframeRule, CSSKeyframesRule, CSSFontFaceRule, CSSImportRule, StyleSheet, CSSStyleSheet]) { tag(C, C.name); hide(g, C.name, C); }
  const sheetOf = (el) => { const s = el.__es; if (s) return s; hide(el, '__es', new ElementSheet(el)); return el.__es; };
  only('sheet', 'style', function () { return this.isConnected ? sheetOf(this) : null; });
  only('sheet', 'link', function () { return this.isConnected && (this.__loaded || linkTexts.has(this)) ? sheetOf(this) : null; });
  class StyleSheetList { constructor(k) { only1(k); } item(i) { return this[i] || null; } }
  hide(StyleSheetList.prototype, Symbol.iterator, Array.prototype.values); tag(StyleSheetList, 'StyleSheetList'); hide(g, 'StyleSheetList', StyleSheetList);
  const sheetsIn = (root) => Object.setPrototypeOf([...root.querySelectorAll('style, link')].map((e) => e.sheet).filter(Boolean), StyleSheetList.prototype);
  g.__styleSheets = () => sheetsIn(g.document);
  prop(g.ShadowRoot.prototype, 'styleSheets', function () { return sheetsIn(this); });

  // Constructed sheets belong to a document or shadow root as long as they are in its `adoptedStyleSheets`.
  const adoptions = new WeakMap();
  const adopt = (root) => { const l = adoptions.get(root).raw; for (const s of l) if (!s._said) say(s); __adoptSheets(root, l.filter((s) => !s._off).map((s) => s._id)); };
  const adoptionsOf = (root) => {
    let a = adoptions.get(root); if (a) return a;
    const raw = []; let due = false;
    // It is a list to push to as well.
    const later = () => { if (!due) { due = true; Promise.resolve().then(() => { due = false; for (const s of raw) s._roots.add(root); adopt(root); }); } return true; };
    a = { raw, list: new Proxy(raw, { set: (t, k, v) => { if (/^\d+$/.test(String(k))) mustSheet(v); t[k] = v; return later(); }, deleteProperty: (t, k) => { delete t[k]; return later(); } }) };
    adoptions.set(root, a); return a;
  };
  const mustSheet = (s) => { if (!(s instanceof CSSStyleSheet)) throw new TypeError("Failed to convert value to 'CSSStyleSheet'."); if (s._el) throw new DOMException("Can't adopt non-constructed stylesheets.", 'NotAllowedError'); };
  const holdsSheets = (o) => o === g.document || !!o.__host;
  prop(NP, 'adoptedStyleSheets', function () { return holdsSheets(this) ? adoptionsOf(this).list : undefined; }, function (v) {
    if (!holdsSheets(this)) { Object.defineProperty(this, 'adoptedStyleSheets', { value: v, writable: true, configurable: true, enumerable: true }); return; }
    const now = [...v]; now.forEach(mustSheet);
    const a = adoptionsOf(this); for (const s of a.raw) if (!now.includes(s)) s._roots.delete(this);
    a.raw.length = 0; a.raw.push(...now); for (const s of now) s._roots.add(this); adopt(this);
  });

  // `<link>`s: sheets that come after the page are loaded here, and each is told when it is there.
  const linkTexts = new WeakMap(), linkText = (el) => linkTexts.get(el) || '';
  const getText = (url) => new Promise((ok) => { if (/^(data|blob):/i.test(url)) return ok(g.__localText(url)); send('@script', url, {}, null, (r) => ok(r ? r.text : null)); });
  // What `import()` needs and is not here: each file is fetched once, the whole graph side by side; then it runs.
  const needsOf = g.__moduleNeeds, whole = g.__modulesWhole, moduleFiles = new Map(); delete g.__moduleNeeds; delete g.__modulesWhole;
  const moduleFile = (u) => { if (!moduleFiles.has(u)) moduleFiles.set(u, (async () => { const n = needsOf(u); if (n) return n; const t = await getText(u); return t === null ? [] : needsOf(u, t); })()); return moduleFiles.get(u); };
  hide(g, '__moduleGraph', async (url, json) => {
    const seen = new Set([url]);
    const visit = async (u) => { const more = (await moduleFile(u)).filter((n) => !seen.has(n)); for (const n of more) seen.add(n); await Promise.all(more.map(visit)); };
    await visit(url); whole([...seen]);
    return json ? import(url, { with: { type: 'json' } }) : import(url);
  });
  // The sheet with those it imports, as address and text in turn.
  const loadSheet = async (url, depth) => {
    const css = await getText(url); if (css === null) return null;
    const out = [], imports = [];
    if (depth < 4) for (const r of ruleTexts(css)) { const m = /^@import\s+(?:url\(\s*)?["']?([^"')\s;]+)["']?\s*\)?\s*([^;]*);/i.exec(r); if (m) imports.push(m); else if (!/^@(charset|layer)\b/i.test(r)) break; }
    for (const m of imports) if (!m[2].trim() || g.matchMedia(m[2]).matches) out.push(...await loadSheet(new URL(m[1], url).href, depth + 1) || []);
    out.push(url, css); return out;
  };
  g.__linksDue = (links) => {
    for (const el of links) {
      const rel = (el.getAttribute('rel') || '').toLowerCase().split(/\s+/), state = __linkState(el), url = el.href, still = () => el.href === url && el.isConnected;
      const told = (ok) => { hide(el, '__loaded', ok); fireAt(el, ok ? 'load' : 'error'); };
      if (rel.includes('stylesheet') && !rel.includes('alternate')) {
        if (state) { if (state === 1) hide(el, '__loaded', true); task(() => told(state === 1)); continue; }
        loadSheet(url, 0).then((l) => { if (!still()) return; if (l) { linkTexts.set(el, l[l.length - 1]); __linkSheets(el, url, l); } told(!!l); });
      } else if (rel.some((r) => r === 'preload' || r === 'prefetch' || r === 'modulepreload')) task(() => { if (still()) fireAt(el, 'load'); });
    }
  };


  // Some things only someone who clicks or types may start (`navigator.userActivation`).
  let acted = -Infinity, everActed = false; const activate = () => { acted = Date.now(); everActed = true; };

  // ---- Fullscreen ----
  // The window decides: `__fullscreen` asks it, `__fullscreenIs` is its answer once the page has its new size. The
  // element is marked for the style sheet of the browser (`:fullscreen`), as an open dialog is.
  let fullscreenOf;
  {
    const MARK = 'data-nexus-fullscreen', stack = [], waiting = [];
    const change = (el, type) => fireAt(el.isConnected ? el : g.document, type, null, { bubbles: true, composed: true });
    const refuse = (el, why) => { if (el) task(() => change(el, 'fullscreenerror')); return Promise.reject(new TypeError(why)); };
    const pop = () => { const el = stack.pop(); if (el) el.removeAttribute(MARK); return el; };
    methods(NP, { requestFullscreen() {
      if (!this.isConnected) return refuse(this, 'Element is not connected');
      if (ME[0] || !g.__fullscreen) return refuse(this, 'Disallowed by permissions policy');
      if (Date.now() - acted > 5000) return refuse(this, 'Permissions check failed');
      if (stack[stack.length - 1] === this) return Promise.resolve();
      acted = -Infinity;
      return new Promise((ok, no) => { waiting.push([this, ok, no]); g.__fullscreen(true); });
    } });
    g.__fullscreenIs = (on) => {
      for (const [el, ok, no] of waiting.splice(0)) {
        if (!on || !el.isConnected) { refuse(el, 'not granted').catch(no); continue; }
        const i = stack.indexOf(el); if (i >= 0) stack.splice(i, 1); stack.push(el); el.setAttribute(MARK, '');
        change(el, 'fullscreenchange'); ok();
      }
      if (on) return;
      const el = stack[stack.length - 1]; while (stack.length) pop();
      if (el) change(el, 'fullscreenchange'); for (const done of leaving.splice(0)) done();
    };
    const leaving = [];
    // An element that left the page takes its fullscreen along.
    const check = () => { if (!stack.length || stack[stack.length - 1].isConnected) return; while (stack.length && !stack[stack.length - 1].isConnected) pop(); change(g.document, 'fullscreenchange'); if (!stack.length) g.__fullscreen(false); };
    g.__fullscreenCheck = () => { if (stack.length) task(check); };
    fullscreenOf = (d, fixed) => {
      hide(d, 'exitFullscreen', function exitFullscreen() {
        if (!stack.length) return Promise.reject(new TypeError("Failed to execute 'exitFullscreen' on 'Document': Document not active"));
        if (stack.length > 1) { change(pop(), 'fullscreenchange'); return Promise.resolve(); }
        return new Promise((ok) => { leaving.push(ok); g.__fullscreen(false); });
      });
      fixed('fullscreenElement', () => stack[stack.length - 1] || null); fixed('fullscreen', () => stack.length > 0); fixed('fullscreenEnabled', () => !ME[0] && !!g.__fullscreen);
    };
  }

  // ---- The mouse ----
  // The window says where the mouse is and what its button does. Which events that makes, in which order and at whom,
  // follows UI Events and Pointer Events (order and values compared with Edge).
  {
    const flatParent = (n) => (anyShadow && slotOf(n)) || n.parentNode || n.__host || null;
    const around = (n) => { const l = []; for (; n; n = flatParent(n)) if (n.nodeType === 1) l.push(n); return l; };
    // `over`: the element the last event found under the mouse; `inside`: that one and all around it.
    let over = null, inside = [], pressed = null, quiet = false, catcher = null, wanted = null, at = null;
    const send = (type, target, p, more) => {
      const pointer = type === 'click' || type === 'auxclick' || /pointer/.test(type), edge = /(enter|leave)$/.test(type);
      const init = { bubbles: !edge, cancelable: !edge && !/capture$/.test(type), composed: !edge, view: g, ...p, ...more };
      if (pointer) init.pressure = p.buttons ? 0.5 : 0;
      if (init.relatedTarget) init.relatedTarget = heldIn(init.relatedTarget, target);
      const ev = new (pointer ? g.PointerEvent : g.MouseEvent)(type, init); ev.isTrusted = true;
      return dispatch(target, ev);
    };
    const cross = (to, p, button) => {
      if (to === over && (!to || to.isConnected)) return;
      // Where the mouse was may be gone from the page: what is left around it takes its place.
      const were = inside.filter((n) => n.isConnected), from = over && over.isConnected ? over : were[0] || null, now = to ? around(to) : [];
      const left = were.filter((n) => !now.includes(n)), entered = now.filter((n) => !were.includes(n)).reverse(), out = over && over.isConnected && from !== to;
      over = to; inside = now;
      for (const kind of ['pointer', 'mouse']) {
        const b = { button: kind === 'mouse' ? 0 : button, detail: 0 };
        if (out) send(kind + 'out', from, p, { ...b, relatedTarget: to });
        for (const n of left) send(kind + 'leave', n, p, { ...b, relatedTarget: to });
        if (to) send(kind + 'over', to, p, { ...b, relatedTarget: from });
        for (const n of entered) send(kind + 'enter', n, p, { ...b, relatedTarget: from });
      }
    };
    // `setPointerCapture` counts from the next event on.
    const settle = (p, button) => {
      if (wanted === catcher) return;
      const before = catcher; catcher = wanted;
      if (before) send('lostpointercapture', before.isConnected ? before : g.document, p, { button, detail: 0 });
      if (catcher) send('gotpointercapture', catcher, p, { button, detail: 0 });
    };
    const capturing = () => { if (wanted && !wanted.isConnected) wanted = null; return wanted; };
    methods(NP, {
      setPointerCapture(id) {
        if (id !== 1) throw new DOMException("Failed to execute 'setPointerCapture' on 'Element': No active pointer with the given id is found.", 'NotFoundError');
        if (!this.isConnected) throw new DOMException("Failed to execute 'setPointerCapture' on 'Element': InvalidStateError", 'InvalidStateError');
        if (pressed) wanted = this;
      },
      releasePointerCapture(id) {
        if (id !== 1) throw new DOMException("Failed to execute 'releasePointerCapture' on 'Element': No active pointer with the given id is found.", 'NotFoundError');
        if (wanted === this) wanted = null;
      },
      hasPointerCapture(id) { return id === 1 && wanted === this; },
    });
    const kinds = {
      move(node, p) {
        const d = { movementX: at ? p.screenX - at[0] : 0, movementY: at ? p.screenY - at[1] : 0 };
        capturing(); settle(p, -1); const to = catcher || node; cross(to, p, -1);
        if (!to) return; send('pointermove', to, p, { ...d, button: -1 }); if (!quiet) send('mousemove', to, p, d);
      },
      // The page moved or changed under a mouse that stands still.
      look(node, p) { if (!catcher) cross(node, p, -1); },
      down(node, p) {
        activate();
        capturing(); settle(p, -1); cross(node, p, 0); pressed = node; if (!node) return true;
        quiet = !send('pointerdown', node, p, { detail: 0 });
        return quiet || send('mousedown', node, p);
      },
      up(node, p) {
        activate();
        const from = pressed; capturing(); settle(p, -1);
        const caught = catcher, to = caught || node; cross(to, p, 0);
        if (to) { send('pointerup', to, p, { detail: 0 }); if (!quiet) send('mouseup', to, p); }
        quiet = false; pressed = null; wanted = null; settle(p, 0);
        // A click belongs to what holds both the place of the press and that of the release.
        const line = to && from ? around(from) : [], goal = caught || (to && around(to).find((n) => line.includes(n)));
        let ok = true;
        if (goal && goal.isConnected && from.isConnected) { ok = send('click', goal, p); if (p.detail && p.detail % 2 === 0) send('dblclick', goal, p); }
        if (caught) cross(node, p, 0);
        return ok;
      },
    };
    g.__mouse = (kind, node, p) => { const r = kinds[kind](node, p); at = [p.screenX, p.screenY]; return r; };
  }

  // ---- the document ----
  const boot = g.__bootDocument;
  g.__bootDocument = (d) => { boot(d); standards(d); g.__declaredShadows(d); namedOf(d); };
  // `document.login` is the form (picture, frame) of that name. Only names the page's HTML has are looked for.
  const NAMED = ['form', 'img', 'iframe', 'embed', 'object'];
  const namedOf = (d) => {
    for (const e of d.querySelectorAll(NAMED.map((t) => t + '[name]').join())) {
      const name = e.getAttribute('name'); if (!name || name in d) continue;
      const find = () => { const l = [...d.querySelectorAll(NAMED.map((t) => `${t}[name="${name.replace(/["\\]/g, '\\$&')}"]`).join())]; return l.length > 1 ? asList(l) : l[0] && l[0].localName === 'iframe' ? l[0].contentWindow : l[0]; };
      Object.defineProperty(d, name, { configurable: true, enumerable: false, get: find, set(v) { Object.defineProperty(d, name, { value: v, configurable: true, enumerable: true, writable: true }); } });
    }
  };
  const standards = (d) => {
    for (const k of ['title', 'activeElement', 'contentType', 'characterSet', 'compatMode', 'referrer', 'hidden', 'visibilityState']) delete d[k];
    prop(d, 'title', () => { const t = d.querySelector('title'); return t ? t.textContent.replace(/[\t\n\f\r ]+/g, ' ').trim() : ''; }, (v) => { let t = d.querySelector('title'); if (!t) { if (!d.head) return; t = d.head.appendChild(d.createElement('title')); } t.textContent = String(v); });
    const fixed = (k, v) => prop(d, k, typeof v === 'function' ? v : () => v, () => {});
    fixed('hidden', false); fixed('visibilityState', 'visible'); fixed('characterSet', 'UTF-8'); fixed('charset', 'UTF-8'); fixed('inputEncoding', 'UTF-8'); fixed('contentType', 'text/html'); fixed('compatMode', () => { const t = d.firstChild; return !t || d.childNodes.some((n) => n.nodeType === 10) ? 'CSS1Compat' : 'BackCompat'; });
    fixed('referrer', () => ME[3] || g.__referrer || ''); fixed('scrollingElement', () => d.documentElement); fullscreenOf(d, fixed); fixed('pictureInPictureEnabled', false); fixed('pointerLockElement', null); fixed('lastModified', () => new Date().toLocaleString('en-US')); fixed('doctype', () => d.childNodes.find((n) => n.nodeType === 10) || null); fixed('timeline', () => timeline); fixed('featurePolicy', { allowsFeature: () => false, features: () => [], allowedFeatures: () => [], getAllowlistForFeature: () => [] }); fixed('prerendering', false); fixed('wasDiscarded', false);
    fixed('applets', () => asList([])); fixed('plugins', () => d.embeds);
    for (const k of ['forms', 'images', 'links', 'scripts', 'anchors', 'embeds']) { const get = Object.getOwnPropertyDescriptor(d, k).get; prop(d, k, () => { const l = get(); if (k === 'forms' || k === 'images') for (const e of l) for (const n of [e.id, e.getAttribute('name')]) if (n && !(n in l)) hide(l, n, e); return l; }); }
    d.dir = ''; d.designMode = 'off';
    const madeBefore = Object.create(null); // names that were found valid, scripts aside
    methods(d, {
      createElement(name, o) { name = String(name); if (madeBefore[name] === true && !o) return NP.createElement.call(this, name); if (!/^[A-Za-z_:][^\s/>\0]*$/.test(name)) throw new DOMException(`Failed to execute 'createElement' on 'Document': The tag name provided ('${name}') is not a valid name.`, 'InvalidCharacterError'); const e = NP.createElement.call(this, name); if (name === 'script' || e.localName === 'script') hide(e, '__made', true); else madeBefore[name] = true; if (o && o.is) e.setAttribute('is', o.is); return e; },
      createElementNS(ns, name) { ns = ns === null ? null : String(ns); name = String(name); const e = NP.createElement.call(d, name.replace(/^.*:/, '')); if (ns !== HTMLNS) rename(e, ns || '', name.replace(/^.*:/, '')); return e; },
      createAttribute: (n) => new Attr(String(n).toLowerCase(), ''), createAttributeNS: (ns, n) => new Attr(String(n), ''), createCDATASection: (t) => d.createTextNode(t), createProcessingInstruction: (t, x) => d.createComment(`?${t} ${x}`),
      createEvent(n) { const m = /^(html|svg)?events?$/i.test(n) ? 'Event' : /^customevent$/i.test(n) ? 'CustomEvent' : /^mouseevents?$/i.test(n) ? 'MouseEvent' : /^uievents?$/i.test(n) ? 'UIEvent' : /^keyboardevent$/i.test(n) ? 'KeyboardEvent' : /^messageevent$/i.test(n) ? 'MessageEvent' : /^focusevent$/i.test(n) ? 'FocusEvent' : /^(storage|touch|drag|hashchange|composition|beforeunload|device\w+)event$/i.test(n) ? 'Event' : null; if (!m) throw new DOMException(`Failed to execute 'createEvent' on 'Document': The provided event type ('${n}') is invalid.`, 'NotSupportedError'); return new g[m](''); },
      createRange: () => new Range(), createTreeWalker: (r, w, f) => new TreeWalker(r, w, f), createNodeIterator: (r, w, f) => new NodeIterator(r, w, f), createExpression: () => { throw new DOMException('XPath is not supported', 'NotSupportedError'); }, getSelection: () => selection,
      adoptNode(n) { if (isNode(n) && n.parentNode) n.parentNode.removeChild(n); return n; }, importNode(n, deep) { const r = n.cloneNode(!!deep); g.__upgradeTree(r); return r; },
      getElementsByName: (n) => d.querySelectorAll(`[name="${String(n).replace(/["\\]/g, '\\$&')}"]`), getElementsByTagNameNS: (ns, n) => d.getElementsByTagName(n),
      elementFromPoint(x, y) { return elementsAt(x, y)[0] || null; }, elementsFromPoint: elementsAt, caretRangeFromPoint: () => null,
      open(...a) { if (a.length > 2) return g.open(...a); if (d.readyState === 'loading') return d; written.clear(); return d; }, close() { written.end(); }, clear() {}, queryCommandSupported: () => false, queryCommandEnabled: () => false, queryCommandState: () => false, execCommand: () => false, exitPointerLock() {}, hasStorageAccess: () => Promise.resolve(true), requestStorageAccess: () => Promise.resolve(), getAnimations: () => [], startViewTransition: undefined,
      // While the page loads, written HTML lands behind the script that writes it; later there is no parser to take it,
      // unless the document was opened again (the document of a frame opens by itself).
      write(...parts) { const s = d.currentScript, html = parts.join(''); if (written.on || (d.readyState !== 'loading' && ME[0])) { written.add(html); return; } const to = s && s.isConnected ? s : null; const f = scriptsLive(d.createElement('div'), html); if (to) { const ref = to.__wrote && to.__wrote.isConnected ? to.__wrote : to; const last = f.lastChild; ref.parentNode.insertBefore(f, ref.nextSibling); if (last) hide(to, '__wrote', last); } else if (d.body && d.readyState === 'loading') d.body.appendChild(f); },
      writeln(...parts) { d.write(...parts, '\n'); }
    });
    delete d.startViewTransition;
    d.implementation = {
      hasFeature: () => true, createDocumentType: (n) => d.createComment(n),
      createHTMLDocument(title) { const x = otherDocument('text/html'); if (title !== undefined) { const t = d.createElement('title'); t.textContent = String(title); x.head.appendChild(t); } return x; },
      createDocument(ns, name) { const x = otherDocument('application/xml'); x.documentElement.remove(); if (name) x.appendChild(d.createElementNS(ns, name)); return x; }
    };
    const FS = class FontFaceSet extends ET { constructor() { super(); hide(this, '_s', new Set()); } get status() { return fontsLoading() ? 'loading' : 'loaded'; } get ready() { fontsLoading(); return fontsReady || (fontsReady = Promise.resolve(this)); } load(font, text) { if (!arguments.length) throw new TypeError("Failed to execute 'load' on 'FontFaceSet': 1 argument required, but only 0 present."); fontsLoading(String(font), text === undefined ? ' ' : String(text)); return new Promise((r) => { if (fontsHere) fontsAsked.push(r); else r([]); }); } check() { return !fontsLoading(); } add(f) { this._s.add(f); return this; } delete(f) { return this._s.delete(f); } clear() { this._s.clear(); } has(f) { return this._s.has(f); } get size() { return this._s.size; } forEach(f, s) { this._s.forEach(f, s); } values() { return this._s.values(); } [Symbol.iterator]() { return this._s.values(); } };
    handlers(FS.prototype, 'loading loadingdone loadingerror'); d.fonts = new FS();
  };
  // The fonts of the page come once some text needs them: `document.fonts.ready` waits for those on their way.
  const fontsHost = { ask: null };
  let fontsReady = null, fontsHere = null, fontsAsked = [];
  const fontsLoading = (font, text) => {
    const on = !!fontsHost.ask && fontsHost.ask(font, text);
    if (on && !fontsHere) {
      fontsReady = new Promise((r) => { fontsHere = r; });
      const set = g.document.fonts; task(() => dispatch(set, new Event('loading')));
    }
    return on;
  };
  g.__fontsDone = () => {
    if (!fontsHere || fontsHost.ask()) return;
    const set = g.document.fonts, here = fontsHere; fontsHere = null;
    for (const r of fontsAsked.splice(0)) r([]);
    // Who asked for a font hears of it first.
    Promise.resolve().then(() => {}).then(() => { dispatch(set, new Event('loadingdone')); here(set); });
  };
  // What `document.open` and `write` make of a document that is there already.
  const written = {
    on: false, text: '', any: false,
    clear() { this.on = true; this.any = false; this.text = ''; const d = g.document; for (const n of [...d.childNodes]) d.removeChild(n); },
    add(html) {
      if (!this.on) this.clear();
      this.text += html;
      // Half a tag or a script without its end waits for the rest.
      if (/<[a-z!/][^>]*$/i.test(this.text) || (this.text.match(/<script\b/gi) || []).length > (this.text.match(/<\/script/gi) || []).length) return;
      this.flush();
    },
    flush() {
      const d = g.document, html = this.text; this.text = '';
      if (!html && this.any) return;
      if (this.any && d.body) { d.body.appendChild(scriptsLive(d.createElement('div'), html)); return; }
      this.any = true;
      const x = new g.DOMParser().parseFromString(html, 'text/html'), root = x.documentElement;
      for (const s of root.querySelectorAll('script')) delete s.__ran;
      // `parseFromString` marks its scripts for good: the ones that are to run are made anew.
      for (const s of root.querySelectorAll('script')) { const c = d.createElement('script'); delete c.__made; for (const n of s.getAttributeNames()) c.setAttribute(n, s.getAttribute(n)); c.textContent = s.textContent; s.replaceWith(c); }
      d.appendChild(root);
    },
    end() {
      if (!this.on) return;
      this.flush(); this.on = false;
      task(() => { fireAt(g, 'load'); let e = null; try { e = g.frameElement; } catch (x) { /* the page around is another's */ } if (e) e.dispatchEvent(new e.ownerDocument.defaultView.Event('load')); });
    }
  };
  // Scripts in written HTML do run, unlike those of `innerHTML`.
  const scriptsLive = (holder, html) => { inner.set.call(holder, html); const f = g.document.createDocumentFragment(); while (holder.firstChild) f.appendChild(holder.firstChild); return f; };
  const elementsAt = (x, y) => {
    if (!(x >= 0 && y >= 0 && x <= g.innerWidth && y <= g.innerHeight)) return asList([]);
    let hit = g.__hit ? g.__hit(+x, +y, g.scrollY || 0) : null; const out = [];
    // The document knows only the host of what is hit in a shadow tree.
    for (let r; hit && (r = hit.getRootNode()).__host;) hit = r.__host;
    for (let n = hit; n; n = n.parentNode || n.__host) if (n.nodeType === 1) out.push(n);
    return asList(out);
  };
  // A document without a window (`DOMParser`, `createHTMLDocument`): its tree hangs in a fragment of the page's arena.
  const otherDocument = (type) => {
    const d = g.document, x = d.createDocumentFragment(), html = d.createElement('html');
    html.appendChild(d.createElement('head')); html.appendChild(d.createElement('body')); x.appendChild(html); hide(x, '__inert', true); hide(x, '__doc', true);
    const first = (n) => { const h = x.documentElement; return h ? [...h.children].find((c) => c.localName === n) || null : null; };
    prop(x, 'documentElement', () => x.childNodes.find(isEl) || null); prop(x, 'head', () => first('head')); prop(x, 'body', () => first('body'));
    prop(x, 'nodeType', () => 9); prop(x, 'nodeName', () => '#document'); prop(x, 'defaultView', () => null); prop(x, 'location', () => null); prop(x, 'readyState', () => 'complete'); prop(x, 'contentType', () => type); prop(x, 'URL', () => d.URL); prop(x, 'baseURI', () => { const b = x.querySelector('base[href]'); const p = b && parseUrl(b.getAttribute('href'), d.baseURI); return p ? p.href : d.baseURI; }); prop(x, 'cookie', () => '', () => {}); prop(x, 'implementation', () => d.implementation); prop(x, 'characterSet', () => 'UTF-8'); prop(x, 'compatMode', () => 'CSS1Compat');
    prop(x, 'title', () => { const t = x.querySelector('title'); return t ? t.textContent.trim() : ''; }, (v) => { let t = x.querySelector('title'); if (!t) t = x.head.appendChild(d.createElement('title')); t.textContent = v; });
    for (const [k, q] of [['scripts', 'script'], ['images', 'img'], ['forms', 'form'], ['links', 'a[href],area[href]'], ['styleSheets', 'style']]) prop(x, k, () => x.querySelectorAll(q));
    for (const k of ['createElement', 'createElementNS', 'createTextNode', 'createComment', 'createDocumentFragment', 'createAttribute', 'createEvent', 'createRange', 'createTreeWalker', 'createNodeIterator', 'importNode', 'adoptNode']) hide(x, k, (...a) => d[k](...a));
    hide(x, 'getElementById', (id) => x.querySelector(`[id="${String(id).replace(/["\\]/g, '\\$&')}"]`)); hide(x, 'getElementsByName', (n) => x.querySelectorAll(`[name="${String(n).replace(/["\\]/g, '\\$&')}"]`)); hide(x, 'hasFocus', () => false);
    hide(x, 'write', (h) => { x.body.appendChild(parseIn(x.body, h)); }); hide(x, 'open', () => { if (x.body) x.body.replaceChildren(); return x; }); hide(x, 'close', () => {});
    return x;
  };
  hide(g, 'DOMParser', class DOMParser {
    parseFromString(s, type) {
      if (!['text/html', 'text/xml', 'application/xml', 'application/xhtml+xml', 'image/svg+xml'].includes(type)) throw new TypeError(`Failed to execute 'parseFromString' on 'DOMParser': The provided value '${type}' is not a valid enum value of type SupportedType.`);
      const x = otherDocument(type), d = g.document; s = String(s);
      if (type === 'text/html') {
        const part = (n) => new RegExp(`<${n}(\\s[^>]*)?>`, 'i').exec(s);
        const html = part('html'), head = /<head(\s[^>]*)?>([\s\S]*?)<\/head\s*>/i.exec(s), body = part('body');
        let rest = s; if (body) rest = s.slice(body.index + body[0].length).replace(/<\/body\s*>[\s\S]*$/i, ''); else if (head) rest = s.slice(head.index + head[0].length); rest = rest.replace(/<!doctype[^>]*>|<\/?html(\s[^>]*)?>|<\/body\s*>/ig, '');
        const attrs = (el, m) => { if (!m || !m[1]) return; const t = d.createElement('div'); inner.set.call(t, `<i${m[1]}></i>`); for (const n of t.firstChild.getAttributeNames()) el.setAttribute(n, t.firstChild.getAttribute(n)); };
        attrs(x.documentElement, html); attrs(x.body, body);
        if (head) x.head.appendChild(parseIn(x.head, head[2]));
        const f = parseIn(x.body, rest);
        // What stands before the first content belongs to the head.
        if (!head && !body) while (f.firstChild && (/^(title|meta|link|base|style|script)$/.test(f.firstChild.localName || '') || (f.firstChild.nodeType === 3 && !f.firstChild.nodeValue.trim()))) x.head.appendChild(f.firstChild);
        x.body.appendChild(f);
      } else {
        x.documentElement.remove();
        // The HTML parser reads it: empty elements are closed first, names keep their case beside the tree.
        const h = d.createElement('div'); inner.set.call(h, s.replace(/<\?[\s\S]*?\?>|<!doctype[^>]*>/ig, '').replace(/<!\[CDATA\[([\s\S]*?)\]\]>/g, (m, t) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;')).replace(/<([\w:.-]+)((?:\s+[^\s=>/]+(?:\s*=\s*(?:"[^"]*"|'[^']*'))?)*)\s*\/>/g, '<$1$2></$1>'));
        const root = [...h.childNodes].find(isEl); if (root) { x.appendChild(root); for (const e of [root, ...root.querySelectorAll('*')]) if (type !== 'application/xhtml+xml' && e.namespaceURI === HTMLNS) rename(e, '', e.localName); }
        else { const e = d.createElement('parsererror'); e.textContent = 'error on line 1 at column 1: Document is empty'; x.appendChild(e); }
      }
      return x;
    }
  });
  hide(g, 'XMLSerializer', class XMLSerializer { serializeToString(n) { if (!isNode(n)) throw new TypeError("Failed to execute 'serializeToString' on 'XMLSerializer': parameter 1 is not of type 'Node'."); const x = n.nodeType === 9 || n.nodeType === 11 ? [...n.childNodes].map((c) => this.serializeToString(c)).join('') : n.nodeType === 3 ? n.nodeValue.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;') : n.nodeType === 8 ? `<!--${n.nodeValue}-->` : n.nodeType === 1 ? n.outerHTML : ''; return n.nodeType === 1 && n.namespaceURI === SVGNS && !/^<svg[^>]*\sxmlns=/i.test(x) ? x.replace(/^<([\w-]+)/, `<$1 xmlns="${SVGNS}"`) : x; } });

  // ---- walking the tree ----
  const NF = g.NodeFilter; Object.assign(NF, { SHOW_ATTRIBUTE: 2, SHOW_CDATA_SECTION: 8, SHOW_PROCESSING_INSTRUCTION: 64, SHOW_DOCUMENT: 256, SHOW_DOCUMENT_TYPE: 512, SHOW_DOCUMENT_FRAGMENT: 1024 });
  const judge = (w, n) => { if (!(w.whatToShow >>> 0 & 1 << n.nodeType - 1)) return 3; const f = w.filter; return !f ? 1 : +(typeof f === 'function' ? f(n) : f.acceptNode(n)); };
  class TreeWalker {
    constructor(root, what, filter) { need(root, 'createTreeWalker'); this.root = root; this.whatToShow = what === undefined || what === null ? 4294967295 : what >>> 0; this.filter = filter || null; this.currentNode = root; }
    parentNode() { let n = this.currentNode; while (n && n !== this.root) { n = n.parentNode; if (n && judge(this, n) === 1) return this.currentNode = n; } return null; }
    _child(first) { let n = first ? this.currentNode.firstChild : this.currentNode.lastChild; while (n) { const r = judge(this, n); if (r === 1) return this.currentNode = n; if (r === 3) { const c = first ? n.firstChild : n.lastChild; if (c) { n = c; continue; } } while (n) { const s = first ? n.nextSibling : n.previousSibling; if (s) { n = s; break; } const p = n.parentNode; if (!p || p === this.root || p === this.currentNode) return null; n = p; } } return null; }
    firstChild() { return this._child(true); } lastChild() { return this._child(false); }
    _sibling(next) { let n = this.currentNode; if (n === this.root) return null; for (;;) { let s = next ? n.nextSibling : n.previousSibling; while (s) { n = s; const r = judge(this, n); if (r === 1) return this.currentNode = n; s = next ? n.firstChild : n.lastChild; if (r === 2 || !s) s = next ? n.nextSibling : n.previousSibling; } n = n.parentNode; if (!n || n === this.root || judge(this, n) === 1) return null; } }
    nextSibling() { return this._sibling(true); } previousSibling() { return this._sibling(false); }
    nextNode() { let n = this.currentNode, r = 1; for (;;) { while (r !== 2 && n.firstChild) { n = n.firstChild; r = judge(this, n); if (r === 1) return this.currentNode = n; } let s = null; for (let t = n; t; t = t.parentNode) { if (t === this.root) return null; if (t.nextSibling) { s = t.nextSibling; break; } } if (!s) return null; n = s; r = judge(this, n); if (r === 1) return this.currentNode = n; } }
    previousNode() { let n = this.currentNode; while (n !== this.root) { let s = n.previousSibling; while (s) { n = s; let r = judge(this, n); while (r !== 2 && n.lastChild) { n = n.lastChild; r = judge(this, n); } if (r === 1) return this.currentNode = n; s = n.previousSibling; } if (n === this.root || !n.parentNode) return null; n = n.parentNode; if (judge(this, n) === 1) return this.currentNode = n; } return null; }
  }
  const following = (n, root) => { if (n.firstChild) return n.firstChild; for (; n && n !== root; n = n.parentNode) if (n.nextSibling) return n.nextSibling; return null; };
  const preceding = (n, root) => { if (n === root) return null; if (n.previousSibling) { n = n.previousSibling; while (n.lastChild) n = n.lastChild; return n; } return n.parentNode; };
  class NodeIterator {
    constructor(root, what, filter) { need(root, 'createNodeIterator'); this.root = root; this.whatToShow = what === undefined || what === null ? 4294967295 : what >>> 0; this.filter = filter || null; this.referenceNode = root; this.pointerBeforeReferenceNode = true; }
    nextNode() { let n = this.referenceNode, before = this.pointerBeforeReferenceNode; for (;;) { if (before) before = false; else { n = following(n, this.root); if (!n) return null; } if (judge(this, n) === 1) { this.referenceNode = n; this.pointerBeforeReferenceNode = false; return n; } } }
    previousNode() { let n = this.referenceNode, before = this.pointerBeforeReferenceNode; for (;;) { if (!before) before = true; else { n = preceding(n, this.root); if (!n) return null; } if (judge(this, n) === 1) { this.referenceNode = n; this.pointerBeforeReferenceNode = true; return n; } } }
    detach() {}
  }
  Object.assign(g, { TreeWalker, NodeIterator });

  // ---- ranges and the selection ----
  const size = (n) => n.nodeType === 3 || n.nodeType === 8 ? n.data.length : n.childNodes.length;
  const indexOf = (n) => { let i = 0; while ((n = n.previousSibling)) i++; return i; };
  const order = (an, ao, bn, bo) => { if (an === bn) return Math.sign(ao - bo); const p = an.compareDocumentPosition(bn); if (p & 16) { let c = bn; while (c.parentNode !== an) c = c.parentNode; return indexOf(c) < ao ? 1 : -1; } if (p & 8) return -order(bn, bo, an, ao); return p & 4 ? -1 : 1; };
  class Range {
    constructor() { const d = g.document; hide(this, '_s', [d, 0]); hide(this, '_e', [d, 0]); }
    get startContainer() { return this._s[0]; } get startOffset() { return Math.min(this._s[1], size(this._s[0])); } get endContainer() { return this._e[0]; } get endOffset() { return Math.min(this._e[1], size(this._e[0])); }
    get collapsed() { return this._s[0] === this._e[0] && this.startOffset === this.endOffset; }
    get commonAncestorContainer() { let n = this._s[0]; while (n && !n.contains(this._e[0])) n = n.parentNode; return n; }
    _at(n, o) { need(n, 'Range'); o = o >>> 0; if (o > size(n)) throw new DOMException(`The offset ${o} is larger than the node's length (${size(n)}).`, 'IndexSizeError'); return [n, o]; }
    setStart(n, o) { this._s = this._at(n, o); if (n.getRootNode() !== this._e[0].getRootNode() || order(n, o, ...this._e) > 0) this._e = this._s; }
    setEnd(n, o) { this._e = this._at(n, o); if (n.getRootNode() !== this._s[0].getRootNode() || order(...this._s, n, o) > 0) this._s = this._e; }
    setStartBefore(n) { this.setStart(n.parentNode, indexOf(n)); } setStartAfter(n) { this.setStart(n.parentNode, indexOf(n) + 1); } setEndBefore(n) { this.setEnd(n.parentNode, indexOf(n)); } setEndAfter(n) { this.setEnd(n.parentNode, indexOf(n) + 1); }
    collapse(start) { if (start) this._e = this._s; else this._s = this._e; }
    selectNode(n) { if (!n.parentNode) throw new DOMException('the given Node has no parent.', 'InvalidNodeTypeError'); const i = indexOf(n); this._s = [n.parentNode, i]; this._e = [n.parentNode, i + 1]; }
    selectNodeContents(n) { this._s = [n, 0]; this._e = [n, size(n)]; }
    cloneRange() { const r = new Range(); r._s = this._s; r._e = this._e; return r; } detach() {}
    compareBoundaryPoints(how, r) { const a = how === 0 || how === 3 ? this._s : this._e, b = how === 0 || how === 1 ? r._s : r._e; return order(...a, ...b); }
    comparePoint(n, o) { return order(n, o, ...this._s) < 0 ? -1 : order(n, o, ...this._e) > 0 ? 1 : 0; } isPointInRange(n, o) { return n.getRootNode() === this._s[0].getRootNode() && this.comparePoint(n, o) === 0; }
    intersectsNode(n) { const p = n.parentNode; if (!p) return true; const i = indexOf(n); return order(p, i, ...this._e) < 0 && order(p, i + 1, ...this._s) > 0; }
    // The text in the range, node by node: `(node, from, to)`; `whole` hears of nodes that lie in it completely.
    _texts() { const out = [], [sn, so] = [this.startContainer, this.startOffset], [en, eo] = [this.endContainer, this.endOffset]; const root = this.commonAncestorContainer; if (!root) return out; for (let n = root; n; n = following(n, root)) if (n.nodeType === 3 && this.intersectsNode(n) || (n.nodeType === 3 && (n === sn || n === en))) out.push([n, n === sn ? so : 0, n === en ? eo : n.data.length]); return out; }
    toString() { return this._texts().map(([n, a, b]) => n.data.slice(a, b)).join(''); }
    _content(take, copy) {
      const f = g.document.createDocumentFragment(), [sn, so, en, eo] = [this.startContainer, this.startOffset, this.endContainer, this.endOffset];
      if (this.collapsed) return f;
      if (sn === en && (sn.nodeType === 3 || sn.nodeType === 8)) { if (copy) { const c = sn.cloneNode(false); c.data = sn.data.slice(so, eo); f.appendChild(c); } if (take) sn.replaceData(so, eo - so, ''); return f; }
      const root = this.commonAncestorContainer, part = (n, to) => {
        // `n` lies partly in the range: a shallow copy with the part of its content that does.
        const c = copy ? n.cloneNode(false) : null;
        if (n.nodeType === 3 || n.nodeType === 8) { const a = n === sn ? so : 0, b = n === en ? eo : n.data.length; if (copy) { c.data = n.data.slice(a, b); to.appendChild(c); } if (take) n.replaceData(a, b - a, ''); return; }
        if (copy) to.appendChild(c); walk(n, c);
      }, walk = (n, to) => {
        const kids = [...n.childNodes].filter((k, i) => order(n, i, en, eo) < 0 && order(n, i + 1, sn, so) > 0 || (k.contains(sn) && k !== sn) || (k.contains(en) && k !== en) || k === sn && k.nodeType === 3 || k === en && k.nodeType === 3);
        for (const k of kids) { if (k.contains(sn) || k.contains(en)) part(k, to); else if (take && copy) to.appendChild(k); else if (take) k.remove(); else to.appendChild(k.cloneNode(true)); }
      };
      let at = null; if (take && sn !== root) { let c = sn; while (c.parentNode !== root) c = c.parentNode; at = [root, indexOf(c) + 1]; }
      walk(root, f); if (take) this._s = this._e = at || [sn, Math.min(so, size(sn))]; return f;
    }
    cloneContents() { return this._content(false, true); } extractContents() { return this._content(true, true); } deleteContents() { this._content(true, false); }
    insertNode(n) { let [c, o] = [this.startContainer, this.startOffset]; const was = this.collapsed; let ref; if (c.nodeType === 3) { ref = c.splitText(o); c = ref.parentNode; } else ref = c.childNodes[o] || null; const last = n.nodeType === 11 ? n.lastChild : n; c.insertBefore(n, ref); if (was && last) this._e = [c, indexOf(last) + 1]; }
    surroundContents(n) { const f = this.extractContents(); n.replaceChildren(); this.insertNode(n); n.appendChild(f); this.selectNode(n); }
    createContextualFragment(html) { let c = this._s[0]; if (c.nodeType !== 1) c = c.parentNode && c.parentNode.nodeType === 1 ? c.parentNode : g.document.body || g.document.createElement('body'); return scriptsLive(g.document.createElement(c.localName === 'html' ? 'body' : c.localName), String(html)); }
    getClientRects() { const l = [], seen = new Set(); for (const [n] of this._texts()) { const p = n.parentNode; if (p && p.nodeType === 1 && !seen.has(p) && g.__rect(p)) { seen.add(p); l.push(p.getBoundingClientRect()); } } return l; }
    getBoundingClientRect() { let l = this.getClientRects(); if (!l.length) { const c = this._s[0].nodeType === 1 ? this._s[0].childNodes[this.startOffset] || this._s[0] : this._s[0].parentNode; if (this.collapsed || !c || c.nodeType !== 1) return new DOMRect(); l = [c.getBoundingClientRect()]; } const x = Math.min(...l.map((r) => r.left)), y = Math.min(...l.map((r) => r.top)); return new DOMRect(x, y, Math.max(...l.map((r) => r.right)) - x, Math.max(...l.map((r) => r.bottom)) - y); }
  }
  for (const [i, k] of ['START_TO_START', 'START_TO_END', 'END_TO_END', 'END_TO_START'].entries()) { Range[k] = i; Range.prototype[k] = i; }
  tag(Range, 'Range');
  class Selection {
    constructor() { hide(this, '_r', null); hide(this, '_b', false); }
    get rangeCount() { return this._r ? 1 : 0; } get isCollapsed() { return !this._r || this._r.collapsed; } get type() { return !this._r ? 'None' : this._r.collapsed ? 'Caret' : 'Range'; } get direction() { return this._b ? 'backward' : this._r && !this._r.collapsed ? 'forward' : 'none'; }
    get anchorNode() { return this._r ? (this._b ? this._r.endContainer : this._r.startContainer) : null; } get anchorOffset() { return this._r ? (this._b ? this._r.endOffset : this._r.startOffset) : 0; } get focusNode() { return this._r ? (this._b ? this._r.startContainer : this._r.endContainer) : null; } get focusOffset() { return this._r ? (this._b ? this._r.startOffset : this._r.endOffset) : 0; }
    get baseNode() { return this.anchorNode; } get baseOffset() { return this.anchorOffset; } get extentNode() { return this.focusNode; } get extentOffset() { return this.focusOffset; }
    getRangeAt(i) { if (i || !this._r) throw new DOMException(`Failed to execute 'getRangeAt' on 'Selection': ${i} is not a valid index.`, 'IndexSizeError'); return this._r; }
    _set(r, back) { this._r = r; this._b = !!back; task(() => fireAt(g.document, 'selectionchange')); }
    addRange(r) { if (!this._r) this._set(r); } removeRange(r) { if (r === this._r) this._set(null); } removeAllRanges() { if (this._r) this._set(null); } empty() { this.removeAllRanges(); }
    collapse(n, o) { if (!n) return this.removeAllRanges(); const r = new Range(); r.setStart(n, o || 0); r.collapse(true); this._set(r); } setPosition(n, o) { this.collapse(n, o); }
    collapseToStart() { const r = this._r.cloneRange(); r.collapse(true); this._set(r); } collapseToEnd() { const r = this._r.cloneRange(); r.collapse(false); this._set(r); }
    setBaseAndExtent(an, ao, fn, fo) { const r = new Range(), back = order(an, ao, fn, fo) > 0; r.setStart(back ? fn : an, back ? fo : ao); r.setEnd(back ? an : fn, back ? ao : fo); this._set(r, back); }
    extend(n, o) { this.setBaseAndExtent(this.anchorNode, this.anchorOffset, n, o || 0); } selectAllChildren(n) { const r = new Range(); r.selectNodeContents(n); this._set(r); }
    containsNode(n, partly) { return !!this._r && this._r.intersectsNode(n) && (partly || this._r.comparePoint(n.parentNode, indexOf(n)) === 0); } deleteFromDocument() { if (this._r) this._r.deleteContents(); } modify() {}
    toString() { return this._r ? this._r.toString() : ''; }
  }
  tag(Selection, 'Selection'); const selection = new Selection(); hide(g, 'getSelection', () => selection); Object.assign(g, { Range, Selection, StaticRange: class StaticRange { constructor(o) { Object.assign(this, o); this.collapsed = o.startContainer === o.endContainer && o.startOffset === o.endOffset; } } });

  // ---- geometry ----
  class DOMRectReadOnly {
    constructor(x, y, w, h) { this.x = +x || 0; this.y = +y || 0; this.width = +w || 0; this.height = +h || 0; }
    get left() { return Math.min(this.x, this.x + this.width); } get top() { return Math.min(this.y, this.y + this.height); } get right() { return Math.max(this.x, this.x + this.width); } get bottom() { return Math.max(this.y, this.y + this.height); }
    toJSON() { const { x, y, width, height, top, right, bottom, left } = this; return { x, y, width, height, top, right, bottom, left }; }
    static fromRect(o) { o = o || {}; return new this(o.x, o.y, o.width, o.height); }
  }
  class DOMRect extends DOMRectReadOnly {}
  class DOMPointReadOnly { constructor(x, y, z, w) { this.x = +x || 0; this.y = +y || 0; this.z = +z || 0; this.w = w === undefined ? 1 : +w; } matrixTransform(m) { return new DOMPoint(m.a * this.x + m.c * this.y + m.e, m.b * this.x + m.d * this.y + m.f); } toJSON() { return { ...this }; } static fromPoint(o) { return new this(o.x, o.y, o.z, o.w); } }
  class DOMPoint extends DOMPointReadOnly {}
  class DOMMatrixReadOnly {
    constructor(v) {
      let m = [1, 0, 0, 1, 0, 0];
      if (typeof v === 'string' && v.trim() && v.trim() !== 'none') for (const [, f, args] of v.matchAll(/([a-zA-Z0-9]+)\(([^)]*)\)/g)) {
        const n = args.split(/[\s,]+/).filter(Boolean).map((x) => /rad$/.test(x) ? parseFloat(x) * 180 / Math.PI : /turn$/.test(x) ? parseFloat(x) * 360 : parseFloat(x)), r = (n[0] || 0) * Math.PI / 180;
        const t = f === 'matrix' ? n : f === 'matrix3d' ? [n[0], n[1], n[4], n[5], n[12], n[13]] : /^translate(3d)?$/.test(f) ? [1, 0, 0, 1, n[0], n[1] || 0] : f === 'translateX' ? [1, 0, 0, 1, n[0], 0] : f === 'translateY' ? [1, 0, 0, 1, 0, n[0]] : /^scale(3d)?$/.test(f) ? [n[0], 0, 0, n.length > 1 ? n[1] : n[0], 0, 0] : f === 'scaleX' ? [n[0], 0, 0, 1, 0, 0] : f === 'scaleY' ? [1, 0, 0, n[0], 0, 0] : /^rotateZ?$/.test(f) ? [Math.cos(r), Math.sin(r), -Math.sin(r), Math.cos(r), 0, 0] : f === 'skewX' ? [1, 0, Math.tan(r), 1, 0, 0] : f === 'skewY' ? [1, Math.tan(r), 0, 1, 0, 0] : null;
        if (t) m = mul(m, t);
      } else if (v && typeof v !== 'string') m = v.length === 16 ? [v[0], v[1], v[4], v[5], v[12], v[13]] : [...v].slice(0, 6);
      [this.a, this.b, this.c, this.d, this.e, this.f] = m;
    }
    get m11() { return this.a; } get m12() { return this.b; } get m21() { return this.c; } get m22() { return this.d; } get m41() { return this.e; } get m42() { return this.f; } get m33() { return 1; } get m44() { return 1; } get m13() { return 0; } get m14() { return 0; } get m23() { return 0; } get m24() { return 0; } get m31() { return 0; } get m32() { return 0; } get m34() { return 0; } get m43() { return 0; }
    get is2D() { return true; } get isIdentity() { return this.a === 1 && !this.b && !this.c && this.d === 1 && !this.e && !this.f; }
    _with(t) { return new DOMMatrix(mul([this.a, this.b, this.c, this.d, this.e, this.f], t)); }
    multiply(o) { return this._with([o.a, o.b, o.c, o.d, o.e, o.f]); } translate(x, y) { return this._with([1, 0, 0, 1, x || 0, y || 0]); } scale(x, y) { return this._with([x, 0, 0, y === undefined ? x : y, 0, 0]); } rotate(d) { const r = d * Math.PI / 180; return this._with([Math.cos(r), Math.sin(r), -Math.sin(r), Math.cos(r), 0, 0]); }
    inverse() { const { a, b, c, d, e, f } = this, t = a * d - b * c; return new DOMMatrix([d / t, -b / t, -c / t, a / t, (c * f - d * e) / t, (b * e - a * f) / t]); } transformPoint(p) { return new DOMPoint(p && p.x, p && p.y).matrixTransform(this); }
    toFloat32Array() { return new Float32Array([this.a, this.b, 0, 0, this.c, this.d, 0, 0, 0, 0, 1, 0, this.e, this.f, 0, 1]); } toString() { return `matrix(${this.a}, ${this.b}, ${this.c}, ${this.d}, ${this.e}, ${this.f})`; }
  }
  const mul = (m, t) => [m[0] * t[0] + m[2] * t[1], m[1] * t[0] + m[3] * t[1], m[0] * t[2] + m[2] * t[3], m[1] * t[2] + m[3] * t[3], m[0] * t[4] + m[2] * t[5] + m[4], m[1] * t[4] + m[3] * t[5] + m[5]];
  class DOMMatrix extends DOMMatrixReadOnly { multiplySelf(o) { return Object.assign(this, this.multiply(o)); } translateSelf(x, y) { return Object.assign(this, this.translate(x, y)); } scaleSelf(x, y) { return Object.assign(this, this.scale(x, y)); } rotateSelf(d) { return Object.assign(this, this.rotate(d)); } }
  Object.assign(g, { DOMRectReadOnly, DOMRect, DOMPointReadOnly, DOMPoint, DOMMatrixReadOnly, DOMMatrix, WebKitCSSMatrix: DOMMatrix });
  const box = NP.getBoundingClientRect;
  methods(NP, { getBoundingClientRect() { const b = box.call(this); return new DOMRect(b.x, b.y, b.width, b.height); }, getClientRects() { return this.nodeType === 1 && g.__rect(this) ? [this.getBoundingClientRect()] : []; } });
  for (const [k, side, over] of [['scrollWidth', 'width', 0], ['scrollHeight', 'height', 0]]) { const old = Object.getOwnPropertyDescriptor(NP, k).get; prop(NP, k, function () { if (this.nodeType !== 1) return undefined; if (this === g.document.documentElement || this === g.document.body) return Math.max(old.call(this), side === 'width' ? g.innerWidth : g.innerHeight); let m = old.call(this); if (!this.firstElementChild) return m; const o = this.getBoundingClientRect(); for (const c of this.children) { const r = c.getBoundingClientRect(); if (r.width || r.height) m = Math.max(m, Math.round(side === 'width' ? r.right - o.left : r.bottom - o.top)); } return m; }); }
  // The root's own box is the page; what fits into the window is its client size.
  for (const [k, w] of [['clientWidth', 'innerWidth'], ['clientHeight', 'innerHeight']]) { const old = Object.getOwnPropertyDescriptor(NP, k).get; prop(NP, k, function () { return this === g.document.documentElement ? g[w] : old.call(this); }); }

  // ---- the address and the history ----
  class Location { constructor() { throw new TypeError('Illegal constructor'); } }
  const loc = Object.create(Location.prototype); let here = { href: 'about:blank', protocol: 'about:', host: '', hostname: '', port: '', pathname: 'blank', search: '', hash: '', origin: 'null' }, placed = false;
  const go = (u) => {
    const p = parseUrl(String(u), g.document ? g.document.baseURI : here.href);
    if (!p) throw new DOMException(`Failed to set the 'href' property on 'Location': '${u}' is not a valid URL.`, 'SyntaxError');
    if (p.protocol === 'javascript:') return;
    // Only the fragment differs: the page stays, scrolls there and hears `hashchange`.
    if (p.hash && p.href.split('#')[0] === here.href.split('#')[0]) { if (p.href !== here.href) toFragment(p.href); else jump(p.hash); return; }
    g.__navigate(p.href);
  };
  const jump = (hash) => { const id = hash.slice(1); if (!id || !g.document) return; let e = g.document.getElementById(id); if (!e) try { e = g.document.getElementById(decodeURIComponent(id)); } catch (x) {} if (e) e.scrollIntoView(); };
  const toFragment = (href) => { const old = here.href; visit(null, href, false); task(() => { fireAt(g, 'popstate', g.PopStateEvent, { state: null }); fireAt(g, 'hashchange', g.HashChangeEvent, { oldURL: old, newURL: href }); }); jump(here.hash); };
  // The user followed a link to a place on this page; the window scrolls there itself.
  g.__fragment = (href) => { const old = here.href; if (href === old) return; visit(null, href, false); task(() => { fireAt(g, 'popstate', g.PopStateEvent, { state: null }); fireAt(g, 'hashchange', g.HashChangeEvent, { oldURL: old, newURL: href }); }); };
  const setHere = (href) => { const p = g.__urlParts(href); if (p) here = p; else here.href = href; };
  prop(loc, 'href', () => here.href, go);
  for (const k of ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash']) prop(loc, k, () => here[k] || '', (v) => { const u = new URL(here.href); u[k] = v; if (k === 'hash') { if (u.href !== here.href) toFragment(u.href); } else g.__navigate(u.href); });
  prop(loc, 'origin', () => here.origin); prop(loc, 'ancestorOrigins', () => ({ length: 0, item: () => null, contains: () => false }));
  methods(loc, { assign: go, replace: go, reload() { g.__navigate(here.href); }, toString: () => here.href, valueOf() { return this; } });
  tag(Location, 'Location'); hide(g, 'Location', Location);
  g.__setLocation = (parts) => { setHere(parts.href); entries[at].href = here.href; if (!placed) { placed = true; Object.defineProperty(g, 'location', { configurable: true, enumerable: true, get: () => loc, set: go }); } };

  // `pushState`, `replaceState`, `back` within the page. The host hears the new address (cookies, relative addresses, the bar).
  const entries = [{ href: here.href, state: null }]; let at = 0;
  const visit = (state, href, replace) => {
    const e = { href, state }; if (replace) entries[at] = e; else { entries.length = at + 1; entries.push(e); at++; }
    if (href !== here.href) { setHere(href); if (g.__setUrl) g.__setUrl(href); }
  };
  class History { constructor() { throw new TypeError('Illegal constructor'); } }
  // The functions work on the history they are called with, which may be that of another window: what a history can do
  // stays in its own window, checks included.
  const history = Object.create(History.prototype), ofHistory = (h) => { const o = h !== null && typeof h === 'object' ? h._ : null; if (!o || !o.move) throw new TypeError('Illegal invocation'); return o; };
  const change = (name, replace) => function (state, title, url) {
    const o = ofHistory(this); if (arguments.length < 2) throw new TypeError(`Failed to execute '${name}' on 'History': 2 arguments required, but only ${arguments.length} present.`);
    o.change(name, replace, state, url);
  };
  const changeHere = (name, replace, state, url) => {
    let href = here.href;
    if (url !== undefined && url !== null) {
      const p = parseUrl(String(url), g.document.baseURI);
      if (!p || p.origin !== here.origin || p.protocol !== here.protocol || (p.origin === 'null' && p.pathname !== here.pathname)) throw new DOMException(`Failed to execute '${name}' on 'History': A history state object with URL '${p ? p.href : url}' cannot be created in a document with origin '${here.origin}' and URL '${here.href}'.`, 'SecurityError');
      href = p.href;
    }
    visit(state === undefined ? null : clone(state), href, replace);
  };
  const move = (n) => { n = +n || 0; if (!n) { loc.reload(); return; } const to = at + n; if (to < 0 || to >= entries.length) { if (g.__historyGo) g.__historyGo(n); return; } task(() => { const old = here.href; at = to; const e = entries[at]; if (e.href !== old) { setHere(e.href); if (g.__setUrl) g.__setUrl(e.href); } fireAt(g, 'popstate', g.PopStateEvent, { state: e.state }); if (e.href !== old && e.href.split('#')[0] === old.split('#')[0]) fireAt(g, 'hashchange', g.HashChangeEvent, { oldURL: old, newURL: e.href }); }); };
  let restoration = 'auto';
  hide(history, '_', Object.freeze({ change: changeHere, move, length: () => entries.length, state: () => entries[at].state, restoration: (v) => { if (v === 'auto' || v === 'manual') restoration = v; return restoration; } }));
  methods(History.prototype, { pushState: change('pushState', false), replaceState: change('replaceState', true), back() { ofHistory(this).move(-1); }, forward() { ofHistory(this).move(1); }, go(n) { ofHistory(this).move(n); } });
  prop(History.prototype, 'length', function () { return ofHistory(this).length(); }); prop(History.prototype, 'state', function () { return ofHistory(this).state(); });
  prop(History.prototype, 'scrollRestoration', function () { return ofHistory(this).restoration(); }, function (v) { ofHistory(this).restoration(String(v)); });
  tag(History, 'History'); hide(g, 'History', History); prop(g, 'history', () => history);

  // ---- scrolling ----
  const aim = (x, y, by) => { if (x !== null && typeof x === 'object') return aim(x.left === undefined ? null : x.left, x.top === undefined ? null : x.top, by); return y === null || y === undefined || !Number.isFinite(+y) ? null : by ? (g.scrollY || 0) + +y : +y; };
  const scrollPage = (y) => {
    if (y === null) return; const max = Math.max(0, g.document.documentElement.scrollHeight - g.innerHeight); y = Math.max(0, Math.min(y, max));
    if (Math.abs(y - (g.scrollY || 0)) < 0.5) return;
    g.scrollY = g.pageYOffset = y; if (g.__scrollTo) g.__scrollTo(y); task(() => { g.__dispatch(g.document, 'scroll', false); });
  };
  const scrollTo = (x, y) => scrollPage(aim(x, y, false)), scrollBy = (x, y) => scrollPage(aim(x, y, true));
  methods(g, { scrollTo, scroll: scrollTo, scrollBy });
  const isRoot = (el) => el === g.document.documentElement || (el === g.document.body);
  prop(NP, 'scrollTop', function () { return isRoot(this) ? (this === g.document.body ? 0 : g.scrollY || 0) : g.__scrollOf && this.nodeType === 1 ? g.__scrollOf(this)[1] : 0; }, function (v) { v = +v || 0; if (isRoot(this)) scrollPage(v); else if (g.__scrollSet && g.__scrollSet(this, NaN, v)) task(() => fireAt(this, 'scroll')); });
  prop(NP, 'scrollLeft', function () { return isRoot(this) ? 0 : g.__scrollOf && this.nodeType === 1 ? g.__scrollOf(this)[0] : 0; }, function (v) { v = +v || 0; if (!isRoot(this) && g.__scrollSet && g.__scrollSet(this, v, NaN)) task(() => fireAt(this, 'scroll')); });
  const elScroll = (by) => function (x, y) { let l = x, t = y; if (x !== null && typeof x === 'object') { l = x.left; t = x.top; } if (t !== undefined) this.scrollTop = by ? this.scrollTop + +t : +t; if (l !== undefined) this.scrollLeft = by ? this.scrollLeft + +l : +l; };
  methods(NP, {
    scrollTo: elScroll(false), scroll: elScroll(false), scrollBy: elScroll(true),
    scrollIntoView(o) {
      if (!this.isConnected) return; const block = o === false ? 'end' : o && typeof o === 'object' ? o.block || 'start' : 'start', r = this.getBoundingClientRect(), vh = g.innerHeight;
      const top = r.top + (g.scrollY || 0); if (block === 'nearest' && r.top >= 0 && r.bottom <= vh) return;
      scrollPage(block === 'end' || (block === 'nearest' && r.top > 0) ? top + r.height - vh : block === 'center' ? top + r.height / 2 - vh / 2 : top);
    },
    scrollIntoViewIfNeeded() { this.scrollIntoView({ block: 'nearest' }); }
  });

  // ---- copies of values, messages between windows and ports ----
  const TYPED = Object.getPrototypeOf(Uint8Array);
  const clone = (v, given) => {
    const seen = new Map();
    const bad = (x) => { let s; try { s = typeof x === 'function' ? Function.prototype.toString.call(x) : isNode(x) ? `${Object.prototype.toString.call(x)}`.slice(8, -1) + ' object' : String(x); } catch (e) { s = '#<Object>'; } throw new DOMException(`Failed to execute 'structuredClone' on 'Window': ${s} could not be cloned.`, 'DataCloneError'); };
    const buffer = (b) => { let c = seen.get(b); if (!c) { c = b.slice(0); seen.set(b, c); } return c; };
    const copy = (x) => {
      if (typeof x === 'symbol' || typeof x === 'function') bad(x);
      if (x === null || typeof x !== 'object') return x;
      if (seen.has(x)) return seen.get(x);
      const put = (c) => { seen.set(x, c); return c; };
      if (Array.isArray(x)) { const c = put(new Array(x.length)); for (const k of Object.keys(x)) c[k] = copy(x[k]); return c; }
      if (x instanceof Date) return put(new Date(x.getTime())); if (x instanceof RegExp) return put(new RegExp(x.source, x.flags));
      if (x instanceof Map) { const c = put(new Map()); for (const [k, y] of [...x]) c.set(copy(k), copy(y)); return c; } if (x instanceof Set) { const c = put(new Set()); for (const y of [...x]) c.add(copy(y)); return c; }
      if (x instanceof ArrayBuffer) return buffer(x); if (x instanceof TYPED) return put(new x.constructor(buffer(x.buffer), x.byteOffset, x.length)); if (x instanceof DataView) return put(new DataView(buffer(x.buffer), x.byteOffset, x.byteLength));
      if (x instanceof Number || x instanceof String || x instanceof Boolean) return put(Object(x.valueOf()));
      if (x instanceof DOMException) return put(new DOMException(x.message, x.name));
      if (x instanceof Error) { const K = { EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError }[x.name] || Error, c = put(new K(x.message)); hide(c, 'stack', x.stack); if ('cause' in x) hide(c, 'cause', copy(x.cause)); return c; }
      if (x instanceof g.Blob || x instanceof g.MessagePort || (g.ImageData && x instanceof g.ImageData) || x instanceof DOMRectReadOnly) return x;
      if (isNode(x) || x === g || x instanceof Promise || x instanceof WeakMap || x instanceof WeakSet) bad(x);
      const c = put({}); for (const k of Object.keys(x)) c[k] = copy(x[k]); return c;
    };
    const r = copy(v); if (given) for (const b of given) if (b instanceof ArrayBuffer && b.transfer && !b.detached) b.transfer(); return r;
  };
  const transferOf = (t) => Array.isArray(t) ? t : t && t.transfer ? [...t.transfer] : [];
  hide(g, 'structuredClone', function structuredClone(v, o) { if (!arguments.length) throw new TypeError("Failed to execute 'structuredClone' on 'Window': 1 argument required, but only 0 present."); return clone(v, transferOf(o)); });
  hide(g, 'postMessage', (m, target, transfer) => {
    const o = target !== null && typeof target === 'object' ? target : { targetOrigin: target, transfer }, given = transferOf(o), data = clone(m, given); let to = o.targetOrigin === undefined ? '/' : String(o.targetOrigin);
    if (to === '/') to = originNow(); else if (to !== '*') { const p = parseUrl(to); if (!p) throw new DOMException(`Failed to execute 'postMessage' on 'Window': Invalid target origin '${to}' in a call to 'postMessage'.`, 'SyntaxError'); to = p.origin; }
    const origin = originNow(); task(() => { if (to === '*' || to === originNow()) fireAt(g, 'message', g.MessageEvent, { data, origin, source: g, ports: given.filter((p) => p instanceof MessagePort) }); });
  });
  class MessagePort extends ET {
    constructor() { super(); hide(this, '_o', null); hide(this, '_q', []); hide(this, '_go', false); hide(this, '_x', false); }
    postMessage(m, t) { const to = this._o, given = transferOf(t); if (!to || to._x || this._x) return; const e = [clone(m, given), given.filter((p) => p instanceof MessagePort)]; if (to._go) to._deliver(e); else to._q.push(e); }
    _deliver([data, ports]) { task(() => { if (!this._x) fireAt(this, 'message', g.MessageEvent, { data, ports }); }); }
    start() { if (this._go) return; this._go = true; for (const e of this._q.splice(0)) this._deliver(e); } close() { this._x = true; }
  }
  handlers(MessagePort.prototype, 'message messageerror'); tag(MessagePort, 'MessagePort');
  { const d = Object.getOwnPropertyDescriptor(MessagePort.prototype, 'onmessage'); prop(MessagePort.prototype, 'onmessage', d.get, function (v) { d.set.call(this, v); this.start(); }); }
  class MessageChannel { constructor() { this.port1 = new MessagePort(); this.port2 = new MessagePort(); this.port1._o = this.port2; this.port2._o = this.port1; } }
  const channels = new Map();
  class BroadcastChannel extends ET {
    constructor(name) { super(); this.name = String(name); const l = channels.get(this.name) || new Set(); channels.set(this.name, l); l.add(this); }
    postMessage(m) { const data = clone(m); for (const c of channels.get(this.name)) if (c !== this) task(() => { if (channels.get(this.name).has(c)) fireAt(c, 'message', g.MessageEvent, { data, origin: originNow() }); }); } close() { channels.get(this.name).delete(this); }
  }
  handlers(BroadcastChannel.prototype, 'message messageerror');
  Object.assign(g, { MessagePort, MessageChannel, BroadcastChannel });

  class MediaError { constructor() { throw new TypeError('Illegal constructor'); } } tag(MediaError, 'MediaError'); hide(g, 'MediaError', MediaError); ['MEDIA_ERR_ABORTED', 'MEDIA_ERR_NETWORK', 'MEDIA_ERR_DECODE', 'MEDIA_ERR_SRC_NOT_SUPPORTED'].forEach((k, i) => { MediaError[k] = MediaError.prototype[k] = i + 1; });

  // ---- IndexedDB: there is none; a request fails, as in a browser whose user has switched it off ----
  class IDBRequest extends ET { constructor() { super(); for (const [k, v] of [['readyState', 'pending'], ['error', null], ['source', null], ['transaction', null]]) hide(this, k, v); } get result() { if (this.readyState === 'pending') throw new DOMException("Failed to read the 'result' property from 'IDBRequest': The request has not finished.", 'InvalidStateError'); return undefined; } }
  handlers(IDBRequest.prototype, 'success error'); tag(IDBRequest, 'IDBRequest'); hide(g, 'IDBRequest', IDBRequest);
  class IDBOpenDBRequest extends IDBRequest {} handlers(IDBOpenDBRequest.prototype, 'blocked upgradeneeded'); tag(IDBOpenDBRequest, 'IDBOpenDBRequest'); hide(g, 'IDBOpenDBRequest', IDBOpenDBRequest);
  g.indexedDB.open = g.indexedDB.deleteDatabase = () => { const r = new IDBOpenDBRequest(); setTimeout(() => { r.readyState = 'done'; r.error = new DOMException('IndexedDB is not available', 'UnknownError'); fireAt(r, 'error', null, { bubbles: true, cancelable: true }); }, 0); return r; };

  // ---- storage ----
  const values = new WeakMap();
  class Storage {
    constructor() { throw new TypeError('Illegal constructor'); }
    get length() { return values.get(this).load().size; } key(i) { return [...values.get(this).load().keys()][i >>> 0] ?? null; } getItem(k) { return values.get(this).load().get(String(k)) ?? null; }
    setItem(k, v) { const s = values.get(this); k = String(k); v = String(v); const m = s.load(); if (m.get(k) === v) return; let n = k.length + v.length; for (const [a, b] of m) if (a !== k) n += a.length + b.length; if (n > 5242880) throw new DOMException(`Failed to execute 'setItem' on 'Storage': Setting the value of '${k}' exceeded the quota.`, 'QuotaExceededError'); m.set(k, v); s.save(); }
    removeItem(k) { const s = values.get(this); if (s.load().delete(String(k))) s.save(); } clear() { const s = values.get(this); s.load().clear(); s.save(); }
  }
  tag(Storage, 'Storage');
  const storage = (kind) => {
    let map = null, dirty = false, origin = '';
    const s = {
      load() { if (map && origin === originNow()) return map; origin = originNow(); map = new Map(); const t = g.__storeGet ? g.__storeGet(kind, origin) : ''; if (t) try { map = new Map(JSON.parse(t)); } catch (e) {} return map; },
      // Written once per turn, however often a page stores.
      save() { if (dirty || !g.__storeSet) return; dirty = true; const m = map, o = origin; Promise.resolve().then(() => { dirty = false; g.__storeSet(kind, o, JSON.stringify([...m])); }); }
    };
    const own = Object.create(Storage.prototype); values.set(own, s);
    const p = new Proxy(own, {
      get(t, k) { if (typeof k === 'symbol' || k in Storage.prototype) { const v = Reflect.get(t, k, t); return typeof v === 'function' && k !== 'constructor' ? v.bind(t) : v; } return s.load().get(k); },
      set(t, k, v) { if (typeof k === 'symbol') { t[k] = v; return true; } t.setItem(k, v); return true; },
      has(t, k) { return typeof k === 'string' && s.load().has(k) || k in t; }, deleteProperty(t, k) { t.removeItem(k); return true; }, ownKeys: () => [...s.load().keys()],
      getOwnPropertyDescriptor(t, k) { const v = typeof k === 'string' ? s.load().get(k) : undefined; return v === undefined ? undefined : { value: v, writable: true, enumerable: true, configurable: true }; }, defineProperty(t, k, d) { t.setItem(k, d.value); return true; }
    });
    values.set(p, s); return p;
  };
  g.Storage = Storage; const local1 = storage('local'), session = storage('session'); prop(g, 'localStorage', () => local1); prop(g, 'sessionStorage', () => session);

  // ---- CSS, styles ----
  // Whether property `p` can have the value `v`, for `el.style.width = v`; a property the browser does not know takes any.
  if (g.__cssSupports) {
    const known = new Map(), takes = new Map();
    g.__cssTakes = (p, v) => {
      if (p.startsWith('--')) return true;
      let k = known.get(p); if (k === undefined) known.set(p, k = g.__cssSupports(`(${p}: inherit)`));
      if (!k) return true;
      const key = p + ':' + v; let t = takes.get(key);
      if (t === undefined) { if (takes.size > 2000) takes.clear(); takes.set(key, t = g.__cssSupports(`(${p}: ${v})`)); }
      return t;
    };
  }
  const CSSNS = {
    escape(v) { v = String(v); let o = ''; for (let i = 0; i < v.length; i++) { const c = v.charCodeAt(i), ch = v[i]; if (c === 0) o += '\uFFFD'; else if (c < 32 || c === 127 || (c >= 48 && c <= 57 && (i === 0 || (i === 1 && v[0] === '-')))) o += `\\${c.toString(16)} `; else if (i === 0 && c === 45 && v.length === 1) o += '\\-'; else if (c >= 128 || c === 45 || c === 95 || /[0-9A-Za-z]/.test(ch)) o += ch; else o += '\\' + ch; } return o; },
    supports(a, b) { const q = b === undefined ? String(a) : `(${a}: ${b})`; return g.__cssSupports ? g.__cssSupports(q) || (b === undefined && g.__cssSupports(`(${q})`)) : true; }, registerProperty() {}
  };
  for (const u of ['px', 'em', 'rem', 'percent', 'vw', 'vh', 'deg', 's', 'ms', 'number', 'fr']) CSSNS[u] = (v) => ({ value: +v, unit: u, toString: () => v + (u === 'percent' ? '%' : u === 'number' ? '' : u) });
  hide(g, 'CSS', CSSNS);

  // ---- random numbers, digests ----
  class Crypto { constructor() { throw new TypeError('Illegal constructor'); } }
  const crypto = Object.create(Crypto.prototype);
  const viewOf = (v) => v instanceof ArrayBuffer ? new Uint8Array(v) : ArrayBuffer.isView(v) ? new Uint8Array(v.buffer, v.byteOffset, v.byteLength) : (() => { throw new TypeError("The provided value is not of type '(ArrayBuffer or ArrayBufferView)'."); })();
  methods(crypto, {
    getRandomValues(a) {
      if (!ArrayBuffer.isView(a) || a instanceof Float32Array || a instanceof Float64Array || a instanceof DataView) throw new DOMException("Failed to execute 'getRandomValues' on 'Crypto': The provided ArrayBufferView is of a type that is not an integer array type.", 'TypeMismatchError');
      if (a.byteLength > 65536) throw new DOMException(`Failed to execute 'getRandomValues' on 'Crypto': The ArrayBufferView's byte length (${a.byteLength}) exceeds the number of bytes of entropy available via this API (65536).`, 'QuotaExceededError');
      g.__random(viewOf(a)); return a;
    },
    randomUUID() { const b = crypto.getRandomValues(new Uint8Array(16)); b[6] = b[6] & 15 | 64; b[8] = b[8] & 63 | 128; const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join(''); return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`; }
  });
  const algorithm = (a) => String(a && a.name || a).toUpperCase(), unsupported = (n) => Promise.reject(new DOMException(`Failed to execute '${n}' on 'SubtleCrypto': Algorithm: Unrecognized name`, 'NotSupportedError'));
  class SubtleCrypto { constructor() { throw new TypeError('Illegal constructor'); } } const subtle = Object.create(SubtleCrypto.prototype), secrets = new WeakMap(); class CryptoKey {}
  methods(subtle, {
    async digest(a, data) { const bytes = viewOf(data).slice(), r = g.__digest(algorithm(a), bytes); if (!r) return unsupported('digest'); return r.buffer; },
    async importKey(format, data, a, extractable, usages) { if (format !== 'raw' || algorithm(a) !== 'HMAC') return unsupported('importKey'); const k = new CryptoKey(); Object.assign(k, { type: 'secret', extractable: !!extractable, algorithm: { name: 'HMAC', hash: { name: algorithm(a.hash) } }, usages: [...usages] }); secrets.set(k, viewOf(data).slice()); return k; },
    async sign(a, key, data) { const s = secrets.get(key); if (!s || algorithm(a) !== 'HMAC') return unsupported('sign'); const h = key.algorithm.hash.name, r = g.__digest(h, viewOf(data).slice(), s); if (!r) return unsupported('sign'); return r.buffer; },
    async verify(a, key, sig, data) { const r = new Uint8Array(await subtle.sign(a, key, data)), w = viewOf(sig); let d = r.length ^ w.length; for (let i = 0; i < r.length; i++) d |= r[i] ^ w[i]; return !d; },
    async exportKey(f, key) { if (f !== 'raw' || !key.extractable) throw new DOMException('key is not extractable', 'InvalidAccessError'); return secrets.get(key).slice().buffer; }
  });
  for (const k of ['encrypt', 'decrypt', 'generateKey', 'deriveKey', 'deriveBits', 'wrapKey', 'unwrapKey']) hide(subtle, k, () => unsupported(k));
  hide(crypto, 'subtle', subtle); prop(g, 'crypto', () => crypto); Object.assign(g, { Crypto, SubtleCrypto, CryptoKey });

  // ---- performance ----
  const start = Date.now(), now0 = g.performance.now, list = [], watchers = new Set();
  class PerformanceEntry { constructor(name, entryType, startTime, duration, more) { Object.assign(this, { name, entryType, startTime, duration }, more); } toJSON() { return { ...this }; } }
  class PerformanceMark extends PerformanceEntry { constructor(n, o) { super(String(n), 'mark', o && o.startTime !== undefined ? o.startTime : perf.now(), 0, { detail: o && o.detail !== undefined ? o.detail : null }); } }
  class PerformanceMeasure extends PerformanceEntry {}
  class PerformanceNavigationTiming extends PerformanceEntry {} class PerformanceResourceTiming extends PerformanceEntry {}
  class Performance extends ET { constructor() { if (!making) throw new TypeError('Illegal constructor'); super(); } }
  making = true; const perf = new Performance(); making = false;
  const timing = { navigationStart: start, unloadEventStart: 0, unloadEventEnd: 0, redirectStart: 0, redirectEnd: 0, fetchStart: start, domainLookupStart: start, domainLookupEnd: start, connectStart: start, connectEnd: start, secureConnectionStart: start, requestStart: start, responseStart: start, responseEnd: start, domLoading: start, domInteractive: 0, domContentLoadedEventStart: 0, domContentLoadedEventEnd: 0, domComplete: 0, loadEventStart: 0, loadEventEnd: 0 };
  const nav = new PerformanceNavigationTiming('', 'navigation', 0, 0, { initiatorType: 'navigation', nextHopProtocol: 'h2', type: 'navigate', redirectCount: 0, activationStart: 0, workerStart: 0, transferSize: 0, encodedBodySize: 0, decodedBodySize: 0, serverTiming: [], renderBlockingStatus: 'non-blocking', responseStatus: 200 });
  for (const k of Object.keys(timing)) if (k !== 'navigationStart') prop(nav, k, () => timing[k] ? timing[k] - start : 0);
  prop(nav, 'name', () => here.href); prop(nav, 'duration', () => nav.loadEventEnd); nav.toJSON = () => { const o = {}; for (const k in nav) if (k !== 'toJSON') o[k] = nav[k]; return o; }; hide(nav, 'toJSON', nav.toJSON);
  const added = (e) => { list.push(e); for (const w of watchers) if (w.types.has(e.entryType)) w.tell(e); return e; };
  const markAt = (v, dflt) => { if (v === undefined || v === null) return dflt; if (typeof v === 'number') return v; for (let i = list.length - 1; i >= 0; i--) if (list[i].entryType === 'mark' && list[i].name === String(v)) return list[i].startTime; if (v in timing) return timing[v] ? timing[v] - start : 0; throw new DOMException(`Failed to execute 'measure' on 'Performance': The mark '${v}' does not exist.`, 'SyntaxError'); };
  const byTime = (l) => l.sort((a, b) => a.startTime - b.startTime), dropType = (t) => (n) => { for (let i = list.length - 1; i >= 0; i--) if (list[i].entryType === t && (n === undefined || list[i].name === n)) list.splice(i, 1); };
  methods(perf, {
    now: now0, mark: (n, o) => { if (sayMark) sayMark(n); return added(new PerformanceMark(n, o)); },
    measure(n, a, b) { let from, to, detail = null; if (a !== null && typeof a === 'object') { detail = a.detail === undefined ? null : a.detail; to = a.end !== undefined ? markAt(a.end) : a.duration !== undefined && a.start !== undefined ? markAt(a.start) + a.duration : perf.now(); from = a.start !== undefined ? markAt(a.start) : a.duration !== undefined ? to - a.duration : 0; } else { from = markAt(a, 0); to = markAt(b, perf.now()); } return added(new PerformanceMeasure(String(n), 'measure', from, to - from, { detail })); },
    clearMarks: dropType('mark'), clearMeasures: dropType('measure'), clearResourceTimings() {}, setResourceTimingBufferSize() {},
    getEntries: () => byTime([nav, ...list]), getEntriesByType: (t) => t === 'navigation' ? [nav] : byTime(list.filter((e) => e.entryType === t)), getEntriesByName: (n, t) => perf.getEntries().filter((e) => e.name === n && (t === undefined || e.entryType === t)),
    toJSON: () => ({ timeOrigin: start, timing, navigation })
  });
  const navigation = { type: 0, redirectCount: 0, TYPE_NAVIGATE: 0, TYPE_RELOAD: 1, TYPE_BACK_FORWARD: 2, TYPE_RESERVED: 255 };
  Object.assign(perf, { timing, timeOrigin: start, navigation, eventCounts: new Map(), memory: { jsHeapSizeLimit: 4294705152, totalJSHeapSize: 50000000, usedJSHeapSize: 40000000 } });
  handlers(Performance.prototype, 'resourcetimingbufferfull'); prop(g, 'performance', () => perf, (v) => Object.defineProperty(g, 'performance', { value: v, writable: true, configurable: true }));
  class PerformanceObserverEntryList { constructor(l) { hide(this, '_l', l); } getEntries() { return this._l.slice(); } getEntriesByType(t) { return this._l.filter((e) => e.entryType === t); } getEntriesByName(n, t) { return this._l.filter((e) => e.name === n && (t === undefined || e.entryType === t)); } }
  class PerformanceObserver {
    constructor(cb) { if (typeof cb !== 'function') throw new TypeError("Failed to construct 'PerformanceObserver': parameter 1 is not of type 'Function'."); hide(this, 'cb', cb); hide(this, 'types', new Set()); hide(this, 'due', []); }
    observe(o) { const t = o && (o.entryTypes || (o.type ? [o.type] : null)); if (!t) throw new TypeError("Failed to execute 'observe' on 'PerformanceObserver': An observe() call must include either entryTypes or type arguments."); for (const x of t) this.types.add(x); watchers.add(this); if (o.buffered) for (const e of perf.getEntries()) if (t.includes(e.entryType)) this.tell(e); }
    tell(e) { this.due.push(e); if (this.due.length === 1) task(() => { const l = this.takeRecords(); if (l.length) this.cb(new PerformanceObserverEntryList(l), this); }); }
    disconnect() { watchers.delete(this); this.types.clear(); this.due.length = 0; } takeRecords() { return this.due.splice(0); }
  }
  PerformanceObserver.supportedEntryTypes = Object.freeze(['mark', 'measure', 'navigation']); hide(PerformanceObserver.prototype, 'tell', PerformanceObserver.prototype.tell);
  Object.assign(g, { Performance, PerformanceEntry, PerformanceMark, PerformanceMeasure, PerformanceNavigationTiming, PerformanceResourceTiming, PerformanceObserver, PerformanceObserverEntryList });
  // Called while the page finishes loading: what `performance.timing` says.
  g.__loadStage = (...keys) => { for (const k of keys) timing[k] = Date.now(); };

  // ---- frames: all callbacks of one frame in one go, with one time that fits `performance.now()` ----
  let frame = null, frameId = 0;
  g.requestAnimationFrame = (f) => { if (typeof f !== 'function') throw new TypeError("Failed to execute 'requestAnimationFrame' on 'Window': The callback provided as parameter 1 is not a function."); if (!frame) { frame = new Map(); task(runFrame, 16); } frame.set(++frameId, f); return frameId; };
  g.cancelAnimationFrame = (id) => { if (frame) frame.delete(id); if (running) running.delete(id); };
  let running = null;
  const runFrame = () => { running = frame; frame = null; const t = perf.now(); for (const [id, f] of running) { if (!running.has(id)) continue; try { f(t); } catch (e) { report(e); } } running = null; };
  g.requestIdleCallback = (f) => task(() => { const end = perf.now() + 10; f({ didTimeout: false, timeRemaining: () => Math.max(0, end - perf.now()) }); }, 1);

  // ---- animations of scripts: they run for their time and end; what lies between is not drawn yet ----
  class AnimationTimeline { get currentTime() { return perf.now(); } } class DocumentTimeline extends AnimationTimeline {} const timeline = new DocumentTimeline();
  const camel = (k) => k === 'float' ? 'cssFloat' : k.replace(/-([a-z])/g, (m, c) => c.toUpperCase());
  class AnimationEffect { getTiming() { return { ...this._t }; } updateTiming(t) { Object.assign(this._t, t); } getComputedTiming() { const t = this._t, d = +t.duration || 0; return { ...t, duration: d, activeDuration: d * t.iterations, endTime: t.delay + d * t.iterations + t.endDelay, localTime: null, progress: null, currentIteration: null }; } }
  class KeyframeEffect extends AnimationEffect {
    constructor(target, frames, o) { super(); if (target instanceof KeyframeEffect) { o = target._t; frames = target._f; target = target.target; } this.target = target || null; hide(this, '_t', { delay: 0, endDelay: 0, fill: 'auto', iterationStart: 0, iterations: 1, duration: 'auto', direction: 'normal', easing: 'linear', ...(typeof o === 'number' ? { duration: o } : o) }); this.pseudoElement = o && o.pseudoElement || null; this.composite = o && o.composite || 'replace'; this.setKeyframes(frames); }
    setKeyframes(f) { let l = []; if (Array.isArray(f)) l = f.map((x) => ({ ...x })); else if (f) for (const k of Object.keys(f)) { const v = Array.isArray(f[k]) ? f[k] : [f[k]]; v.forEach((x, i) => { (l[i] || (l[i] = {}))[k] = x; }); } hide(this, '_f', l); }
    getKeyframes() { const l = this._f, n = l.length; return l.map((x, i) => ({ offset: null, easing: 'linear', composite: 'auto', computedOffset: x.offset != null ? x.offset : n < 2 ? 1 : i / (n - 1), ...x })); }
  }
  const lively = new Set();
  class Animation extends ET {
    constructor(effect, tl) { super(); this.effect = effect || null; this.timeline = tl === undefined ? timeline : tl; this.id = ''; hide(this, '_state', 'idle'); hide(this, '_rate', 1); hide(this, '_from', null); hide(this, '_hold', null); hide(this, '_timer', 0); this.ready = Promise.resolve(this); this._fresh(); }
    _fresh() { let r, j; const p = new Promise((a, b) => { r = a; j = b; }); p.catch(() => {}); hide(this, '_fin', { p, r, j }); }
    get finished() { return this._fin.p; } get pending() { return false; } get playState() { return this._state; } get replaceState() { return 'active'; }
    get _end() { return this.effect ? this.effect.getComputedTiming().endTime : 0; }
    get startTime() { return this._from; } set startTime(v) { this._from = v; } get playbackRate() { return this._rate; } set playbackRate(v) { this.updatePlaybackRate(v); } updatePlaybackRate(v) { const t = this.currentTime; this._rate = +v; if (t !== null) this.currentTime = t; }
    get currentTime() { return this._hold !== null ? this._hold : this._from === null ? null : (perf.now() - this._from) * this._rate; }
    set currentTime(v) { if (this._state === 'running') { this._from = perf.now() - v / (this._rate || 1); this._plan(); } else this._hold = v; }
    _plan() { g.clearTimeout(this._timer); const left = (this._rate < 0 ? this.currentTime : this._end - this.currentTime) / Math.abs(this._rate || 1); if (this._rate && Number.isFinite(left)) this._timer = task(() => this.finish(), Math.max(0, left)); }
    play() { if (this._state === 'finished') this._fresh(); const t = this._hold !== null && this._state === 'paused' ? this._hold : this._rate < 0 ? this._end : 0; this._hold = null; this._from = perf.now() - t / (this._rate || 1); this._state = 'running'; lively.add(this); this._plan(); }
    pause() { this._hold = this.currentTime || 0; this._state = 'paused'; g.clearTimeout(this._timer); } reverse() { this._rate = -this._rate; this.play(); } persist() {}
    finish() { g.clearTimeout(this._timer); if (this._state === 'finished') return; if (this._end === Infinity && this._rate > 0) throw new DOMException("Failed to execute 'finish' on 'Animation': Cannot finish Animation with an infinite target effect end.", 'InvalidStateError'); this._hold = this._rate < 0 ? 0 : this._end; this._state = 'finished'; lively.delete(this); if (this.effect && /^(forwards|both)$/.test(this.effect._t.fill)) this.commitStyles(); this._fin.r(this); task(() => fireAt(this, 'finish')); }
    cancel() { g.clearTimeout(this._timer); if (this._state === 'idle') return; const was = this._state; this._state = 'idle'; this._hold = this._from = null; lively.delete(this); if (was !== 'finished') { this._fin.j(new DOMException('The user aborted a request.', 'AbortError')); this._fresh(); } task(() => fireAt(this, 'cancel')); }
    commitStyles() { const e = this.effect, style = e && e.target && inlineStyle.call(e.target), f = e && e._f[this._rate < 0 || e._t.direction === 'reverse' ? 0 : e._f.length - 1]; if (!f || !e.target) return; for (const k of Object.keys(f)) if (!/^(offset|easing|composite|computedOffset)$/.test(k)) if (k.startsWith('--')) style.setProperty(k, f[k]); else style[camel(k)] = f[k]; }
  }
  handlers(Animation.prototype, 'finish cancel remove');
  methods(NP, { animate(frames, o) { const a = new Animation(new KeyframeEffect(this, frames, o)); if (o && o.id) a.id = o.id; a.play(); return a; }, getAnimations() { return [...lively].filter((a) => a.effect && a.effect.target === this); } });
  Object.assign(g, { AnimationTimeline, DocumentTimeline, AnimationEffect, KeyframeEffect, Animation });

  // ---- what is watched after a layout: sizes and places ----
  const px = (v) => parseFloat(v) || 0;
  const sizes = new Set(), sights = new Set(); let due = false, looked = 0;
  const edge = (el, cs, side) => px(cs.getPropertyValue(`padding-${side}`)) + px(cs.getPropertyValue(`border-${side}-width`));
  const contentOf = (el, r) => { const cs = g.getComputedStyle(el), l = edge(el, cs, 'left'), t = edge(el, cs, 'top'); return new DOMRectReadOnly(px(cs.getPropertyValue('padding-left')), px(cs.getPropertyValue('padding-top')), Math.max(0, r.width - l - edge(el, cs, 'right')), Math.max(0, r.height - t - edge(el, cs, 'bottom'))); };
  class ResizeObserverEntry {} class ResizeObserverSize {}
  class ResizeObserver {
    constructor(cb) { if (typeof cb !== 'function') throw new TypeError("Failed to construct 'ResizeObserver': parameter 1 is not of type 'Function'."); hide(this, 'cb', cb); hide(this, 'on', new Map()); }
    observe(el) { if (!isNode(el) || el.nodeType !== 1) throw new TypeError("Failed to execute 'observe' on 'ResizeObserver': parameter 1 is not of type 'Element'."); this.on.set(el, null); sizes.add(this); lookSoon(); }
    unobserve(el) { this.on.delete(el); if (!this.on.size) sizes.delete(this); } disconnect() { this.on.clear(); sizes.delete(this); }
  }
  const lookSizes = () => {
    for (const o of [...sizes]) {
      const told = [];
      for (const [el, was] of o.on) {
        const b = el.isConnected && g.__rect(el), w = b ? b[2] : 0, h = b ? b[3] : 0; if (was ? was[0] === w && was[1] === h : !b && was === null && !el.isConnected) continue;
        o.on.set(el, [w, h]); const r = { width: w, height: h }, c = b ? contentOf(el, r) : new DOMRectReadOnly(), one = (x) => [Object.assign(new ResizeObserverSize(), { inlineSize: x.width, blockSize: x.height })];
        told.push(Object.assign(new ResizeObserverEntry(), { target: el, contentRect: c, borderBoxSize: one(r), contentBoxSize: one(c), devicePixelContentBoxSize: one(c) }));
      }
      if (told.length) { try { o.cb.call(o, told, o); } catch (e) { report(e); } g.__runJobs(); }
    }
  };
  const IEP = {}; class IntersectionObserverEntry { constructor(o) { hide(this, '_', o || {}); } } for (const k of ['time', 'rootBounds', 'boundingClientRect', 'intersectionRect', 'isIntersecting', 'intersectionRatio', 'target']) prop(IntersectionObserverEntry.prototype, k, function () { return this._[k]; }); void IEP;
  const margins = (s) => { const m = String(s || '0px').trim().split(/\s+/).map((x) => { const y = /^(-?\d*\.?\d+)(px|%)?$/.exec(x); if (!y || (!y[2] && +y[1])) throw new DOMException("Failed to construct 'IntersectionObserver': rootMargin must be specified in pixels or percent.", 'SyntaxError'); return [+y[1], y[2] || 'px']; }); return [m[0], m[1] || m[0], m[2] || m[0], m[3] || m[1] || m[0]]; };
  class IntersectionObserver {
    constructor(cb, o) {
      if (typeof cb !== 'function') throw new TypeError("Failed to construct 'IntersectionObserver': parameter 1 is not of type 'Function'."); o = o || {};
      const m = margins(o.rootMargin), t = (Array.isArray(o.threshold) ? o.threshold : [o.threshold || 0]).map(Number).sort((a, b) => a - b); if (t.some((x) => !(x >= 0 && x <= 1))) throw new RangeError("Failed to construct 'IntersectionObserver': Threshold values must be numbers between 0 and 1");
      hide(this, 'cb', cb); hide(this, 'm', m); hide(this, 'on', new Map()); hide(this, 'q', []); this.root = o.root || null; this.rootMargin = m.map((x) => x.join('')).join(' '); this.thresholds = Object.freeze(t.length ? t : [0]); this.delay = 0; this.trackVisibility = false;
    }
    observe(el) { if (!isNode(el) || el.nodeType !== 1) throw new TypeError("Failed to execute 'observe' on 'IntersectionObserver': parameter 1 is not of type 'Element'."); if (this.on.has(el)) return; this.on.set(el, -1); sights.add(this); lookSoon(); }
    unobserve(el) { this.on.delete(el); this.q = this.q.filter((e) => e.target !== el); if (!this.on.size) sights.delete(this); } disconnect() { this.on.clear(); this.q.length = 0; sights.delete(this); } takeRecords() { return this.q.splice(0); }
  }
  const lookSights = () => {
    const vw = g.innerWidth, vh = g.innerHeight, sx = g.scrollX || 0, sy = g.scrollY || 0, time = perf.now();
    for (const o of [...sights]) {
      const inRoot = o.root && o.root.nodeType === 1, rr = inRoot ? g.__rect(o.root) : null, w = rr ? rr[2] : vw, h = rr ? rr[3] : vh, x0 = rr ? rr[0] - sx : 0, y0 = rr ? rr[1] - sy : 0;
      const by = (i, n) => o.m[i][1] === '%' ? o.m[i][0] * n / 100 : o.m[i][0], top = y0 - by(0, h), right = x0 + w + by(1, w), bottom = y0 + h + by(2, h), left = x0 - by(3, w);
      for (const [el, was] of o.on) {
        const b = el.isConnected && (!inRoot || o.root.contains(el)) ? g.__rect(el) : null;
        let on = false, ratio = 0, l = 0, t = 0, r = 0, bt = 0, ex = 0, ey = 0;
        if (b) { ex = b[0] - sx; ey = b[1] - sy; l = Math.max(left, ex); t = Math.max(top, ey); r = Math.min(right, ex + b[2]); bt = Math.min(bottom, ey + b[3]); on = r >= l && bt >= t; const area = b[2] * b[3]; ratio = on ? area ? Math.min(1, (r - l) * (bt - t) / area) : 1 : 0; }
        let step = 0; if (on) { step = 1; for (const x of o.thresholds) if (ratio >= x) step++; }
        if (step === was) continue; o.on.set(el, step);
        // An element that reaches no threshold does not count as intersecting (`threshold: 0.5`, a tenth in sight).
        const yes = step > 1; if (!yes && was === 1) continue;
        o.q.push(new IntersectionObserverEntry({ time, target: el, isIntersecting: yes, intersectionRatio: ratio, boundingClientRect: b ? new DOMRectReadOnly(ex, ey, b[2], b[3]) : new DOMRectReadOnly(), intersectionRect: on ? new DOMRectReadOnly(l, t, r - l, bt - t) : new DOMRectReadOnly(), rootBounds: new DOMRectReadOnly(left, top, right - left, bottom - top) }));
      }
    }
    for (const o of [...sights]) if (o.q.length) { try { o.cb.call(o, o.takeRecords(), o); } catch (e) { report(e); } g.__runJobs(); }
  };
  // Right after a change the places are old, and asking would lay the page out just for this. The layout that comes
  // after the scripts anyway is waited for (not for ever: a page may change something every time).
  const lookDue = () => { if (due) lookAll(); }, oldPlaces = g.__placesOld; delete g.__placesOld; let waited = 0;
  const lookAll = () => { if (waited < 3 && oldPlaces()) { waited++; due = true; task(lookDue, 4); return; } waited = 0; due = false; if (sizes.size) lookSizes(); if (sights.size) lookSights(); looked = Date.now(); };
  const lookSoon = () => { if (due || !(sizes.size || sights.size)) return; due = true; task(lookDue); };
  g.__layoutDone = () => { if (due) task(lookDue); else lookSoon(); if (g.__fullscreenCheck) g.__fullscreenCheck(); };
  // Looked at before any timer of the page gets its turn; while the page glides, right after the scroll event.
  const timers = g.__runTimers; g.__runTimers = (now, limit) => { if (due) lookAll(); return timers(now, limit); };
  for (const name of ['__dispatch', '__dispatchEx']) { const send = g[name]; g[name] = (t, type, ...rest) => { if (type === 'keydown' && !(rest[2] && rest[2].key === 'Escape')) activate(); const moved = type === 'scroll' || type === 'resize'; if (moved) lookSoon(); const r = send(t, type, ...rest); if (moved && due && Date.now() - looked >= 120) lookAll(); return r; }; }
  Object.assign(g, { ResizeObserver, ResizeObserverEntry, ResizeObserverSize, IntersectionObserver, IntersectionObserverEntry });

  // ---- `onclick="…"` in the page's HTML: made into a function when the event first gets there ----
  // `dispatch` asks for each node on the way; the handler takes the place of the property (`el.onclick`).
  const inlineSet = g.__setInline; delete g.__setInline; if (inlineSet) inlineSet((target, path, ev, hit) => {
    // Without shadow trees the way itself says who has the attribute.
    if (hit !== undefined) { if (hit !== null) for (const el of hit) handlerOf(el, ev.type); if (inlined) for (let q = 0; q < path.length && (q === 0 || ev.bubbles); q++) if (path[q].__inl) handlerOf(path[q], ev.type); return; }
    if (target.nodeType !== 1) { if (!ev.bubbles) return; path = path.slice(1); target = path[0]; if (!target || target.nodeType !== 1) return; }
    // Those with the attribute now, and those a function was made for (the attribute may be gone).
    const now = having.call(target, 'on' + ev.type, ev.bubbles); if (now) now.forEach((el) => handlerOf(el, ev.type));
    if (inlined) for (let q = 0; q < path.length && (q === 0 || ev.bubbles); q++) if (path[q].__inl) handlerOf(path[q], ev.type);
  });
  let inlined = false;
  const handlerOf = (el, type) => {
    const code = el.getAttribute('on' + type), was = el.__inl && el.__inl[type];
    if (was === undefined ? code === null : was === code) return;
    if (!el.__inl) hide(el, '__inl', {}); el.__inl[type] = code; inlined = true;
    let f = null; if (code !== null && !g.__noScripts) try { f = new Function('__el', `with (document) with (__el.form || {}) with (__el) return function on${type}(event) {\n${code}\n}`)(el); } catch (e) { report(e); }
    el['on' + type] = f;
  };

  // An element is a global by its `id` (some also by `name`) where the page has no variable of that name.
  {
    const WP = Object.create(ET.prototype); Object.defineProperty(WP, Symbol.toStringTag, { value: 'Window', configurable: true });
    const find = (k) => { if (typeof k !== 'string' || k === 'document' || !k || k.startsWith('__')) return null; const d = g.document; if (!d) return null; if (/^\d+$/.test(k)) return frameAt(+k); const e = d.getElementById(k); if (e || !/^[\w$-]+$/.test(k)) return e; const n = g.__byName(k); return n && n.localName === 'iframe' ? n.contentWindow : n; };
    Object.setPrototypeOf(g, new Proxy(WP, { get(t, k, r) { if (k in t) return Reflect.get(t, k, r); const e = find(k); return e === null ? undefined : e; }, has(t, k) { return k in t || find(k) !== null; } }));
  }
  hide(g, '__scriptsBelow', true);
  // What no script caught: `window.onerror` and `error` listeners hear of it first, then the console.
  let telling = false;
  const toConsole = g.__reportError;
  const tellPage = (e) => {
    if (!telling) { telling = true; try { const at = /(\S+?):(\d+):(\d+)\)?$/m.exec(String(e && e.stack || '')) || []; if (!fireAt(g, 'error', g.ErrorEvent, { message: `Uncaught ${e}`, filename: (at[1] || '').replace(/^\(/, ''), lineno: +at[2] || 0, colno: +at[3] || 0, error: e, cancelable: true })) return true; } finally { telling = false; } }
    return false;
  };
  g.__reportError = (e) => { if (!tellPage(e)) toConsole(e); };
  // The host prints what a whole script threw itself.
  g.__scriptFailed = tellPage;
  // `window.onerror` gets the parts of the event one by one, and `true` means handled.
  let onerror = null, heard = false;
  Object.defineProperty(g, 'onerror', { configurable: true, enumerable: true, get: () => onerror, set(v) {
    onerror = typeof v === 'function' ? v : null; if (!onerror || heard) return; heard = true;
    g.addEventListener('error', (e) => { if (onerror && e.target === g && onerror.call(g, e.message, e.filename, e.lineno, e.colno, e.error) === true) e.preventDefault(); });
  } });
  g.__unhandled = (promise, reason) => !fireAt(g, 'unhandledrejection', g.PromiseRejectionEvent, { promise, reason, cancelable: true });
  handlers(g, 'unhandledrejection rejectionhandled');

  // ---- frames: the windows beside this one ----
  // Which window may see which is decided behind the natives (v8frames.rs); a window is named by its number, 0 is the
  // page's. A window of the same origin is its real global; of another one there is only `far`.
  const known = new Map(), { __frameOf: frameOf, __frameKids: kidsOf, __frameMeta: metaOf, __frameGlobal: globalOf, __framePost: postTo, __frameWire: wireTo, __frameCaller: caller } = g;
  const windowOf = (f, away) => {
    if (f === ME[0]) return g; const p = known.get(f); if (p) return p;
    const w = away ? null : globalOf(f); if (w) return w;
    const x = far(f); known.set(f, x); return x;
  };
  const frameAt = (i) => { const k = kidsOf(ME[0]); return i < k.length ? windowOf(k[i]) : null; };
  // What a window shows a page of another origin. When it comes to be of the same one, all of it.
  const far = (f) => {
    const deny = (k) => { throw new DOMException(`Failed to read a named property '${String(k)}' from 'Window': Blocked a frame with origin "${here.origin}" from accessing a cross-origin frame.`, 'SecurityError'); };
    const go = (u) => { const p = parseUrl(String(u), g.document.baseURI); if (!p) throw new DOMException(`Failed to set the 'href' property on 'Location': '${u}' is not a valid URL.`, 'SyntaxError'); g.__frameGo(f, p.href); };
    const loc = Object.freeze(Object.defineProperty({ replace: go, assign: go }, 'href', { get: () => deny('href'), set: go })), nothing = () => {};
    const post = (m, t, tr) => sendTo(f, m, t, tr);
    const self = new Proxy({}, {
      get(_, k) {
        const w = globalOf(f); if (w) { const v = w[k]; return v === w ? self : v; }
        if (k === 'window' || k === 'self' || k === 'frames') return self; if (k === 'postMessage') return post; if (k === 'location') return loc; if (k === 'closed') return w === undefined && !metaOf(f); if (k === 'opener') return null;
        if (k === 'length') return kidsOf(f).length; if (k === 'top') return windowOf(0); if (k === 'parent') { const m = metaOf(f); return m && m[1] >= 0 ? windowOf(m[1]) : self; }
        if (k === 'focus' || k === 'blur' || k === 'close') return nothing; if (k === 'then' || typeof k === 'symbol') return undefined;
        if (/^\d+$/.test(k)) { const l = kidsOf(f); return +k < l.length ? windowOf(l[+k]) : undefined; }
        return deny(k);
      },
      set(_, k, v) { const w = globalOf(f); if (w) { w[k] = v; return true; } if (k === 'location') { go(v); return true; } return deny(k); },
      has(_, k) { const w = globalOf(f); return w ? k in w : ['window', 'self', 'frames', 'postMessage', 'location', 'closed', 'opener', 'length', 'top', 'parent', 'focus', 'blur', 'close'].includes(k) || (typeof k === 'symbol' || k === 'then' ? false : deny(k)); },
      ownKeys() { const w = globalOf(f); return w ? Reflect.ownKeys(w) : []; }, deleteProperty(_, k) { const w = globalOf(f); return w ? delete w[k] : deny(k); },
      getOwnPropertyDescriptor(_, k) { const w = globalOf(f); if (!w) return undefined; const p = Object.getOwnPropertyDescriptor(w, k); if (p) p.configurable = true; return p; },
      defineProperty(_, k, p) { const w = globalOf(f); if (!w) return deny(k); Object.defineProperty(w, k, p); return true; },
      getPrototypeOf() { const w = globalOf(f); return w ? Object.getPrototypeOf(w) : null; }, setPrototypeOf: () => false
    });
    return self;
  };
  // The ends of channels that lead to another window, by the number of the wire.
  const wires = new Map();
  const lay = (id, end) => { wires.set(id, end); end._o = { _go: true, get _x() { return false; }, _deliver([data]) { wireTo(id, data); } }; };
  g.__wire = (id, data) => { const end = wires.get(id); if (!end || end._x) return; if (end._go) end._deliver([data, []]); else end._q.push([data, []]); };
  const sendTo = (f, m, target, transfer) => {
    const o = target !== null && typeof target === 'object' ? target : { targetOrigin: target, transfer }, given = transferOf(o), ports = given.filter((p) => p instanceof MessagePort); let to = o.targetOrigin === undefined ? '/' : String(o.targetOrigin);
    if (to !== '/' && to !== '*') { const p = parseUrl(to); if (!p) throw new DOMException(`Failed to execute 'postMessage' on 'Window': Invalid target origin '${to}' in a call to 'postMessage'.`, 'SyntaxError'); to = p.origin; }
    const ids = postTo(f, m, to, ports.length) || [];
    // The other end stays here and talks through the wire; what was said already goes along.
    ports.forEach((p, i) => { if (ids[i] === undefined) return; const end = p._o, waiting = p._q.splice(0); p._x = true; if (!end) return; lay(ids[i], end); for (const e of waiting) wireTo(ids[i], e[0]); });
  };
  g.__receive = (data, origin, source, ids) => { const ports = ids.map((id) => { const p = new MessagePort(); lay(id, p); return p; }); task(() => fireAt(g, 'message', g.MessageEvent, { data, origin, source: windowOf(source), ports })); };
  { const own = g.postMessage; hide(g, 'postMessage', function postMessage(m, target, transfer) { return caller() === ME[0] ? own(m, target, transfer) : sendTo(ME[0], m, target, transfer); }); }
  { let up, top, name = ME[2]; const fixedOn = (k, get) => Object.defineProperty(g, k, { get, set(v) { Object.defineProperty(g, k, { value: v, writable: true, configurable: true, enumerable: true }); }, configurable: true, enumerable: true });
    fixedOn('parent', () => up || (up = ME[1] < 0 ? g : windowOf(ME[1]))); fixedOn('top', () => top || (top = ME[0] ? windowOf(0) : g)); fixedOn('length', () => kidsOf(ME[0]).length); prop(g, 'frameElement', () => g.__frameElement()); prop(g, 'name', () => name, (v) => { name = String(v); }); }
  { const at = (e) => { if (!e.isConnected) return null; const f = frameOf(e); return f === null ? null : windowOf(Math.abs(f), f < 0); };
    only('contentWindow', 'iframe', function () { return at(this); });
    only('contentDocument', 'iframe', function () { if (!this.isConnected) return null; const f = frameOf(this), w = f === null ? null : globalOf(Math.abs(f)); return w ? w.document : null; });
    only('getSVGDocument', 'iframe', () => () => null); }

  // ---- windows, small things every page may ask for ----
  g.self = g.window = g.frames = g; g.closed = false; g.isSecureContext = true; g.crossOriginIsolated = false; g.origin = undefined; prop(g, 'origin', () => originNow()); g.status = ''; g.event = undefined;
  prop(g, 'isSecureContext', () => here.protocol === 'https:' || /^(localhost|127\.0\.0\.1|\[::1\])$/.test(here.hostname) || here.protocol === 'file:');
  g.alert = (m) => { console.info(`alert: ${m}`); }; g.confirm = () => false; g.prompt = () => null; g.print = g.stop = g.focus = g.blur = g.moveTo = g.resizeTo = g.close = () => {};
  g.open = (url) => { if (url && g.__navigate) { const p = parseUrl(String(url), g.document.baseURI); if (p && /^https?:$/.test(p.protocol)) g.__navigate(p.href); } return null; };
  g.getMatchedCSSRules = undefined; delete g.getMatchedCSSRules;
  const N = g.navigator; Object.assign(N, { appName: 'Netscape', appCodeName: 'Mozilla', appVersion: N.userAgent.replace(/^Mozilla\//, ''), product: 'Gecko', productSub: '20030107', vendorSub: '', doNotTrack: null, pdfViewerEnabled: false, plugins: asList([]), mimeTypes: asList([]) });
  N.javaEnabled = () => false; N.vibrate = () => false; N.getGamepads = () => []; N.userActivation = { get isActive() { return Date.now() - acted < 5000; }, get hasBeenActive() { return everActed; } }; N.permissions = { query: (d) => Promise.resolve(Object.assign(new ET(), { name: d && d.name, state: 'denied', onchange: null })) };
  N.clipboard = Object.assign(new ET(), { writeText: () => Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError')), readText: () => Promise.reject(new DOMException('Read permission denied.', 'NotAllowedError')), write: () => Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError')), read: () => Promise.reject(new DOMException('Read permission denied.', 'NotAllowedError')) });
  N.storage = { estimate: () => Promise.resolve({ quota: 1e9, usage: 0 }), persist: () => Promise.resolve(false), persisted: () => Promise.resolve(false) }; N.locks = { request(name, o, f) { const run = typeof o === 'function' ? o : f, wait = this._l[name] || Promise.resolve(), r = wait.then(() => run({ name, mode: 'exclusive' })); this._l[name] = r.catch(() => {}); return r; }, query: () => Promise.resolve({ held: [], pending: [] }), _l: {} };
  delete N.userAgentData; const Navigator = function Navigator() { throw new TypeError('Illegal constructor'); }; Object.setPrototypeOf(N, Navigator.prototype); tag(Navigator, 'Navigator'); hide(g, 'Navigator', Navigator);
  if (g.Window === undefined || true) { const Window = function Window() { throw new TypeError('Illegal constructor'); }; Object.defineProperty(Window, Symbol.hasInstance, { value: (v) => v === g }); hide(g, 'Window', Window); }
  // `queueMicrotask` reports what its callback throws; it is no rejected promise.
  g.queueMicrotask = (f) => { if (typeof f !== 'function') throw new TypeError("Failed to execute 'queueMicrotask' on 'Window': parameter 1 is not of type 'Function'."); Promise.resolve().then(() => { try { f(); } catch (e) { report(e); } }); };
  hide(g, 'reportError', (e) => report(e));
  // Timers also take a string of code.
  for (const k of ['setTimeout', 'setInterval']) { const t = g[k]; hide(g, k, function (f, ms, ...a) { return t(typeof f === 'function' ? f : () => (0, g.eval)(String(f)), ms, ...a); }); }
  // For canvas.js.
  g.__std = { NP, hide, prop, methods, tag, typeProto, task, absUrl, localUrl, send, dispatch, ET, fontsHost };
})(globalThis);

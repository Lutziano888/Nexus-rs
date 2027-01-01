(function (g) {
  'use strict';
  var NP = __NodeProto;
  g.window = g; g.self = g; g.top = g; g.parent = g; g.frames = g;
  // The rest of the console: pages call them and expect them to exist (a missing one throws in the middle of a script).
  ['dir', 'dirxml', 'table', 'group', 'groupCollapsed', 'groupEnd', 'time', 'timeEnd', 'timeLog', 'timeStamp', 'trace', 'count', 'countReset', 'clear', 'profile', 'profileEnd', 'assert'].forEach(function (k) { if (typeof console[k] !== 'function') console[k] = function () {}; });

  // ---- events (listeners live on the wrapper objects; dispatch walks the parent chain) ----
  var heardOf = 0; // how many listeners were ever added
  function listenersOf(t, create) {
    var l = t.__l;
    // A node has a place for them (v8host.rs), empty at first.
    if (l === null && create) t.__l = l = {};
    else if (!l && create) { l = {}; Object.defineProperty(t, '__l', { value: l }); }
    return l;
  }
  function addL(type, f, opts) {
    if (!f) return;
    var l = listenersOf(this == null ? g : this, true), arr = l[type] || (l[type] = []);
    var cap = opts === true || (opts && opts.capture) ? 1 : 0;
    for (var i = 0; i < arr.length; i++) if (arr[i].f === f && arr[i].c === cap) return;
    var sig = opts && typeof opts === 'object' ? opts.signal : null;
    if (sig && sig.aborted) return;
    arr.push({ f: f, c: cap, once: !!(opts && opts.once) }); heardOf++;
    if (sig && sig.addEventListener) { var self = this; sig.addEventListener('abort', function () { removeL.call(self, type, f, opts); }); }
  }
  function removeL(type, f, opts) {
    var l = listenersOf(this == null ? g : this, false), arr = l && l[type];
    if (!arr) return;
    var cap = opts === true || (opts && opts.capture) ? 1 : 0;
    for (var i = 0; i < arr.length; i++) if (arr[i].f === f && arr[i].c === cap) { arr.splice(i, 1); return; }
  }
  NP.addEventListener = addL; NP.removeEventListener = removeL;
  g.addEventListener = addL; g.removeEventListener = removeL;
  function Event(type, init) {
    this.type = String(type); init = init || {};
    this.bubbles = !!init.bubbles; this.cancelable = !!init.cancelable; this.composed = !!init.composed;
    this.defaultPrevented = false; this.target = null; this.currentTarget = null; this.eventPhase = 0;
    this.timeStamp = Date.now(); this.isTrusted = false;
  }
  Event.prototype.preventDefault = function () { if (this.cancelable || true) this.defaultPrevented = true; };
  Event.prototype.stopPropagation = function () { this._stop = 1; };
  Event.prototype.stopImmediatePropagation = function () { this._stop = 2; };
  Event.prototype.composedPath = function () { return this._path || []; };
  function sub(name) {
    var C = function (type, init) { Event.call(this, type, init); init = init || {}; for (var k in init) if (!(k in this)) this[k] = init[k]; if (name === 'CustomEvent') this.detail = init.detail === undefined ? null : init.detail; };
    C.prototype = Object.create(Event.prototype); C.prototype.constructor = C; g[name] = C; return C;
  }
  g.Event = Event;
  ['CustomEvent', 'UIEvent', 'MouseEvent', 'KeyboardEvent', 'FocusEvent', 'PointerEvent', 'TouchEvent', 'WheelEvent', 'InputEvent', 'ErrorEvent', 'MessageEvent', 'ProgressEvent', 'PopStateEvent', 'HashChangeEvent', 'AnimationEvent', 'TransitionEvent', 'ClipboardEvent', 'DragEvent', 'StorageEvent', 'SubmitEvent'].forEach(sub);
  function fire(t, ev, phase) {
    var l = t.__l && t.__l[ev.type];
    if (!l) return;
    ev.currentTarget = t;
    var copy = l.slice();
    for (var i = 0; i < copy.length; i++) {
      var h = copy[i];
      if (phase === 1 && !h.c) continue;
      if (phase === 3 && h.c) continue;
      if (h.once) removeL.call(t, ev.type, h.f, h.c ? true : false);
      try { if (typeof h.f === 'function') h.f.call(t, ev); else if (h.f && h.f.handleEvent) h.f.handleEvent(ev); } catch (e) { g.__reportError(e); }
      if (ev._stop === 2) return;
    }
  }
  g.__reportError = function (e) { console.error('Uncaught ' + (e && e.stack ? e.stack : e)); };
  // `onclick="…"` of the page's HTML (webstd.js); asked for each node an event passes.
  var inline = null;
  g.__setInline = function (f) { inline = f; };
  g.__fireAt = dispatch;
  var basics = g.__nodeBasics || {}, way = basics.way, acting = basics.acting;
  function dispatch(target, ev) {
    if (typeof ev === 'string') ev = new Event(ev);
    ev.target = target;
    var path = [], n = target, hit;
    // Only what hangs in the document reaches the window; a load event of an element does not (its own never leaves the page).
    // Through shadow trees (webstd.js): each place on the way sees the element of its own tree as the target.
    // (Where the event comes from or goes to may end its way: that is not for `way`.)
    var seen = g.__shadowPath && (!way || ev.relatedTarget) ? g.__shadowPath(target, ev) : null;
    if (seen) path = seen.path;
    else if (way && (path = way.call(target, 'on' + ev.type, ev.bubbles, ev.composed))) {
      hit = path.hit || null;
      if (path.seen) seen = { targets: path.seen };
      if (ev.type !== 'load' && path[path.length - 1] === document) { path.push(g); if (seen) seen.targets.push(seen.targets[path.length - 2]); }
    }
    else for (path = []; n;) { path.push(n); n = n.parentNode || (n === document && ev.type !== 'load' ? g : null); }
    ev._path = path;
    if (inline) inline(target, path, ev, hit);
    if (seen) {
      var from = seen.targets, heard = heardOf, some = false;
      for (var s = 0; s < path.length && !some; s++) { var on = path[s].__l; some = !!on && on[ev.type] !== undefined; }
      for (var a = path.length - 1; a >= 0 && !ev._stop && (some || heardOf !== heard); a--) { ev.target = from[a]; ev.eventPhase = from[a] === path[a] ? 2 : 1; fire(path[a], ev, 1); }
      for (var b = 0; b < path.length && !ev._stop && (some || heardOf !== heard); b++) if (ev.bubbles || from[b] === path[b]) { ev.target = from[b]; ev.eventPhase = from[b] === path[b] ? 2 : 3; fire(path[b], ev, 3); }
      ev.target = from[from.length - 1]; ev.currentTarget = null; ev.eventPhase = 0; ev._path = null;
      return !ev.defaultPrevented;
    }
    // The places where somebody listens: most have nobody. Listeners that come while the event is on its way count, too.
    var before = heardOf, type = ev.type, at = [];
    for (var p = 0; p < path.length; p++) { var ls = path[p].__l; if (ls && ls[type] !== undefined) at.push(p); }
    if (at.length === 0) { ev.eventPhase = 0; ev._path = null; return !ev.defaultPrevented; }
    ev.eventPhase = 1;
    for (var i = path.length - 1, q = at.length - 1; i > 0 && !ev._stop; i--) {
      if (heardOf === before) { while (q >= 0 && at[q] > i) q--; if (q < 0 || at[q] === 0) break; i = at[q]; }
      fire(path[i], ev, 1);
    }
    ev.eventPhase = 2;
    if (!ev._stop) { var l = target.__l && target.__l[ev.type]; if (l) { ev.currentTarget = target; var c = l.slice(); for (var j = 0; j < c.length; j++) { var h = c[j]; if (h.once) removeL.call(target, ev.type, h.f, h.c ? true : false); try { if (typeof h.f === 'function') h.f.call(target, ev); else if (h.f && h.f.handleEvent) h.f.handleEvent(ev); } catch (e) { g.__reportError(e); } if (ev._stop === 2) break; } } }
    if (ev.bubbles) { ev.eventPhase = 3; for (var k = 1, w = 0; k < path.length && !ev._stop; k++) {
      if (heardOf === before) { while (w < at.length && at[w] < k) w++; if (w === at.length) break; k = at[w]; }
      fire(path[k], ev, 3);
    } }
    ev.currentTarget = null; ev.eventPhase = 0; ev._path = null;
    return !ev.defaultPrevented;
  }
  NP.dispatchEvent = function (ev) { return dispatch(this, ev); };
  g.dispatchEvent = function (ev) { return dispatch(g, ev); };
  // Event handler properties (`el.onclick = f`, `img.onload`, `window.onload`): each is one listener that is added when the
  // property is first set (spec: the handler keeps the place of that first assignment) and calls the current function.
  // Frameworks also ask `'onload' in img` to decide how to name an event, so the properties must exist.
  (function () {
    var types = ('load error abort click dblclick auxclick mousedown mouseup mousemove mouseover mouseout mouseenter mouseleave contextmenu wheel ' +
      'keydown keyup keypress focus blur focusin focusout change input submit reset invalid select scroll resize ' +
      'pointerdown pointerup pointermove pointerover pointerout pointerenter pointerleave pointercancel gotpointercapture lostpointercapture ' +
      'dragstart drag dragend dragenter dragover dragleave drop copy cut paste toggle cancel close ' +
      'animationstart animationend animationiteration transitionstart transitionend transitioncancel transitionrun ' +
      'canplay canplaythrough play playing pause ended loadeddata loadedmetadata loadstart progress seeked seeking stalled suspend timeupdate volumechange waiting durationchange ratechange emptied ' +
      'readystatechange hashchange popstate message messageerror beforeunload unload pageshow pagehide online offline storage languagechange visibilitychange fullscreenchange ' +
      'orientationchange securitypolicyviolation selectionchange').split(' ');
    function install(obj) {
      types.forEach(function (t) {
        Object.defineProperty(obj, 'on' + t, { configurable: true, enumerable: false,
          get: function () { var o = (this == null ? g : this).__oh, h = o && o[t]; return h ? h.fn : null; },
          set: function (v) {
            var self = this == null ? g : this;
            if (!self.__oh) Object.defineProperty(self, '__oh', { value: {}, enumerable: false });
            var h = self.__oh[t];
            if (!h) {
              h = self.__oh[t] = { fn: null };
              h.f = function (ev) { var fn = h.fn; if (typeof fn === 'function') { var r = fn.call(this, ev); if (r === false && ev && ev.preventDefault) ev.preventDefault(); } };
              addL.call(self, t, h.f, false);
            }
            h.fn = typeof v === 'function' ? v : null;
          } });
      });
    }
    install(NP); install(g);
  })();
  // The host reports an arrived (failed) picture by `load` (`error`) on the <img>; `complete` and the natural size follow.
  function imgEvent(t, type) { if ((type === 'load' || type === 'error') && t && t.localName === 'img') { t.__imgSrc = t.getAttribute('src'); t.__imgOk = type === 'load'; } }
  // Scroll and resize move what an `IntersectionObserver` watches. The scroll event of the page is sent to the document
  // and bubbles (true here), so `window` hears it.
  function viewportEvent(t, type) {
    if (type !== 'scroll' && type !== 'resize') return false;
    lookSoon();
    return type === 'scroll' && t === document;
  }
  // While the page glides its timers wait, so what scrolls into view is looked for right here, as often as
  // the host takes changes over during a glide.
  function viewportMoved(type) { if (lookDue && (type === 'scroll' || type === 'resize') && Date.now() - lastLook >= 120) look(); }
  g.__dispatchEx = function (t, type, bubbles, cls, props) { bubbles = viewportEvent(t, type) || bubbles; imgEvent(t, type); var C = g[cls] || Event; var init = { bubbles: bubbles, cancelable: true }; for (var k in props) init[k] = props[k]; init.composed = /^(click|dblclick|auxclick|contextmenu|mouse|pointer|key|touch|wheel|focus|blur|input|beforeinput|composition|drag|drop)/.test(type) && !/^(mouse|pointer)(enter|leave)$/.test(type); var ev = new C(type, init); ev.isTrusted = true; var r = dispatch(t, ev); viewportMoved(type); return r; };
  // Diagnostics: the listeners on a node and its ancestors, e.g. `button#a: click×1 | ytd-app: yt-action×2`.
  g.__listenerReport = function (t) {
    var out = [], n = t;
    while (n) {
      var l = n.__l, ks = [];
      if (l) for (var k in l) { var c = l[k] ? l[k].filter(function (x) { return !(x.f && x.f.__own); }).length : 0; if (c) ks.push(k + '\u00d7' + c); }
      if (ks.length) out.push((n === g ? 'window' : n === document ? 'document' : (n.localName || '?') + (n.id ? '#' + n.id : '')) + ': ' + ks.join(','));
      n = n.parentNode || (n === document ? g : null);
    }
    return out.join(' | ');
  };
  g.__hasListener = function (t, type) { var l = t.__l && t.__l[type]; return !!(l && l.length); };
  g.__dispatch = function (t, type, bubbles) { bubbles = viewportEvent(t, type) || bubbles; imgEvent(t, type); var ev = new Event(type, { bubbles: bubbles, cancelable: true }); ev.isTrusted = true; var r = dispatch(t, ev); viewportMoved(type); return r; };

  // ---- classList, style, dataset ----
  function classList(el) {
    function cur() { return (el.className || '').split(/\s+/).filter(function (x) { return x; }); }
    function set(a) { el.className = a.join(' '); }
    var list = {
      add: function () { var a = cur(); for (var i = 0; i < arguments.length; i++) if (a.indexOf(arguments[i]) < 0) a.push(arguments[i]); set(a); },
      remove: function () { var a = cur(); for (var i = 0; i < arguments.length; i++) { var j = a.indexOf(arguments[i]); if (j >= 0) a.splice(j, 1); } set(a); },
      contains: function (c) { return cur().indexOf(c) >= 0; },
      toggle: function (c, force) { var has = cur().indexOf(c) >= 0, want = force === undefined ? !has : !!force; if (want && !has) this.add(c); else if (!want && has) this.remove(c); return want; },
      replace: function (a, b) { var x = cur(), i = x.indexOf(a); if (i < 0) return false; x[i] = b; set(x); return true; },
      item: function (i) { return cur()[i] || null; },
      get length() { return cur().length; },
      get value() { return el.className; },
      toString: function () { return el.className; },
      forEach: function (f) { cur().forEach(f); },
      keys: function () { return cur().map(function (_, i) { return i; })[Symbol.iterator](); },
      values: function () { return cur()[Symbol.iterator](); },
      entries: function () { return cur().map(function (x, i) { return [i, x]; })[Symbol.iterator](); },
      supports: function () { return true; }
    };
    list[Symbol.iterator] = function () { return cur()[Symbol.iterator](); };
    // `classList[0]`, `Array.from(classList)`, `for (c of classList)`: page code (YouTube's scope lookup) reads the list like an array.
    if (typeof Proxy !== 'function') { list.__sync = function () { var a = cur(), n = a.length; for (var i = 0; i < n; i++) list[i] = a[i]; for (var j = n; list.hasOwnProperty(j); j++) delete list[j]; return list; }; return list; }
    return new Proxy(list, { get: function (t, k, r) { if (typeof k === 'string') { var c = k.charCodeAt(0); if (c >= 48 && c <= 57) { var v = cur()[+k]; return v; } } return Reflect.get(t, k, r); } });
  }
  function define(name, get, set) { Object.defineProperty(NP, name, { get: get, set: set, configurable: true }); }
  function cache(el, key, make) { var v = el[key]; if (!v) { v = make(el); if (v === null) return v; if (el[key] === null) el[key] = v; else Object.defineProperty(el, key, { value: v }); } return v; }
  define('classList', function () { var l = cache(this, '__cl', classList); return l.__sync ? l.__sync() : l; });
  // `el.style`: a declaration block that writes through to the `style` attribute, which is what styling reads.
  function dash(k) { return k.replace(/^webkit/, '-webkit-').replace(/^moz/, '-moz-').replace(/^ms([A-Z])/, '-ms-$1').replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }); }
  function parseDecls(text) {
    var out = {}, cur = '', depth = 0, q = '';
    function flush() { var i = cur.indexOf(':'); if (i > 0) { var k = cur.slice(0, i).trim(), v = cur.slice(i + 1).trim(); if (k && v) out[k.charAt(0) === '-' && k.charAt(1) === '-' ? k : k.toLowerCase()] = v; } cur = ''; }
    for (var i = 0; i < text.length; i++) {
      var c = text.charAt(i);
      if (q) { if (c === q) q = ''; cur += c; continue; }
      if (c === '"' || c === "'") { q = c; cur += c; continue; }
      if (c === '(') depth++; else if (c === ')') depth--;
      if (c === ';' && depth <= 0) flush(); else cur += c;
    }
    if (q || depth > 0) cur = closed(cur) || '';
    flush();
    return out;
  }
  // A value as the CSS parser reads it: without comments and with what is still open at its end closed (`calc(1px`
  // is `calc(1px)`); `null` when it cannot be one value (`1px;2px`, a stray bracket).
  function closed(v) {
    v = v.trim();
    if (!/[()\[\]{};!"'\\\/]/.test(v)) return v;
    var o = '', open = '', q = '', c, e;
    for (var i = 0; i < v.length; i++) {
      c = v.charAt(i);
      if (c === '\\') { o += c + v.charAt(++i); continue; }
      if (q) { if (c === q) q = ''; o += c; continue; }
      if (c === '/' && v.charAt(i + 1) === '*') { e = v.indexOf('*/', i + 2); i = e < 0 ? v.length : e + 1; continue; }
      if (c === '"' || c === "'") q = c;
      else if (c === '(' || c === '[' || c === '{') open = (c === '(' ? ')' : c === '[' ? ']' : '}') + open;
      else if (c === ')' || c === ']' || c === '}') { if (open.charAt(0) !== c) return null; open = open.slice(1); }
      else if ((c === ';' || c === '!') && !open) return null;
      o += c;
    }
    return o.trim() + q + open;
  }
  // What it keeps is under symbols in V8, which are out of sight without the slow way to make a property that is.
  var secret = g.__nodeBasics ? Symbol : String, EL = secret('_el'), DECLS = secret('_m'), LAST = secret('_last');
  function StyleDecl(el) {
    if (g.__nodeBasics) { this[EL] = el; this[DECLS] = {}; this[LAST] = null; return; }
    Object.defineProperty(this, EL, { value: el }); Object.defineProperty(this, DECLS, { value: {}, writable: true }); Object.defineProperty(this, LAST, { value: null, writable: true });
  }
  var SP = StyleDecl.prototype;
  function sync(d) { var a = d[EL].getAttribute('style'); a = a === null || a === undefined ? '' : a; if (a !== d[LAST]) { d[DECLS] = parseDecls(a); d[LAST] = a; } }
  function write(d) {
    var o = ''; for (var k in d[DECLS]) o += k + ': ' + d[DECLS][k] + '; ';
    o = o.slice(0, -1); d[LAST] = o;
    if (o) d[EL].setAttribute('style', o); else d[EL].removeAttribute('style');
  }
  function plain(v) { return v.indexOf('!') < 0 ? v : v.replace(/\s*!\s*important$/i, ''); }
  function setDecl(d, name, v, important) {
    sync(d);
    if (v !== null && v !== undefined && v !== '') {
      v = closed(String(v));
      // What the property cannot have changes nothing.
      if (v === null || (v && g.__cssTakes && !g.__cssTakes(name, v))) return;
      if (v && important) v += ' !important';
    }
    if (v === null || v === undefined || v === '') { if (!(name in d[DECLS])) return; delete d[DECLS][name]; } else { v = String(v); if (d[DECLS][name] === v) return; d[DECLS][name] = v; }
    write(d);
  }
  ['alignContent', 'alignItems', 'alignSelf', 'animation', 'animationDelay', 'animationDuration', 'animationName', 'animationPlayState', 'appearance', 'aspectRatio', 'backdropFilter', 'background', 'backgroundColor', 'backgroundImage', 'backgroundPosition', 'backgroundRepeat', 'backgroundSize', 'border', 'borderBottom', 'borderBottomColor', 'borderBottomWidth', 'borderColor', 'borderLeft', 'borderLeftColor', 'borderLeftWidth', 'borderRadius', 'borderRight', 'borderRightColor', 'borderRightWidth', 'borderStyle', 'borderTop', 'borderTopColor', 'borderTopWidth', 'borderWidth', 'bottom', 'boxShadow', 'boxSizing', 'clip', 'clipPath', 'color', 'columnGap', 'contain', 'content', 'contentVisibility', 'cursor', 'direction', 'display', 'filter', 'flex', 'flexBasis', 'flexDirection', 'flexFlow', 'flexGrow', 'flexShrink', 'flexWrap', 'float', 'font', 'fontFamily', 'fontSize', 'fontStyle', 'fontWeight', 'gap', 'grid', 'gridArea', 'gridColumn', 'gridRow', 'gridTemplateColumns', 'gridTemplateRows', 'height', 'inset', 'justifyContent', 'justifyItems', 'justifySelf', 'left', 'letterSpacing', 'lineHeight', 'margin', 'marginBottom', 'marginLeft', 'marginRight', 'marginTop', 'maxHeight', 'maxWidth', 'minHeight', 'minWidth', 'objectFit', 'objectPosition', 'opacity', 'order', 'outline', 'outlineOffset', 'overflow', 'overflowX', 'overflowY', 'overscrollBehavior', 'padding', 'paddingBottom', 'paddingLeft', 'paddingRight', 'paddingTop', 'pointerEvents', 'position', 'resize', 'right', 'rowGap', 'scrollBehavior', 'stroke', 'fill', 'textAlign', 'textDecoration', 'textIndent', 'textOverflow', 'textShadow', 'textTransform', 'top', 'transform', 'transformOrigin', 'transition', 'transitionDelay', 'transitionDuration', 'transitionProperty', 'transitionTimingFunction', 'userSelect', 'verticalAlign', 'visibility', 'whiteSpace', 'width', 'willChange', 'wordBreak', 'wordSpacing', 'zIndex', 'webkitLineClamp', 'webkitBoxOrient', 'webkitTransform', 'webkitTransition', 'webkitAppearance', 'webkitUserSelect', 'webkitTapHighlightColor'].forEach(function (n) {
    var d = dash(n);
    Object.defineProperty(SP, n, { enumerable: true, configurable: true, get: function () { sync(this); var v = this[DECLS][d]; return v === undefined ? '' : plain(v); }, set: function (v) { setDecl(this, d, v); } });
  });
  Object.defineProperty(SP, 'cssFloat', { enumerable: true, configurable: true, get: function () { return this.float; }, set: function (v) { this.float = v; } });
  Object.defineProperty(SP, 'cssText', { enumerable: false, configurable: true, get: function () { sync(this); var o = ''; for (var k in this[DECLS]) o += k + ': ' + this[DECLS][k] + '; '; return o.replace(/ $/, ''); }, set: function (v) { this[DECLS] = parseDecls(String(v)); write(this); } });
  Object.defineProperty(SP, 'length', { enumerable: false, configurable: true, get: function () { sync(this); return Object.keys(this[DECLS]).length; } });
  Object.defineProperty(SP, 'setProperty', { enumerable: false, value: function (k, v, pr) { k = String(k); if (k.charAt(0) !== '-') k = /^[a-z]+(-[a-z]+)*$/.test(k) && !/^(webkit|moz|ms)/.test(k) ? k : dash(k.replace(/-([a-z])/g, function (m, c) { return c.toUpperCase(); })); setDecl(this, k, v, String(pr).toLowerCase() === 'important'); } });
  Object.defineProperty(SP, 'getPropertyValue', { enumerable: false, value: function (k) { sync(this); var v = this[DECLS][String(k)]; return v === undefined ? '' : plain(v); } });
  Object.defineProperty(SP, 'getPropertyPriority', { enumerable: false, value: function (k) { sync(this); return /!\s*important$/i.test(this[DECLS][String(k)] || '') ? 'important' : ''; } });
  Object.defineProperty(SP, 'removeProperty', { enumerable: false, value: function (k) { sync(this); var v = this[DECLS][String(k)]; setDecl(this, String(k), null); return v === undefined ? '' : plain(v); } });
  Object.defineProperty(SP, 'item', { enumerable: false, value: function (i) { sync(this); return Object.keys(this[DECLS])[i] || ''; } });
  function styleObj(el) { return new StyleDecl(el); }
  // Our own scripts use this, not what a page may have put over `style`.
  function styleOf() { return this.__st || cache(this, '__st', styleObj); }
  define('style', styleOf, function (v) { cache(this, '__st', styleObj).cssText = v; });
  // Prototypes of the element types with properties of their own; the host gives each element its type's prototype.
  var typed = Object.create(null);
  g.__typeProto = typeProto;
  function typeProto(tag) { var p = typed[tag]; if (!p) { p = typed[tag] = Object.create(NP); __tagProto(tag, p); } return p; }
  // A property only some elements have in a browser lives on their prototypes alone. On every other element the name is
  // free: web components keep data under `content`, `text` or `value`, and YouTube's sanitizer throws away a binding
  // to a name the element already has (it became `zClosurez`).
  g.__only = only;
  function only(name, tags, get, set) {
    tags.split(' ').forEach(function (tag) { Object.defineProperty(typeProto(tag), name, { configurable: true, enumerable: false, get: get, set: set || function () {} }); });
  }
  // An address attribute reads as the absolute URL (pages do `new URL(script.src)`).
  function address(name) { var a = this.getAttribute(name); return a ? (__resolveUrl(a, String(g.__location.href)) || a) : ''; }
  (function () {
    var templateContent = Object.getOwnPropertyDescriptor(NP, 'content').get;
    delete NP.content;
    // What lies in a template is inert, as in a browser: nothing there is upgraded (see `inert`).
    only('content', 'template', function () { var f = templateContent.call(this); if (f && !f.__inert) flag(f, '__inert', true); return f; });
    only('content', 'meta', function () { return this.getAttribute('content') || ''; }, function (v) { this.setAttribute('content', v); });
  })();
  define('dataset', function () { return cache(this, '__ds', function () { return {}; }); });
  define('attributes', function () { var self = this, n = this.getAttributeNames().map(function (k) { return { name: k, value: self.getAttribute(k), nodeName: k, nodeValue: self.getAttribute(k), specified: true, ownerElement: self }; }).map(function (a) { return a; }); var out = n; Object.defineProperty(out, 'getNamedItem', { value: function (k) { for (var i = 0; i < out.length; i++) if (out[i].name === k) return out[i]; return null; } }); Object.defineProperty(out, 'item', { value: function (i) { return out[i] || null; } }); Object.defineProperty(out, 'setNamedItem', { value: function (a) { self.setAttribute(a.name, a.value); return null; } }); Object.defineProperty(out, 'removeNamedItem', { value: function (k) { self.removeAttribute(k); return null; } }); return out; });
  define('ownerDocument', function () { return document; });
  define('isConnected', function () { return this.__root === document; });
  define('localName', function () { return this.tagName.toLowerCase(); });
  define('namespaceURI', function () { return 'http://www.w3.org/1999/xhtml'; });
  define('hidden', function () { return this.hasAttribute('hidden'); }, function (v) { if (v) this.setAttribute('hidden', ''); else this.removeAttribute('hidden'); });
  define('childElementCount', function () { return this.children.length; });
  define('lastElementChild', function () { var c = this.children; return c.length ? c[c.length - 1] : null; });
  define('nextElementSibling', function () { var n = this.nextSibling; while (n && n.nodeType !== 1) n = n.nextSibling; return n; });
  define('previousElementSibling', function () { var n = this.previousSibling; while (n && n.nodeType !== 1) n = n.previousSibling; return n; });
  only('src', 'img script iframe video audio source track embed input frame', function () { return address.call(this, 'src'); }, function (v) { this.setAttribute('src', v); });
  only('href', 'a area link base', function () { return address.call(this, 'href'); }, function (v) { this.setAttribute('href', v); });
  ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'].forEach(function (k) {
    only(k, 'a area', function () { var h = this.href, p = h && __urlParts(h); return p ? p[k] : ''; });
  });
  // ---- form controls ----
  // The host paints a control from its attributes, so the properties read and write them (`checked`, `selected`, `disabled`, …).
  function optionsOf(sel) { var out = [], k = sel.firstChild; (function walk(n) { for (var c = n.firstChild; c; c = c.nextSibling) { if (c.nodeType !== 1) continue; if (c.localName === 'option') out.push(c); else if (c.localName === 'optgroup') walk(c); } })(sel); return out; }
  function selIndex(sel) {
    var o = optionsOf(sel);
    for (var i = 0; i < o.length; i++) if (o[i].hasAttribute('selected')) return i;
    return o.length && !sel.hasAttribute('multiple') ? 0 : -1;
  }
  function optText(o) { return o.hasAttribute('value') ? o.getAttribute('value') : (o.textContent || '').replace(/\s+/g, ' ').trim(); }
  // Which elements have each flag (`autofocus` is on every element).
  [['checked', 'checked', 'input'], ['selected', 'selected', 'option'], ['disabled', 'disabled', 'button fieldset input optgroup option select textarea link style'], ['readOnly', 'readonly', 'input textarea'], ['required', 'required', 'input select textarea'], ['multiple', 'multiple', 'input select'], ['open', 'open', 'details dialog'], ['defaultChecked', 'checked', 'input'], ['defaultSelected', 'selected', 'option'], ['noValidate', 'novalidate', 'form'], ['formNoValidate', 'formnovalidate', 'button input']].forEach(function (p) {
    only(p[0], p[2], function () {
      if (p[0] === 'selected') { if (this.hasAttribute('selected')) return true; var sel = this.parentNode; while (sel && sel.localName !== 'select') sel = sel.parentNode; return !!sel && !sel.hasAttribute('multiple') && selIndex(sel) === optionsOf(sel).indexOf(this) && !optionsOf(sel).some(function (x) { return x.hasAttribute('selected'); }); }
      return this.hasAttribute(p[1]);
    }, function (v) {
      if (p[0] === 'selected' && v) { var sel = this.parentNode; while (sel && sel.localName !== 'select') sel = sel.parentNode; if (sel && !sel.hasAttribute('multiple')) optionsOf(sel).forEach(function (x) { if (x !== this) x.removeAttribute('selected'); }, this); }
      if (v) this.setAttribute(p[1], ''); else this.removeAttribute(p[1]);
    });
  });
  define('autofocus', function () { return this.nodeType === 1 && this.hasAttribute('autofocus'); }, function (v) { if (v) this.setAttribute('autofocus', ''); else this.removeAttribute('autofocus'); });
  only('options', 'select datalist', function () { return optionsOf(this); });
  only('selectedOptions', 'select', function () { var o = optionsOf(this), i = selIndex(this); return this.hasAttribute('multiple') ? o.filter(function (x) { return x.hasAttribute('selected'); }) : (i >= 0 ? [o[i]] : []); });
  only('selectedIndex', 'select', function () { return selIndex(this); }, function (v) { optionsOf(this).forEach(function (x, i) { if (i === v) x.setAttribute('selected', ''); else x.removeAttribute('selected'); }); });
  only('form', 'button fieldset input label object output select textarea option', function () { var n = this.parentNode; while (n && n.localName !== 'form') n = n.parentNode; return n || null; });
  only('text', 'a option script title body', function () { return this.localName === 'option' ? optText(this) : this.textContent; }, function (v) { this.textContent = v; });
  only('defaultValue', 'input textarea output', function () { return this.localName === 'textarea' ? this.textContent : (this.getAttribute('value') || ''); }, function (v) { if (this.localName === 'textarea') this.textContent = v; else this.setAttribute('value', v); });
  only('value', 'input textarea select option button li data meter progress output param', function () {
    var n = this.localName;
    if (n === 'select') { var o = optionsOf(this), i = selIndex(this); return i >= 0 && o[i] ? optText(o[i]) : ''; }
    if (n === 'textarea') return this.textContent;
    if (n === 'option') return optText(this);
    return this.getAttribute('value') || '';
  }, function (v) {
    var n = this.localName; v = v == null ? '' : String(v);
    if (n === 'select') { var o = optionsOf(this), hit = -1; for (var i = 0; i < o.length; i++) if (hit < 0 && optText(o[i]) === v) hit = i; o.forEach(function (x, i) { if (i === hit) x.setAttribute('selected', ''); else x.removeAttribute('selected'); }); return; }
    if (n === 'textarea') { this.textContent = v; return; }
    this.setAttribute('value', v);
  });
  only('type', 'input button script style link a ol ul li embed object source fieldset output select textarea', function () { return this.getAttribute('type') || ''; }, function (v) { this.setAttribute('type', v); });
  only('name', 'input button select textarea form fieldset iframe img map meta object output param slot a details', function () { return this.getAttribute('name') || ''; }, function (v) { this.setAttribute('name', v); });
  function boxOf(el) { var r = __rect(el); return r ? { x: r[0], y: r[1], w: r[2], h: r[3] } : { x: 0, y: 0, w: 0, h: 0 }; }
  [['clientWidth', 'w'], ['offsetWidth', 'w'], ['scrollWidth', 'w'], ['clientHeight', 'h'], ['offsetHeight', 'h'], ['scrollHeight', 'h'], ['offsetTop', 'y'], ['offsetLeft', 'x']].forEach(function (p) {
    define(p[0], function () { return this.nodeType === 1 ? Math.round(boxOf(this)[p[1]]) : 0; }, function () {});
  });
  ['scrollTop', 'scrollLeft', 'clientTop', 'clientLeft'].forEach(function (k) { define(k, function () { return 0; }, function () {}); });
  NP.getBoundingClientRect = function () { var b = boxOf(this), sy = g.scrollY || 0, sx = g.scrollX || 0; /* the layout is in page coordinates, the rectangle is relative to the viewport */ return { left: b.x - sx, top: b.y - sy, right: b.x - sx + b.w, bottom: b.y - sy + b.h, width: b.w, height: b.h, x: b.x - sx, y: b.y - sy, toJSON: function () { return this; } }; };
  NP.getClientRects = function () { return this.nodeType === 1 && __rect(this) ? [this.getBoundingClientRect()] : []; };
  NP.getClientRects = function () { return []; };
  NP.focus = NP.blur = NP.scrollIntoView = NP.scrollTo = NP.scroll = NP.setAttributeNS = function () {};
  // What a form sends is put together at once: pages often take the form out of the document right after `submit()`.
  (function () {
    var F = typeProto('form');
    function method(name, f) { Object.defineProperty(F, name, { value: f, configurable: true, writable: true }); }
    method('submit', function () { if (this.isConnected) __submitForm(this, null); });
    method('requestSubmit', function (button) {
      if (!this.isConnected) return;
      var ev = new g.SubmitEvent('submit', { bubbles: true, cancelable: true });
      ev.submitter = button || null;
      if (dispatch(this, ev)) __submitForm(this, button || null);
    });
    only('action', 'form', function () { return address.call(this, 'action') || String(g.__location.href); }, function (v) { this.setAttribute('action', v); });
    only('method', 'form', function () { return /^post$/i.test(this.getAttribute('method') || '') ? 'post' : 'get'; }, function (v) { this.setAttribute('method', v); });
  })();
  // `click()` is a click with what it does by default: it toggles a box, sends a form or follows a link. A listener that
  // clicks the same element again does nothing (the "click in progress" of the HTML standard), or it would never end.
  var clicking = [];
  NP.click = function () {
    var n = this, tag = n.localName, kind = tag === 'input' ? (n.getAttribute('type') || '').toLowerCase() : '';
    if (n.nodeType !== 1 || ((tag === 'button' || tag === 'input' || tag === 'select' || tag === 'textarea') && n.hasAttribute('disabled')) || clicking.indexOf(n) >= 0) return;
    var box = tag === 'input' && (kind === 'checkbox' || kind === 'radio'), was = [];
    if (box) {
      was.push([n, n.checked]);
      if (kind === 'radio' && n.getAttribute('name')) [].forEach.call((n.form || document).querySelectorAll('input'), function (o) {
        if (o !== n && o.checked && (o.getAttribute('type') || '').toLowerCase() === 'radio' && o.getAttribute('name') === n.getAttribute('name') && o.form === n.form) { was.push([o, true]); o.checked = false; }
      });
      n.checked = kind === 'radio' || !was[0][1];
    }
    var go = true;
    clicking.push(n);
    try { go = dispatch(n, new g.MouseEvent('click', { bubbles: true, cancelable: true })); } finally { clicking.pop(); }
    if (box) {
      if (!go) was.forEach(function (w) { w[0].checked = w[1]; });
      else if (n.checked !== was[0][1]) { dispatch(n, new Event('input', { bubbles: true })); dispatch(n, new Event('change', { bubbles: true })); }
      return;
    }
    if (go && acting) n = acting.call(n);
    for (; go && n && n.nodeType === 1; n = n.parentNode) {
      tag = n.localName;
      if (tag === 'button' || tag === 'input') {
        kind = (n.getAttribute('type') || '').toLowerCase();
        var sends = tag === 'button' ? kind !== 'button' && kind !== 'reset' : kind === 'submit' || kind === 'image';
        if (sends && n.form && !n.hasAttribute('disabled')) n.form.requestSubmit(n);
        return;
      }
      if (tag === 'a' && n.hasAttribute('href')) {
        if (!n.hasAttribute('download') && /^https?:/.test(n.href)) g.__navigate(n.href);
        return;
      }
    }
  };
  NP.append = function () { for (var i = 0; i < arguments.length; i++) this.appendChild(typeof arguments[i] === 'object' ? arguments[i] : document.createTextNode(String(arguments[i]))); };
  NP.prepend = function () { var f = this.firstChild; for (var i = 0; i < arguments.length; i++) this.insertBefore(typeof arguments[i] === 'object' ? arguments[i] : document.createTextNode(String(arguments[i])), f); };
  NP.hasChildNodes = function () { return !!this.firstChild; };
  NP.getRootNode = function () { return this.__root; };
  NP.insertAdjacentHTML = function (pos, html) { var t = document.createElement('div'); t.innerHTML = html; var kids = t.childNodes.slice(); var p = this.parentNode; for (var i = 0; i < kids.length; i++) { if (pos === 'beforeend') this.appendChild(kids[i]); else if (pos === 'afterbegin') this.insertBefore(kids[i], this.firstChild); else if (pos === 'beforebegin') p.insertBefore(kids[i], this); else p.insertBefore(kids[i], this.nextSibling); } };
  NP.insertAdjacentElement = function (pos, el) { this.insertAdjacentHTML(pos, ''); if (pos === 'beforeend') this.appendChild(el); else if (pos === 'afterbegin') this.insertBefore(el, this.firstChild); else if (pos === 'beforebegin') this.parentNode.insertBefore(el, this); else this.parentNode.insertBefore(el, this.nextSibling); return el; };
  NP.hasAttributes = function () { return this.nodeType === 1 && this.getAttributeNames().length > 0; };
  NP.normalize = function () {};
  NP.isSameNode = function (o) { return this === o; };
  NP.isEqualNode = function (o) { return this === o || (!!o && this.nodeType === o.nodeType && this.nodeName === o.nodeName && this.outerHTML === o.outerHTML && this.textContent === o.textContent); };
  NP.compareDocumentPosition = function (o) { if (this === o) return 0; if (this.contains(o)) return 20; if (o.contains(this)) return 10; var all = document.querySelectorAll('*'), a = -1, b = -1; for (var i = 0; i < all.length; i++) { if (all[i] === this) a = i; if (all[i] === o) b = i; } return a < b ? 4 : 2; };
  NP.getAttributeNode = function (n) { var v = this.getAttribute(n); return v === null ? null : { name: n, value: v, nodeName: n, nodeValue: v, ownerElement: this }; };
  NP.setAttributeNode = function (a) { this.setAttribute(a.name, a.value); return null; };
  NP.removeAttributeNode = function (a) { this.removeAttribute(a.name); return a; };
  NP.getAttributeNS = function (ns, n) { return this.getAttribute(n); };
  NP.hasAttributeNS = function (ns, n) { return this.hasAttribute(n); };
  NP.removeAttributeNS = function (ns, n) { this.removeAttribute(n); };
  NP.lookupNamespaceURI = function () { return null; };
  NP.replaceWith = function () { var p = this.parentNode; if (!p) return; var n = this.nextSibling; p.removeChild(this); for (var i = 0; i < arguments.length; i++) { var x = arguments[i]; p.insertBefore(typeof x === 'object' ? x : document.createTextNode(String(x)), n); } };
  NP.replaceChildren = function () { while (this.firstChild) this.removeChild(this.firstChild); for (var i = 0; i < arguments.length; i++) this.appendChild(typeof arguments[i] === 'object' ? arguments[i] : document.createTextNode(String(arguments[i]))); };
  NP.toggleAttribute = function (n, f) { var has = this.hasAttribute(n), want = f === undefined ? !has : !!f; if (want) this.setAttribute(n, ''); else this.removeAttribute(n); return want; };
  NP.animate = function () { return { cancel: function () {}, finished: Promise.resolve(), addEventListener: function () {} }; };

  // ---- document, window and the rest of the browser surface ----
  g.__bootDocument = function (d) {
    d.all = NaN; /* in browsers an object that counts as false (what is true here is Internet Explorer); page code compares values with it to tell undefined apart, so it equals nothing */ d.readyState = 'loading'; Object.defineProperty(d, 'cookie', { configurable: true, enumerable: true, get: function () { return g.__cookieGet(); }, set: function (v) { v = String(v); try { console.log('cookie set: ' + v.split('=')[0]); } catch (x) {} g.__cookieSet(v); } }); d.defaultView = g; d.hidden = false; d.visibilityState = 'visible'; d.title = '';
    d.characterSet = 'UTF-8'; d.contentType = 'text/html'; d.compatMode = 'CSS1Compat'; d.referrer = ''; d.activeElement = null;
    d.createElementNS = function (ns, n) { return d.createElement(n); };
    d.createEvent = function (n) { n = String(n); var C = g[n] || g[n.replace(/s$/, '')] || Event; return new C(''); };
    d.importNode = function (n, deep) { var r = n.cloneNode(!!deep); __upgradeTree(r); return r; };
    d.adoptNode = function (n) { return n; };
    d.hasFocus = function () { return true; };
    d.getElementsByName = function (n) { return d.querySelectorAll('[name="' + n + '"]'); };
    d.elementFromPoint = function () { return null; };
    d.execCommand = function () { return false; };
    d.createRange = function () { return { setStart: function () {}, setEnd: function () {}, selectNodeContents: function () {}, collapse: function () {}, getBoundingClientRect: function () { return NP.getBoundingClientRect(); } }; };
    d.createTreeWalker = function () { return { nextNode: function () { return null; } }; };
    Object.defineProperty(d, 'location', { get: function () { return g.location; } });
    // `createHTMLDocument` gives a separate, detached document (jQuery writes `<form></form><form></form>` into its body to
    // test the browser, and parses HTML in it): nodes are made by the real document but live in this document's own tree.
    d.implementation = {
      createHTMLDocument: function (title) {
        var doc = Object.create(d), root = d.createElement('html'), head = d.createElement('head'), body = d.createElement('body');
        root.appendChild(head); root.appendChild(body);
        if (title !== undefined) { var t = d.createElement('title'); t.textContent = String(title); head.appendChild(t); }
        function def(k, v) { Object.defineProperty(doc, k, { value: v, configurable: true, writable: true, enumerable: true }); }
        def('documentElement', root); def('head', head); def('body', body); def('defaultView', null); def('readyState', 'complete');
        def('querySelector', function (q) { return root.querySelector(q); });
        def('querySelectorAll', function (q) { return root.querySelectorAll(q); });
        def('getElementById', function (id) { return root.querySelector('[id="' + String(id).replace(/"/g, '\\"') + '"]'); });
        def('getElementsByTagName', function (n) { return root.getElementsByTagName(n); });
        def('getElementsByClassName', function (n) { return root.getElementsByClassName(n); });
        def('createElement', function (n) { return d.createElement(n); });
        return doc;
      },
      createDocument: function () { return this.createHTMLDocument(''); },
      hasFeature: function () { return true; }
    };
    d.fonts = { ready: Promise.resolve(), load: function () { return Promise.resolve([]); }, check: function () { return true; }, addEventListener: function () {} };
    d.adoptedStyleSheets = [];
    // The document's addresses (YouTube builds `new URL(path, document.baseURI)`; with `undefined` that throws).
    function dprop(k, f) { if (!(k in d)) Object.defineProperty(d, k, { configurable: true, enumerable: true, get: f }); }
    dprop('URL', function () { return g.location ? g.location.href : 'about:blank'; });
    dprop('documentURI', function () { return g.location ? g.location.href : 'about:blank'; });
    dprop('baseURI', function () {
      var b = d.querySelector('base[href]'), loc = g.__baseHref || (g.location ? g.location.href : 'about:blank');
      if (!b) return loc;
      try { return new g.URL(b.getAttribute('href'), loc).href; } catch (e) { return loc; }
    });
    dprop('domain', function () { return g.location ? g.location.hostname : ''; });
    dprop('referrer', function () { return ''; });
    dprop('characterSet', function () { return 'UTF-8'; });
    dprop('contentType', function () { return 'text/html'; });
    dprop('compatMode', function () { return 'CSS1Compat'; });
    Object.defineProperty(d, 'styleSheets', { configurable: true, enumerable: true, get: function () { return g.__styleSheets(); } });
    // The collections of the document (page code runs `Array.from(document.scripts)`; a real engine throws on undefined).
    [['scripts', 'script'], ['images', 'img'], ['forms', 'form'], ['links', 'a[href],area[href]'], ['anchors', 'a[name]'], ['embeds', 'embed']].forEach(function (p) {
      if (!(p[0] in d)) Object.defineProperty(d, p[0], { configurable: true, enumerable: true, get: function () { return d.querySelectorAll(p[1]); } });
    });
  };
  // While a page script runs, `document.currentScript` is its element (module loaders read the script's own address).
  g.__setCurrentScript = function (el) { Object.defineProperty(document, 'currentScript', { value: el || null, configurable: true, writable: true }); };
  g.__setLocation = function (parts) {
    var loc = g.location = g.location || {};
    if (!loc.__setHref) {
      // `location.href = url`, `assign`, `replace` and `reload` ask the browser to navigate (once the page is loaded).
      var cur = loc.href;
      Object.defineProperty(loc, 'href', { configurable: true, enumerable: true, get: function () { return cur; }, set: function (v) { g.__navigate(abs(v)); } });
      Object.defineProperty(loc, '__setHref', { value: function (v) { cur = v; } });
    }
    for (var k in parts) { if (k === 'href') loc.__setHref(parts[k]); else loc[k] = parts[k]; }
    loc.assign = loc.replace = function (u) { g.__navigate(abs(u)); };
    loc.reload = function () { g.__navigate(String(loc.href)); };
    loc.toString = function () { return loc.href; };
  };
  function stage() { if (g.__loadStage) g.__loadStage.apply(null, arguments); }
  var told = false;
  // The page is parsed: before the deferred scripts, which may ask for it.
  g.__parsed = function () {
    var d = g.document;
    if (d.readyState !== 'loading') return;
    stage('domInteractive'); d.readyState = 'interactive'; dispatch(d, new Event('readystatechange'));
  };
  // The deferred scripts ran; `async` ones may still be on their way.
  g.__contentLoaded = function () {
    var d = g.document;
    g.__parsed();
    if (told) return;
    told = true;
    stage('domContentLoadedEventStart'); dispatch(d, new Event('DOMContentLoaded', { bubbles: true })); stage('domContentLoadedEventEnd');
  };
  g.__finishLoading = function () {
    var d = g.document;
    g.__contentLoaded();
    stage('domComplete');
    d.readyState = 'complete'; dispatch(d, new Event('readystatechange'));
    // `<body onload="…">` is the window's handler: pages that only pass a form on to the next one send it there.
    var code = d.body && d.body.getAttribute('onload');
    if (code && !g.onload) try { g.onload = (0, g.eval)('(function (event) {' + code + '\n})'); } catch (e) { g.__reportError(e); }
    stage('loadEventStart'); dispatch(g, new Event('load')); stage('loadEventEnd');
  };
  g.navigator = { userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36', language: 'en-US', languages: ['en-US', 'en'], platform: 'Linux x86_64', onLine: true, cookieEnabled: true, hardwareConcurrency: 4, deviceMemory: 8, maxTouchPoints: 0, vendor: 'Google Inc.', webdriver: false, sendBeacon: function () { return true; }, mediaDevices: {}, serviceWorker: undefined, clipboard: {}, userAgentData: undefined };
  g.screen = { width: 1920, height: 1080, availWidth: 1920, availHeight: 1080, colorDepth: 24, pixelDepth: 24, orientation: { type: 'landscape-primary', angle: 0, onchange: null, addEventListener: function () {}, removeEventListener: function () {}, dispatchEvent: function () { return true; }, lock: function () { return Promise.reject(new Error('NotSupportedError')); }, unlock: function () {} }, availLeft: 0, availTop: 0, isExtended: false };
  g.history = { length: 1, state: null, pushState: function (s) { this.state = s; }, replaceState: function (s) { this.state = s; }, back: function () {}, forward: function () {}, go: function () {}, scrollRestoration: 'auto' };
  ['innerWidth', 'outerWidth'].forEach(function (k) { Object.defineProperty(g, k, { get: function () { return Math.round(__viewport()[0]); }, set: function () {}, configurable: true, enumerable: true }); }); ['innerHeight', 'outerHeight'].forEach(function (k) { Object.defineProperty(g, k, { get: function () { return Math.round(__viewport()[1]); }, set: function () {}, configurable: true, enumerable: true }); }); g.devicePixelRatio = 1; g.scrollX = g.scrollY = g.pageXOffset = g.pageYOffset = 0;
  // __matchesMedia is in media.js. Lists report a change when the window is resized.
  var mediaLists = null;
  // `visualViewport` (pages test `'addEventListener' in visualViewport`) and the network information.
  (function () {
    var noop = function () {};
    var vv = { offsetLeft: 0, offsetTop: 0, pageLeft: 0, pageTop: 0, scale: 1, onresize: null, onscroll: null, addEventListener: noop, removeEventListener: noop, dispatchEvent: function () { return true; } };
    Object.defineProperty(vv, 'width', { get: function () { return g.innerWidth; }, enumerable: true });
    Object.defineProperty(vv, 'height', { get: function () { return g.innerHeight; }, enumerable: true });
    g.visualViewport = vv;
    g.navigator.serviceWorker = { controller: null, ready: new Promise(function () {}), oncontrollerchange: null, onmessage: null, addEventListener: noop, removeEventListener: noop, dispatchEvent: function () { return true; },
      register: function () { return Promise.reject(new TypeError('Failed to register a ServiceWorker: not supported')); }, getRegistration: function () { return Promise.resolve(undefined); }, getRegistrations: function () { return Promise.resolve([]); }, startMessages: noop };
    g.navigator.connection = { effectiveType: '4g', downlink: 10, rtt: 50, saveData: false, type: 'wifi', onchange: null, addEventListener: noop, removeEventListener: noop };
  })();
  g.matchMedia = function (q) {
    // Only from the first use on, so pages that never ask have no listener of ours on the window.
    if (!mediaLists) { mediaLists = []; g.addEventListener('resize', function () { mediaLists.slice().forEach(function (check) { check(); }); }); }
    var ls = [], last = g.__matchesMedia(q);
    var mql = {
      media: String(q), onchange: null,
      get matches() { return g.__matchesMedia(q); },
      addListener: function (f) { if (f) ls.push(f); },
      removeListener: function (f) { ls = ls.filter(function (x) { return x !== f; }); },
      addEventListener: function (t, f) { if (t === 'change' && f) ls.push(f); },
      removeEventListener: function (t, f) { if (t === 'change') ls = ls.filter(function (x) { return x !== f; }); }
    };
    mediaLists.push(function () {
      var now = g.__matchesMedia(q);
      if (now === last) return;
      last = now;
      var e = { type: 'change', matches: now, media: String(q), target: mql, currentTarget: mql };
      if (typeof mql.onchange === 'function') ls.concat(mql.onchange).forEach(call); else ls.slice().forEach(call);
      function call(f) { try { typeof f === 'function' ? f.call(mql, e) : f.handleEvent(e); } catch (x) { console.error(x); } }
    });
    if (mediaLists.length > 200) mediaLists.shift();
    return mql;
  };
  // CSS initial values, so scripts that test `top !== 'auto'` or `maxWidth !== 'none'` (iron-fit, which centres
  // YouTube's dialogs) see an element that is not positioned; values set inline win.
  var CSS_INITIAL = { fontSize: '16px', display: 'block', visibility: 'visible', position: 'static', direction: 'ltr', top: 'auto', right: 'auto', bottom: 'auto', left: 'auto', zIndex: 'auto', width: 'auto', height: 'auto', maxWidth: 'none', maxHeight: 'none', minWidth: '0px', minHeight: '0px', marginTop: '0px', marginRight: '0px', marginBottom: '0px', marginLeft: '0px', paddingTop: '0px', paddingRight: '0px', paddingBottom: '0px', paddingLeft: '0px', opacity: '1', overflow: 'visible', overflowX: 'visible', overflowY: 'visible', boxSizing: 'content-box', float: 'none', cursor: 'auto', transform: 'none', pointerEvents: 'auto', fontWeight: '400', lineHeight: 'normal', textAlign: 'start', color: 'rgb(0, 0, 0)', backgroundColor: 'rgba(0, 0, 0, 0)', content: 'normal', borderTopWidth: '0px', borderRightWidth: '0px', borderBottomWidth: '0px', borderLeftWidth: '0px', letterSpacing: 'normal', whiteSpace: 'normal', verticalAlign: 'baseline', textDecoration: 'none solid rgb(0, 0, 0)', fontFamily: 'serif', fontStyle: 'normal' };
  g.getComputedStyle = function (el) {
    var s = (el && el.nodeType === 1 && styleOf.call(el)) || {}; var r = {}; var dashed = {};
    for (var n in CSS_INITIAL) { r[n] = CSS_INITIAL[n]; dashed[dash(n)] = CSS_INITIAL[n]; }
    // The host's computed values for the element (after the last layout): flat `[name, value, …]`.
    var cv = el && el.nodeType === 1 && g.__computedAll ? g.__computedAll(el) : null;
    if (cv) for (var q = 0; q + 1 < cv.length; q += 2) { var kk = cv[q]; dashed[kk] = cv[q + 1]; r[kk.replace(/-([a-z])/g, function (m, x) { return x.toUpperCase(); })] = cv[q + 1]; }
    if (s[DECLS]) { sync(s); for (var k in s[DECLS]) { var c = k.replace(/-([a-z])/g, function (m, x) { return x.toUpperCase(); }); r[c] = s[DECLS][k]; dashed[k] = s[DECLS][k]; } }
    r.getPropertyValue = function (k) { k = String(k); var v = dashed[k]; return v === undefined ? '' : v; };
    return r;
  };
  g.scrollTo = g.scrollBy = g.scroll = g.focus = g.blur = g.open = g.close = g.alert = g.print = function () {};
  g.getSelection = function () { return { rangeCount: 0, removeAllRanges: function () {}, addRange: function () {}, toString: function () { return ''; } }; };
  var store = function () { var d = {}; return { getItem: function (k) { return d.hasOwnProperty(k) ? d[k] : null; }, setItem: function (k, v) { d[k] = String(v); }, removeItem: function (k) { delete d[k]; }, clear: function () { d = {}; }, key: function (i) { return Object.keys(d)[i] || null; }, get length() { return Object.keys(d).length; } }; };
  g.localStorage = store(); g.sessionStorage = store();
  // ---- URL, fetch, XMLHttpRequest (GET of text only, through the host's blocking fetch) ----
  function URLSearchParams(init) {
    this._l = [];
    var s = typeof init === 'string' ? init.replace(/^\?/, '') : '';
    if (s) { var parts = s.split('&'); for (var i = 0; i < parts.length; i++) { if (!parts[i]) continue; var kv = parts[i].split('='); this._l.push([decodeURIComponent((kv[0] || '').replace(/\+/g, ' ')), decodeURIComponent((kv.slice(1).join('=') || '').replace(/\+/g, ' '))]); } }
    else if (init instanceof URLSearchParams) this._l = init._l.map(function (p) { return [p[0], p[1]]; });
    else if (Array.isArray(init)) this._l = init.map(function (p) { return [String(p[0]), String(p[1])]; });
    else if (init && typeof init === 'object') { for (var k in init) this._l.push([k, String(init[k])]); }
  }
  URLSearchParams.prototype.get = function (k) { for (var i = 0; i < this._l.length; i++) if (this._l[i][0] === k) return this._l[i][1]; return null; };
  URLSearchParams.prototype.getAll = function (k) { return this._l.filter(function (p) { return p[0] === k; }).map(function (p) { return p[1]; }); };
  URLSearchParams.prototype.has = function (k) { return this.get(k) !== null; };
  URLSearchParams.prototype.set = function (k, v) { this['delete'](k); this._l.push([k, String(v)]); };
  URLSearchParams.prototype.append = function (k, v) { this._l.push([k, String(v)]); };
  URLSearchParams.prototype['delete'] = function (k) { this._l = this._l.filter(function (p) { return p[0] !== k; }); };
  URLSearchParams.prototype.forEach = function (f) { this._l.forEach(function (p) { f(p[1], p[0]); }); };
  URLSearchParams.prototype.keys = function () { return this._l.map(function (p) { return p[0]; })[Symbol.iterator](); };
  URLSearchParams.prototype.values = function () { return this._l.map(function (p) { return p[1]; })[Symbol.iterator](); };
  URLSearchParams.prototype.entries = URLSearchParams.prototype[Symbol.iterator] = function () { return this._l.map(function (p) { return [p[0], p[1]]; })[Symbol.iterator](); };
  Object.defineProperty(URLSearchParams.prototype, 'size', { get: function () { return this._l.length; }, configurable: true });
  URLSearchParams.prototype.toString = function () { return this._l.map(function (p) { return encodeURIComponent(p[0]) + '=' + encodeURIComponent(p[1]); }).join('&'); };
  g.URLSearchParams = URLSearchParams;
  function URL(u, base) {
    var abs = __resolveUrl(String(u), base === undefined ? '' : String(base)), p = abs && __urlParts(abs);
    if (!p) throw new TypeError("Failed to construct 'URL': Invalid URL");
    for (var k in p) this[k] = p[k];
    this.searchParams = new URLSearchParams(this.search);
  }
  URL.prototype.toString = URL.prototype.toJSON = function () { return this.href; };
  URL.createObjectURL = function () { return 'blob:nexus'; }; URL.revokeObjectURL = function () {};
  g.URL = URL;
  function Headers(init) { this._h = {}; if (!init) return; if (init._h) init = init._h; if (Array.isArray(init)) { for (var i = 0; i < init.length; i++) this._h[String(init[i][0]).toLowerCase()] = init[i][1]; } else for (var k in init) this._h[k.toLowerCase()] = init[k]; }
  Headers.prototype.get = function (k) { var v = this._h[String(k).toLowerCase()]; return v === undefined ? null : v; };
  Headers.prototype.set = function (k, v) { this._h[String(k).toLowerCase()] = String(v); };
  Headers.prototype.has = function (k) { return String(k).toLowerCase() in this._h; };
  Headers.prototype.append = Headers.prototype.set; Headers.prototype.forEach = function (f) { for (var k in this._h) f(this._h[k], k); };
  g.Headers = Headers;
  function abs(u) { try { return new URL(String(u), g.location && g.location.href).href; } catch (e) { return String(u); } }
  // The body is a string: text, or (`_bin`) one char per byte.
  function Response(body, init) { init = init || {}; this._bin = false; if (body && typeof body === 'object' && (body instanceof ArrayBuffer || body.BYTES_PER_ELEMENT)) { this._b = toBinary(body); this._bin = true; } else this._b = body === undefined || body === null ? '' : String(body); this.status = init.status === undefined ? 200 : init.status; this.ok = this.status >= 200 && this.status < 300; this.statusText = init.statusText || ''; this.headers = new Headers(init.headers); this.url = ''; this.bodyUsed = false; }
  function bodyText(r) { if (!r._bin) return r._b; try { return decodeURIComponent(escape(r._b)); } catch (e) { return r._b; } }
  Response.prototype.text = function () { return Promise.resolve(bodyText(this)); };
  Response.prototype.json = function () { var r = this; return new Promise(function (res, rej) { try { res(JSON.parse(bodyText(r))); } catch (e) { rej(e); } }); };
  Response.prototype.clone = function () { var r = new Response(this._b, { status: this.status, headers: this.headers }); r._bin = this._bin; r.url = this.url; return r; };
  // The UTF-8 bytes of `s` (a lone surrogate becomes U+FFFD); by hand, the Nexus VM's `encodeURIComponent` is not it.
  function utf8Buffer(s) {
    var n = 0, i, c, d, k = 0;
    for (i = 0; i < s.length; i++) { c = s.charCodeAt(i); if (c < 0x80) n += 1; else if (c < 0x800) n += 2; else if (c >= 0xd800 && c < 0xdc00 && (s.charCodeAt(i + 1) & 0xfc00) === 0xdc00) { n += 4; i++; } else n += 3; }
    var u = new Uint8Array(n);
    for (i = 0; i < s.length; i++) {
      c = s.charCodeAt(i);
      if (c >= 0xd800 && c < 0xe000) { d = s.charCodeAt(i + 1); if (c < 0xdc00 && (d & 0xfc00) === 0xdc00) { c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00); i++; } else c = 0xfffd; }
      if (c < 0x80) u[k++] = c;
      else if (c < 0x800) { u[k++] = 0xc0 | (c >> 6); u[k++] = 0x80 | (c & 63); }
      else if (c < 0x10000) { u[k++] = 0xe0 | (c >> 12); u[k++] = 0x80 | ((c >> 6) & 63); u[k++] = 0x80 | (c & 63); }
      else { u[k++] = 0xf0 | (c >> 18); u[k++] = 0x80 | ((c >> 12) & 63); u[k++] = 0x80 | ((c >> 6) & 63); u[k++] = 0x80 | (c & 63); }
    }
    return u.buffer || u;
  }
  Response.prototype.arrayBuffer = function () { return Promise.resolve(this._bin ? toBuffer(this._b) : utf8Buffer(this._b)); };
  Response.error = function () { return new Response('', { status: 0 }); };
  g.Response = Response;
  if (!g.Animation) { g.Animation = function () { this.currentTime = 0; this.playState = 'finished'; this.finished = Promise.resolve(this); }; g.Animation.prototype = { play: function () {}, pause: function () {}, cancel: function () {}, finish: function () {}, reverse: function () {}, addEventListener: function () {}, removeEventListener: function () {} }; }
  g.Request = function (u, o) { var r = u && u.url ? u : null; this.url = abs(r ? r.url : u); this.method = ((o && o.method) || (r && r.method) || 'GET').toUpperCase(); this.headers = new Headers((o && o.headers) || (r && r.headers)); this.body = o && o.body !== undefined ? o.body : r ? r.body : null; };
  // Video data is not played: refuse it at once instead of blocking the script thread on a slow download.
  // Requests that never matter for what is drawn (video data, ad/tracking pings, the bare-origin probe) fail at once instead of blocking the page on the network.
  function isMedia(url) { return /^https?:\/\/[^\/]*(googlevideo|doubleclick)\.(com|net)\//.test(url) || /\/videoplayback(\?|$)/.test(url); }
  function parseHttp(raw) {
    if (raw === null || raw === '') return null;
    var i = raw.indexOf('\u0001'), head = raw.slice(0, i).split('\n'), h = {};
    for (var j = 1; j < head.length; j++) { var p = head[j].indexOf(':'); if (p > 0) h[head[j].slice(0, p).toLowerCase()] = head[j].slice(p + 1).trim(); }
    return { status: parseInt(head[0], 10), headers: h, text: raw.slice(i + 1) };
  }
  // The same, for an exchange whose head and body arrive apart (no 10 MB string to copy and slice).
  function parseParts(head, text) {
    if (head === '') return null;
    var lines = head.split('\n'), h = {};
    for (var j = 1; j < lines.length; j++) { var p = lines[j].indexOf(':'); if (p > 0) h[lines[j].slice(0, p).toLowerCase()] = lines[j].slice(p + 1).trim(); }
    return { status: parseInt(lines[0], 10), bin: lines[0].indexOf('bin') > 0, headers: h, text: text };
  }
  function hlines(hdrs) { var lines = ''; for (var k in hdrs) lines += k + ': ' + hdrs[k] + '\n'; return lines; }
  function bstr(body) {
    if (body === undefined || body === null) return '';
    if (typeof body === 'string') return body;
    // Binary bodies (typed arrays, ArrayBuffers) cross as one char per byte behind a marker.
    var a = body.BYTES_PER_ELEMENT === 1 ? body : body._b ? body._b : body.buffer && body.buffer._b ? body.buffer._b : null;
    if (a) { var parts = ['\u0000BIN:']; for (var i = 0; i < a.length; i++) parts.push(String.fromCharCode(a[i] & 255)); return parts.join(''); }
    return String(body);
  }
  // Blocking exchange (synchronous XMLHttpRequest).
  g.__httpAsync = httpAsync; g.__httpSync = http;
  function reach(how) { return how ? how.mode + ' ' + how.credentials : 'cors same-origin'; }
  function http(method, url, hdrs, body, how) {
    if (isMedia(url)) return null;
    return parseHttp(__http(method, url, hlines(hdrs), bstr(body), reach(how)));
  }
  // Exchanges run on their own threads; the host hands the results back through __pumpHttp, so requests overlap.
  var pend = {};
  function httpAsync(method, url, hdrs, body, cb, bin, how) {
    // Video data over an asynchronous request is fetched like anything else (a MediaSource can play it); a synchronous one would block the script thread.
    if (isMedia(url) && !/^https?:\/\/[^\/]*googlevideo\.com\/videoplayback\?/.test(url)) { setTimeout(function () { cb(null); }, 0); return; }
    // `bin`: true for bytes, 'auto' for text unless the answer is none.
    pend[__httpStart(bin ? method + (bin === 'auto' ? '#auto' : '#bin') : method, url, hlines(hdrs), bstr(body), reach(how))] = cb;
  }
  g.__pumpHttp = function () {
    var n = 0, r;
    while ((r = __httpTake()) !== null) {
      var id = r[0], cb = pend[id]; delete pend[id]; n++;
      if (cb) { try { cb(parseParts(r[1], r[2])); } catch (e) { setTimeout(function () { throw e; }, 0); } }
    }
    return n;
  };
  function hobj(h) { var o = {}; if (!h) return o; if (h._h) { for (var k in h._h) o[k] = h._h[k]; } else if (Array.isArray(h)) { h.forEach(function (p) { o[p[0]] = p[1]; }); } else { for (var k2 in h) o[k2] = h[k2]; } return o; }
  g.PromiseRejectionEvent = function (type, init) { this.type = type; this.promise = init && init.promise; this.reason = init && init.reason; };
  // Tuning: the page's idle-priority scheduler is starved while our (slower) interpreter keeps higher
  // priorities busy, so icons never load. Ask the page's own flags to load icons immediately instead.
  (function () {
    var cfg = {}, flags = {}, over = { wil_icon_render_when_idle: false, wil_icon_load_immediately: true };
    Object.defineProperty(cfg, 'EXPERIMENT_FLAGS', { configurable: true, enumerable: true,
      get: function () { return flags; },
      set: function (v) { flags = v || {}; for (var k in over) flags[k] = over[k]; } });
    g.yt = g.yt || {}; if (!g.yt.config_) g.yt.config_ = cfg;
  })();
  // Diagnostics (shown with NEXUS_JS_CONSOLE): a promise rejection a page catches silently, and the cookies it writes.
  (function () {
    var oc = Promise.prototype.catch;
    Promise.prototype.catch = function (f) {
      if (typeof f !== 'function') return oc.call(this, f);
      return oc.call(this, function (e) {
        try { console.log('promise caught: ' + String(e && e.stack ? e.stack : e).slice(0, 400)); } catch (x) {}
        return f.apply(this, arguments);
      });
    };
  })();
  g.fetch = function (u, o) {
    var url = abs(u && u.url ? u.url : u), method = ((o && o.method) || (u && u.method) || 'GET').toUpperCase();
    var hd = hobj((o && o.headers) || (u && u.headers)), body = o && o.body !== undefined ? o.body : u && u.body;
    return new Promise(function (res, rej) {
      httpAsync(method, url, hd, body, function (r) {
        if (!r) return rej(new TypeError('Failed to fetch'));
        var resp = new Response(r.text, { status: r.status, headers: r.headers }); resp._bin = !!r.bin; resp.url = url; res(resp);
      }, 'auto');
    });
  };
  g.XMLHttpRequest = function () { this.readyState = 0; this.status = 0; this.responseText = ''; this.response = ''; this._h = {}; this._rh = {}; };
  var XP = g.XMLHttpRequest.prototype;
  XP.open = function (m, u) { this._m = String(m).toUpperCase(); this._u = abs(u); this.readyState = 1; };
  XP.setRequestHeader = function (k, v) { this._h[k] = v; };
  // A body that came as one char per byte, as an ArrayBuffer.
  function toBuffer(t) { var u = new Uint8Array(t.length); for (var i = 0; i < t.length; i++) u[i] = t.charCodeAt(i); return u.buffer || u; }
  XP.abort = function () {};
  XP.getResponseHeader = function (k) { var v = this._rh[String(k).toLowerCase()]; return v === undefined ? null : v; };
  XP.getAllResponseHeaders = function () { var s = ''; for (var k in this._rh) s += k + ': ' + this._rh[k] + '\r\n'; return s; };
  XP.addEventListener = function (t, f) { var e = this._ev || (this._ev = {}); (e[t] || (e[t] = [])).push(f); };
  XP.removeEventListener = function (t, f) { var a = this._ev && this._ev[t], i = a ? a.indexOf(f) : -1; if (i >= 0) a.splice(i, 1); };
  function xfire(x, t) { var a = x._ev && x._ev[t]; if (!a) return; a = a.slice(); for (var i = 0; i < a.length; i++) { try { a[i].call(x, { type: t, target: x }); } catch (e) { setTimeout(function () { throw e; }, 0); } } }
  XP.send = function (body) {
    var self = this;
    httpAsync(self._m, self._u, self._h, body, function (r) {
      self.readyState = 4;
      if (!r) { self.status = 0; if (self.onerror) self.onerror({}); xfire(self, 'error'); }
      else {
        self.status = r.status; self._rh = r.headers; self.responseText = r.text; self.responseURL = self._u;
        self.response = self.responseType === 'json' ? (function () { try { return JSON.parse(r.text); } catch (e) { return null; } })() : self.responseType === 'arraybuffer' ? toBuffer(r.text) : r.text;
        if (self.onload) self.onload({}); xfire(self, 'load');
      }
      if (self.onreadystatechange) self.onreadystatechange({}); xfire(self, 'readystatechange'); if (self.onloadend) self.onloadend({}); xfire(self, 'loadend');
    }, self.responseType === 'arraybuffer');
  };
  g.AbortController = function () { var l = []; this.signal = { aborted: false, reason: undefined, addEventListener: function (t, f) { l.push(f); }, removeEventListener: function () {}, throwIfAborted: function () {} }; this.abort = function (r) { this.signal.aborted = true; this.signal.reason = r; l.forEach(function (f) { f({}); }); }; };
  // `name`, `message` and `code` are getters of the prototype (Web IDL); the values lie in the object. A page may put
  // its own `code` on `Error.prototype`: nothing here is an assignment that would meet it.
  (function () {
    var codes = { IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4, InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8, NotSupportedError: 9, InUseAttributeError: 10, InvalidStateError: 11, SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14, InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18, NetworkError: 19, AbortError: 20, URLMismatchError: 21, QuotaExceededError: 22, TimeoutError: 23, InvalidNodeTypeError: 24, DataCloneError: 25 };
    function put(o, k, v, open) { Object.defineProperty(o, k, { value: v, configurable: true, writable: !!open, enumerable: false }); }
    function DOMException(m, n) {
      var name = 'Error', stack;
      if (n !== null && typeof n === 'object') { name = n.name === undefined ? 'Error' : String(n.name); if ('cause' in n) put(this, 'cause', n.cause, true); } else if (n !== undefined) name = String(n);
      put(this, '__m', m === undefined ? '' : String(m)); put(this, '__n', name);
      stack = String(new Error(this.__m).stack || '').replace(/^Error(: )?/, name + '$1');
      put(this, 'stack', stack || name + ': ' + this.__m, true);
    }
    var P = DOMException.prototype = Object.create(Error.prototype);
    put(P, 'constructor', DOMException, true);
    function field(k, get) { Object.defineProperty(P, k, { get: get, set: undefined, configurable: true, enumerable: true }); }
    field('name', function () { return this.__n === undefined ? 'Error' : this.__n; });
    field('message', function () { return this.__m === undefined ? '' : this.__m; });
    field('code', function () { return codes.hasOwnProperty(this.__n) ? codes[this.__n] : 0; });
    P.toString = function () { return this.name + (this.message ? ': ' + this.message : ''); }; put(P, 'toString', P.toString, true);
    [['INDEX_SIZE_ERR', 1], ['DOMSTRING_SIZE_ERR', 2], ['HIERARCHY_REQUEST_ERR', 3], ['WRONG_DOCUMENT_ERR', 4], ['INVALID_CHARACTER_ERR', 5], ['NO_DATA_ALLOWED_ERR', 6], ['NO_MODIFICATION_ALLOWED_ERR', 7], ['NOT_FOUND_ERR', 8], ['NOT_SUPPORTED_ERR', 9], ['INUSE_ATTRIBUTE_ERR', 10], ['INVALID_STATE_ERR', 11], ['SYNTAX_ERR', 12], ['INVALID_MODIFICATION_ERR', 13], ['NAMESPACE_ERR', 14], ['INVALID_ACCESS_ERR', 15], ['VALIDATION_ERR', 16], ['TYPE_MISMATCH_ERR', 17], ['SECURITY_ERR', 18], ['NETWORK_ERR', 19], ['ABORT_ERR', 20], ['URL_MISMATCH_ERR', 21], ['QUOTA_EXCEEDED_ERR', 22], ['TIMEOUT_ERR', 23], ['INVALID_NODE_TYPE_ERR', 24], ['DATA_CLONE_ERR', 25]].forEach(function (c) { [DOMException, P].forEach(function (o) { Object.defineProperty(o, c[0], { value: c[1], enumerable: true }); }); });
    g.DOMException = DOMException;
  })();
  g.NodeFilter = { SHOW_ALL: 4294967295, SHOW_ELEMENT: 1, SHOW_TEXT: 4, SHOW_COMMENT: 128, FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3 };
  g.AbortSignal = function () { this.aborted = false; }; g.AbortSignal.abort = function () { var s = new g.AbortSignal(); s.aborted = true; return s; }; g.AbortSignal.timeout = function () { return new g.AbortSignal(); };
  g.Image = function (w, h) { var i = document.createElement('img'); if (w !== undefined) i.setAttribute('width', w); if (h !== undefined) i.setAttribute('height', h); return i; };
  // ---- <video> and <audio>: the host (nexus-media) loads, decodes and plays; the element asks it through `__media`. ----
  // State lives in the host once a source is loaded; before that (and without a host) the properties answer as an
  // element with no source does. Files are played whole (mp4, webm with H.264/VP8 and AAC/MP3/Vorbis, ogg, wav, flac);
  // MediaSource: see below.
  function isMediaEl(o) { return o && o.nodeType === 1 && (o.localName === 'video' || o.localName === 'audio'); }
  function mset(el, k, v) { Object.defineProperty(el, '__m_' + k, { value: v, writable: true, configurable: true }); }
  function mediaSrc(el) {
    if (el.getAttribute('src')) return address.call(el, 'src');
    for (var c = el.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === 1 && c.localName === 'source' && c.getAttribute('src')) {
        var t = c.getAttribute('type');
        if (!t || __media(null, 'can', t)) return address.call(c, 'src');
      }
    }
    return '';
  }
  // Makes sure the host plays what the element's `src` (or first usable `<source>`) names now; false without a source.
  function mediaEnsure(el) {
    var url = mediaSrc(el);
    if (url === (el.__msrc || '')) return !!url;
    if (el.__msrc !== url) mseDetach(el.__msrc);
    Object.defineProperty(el, '__msrc', { value: url, writable: true, configurable: true });
    if (!url) { __media(el, 'unload', ''); return false; }
    var vol = el.__m_vol === undefined ? 1 : el.__m_vol, muted = el.__m_muted === undefined ? el.hasAttribute('muted') : el.__m_muted;
    mseAttach(url);
    __media(el, 'load', [url, vol, muted ? 1 : 0, el.hasAttribute('loop') ? 1 : 0, el.hasAttribute('autoplay') ? 1 : 0].join('\t'));
    return true;
  }
  // [paused, ended, seeking, time, duration, readyState, networkState, videoWidth, videoHeight, volume, muted, loop, rate, errorCode, errorMessage]
  function mstate(el) {
    var s = __media(el, 'state', '');
    if (!s) return null;
    var p = s.split('|');
    return { paused: p[0] === '1', ended: p[1] === '1', seeking: p[2] === '1', time: +p[3], duration: +p[4], ready: +p[5], network: +p[6], vw: +p[7], vh: +p[8], volume: +p[9], muted: p[10] === '1', loop: p[11] === '1', rate: +p[12], errCode: +p[13], errMsg: p.slice(14).join('|') };
  }
  function timeRanges(list) {
    function at(i, k) { if (!(i >= 0 && i < list.length)) throw new g.DOMException('Index out of range', 'IndexSizeError'); return list[i][k]; }
    return { length: list.length, start: function (i) { return at(i, 0); }, end: function (i) { return at(i, 1); } };
  }
  // What the host says of a `MediaSource` ("start:end,…"): of one buffer, or of all of them together.
  function mseRanges(id, buffer) {
    var s = __media(null, 'mse_ranges', buffer === undefined ? id : id + '\t' + buffer);
    return timeRanges(s ? s.split(',').map(function (r) { var p = r.split(':'); return [+p[0], +p[1]]; }) : []);
  }
  function mseOf(url) { var m = /^blob:nexus-mse\/(\d+)$/.exec(url || ''); return (m && mseSources[m[1]]) || null; }
  function ranges(el) {
    var st = mstate(el), ms = mseOf(el.__msrc);
    if (ms && st) return mseRanges(ms.__id);
    return timeRanges(st && st.ready >= 1 && st.duration === st.duration ? [[0, st.duration]] : []);
  }
  var MEDIA = 'video audio';
  only('src', MEDIA, function () { return address.call(this, 'src'); }, function (v) { this.setAttribute('src', v); mediaEnsure(this); });
  only('currentSrc', MEDIA, function () { return mediaEnsure(this) ? this.__msrc : ''; });
  only('srcObject', MEDIA, function () { return null; });
  only('paused', MEDIA, function () { var s = mstate(this); return s ? s.paused : true; });
  only('ended', MEDIA, function () { var s = mstate(this); return s ? s.ended : false; });
  only('seeking', MEDIA, function () { var s = mstate(this); return s ? s.seeking : false; });
  only('duration', MEDIA, function () { var s = mstate(this); return s ? s.duration : NaN; });
  only('readyState', MEDIA, function () { var s = mstate(this); return s ? s.ready : 0; });
  only('networkState', MEDIA, function () { var s = mstate(this); return s ? s.network : (mediaSrc(this) ? 2 : 0); });
  only('videoWidth', MEDIA, function () { var s = mstate(this); return s ? s.vw : 0; });
  only('videoHeight', MEDIA, function () { var s = mstate(this); return s ? s.vh : 0; });
  only('error', MEDIA, function () { var s = mstate(this); return s && s.errCode ? { code: s.errCode, message: s.errMsg, MEDIA_ERR_ABORTED: 1, MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 } : null; });
  only('buffered', MEDIA, function () { return ranges(this); });
  // A `MediaSource` can be sought anywhere up to its duration (data comes when the page sees the seek).
  only('seekable', MEDIA, function () { var st = mstate(this); return mseOf(this.__msrc) ? timeRanges(st && st.duration === st.duration ? [[0, st.duration]] : []) : ranges(this); });
  only('played', MEDIA, function () { return ranges(this); });
  only('textTracks', MEDIA, function () { return []; });
  only('currentTime', MEDIA, function () { var s = mstate(this); return s ? s.time : (this.__m_ct || 0); },
    function (v) { v = +v; if (v !== v) throw new TypeError('The provided double value is non-finite.'); mset(this, 'ct', v); if (mediaEnsure(this)) __media(this, 'seek', String(v)); });
  only('volume', MEDIA, function () { var s = mstate(this); return s ? s.volume : (this.__m_vol === undefined ? 1 : this.__m_vol); },
    function (v) { v = +v; if (!(v >= 0 && v <= 1)) throw new g.DOMException('The volume provided is outside the range [0, 1].', 'IndexSizeError'); mset(this, 'vol', v); __media(this, 'volume', String(v)); });
  only('muted', MEDIA, function () { var s = mstate(this); return s ? s.muted : (this.__m_muted === undefined ? this.hasAttribute('muted') : this.__m_muted); },
    function (v) { mset(this, 'muted', !!v); __media(this, 'muted', v ? '1' : '0'); });
  only('defaultMuted', MEDIA, function () { return this.hasAttribute('muted'); }, function (v) { if (v) this.setAttribute('muted', ''); else this.removeAttribute('muted'); });
  only('loop', MEDIA, function () { return this.hasAttribute('loop'); }, function (v) { if (v) this.setAttribute('loop', ''); else this.removeAttribute('loop'); __media(this, 'loop', v ? '1' : '0'); });
  only('autoplay', MEDIA, function () { return this.hasAttribute('autoplay'); }, function (v) { if (v) this.setAttribute('autoplay', ''); else this.removeAttribute('autoplay'); });
  only('controls', MEDIA, function () { return this.hasAttribute('controls'); }, function (v) { if (v) this.setAttribute('controls', ''); else this.removeAttribute('controls'); });
  only('playbackRate', MEDIA, function () { var s = mstate(this); return s ? s.rate : (this.__m_rate || 1); }, function (v) { v = +v; mset(this, 'rate', v); __media(this, 'rate', String(v)); });
  only('defaultPlaybackRate', MEDIA, function () { return 1; });
  only('preservesPitch', MEDIA, function () { return true; }, function () {});
  only('preload', MEDIA, function () { return this.getAttribute('preload') || 'auto'; }, function (v) { this.setAttribute('preload', v); });
  only('crossOrigin', MEDIA, function () { return this.getAttribute('crossorigin'); }, function (v) { if (v === null) this.removeAttribute('crossorigin'); else this.setAttribute('crossorigin', v); });
  only('poster', 'video', function () { return address.call(this, 'poster'); }, function (v) { this.setAttribute('poster', v); });
  only('playsInline', 'video', function () { return this.hasAttribute('playsinline'); }, function (v) { if (v) this.setAttribute('playsinline', ''); else this.removeAttribute('playsinline'); });
  NP.load = function () {
    if (!isMediaEl(this)) return;
    // The same `MediaSource` again keeps its data (a page calls `load()` right after setting `src`).
    if (this.__msrc && this.__msrc !== mediaSrc(this)) mseDetach(this.__msrc);
    Object.defineProperty(this, '__msrc', { value: null, writable: true, configurable: true });
    __media(this, 'unload', '');
    mediaEnsure(this);
  };
  NP.play = function () {
    if (!isMediaEl(this)) return Promise.resolve();
    if (!mediaEnsure(this)) return Promise.reject(new g.DOMException('The element has no supported sources.', 'NotSupportedError'));
    __media(this, 'play', '');
    return Promise.resolve();
  };
  // (A video with `autoplay` is started by the document, before a script has named its source here.)
  NP.pause = function () { if (isMediaEl(this) && (this.__msrc || mediaEnsure(this))) __media(this, 'pause', ''); };
  NP.canPlayType = function (t) { return __media(null, 'can', String(t)); };
  NP.addTextTrack = function () { return { mode: 'disabled', cues: [], addCue: function () {}, removeCue: function () {} }; };
  NP.fastSeek = function (t) { this.currentTime = t; };
  g.Audio = function (src) { var a = document.createElement('audio'); if (src !== undefined) { a.setAttribute('src', String(src)); mediaEnsure(a); } return a; };
  // ---- MediaSource: the bytes a page appends go to the host, which plays them as one growing stream. Segments of mp4
  // (H.264, AAC) by their decode times; webm (VP8, Vorbis) only once the stream has ended. ----
  var mseSources = {};
  function emitter(o) {
    var ls = {};
    o.addEventListener = function (t, f) { (ls[t] = ls[t] || []).push(f); };
    o.removeEventListener = function (t, f) { var a = ls[t] || []; var i = a.indexOf(f); if (i >= 0) a.splice(i, 1); };
    o.dispatchEvent = function (e) { var a = (ls[e.type] || []).slice(); for (var i = 0; i < a.length; i++) { try { a[i].call(o, e); } catch (x) {} } var h = o['on' + e.type]; if (typeof h === 'function') { try { h.call(o, e); } catch (x) {} } return true; };
    o.__fire = function (t) { o.dispatchEvent({ type: t, target: o, currentTarget: o, bubbles: false, cancelable: false }); };
  }
  function toBinary(data) {
    // A view of bytes is read as it is (the Nexus VM's `new Uint8Array(buffer, offset, length)` does not see the buffer).
    var u = data instanceof ArrayBuffer ? new Uint8Array(data) : (data && data.BYTES_PER_ELEMENT !== 1 && data.buffer && data.byteLength !== undefined ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength) : data), out = [];
    for (var i = 0; i < u.length; i += 8192) out.push(String.fromCharCode.apply(null, u.subarray ? u.subarray(i, Math.min(i + 8192, u.length)) : u.slice(i, i + 8192)));
    return out.join('');
  }
  function MediaSource() {
    emitter(this);
    Object.defineProperty(this, '__id', { value: __media(null, 'mse_new', '') });
    Object.defineProperty(this, '__rs', { value: 'closed', writable: true });
    Object.defineProperty(this, '__dur', { value: NaN, writable: true });
    Object.defineProperty(this, '__sb', { value: [], writable: true });
    mseSources[this.__id] = this;
  }
  MediaSource.isTypeSupported = function (t) { return __media(null, 'can', String(t)) !== ''; };
  Object.defineProperty(MediaSource.prototype, 'readyState', { get: function () { return this.__rs; } });
  Object.defineProperty(MediaSource.prototype, 'sourceBuffers', { get: function () { return this.__sb; } });
  Object.defineProperty(MediaSource.prototype, 'activeSourceBuffers', { get: function () { return this.__sb; } });
  Object.defineProperty(MediaSource.prototype, 'duration', {
    get: function () { if (this.__rs === 'closed') return NaN; if (this.__dur === this.__dur) return this.__dur; var b = +__media(null, 'mse_buffered', this.__id); return b > 0 ? b : NaN; },
    set: function (v) { this.__dur = +v; __media(null, 'mse_duration', this.__id + '\t' + this.__dur); }
  });
  MediaSource.prototype.addSourceBuffer = function (type) {
    if (this.__rs !== 'open') throw new g.DOMException('The MediaSource\'s readyState is not \'open\'.', 'InvalidStateError');
    if (!MediaSource.isTypeSupported(type)) throw new g.DOMException('The type provided (\'' + type + '\') is unsupported.', 'NotSupportedError');
    var sb = new SourceBuffer(this, +__media(null, 'mse_buf', this.__id + '\t' + type));
    this.__sb.push(sb);
    return sb;
  };
  MediaSource.prototype.removeSourceBuffer = function (sb) { var i = this.__sb.indexOf(sb); if (i >= 0) this.__sb.splice(i, 1); };
  MediaSource.prototype.endOfStream = function () {
    if (this.__rs !== 'open') return;
    this.__rs = 'ended'; __media(null, 'mse_end', this.__id);
    var self = this; setTimeout(function () { self.__fire('sourceended'); }, 0);
  };
  MediaSource.prototype.setLiveSeekableRange = function () {}; MediaSource.prototype.clearLiveSeekableRange = function () {};
  function SourceBuffer(ms, index) {
    emitter(this);
    Object.defineProperty(this, '__bi', { value: index });
    Object.defineProperty(this, '__ms', { value: ms });
    Object.defineProperty(this, '__up', { value: false, writable: true });
    Object.defineProperty(this, '__off', { value: 0, writable: true });
    // Counts the operations, so that the events of an aborted one do not come.
    Object.defineProperty(this, '__op', { value: 0, writable: true });
    this.mode = 'segments'; this.appendWindowStart = 0; this.appendWindowEnd = Infinity;
  }
  // Removed from its `MediaSource` (or that was detached), or already busy: no changes.
  function sbCheck(sb) {
    if (sb.__ms.__sb.indexOf(sb) < 0) throw new g.DOMException('This SourceBuffer has been removed from the parent media source.', 'InvalidStateError');
    if (sb.__up) throw new g.DOMException('The SourceBuffer is still processing an append.', 'InvalidStateError');
  }
  // Appending to an ended `MediaSource` opens it again.
  function sbReopen(sb) {
    var ms = sb.__ms;
    if (ms.__rs !== 'ended') return;
    ms.__rs = 'open'; __media(null, 'mse_reopen', ms.__id);
    setTimeout(function () { ms.__fire('sourceopen'); }, 0);
  }
  function sbRun(sb, events) {
    sb.__up = true;
    var op = ++sb.__op;
    setTimeout(function () { if (sb.__op !== op) return; sb.__up = false; events.forEach(function (e) { sb.__fire(e); }); }, 0);
  }
  Object.defineProperty(SourceBuffer.prototype, 'updating', { get: function () { return this.__up; } });
  Object.defineProperty(SourceBuffer.prototype, 'buffered', { get: function () { return mseRanges(this.__ms.__id, this.__bi); } });
  Object.defineProperty(SourceBuffer.prototype, 'timestampOffset', {
    get: function () { return this.__off; },
    set: function (v) { sbCheck(this); this.__off = +v; __media(null, 'mse_offset', this.__ms.__id + '\t' + this.__bi + '\t' + this.__off); }
  });
  SourceBuffer.prototype.appendBuffer = function (data) {
    sbCheck(this); sbReopen(this);
    // V8 hands typed arrays over as they are; the Nexus VM has no `__mediaBytes` and sends one char per byte.
    var to = this.__ms.__id + '\t' + this.__bi;
    if (!(g.__mediaBytes && g.__mediaBytes(to, data))) __media(null, 'mse_append', to + '\t' + toBinary(data));
    sbRun(this, ['updatestart', 'update', 'updateend']);
  };
  SourceBuffer.prototype.abort = function () {
    if (this.__ms.__sb.indexOf(this) < 0) throw new g.DOMException('This SourceBuffer has been removed from the parent media source.', 'InvalidStateError');
    __media(null, 'mse_abort', this.__ms.__id + '\t' + this.__bi);
    if (!this.__up) return;
    this.__up = false; this.__op++;
    var self = this; setTimeout(function () { self.__fire('abort'); self.__fire('updateend'); }, 0);
  };
  SourceBuffer.prototype.remove = function (start, end) {
    sbCheck(this);
    start = +start; end = +end;
    if (!(start >= 0) || !(end > start)) throw new TypeError('Invalid range for remove().');
    sbReopen(this);
    __media(null, 'mse_remove', this.__ms.__id + '\t' + this.__bi + '\t' + start + '\t' + end);
    sbRun(this, ['updatestart', 'update', 'updateend']);
  };
  SourceBuffer.prototype.changeType = function (t) { sbCheck(this); if (!MediaSource.isTypeSupported(t)) throw new g.DOMException('The type is unsupported.', 'NotSupportedError'); };
  g.MediaSource = MediaSource; g.SourceBuffer = SourceBuffer;
  g.__mseUrl = function (o) { return 'blob:nexus-mse/' + o.__id; };
  URL.createObjectURL = function (o) { return o instanceof MediaSource ? 'blob:nexus-mse/' + o.__id : 'blob:nexus'; };
  // A `MediaSource` opens when an element starts playing its URL.
  function mseAttach(url) {
    var ms = mseOf(url);
    if (ms && ms.__rs === 'closed') { ms.__rs = 'open'; setTimeout(function () { ms.__fire('sourceopen'); }, 0); }
  }
  // And closes when the element lets go of it: its buffers are gone (the host frees their data).
  function mseDetach(url) {
    var ms = mseOf(url);
    if (!ms || ms.__rs === 'closed') return;
    ms.__rs = 'closed'; ms.__sb.length = 0; ms.__dur = NaN;
    __media(null, 'mse_reset', ms.__id);
    setTimeout(function () { ms.__fire('sourceclose'); }, 0);
  }
  Event.prototype.initEvent = function (t, b, c) { this.type = t; this.bubbles = !!b; this.cancelable = !!c; };
  g.CustomEvent.prototype.initCustomEvent = function (t, b, c, d) { this.initEvent(t, b, c); this.detail = d; };

  // ---- scripts inserted by the page run when they join the document ----
  g.__brokenScripts = {};
  function runInserted(list) {
    list.forEach(function (n) {
      if (!n || n.__ran || g.__noScripts || !n.isConnected) return;
      var type = String(n.getAttribute('type') || '').toLowerCase();
      if (type === 'module' && g.__importModule) {
        Object.defineProperty(n, '__ran', { value: true });
        var from = n.getAttribute('src'), told = function (t) { return function (e) { if (t === 'error') g.__reportError(e); if (from) dispatch(n, new Event(t)); }; };
        from = from ? abs(from) : null;
        var key = from || __addModule(n.textContent);
        // Like every module script it runs later, not inside the call that inserted it.
        g.setTimeout(function () { g.__importModule(key).then(told('load'), told('error')); }, 0);
        return;
      }
      if (type && !/^(text\/javascript|application\/javascript|text\/ecmascript|application\/ecmascript)$/.test(type)) return;
      Object.defineProperty(n, '__ran', { value: true });
      var src = n.getAttribute('src');
      var go = function (text) {
        var prev = document.currentScript;
        Object.defineProperty(document, 'currentScript', { value: n, configurable: true, writable: true });
        var err = __runScript(String(text), src ? abs(src) : '');
        Object.defineProperty(document, 'currentScript', { value: prev || null, configurable: true, writable: true });
        if (err) console.error('script error: ' + (src || 'inline') + ' ' + err.slice(0, 300));
        if (src) { try { dispatch(n, new Event(err ? 'error' : 'load')); } catch (e) {} }
      };
      // A script with a source loads asynchronously: the caller (and its pending promise jobs) finish first.
      // (the download runs on its own thread, so several scripts load at once)
      if (src) {
        var a = abs(src);
        if (g.__brokenScripts[a]) return;
        httpAsync('@script', a, {}, null, function (r) {
          if (!r) { try { dispatch(n, new Event('error')); } catch (e) {} return; }
          go(r.text);
        });
      } else go(n.textContent);
    });
  }
  function scriptsIn(c) {
    if (!c || c.nodeType === undefined) return [];
    if (c.nodeType === 1 && c.tagName === 'SCRIPT') return [c];
    // Scripts deeper down too, where those written as HTML are marked as not to be run (webstd.js).
    if (g.__scriptsBelow && c.nodeType === 1 && c.firstElementChild) return [].slice.call(c.querySelectorAll('script'));
    return c.nodeType === 11 ? [].slice.call(c.querySelectorAll('script')) : [];
  }
  ['appendChild', 'insertBefore'].forEach(function (name) {
    var orig = NP[name];
    NP[name] = function (c) { var list = scriptsIn(c), r = orig.apply(this, arguments); if (list.length) runInserted(list); return r; };
  });
  // Message ports: `onmessage` and `addEventListener('message')` both hear what the other end posts (a task later).
  // The handler has its turn where it stood when it was first set, like every `on…` handler.
  function Port(name) { this.__on = null; this.__ls = []; this.__peer = null; this.__closed = false; this.name = name; }
  Port.prototype.postMessage = function (m) { var peers = this.__peer ? [this.__peer] : []; peers.forEach(function (p) { setTimeout(function () { p.__deliver(m); }, 0); }); };
  Port.prototype.__deliver = function (m) {
    if (this.__closed) return;
    var e = { type: 'message', data: m, target: this, currentTarget: this, origin: '', lastEventId: '', source: null, ports: [] };
    this.__ls.slice().forEach(function (f) { try { f.call(this, e); } catch (x) { setTimeout(function () { throw x; }, 0); } }, this);
  };
  Object.defineProperty(Port.prototype, 'onmessage', { configurable: true, enumerable: true, get: function () { return this.__on; }, set: function (f) {
    var me = this; this.__on = typeof f === 'function' ? f : null;
    if (this.__on && !this.__oh) { this.__oh = function (e) { if (me.__on) me.__on.call(me, e); }; this.__ls.push(this.__oh); }
  } });
  Port.prototype.addEventListener = function (t, f) { if (t === 'message' && typeof f === 'function' && this.__ls.indexOf(f) < 0) this.__ls.push(f); };
  Port.prototype.removeEventListener = function (t, f) { var i = this.__ls.indexOf(f); if (t === 'message' && i >= 0) this.__ls.splice(i, 1); };
  Port.prototype.dispatchEvent = function () { return true; };
  Port.prototype.start = function () {}; Port.prototype.close = function () { this.__closed = true; };
  g.MessageChannel = function () { var a = new Port(), b = new Port(); a.__peer = b; b.__peer = a; this.port1 = a; this.port2 = b; };
  g.MessagePort = Port;
  var bcast = {};
  g.BroadcastChannel = function (name) {
    Port.call(this, String(name)); var list = bcast[this.name] || (bcast[this.name] = []); list.push(this); var me = this;
    this.postMessage = function (m) { list.slice().forEach(function (p) { if (p !== me) setTimeout(function () { p.__deliver(m); }, 0); }); };
    this.close = function () { me.__closed = true; var i = list.indexOf(me); if (i >= 0) list.splice(i, 1); };
  };
  g.BroadcastChannel.prototype = Object.create(Port.prototype);
  g.opener = null;
  g.postMessage = function (m) { setTimeout(function () { dispatch(g, new g.MessageEvent('message', { data: m })); }, 0); };
  ['PerformanceObserver', 'ReportingObserver'].forEach(function (n) {
    var C = function (cb) { this.cb = cb; }; ['observe', 'unobserve', 'disconnect', 'takeRecords'].forEach(function (m) { C.prototype[m] = function () { return []; }; }); g[n] = C;
  });
  function rectOf(el) { var r = el.getBoundingClientRect(); return r; }
  // Every observed target is looked at once after a scroll, a resize, a new layout or a new observation, before any
  // timer of the page gets its turn: pages load their pictures from here. An observer hears of all its targets at once.
  var ioList = [], lookDue = false, lastLook = 0;
  g.IntersectionObserver = function (cb, o) {
    this.cb = cb; this.root = (o && o.root) || null; this.rootMargin = (o && o.rootMargin) || '0px'; this.thresholds = [0];
    var m = parseFloat(String(this.rootMargin).split(' ')[0]); this._m = isNaN(m) ? 0 : m;
  };
  function look() {
    lookDue = false;
    var l = ioList.slice(), told = [], vh = g.innerHeight || 800, vw = g.innerWidth || 1280, i;
    for (i = 0; i < l.length; i++) {
      var e = l[i], self = e.obs, el = e.el, r = rectOf(el), m = self._m;
      var on = r.width > 0 && r.height > 0 && r.bottom > -m && r.top < vh + m && r.right > -m && r.left < vw + m;
      if (on === e.last) continue;
      e.last = on;
      if (!self._new) { self._new = []; told.push(self); }
      self._new.push({ target: el, isIntersecting: on, intersectionRatio: on ? 1 : 0, boundingClientRect: r, intersectionRect: on ? r : { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 }, rootBounds: null, time: Date.now() });
    }
    for (i = 0; i < told.length; i++) {
      var o = told[i], entries = o._new; o._new = null;
      if (!entries || !entries.length) continue;
      try { o.cb(entries, o); } catch (err) { g.__reportError(err); }
      g.__runJobs();
    }
    lastLook = Date.now();
  }
  function lookSoon() {
    if (lookDue || !ioList.length) return;
    lookDue = true;
    setTimeout(function () { if (lookDue) look(); }, 0);
  }
  // The host has laid the page out anew: things moved without a scroll.
  g.__layoutDone = lookSoon;
  var runTimers = g.__runTimers;
  g.__runTimers = function (now, limit) { if (lookDue) look(); return runTimers(now, limit); };
  g.IntersectionObserver.prototype.observe = function (el) {
    for (var i = 0; i < ioList.length; i++) if (ioList[i].obs === this && ioList[i].el === el) return;
    ioList.push({ obs: this, el: el, last: null });
    lookSoon();
  };
  function forget(o, el) {
    ioList = ioList.filter(function (e) { return e.obs !== o || (el && e.el !== el); });
    if (o._new) o._new = o._new.filter(function (e) { return el && e.target !== el; });
  }
  g.IntersectionObserver.prototype.unobserve = function (el) { if (el) forget(this, el); };
  g.IntersectionObserver.prototype.disconnect = function () { forget(this, null); };
  g.IntersectionObserver.prototype.takeRecords = function () { return []; };
  // Pages feature-detect `intersectionRatio` on the entry prototype before installing their own polyfill.
  g.IntersectionObserverEntry = function () {};
  Object.defineProperties(g.IntersectionObserverEntry.prototype, { intersectionRatio: { get: function () { return 1; } }, isIntersecting: { get: function () { return true; } }, boundingClientRect: { get: function () { return null; } }, intersectionRect: { get: function () { return null; } }, rootBounds: { get: function () { return null; } }, target: { get: function () { return null; } }, time: { get: function () { return 0; } } });
  g.ResizeObserver = function (cb) { this.cb = cb; };
  g.ResizeObserver.prototype.observe = function (el) {
    var self = this; setTimeout(function () { var r = rectOf(el), sz = [{ inlineSize: r.width, blockSize: r.height }]; self.cb([{ target: el, contentRect: r, borderBoxSize: sz, contentBoxSize: sz, devicePixelContentBoxSize: sz }], self); }, 0);
  };
  g.ResizeObserver.prototype.unobserve = g.ResizeObserver.prototype.disconnect = function () {};
  // ---- custom elements: definitions, upgrades and lifecycle callbacks ----
  var CE = {}, CEN = 0, ceSel = '', ceWait = {};
  function flag(el, k, v) { Object.defineProperty(el, k, { value: v, writable: true, configurable: true }); }
  function ceCall(el, name, a, b, c) { var f = el[name]; if (typeof f === 'function') { try { f.call(el, a, b, c); } catch (e) { console.error('custom element ' + el.localName + '.' + name + ': ' + e); } } }
  function upgrade(el) {
    if (!el || el.nodeType !== 1 || el.__ce) return;
    var def = CE[el.localName]; if (!def) return;
    flag(el, '__ce', true);
    if (g.__defined) __defined(el);
    Object.setPrototypeOf(el, def.ctor.prototype);
    // The constructor may make other elements of its own.
    var outer = g.__pending; g.__pending = el;
    try { def.ctor.call(el); } catch (e) {
      // An ES2015 class cannot be called without `new`: construct it; its `super()` is `HTMLElement`, which hands back `el`.
      if (e instanceof TypeError && /\bnew\b/.test(String(e.message)) && g.Reflect && Reflect.construct) {
        try { Reflect.construct(def.ctor, [], def.ctor); } catch (e2) { console.error('custom element ' + el.localName + ' constructor: ' + e2); }
      } else console.error('custom element ' + el.localName + ' constructor: ' + e);
    }
    g.__pending = outer || null;
    for (var i = 0; i < def.observed.length; i++) { var n = def.observed[i]; if (el.hasAttribute(n)) ceCall(el, 'attributeChangedCallback', n, null, el.getAttribute(n)); }
  }
  // `new Item()` by the page itself: the element of the name the class was defined for (webstd.js).
  g.__newElement = function (ctor) {
    for (var n in CE) if (CE[n].ctor === ctor) {
      var el = origCreate.call(document, n); flag(el, '__ce', true); if (g.__defined) __defined(el); Object.setPrototypeOf(el, ctor.prototype); return el;
    }
    return null;
  };
  function connect(el) { if (el.__ce && !el.__conn && el.isConnected) { flag(el, '__conn', true); ceCall(el, 'connectedCallback'); } }
  function disconnect(el) { if (el.__ce && el.__conn) { flag(el, '__conn', false); ceCall(el, 'disconnectedCallback'); } }
  function ceTree(root, fn) { if (!CEN || !root) return; if (root.nodeType === 1) fn(root); if (root.nodeType === 1 || root.nodeType === 11) { var l = root.__ceFind(); for (var i = 0; i < l.length; i++) fn(l[i]); } }
  function ceUp(el) { upgrade(el); connect(el); }
  g.__upgradeTree = function (root) { ceTree(root, upgrade); };
  // In a template's content: an element class writing into its element there would change the template.
  function inert(n) { return n.__root.__inert === true; }
  // Inserting upgrades only what lands in the document (or a shadow root), as in a browser. Polymer moves the content of
  // nested templates into fragments of its own: what is in them must stay as parsed.
  function live(n) { n = n.__root; return n === document || n.__shadow === true; }
  if (typeof g.Intl === 'undefined') {
    var pad = function (n) { return n < 10 ? '0' + n : String(n); };
    g.Intl = {
      DateTimeFormat: function (l, o) { this.format = function (d) { d = d instanceof Date ? d : new Date(d); return d.getUTCFullYear() + '-' + pad(d.getUTCMonth() + 1) + '-' + pad(d.getUTCDate()); }; this.formatToParts = function (d) { return [{ type: 'literal', value: this.format(d) }]; }; this.resolvedOptions = function () { return { locale: 'en-US', timeZone: 'UTC', calendar: 'gregory', numberingSystem: 'latn' }; }; },
      NumberFormat: function (l, o) { this.format = function (n) { n = Number(n); var s = String(Math.abs(n) >= 1e21 ? n : Math.round(n * 1000) / 1000), p = s.split('.'); p[0] = p[0].replace(/\B(?=(\d{3})+(?!\d))/g, ','); return p.join('.'); }; this.formatToParts = function (n) { return [{ type: 'integer', value: this.format(n) }]; }; this.resolvedOptions = function () { return { locale: 'en-US' }; }; },
      PluralRules: function () { this.select = function (n) { return n === 1 ? 'one' : 'other'; }; },
      Collator: function () { this.compare = function (a, b) { a = String(a); b = String(b); return a < b ? -1 : a > b ? 1 : 0; }; },
      ListFormat: function () { this.format = function (a) { return a.join(', '); }; },
      RelativeTimeFormat: function () { this.format = function (v, u) { return v + ' ' + u; }; },
      Segmenter: function () { this.segment = function (s) { return String(s).split('').map(function (c, i) { return { segment: c, index: i }; }); }; },
      getCanonicalLocales: function (l) { return l === undefined ? [] : [].concat(l); },
      supportedValuesOf: function () { return []; }
    };
    g.Intl.DateTimeFormat.supportedLocalesOf = g.Intl.NumberFormat.supportedLocalesOf = g.Intl.PluralRules.supportedLocalesOf = function (l) { return [].concat(l || []); };
  }
  // ---- constructable stylesheets: adopted sheets become document-level <style> elements (component CSS is pre-scoped) ----
  g.CSSStyleSheet = function () { this.cssRules = []; this.__t = ''; };
  g.CSSStyleSheet.prototype.replaceSync = function (t) { this.__t = String(t); if (this.__el) this.__el.textContent = this.__t; };
  g.CSSStyleSheet.prototype.replace = function (t) { this.replaceSync(t); return Promise.resolve(this); };
  g.CSSStyleSheet.prototype.insertRule = function (r) { this.__t += r; if (this.__el) this.__el.textContent = this.__t; return 0; };
  g.CSSStyleSheet.prototype.deleteRule = function () {};
  Object.defineProperty(NP, 'adoptedStyleSheets', {
    get: function () { return this.__ass || []; },
    set: function (list) {
      Object.defineProperty(this, '__ass', { value: list, writable: true, configurable: true });
      for (var i = 0; i < list.length; i++) {
        var sh = list[i];
        if (!sh || sh.__el) continue;
        var el = document.createElement('style'); el.setAttribute('data-adopted', ''); el.textContent = sh.__t;
        Object.defineProperty(sh, '__el', { value: el, writable: true });
        (document.head || document.documentElement).appendChild(el);
      }
    }, configurable: true
  });
  // `<style>.sheet`: the rules are parsed from the element's text; `insertRule`/`deleteRule` write the text back, which is what
  // styles the page (CSS-in-JS libraries such as styled-components insert their rules this way).
  function elementSheet(el) {
    var sh = el.__sheet;
    if (sh) return sh;
    var rules = [], last = null;
    function parse() {
      var t = el.textContent || '';
      if (t === last) return;
      last = t; rules.length = 0;
      t.replace(/\/\*[\s\S]*?\*\//g, '').replace(/[^{}]+\{[^{}]*\}/g, function (m) { rules.push({ cssText: m.trim(), selectorText: m.split('{')[0].trim(), style: {} }); return m; });
    }
    function write() { var t = rules.map(function (r) { return r.cssText; }).join('\n'); last = t; el.textContent = t; }
    sh = { ownerNode: el, type: 'text/css', href: el.localName === 'link' ? el.getAttribute('href') : null, parentStyleSheet: null, disabled: false, media: { mediaText: '' },
      insertRule: function (r, i) { parse(); var n = { cssText: String(r), selectorText: String(r).split('{')[0].trim(), style: {} }; i = i === undefined ? 0 : i; rules.splice(i, 0, n); write(); return i; },
      deleteRule: function (i) { parse(); rules.splice(i, 1); write(); },
      addRule: function (sel, body, i) { return this.insertRule(sel + '{' + body + '}', i); } };
    Object.defineProperty(sh, 'cssRules', { enumerable: true, get: function () { parse(); return rules; } });
    Object.defineProperty(sh, 'rules', { get: function () { parse(); return rules; } });
    Object.defineProperty(el, '__sheet', { value: sh, configurable: true, writable: true });
    return sh;
  }
  only('sheet', 'style', function () { return elementSheet(this); });
  only('sheet', 'link', function () { return /stylesheet/i.test(this.getAttribute('rel') || '') ? elementSheet(this) : null; });
  g.__styleSheets = function () {
    var out = [], l = document.querySelectorAll('style, link');
    for (var i = 0; i < l.length; i++) { var sh = l[i].sheet; if (sh) out.push(sh); }
    return out;
  };
  // Component code probes for native shadow DOM; the ShadyDOM polyfill still does the real work.
  (function () {
    var val;
    Object.defineProperty(g, 'ShadyDOM', {
      configurable: true, enumerable: true,
      get: function () { return val; },
      set: function (v) {
        val = v;
        if (v && typeof v === 'object') {
          v.inUse = false;
          // Page code reads `host.shadowRoot` on the unwrapped element; the polyfill keeps the root on its wrapper.
          Object.defineProperty(NP, 'shadowRoot', { configurable: true, get: function () { var S = val; if (!S || typeof S.wrap !== 'function') return undefined; var w = S.wrap(this); return w && w !== this ? w.shadowRoot : undefined; } });
          NP.attachShadow = function () { var r = document.createDocumentFragment(); flag(r, '__shadow', true); Object.defineProperty(this, 'shadowRoot', { value: r, configurable: true }); return r; };
        }
      }
    });
  })();
  (function () {
    var fail = function () { var req = { readyState: 'pending', result: undefined, error: null }; setTimeout(function () { req.readyState = 'done'; req.error = new DOMException('IndexedDB is not available', 'NotSupportedError'); if (typeof req.onerror === 'function') req.onerror({ target: req, type: 'error', preventDefault: function () {}, stopPropagation: function () {} }); }, 0); return req; };
    g.indexedDB = { open: fail, deleteDatabase: fail, databases: function () { return Promise.resolve([]); }, cmp: function () { return 0; } };
    function KeyRange(lower, upper, lowerOpen, upperOpen) { this.lower = lower; this.upper = upper; this.lowerOpen = !!lowerOpen; this.upperOpen = !!upperOpen; }
    KeyRange.prototype.includes = function (k) { return (this.lower === undefined || (this.lowerOpen ? k > this.lower : k >= this.lower)) && (this.upper === undefined || (this.upperOpen ? k < this.upper : k <= this.upper)); };
    KeyRange.only = function (v) { return new KeyRange(v, v, false, false); };
    KeyRange.lowerBound = function (v, open) { return new KeyRange(v, undefined, open, false); };
    KeyRange.upperBound = function (v, open) { return new KeyRange(undefined, v, false, open); };
    KeyRange.bound = function (l, u, lo, uo) { return new KeyRange(l, u, lo, uo); };
    g.IDBKeyRange = g.IDBKeyRange || KeyRange;
  })();
  g.CustomElementRegistry = function () {};
  g.customElements = {
    define: function (name, ctor) {
      name = String(name).toLowerCase();
      if (CE[name]) throw new DOMException("Failed to execute 'define' on 'CustomElementRegistry': the name \"" + name + '" has already been used with this registry', 'NotSupportedError');
      CE[name] = { ctor: ctor, observed: (ctor.observedAttributes || []).slice() };
      CEN++; ceSel = ceSel ? ceSel + ',' + name : name; __ceName(name);
      var list = g.__defined ? document.__ceFind(name) : document.querySelectorAll(name); for (var i = 0; i < list.length; i++) ceUp(list[i]);
      if (ceWait[name]) { ceWait[name](ctor); delete ceWait[name]; }
    },
    get: function (n) { var d = CE[String(n).toLowerCase()]; return d ? d.ctor : undefined; },
    whenDefined: function (n) { n = String(n).toLowerCase(); if (CE[n]) return Promise.resolve(CE[n].ctor); return new Promise(function (r) { var prev = ceWait[n]; ceWait[n] = function (c) { if (prev) prev(c); r(c); }; }); },
    upgrade: function (root) { ceTree(root, ceUp); }
  };
  (function () { var impl = g.customElements, R = g.CustomElementRegistry.prototype; g.customElements = Object.create(R); ['define', 'get', 'whenDefined', 'upgrade'].forEach(function (k) { R[k] = impl[k]; }); })();
  // ShadyCSS scoping: the page's component styles (`css-build:shady`) select `tag.style-scope.scope`; a node put into
  // the local DOM of a component gets the scope class of the place it joins, as the polyfill does for added nodes.
  var scopeClass = '', scopeName = null;
  function scopeAdded(parent, nodes) {
    if (!parent || parent.nodeType !== 1) return;
    var pc = parent.getAttribute && parent.getAttribute('class');
    if (!pc || pc.indexOf('style-scope') < 0) return;
    if (pc !== scopeClass) { var m = /(?:^|\s)style-scope\s+([^\s]+)/.exec(pc); scopeClass = pc; scopeName = m ? m[1] : null; }
    if (!scopeName) return;
    for (var i = 0; i < nodes.length; i++) {
      var n = nodes[i];
      if (!n || n.nodeType !== 1) continue;
      var nc = n.getAttribute('class') || '';
      if (nc.indexOf('style-scope') >= 0) continue;
      n.setAttribute('class', nc ? nc + ' style-scope ' + scopeName : 'style-scope ' + scopeName);
    }
  }
  ['appendChild', 'insertBefore', 'replaceChild'].forEach(function (name) {
    var orig = NP[name];
    NP[name] = function (c) {
      var added = c && c.nodeType === 11 ? c.childNodes.slice() : [c];
      if (!CEN) { var r0 = orig.apply(this, arguments); scopeAdded(this, added); return r0; }
      var old = name === 'replaceChild' ? arguments[1] : null;
      var r = orig.apply(this, arguments);
      scopeAdded(this, added);
      if (old) ceTree(old, disconnect);
      if (live(this)) for (var i = 0; i < added.length; i++) ceTree(added[i], ceUp);
      return r;
    };
  });
  ['removeChild'].forEach(function (name) { var orig = NP[name]; NP[name] = function (c) { var r = orig.apply(this, arguments); if (CEN) ceTree(c, disconnect); return r; }; });
  var origRemove = NP.remove; NP.remove = function () { var r = origRemove.apply(this, arguments); if (CEN) ceTree(this, disconnect); return r; };
  var origCreate = NP.createElement; NP.createElement = function (t) { var r = origCreate.call(this, t); if (CEN && String(t).indexOf('-') > 0) upgrade(r); return r; };
  var origClone = NP.cloneNode; NP.cloneNode = function () { var r = origClone.apply(this, arguments); if (CEN && !inert(this)) ceTree(r, upgrade); return r; };
  // The host loads pictures after the scripts; pages only need to hear that an <img> finished loading.
  function imgLoads(el) { setTimeout(function () {
    if (g.__imgLoad) { if (el.__imgSrc === el.getAttribute('src') || g.__imgLoad(el)) return; el.__imgSrc = el.getAttribute('src'); el.__imgOk = true; try { dispatch(el, new Event('load')); } catch (e) {} return; }
    el.complete = true; el.naturalWidth = parseInt(el.getAttribute('width'), 10) || 1; el.naturalHeight = parseInt(el.getAttribute('height'), 10) || 1; try { dispatch(el, new Event('load')); } catch (e) {} }, 0); }
  // `complete` and the natural size follow the host's `load` (`error`) event for the image: scripts look at an image before
  // they listen to it (React's image components check `complete` and remove their placeholder once the picture is there).
  function imgDone(el) { var s = el.getAttribute('src'); return !s || el.__imgSrc === s; }
  function own(k) { return function (v) { Object.defineProperty(this, k, { value: v, writable: true, configurable: true, enumerable: true }); }; }
  only('complete', 'img', function () { return imgDone(this); }, own('complete'));
  ['naturalWidth', 'naturalHeight'].forEach(function (k, i) {
    only(k, 'img', function () {
      if (!imgDone(this) || this.__imgOk === false) return 0;
      var size = g.__imgSize && g.__imgSize(this); if (size) return Math.round(size[i]);
      var b = this.getBoundingClientRect(); return Math.max(1, Math.round(i ? b.height : b.width));
    }, own(k));
  });
  var origSet = NP.setAttribute; NP.setAttribute = function (n, v) {
    if (n === 'src' && v && this.localName === 'img' && String(v).indexOf('data:image/gif;base64,R0lGOD') !== 0) imgLoads(this);
    if (!this.__ce) return origSet.apply(this, arguments);
    var old = this.getAttribute(n), r = origSet.apply(this, arguments); var d = CE[this.localName];
    if (d && d.observed.indexOf(n) >= 0) ceCall(this, 'attributeChangedCallback', n, old, String(v)); return r;
  };
  var origRem = NP.removeAttribute; NP.removeAttribute = function (n) {
    if (!this.__ce) return origRem.apply(this, arguments);
    var old = this.getAttribute(n), r = origRem.apply(this, arguments); var d = CE[this.localName];
    if (d && d.observed.indexOf(n) >= 0 && old !== null) ceCall(this, 'attributeChangedCallback', n, old, null); return r;
  };
  var ihd = Object.getOwnPropertyDescriptor(NP, 'innerHTML');
  // What was written into `n` as HTML has elements of the page's own (webstd.js).
  g.__htmlCame = function (n) { if (!inert(n)) { var l = n.__ceFind(); for (var i = 0; i < l.length; i++) ceUp(l[i]); } };
  if (ihd && ihd.set) Object.defineProperty(NP, 'innerHTML', { get: ihd.get, set: function (v) { ihd.set.call(this, v); if (CEN && !inert(this)) { var l = this.__ceFind(); for (var i = 0; i < l.length; i++) ceUp(l[i]); } }, configurable: true, enumerable: false });
  g.Node = function () { if (g.__pending) return g.__pending; };
  [['ELEMENT_NODE', 1], ['ATTRIBUTE_NODE', 2], ['TEXT_NODE', 3], ['CDATA_SECTION_NODE', 4], ['PROCESSING_INSTRUCTION_NODE', 7], ['COMMENT_NODE', 8], ['DOCUMENT_NODE', 9], ['DOCUMENT_TYPE_NODE', 10], ['DOCUMENT_FRAGMENT_NODE', 11]].forEach(function (p) { g.Node[p[0]] = p[1]; NP[p[0]] = p[1]; }); g.Node.prototype = NP; g.Element = g.HTMLElement = g.EventTarget = g.Node;
  ['Document', 'DocumentFragment', 'ShadowRoot', 'Text', 'Comment', 'CharacterData', 'HTMLSlotElement', 'HTMLTemplateElement', 'HTMLDivElement', 'HTMLInputElement', 'HTMLImageElement', 'HTMLVideoElement', 'HTMLFormElement', 'HTMLTextAreaElement', 'HTMLAnchorElement', 'HTMLCanvasElement', 'HTMLIFrameElement', 'SVGElement', 'HTMLStyleElement', 'HTMLLinkElement', 'HTMLScriptElement', 'HTMLButtonElement', 'HTMLSelectElement', 'HTMLSpanElement', 'HTMLBodyElement', 'HTMLHeadElement', 'HTMLHtmlElement', 'HTMLMetaElement', 'HTMLOptionElement', 'HTMLLabelElement', 'HTMLAudioElement', 'HTMLMediaElement'].forEach(function (n) { var C = function () { throw new TypeError('Illegal constructor'); }; C.prototype = NP; g[n] = C; });
  g.Window = function () {}; g.Window.prototype = g;
  // Every node has the same prototype here, so `instanceof` must look at the node: pages sort what they are handed
  // (YouTube's patched `appendChild` took each element for a `DocumentFragment` and lost its lifecycle on a move).
  // `Element` and `HTMLElement` answer for elements only; `Node` and `EventTarget` for every node.
  (function () {
    var N = g.Node;
    g.Element = g.HTMLElement = function () { if (g.__pending) return g.__pending; };
    g.Element.prototype = NP;
    function has(C, test) {
      if (!C) return;
      Object.defineProperty(C, Symbol.hasInstance, { configurable: true, value: function (v) {
        if (v === null || (typeof v !== 'object' && typeof v !== 'function')) return false;
        var proto = this.prototype;
        for (var p = Object.getPrototypeOf(v); p; p = Object.getPrototypeOf(p)) if (p === proto) return this !== C || !isNode(v) || test(v);
        return false;
      } });
    }
    // A prototype object inherits the getters but is no node: `nodeType` throws on it.
    function isNode(v) { try { return typeof v.nodeType === 'number'; } catch (e) { return false; } }
    function type(t) { return function (v) { return v.nodeType === t; }; }
    function tag() { var names = arguments; return function (v) { return v.nodeType === 1 && [].indexOf.call(names, v.localName) >= 0; }; }
    has(N, function () { return true; });
    has(g.Element, type(1));
    has(g.Document, type(9)); has(g.DocumentFragment, type(11)); has(g.Text, type(3)); has(g.Comment, type(8));
    has(g.CharacterData, function (v) { return v.nodeType === 3 || v.nodeType === 8; });
    has(g.ShadowRoot, function (v) { return v.nodeType === 11 && !!v.host; });
    has(g.SVGElement, function (v) { return v.nodeType === 1 && (v.localName === 'svg' || !!(v.closest && v.closest('svg'))); });
    var tags = { HTMLSlotElement: ['slot'], HTMLTemplateElement: ['template'], HTMLDivElement: ['div'], HTMLInputElement: ['input'], HTMLImageElement: ['img'], HTMLVideoElement: ['video'], HTMLFormElement: ['form'], HTMLTextAreaElement: ['textarea'], HTMLAnchorElement: ['a'], HTMLCanvasElement: ['canvas'], HTMLIFrameElement: ['iframe'], HTMLStyleElement: ['style'], HTMLLinkElement: ['link'], HTMLScriptElement: ['script'], HTMLButtonElement: ['button'], HTMLSelectElement: ['select'], HTMLSpanElement: ['span'], HTMLBodyElement: ['body'], HTMLHeadElement: ['head'], HTMLHtmlElement: ['html'], HTMLMetaElement: ['meta'], HTMLOptionElement: ['option'], HTMLLabelElement: ['label'], HTMLAudioElement: ['audio'], HTMLMediaElement: ['audio', 'video'] };
    Object.keys(tags).forEach(function (n) {
      has(g[n], tag.apply(null, tags[n]));
      if (g[n] && tags[n].length === 1 && typed[tags[n][0]]) { g[n].prototype = typed[tags[n][0]]; Object.defineProperty(typed[tags[n][0]], 'constructor', { value: g[n], configurable: true, writable: true }); }
    });
  })();
  ['Document', 'DocumentFragment', 'ShadowRoot', 'HTMLTemplateElement', 'HTMLDivElement', 'HTMLInputElement', 'HTMLImageElement', 'HTMLVideoElement', 'HTMLFormElement', 'HTMLTextAreaElement', 'HTMLAnchorElement', 'HTMLCanvasElement', 'HTMLIFrameElement', 'SVGElement', 'Text', 'Comment', 'CharacterData', 'CDATASection', 'ProcessingInstruction', 'Attr', 'DocumentType', 'Option', 'HTMLOptGroupElement', 'HTMLTableRowElement', 'HTMLTableCellElement', 'HTMLHeadingElement', 'HTMLPictureElement', 'HTMLDialogElement', 'HTMLSlotElement2', 'SVGGraphicsElement', 'SVGPathElement', 'XMLSerializer', 'Path2D', 'CanvasRenderingContext2D', 'AudioContext', 'MediaSource', 'MediaQueryList', 'EventTarget', 'Storage', 'Plugin', 'BroadcastChannel', 'ServiceWorker', 'ResizeObserverEntry', 'DOMRect', 'DOMRectReadOnly', 'DOMMatrix', 'DOMPoint', 'DOMStringList', 'FontFace', 'Intl_', 'HTMLSlotElement', 'HTMLStyleElement', 'HTMLLinkElement', 'HTMLScriptElement', 'HTMLButtonElement', 'HTMLSelectElement', 'HTMLSpanElement', 'HTMLBodyElement', 'HTMLHeadElement', 'HTMLHtmlElement', 'HTMLMetaElement', 'HTMLOptionElement', 'HTMLLabelElement', 'HTMLUListElement', 'HTMLLIElement', 'HTMLTableElement', 'HTMLSourceElement', 'HTMLParagraphElement', 'HTMLAudioElement', 'HTMLMediaElement', 'SVGSVGElement', 'NodeList', 'HTMLCollection', 'DOMTokenList', 'NamedNodeMap', 'CSSStyleSheet', 'CSSStyleDeclaration', 'AbortController_', 'File', 'Blob', 'FormData', 'FileReader', 'WebSocket', 'Worker', 'IDBKeyRange', 'Notification', 'Range', 'Selection', 'DOMParser', 'URLSearchParams_'].forEach(function (n) { g[n] = g[n] || function () {}; });
  // (MediaSource is defined with the media elements above.)
  g.performance = g.performance || {}; g.performance.mark = g.performance.measure = g.performance.clearMarks = g.performance.clearMeasures = function () {}; g.performance.getEntriesByType = g.performance.getEntriesByName = g.performance.getEntries = function () { return []; };
  g.performance.timing = { navigationStart: Date.now() }; g.performance.timeOrigin = Date.now();
  g.requestIdleCallback = function (f) { return setTimeout(function () { f({ didTimeout: false, timeRemaining: function () { return 10; } }); }, 1); };
  g.cancelIdleCallback = g.clearTimeout;
  g.TextEncoder = function () { this.encode = function (s) { var u = unescape(encodeURIComponent(s)), r = []; for (var i = 0; i < u.length; i++) r.push(u.charCodeAt(i)); return new Uint8Array(r); }; };
  g.TextDecoder = function () { this.decode = function (b) { var s = ''; for (var i = 0; i < b.length; i++) s += String.fromCharCode(b[i]); try { return decodeURIComponent(escape(s)); } catch (e) { return s; } }; };
  g.atob = function (s) { var c = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/', o = '', b = 0, n = 0; s = String(s).replace(/=+$/, ''); for (var i = 0; i < s.length; i++) { b = (b << 6) | c.indexOf(s.charAt(i)); n += 6; if (n >= 8) { n -= 8; o += String.fromCharCode((b >> n) & 255); } } return o; };
  g.btoa = function (s) { var c = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/', o = ''; s = String(s); for (var i = 0; i < s.length; i += 3) { var a = s.charCodeAt(i), b = s.charCodeAt(i + 1), d = s.charCodeAt(i + 2); o += c.charAt(a >> 2) + c.charAt(((a & 3) << 4) | (b >> 4 || 0)) + (i + 1 < s.length ? c.charAt(((b & 15) << 2) | (d >> 6 || 0)) : '=') + (i + 2 < s.length ? c.charAt(d & 63) : '='); } return o; };
  g.crypto = { getRandomValues: function (a) { for (var i = 0; i < a.length; i++) a[i] = Math.floor(Math.random() * 256); return a; }, randomUUID: function () { return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, function (c) { var r = Math.random() * 16 | 0; return (c === 'x' ? r : (r & 3 | 8)).toString(16); }); }, subtle: {} };
  // ---- MutationObserver: records for child lists, attributes and text, delivered in a microtask ----
  // (Page schedulers flush their work by changing a text node that a MutationObserver watches.)
  (function () {
    var observers = [], pending = false;
    g.__watches = function () { return observers.length > 0; };
    function target(o, node) {
      for (var i = 0; i < o.targets.length; i++) {
        var t = o.targets[i];
        if (t.node === node) return t;
        if (t.opts.subtree) for (var n = node.parentNode; n; n = n.parentNode) if (n === t.node) return t;
      }
      return null;
    }
    function flush() {
      pending = false;
      observers.slice().forEach(function (o) {
        if (!o.records.length) return;
        var r = o.records; o.records = [];
        try { o.cb.call(o, r, o); } catch (e) { setTimeout(function () { throw e; }, 0); }
      });
    }
    function emit(rec) {
      var hit = false;
      observers.forEach(function (o) {
        var t = target(o, rec.target); if (!t) return; var op = t.opts, ok;
        if (rec.type === 'childList') ok = op.childList;
        else if (rec.type === 'attributes') ok = op.attributes && (!op.attributeFilter || op.attributeFilter.indexOf(rec.attributeName) >= 0);
        else ok = op.characterData;
        if (ok) { o.records.push(rec); hit = true; }
      });
      if (hit && !pending) { pending = true; Promise.resolve().then(flush); }
    }
    function rec(type, node, extra) {
      var r = { type: type, target: node, addedNodes: [], removedNodes: [], previousSibling: null, nextSibling: null, attributeName: null, attributeNamespace: null, oldValue: null };
      for (var k in extra) r[k] = extra[k];
      return r;
    }
    function kids(n) { return n ? Array.prototype.slice.call(n.childNodes) : []; }
    function adding(c) { return c && c.nodeType === 11 ? kids(c) : [c]; }
    function wrapM(name, fn) { var orig = NP[name]; if (!orig) return; NP[name] = function () { if (!observers.length) return orig.apply(this, arguments); return fn.call(this, orig, arguments); }; }
    function moved(c) { var old = c && c.nodeType !== 11 ? c.parentNode : null; if (old) emit(rec('childList', old, { removedNodes: [c] })); }
    wrapM('appendChild', function (orig, a) { var add = adding(a[0]); moved(a[0]); var r = orig.apply(this, a); emit(rec('childList', this, { addedNodes: add })); return r; });
    wrapM('insertBefore', function (orig, a) { var add = adding(a[0]); moved(a[0]); var r = orig.apply(this, a); emit(rec('childList', this, { addedNodes: add })); return r; });
    wrapM('removeChild', function (orig, a) { var r = orig.apply(this, a); emit(rec('childList', this, { removedNodes: [a[0]] })); return r; });
    wrapM('replaceChild', function (orig, a) { var add = adding(a[0]); moved(a[0]); var r = orig.apply(this, a); emit(rec('childList', this, { addedNodes: add, removedNodes: [a[1]] })); return r; });
    wrapM('remove', function (orig, a) { var p = this.parentNode, r = orig.apply(this, a); if (p) emit(rec('childList', p, { removedNodes: [this] })); return r; });
    wrapM('setAttribute', function (orig, a) { var old = this.getAttribute(a[0]), r = orig.apply(this, a); emit(rec('attributes', this, { attributeName: String(a[0]), oldValue: old })); return r; });
    wrapM('removeAttribute', function (orig, a) { var old = this.getAttribute(a[0]), r = orig.apply(this, a); if (old !== null) emit(rec('attributes', this, { attributeName: String(a[0]), oldValue: old })); return r; });
    function wrapSet(obj, name) {
      var d = Object.getOwnPropertyDescriptor(obj, name); if (!d || !d.set) return;
      Object.defineProperty(obj, name, { configurable: true, get: d.get, set: function (v) {
        if (!observers.length) return d.set.call(this, v);
        if (this.nodeType === 3 || this.nodeType === 8) { var old = this.nodeValue; d.set.call(this, v); emit(rec('characterData', this, { oldValue: old })); return; }
        var before = kids(this); d.set.call(this, v); emit(rec('childList', this, { addedNodes: kids(this), removedNodes: before }));
      } });
    }
    wrapSet(NP, 'textContent'); wrapSet(NP, 'nodeValue'); wrapSet(NP, 'innerHTML'); if (g.__CDataProto) wrapSet(g.__CDataProto, 'data');
    g.MutationObserver = function (cb) { this.cb = cb; this.targets = []; this.records = []; };
    g.MutationObserver.prototype.observe = function (node, opts) {
      opts = opts || {};
      var o = { childList: !!opts.childList, subtree: !!opts.subtree, attributes: !!opts.attributes || !!opts.attributeOldValue || !!opts.attributeFilter, characterData: !!opts.characterData || !!opts.characterDataOldValue, attributeFilter: opts.attributeFilter || null };
      for (var i = 0; i < this.targets.length; i++) if (this.targets[i].node === node) { this.targets[i].opts = o; return; }
      this.targets.push({ node: node, opts: o });
      if (observers.indexOf(this) < 0) observers.push(this);
    };
    g.MutationObserver.prototype.disconnect = function () { this.targets = []; this.records = []; var i = observers.indexOf(this); if (i >= 0) observers.splice(i, 1); };
    g.MutationObserver.prototype.takeRecords = function () { var r = this.records; this.records = []; return r; };
  })();
  // YouTube: the page script puts the player (made in `#player-api` at the top of the body) into `ytd-player` once its
  // own data has come; when that does not happen the player would stay over the page. Moved here, the same step.
  (function () {
    var tries = 0;
    function place() {
      var d = g.document;
      if (!d || !g.location || !/(^|\.)youtube\.com$/.test(g.location.hostname) || tries++ > 120) return;
      var m = d.getElementById && d.getElementById('movie_player'), yp = d.querySelector && d.querySelector('ytd-player');
      var c = yp && yp.polymerController && yp.polymerController.playerContainer_;
      if (m && c && c.appendChild && !c.contains(m)) { c.appendChild(m); return; }
      if (!(m && c)) g.setTimeout(place, 500); else g.setTimeout(place, 2000);
    }
    g.setTimeout(place, 1000);
  })();
})(this);

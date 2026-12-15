(function (g) {
  var doc = g.document, P = Object.getPrototypeOf(doc);
  function def(o, name, fn) { if (!(name in o)) Object.defineProperty(o, name, { value: fn, writable: true, configurable: true, enumerable: false }); }
  function getter(o, name, fn) { if (!(name in o)) Object.defineProperty(o, name, { get: fn, set: function () {}, configurable: true, enumerable: false }); }
  function toNode(x) { return (x && typeof x === 'object' && x.nodeType) ? x : doc.createTextNode(String(x)); }
  function frag(list) { var f = doc.createDocumentFragment(); list.forEach(function (x) { f.appendChild(toNode(x)); }); return f; }
  var noop = function () {};

  // ---- Annex B leftovers that Boa lacks but old and bundled code uses
  if (!String.prototype.substr) Object.defineProperty(String.prototype, 'substr', { configurable: true, writable: true, value: function (start, length) {
    var s = String(this), n = s.length; start = Math.trunc(start) || 0; if (start < 0) start = Math.max(n + start, 0); if (start > n) start = n;
    var l = length === undefined ? n - start : Math.trunc(length) || 0; l = Math.min(Math.max(l, 0), n - start);
    return s.slice(start, start + l);
  } });
  if (!String.prototype.trimLeft) String.prototype.trimLeft = String.prototype.trimStart;
  if (!String.prototype.trimRight) String.prototype.trimRight = String.prototype.trimEnd;
  if (!g.escape) g.escape = function (s) { return String(s).replace(/[^A-Za-z0-9@*_+\-.\/]/g, function (c) { var n = c.charCodeAt(0); return n < 256 ? '%' + (n < 16 ? '0' : '') + n.toString(16).toUpperCase() : '%u' + ('000' + n.toString(16).toUpperCase()).slice(-4); }); };
  if (!g.unescape) g.unescape = function (s) { return String(s).replace(/%u([0-9a-fA-F]{4})|%([0-9a-fA-F]{2})/g, function (m, a, b) { return String.fromCharCode(parseInt(a || b, 16)); }); };
  if (!Date.prototype.getYear) Date.prototype.getYear = function () { return this.getFullYear() - 1900; };
  if (!Date.prototype.toGMTString) Date.prototype.toGMTString = Date.prototype.toUTCString;
  if (!Object.prototype.__defineGetter__) {
    Object.defineProperty(Object.prototype, '__defineGetter__', { configurable: true, writable: true, value: function (n, f) { Object.defineProperty(this, n, { get: f, configurable: true, enumerable: true }); } });
    Object.defineProperty(Object.prototype, '__defineSetter__', { configurable: true, writable: true, value: function (n, f) { Object.defineProperty(this, n, { set: f, configurable: true, enumerable: true }); } });
    Object.defineProperty(Object.prototype, '__lookupGetter__', { configurable: true, writable: true, value: function (n) { var d = Object.getOwnPropertyDescriptor(this, n); return d && d.get; } });
    Object.defineProperty(Object.prototype, '__lookupSetter__', { configurable: true, writable: true, value: function (n) { var d = Object.getOwnPropertyDescriptor(this, n); return d && d.set; } });
  }

  g.__brokenScripts = g.__brokenScripts || {};
  // ---- scripts inserted by the page (webpack chunks, tag loaders): run them like a browser
  function hookScripts(list, parent) {
    list.forEach(function (n) {
      if (!n || n.__ran || !(parent === doc || parent.isConnected)) return;
      var type = String(n.getAttribute('type') || '').toLowerCase();
      if (type && !/^(text\/javascript|application\/javascript|text\/ecmascript|application\/ecmascript)$/.test(type)) return;
      Object.defineProperty(n, '__ran', { value: true });
      var src = n.getAttribute('src');
      var fire = function (t) { try { n.dispatchEvent(new Event(t)); } catch (e) { console.error(String(e)); } };
      var exec = function (text) {
        var prev = doc.currentScript;
        Object.defineProperty(doc, 'currentScript', { value: n, configurable: true, writable: true });
        var err = g.__runScript(String(text));
        if (err) console.error('script error: ' + err.slice(0, 300));
        Object.defineProperty(doc, 'currentScript', { value: prev || null, configurable: true, writable: true });
        return /engine failed/.test(err);
      };
      if (src) {
        // A script the engine cannot run is not tried again (loaders retry in a loop, which would only burn time).
        var abs = (function () { try { return new g.URL(src, g.location.href).href; } catch (e) { return src; } })();
        if (g.__brokenScripts[abs]) return;
        g.__loadScriptText(src, function (ok, text) {
          if (!ok) return fire('error');
          if (exec(text)) g.__brokenScripts[abs] = true; else fire('load');
        });
      }
      else exec(n.textContent);
    });
  }
  function scriptsIn(c) {
    if (!c || c.nodeType === undefined) return [];
    if (c.nodeType === 1 && c.localName === 'script') return [c];
    return c.nodeType === 11 ? [].slice.call(c.querySelectorAll('script')) : [];
  }
  ['appendChild', 'insertBefore'].forEach(function (name) {
    var orig = P[name];
    P[name] = function (c) {
      var list = scriptsIn(c), r = orig.apply(this, arguments);
      if (list.length) hookScripts(list, this);
      return r;
    };
  });

  // ---- tree helpers
  def(P, 'append', function () { this.appendChild(frag([].slice.call(arguments))); });
  def(P, 'prepend', function () { this.insertBefore(frag([].slice.call(arguments)), this.firstChild); });
  def(P, 'before', function () { var p = this.parentNode; if (p) p.insertBefore(frag([].slice.call(arguments)), this); });
  def(P, 'after', function () { var p = this.parentNode; if (p) p.insertBefore(frag([].slice.call(arguments)), this.nextSibling); });
  def(P, 'replaceWith', function () { var p = this.parentNode; if (p) { p.insertBefore(frag([].slice.call(arguments)), this); p.removeChild(this); } });
  def(P, 'replaceChildren', function () { while (this.firstChild) this.removeChild(this.firstChild); this.append.apply(this, arguments); });
  def(P, 'insertAdjacentElement', function (pos, el) {
    pos = String(pos).toLowerCase();
    if (pos === 'beforebegin') this.before(el); else if (pos === 'afterbegin') this.prepend(el);
    else if (pos === 'beforeend') this.appendChild(el); else if (pos === 'afterend') this.after(el);
    return el;
  });
  def(P, 'insertAdjacentText', function (pos, t) { this.insertAdjacentElement(pos, doc.createTextNode(String(t))); });
  def(P, 'toggleAttribute', function (n, force) {
    var has = this.hasAttribute(n), want = force === undefined ? !has : !!force;
    if (want && !has) this.setAttribute(n, ''); else if (!want && has) this.removeAttribute(n);
    return want;
  });
  def(P, 'getAttributeNames', function () { return __attrNames(this); });
  def(P, 'hasAttributes', function () { return __attrNames(this).length > 0; });
  getter(P, 'attributes', function () {
    var el = this, names = __attrNames(el), out = names.map(function (n) { return { name: n, value: el.getAttribute(n), ownerElement: el }; });
    out.getNamedItem = function (n) { return out.filter(function (a) { return a.name === n; })[0] || null; };
    out.item = function (i) { return out[i] || null; };
    return out;
  });
  def(P, 'getRootNode', function () { var n = this; while (n.parentNode) n = n.parentNode; return n; });
  getter(P, 'isConnected', function () { var n = this; while (n.parentNode) n = n.parentNode; return n === doc; });
  getter(P, 'ownerDocument', function () { return this === doc ? null : doc; });
  getter(P, 'nextElementSibling', function () { var n = this.nextSibling; while (n && n.nodeType !== 1) n = n.nextSibling; return n || null; });
  getter(P, 'previousElementSibling', function () { var n = this.previousSibling; while (n && n.nodeType !== 1) n = n.previousSibling; return n || null; });
  getter(P, 'lastElementChild', function () { var c = this.children; return c.length ? c[c.length - 1] : null; });
  getter(P, 'childElementCount', function () { return this.children.length; });
  def(P, 'isEqualNode', function (o) { return !!o && (this === o || (this.nodeType === o.nodeType && this.outerHTML === o.outerHTML && this.textContent === o.textContent)); });
  def(P, 'isSameNode', function (o) { return this === o; });
  def(P, 'compareDocumentPosition', function (o) {
    if (this === o) return 0;
    if (this.contains(o)) return 20;
    if (o.contains && o.contains(this)) return 10;
    var all = [].slice.call(doc.querySelectorAll('*'));
    return all.indexOf(this) < all.indexOf(o) ? 4 : 2;
  });
  def(P, 'normalize', noop);
  def(P, 'setAttributeNS', function (ns, n, v) { this.setAttribute(n, v); });
  def(P, 'getAttributeNS', function (ns, n) { return this.getAttribute(n); });
  def(P, 'removeAttributeNS', function (ns, n) { this.removeAttribute(n); });
  def(P, 'hasAttributeNS', function (ns, n) { return this.hasAttribute(n); });
  def(P, 'webkitMatchesSelector', function (s) { return this.matches(s); });
  def(P, 'getClientRects', function () { return [this.getBoundingClientRect()]; });

  // ---- misc element API
  def(P, 'click', function () {
    if (this.disabled) return;
    this.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
  });
  var active = null;
  def(P, 'focus', function () {
    if (active === this) return;
    var old = active; active = this;
    if (old) old.dispatchEvent(new Event('blur'));
    this.dispatchEvent(new Event('focus'));
    this.dispatchEvent(new Event('focusin', { bubbles: true }));
  });
  def(P, 'blur', function () { if (active === this) { active = null; this.dispatchEvent(new Event('blur')); this.dispatchEvent(new Event('focusout', { bubbles: true })); } });
  ['scrollIntoView', 'scrollTo', 'scrollBy', 'requestFullscreen', 'setPointerCapture', 'releasePointerCapture'].forEach(function (n) { def(P, n, noop); });
  // Animations finish at once: the last keyframe is applied for `fill: forwards | both`, `onfinish` and `finished` fire
  // right after. All members web-animations-next probes are present, so that polyfill (a per-frame loop that took
  // ~0.5 s a frame here) does not install itself.
  def(P, 'animate', function (frames, opts) {
    var el = this, o = typeof opts === 'number' ? { duration: opts } : (opts || {});
    var last = null;
    if (Array.isArray(frames)) last = frames[frames.length - 1];
    else if (frames && typeof frames === 'object') { last = {}; Object.keys(frames).forEach(function (k) { var v = frames[k]; last[k] = Array.isArray(v) ? v[v.length - 1] : v; }); }
    if (last && (o.fill === 'forwards' || o.fill === 'both')) {
      Object.keys(last).forEach(function (k) {
        if (k === 'offset' || k === 'easing' || k === 'composite') return;
        try { el.style.setProperty(k.replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }), String(last[k])); } catch (e) {}
      });
    }
    var listeners = [];
    var a = { id: '', effect: { target: el, getTiming: function () { return o; }, getComputedTiming: function () { return o; } }, timeline: document.timeline || null,
      playState: 'finished', pending: false, currentTime: Number(o.duration) || 0, startTime: 0, playbackRate: 1, replaceState: 'active',
      cancel: noop, finish: noop, play: noop, pause: noop, reverse: noop, persist: noop, commitStyles: noop, updatePlaybackRate: noop,
      addEventListener: function (t, f) { if (t === 'finish') listeners.push(f); }, removeEventListener: noop, dispatchEvent: function () { return true; },
      onfinish: null, oncancel: null, onremove: null };
    a.finished = Promise.resolve(a); a.ready = Promise.resolve(a);
    setTimeout(function () { var e = { type: 'finish', target: a, currentTime: a.currentTime }; if (typeof a.onfinish === 'function') a.onfinish(e); listeners.forEach(function (f) { f.call(a, e); }); }, 0);
    return a;
  });
  def(P, 'getAnimations', function () { return []; });
  // Constructable stylesheets: adopted sheets are mirrored as <style> elements in the head (or the shadow root).
  (function () {
    function Sheet(init) { this.cssRules = []; this.rules = this.cssRules; this.disabled = false; this.media = { mediaText: '' }; this.__text = ''; this.__els = []; }
    function sync(sh) { var t = sh.cssRules.length ? sh.cssRules.map(function (r) { return r.cssText; }).join('\n') : sh.__text; sh.__els.forEach(function (e) { e.textContent = t; }); }
    function fill(sh, text) {
      sh.__text = String(text); sh.cssRules.length = 0;
      String(text).replace(/\/\*[\s\S]*?\*\//g, '').replace(/[^{}]+\{[^{}]*\}/g, function (m) { sh.cssRules.push({ cssText: m.trim(), selectorText: m.split('{')[0].trim(), style: {} }); return m; });
      sh.__text = String(text); sync(sh);
    }
    Sheet.prototype.replaceSync = function (t) { fill(this, t); };
    Sheet.prototype.replace = function (t) { fill(this, t); return Promise.resolve(this); };
    Sheet.prototype.insertRule = function (r, i) { var n = { cssText: String(r), selectorText: String(r).split('{')[0].trim(), style: {} }; i = i === undefined ? 0 : i; this.cssRules.splice(i, 0, n); sync(this); return i; };
    Sheet.prototype.deleteRule = function (i) { this.cssRules.splice(i, 1); sync(this); };
    Sheet.prototype.addRule = function (sel, body, i) { return this.insertRule(sel + '{' + body + '}', i); };
    g.CSSStyleSheet = Sheet;
    function adopt(owner, list) {
      list = Array.prototype.slice.call(list || []);
      (owner.__adopted || []).forEach(function (sh) { sh.__els = sh.__els.filter(function (e) { if (e.__owner === owner) { if (e.parentNode) e.parentNode.removeChild(e); return false; } return true; }); });
      var host = owner === doc ? (doc.head || doc.documentElement) : owner;
      list.forEach(function (sh) { if (!sh || !(sh instanceof Sheet)) return; var e = doc.createElement('style'); e.__owner = owner; e.setAttribute('data-adopted', ''); host.appendChild(e); sh.__els.push(e); sync(sh); });
      Object.defineProperty(owner, '__adopted', { value: list, configurable: true, writable: true });
    }
    function acc(o) { Object.defineProperty(o, 'adoptedStyleSheets', { get: function () { return this.__adopted || (Object.defineProperty(this, '__adopted', { value: [], configurable: true, writable: true }), this.__adopted); }, set: function (l) { adopt(this, l); }, configurable: true }); }
    acc(doc); acc(P);
  })();
  def(P, 'attachShadow', function (init) {
    var host = this, root = doc.createElement('div');
    root.style.display = 'contents';
    host.appendChild(root);
    Object.defineProperty(root, 'host', { value: host });
    Object.defineProperty(root, 'mode', { value: (init && init.mode) || 'open' });
    Object.defineProperty(host, '__shadow', { value: root, configurable: true });
    return root;
  });
  // <slot>.assignedNodes(): the shadow root above is a plain child of its host, so a slot's assigned nodes are the host's other
  // children (matching the slot's name); without any, the slot's own fallback content.
  function assigned(slot, opts) {
    if (slot.localName !== 'slot') return [];
    var root = slot.parentNode;
    while (root && !root.host) root = root.parentNode;
    var name = slot.getAttribute('name') || '', out = [];
    if (root && root.host) {
      Array.prototype.forEach.call(root.host.childNodes, function (n) {
        if (n === root) return;
        if (n.nodeType === 1) { if ((n.getAttribute('slot') || '') === name) out.push(n); }
        else if (n.nodeType === 3 && name === '' && n.textContent.trim() !== '') out.push(n);
      });
    }
    if (!out.length && opts && opts.flatten) out = Array.prototype.slice.call(slot.childNodes);
    return out;
  }
  def(P, 'assignedNodes', function (opts) { return assigned(this, opts); });
  def(P, 'assignedElements', function (opts) { return assigned(this, opts).filter(function (n) { return n.nodeType === 1; }); });
  getter(P, 'shadowRoot', function () { return (this.__shadow && this.__shadow.mode === 'open') ? this.__shadow : null; });
  getter(P, 'localName', function () { return this.tagName ? this.tagName.toLowerCase() : undefined; });
  getter(P, 'namespaceURI', function () { return this.nodeType === 1 ? 'http://www.w3.org/1999/xhtml' : null; });
  getter(P, 'prefix', function () { return null; });
  ['nodeValue'].forEach(function (k) {
    Object.defineProperty(P, k, { configurable: true, enumerable: false,
      get: function () { return (this.nodeType === 3 || this.nodeType === 8) ? this.textContent : null; },
      set: function (v) {
        if (this.nodeType === 3 || this.nodeType === 8) this.textContent = String(v);
        else Object.defineProperty(this, k, { value: v, writable: true, configurable: true, enumerable: true }); // `el.data = ...` of components
      } });
  });
  getter(P, 'outerText', function () { return this.textContent; });
  getter(P, 'baseURI', function () { return g.location ? g.location.href : ''; });
  ['scrollTop', 'scrollLeft', 'clientTop', 'clientLeft'].forEach(function (n) {
    Object.defineProperty(P, n, { get: function () { var v = this['__' + n]; return v || 0; }, set: function (v) { Object.defineProperty(this, '__' + n, { value: +v || 0, writable: true, configurable: true }); }, configurable: true });
  });
  getter(P, 'scrollHeight', function () { return this.offsetHeight; });
  getter(P, 'scrollWidth', function () { return this.offsetWidth; });
  getter(P, 'offsetParent', function () { return this.parentNode && this.parentNode.nodeType === 1 ? this.parentNode : null; });
  ['tabIndex', 'dir', 'slot', 'part', 'contentEditable', 'draggable', 'inputMode', 'enterKeyHint', 'accessKey'].forEach(function (n) {
    var attr = n === 'contentEditable' ? 'contenteditable' : n.toLowerCase();
    if (!(n in P)) Object.defineProperty(P, n, { get: function () { var v = this.getAttribute(attr); return n === 'tabIndex' ? (v === null ? -1 : +v) : (v === null ? (n === 'contentEditable' ? 'inherit' : (n === 'draggable' ? false : '')) : v); }, set: function (v) { this.setAttribute(attr, String(v)); }, configurable: true });
  });
  getter(P, 'isContentEditable', function () { return this.getAttribute('contenteditable') === '' || this.getAttribute('contenteditable') === 'true'; });
  getter(P, 'assignedSlot', function () { return null; });

  // ---- document
  getter(doc, 'activeElement', function () { return active || doc.body; });
  def(doc, 'hasFocus', function () { return true; });
  def(doc, 'getElementsByName', function (n) { return [].slice.call(doc.querySelectorAll('[name="' + n + '"]')); });
  def(doc, 'createElementNS', function (ns, name) { return doc.createElement(name); });
  def(doc, 'createEvent', function (t) { var e = new Event('x'); e.initEvent = function (type, b, c) { e.type = type; e.bubbles = !!b; e.cancelable = !!c; }; e.initCustomEvent = e.initMouseEvent = e.initUIEvent = e.initEvent; return e; });
  def(doc, 'createTreeWalker', function (root) {
    var list = [root].concat([].slice.call(root.querySelectorAll('*'))), i = 0;
    return { currentNode: root, nextNode: function () { i++; return list[i] || null; }, root: root };
  });
  def(doc, 'createRange', function () { return { setStart: noop, setEnd: noop, selectNode: noop, selectNodeContents: noop, collapse: noop, detach: noop, getBoundingClientRect: function () { return { x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0 }; }, getClientRects: function () { return []; }, createContextualFragment: function (h) { var d = doc.createElement('div'); d.innerHTML = h; var f = doc.createDocumentFragment(); while (d.firstChild) f.appendChild(d.firstChild); return f; }, commonAncestorContainer: doc.body }; });
  // <template>.content: a fragment that takes over the template's parsed children on first use.
  (function () {
    var cache = new WeakMap();
    getter(P, 'content', function () {
      if (this.nodeType !== 1 || String(this.tagName).toLowerCase() !== 'template') return undefined;
      var f = cache.get(this);
      if (!f) { f = doc.createDocumentFragment(); this.__adoptTemplate(); while (this.firstChild) f.appendChild(this.firstChild); cache.set(this, f); }
      return f;
    });
    // A clone of a template whose content was already read gets a copy of that content.
    var origClone = P.cloneNode;
    if (typeof origClone === 'function') {
      Object.defineProperty(P, 'cloneNode', { value: function (deep) {
        var c = origClone.call(this, deep);
        if (deep && this.nodeType === 1 && cache.has(this) && String(this.tagName).toLowerCase() === 'template') cache.set(c, cache.get(this).cloneNode(true));
        return c;
      }, configurable: true, writable: true });
    }
  })();
  def(doc, 'importNode', function (n, deep) { return n.cloneNode(!!deep); });
  // A document nothing shows: its elements are detached ones. `make` is the plain `createElement`, so that no custom
  // element is upgraded in it.
  var make = doc.createElement.bind(doc);
  def(doc, 'implementation', {
    hasFeature: function () { return true; },
    createHTMLDocument: function (title) {
      var html = make('html'), head = make('head'), body = make('body');
      html.appendChild(head); html.appendChild(body);
      return {
        nodeType: 9, documentElement: html, head: head, body: body, title: title === undefined ? '' : String(title),
        createElement: function (n) { return make(n); }, createElementNS: function (_, n) { return make(n); },
        createTextNode: function (t) { return doc.createTextNode(t); }, createComment: function (t) { return doc.createComment(t); },
        createDocumentFragment: function () { return doc.createDocumentFragment(); }, createRange: function () { return doc.createRange(); },
        createTreeWalker: function (r, w, f) { return doc.createTreeWalker(r, w, f); },
        importNode: function (n, deep) { return n.cloneNode(!!deep); }, adoptNode: function (n) { return n; },
        querySelector: function (q) { return html.querySelector(q); }, querySelectorAll: function (q) { return html.querySelectorAll(q); },
        getElementById: function (i) { return html.querySelector('#' + i); }
      };
    }
  });
  def(doc, 'adoptNode', function (n) { return n; });
  def(doc, 'elementFromPoint', function () { return null; });
  def(doc, 'elementsFromPoint', function () { return []; });
  def(doc, 'execCommand', function () { return false; });
  def(doc, 'getSelection', function () { return g.getSelection(); });
  def(doc, 'exitFullscreen', function () { return Promise.resolve(); });
  def(doc, 'referrer', ''); def(doc, 'characterSet', 'UTF-8'); def(doc, 'charset', 'UTF-8'); def(doc, 'contentType', 'text/html');
  def(doc, 'compatMode', 'CSS1Compat'); def(doc, 'visibilityState', 'visible'); def(doc, 'doctype', null); def(doc, 'currentScript', null);
  def(doc, 'fullscreenElement', null); def(doc, 'styleSheets', []); def(doc, 'defaultView', g);
  def(doc, 'fonts', { ready: Promise.resolve(), load: function () { return Promise.resolve([]); }, check: function () { return true; }, addEventListener: noop, forEach: noop, values: function () { return [][Symbol.iterator](); }, entries: function () { return [][Symbol.iterator](); }, keys: function () { return [][Symbol.iterator](); }, [Symbol.iterator]: function () { return [][Symbol.iterator](); }, size: 0, status: 'loaded' });
  getter(doc, 'URL', function () { return g.location ? g.location.href : ''; });
  getter(doc, 'documentURI', function () { return g.location ? g.location.href : ''; });
  getter(doc, 'domain', function () { return g.location ? g.location.hostname : ''; });
  getter(doc, 'scrollingElement', function () { return doc.documentElement; });
  getter(doc, 'forms', function () { return [].slice.call(doc.querySelectorAll('form')); });
  getter(doc, 'images', function () { return [].slice.call(doc.querySelectorAll('img')); });
  getter(doc, 'links', function () { return [].slice.call(doc.querySelectorAll('a[href],area[href]')); });
  getter(doc, 'scripts', function () { return [].slice.call(doc.querySelectorAll('script')); });

  // ---- window
  function Ctor(name, test) {
    var C = function () { throw new TypeError('Illegal constructor'); };
    Object.defineProperty(C, 'name', { value: name });
    var generic = name === 'Node' || name === 'Element' || name === 'HTMLElement';
    Object.defineProperty(C, Symbol.hasInstance, { value: function (o) {
      // A subclass inherits this method: for it `instanceof` is the ordinary walk up the prototypes.
      if (!Object.prototype.hasOwnProperty.call(this, Symbol.hasInstance)) return Function.prototype[Symbol.hasInstance].call(this, o);
      if (!o || typeof o !== 'object') return false;
      // A prototype object (`X.prototype instanceof HTMLElement`) is no node: asking it for its node type throws.
      try { return test(o); } catch (e) { return generic && P.isPrototypeOf(o); }
    } });
    C.prototype = P;
    if (g[name]) { try { Object.defineProperty(g[name], Symbol.hasInstance, { value: C[Symbol.hasInstance], configurable: true }); } catch (e) {} } else g[name] = C;
  }
  var isNode = function (o) { return typeof o.nodeType === 'number'; };
  Ctor('Node', isNode); Ctor('Element', function (o) { return o.nodeType === 1; }); Ctor('HTMLElement', function (o) { return o.nodeType === 1; });
  Ctor('Text', function (o) { return o.nodeType === 3; }); Ctor('Comment', function (o) { return o.nodeType === 8; });
  Ctor('CharacterData', function (o) { return o.nodeType === 3 || o.nodeType === 8; });
  Ctor('DocumentFragment', function (o) { return o.nodeType === 11; }); Ctor('Document', function (o) { return o === doc; });
  Ctor('ShadowRoot', function (o) { return !!o.host; });
  Ctor('SVGElement', function (o) { return o.nodeType === 1 && /^(svg|path|g|circle|rect|line|polygon|polyline|ellipse|use|defs|symbol|text)$/.test(o.localName); });
  [['HTMLInputElement', 'input'], ['HTMLFormElement', 'form'], ['HTMLAnchorElement', 'a'], ['HTMLButtonElement', 'button'], ['HTMLImageElement', 'img'], ['HTMLSelectElement', 'select'], ['HTMLTextAreaElement', 'textarea'], ['HTMLDivElement', 'div'], ['HTMLSpanElement', 'span'], ['HTMLScriptElement', 'script'], ['HTMLLinkElement', 'link'], ['HTMLBodyElement', 'body'], ['HTMLIFrameElement', 'iframe'], ['HTMLCanvasElement', 'canvas'], ['HTMLVideoElement', 'video'], ['HTMLTemplateElement', 'template'], ['HTMLStyleElement', 'style'], ['HTMLOptionElement', 'option'], ['HTMLHtmlElement', 'html'], ['HTMLHeadElement', 'head'], ['HTMLMetaElement', 'meta'], ['HTMLParagraphElement', 'p'], ['HTMLUListElement', 'ul'], ['HTMLLIElement', 'li'], ['HTMLLabelElement', 'label'], ['HTMLTableElement', 'table'], ['HTMLSourceElement', 'source']].forEach(function (p) {
    Ctor(p[0], function (o) { return o.nodeType === 1 && o.localName === p[1]; });
  });
  Ctor('HTMLHeadingElement', function (o) { return o.nodeType === 1 && /^h[1-6]$/.test(o.localName); });
  Ctor('HTMLUnknownElement', function () { return false; }); Ctor('HTMLDocument', function (o) { return o === doc; });
  // Interfaces libraries only look up or patch; nothing here is an instance of them.
  ['NodeIterator', 'TreeWalker', 'NamedNodeMap', 'Attr', 'CDATASection', 'ProcessingInstruction', 'DocumentType', 'DOMTokenList', 'DOMStringMap', 'CSSStyleDeclaration', 'Window', 'History', 'Location', 'Navigator', 'Storage'].forEach(function (n) {
    if (!g[n]) g[n] = ({ [n]: function () { throw new TypeError('Illegal constructor'); } })[n];
  });
  g.NodeFilter = g.NodeFilter || { FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 1, SHOW_ATTRIBUTE: 2, SHOW_TEXT: 4, SHOW_COMMENT: 0x80, SHOW_DOCUMENT: 0x100, SHOW_DOCUMENT_FRAGMENT: 0x400 };
  g.Range = g.Range || function () { return doc.createRange(); }; g.Selection = g.Selection || function () {};
  g.Request = g.Request || function (u, o) { o = o || {}; var r = u && typeof u === 'object' ? u : {}; this.url = typeof u === 'string' ? u : String(r.url || u); this.method = String(o.method || r.method || 'GET').toUpperCase(); this.headers = new g.Headers(o.headers || r.headers); this.body = o.body !== undefined ? o.body : (r.body === undefined ? null : r.body); };
  g.EventTarget = g.EventTarget || function EventTarget() {};
  // The browser's chain, which polyfills copy the native methods from: nodes and the window inherit them from
  // `EventTarget.prototype`.
  var targets = g.EventTarget.prototype;
  // The natives know only nodes and the window; a target of a page's own (`class X extends EventTarget`) keeps its
  // listeners here.
  var own = new WeakMap();
  function isHost(t) { return t === undefined || t === null || t === g || typeof t.__id === 'number'; }
  function listeners(t, type) {
    var byType = own.get(t);
    if (!byType) own.set(t, byType = Object.create(null));
    return byType[type] || (byType[type] = []);
  }
  function capture(o) { return typeof o === 'object' && o !== null ? !!o.capture : !!o; }
  function without(list, fn, c) { return list.filter(function (l) { return l.fn !== fn || l.capture !== c; }); }
  var mine = {
    addEventListener: function (type, fn, o) {
      if (typeof fn !== 'function' && !(fn && typeof fn.handleEvent === 'function')) return;
      var list = listeners(this, type), c = capture(o);
      if (without(list, fn, c).length === list.length) list.push({ fn: fn, capture: c, once: !!(o && o.once) });
    },
    removeEventListener: function (type, fn, o) {
      var byType = own.get(this);
      if (byType && byType[type]) byType[type] = without(byType[type], fn, capture(o));
    },
    dispatchEvent: function (e) {
      if (!e || typeof e.type !== 'string') throw new TypeError('dispatchEvent needs an Event');
      var self = this;
      e.target = e.currentTarget = self;
      listeners(self, e.type).slice().forEach(function (l) {
        if (e.__stopImm) return;
        if (l.once) self.removeEventListener(e.type, l.fn, l.capture);
        try { if (typeof l.fn === 'function') l.fn.call(self, e); else l.fn.handleEvent(e); } catch (x) { console.log('error:', String(x)); }
      });
      return !e.defaultPrevented;
    }
  };
  Object.keys(mine).forEach(function (n) {
    var native = P[n];
    def(targets, n, function () { return (isHost(this) ? native : mine[n]).apply(this, arguments); });
  });
  Object.setPrototypeOf(P, targets);
  Object.setPrototypeOf(g.Window.prototype, targets);
  Object.setPrototypeOf(g, g.Window.prototype);
  g.NodeList = g.NodeList || Array; g.HTMLCollection = g.HTMLCollection || Array;
  g.Image = g.Image || function (w, h) { var i = doc.createElement('img'); if (w) i.setAttribute('width', w); if (h) i.setAttribute('height', h); return i; };
  g.getSelection = g.getSelection || function () { return { rangeCount: 0, isCollapsed: true, type: 'None', anchorNode: null, focusNode: null, toString: function () { return ''; }, removeAllRanges: noop, addRange: noop, getRangeAt: function () { return doc.createRange(); }, collapse: noop, empty: noop }; };
  g.CSS = g.CSS || { supports: function () { return false; }, escape: function (s) { return String(s).replace(/[^a-zA-Z0-9_-]/g, function (c) { return '\\' + c; }); } };
  g.DOMParser = g.DOMParser || function () { this.parseFromString = function (s) { var d = doc.createElement('div'); d.innerHTML = s; return { documentElement: d, body: d, head: d, querySelector: function (q) { return d.querySelector(q); }, querySelectorAll: function (q) { return d.querySelectorAll(q); }, getElementById: function (i) { return d.querySelector('#' + i); }, title: '' }; }; };
  g.XMLSerializer = g.XMLSerializer || function () { this.serializeToString = function (n) { return n.outerHTML; }; };
  g.screen = g.screen || { width: 1280, height: 800, availWidth: 1280, availHeight: 800, colorDepth: 24, pixelDepth: 24, orientation: { type: 'landscape-primary', angle: 0, addEventListener: noop } };
  g.outerWidth = g.outerWidth || g.innerWidth; g.outerHeight = g.outerHeight || g.innerHeight;
  g.visualViewport = g.visualViewport || { width: g.innerWidth, height: g.innerHeight, scale: 1, offsetLeft: 0, offsetTop: 0, pageLeft: 0, pageTop: 0, addEventListener: noop, removeEventListener: noop };
  g.history = g.history || (function () {
    var h = { length: 1, state: null, scrollRestoration: 'auto' };
    function go(state, url) { h.state = state === undefined ? null : state; if (url && g.location) { try { g.__setLocation && g.__setLocation(String(url)); } catch (e) {} } }
    h.pushState = function (s, t, u) { go(s, u); h.length++; }; h.replaceState = go;
    h.back = h.forward = h.go = noop;
    return h;
  })();
  g.open = g.open || function () { return null; }; g.close = g.close || noop;
  g.alert = g.alert || noop; g.confirm = g.confirm || function () { return false; }; g.prompt = g.prompt || function () { return null; };
  g.postMessage = g.postMessage || noop; g.print = g.print || noop; g.focus = g.focus || noop; g.blur = g.blur || noop; g.stop = g.stop || noop;
  g.structuredClone = g.structuredClone || function (v) { return v === undefined ? v : JSON.parse(JSON.stringify(v)); };
  g.cancelAnimationFrame = g.cancelAnimationFrame || g.clearTimeout;

  // ---- base64
  var B = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  g.btoa = g.btoa || function (s) {
    s = String(s); var o = '', i = 0;
    for (; i < s.length; i += 3) {
      var a = s.charCodeAt(i), b = s.charCodeAt(i + 1), c = s.charCodeAt(i + 2);
      if (a > 255 || b > 255 || c > 255) throw new Error('Invalid character');
      var n = (a << 16) | ((b || 0) << 8) | (c || 0);
      o += B[(n >> 18) & 63] + B[(n >> 12) & 63] + (i + 1 < s.length ? B[(n >> 6) & 63] : '=') + (i + 2 < s.length ? B[n & 63] : '=');
    }
    return o;
  };
  g.atob = g.atob || function (s) {
    s = String(s).replace(/[\s=]+/g, ''); var o = '', buf = 0, bits = 0;
    for (var i = 0; i < s.length; i++) {
      var v = B.indexOf(s[i]); if (v < 0) throw new Error('Invalid character');
      buf = (buf << 6) | v; bits += 6;
      if (bits >= 8) { bits -= 8; o += String.fromCharCode((buf >> bits) & 255); }
    }
    return o;
  };

  // ---- text encoding
  g.TextEncoder = g.TextEncoder || function () {
    this.encoding = 'utf-8';
    this.encode = function (s) {
      var u = encodeURIComponent(String(s)), bytes = [];
      for (var i = 0; i < u.length; i++) {
        if (u[i] === '%') { bytes.push(parseInt(u.slice(i + 1, i + 3), 16)); i += 2; } else bytes.push(u.charCodeAt(i));
      }
      return new Uint8Array(bytes);
    };
  };
  g.TextDecoder = g.TextDecoder || function () {
    this.encoding = 'utf-8';
    this.decode = function (b) {
      if (!b) return ''; var a = ArrayBuffer.isView(b) ? new Uint8Array(b.buffer, b.byteOffset, b.byteLength) : new Uint8Array(b), s = '';
      for (var i = 0; i < a.length; i++) s += '%' + (a[i] < 16 ? '0' : '') + a[i].toString(16);
      try { return decodeURIComponent(s); } catch (e) { return s; }
    };
  };

  // ---- URL
  function enc(s) { return encodeURIComponent(s).replace(/%20/g, '+'); }
  function dec(s) { try { return decodeURIComponent(String(s).replace(/\+/g, ' ')); } catch (e) { return s; } }
  function USP(init) {
    var list = this._l = [], self = this;
    this._u = null;
    if (typeof init === 'string') {
      init.replace(/^\?/, '').split('&').forEach(function (p) { if (p) { var i = p.indexOf('='); list.push(i < 0 ? [dec(p), ''] : [dec(p.slice(0, i)), dec(p.slice(i + 1))]); } });
    } else if (init && typeof init === 'object') {
      if (Array.isArray(init)) init.forEach(function (p) { list.push([String(p[0]), String(p[1])]); });
      else if (init._l) init._l.forEach(function (p) { list.push([p[0], p[1]]); });
      else Object.keys(init).forEach(function (k) { list.push([k, String(init[k])]); });
    }
  }
  var UP = USP.prototype;
  UP._sync = function () { if (this._u) this._u._search = this.toString() ? '?' + this.toString() : ''; };
  UP.get = function (k) { for (var i = 0; i < this._l.length; i++) if (this._l[i][0] === k) return this._l[i][1]; return null; };
  UP.getAll = function (k) { return this._l.filter(function (p) { return p[0] === k; }).map(function (p) { return p[1]; }); };
  UP.has = function (k) { return this.get(k) !== null; };
  UP.set = function (k, v) { var f = false; this._l = this._l.filter(function (p) { if (p[0] !== k) return true; if (f) return false; p[1] = String(v); f = true; return true; }); if (!f) this._l.push([k, String(v)]); this._sync(); };
  UP.append = function (k, v) { this._l.push([String(k), String(v)]); this._sync(); };
  UP.delete = function (k) { this._l = this._l.filter(function (p) { return p[0] !== k; }); this._sync(); };
  UP.sort = function () { this._l.sort(function (a, b) { return a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0; }); this._sync(); };
  UP.forEach = function (f, t) { this._l.forEach(function (p) { f.call(t, p[1], p[0]); }); };
  UP.keys = function () { return this._l.map(function (p) { return p[0]; })[Symbol.iterator](); };
  UP.values = function () { return this._l.map(function (p) { return p[1]; })[Symbol.iterator](); };
  UP.entries = function () { return this._l.map(function (p) { return [p[0], p[1]]; })[Symbol.iterator](); };
  UP[Symbol.iterator] = UP.entries;
  UP.toString = function () { return this._l.map(function (p) { return enc(p[0]) + '=' + enc(p[1]); }).join('&'); };
  g.URLSearchParams = g.URLSearchParams || USP;

  function URLC(u, base) {
    u = String(u);
    var m = /^([a-zA-Z][a-zA-Z0-9+.-]*:)(?:\/\/(?:([^\/?#@]*)@)?([^\/?#:]*)(?::(\d+))?)?([^?#]*)(\?[^#]*)?(#.*)?$/.exec(u);
    if (!m) {
      if (base === undefined) throw new TypeError('Invalid URL: ' + u);
      var b = new URLC(base && typeof base === 'object' && base.href !== undefined ? base.href : base), path;
      if (u.indexOf('//') === 0) return new URLC(b.protocol + u);
      var qi = u.search(/[?#]/), pp = qi < 0 ? u : u.slice(0, qi), rest = qi < 0 ? '' : u.slice(qi);
      if (pp === '') path = b.pathname; else if (pp[0] === '/') path = pp; else path = b.pathname.replace(/[^\/]*$/, '') + pp;
      var segs = [];
      path.split('/').forEach(function (s, i) { if (s === '..') { if (segs.length > 1) segs.pop(); } else if (s !== '.') segs.push(s); });
      if (/\/\.\.?$/.test(path)) segs.push('');
      return new URLC(b.protocol + '//' + b.host + segs.join('/') + (rest || (pp === '' ? b.search : '')));
    }
    this.protocol = m[1].toLowerCase(); this.username = ''; this.password = '';
    this.hostname = (m[3] || '').toLowerCase(); this.port = m[4] || '';
    this.pathname = m[5] || (m[3] !== undefined ? '/' : ''); this._search = m[6] && m[6] !== '?' ? m[6] : ''; this.hash = m[7] && m[7] !== '#' ? m[7] : '';
    this._sp = new USP(this._search); this._sp._u = this;
  }
  var UL = URLC.prototype;
  Object.defineProperty(UL, 'search', { get: function () { return this._search; }, set: function (v) { v = String(v); this._search = v && v[0] !== '?' ? '?' + v : v; this._sp._l = new USP(this._search)._l; }, enumerable: true });
  Object.defineProperty(UL, 'searchParams', { get: function () { return this._sp; }, enumerable: true });
  Object.defineProperty(UL, 'host', { get: function () { return this.hostname + (this.port ? ':' + this.port : ''); }, enumerable: true });
  Object.defineProperty(UL, 'origin', { get: function () { return /^(https?|ftp|wss?):$/.test(this.protocol) ? this.protocol + '//' + this.host : 'null'; }, enumerable: true });
  Object.defineProperty(UL, 'href', { get: function () { return this.protocol + (this.hostname || this.protocol === 'file:' ? '//' : '') + this.host + this.pathname + this._search + this.hash; }, enumerable: true });
  UL.toString = UL.toJSON = function () { return this.href; };
  URLC.canParse = function (u, b) { try { new URLC(u, b); return true; } catch (e) { return false; } };
  g.URL = g.URL || URLC;
  // `document.title = x` writes the <title> element (created in <head> when there is none).
  (function () {
    var d = Object.getOwnPropertyDescriptor(doc, 'title');
    if (!d || !d.get || d.set) return;
    Object.defineProperty(doc, 'title', { configurable: true, enumerable: d.enumerable, get: d.get, set: function (v) {
      var t = doc.querySelector('title');
      if (!t) { var h = doc.head || doc.documentElement; if (!h) return; t = doc.createElement('title'); h.appendChild(t); }
      t.textContent = String(v);
    } });
  })();
  // DOMTokenList (classList): reading helpers and iteration over the class names.
  (function () {
    var LP = g.__DOMTokenListProto; delete g.__DOMTokenListProto;
    if (!LP) return;
    var own = function (n) { return Object.prototype.hasOwnProperty.call(LP, n); };
    function def(n, v) { if (!own(n)) Object.defineProperty(LP, n, { value: v, configurable: true, writable: true, enumerable: false }); }
    function toks(l) { return String(l.value).split(/\s+/).filter(Boolean); }
    if (!own('length')) Object.defineProperty(LP, 'length', { get: function () { return toks(this).length; }, configurable: true });
    def('item', function (i) { var t = toks(this)[i]; return t === undefined ? null : t; });
    def('forEach', function (f, th) { toks(this).forEach(function (t, i) { f.call(th, t, i, this); }, this); });
    def('values', function () { return toks(this)[Symbol.iterator](); });
    def('keys', function () { return toks(this).keys(); });
    def('entries', function () { return toks(this).entries(); });
    def(Symbol.iterator, function () { return toks(this)[Symbol.iterator](); });
    def('replace', function (a, b) { if (!this.contains(a)) return false; this.remove(a); this.add(b); return true; });
    def('toString', function () { return this.value; });
    def('supports', function () { return true; });
  })();
  // URL decomposition of <a>/<area>: `href` resolves against the page, the parts read from that.
  (function () {
    var EP = P;
    function isLink(el) { return el.localName === 'a' || el.localName === 'area'; }
    function parsed(el) {
      var raw = el.getAttribute('href');
      if (raw === null) return null;
      try { return new URLC(raw, g.location.href); } catch (e) { return null; }
    }
    Object.defineProperty(EP, 'href', {
      configurable: true, enumerable: true,
      get: function () {
        var raw = this.getAttribute('href');
        if (raw === null) return '';
        // <link>/<base> reflect their URL resolved as well (YouTube feeds `link.href` to `new URL`).
        if (!isLink(this) && this.localName !== 'link' && this.localName !== 'base') return raw;
        var u = parsed(this);
        return u ? u.href : raw;
      },
      set: function (v) { this.setAttribute('href', String(v)); }
    });
    // `src` reflects the resolved URL too (YouTube's polyfill check does `new URL(script.src)`; a relative value threw and
    // stopped the app chunk from ever loading on the watch page).
    var SRC_TAGS = { script: 1, img: 1, iframe: 1, frame: 1, video: 1, audio: 1, source: 1, embed: 1, track: 1, input: 1 };
    Object.defineProperty(EP, 'src', {
      configurable: true, enumerable: true,
      get: function () {
        var raw = this.getAttribute('src');
        if (raw === null) return '';
        if (!SRC_TAGS[this.localName] || raw === '') return raw;
        try { return new URLC(raw, g.location.href).href; } catch (e) { return raw; }
      },
      set: function (v) { this.setAttribute('src', String(v)); }
    });
    ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin', 'username', 'password'].forEach(function (n) {
      Object.defineProperty(EP, n, {
        configurable: true, enumerable: false,
        get: function () { if (!isLink(this)) return undefined; var u = parsed(this); return u ? u[n] : ''; },
        set: function (v) {
          if (!isLink(this)) { Object.defineProperty(this, n, { value: v, writable: true, configurable: true, enumerable: true }); return; }
          var u = parsed(this); if (!u) return;
          u[n] = n === 'hash' && v && String(v)[0] !== '#' ? '#' + v : v;
          this.setAttribute('href', u.href);
        }
      });
    });
  })();
  g.__setLocation = function (u) { var n = new URLC(u, g.location.href), l = g.location; l.pathname = n.pathname; l.search = n.search; l.hash = n.hash; l.href = n.href; };

  // ---- data
  g.FormData = g.FormData || function (form) {
    var l = this._l = [], self = this;
    if (form && form.querySelectorAll) [].slice.call(form.querySelectorAll('input,select,textarea')).forEach(function (e) {
      if (!e.name || e.disabled) return; var t = (e.type || '').toLowerCase();
      if ((t === 'checkbox' || t === 'radio') && !e.checked) return; if (t === 'submit' || t === 'button' || t === 'file') return;
      l.push([e.name, e.value]);
    });
    this.append = function (k, v) { l.push([String(k), String(v)]); }; this.set = function (k, v) { self.delete(k); l.push([String(k), String(v)]); };
    this.get = function (k) { for (var i = 0; i < l.length; i++) if (l[i][0] === k) return l[i][1]; return null; };
    this.getAll = function (k) { return l.filter(function (p) { return p[0] === k; }).map(function (p) { return p[1]; }); };
    this.has = function (k) { return self.get(k) !== null; }; this.delete = function (k) { self._l = l = l.filter(function (p) { return p[0] !== k; }); };
    this.entries = function () { return l.map(function (p) { return [p[0], p[1]]; })[Symbol.iterator](); }; this[Symbol.iterator] = this.entries; this.keys = function () { return l.map(function (p) { return p[0]; })[Symbol.iterator](); }; this.values = function () { return l.map(function (p) { return p[1]; })[Symbol.iterator](); }; this.forEach = function (f) { l.forEach(function (p) { f(p[1], p[0]); }); };
  };
  g.Blob = g.Blob || function (parts, opts) { this._s = (parts || []).join(''); this.size = this._s.length; this.type = (opts && opts.type) || ''; this.text = function () { return Promise.resolve(this._s); }; this.slice = function () { return this; }; };
  g.File = g.File || function (parts, name, opts) { g.Blob.call(this, parts, opts); this.name = name; this.lastModified = 0; };
  g.FileReader = g.FileReader || function () { this.readAsText = function (b) { var s = this; setTimeout(function () { s.result = b._s; if (s.onload) s.onload({ target: s }); }, 0); }; };
  g.crypto = g.crypto || {
    getRandomValues: function (a) { for (var i = 0; i < a.length; i++) a[i] = Math.floor(Math.random() * 4294967296); return a; },
    randomUUID: function () { return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, function (c) { var r = Math.random() * 16 | 0; return (c === 'x' ? r : (r & 3 | 8)).toString(16); }); },
    subtle: {}
  };
  if (!g.Intl) {
    var pad = function (n) { return n < 10 ? '0' + n : '' + n; };
    g.Intl = {
      DateTimeFormat: function (l, o) { this.format = function (d) { d = d || new Date(); return pad(d.getDate()) + '.' + pad(d.getMonth() + 1) + '.' + d.getFullYear(); }; this.resolvedOptions = function () { return { locale: l || 'de-DE', timeZone: 'UTC', calendar: 'gregory' }; }; this.formatToParts = function () { return []; }; },
      NumberFormat: function (l, o) { this.format = function (n) { return String(n); }; this.resolvedOptions = function () { return { locale: l || 'de-DE' }; }; },
      Collator: function () { this.compare = function (a, b) { return a < b ? -1 : a > b ? 1 : 0; }; },
      PluralRules: function () { this.select = function (n) { return n === 1 ? 'one' : 'other'; }; },
      RelativeTimeFormat: function () { this.format = function (v, u) { return v + ' ' + u; }; },
      ListFormat: function () { this.format = function (l) { return l.join(', '); }; },
      Segmenter: function () { this.segment = function (s) { return String(s).split(''); }; },
      getCanonicalLocales: function (l) { return [].concat(l || []); }
    };
  }
  if (!g.DOMException) {
    var CODES = { IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4, InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8, NotSupportedError: 9, InvalidStateError: 11, SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14, InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18, NetworkError: 19, AbortError: 20, URLMismatchError: 21, QuotaExceededError: 22, TimeoutError: 23, InvalidNodeTypeError: 24, DataCloneError: 25 };
    var DE = function DOMException(message, name) {
      var e = new Error(message === undefined ? '' : String(message));
      Object.defineProperty(this, 'message', { value: e.message, writable: true, configurable: true });
      Object.defineProperty(this, 'name', { value: name === undefined ? 'Error' : String(name), writable: true, configurable: true });
      Object.defineProperty(this, 'code', { value: CODES[this.name] || 0, configurable: true });
      Object.defineProperty(this, 'stack', { value: e.stack || '', writable: true, configurable: true });
    };
    DE.prototype = Object.create(Error.prototype);
    Object.defineProperty(DE.prototype, 'constructor', { value: DE, writable: true, configurable: true });
    Object.keys(CODES).forEach(function (n) { var c = n.replace(/([a-z])([A-Z])/g, '$1_$2').toUpperCase().replace(/_ERROR$/, '_ERR'); DE[c] = CODES[n]; });
    g.DOMException = DE;
  }
  if (!Error.captureStackTrace) Error.captureStackTrace = function (o) { if (o && typeof o === 'object' && !('stack' in o)) o.stack = String(o.name || 'Error') + ': ' + String(o.message || ''); };
  g.reportError = g.reportError || function (e) { console.error(String(e)); };
  g.setImmediate = g.setImmediate || function (f) { var a = [].slice.call(arguments, 1); return setTimeout(function () { f.apply(null, a); }, 0); };
  g.clearImmediate = g.clearImmediate || g.clearTimeout;
  g.MessageChannel = g.MessageChannel || function () {
    function port() {
      return { onmessage: null, _l: [], _peer: null,
        postMessage: function (d) { var p = this._peer; setTimeout(function () { var e = { data: d, target: p, ports: [] }; if (typeof p.onmessage === 'function') p.onmessage(e); p._l.slice().forEach(function (f) { f(e); }); }, 0); },
        addEventListener: function (t, f) { if (t === 'message') this._l.push(f); }, removeEventListener: noop, start: noop, close: noop };
    }
    this.port1 = port(); this.port2 = port(); this.port1._peer = this.port2; this.port2._peer = this.port1;
  };
  g.BroadcastChannel = g.BroadcastChannel || function (n) { this.name = n; this.postMessage = noop; this.close = noop; this.addEventListener = noop; this.removeEventListener = noop; this.onmessage = null; };
  g.PerformanceObserver = g.PerformanceObserver || function () { this.observe = noop; this.disconnect = noop; this.takeRecords = function () { return []; }; };
  g.PerformanceObserver.supportedEntryTypes = g.PerformanceObserver.supportedEntryTypes || [];
  var perf = g.performance || (g.performance = { now: function () { return Date.now(); } });
  perf.timeOrigin = perf.timeOrigin || Date.now();
  perf.timing = perf.timing || { navigationStart: perf.timeOrigin, fetchStart: perf.timeOrigin, domLoading: perf.timeOrigin, domInteractive: perf.timeOrigin, domContentLoadedEventEnd: perf.timeOrigin, loadEventEnd: perf.timeOrigin, responseStart: perf.timeOrigin, requestStart: perf.timeOrigin };
  perf.mark = perf.mark || function (n) { return { name: n, entryType: 'mark', startTime: perf.now(), duration: 0 }; };
  perf.measure = perf.measure || function (n) { return { name: n, entryType: 'measure', startTime: 0, duration: 0 }; };
  ['getEntries', 'getEntriesByType', 'getEntriesByName'].forEach(function (n) { perf[n] = perf[n] || function () { return []; }; });
  perf.clearMarks = perf.clearMarks || noop; perf.clearMeasures = perf.clearMeasures || noop;
  if (!g.AbortSignal) {
    var AS = function AbortSignal() { this.aborted = false; this.reason = undefined; this.onabort = null; this._l = []; };
    AS.prototype.addEventListener = function (t, f) { if (t === 'abort') this._l.push(f); };
    AS.prototype.removeEventListener = function (t, f) { this._l = this._l.filter(function (x) { return x !== f; }); };
    AS.prototype.throwIfAborted = function () { if (this.aborted) throw this.reason; };
    AS.prototype._abort = function (r) { if (this.aborted) return; this.aborted = true; this.reason = r === undefined ? new g.DOMException('This operation was aborted', 'AbortError') : r; var e = { type: 'abort', target: this }; if (typeof this.onabort === 'function') this.onabort(e); this._l.slice().forEach(function (f) { f(e); }); };
    AS.abort = function (r) { var s = new AS(); s._abort(r); return s; };
    AS.timeout = function (ms) { var s = new AS(); setTimeout(function () { s._abort(new g.DOMException('The operation timed out', 'TimeoutError')); }, ms); return s; };
    g.AbortSignal = AS;
    g.AbortController = function AbortController() { this.signal = new AS(); };
    g.AbortController.prototype.abort = function (r) { this.signal._abort(r); };
  }
  var nav = g.navigator;
  if (nav) {
    if (!('hardwareConcurrency' in nav)) nav.hardwareConcurrency = 4;
    if (!('maxTouchPoints' in nav)) nav.maxTouchPoints = 0;
    if (!('sendBeacon' in nav)) nav.sendBeacon = function (u, d) { try { g.fetch(u, { method: 'POST', body: d }); } catch (e) { return false; } return true; };
    if (!('clipboard' in nav)) nav.clipboard = { writeText: function () { return Promise.reject(new g.DOMException('Not allowed', 'NotAllowedError')); }, readText: function () { return Promise.reject(new g.DOMException('Not allowed', 'NotAllowedError')); } };
    if (!('permissions' in nav)) nav.permissions = { query: function () { return Promise.resolve({ state: 'denied', addEventListener: noop }); } };
  }
  ['top', 'parent', 'frames'].forEach(function (n) { if (!(n in g)) g[n] = g; });
  if (!('opener' in g)) g.opener = null; if (!('frameElement' in g)) g.frameElement = null;
  if (!('name' in g)) g.name = ''; if (!('length' in g)) g.length = 0; if (!('closed' in g)) g.closed = false;
  g.Worker = g.Worker || function () { throw new Error('Workers are not supported'); };
  g.WebSocket = g.WebSocket || function () { throw new Error('WebSockets are not supported'); };
  g.EventSource = g.EventSource || function () { throw new Error('EventSource is not supported'); };
  g.Notification = g.Notification || function () {}; g.Notification.permission = 'denied'; g.Notification.requestPermission = function () { return Promise.resolve('denied'); };
  g.customElements = g.customElements || { define: noop, get: function () { return undefined; }, whenDefined: function () { return new Promise(noop); }, upgrade: noop };
  g.indexedDB = g.indexedDB || { open: function () { var r = {}; setTimeout(function () { if (r.onerror) r.onerror({ target: r }); }, 0); return r; } };
  g.caches = g.caches || { open: function () { return Promise.reject(new Error('no cache')); }, match: function () { return Promise.resolve(undefined); }, has: function () { return Promise.resolve(false); }, keys: function () { return Promise.resolve([]); }, delete: function () { return Promise.resolve(false); } };
})(globalThis);

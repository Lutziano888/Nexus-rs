(function (g) {
  var P = Object.getPrototypeOf(document);
  function later(f) { setTimeout(f, 0); }

  // ---- matchMedia -------------------------------------------------------------------------------------------
  function len(v) {
    var m = /^\s*(-?[\d.]+)\s*(px|em|rem)?\s*$/.exec(v);
    return m ? parseFloat(m[1]) * (m[2] === 'em' || m[2] === 'rem' ? 16 : 1) : NaN;
  }
  function feature(f) {
    var m = /^\(\s*([a-z-]+)\s*(?::\s*([^)]*?))?\s*\)$/.exec(f.trim());
    if (!m) return false;
    var n = m[1], v = m[2], w = g.innerWidth, h = g.innerHeight;
    switch (n) {
      case 'min-width': return w >= len(v);
      case 'max-width': return w <= len(v);
      case 'width': return w === len(v);
      case 'min-height': return h >= len(v);
      case 'max-height': return h <= len(v);
      case 'height': return h === len(v);
      case 'orientation': return v === (w >= h ? 'landscape' : 'portrait');
      case 'prefers-color-scheme': return v === 'light';
      case 'prefers-reduced-motion': return v === 'no-preference';
      case 'prefers-contrast': return v === 'no-preference';
      case 'hover': case 'any-hover': return v === 'hover';
      case 'pointer': case 'any-pointer': return v === 'fine';
      case 'min-resolution': return 1 >= parseFloat(v);
      case 'max-resolution': return 1 <= parseFloat(v);
      case 'min-device-pixel-ratio': case '-webkit-min-device-pixel-ratio': return 1 >= parseFloat(v);
      case 'color': return true;
    }
    return false;
  }
  function evalQuery(q) {
    return String(q).split(',').some(function (part) {
      var t = part.trim().toLowerCase(), neg = false;
      if (/^not\s/.test(t)) { neg = true; t = t.slice(4); }
      t = t.replace(/^only\s+/, '');
      var ok = t.split(/\s+and\s+/).every(function (c) {
        c = c.trim();
        if (c === 'all' || c === 'screen' || c === '') return true;
        if (c === 'print' || c === 'speech') return false;
        return feature(c);
      });
      return neg ? !ok : ok;
    });
  }
  var lists = [];
  g.matchMedia = function (q) {
    var ls = [], last = evalQuery(q);
    var mql = {
      media: String(q),
      get matches() { return evalQuery(q); },
      onchange: null,
      addListener: function (f) { if (f) ls.push(f); },
      removeListener: function (f) { ls = ls.filter(function (x) { return x !== f; }); },
      addEventListener: function (t, f) { if (t === 'change' && f) ls.push(f); },
      removeEventListener: function (t, f) { if (t === 'change') ls = ls.filter(function (x) { return x !== f; }); },
      dispatchEvent: function () { return true; },
      __check: function () {
        var now = evalQuery(q);
        if (now === last) return;
        last = now;
        var e = { type: 'change', matches: now, media: String(q), target: mql, currentTarget: mql };
        // As a task: the host calls this from `set_layout`, where the document is not lent to the realm.
        later(function () {
          if (typeof mql.onchange === 'function') mql.onchange(e);
          ls.slice().forEach(function (f) { typeof f === 'function' ? f.call(mql, e) : f.handleEvent(e); });
        });
      }
    };
    lists.push(mql);
    if (lists.length > 200) lists.shift();
    return mql;
  };

  // ---- MutationObserver -------------------------------------------------------------------------------------
  var mos = [], scheduled = false;
  function inside(root, n) { for (; n; n = n.parentNode) if (n === root) return true; return false; }
  function flush() {
    scheduled = false;
    mos.slice().forEach(function (o) { o.__deliver(); });
  }
  function note(rec) {
    var hit = false;
    mos.forEach(function (o) { if (o.__take(rec)) hit = true; });
    if (hit && !scheduled) { scheduled = true; Promise.resolve().then(flush); }
  }
  g.MutationObserver = function (cb) {
    var targets = [], queue = [], self = this;
    this.observe = function (node, opt) {
      opt = opt || {};
      if (opt.attributeOldValue || opt.attributeFilter) opt.attributes = true;
      if (!opt.childList && !opt.characterData && opt.attributes === undefined) opt.attributes = false;
      targets = targets.filter(function (t) { return t.node !== node; });
      targets.push({ node: node, opt: opt });
      if (mos.indexOf(self) < 0) mos.push(self);
    };
    this.disconnect = function () { targets = []; queue = []; mos = mos.filter(function (o) { return o !== self; }); };
    this.takeRecords = function () { var q = queue; queue = []; return q; };
    this.__take = function (rec) {
      var hit = false;
      targets.forEach(function (t) {
        var o = t.opt;
        if (!(rec.target === t.node || (o.subtree && inside(t.node, rec.target)))) return;
        if (rec.type === 'childList' && !o.childList) return;
        if (rec.type === 'attributes' && !o.attributes) return;
        if (rec.type === 'characterData' && !o.characterData) return;
        if (rec.type === 'attributes' && o.attributeFilter && o.attributeFilter.indexOf(rec.attributeName) < 0) return;
        hit = true;
      });
      if (hit) queue.push(rec);
      return hit;
    };
    this.__deliver = function () {
      var q = self.takeRecords();
      if (q.length) cb.call(self, q, self);
    };
  };
  function rec(type, target, extra) {
    var r = { type: type, target: target, addedNodes: [], removedNodes: [], attributeName: null, attributeNamespace: null,
      oldValue: null, previousSibling: null, nextSibling: null };
    for (var k in extra) r[k] = extra[k];
    return r;
  }
  function wrap(name, make) {
    var orig = P[name];
    if (typeof orig !== 'function') return;
    Object.defineProperty(P, name, { configurable: true, writable: true, enumerable: false, value: function () {
      if (!mos.length) return orig.apply(this, arguments);
      var info = make ? make(this, arguments) : null;
      var res = orig.apply(this, arguments);
      if (info) info(res);
      return res;
    } });
  }
  function kids(n) { var o = []; for (var c = n.firstChild; c; c = c.nextSibling) o.push(c); return o; }
  function added(frag) { return frag && frag.nodeType === 11 ? kids(frag) : [frag]; }
  wrap('appendChild', function (p, a) {
    var nodes = added(a[0]), from = a[0] && a[0].parentNode;
    return function () {
      if (from && from !== p) note(rec('childList', from, { removedNodes: [a[0]] }));
      if (nodes.length) note(rec('childList', p, { addedNodes: nodes }));
    };
  });
  wrap('insertBefore', function (p, a) {
    var nodes = added(a[0]), from = a[0] && a[0].parentNode;
    return function () {
      if (from && from !== p) note(rec('childList', from, { removedNodes: [a[0]] }));
      if (nodes.length) note(rec('childList', p, { addedNodes: nodes }));
    };
  });
  wrap('removeChild', function (p, a) {
    return function () { note(rec('childList', p, { removedNodes: [a[0]] })); };
  });
  wrap('remove', function (p) {
    var par = p.parentNode;
    return function () { if (par) note(rec('childList', par, { removedNodes: [p] })); };
  });
  wrap('setAttribute', function (p, a) {
    var old = p.getAttribute(a[0]), name = String(a[0]).toLowerCase();
    return function () { if (old !== String(a[1])) note(rec('attributes', p, { attributeName: name, oldValue: old })); };
  });
  wrap('removeAttribute', function (p, a) {
    var old = p.getAttribute(a[0]), name = String(a[0]).toLowerCase();
    return function () { if (old !== null) note(rec('attributes', p, { attributeName: name, oldValue: old })); };
  });

  // Everything else that rearranges children is noted by comparing the children of the parent before and after.
  function diffNote(parent, before) {
    if (!parent) return;
    var after = kids(parent);
    var addedN = after.filter(function (n) { return before.indexOf(n) < 0; });
    var removedN = before.filter(function (n) { return after.indexOf(n) < 0; });
    if (addedN.length || removedN.length) note(rec('childList', parent, { addedNodes: addedN, removedNodes: removedN }));
  }
  ['replaceChildren', 'replaceChild', 'append', 'prepend', 'insertAdjacentElement', 'insertAdjacentHTML', 'insertAdjacentText'].forEach(function (name) {
    var orig = P[name];
    if (typeof orig !== 'function') return;
    Object.defineProperty(P, name, { configurable: true, writable: true, enumerable: false, value: function () {
      if (!mos.length) return orig.apply(this, arguments);
      var parent = /^insertAdjacent/.test(name) && /^(before|after)/i.test(String(arguments[0])) ? this.parentNode : this;
      var before = parent ? kids(parent) : [];
      var res = orig.apply(this, arguments);
      diffNote(parent, before);
      return res;
    } });
  });
  ['before', 'after', 'replaceWith'].forEach(function (name) {
    var orig = P[name];
    if (typeof orig !== 'function') return;
    Object.defineProperty(P, name, { configurable: true, writable: true, enumerable: false, value: function () {
      if (!mos.length) return orig.apply(this, arguments);
      var parent = this.parentNode, before = parent ? kids(parent) : [];
      var res = orig.apply(this, arguments);
      diffNote(parent, before);
      return res;
    } });
  });
  (function () {
    var d = Object.getOwnPropertyDescriptor(P, 'innerHTML');
    if (!d || !d.set) return;
    Object.defineProperty(P, 'innerHTML', { configurable: true, enumerable: d.enumerable, get: d.get, set: function (v) {
      if (!mos.length || this.nodeType !== 1) return d.set.call(this, v);
      var before = kids(this);
      d.set.call(this, v);
      diffNote(this, before);
    } });
  })();

  // Setters: `textContent`/`data`/`nodeValue` on text and comment nodes are characterData mutations (Polymer-style
  // code uses a detached text node as a microtask trigger); `textContent` on an element replaces its children.
  ['textContent', 'data', 'nodeValue'].forEach(function (name) {
    var d = Object.getOwnPropertyDescriptor(P, name);
    if (!d || !d.set) return;
    Object.defineProperty(P, name, { configurable: true, enumerable: d.enumerable, get: d.get, set: function (v) {
      if (!mos.length) return d.set.call(this, v);
      var leaf = this.nodeType === 3 || this.nodeType === 8, old = leaf ? d.get.call(this) : null, before = leaf ? null : kids(this);
      d.set.call(this, v);
      if (leaf) note(rec('characterData', this, { oldValue: old }));
      else if (name === 'textContent' && this.nodeType === 1) note(rec('childList', this, { addedNodes: kids(this), removedNodes: before }));
    } });
  });

  // ---- ResizeObserver / IntersectionObserver ----------------------------------------------------------------
  var ros = [], ios = [];
  function box(el) { var r = el.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height, top: r.top, left: r.left, right: r.right, bottom: r.bottom }; }
  g.ResizeObserver = function (cb) {
    var items = [], self = this;
    this.observe = function (el) {
      if (items.some(function (i) { return i.el === el; })) return;
      items.push({ el: el, w: -1, h: -1 });
      if (ros.indexOf(self) < 0) ros.push(self);
    };
    this.unobserve = function (el) { items = items.filter(function (i) { return i.el !== el; }); };
    this.disconnect = function () { items = []; ros = ros.filter(function (o) { return o !== self; }); };
    this.__check = function () {
      var out = [];
      items.forEach(function (i) {
        var b = box(i.el);
        if (b.width === i.w && b.height === i.h) return;
        i.w = b.width; i.h = b.height;
        var size = [{ inlineSize: b.width, blockSize: b.height }];
        out.push({ target: i.el, contentRect: { x: 0, y: 0, top: 0, left: 0, width: b.width, height: b.height, right: b.width, bottom: b.height },
          contentBoxSize: size, borderBoxSize: size, devicePixelContentBoxSize: size });
      });
      if (out.length) later(function () { cb.call(self, out, self); });
    };
  };
  // Feature-detected by polyfills (which would otherwise replace our observer with a scroll-based one).
  g.IntersectionObserverEntry = g.IntersectionObserverEntry || function IntersectionObserverEntry() {};
  ['time', 'target', 'rootBounds', 'boundingClientRect', 'intersectionRect', 'isIntersecting', 'intersectionRatio'].forEach(function (k) {
    if (!(k in g.IntersectionObserverEntry.prototype)) g.IntersectionObserverEntry.prototype[k] = undefined;
  });
  g.IntersectionObserver = function (cb, opt) {
    opt = opt || {};
    var items = [], self = this, th = opt.threshold === undefined ? [0] : [].concat(opt.threshold);
    var margin = parseFloat(String(opt.rootMargin || '0')) || 0;
    this.root = opt.root || null; this.rootMargin = String(opt.rootMargin || '0px'); this.thresholds = th;
    this.observe = function (el) {
      if (items.some(function (i) { return i.el === el; })) return;
      items.push({ el: el, state: null });
      if (ios.indexOf(self) < 0) ios.push(self);
    };
    this.unobserve = function (el) { items = items.filter(function (i) { return i.el !== el; }); };
    this.disconnect = function () { items = []; ios = ios.filter(function (o) { return o !== self; }); };
    this.takeRecords = function () { return []; };
    this.__check = function () {
      var out = [], vw = g.innerWidth, vh = g.innerHeight;
      items.forEach(function (i) {
        var b = box(i.el);
        var ix = Math.max(0, Math.min(b.right, vw + margin) - Math.max(b.left, -margin));
        var iy = Math.max(0, Math.min(b.bottom, vh + margin) - Math.max(b.top, -margin));
        var area = b.width * b.height, ratio = area > 0 ? (ix * iy) / area : (ix > 0 || iy > 0 || (b.left >= -margin && b.left <= vw + margin && b.top >= -margin && b.top <= vh + margin) ? 1 : 0);
        ratio = Math.min(1, ratio);
        var inter = ratio > 0 || (area === 0 && ratio === 1);
        var step = 0;
        th.forEach(function (t, k) { if (ratio >= t && (t > 0 || inter)) step = k + 1; });
        if (inter && area === 0) { ix = Math.max(ix, 1); iy = Math.max(iy, 1); }
        var key = (inter ? 1 : 0) + ':' + step;
        if (key === i.state) return;
        i.state = key;
        out.push(Object.assign(Object.create(g.IntersectionObserverEntry.prototype), { target: i.el, isIntersecting: inter, intersectionRatio: ratio, boundingClientRect: b, time: g.performance ? performance.now() : 0,
          intersectionRect: { x: 0, y: 0, width: ix, height: iy, top: 0, left: 0, right: ix, bottom: iy },
          rootBounds: { x: 0, y: 0, width: vw, height: vh, top: 0, left: 0, right: vw, bottom: vh } }));
      });
      if (out.length) later(function () { cb.call(self, out, self); });
    };
  };


  // ---- custom elements (autonomous ones; no shadow-DOM-specific behavior) --------------------------------------------
  var defs = Object.create(null), names = new Map(), waiting = Object.create(null), upgrading = null;
  var origCreate = g.document.createElement;
  function isCustomName(n) { return n.indexOf('-') > 0; }
  function callback(el, name, args) {
    var f = el[name];
    if (typeof f === 'function') { try { f.apply(el, args); } catch (x) { console.log('custom element', name, '<' + el.localName + '>', String(x), x && x.stack ? String(x.stack).split('\n').slice(0, 4).join(' | ') : ''); } }
  }
  function upgrade(el) {
    var d = defs[el.localName];
    if (!d || el.__up) return;
    el.__up = true;
    // Properties assigned before the upgrade ("upgrade properties"): an own data property would hide the accessor of
    // the class, so they are taken off and set again through it once the element has its prototype.
    var early = [];
    Object.getOwnPropertyNames(el).forEach(function (k) {
      if (k.charAt(0) === '_' && k.charAt(1) === '_') return;
      var pd = Object.getOwnPropertyDescriptor(el, k);
      if (pd && 'value' in pd && pd.configurable) early.push([k, pd.value]);
    });
    Object.setPrototypeOf(el, d.prototype);
    var pending = early.filter(function (e) {
      for (var o = d.prototype; o && o !== P; o = Object.getPrototypeOf(o)) {
        var pd = Object.getOwnPropertyDescriptor(o, e[0]);
        if (pd) return !!(pd.get || pd.set);
      }
      return false;
    });
    pending.forEach(function (e) { delete el[e[0]]; });
    upgrading = el;
    try { new d(); } catch (x) { console.log('custom element constructor', String(x)); }
    upgrading = null;
    pending.forEach(function (e) { try { el[e[0]] = e[1]; } catch (x) {} });
    (d.observedAttributes || []).forEach(function (a) {
      var v = el.getAttribute(a);
      if (v !== null) callback(el, 'attributeChangedCallback', [a, null, v]);
    });
  }
  function customIn(root) {
    var out = [];
    if (root.nodeType !== 1 && root.nodeType !== 11 && root.nodeType !== 9) return out;
    if (root.nodeType === 1 && isCustomName(root.localName)) out.push(root);
    var all = root.querySelectorAll ? root.querySelectorAll('*') : [];
    for (var i = 0; i < all.length; i++) if (isCustomName(all[i].localName)) out.push(all[i]);
    return out;
  }
  function connect(root) {
    customIn(root).forEach(function (el) {
      if (!defs[el.localName]) return;
      upgrade(el);
      if (el.isConnected && !el.__cn) { el.__cn = true; callback(el, 'connectedCallback', []); }
    });
  }
  function disconnect(root) {
    customIn(root).forEach(function (el) {
      if (el.__cn && !el.isConnected) { el.__cn = false; callback(el, 'disconnectedCallback', []); }
    });
  }
  function after(name, f, pre) {
    var orig = P[name];
    if (typeof orig !== 'function') return;
    Object.defineProperty(P, name, { configurable: true, writable: true, enumerable: false, value: function () {
      var ctx = pre ? pre(this, arguments) : null;
      var res = orig.apply(this, arguments);
      if (Object.keys(defs).length) f(this, arguments, res, ctx);
      return res;
    } });
  }
  // A DocumentFragment is empty once inserted: its children are what has to be connected.
  function frag(n) { return n && n.nodeType === 11 ? Array.prototype.slice.call(n.childNodes) : null; }
  function connectAll(a, kids) { if (kids) kids.forEach(connect); else connect(a[0]); }
  after('appendChild', function (p, a, r, kids) { connectAll(a, kids); }, function (p, a) { return frag(a[0]); });
  after('insertBefore', function (p, a, r, kids) { connectAll(a, kids); }, function (p, a) { return frag(a[0]); });
  after('append', function (p) { connect(p); });
  after('prepend', function (p) { connect(p); });
  after('insertAdjacentHTML', function (p) { connect(p.parentNode || p); });
  after('replaceChild', function (p, a, r, kids) { connectAll(a, kids); if (r) disconnect(r); }, function (p, a) { return frag(a[0]); });
  after('removeChild', function (p, a) { disconnect(a[0]); });
  after('remove', function (p) { disconnect(p); });
  after('setAttribute', function (p, a, r, old) {
    if (p.__up && (defs[p.localName].observedAttributes || []).indexOf(String(a[0]).toLowerCase()) >= 0 && old !== String(a[1]))
      callback(p, 'attributeChangedCallback', [String(a[0]).toLowerCase(), old, String(a[1])]);
  }, function (p, a) { return p.__up ? p.getAttribute(a[0]) : null; });
  after('removeAttribute', function (p, a, r, old) {
    if (p.__up && old !== null && (defs[p.localName].observedAttributes || []).indexOf(String(a[0]).toLowerCase()) >= 0)
      callback(p, 'attributeChangedCallback', [String(a[0]).toLowerCase(), old, null]);
  }, function (p, a) { return p.__up ? p.getAttribute(a[0]) : null; });
  var ih = Object.getOwnPropertyDescriptor(P, 'innerHTML');
  if (ih && ih.set) {
    Object.defineProperty(P, 'innerHTML', { configurable: true, enumerable: ih.enumerable, get: ih.get, set: function (v) {
      var had = Object.keys(defs).length ? customIn(this) : [];
      ih.set.call(this, v);
      if (Object.keys(defs).length) { had.forEach(function (el) { if (el.__cn && !el.isConnected) { el.__cn = false; callback(el, 'disconnectedCallback', []); } }); connect(this); }
    } });
  }
  g.document.createElement = function (name) {
    var el = origCreate.apply(this, arguments);
    var n = String(name).toLowerCase();
    if (defs[n] && el.localName === n) upgrade(el);
    return el;
  };
  // `document.importNode` creates elements of this document: they are upgraded at once, as in a browser, so a
  // `data` property a template engine sets right after stamping reaches the class accessor, not an own property.
  var origImport = g.document.importNode;
  if (typeof origImport === 'function') g.document.importNode = function () {
    var r = origImport.apply(this, arguments);
    if (r && Object.keys(defs).length) customIn(r).forEach(upgrade);
    return r;
  };
  // Images: the host reports an arrived (or failed) image by a `load` (`error`) event. `complete` and the natural size
  // follow that, for scripts that look at an image before they listen to it (YouTube's image component).
  g.addEventListener('load', function (e) { var t = e.target; if (t && t.localName === 'img') { t.__imgSrc = t.getAttribute('src'); t.__imgOk = true; } }, true);
  g.addEventListener('error', function (e) { var t = e.target; if (t && t.localName === 'img') { t.__imgSrc = t.getAttribute('src'); t.__imgOk = false; } }, true);
  function imgDone(el) { var s = el.getAttribute('src'); return !s || el.__imgSrc === s; }
  Object.defineProperty(P, 'complete', { configurable: true, enumerable: false, get: function () { return this.localName === 'img' ? imgDone(this) : undefined; } });
  ['naturalWidth', 'naturalHeight'].forEach(function (k, i) {
    Object.defineProperty(P, k, { configurable: true, enumerable: false, get: function () {
      if (this.localName !== 'img') return undefined;
      if (!imgDone(this) || !this.__imgOk) return 0;
      var b = this.getBoundingClientRect(); return Math.max(1, Math.round(i ? b.height : b.width));
    } });
  });
  // Quirk: YouTube's image component keeps `visibility:hidden` until it saw the image's `load`, and the host reports that
  // only for the images it knew at the time (the rest of a page's thumbnails stayed blank). The host paints only images
  // that have arrived, so showing the rest early costs nothing.
  var quirked = false;
  function pageQuirks() {
    if (quirked || !g.location || !/(^|\.)youtube\.com$/.test(String(g.location.hostname))) return;
    quirked = true;
    var qs = g.document.createElement('style');
    // The masthead logo is two-colored: a mask would paint it in one color, so it is drawn as a plain image.
    qs.textContent = 'img.ytCoreImageHost{visibility:visible!important}' +
      'div[style*="yt-logo-updated"]{-webkit-mask:none!important;mask:none!important;background:url(https://www.gstatic.com/youtube/img/icons/web/youtube_fill/yt-logo-updated/v3/24px.svg) no-repeat center / contain!important}';
    (g.document.head || g.document.documentElement).appendChild(qs);
    // The consent dialog needs scripts this engine cannot run: it stays an empty box, but its dimming backdrop opens
    // and swallows every click. Only that empty case is hidden; nothing is accepted or declined.
    var tries = 0, hide = qs.cloneNode(false);
    var iv = g.setInterval(function () {
      var c = g.document.querySelector('ytd-consent-bump-v2-renderer');
      if (c && !c.children.length) {
        hide.textContent = 'ytd-consent-bump-v2-lightbox,tp-yt-iron-overlay-backdrop{display:none!important}';
        if (!hide.parentNode) (g.document.head || g.document.documentElement).appendChild(hide);
        g.clearInterval(iv);
      } else if (++tries > 60) g.clearInterval(iv);
    }, 500);
  }
  g.addEventListener('DOMContentLoaded', pageQuirks);
  g.addEventListener('load', pageQuirks);
  var inst = Object.getOwnPropertyDescriptor(g.HTMLElement, Symbol.hasInstance);
  g.HTMLElement = function HTMLElement() {
    if (upgrading) { var e = upgrading; upgrading = null; return e; }
    var nt = new.target, n = nt && names.get(nt);
    if (!n) throw new TypeError('Illegal constructor');
    var el = origCreate.call(g.document, n);
    el.__up = true;
    Object.setPrototypeOf(el, nt.prototype);
    return el;
  };
  g.HTMLElement.prototype = P;
  if (inst) Object.defineProperty(g.HTMLElement, Symbol.hasInstance, inst);
  g.customElements = {
    define: function (name, ctor) {
      name = String(name).toLowerCase();
      if (!isCustomName(name)) throw new SyntaxError("'" + name + "' is not a valid custom element name");
      if (defs[name] || names.has(ctor)) throw new Error("this name or constructor is already defined");
      defs[name] = ctor; names.set(ctor, name);
      connect(g.document);
      if (waiting[name]) { waiting[name].forEach(function (r) { r(ctor); }); delete waiting[name]; }
    },
    get: function (name) { return defs[String(name).toLowerCase()]; },
    whenDefined: function (name) {
      name = String(name).toLowerCase();
      if (defs[name]) return Promise.resolve(defs[name]);
      return new Promise(function (r) { (waiting[name] = waiting[name] || []).push(r); });
    },
    upgrade: function (root) { connect(root); }
  };

  // ---- history: the entries of this page, traversal as tasks ---------------------------------------------------
  var entries = [{ state: null, url: String(g.location && g.location.href || '') }], at = 0;
  function showEntry() {
    if (!entries[0].url && g.location) entries[0].url = String(g.location.href);
    var e = entries[at];
    h.state = e.state; h.length = entries.length;
    if (e.url && g.__setLocation) { try { g.__setLocation(e.url); } catch (x) {} }
  }
  function resolve(u) {
    if (!entries[0].url && g.location) entries[0].url = String(g.location.href);
    if (u === undefined || u === null || u === '') return entries[at].url;
    try { return new g.URL(String(u), entries[at].url).href; } catch (x) { return entries[at].url; }
  }
  function clone(v) { return v === undefined ? null : v; }
  var h = {
    length: 1, state: null, scrollRestoration: 'auto',
    pushState: function (s, t, u) {
      var url = resolve(u);
      entries.length = at + 1;
      entries.push({ state: clone(s), url: url }); at = entries.length - 1; showEntry();
    },
    replaceState: function (s, t, u) { entries[at] = { state: clone(s), url: resolve(u) }; showEntry(); },
    go: function (d) {
      d = d | 0;
      if (d === 0) return;
      setTimeout(function () {
        var to = at + d;
        if (to < 0 || to >= entries.length) return;
        at = to; showEntry();
        var ev = new g.Event('popstate'); ev.state = h.state;
        g.dispatchEvent(ev);
      }, 0);
    },
    back: function () { h.go(-1); }, forward: function () { h.go(1); }
  };
  g.history = h;
  g.PopStateEvent = g.PopStateEvent || g.Event;

  // The host calls this after each layout; scroll and resize events call it too.
  function check() {
    try { lists.slice().forEach(function (m) { m.__check(); }); } catch (x) { console.log('mq', String(x)); }
    try { ros.slice().forEach(function (o) { o.__check(); }); } catch (x) { console.log('ro', String(x)); }
    try { ios.slice().forEach(function (o) { o.__check(); }); } catch (x) { console.log('io', String(x)); }
  }
  g.__layoutChanged = check;
  g.addEventListener('scroll', check);
  g.addEventListener('resize', function () { later(check); });
})(globalThis);

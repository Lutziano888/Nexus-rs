(function (g) {
  'use strict';
  var n = 0;
  function Symbol(d) { return '@@sym' + (n++) + ':' + (d === undefined ? '' : d); }
  var names = ['iterator', 'asyncIterator', 'hasInstance', 'toPrimitive', 'toStringTag', 'species', 'isConcatSpreadable', 'unscopables', 'match', 'replace', 'search', 'split'];
  for (var i = 0; i < names.length; i++) Symbol[names[i]] = '@@sym.' + names[i];
  Symbol['for'] = function (k) { return '@@sym.for:' + k; };
  g.Symbol = Symbol;

  Object.defineProperties = function (o, ps) { for (var k in ps) Object.defineProperty(o, k, ps[k]); return o; };
  Object.getOwnPropertyDescriptors = function (o) { var r = {}, ks = Object.getOwnPropertyNames(o); for (var i = 0; i < ks.length; i++) r[ks[i]] = Object.getOwnPropertyDescriptor(o, ks[i]); return r; };
  Object.getOwnPropertySymbols = function () { return []; };
  Object.preventExtensions = Object.seal = function (o) { return o; };
  Object.isExtensible = function () { return true; };
  Object.isSealed = Object.isFrozen;
  Object.is = function (a, b) { return a === b ? (a !== 0 || 1 / a === 1 / b) : (a !== a && b !== b); };
  Object.fromEntries = function (it) { var o = {}; for (var i = 0; i < it.length; i++) o[it[i][0]] = it[i][1]; return o; };
  Array.prototype.fill = function (v, s, e) { var l = this.length; s = s === undefined ? 0 : s < 0 ? Math.max(l + s, 0) : s; e = e === undefined ? l : e < 0 ? l + e : e; for (var i = s; i < e && i < l; i++) this[i] = v; return this; };
  Array.prototype.flat = function (d) { d = d === undefined ? 1 : d; var r = []; for (var i = 0; i < this.length; i++) { var x = this[i]; if (Array.isArray(x) && d > 0) { var f = x.flat(d - 1); for (var j = 0; j < f.length; j++) r.push(f[j]); } else r.push(x); } return r; };
  Array.prototype.flatMap = function (f, t) { return this.map(f, t).flat(1); };
  Array.prototype.reduceRight = function (f, init) { var i = this.length - 1, a; if (arguments.length > 1) a = init; else { a = this[i]; i--; } for (; i >= 0; i--) a = f(a, this[i], i, this); return a; };
  Array.prototype.findLast = function (f, t) { for (var i = this.length - 1; i >= 0; i--) if (f.call(t, this[i], i, this)) return this[i]; };
  Array.prototype.at = function (i) { return this[i < 0 ? this.length + i : i]; };
  Array.prototype.keys = function () { var r = []; for (var i = 0; i < this.length; i++) r.push(i); return r; };
  Array.prototype.entries = function () { var r = []; for (var i = 0; i < this.length; i++) r.push([i, this[i]]); return r; };
  String.prototype.at = function (i) { return this.charAt(i < 0 ? this.length + i : i); };
  Number.prototype.toPrecision = function (p) { return p === undefined ? String(this) : String(Number(this.toExponential ? this.toFixed(Math.max(0, p - 1 - Math.floor(Math.log10(Math.abs(this) || 1)))) : this)); };

  var keyOf = __key;
  function Map(it) {
    this._i = {}; this._k = []; this._v = []; this._d = 0; this.size = 0;
    if (it) for (var i = 0; i < it.length; i++) this.set(it[i][0], it[i][1]);
  }
  Map.prototype.get = function (k) { var i = this._i[keyOf(k)]; return i === undefined ? undefined : this._v[i]; };
  Map.prototype.has = function (k) { return this._i[keyOf(k)] !== undefined; };
  Map.prototype.set = function (k, v) {
    var h = keyOf(k), i = this._i[h];
    if (i === undefined) { this._i[h] = this._k.length; this._k.push(k); this._v.push(v); this.size++; } else this._v[i] = v;
    return this;
  };
  Map.prototype['delete'] = function (k) {
    var h = keyOf(k), i = this._i[h];
    if (i === undefined) return false;
    delete this._i[h]; this._k[i] = undefined; this._v[i] = undefined; this._k[i] = DEL; this.size--; return true;
  };
  var DEL = {};
  Map.prototype.clear = function () { this._i = {}; this._k = []; this._v = []; this.size = 0; };
  Map.prototype.forEach = function (f, t) { for (var i = 0; i < this._k.length; i++) if (this._k[i] !== DEL) f.call(t, this._v[i], this._k[i], this); };
  Map.prototype.keys = function () { var r = []; for (var i = 0; i < this._k.length; i++) if (this._k[i] !== DEL) r.push(this._k[i]); return arrayIter(r); };
  Map.prototype.values = function () { var r = []; for (var i = 0; i < this._k.length; i++) if (this._k[i] !== DEL) r.push(this._v[i]); return arrayIter(r); };
  Map.prototype.entries = function () { var r = []; for (var i = 0; i < this._k.length; i++) if (this._k[i] !== DEL) r.push([this._k[i], this._v[i]]); return arrayIter(r); };
  function arrayIter(a) { var i = 0; var it = { next: function () { return i < a.length ? { value: a[i++], done: false } : { value: undefined, done: true }; }, length: a.length }; it['@@sym.iterator'] = iterSelf; Object.assign(it, a); return it; }
  function iterSelf() { return this; }
  var SI = '@@sym.iterator';
  function defIter(proto, f) { Object.defineProperty(proto, SI, { value: f, writable: true, configurable: true, enumerable: false }); }
  defIter(Array.prototype, function () { return arrayIter(this); });
  defIter(String.prototype, function () { return arrayIter(String(this).split('')); });
  defIter(Map.prototype, function () { return this.entries(); });
  function Set(it) { this._m = new Map(); this.size = 0; if (it) for (var i = 0; i < it.length; i++) this.add(it[i]); }
  Set.prototype.add = function (v) { this._m.set(v, v); this.size = this._m.size; return this; };
  Set.prototype.has = function (v) { return this._m.has(v); };
  Set.prototype['delete'] = function (v) { var r = this._m['delete'](v); this.size = this._m.size; return r; };
  Set.prototype.clear = function () { this._m.clear(); this.size = 0; };
  Set.prototype.forEach = function (f, t) { var s = this; this._m.forEach(function (v) { f.call(t, v, v, s); }); };
  Set.prototype.values = Set.prototype.keys = function () { return this._m.keys(); };
  Set.prototype.entries = function () { var r = []; this._m.forEach(function (v) { r.push([v, v]); }); return arrayIter(r); };
  defIter(Set.prototype, function () { return this.values(); });
  function WeakMap(it) { Map.call(this, it); }
  WeakMap.prototype = Object.create(Map.prototype);
  function WeakSet(it) { Set.call(this, it); }
  WeakSet.prototype = Object.create(Set.prototype);
  g.Map = Map; g.Set = Set; g.WeakMap = WeakMap; g.WeakSet = WeakSet;

  var Reflect = {};
  Reflect.ownKeys = Object.getOwnPropertyNames;
  Reflect.getPrototypeOf = Object.getPrototypeOf;
  Reflect.setPrototypeOf = function (o, p) { Object.setPrototypeOf(o, p); return true; };
  Reflect.defineProperty = function (o, k, d) { Object.defineProperty(o, k, d); return true; };
  Reflect.has = function (o, k) { return k in o; };
  Reflect.get = function (o, k) { return o[k]; };
  Reflect.set = function (o, k, v) { o[k] = v; return true; };
  Reflect.apply = function (f, t, a) { return f.apply(t, a); };
  Reflect.deleteProperty = function (o, k) { return delete o[k]; };
  Reflect.construct = function (F, a, nt) {
    if (nt === undefined || nt === F) return __construct(F, a);
    var o = Object.create(nt.prototype), r = F.apply(o, a || []);
    return (r !== null && (typeof r === 'object' || typeof r === 'function')) ? r : o;
  };
  g.Reflect = Reflect;

  // ---- Promise and the job queue ----
  var jobs = [];
  g.queueMicrotask = function (f) { jobs.push(f); };
  var jhead = 0;
  // The queue is consumed from the front by position (shift() would move every remaining job each time).
  g.__runJobs = function () {
    var guard = 0;
    while (jhead < jobs.length && guard++ < 1000000) { var j = jobs[jhead]; jobs[jhead++] = undefined; j(); }
    if (jhead >= jobs.length) { jobs.length = 0; jhead = 0; }
  };
  function Promise(ex) {
    if (typeof ex !== 'function') throw new TypeError('Promise resolver is not a function');
    this._s = 0; this._v = undefined; this._h = null;
    var self = this;
    try { ex(function (v) { resolve(self, v); }, function (e) { settle(self, 2, e); }); } catch (e) { settle(self, 2, e); }
  }
  // A promise without an executor (what then() returns): no resolver closures to build.
  function PromiseCore() { this._s = 0; this._v = undefined; this._h = null; }
  PromiseCore.prototype = Promise.prototype;
  function settle(p, s, v) {
    if (p._s) return;
    p._s = s; p._v = v;
    var h = p._h; p._h = null;
    if (h) for (var i = 0; i < h.length; i++) schedule(p, h[i]);
  }
  function resolve(p, v) {
    if (p._s) return;
    if (v === p) return settle(p, 2, new TypeError('Chaining cycle'));
    if (v !== null && (typeof v === 'object' || typeof v === 'function')) {
      var then;
      try { then = v.then; } catch (e) { return settle(p, 2, e); }
      if (typeof then === 'function') {
        var done = false;
        jobs.push(function () {
          try { then.call(v, function (x) { if (!done) { done = true; resolve(p, x); } }, function (e) { if (!done) { done = true; settle(p, 2, e); } }); }
          catch (e) { if (!done) { done = true; settle(p, 2, e); } }
        });
        return;
      }
    }
    settle(p, 1, v);
  }
  function schedule(p, h) {
    jobs.push(function () {
      var cb = p._s === 1 ? h.f : h.r;
      if (typeof cb !== 'function') { if (p._s === 1) resolve(h.p, p._v); else settle(h.p, 2, p._v); return; }
      try { resolve(h.p, cb(p._v)); } catch (e) { settle(h.p, 2, e); }
    });
  }
  Promise.prototype.then = function (f, r) {
    var np = new PromiseCore();
    var h = { f: f, r: r, p: np };
    if (this._s) schedule(this, h); else (this._h || (this._h = [])).push(h);
    return np;
  };
  Promise.prototype['catch'] = function (r) { return this.then(undefined, r); };
  Promise.prototype['finally'] = function (f) { return this.then(function (v) { f(); return v; }, function (e) { f(); throw e; }); };
  Promise.resolve = function (v) { if (v instanceof Promise) return v; var p = new PromiseCore(); resolve(p, v); return p; };
  Promise.reject = function (e) { var p = new PromiseCore(); settle(p, 2, e); return p; };
  Promise.all = function (a) {
    return new Promise(function (res, rej) {
      var out = [], left = a.length;
      if (!left) return res(out);
      a.forEach(function (p, i) { Promise.resolve(p).then(function (v) { out[i] = v; if (--left === 0) res(out); }, rej); });
    });
  };
  Promise.allSettled = function (a) {
    return Promise.all(a.map(function (p) { return Promise.resolve(p).then(function (v) { return { status: 'fulfilled', value: v }; }, function (e) { return { status: 'rejected', reason: e }; }); }));
  };
  Promise.race = function (a) { return new Promise(function (res, rej) { a.forEach(function (p) { Promise.resolve(p).then(res, rej); }); }); };
  g.Promise = Promise;

  // ---- timers (the host runs `__runTimers(now)`) ----
  // Timers live in an array sorted by (due time, id): the next one is at the front, and cancelling just marks one.
  var timers = [], tid = 0, tmap = {}, oneN = 0, deadN = 0;
  function addTimer(t) {
    var lo = 0, hi = timers.length;
    while (lo < hi) { var mid = (lo + hi) >> 1, m = timers[mid]; if (m.at < t.at || (m.at === t.at && m.id < t.id)) lo = mid + 1; else hi = mid; }
    timers.splice(lo, 0, t);
  }
  g.setTimeout = function (f, ms) { var a = Array.prototype.slice.call(arguments, 2); var t = { id: ++tid, f: f, at: Date.now() + (+ms || 0), a: a }; tmap[t.id] = t; oneN++; addTimer(t); return tid; };
  g.setInterval = function (f, ms) { var a = Array.prototype.slice.call(arguments, 2); var t = { id: ++tid, f: f, at: Date.now() + (+ms || 0), a: a, every: Math.max(+ms || 0, 1) }; tmap[t.id] = t; addTimer(t); return tid; };
  g.clearTimeout = g.clearInterval = function (id) { var t = tmap[id]; if (t && !t.dead) { t.dead = true; deadN++; if (!t.every) oneN--; delete tmap[id]; } };
  g.requestAnimationFrame = function (f) { return g.setTimeout(function () { f(Date.now()); }, 16); };
  g.cancelAnimationFrame = g.clearTimeout;
  // The host asks for the next one-shot after every task: a counter answers "none" at once, and cancelled timers are
  // dropped from the array when they pile up (the scan below would walk over them every time).
  g.__nextTimer = function () {
    while (timers.length && timers[0].dead) { timers.shift(); deadN--; }
    if (!oneN) return -1;
    if (deadN > 128 && deadN * 2 > timers.length) { timers = timers.filter(function (t) { return !t.dead; }); deadN = 0; }
    for (var i = 0; i < timers.length; i++) if (!timers[i].dead && !timers[i].every) return timers[i].at;
    return -1;
  };
  // When anything is due next, intervals included (the window wakes for it; loading waits for one-shots only).
  g.__nextWake = function () {
    // A very short interval must not keep the window busy: it wakes for it every 4 ms at most.
    for (var i = 0; i < timers.length; i++) if (!timers[i].dead) return timers[i].every && timers[i].every < 4 ? Math.max(timers[i].at, Date.now() + 4) : timers[i].at;
    return -1;
  };
  g.__runTimers = function (now, limit) {
    var ran = 0;
    while (timers.length && timers[0].at <= now) {
      if (limit && ran && Date.now() > limit) break;
      var t = timers.shift();
      if (t.dead) { deadN--; continue; }
      if (t.every) { t.at = now + t.every; addTimer(t); } else { delete tmap[t.id]; oneN--; }
      t.f.apply(undefined, t.a); ran++;
      g.__runJobs();
    }
    return ran;
  };

  // ---- Date (UTC only) ----
  function dfc(y, m, d) { y -= m <= 2 ? 1 : 0; var e = Math.floor(y / 400), yoe = y - e * 400, doy = Math.floor((153 * (m + (m > 2 ? -3 : 9)) + 2) / 5) + d - 1, doe = yoe * 365 + Math.floor(yoe / 4) - Math.floor(yoe / 100) + doy; return e * 146097 + doe - 719468; }
  function Date_(a, b, c, d, e, f, ms) {
    if (!(this instanceof Date_)) return new Date_().toISOString();
    if (arguments.length === 0) this._t = Date.now();
    else if (arguments.length === 1) this._t = typeof a === 'object' && a ? a._t : typeof a === 'string' ? Date_.parse(a) : +a;
    else this._t = Date_.UTC(a, b, c === undefined ? 1 : c, d || 0, e || 0, f || 0, ms || 0);
  }
  Date_.now = Date.now;
  Date_.UTC = function (y, mo, d, h, mi, s, ms) { return dfc(y, (mo || 0) + 1, d === undefined ? 1 : d) * 86400000 + (h || 0) * 3600000 + (mi || 0) * 60000 + (s || 0) * 1000 + (ms || 0); };
  Date_.parse = function (s) { var m = /^(\d{4})-(\d\d)-(\d\d)(?:[T ](\d\d):(\d\d)(?::(\d\d)(?:\.(\d+))?)?)?/.exec(s); return m ? Date_.UTC(+m[1], +m[2] - 1, +m[3], +m[4] || 0, +m[5] || 0, +m[6] || 0, m[7] ? +(m[7] + '00').slice(0, 3) : 0) : NaN; };
  var P = Date_.prototype;
  P.getTime = P.valueOf = function () { return this._t; };
  P.getTimezoneOffset = function () { return 0; };
  function civil(t) { var z = Math.floor(t / 86400000) + 719468, era = Math.floor(z / 146097), doe = z - era * 146097, yoe = Math.floor((doe - Math.floor(doe / 1460) + Math.floor(doe / 36524) - Math.floor(doe / 146096)) / 365), y = yoe + era * 400, doy = doe - (365 * yoe + Math.floor(yoe / 4) - Math.floor(yoe / 100)), mp = Math.floor((5 * doy + 2) / 153), d = doy - Math.floor((153 * mp + 2) / 5) + 1, m = mp + (mp < 10 ? 3 : -9); return [y + (m <= 2 ? 1 : 0), m - 1, d]; }
  P.getFullYear = P.getUTCFullYear = function () { return civil(this._t)[0]; };
  P.getMonth = P.getUTCMonth = function () { return civil(this._t)[1]; };
  P.getDate = P.getUTCDate = function () { return civil(this._t)[2]; };
  P.getDay = P.getUTCDay = function () { return ((Math.floor(this._t / 86400000) % 7) + 11) % 7; };
  P.getHours = P.getUTCHours = function () { return Math.floor(this._t / 3600000) % 24; };
  P.getMinutes = P.getUTCMinutes = function () { return Math.floor(this._t / 60000) % 60; };
  P.getSeconds = P.getUTCSeconds = function () { return Math.floor(this._t / 1000) % 60; };
  P.getMilliseconds = P.getUTCMilliseconds = function () { return ((this._t % 1000) + 1000) % 1000; };
  P.toISOString = P.toJSON = function () { function p(n, w) { n = String(n); while (n.length < w) n = '0' + n; return n; } var c = civil(this._t); return p(c[0], 4) + '-' + p(c[1] + 1, 2) + '-' + p(c[2], 2) + 'T' + p(this.getHours(), 2) + ':' + p(this.getMinutes(), 2) + ':' + p(this.getSeconds(), 2) + '.' + p(this.getMilliseconds(), 3) + 'Z'; };
  P.toString = P.toUTCString = P.toLocaleString = P.toLocaleDateString = P.toLocaleTimeString = function () { return this.toISOString(); };
  g.Date = Date_;


  // ---- typed arrays: plain arrays with a typed prototype (no shared buffers, no coercion on store) ----
  function ArrayBuffer(n) { this.byteLength = n; this._b = []; for (var i = 0; i < n; i++) this._b.push(0); }
  ArrayBuffer.prototype.slice = function (s, e) { var r = new ArrayBuffer(0); r._b = this._b.slice(s, e); r.byteLength = r._b.length; return r; };
  g.ArrayBuffer = ArrayBuffer;
  ArrayBuffer.isView = function (v) { return !!(v && v.BYTES_PER_ELEMENT); };
  function typed(name, bytes) {
    var proto = Object.create(Array.prototype);
    var C = function (a, off, len) {
      var arr;
      if (typeof a === 'number') { arr = []; for (var i = 0; i < a; i++) arr.push(0); }
      else if (a && a._b && bytes === 1 && !off && len === undefined) { arr = a._b; }
      else if (a && a._b) { arr = []; var n = len === undefined ? (a.byteLength - (off || 0)) / bytes : len; for (var j = 0; j < n; j++) arr.push(0); }
      else if (a) { arr = Array.prototype.slice.call(a); } else arr = [];
      Object.setPrototypeOf(arr, proto);
      arr.byteLength = arr.length * bytes; arr.byteOffset = 0;
      if (!arr.buffer) { arr.buffer = new ArrayBuffer(0); arr.buffer._b = bytes === 1 ? arr : []; arr.buffer.byteLength = arr.byteLength; }
      return arr;
    };
    proto.BYTES_PER_ELEMENT = C.BYTES_PER_ELEMENT = bytes;
    proto.constructor = C; C.prototype = proto; C.name = name;
    proto.set = function (src, off) { off = off || 0; for (var i = 0; i < src.length; i++) this[off + i] = src[i]; };
    proto.subarray = proto.slice = function (s, e) { return new C(Array.prototype.slice.call(this, s, e)); };
    C.from = function (a) { return new C(a); };
    C.of = function () { return new C(Array.prototype.slice.call(arguments)); };
    g[name] = C;
  }
  typed('Int8Array', 1); typed('Uint8Array', 1); typed('Uint8ClampedArray', 1); typed('Int16Array', 2); typed('Uint16Array', 2);
  typed('Int32Array', 4); typed('Uint32Array', 4); typed('Float32Array', 4); typed('Float64Array', 8);
  function DataView(b, off, len) { this.buffer = b; this._o = off || 0; this.byteOffset = this._o; this.byteLength = len === undefined ? b.byteLength - this._o : len; }
  function rd(v, p, n, le, signed) { var b = v.buffer._b, o = v._o + p, r = 0; for (var i = 0; i < n; i++) r = r * 256 + (b[o + (le ? n - 1 - i : i)] & 255); if (signed && r >= Math.pow(2, n * 8 - 1)) r -= Math.pow(2, n * 8); return r; }
  function wr(v, p, n, le, x) { var b = v.buffer._b, o = v._o + p; x = x < 0 ? x + Math.pow(2, n * 8) : x; for (var i = n - 1; i >= 0; i--) { b[o + (le ? i : n - 1 - i)] = x % 256; x = Math.floor(x / 256); } }
  [['Uint8', 1, 0], ['Int8', 1, 1], ['Uint16', 2, 0], ['Int16', 2, 1], ['Uint32', 4, 0], ['Int32', 4, 1]].forEach(function (d) {
    DataView.prototype['get' + d[0]] = function (p, le) { return rd(this, p, d[1], le, d[2]); };
    DataView.prototype['set' + d[0]] = function (p, x, le) { wr(this, p, d[1], le, x); };
  });
  g.DataView = DataView;

  g.encodeURIComponent = function (s) { return __uri(String(s), true, true); };
  g.encodeURI = function (s) { return __uri(String(s), false, true); };
  g.decodeURIComponent = g.decodeURI = function (s) { return __uri(String(s), true, false); };
  g.escape = g.encodeURIComponent; g.unescape = g.decodeURIComponent;
})(this);

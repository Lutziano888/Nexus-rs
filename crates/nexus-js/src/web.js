// Web platform pieces that pages probe for: event classes, DOMRect, hashing, streams, dialog/popover, canvas and media
// stand-ins. Where a feature is really absent (video, WebGL) the stand-in says so the way browsers without it do.
(function (g) {
  var doc = g.document, P = Object.getPrototypeOf(doc), noop = function () {};
  function def(o, n, v) { if (!(n in o)) Object.defineProperty(o, n, { value: v, writable: true, configurable: true, enumerable: false }); }

  // ---- event classes ----
  function sub(name, base, fields) {
    if (g[name]) return;
    var B = g[base] || g.Event;
    var C = function (type, init) { B.call(this, type, init); init = init || {}; for (var k in fields) this[k] = init[k] === undefined ? fields[k] : init[k]; };
    C.prototype = Object.create(B.prototype); C.prototype.constructor = C;
    Object.defineProperty(C, 'name', { value: name }); g[name] = C;
  }
  var mouse = { clientX: 0, clientY: 0, pageX: 0, pageY: 0, button: 0, buttons: 0, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  sub('PointerEvent', 'MouseEvent', { pointerId: 1, width: 1, height: 1, pressure: 0, pointerType: 'mouse', isPrimary: true });
  sub('WheelEvent', 'MouseEvent', { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 });
  sub('DragEvent', 'MouseEvent', { dataTransfer: null });
  sub('TouchEvent', 'UIEvent', { touches: [], targetTouches: [], changedTouches: [], ctrlKey: false, shiftKey: false, altKey: false, metaKey: false });
  sub('InputEvent', 'UIEvent', { data: null, inputType: '', isComposing: false });
  sub('CompositionEvent', 'UIEvent', { data: '' });
  sub('ClipboardEvent', 'Event', { clipboardData: null });
  sub('AnimationEvent', 'Event', { animationName: '', elapsedTime: 0, pseudoElement: '' });
  sub('TransitionEvent', 'Event', { propertyName: '', elapsedTime: 0, pseudoElement: '' });
  sub('MessageEvent', 'Event', { data: null, origin: '', lastEventId: '', source: null, ports: [] });
  sub('ErrorEvent', 'Event', { message: '', filename: '', lineno: 0, colno: 0, error: null });
  sub('PromiseRejectionEvent', 'Event', { promise: null, reason: undefined });
  sub('HashChangeEvent', 'Event', { oldURL: '', newURL: '' });
  sub('PageTransitionEvent', 'Event', { persisted: false });
  sub('StorageEvent', 'Event', { key: null, oldValue: null, newValue: null, url: '', storageArea: null });
  sub('ProgressEvent', 'Event', { lengthComputable: false, loaded: 0, total: 0 });
  sub('SubmitEvent', 'Event', { submitter: null });
  sub('ToggleEvent', 'Event', { oldState: '', newState: '' });
  sub('BeforeUnloadEvent', 'Event', { returnValue: '' });

  // ---- geometry ----
  if (!g.DOMRect) {
    var R = function (x, y, w, h) { this.x = +x || 0; this.y = +y || 0; this.width = +w || 0; this.height = +h || 0; };
    ['top', 'left', 'right', 'bottom'].forEach(function (k) {
      Object.defineProperty(R.prototype, k, { get: function () {
        var x = this.x, y = this.y, w = this.width, h = this.height;
        return k === 'left' ? Math.min(x, x + w) : k === 'right' ? Math.max(x, x + w) : k === 'top' ? Math.min(y, y + h) : Math.max(y, y + h); }, configurable: true });
    });
    R.prototype.toJSON = function () { return { x: this.x, y: this.y, width: this.width, height: this.height, top: this.top, right: this.right, bottom: this.bottom, left: this.left }; };
    R.fromRect = function (o) { o = o || {}; return new R(o.x, o.y, o.width, o.height); };
    g.DOMRect = R; g.DOMRectReadOnly = R;
    g.DOMPoint = g.DOMPointReadOnly = function (x, y, z, w) { this.x = +x || 0; this.y = +y || 0; this.z = +z || 0; this.w = w === undefined ? 1 : +w; };
  }

  // ---- context flags ----
  if (!('isSecureContext' in g)) g.isSecureContext = /^(https|file):$/.test(g.location ? g.location.protocol : 'https:');
  if (!('crossOriginIsolated' in g)) g.crossOriginIsolated = false;
  if (!('origin' in g)) Object.defineProperty(g, 'origin', { get: function () { return g.location ? g.location.origin : 'null'; }, configurable: true });
  if (!g.scheduler) g.scheduler = {
    postTask: function (fn, o) { return new Promise(function (res, rej) { setTimeout(function () { try { res(fn()); } catch (e) { rej(e); } }, (o && o.delay) || 0); }); },
    yield: function () { return new Promise(function (r) { setTimeout(r, 0); }); }
  };
  if (!g.trustedTypes) g.trustedTypes = {
    createPolicy: function (name, rules) { rules = rules || {}; var id = function (s) { return s; };
      return { name: name, createHTML: rules.createHTML || id, createScript: rules.createScript || id, createScriptURL: rules.createScriptURL || id }; },
    isHTML: function () { return false; }, isScript: function () { return false; }, isScriptURL: function () { return false; },
    getAttributeType: function () { return null; }, emptyHTML: '', emptyScript: ''
  };

  // ---- hashing: crypto.subtle.digest / HMAC ----
  function bytesOf(d) {
    if (typeof d === 'string') d = new TextEncoder().encode(d);
    if (d instanceof ArrayBuffer) return new Uint8Array(d);
    if (ArrayBuffer.isView(d)) return new Uint8Array(d.buffer, d.byteOffset, d.byteLength);
    throw new TypeError('data must be a BufferSource');
  }
  function sha1(m) {
    var l = m.length, n = ((l + 8) >> 6) + 1, w = new Array(n * 16).fill(0), i, j;
    for (i = 0; i < l; i++) w[i >> 2] |= m[i] << (24 - (i % 4) * 8);
    w[l >> 2] |= 0x80 << (24 - (l % 4) * 8); w[n * 16 - 1] = l * 8;
    var h0 = 0x67452301, h1 = 0xEFCDAB89, h2 = 0x98BADCFE, h3 = 0x10325476, h4 = 0xC3D2E1F0, x = new Array(80);
    var rol = function (v, s) { return (v << s) | (v >>> (32 - s)); };
    for (i = 0; i < w.length; i += 16) {
      for (j = 0; j < 80; j++) x[j] = j < 16 ? w[i + j] : rol(x[j - 3] ^ x[j - 8] ^ x[j - 14] ^ x[j - 16], 1);
      var a = h0, b = h1, c = h2, d = h3, e = h4;
      for (j = 0; j < 80; j++) {
        var f = j < 20 ? (b & c) | (~b & d) : j < 40 ? b ^ c ^ d : j < 60 ? (b & c) | (b & d) | (c & d) : b ^ c ^ d;
        var k = j < 20 ? 0x5A827999 : j < 40 ? 0x6ED9EBA1 : j < 60 ? 0x8F1BBCDC : 0xCA62C1D6;
        var t = (rol(a, 5) + f + e + k + x[j]) | 0; e = d; d = c; c = rol(b, 30); b = a; a = t;
      }
      h0 = (h0 + a) | 0; h1 = (h1 + b) | 0; h2 = (h2 + c) | 0; h3 = (h3 + d) | 0; h4 = (h4 + e) | 0;
    }
    var out = new Uint8Array(20), hs = [h0, h1, h2, h3, h4];
    for (i = 0; i < 5; i++) for (j = 0; j < 4; j++) out[i * 4 + j] = (hs[i] >>> (24 - j * 8)) & 255;
    return out;
  }
  var K256 = [0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
  function sha256(m) {
    var l = m.length, n = ((l + 8) >> 6) + 1, w = new Array(n * 16).fill(0), i, j;
    for (i = 0; i < l; i++) w[i >> 2] |= m[i] << (24 - (i % 4) * 8);
    w[l >> 2] |= 0x80 << (24 - (l % 4) * 8); w[n * 16 - 1] = l * 8;
    var H = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19], x = new Array(64);
    var ror = function (v, s) { return (v >>> s) | (v << (32 - s)); };
    for (i = 0; i < w.length; i += 16) {
      for (j = 0; j < 64; j++) {
        if (j < 16) x[j] = w[i + j]; else {
          var s0 = ror(x[j - 15], 7) ^ ror(x[j - 15], 18) ^ (x[j - 15] >>> 3), s1 = ror(x[j - 2], 17) ^ ror(x[j - 2], 19) ^ (x[j - 2] >>> 10);
          x[j] = (x[j - 16] + s0 + x[j - 7] + s1) | 0;
        }
      }
      var a = H[0], b = H[1], c = H[2], d = H[3], e = H[4], f = H[5], gg = H[6], h = H[7];
      for (j = 0; j < 64; j++) {
        var S1 = ror(e, 6) ^ ror(e, 11) ^ ror(e, 25), ch = (e & f) ^ (~e & gg), t1 = (h + S1 + ch + K256[j] + x[j]) | 0;
        var S0 = ror(a, 2) ^ ror(a, 13) ^ ror(a, 22), mj = (a & b) ^ (a & c) ^ (b & c), t2 = (S0 + mj) | 0;
        h = gg; gg = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
      }
      H[0] = (H[0] + a) | 0; H[1] = (H[1] + b) | 0; H[2] = (H[2] + c) | 0; H[3] = (H[3] + d) | 0; H[4] = (H[4] + e) | 0; H[5] = (H[5] + f) | 0; H[6] = (H[6] + gg) | 0; H[7] = (H[7] + h) | 0;
    }
    var out = new Uint8Array(32);
    for (i = 0; i < 8; i++) for (j = 0; j < 4; j++) out[i * 4 + j] = (H[i] >>> (24 - j * 8)) & 255;
    return out;
  }
  var K512 = null;
  function sha512(m, bits) {
    var M = (1n << 64n) - 1n;
    if (!K512) {
      K512 = []; var primes = [], p = 2;
      while (primes.length < 80) { var ok = true; for (var q = 2; q * q <= p; q++) if (p % q === 0) { ok = false; break; } if (ok) primes.push(p); p++; }
      var frac = function (root, pr) { // first 64 fractional bits of the root via integer root of pr * 2^(64*root)
        var shift = BigInt(64 * root), v = BigInt(pr) << shift, lo = 0n, hi = 1n << 80n;
        while (lo < hi) { var mid = (lo + hi + 1n) >> 1n; if (mid ** BigInt(root) <= v) lo = mid; else hi = mid - 1n; }
        return lo & M;
      };
      K512 = primes.map(function (pr) { return frac(3, pr); });
      K512.IV = (bits === 384 ? primes.slice(8, 16) : primes.slice(0, 8)).map(function (pr) { return frac(2, pr); });
      K512.IV384 = primes.slice(8, 16).map(function (pr) { return frac(2, pr); });
      K512.IV512 = primes.slice(0, 8).map(function (pr) { return frac(2, pr); });
    }
    var l = m.length, padLen = ((l + 17 + 127) >> 7) << 7, buf = new Uint8Array(padLen);
    buf.set(m); buf[l] = 0x80;
    var bitLen = BigInt(l) * 8n; for (var i = 0; i < 16; i++) buf[padLen - 1 - i] = Number((bitLen >> BigInt(8 * i)) & 255n);
    var H = (bits === 384 ? K512.IV384 : K512.IV512).slice();
    var rotr = function (v, s) { return ((v >> BigInt(s)) | (v << BigInt(64 - s))) & M; };
    for (var off = 0; off < padLen; off += 128) {
      var w = new Array(80);
      for (var t = 0; t < 16; t++) { var v = 0n; for (var b = 0; b < 8; b++) v = (v << 8n) | BigInt(buf[off + t * 8 + b]); w[t] = v; }
      for (t = 16; t < 80; t++) {
        var s0 = rotr(w[t - 15], 1) ^ rotr(w[t - 15], 8) ^ (w[t - 15] >> 7n), s1 = rotr(w[t - 2], 19) ^ rotr(w[t - 2], 61) ^ (w[t - 2] >> 6n);
        w[t] = (w[t - 16] + s0 + w[t - 7] + s1) & M;
      }
      var a = H[0], bb = H[1], c = H[2], d = H[3], e = H[4], f = H[5], gg = H[6], h = H[7];
      for (t = 0; t < 80; t++) {
        var S1 = rotr(e, 14) ^ rotr(e, 18) ^ rotr(e, 41), ch = (e & f) ^ ((~e & M) & gg), t1 = (h + S1 + ch + K512[t] + w[t]) & M;
        var S0 = rotr(a, 28) ^ rotr(a, 34) ^ rotr(a, 39), mj = (a & bb) ^ (a & c) ^ (bb & c), t2 = (S0 + mj) & M;
        h = gg; gg = f; f = e; e = (d + t1) & M; d = c; c = bb; bb = a; a = (t1 + t2) & M;
      }
      var add = [a, bb, c, d, e, f, gg, h]; for (t = 0; t < 8; t++) H[t] = (H[t] + add[t]) & M;
    }
    var out = new Uint8Array(64);
    for (i = 0; i < 8; i++) for (var k = 0; k < 8; k++) out[i * 8 + k] = Number((H[i] >> BigInt(56 - 8 * k)) & 255n);
    return bits === 384 ? out.slice(0, 48) : out;
  }
  var HASHES = { 'SHA-1': [sha1, 64], 'SHA-256': [sha256, 64], 'SHA-384': [function (m) { return sha512(m, 384); }, 128], 'SHA-512': [function (m) { return sha512(m, 512); }, 128] };
  function hashName(a) { var n = String(typeof a === 'string' ? a : a && a.name).toUpperCase(); if (!HASHES[n]) throw new g.DOMException('Unrecognized name.', 'NotSupportedError'); return n; }
  function hmac(hash, key, msg) {
    var H = HASHES[hash], bs = H[1];
    if (key.length > bs) key = H[0](key);
    var k = new Uint8Array(bs); k.set(key);
    var ip = new Uint8Array(bs + msg.length), op = new Uint8Array(bs + H[0](new Uint8Array(0)).length);
    for (var i = 0; i < bs; i++) { ip[i] = k[i] ^ 0x36; op[i] = k[i] ^ 0x5c; }
    ip.set(msg, bs); op.set(H[0](ip), bs);
    return H[0](op);
  }
  var subtle = g.crypto && g.crypto.subtle && g.crypto.subtle.digest ? g.crypto.subtle : (g.crypto.subtle = {});
  if (!subtle.digest) {
    var asBuf = function (u) { return u.buffer.slice(u.byteOffset, u.byteOffset + u.byteLength); };
    var wrap = function (fn) { return function () { var a = arguments; try { return Promise.resolve(fn.apply(null, a)); } catch (e) { return Promise.reject(e); } }; };
    subtle.digest = wrap(function (alg, data) { return asBuf(HASHES[hashName(alg)][0](bytesOf(data))); });
    subtle.importKey = wrap(function (fmt, data, alg, ext, usages) {
      if (fmt !== 'raw') throw new g.DOMException('Unsupported key format.', 'NotSupportedError');
      var name = String(alg.name || alg).toUpperCase();
      if (name !== 'HMAC') throw new g.DOMException('Unsupported algorithm.', 'NotSupportedError');
      return { type: 'secret', extractable: !!ext, algorithm: { name: 'HMAC', hash: { name: hashName(alg.hash) } }, usages: usages || [], __raw: new Uint8Array(bytesOf(data)) };
    });
    subtle.sign = wrap(function (alg, key, data) { return asBuf(hmac(key.algorithm.hash.name, key.__raw, bytesOf(data))); });
    subtle.verify = wrap(function (alg, key, sig, data) { var a = hmac(key.algorithm.hash.name, key.__raw, bytesOf(data)), b = bytesOf(sig); if (a.length !== b.length) return false; var d = 0; for (var i = 0; i < a.length; i++) d |= a[i] ^ b[i]; return d === 0; });
    ['encrypt', 'decrypt', 'generateKey', 'deriveKey', 'deriveBits', 'exportKey', 'wrapKey', 'unwrapKey'].forEach(function (n) {
      subtle[n] = function () { return Promise.reject(new g.DOMException('The operation is not supported.', 'NotSupportedError')); };
    });
  }

  // ---- streams ----
  if (!g.ReadableStream) {
    var RS = function (src) {
      var q = [], waiting = [], closed = false, err = null, self = this, ctl;
      src = src || {};
      ctl = {
        enqueue: function (v) { if (waiting.length) waiting.shift().resolve({ value: v, done: false }); else q.push(v); },
        close: function () { closed = true; while (waiting.length) waiting.shift().resolve({ value: undefined, done: true }); },
        error: function (e) { err = e; while (waiting.length) waiting.shift().reject(e); },
        get desiredSize() { return 1; }
      };
      var started = false, pulling = false;
      function pull() {
        if (!src.pull || pulling || closed || err) return; pulling = true; // without a pull source the data comes from enqueue()
        Promise.resolve(src.pull ? src.pull(ctl) : undefined).then(function () { pulling = false; if (waiting.length && !q.length && !closed) pull(); }, function (e) { pulling = false; ctl.error(e); });
      }
      var startP = Promise.resolve(src.start ? src.start(ctl) : undefined);
      this.locked = false;
      this.getReader = function () {
        self.locked = true;
        return {
          read: function () {
            return startP.then(function () {
              if (err) return Promise.reject(err);
              if (q.length) return { value: q.shift(), done: false };
              if (closed) return { value: undefined, done: true };
              return new Promise(function (resolve, reject) { waiting.push({ resolve: resolve, reject: reject }); pull(); });
            });
          },
          cancel: function (r) { closed = true; if (src.cancel) src.cancel(r); return Promise.resolve(); },
          releaseLock: function () { self.locked = false; },
          get closed() { return new Promise(noop); }
        };
      };
      this.cancel = function (r) { closed = true; if (src.cancel) src.cancel(r); return Promise.resolve(); };
      this.tee = function () { var r = self.getReader(), a = [], b = []; return [new RS({ pull: function (c) { return r.read().then(function (x) { if (x.done) c.close(); else c.enqueue(x.value); }); } }), new RS({})]; };
      this.pipeTo = function (dest) { var r = self.getReader(), w = dest.getWriter(); return (function loop() { return r.read().then(function (x) { if (x.done) return w.close(); return w.write(x.value).then(loop); }); })(); };
      this.pipeThrough = function (t) { self.pipeTo(t.writable); return t.readable; };
      if (typeof Symbol !== 'undefined' && Symbol.asyncIterator) this[Symbol.asyncIterator] = function () { var r = self.getReader(); return { next: function () { return r.read(); }, return: function () { return Promise.resolve({ done: true }); }, [Symbol.asyncIterator]: function () { return this; } }; };
    };
    g.ReadableStream = RS;
    g.WritableStream = function (sink) {
      sink = sink || {}; var closed = false, started = Promise.resolve(sink.start ? sink.start({}) : undefined);
      this.locked = false;
      this.getWriter = function () { return {
        write: function (c) { return started.then(function () { return sink.write ? sink.write(c, {}) : undefined; }); },
        close: function () { closed = true; return started.then(function () { return sink.close ? sink.close() : undefined; }); },
        abort: function (r) { return Promise.resolve(sink.abort ? sink.abort(r) : undefined); }, releaseLock: noop, get closed() { return new Promise(noop); }, get ready() { return Promise.resolve(); } }; };
    };
    g.TransformStream = function (t) {
      t = t || {}; var rc; var readable = new RS({ start: function (c) { rc = c; } });
      var ctl = { enqueue: function (v) { rc.enqueue(v); }, terminate: function () { rc.close(); }, error: function (e) { rc.error(e); } };
      this.readable = readable;
      this.writable = new g.WritableStream({ write: function (c) { return t.transform ? t.transform(c, ctl) : ctl.enqueue(c); }, close: function () { if (t.flush) t.flush(ctl); rc.close(); } });
    };
    g.TextEncoderStream = g.TextEncoderStream || function () { var e = new TextEncoder(); return new g.TransformStream({ transform: function (c, k) { k.enqueue(e.encode(c)); } }); };
    g.TextDecoderStream = g.TextDecoderStream || function () { var d = new TextDecoder(); return new g.TransformStream({ transform: function (c, k) { k.enqueue(d.decode(c, { stream: true })); } }); };
  }

  // ---- canvas / media stand-ins: pages that probe get working no-ops, nothing is drawn ----
  if (!g.ImageData) g.ImageData = function (a, b, c) { if (typeof a === 'number') { this.width = a; this.height = b; this.data = new Uint8ClampedArray(a * b * 4); } else { this.data = a; this.width = b; this.height = c || (a.length / 4 / b); } this.colorSpace = 'srgb'; };
  if (!g.Path2D) g.Path2D = function () {}; if (!g.Path2D.prototype.moveTo) ['moveTo', 'lineTo', 'bezierCurveTo', 'quadraticCurveTo', 'arc', 'arcTo', 'rect', 'roundRect', 'ellipse', 'closePath', 'addPath'].forEach(function (m) { g.Path2D.prototype[m] = noop; });
  function ctx2d(canvas) {
    var state = {}, stack = [];
    var methods = ['fillRect', 'strokeRect', 'clearRect', 'fillText', 'strokeText', 'beginPath', 'closePath', 'moveTo', 'lineTo', 'bezierCurveTo', 'quadraticCurveTo', 'arc', 'arcTo', 'ellipse', 'rect', 'roundRect', 'fill', 'stroke', 'clip', 'drawImage', 'putImageData', 'setTransform', 'resetTransform', 'transform', 'translate', 'rotate', 'scale', 'setLineDash', 'drawFocusIfNeeded'];
    var c = { canvas: canvas, fillStyle: '#000000', strokeStyle: '#000000', lineWidth: 1, lineCap: 'butt', lineJoin: 'miter', miterLimit: 10, font: '10px sans-serif', textAlign: 'start', textBaseline: 'alphabetic', globalAlpha: 1, globalCompositeOperation: 'source-over', shadowBlur: 0, shadowColor: 'rgba(0, 0, 0, 0)', shadowOffsetX: 0, shadowOffsetY: 0, imageSmoothingEnabled: true, direction: 'ltr', filter: 'none' };
    methods.forEach(function (m) { c[m] = noop; });
    c.save = function () { stack.push({ fillStyle: c.fillStyle, strokeStyle: c.strokeStyle, lineWidth: c.lineWidth, font: c.font, globalAlpha: c.globalAlpha }); };
    c.restore = function () { var s = stack.pop(); if (s) for (var k in s) c[k] = s[k]; };
    c.measureText = function (t) { var px = parseFloat(/(\d+(\.\d+)?)px/.exec(c.font) || [0, 10][1]) || 10; var w = String(t).length * px * 0.55; return { width: w, actualBoundingBoxLeft: 0, actualBoundingBoxRight: w, actualBoundingBoxAscent: px * 0.8, actualBoundingBoxDescent: px * 0.2, fontBoundingBoxAscent: px * 0.9, fontBoundingBoxDescent: px * 0.25 }; };
    c.getImageData = function (x, y, w, h) { return new g.ImageData(Math.max(1, w | 0), Math.max(1, h | 0)); };
    c.createImageData = function (w, h) { return new g.ImageData(w, h); };
    var grad = function () { return { addColorStop: noop }; };
    c.createLinearGradient = grad; c.createRadialGradient = grad; c.createConicGradient = grad;
    c.createPattern = function () { return {}; };
    c.getTransform = function () { return { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }; };
    c.getLineDash = function () { return []; }; c.isPointInPath = function () { return false; }; c.isPointInStroke = function () { return false; };
    return c;
  }
  def(P, 'getContext', function (type) {
    if (this.localName !== 'canvas') return undefined;
    if (String(type) === '2d') return this.__ctx2d || (Object.defineProperty(this, '__ctx2d', { value: ctx2d(this), configurable: true }), this.__ctx2d);
    return null; // WebGL, WebGPU, bitmaprenderer: not available
  });
  def(P, 'toDataURL', function () { return 'data:,'; });
  def(P, 'toBlob', function (cb) { setTimeout(function () { cb(null); }, 0); });
  if (!g.OffscreenCanvas) g.OffscreenCanvas = function (w, h) { this.width = w; this.height = h; this.getContext = function (t) { return String(t) === '2d' ? ctx2d(this) : null; }; this.convertToBlob = function () { return Promise.reject(new g.DOMException('not supported', 'NotSupportedError')); }; };

  var mediaProps = { paused: true, ended: false, muted: false, loop: false, autoplay: false, controls: false, volume: 1, currentTime: 0, duration: NaN, readyState: 0, networkState: 3, playbackRate: 1, defaultPlaybackRate: 1, seeking: false, error: null, buffered: { length: 0 }, played: { length: 0 }, seekable: { length: 0 }, videoWidth: 0, videoHeight: 0 };
  ['video', 'audio'].forEach(function () {});
  function isMedia(o) { return o && o.nodeType === 1 && (o.localName === 'video' || o.localName === 'audio'); }
  Object.keys(mediaProps).forEach(function (k) {
    if (k in P) return;
    Object.defineProperty(P, k, { get: function () { return isMedia(this) ? (('__m_' + k) in this ? this['__m_' + k] : mediaProps[k]) : undefined; }, set: function (v) { if (isMedia(this)) Object.defineProperty(this, '__m_' + k, { value: v, writable: true, configurable: true }); }, configurable: true });
  });
  def(P, 'play', function () { return isMedia(this) ? Promise.reject(new g.DOMException('The element has no supported sources.', 'NotSupportedError')) : undefined; });
  def(P, 'pause', noop); def(P, 'load', noop);
  def(P, 'canPlayType', function () { return ''; });
  def(P, 'captureStream', function () { throw new g.DOMException('not supported', 'NotSupportedError'); });
  if (!g.Audio) g.Audio = function (src) { var a = doc.createElement('audio'); if (src) a.setAttribute('src', src); return a; };
  ['HTMLMediaElement', 'HTMLAudioElement'].forEach(function (n) { if (!g[n]) { var C = function () { throw new TypeError('Illegal constructor'); }; Object.defineProperty(C, Symbol.hasInstance, { value: function (o) { return isMedia(o); } }); g[n] = C; } });
  if (!g.MediaSource) { /* absent on purpose: sites then fall back to plain sources */ }
  if (!g.MediaSession) g.MediaSession = function () {};
  if (g.navigator && !('mediaSession' in g.navigator)) g.navigator.mediaSession = { metadata: null, playbackState: 'none', setActionHandler: noop, setPositionState: noop };

  // ---- dialog, popover, forms, misc element methods ----
  function is(o, tag) { return o && o.nodeType === 1 && o.localName === tag; }
  [['HTMLDialogElement', 'dialog'], ['HTMLSlotElement', 'slot'], ['HTMLMediaElement2', 'video']].forEach(function (p) {
    if (g[p[0]]) return; var C = function () { throw new TypeError('Illegal constructor'); };
    Object.defineProperty(C, Symbol.hasInstance, { value: function (o) { return is(o, p[1]); } }); g[p[0]] = C;
    // ShadyDOM patches the slot methods (__shady_assignedNodes, ...) onto HTMLSlotElement.prototype when that exists; our elements all share P, so it must be P.
    if (p[1] === 'slot') C.prototype = P;
  });
  def(P, 'showModal', function () { if (is(this, 'dialog')) this.setAttribute('open', ''); });
  def(P, 'show', function () { if (is(this, 'dialog')) this.setAttribute('open', ''); });
  def(P, 'close', function (rv) { if (is(this, 'dialog')) { this.removeAttribute('open'); if (rv !== undefined) this.returnValue = rv; this.dispatchEvent(new g.Event('close')); } });
  if (!('returnValue' in P)) Object.defineProperty(P, 'returnValue', { get: function () { return this.__rv || ''; }, set: function (v) { Object.defineProperty(this, '__rv', { value: String(v), configurable: true, writable: true }); }, configurable: true });
  def(P, 'showPopover', function () { this.setAttribute('data-popover-open', ''); this.dispatchEvent(new g.ToggleEvent('toggle', { oldState: 'closed', newState: 'open' })); });
  def(P, 'hidePopover', function () { this.removeAttribute('data-popover-open'); this.dispatchEvent(new g.ToggleEvent('toggle', { oldState: 'open', newState: 'closed' })); });
  def(P, 'togglePopover', function () { if (this.hasAttribute('data-popover-open')) this.hidePopover(); else this.showPopover(); return this.hasAttribute('data-popover-open'); });
  def(P, 'checkVisibility', function () { var r = this.getBoundingClientRect(); return !(r.width === 0 && r.height === 0 && r.top === 0 && r.left === 0) || this.localName === 'body' || this.localName === 'html'; });
  def(P, 'hasPointerCapture', function () { return false; });
  def(P, 'requestSubmit', function (sub) {
    var e = new g.SubmitEvent('submit', { bubbles: true, cancelable: true, submitter: sub || null });
    if (this.dispatchEvent(e) && this.submit) this.submit();
  });
  if (!doc.createNodeIterator && doc.createTreeWalker) def(doc, 'createNodeIterator', function (root, what, filter) {
    var w = doc.createTreeWalker(root, what === undefined ? 0xFFFFFFFF : what, filter || null);
    return { root: root, whatToShow: what, filter: filter || null, nextNode: function () { return w.nextNode(); }, previousNode: function () { return w.previousNode ? w.previousNode() : null; }, detach: noop };
  });
})(globalThis);

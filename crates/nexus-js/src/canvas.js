// `<canvas>` and what draws on it (HTML §4.12.5), for V8. The attributes of a context live here; what is drawn goes to
// the engine as a list of numbers (`op` in nexus-paint's canvas.rs), all at once at the end of the script or before
// somebody looks at the pixels.
(function (g) {
  'use strict';
  const { NP, hide, prop, methods, tag, typeProto, task, localUrl, send, dispatch, ET, fontsHost } = g.__std, resolve = g.__std.absUrl; delete g.__std;
  const absUrl = (u) => { try { return resolve(u); } catch (e) { return ''; } };
  const ask = g.__canvas; delete g.__canvas;
  fontsHost.ask = (font, text) => { const r = ask('fonts', 0, null, null, font === undefined ? [] : [font, text]); return !!r && r[0] === 1; };
  const DOMException = g.DOMException, DOMMatrix = g.DOMMatrix, PI2 = Math.PI * 2, finite = Number.isFinite;
  const fail = (name, text) => new DOMException(text, name);
  const F1 = new Float64Array(8);
  const nums = (...v) => { F1.set(v); return F1.subarray(0, v.length); };
  // `ask` without an engine that answers (tests of the scripts alone): no context at all.
  const GCO = 'source-over source-in source-out source-atop destination-over destination-in destination-out destination-atop lighter copy xor multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity'.split(' ');
  const CAPS = ['butt', 'round', 'square'], JOINS = ['miter', 'round', 'bevel'], ALIGN = ['start', 'end', 'center', 'left', 'right'], BASE = ['top', 'hanging', 'middle', 'alphabetic', 'ideographic', 'bottom'];

  // ---- values ----
  const colors = new Map();
  // A CSS color as [0xRRGGBBAA, the text the attribute gives back]; null if it is none.
  const color = (v, el) => {
    v = String(v); let c = colors.get(v);
    if (c === undefined) {
      if (/^\s*currentcolor\s*$/i.test(v)) return color(el && el.isConnected ? g.getComputedStyle(el).color : '#000');
      const r = ask('color', 0, null, null, [v]); c = null;
      if (r) {
        const n = r[0], a = n & 255, h = (x) => (x < 16 ? '0' : '') + x.toString(16), R = n >>> 24, G = n >>> 16 & 255, B = n >>> 8 & 255;
        let f = Math.round(a / 2.55) / 100; if (Math.round(f * 255) !== a) f = Math.round(a / 0.255) / 1000;
        c = [n, a === 255 ? `#${h(R)}${h(G)}${h(B)}` : `rgba(${R}, ${G}, ${B}, ${f})`];
      }
      if (colors.size > 2000) colors.clear();
      colors.set(v, c);
    }
    return c;
  };
  const fonts = new Map();
  const font = (v, el) => {
    v = String(v); let f = fonts.get(v);
    if (f === undefined) {
      const rel = /[\d.](em|ex|ch|rem|%|lh)|larger|smaller/i.test(v);
      f = ask('font', 0, null, nums(rel && el && el.isConnected ? parseFloat(g.getComputedStyle(el).fontSize) || 10 : 10), [v]) || null;
      if (!rel) { if (fonts.size > 500) fonts.clear(); fonts.set(v, f); }
    }
    return f;
  };
  const mul = (m, a, b, c, d, e, f) => [m[0] * a + m[2] * b, m[1] * a + m[3] * b, m[0] * c + m[2] * d, m[1] * c + m[3] * d, m[0] * e + m[2] * f + m[4], m[1] * e + m[3] * f + m[5]];
  const matrixOf = (o) => { if (o === undefined || o === null) return [1, 0, 0, 1, 0, 0]; const v = (a, b, d) => { const x = o[a] !== undefined ? o[a] : o[b]; return x === undefined ? d : +x; }; return [v('a', 'm11', 1), v('b', 'm12', 0), v('c', 'm21', 0), v('d', 'm22', 1), v('e', 'm41', 0), v('f', 'm42', 0)]; };

  // ---- the list of operations ----
  // D: { f: numbers, n: how many, t: texts } and, for a context, its number and state.
  const room = (D, k) => {
    if (D.n + k > D.f.length) { const f = new Float64Array(Math.max(D.f.length * 2, D.n + k + 16)); f.set(D.f.subarray(0, D.n)); D.f = f; }
    if (D.n === 0 && D.id) { if (!waiting.size) Promise.resolve().then(flushAll); waiting.add(D); }
    return D.f;
  };
  const waiting = new Set();
  const put = (D, ...v) => { const k = v.length, f = room(D, k); let n = D.n; for (let i = 0; i < k; i++) f[n++] = v[i]; D.n = n; };
  const put2 = (D, o, x, y) => { const f = room(D, 3); let n = D.n; f[n++] = o; f[n++] = x; f[n++] = y; D.n = n; };
  const flush = (D) => {
    if (!D.n) return;
    const n = D.n, t = D.t; D.n = 0; D.t = []; waiting.delete(D);
    ask('run', D.id, null, D.f.subarray(0, n), t);
    if (D.f.length > 65536) D.f = new Float64Array(1024);
  };
  const flushAll = () => { for (const D of [...waiting]) flush(D); };

  // What the engine holds for objects of the scripts goes when they do.
  const held = []; let sweepAt = 64;
  const hold = (o, what, id) => {
    held.push([new WeakRef(o), what, id]);
    if (held.length < sweepAt) return;
    let k = 0; for (const h of held) if (h[0].deref()) held[k++] = h; else ask(h[1], h[2]);
    held.length = k; sweepAt = Math.max(64, k * 2);
  };

  // ---- paths ----
  const Paths = {
    closePath() { put(this._, 25); },
    moveTo(x, y) { if (arguments.length < 2) few('moveTo', 2, arguments); x = +x; y = +y; if (finite(x) && finite(y)) put2(this._, 21, x, y); },
    lineTo(x, y) { if (arguments.length < 2) few('lineTo', 2, arguments); x = +x; y = +y; if (finite(x) && finite(y)) put2(this._, 22, x, y); },
    quadraticCurveTo(a, b, x, y) { if (arguments.length < 4) few('quadraticCurveTo', 4, arguments); if (all(a = +a, b = +b, x = +x, y = +y)) put(this._, 23, a, b, x, y); },
    bezierCurveTo(a, b, c, d, x, y) { if (arguments.length < 6) few('bezierCurveTo', 6, arguments); if (all(a = +a, b = +b, c = +c, d = +d) && all(x = +x, y = +y)) put(this._, 24, a, b, c, d, x, y); },
    arcTo(a, b, c, d, r) { if (arguments.length < 5) few('arcTo', 5, arguments); if (!all(a = +a, b = +b, c = +c, d = +d) || !finite(r = +r)) return; if (r < 0) throw fail('IndexSizeError', `Failed to execute 'arcTo' on '${this._.what}': The radius provided (${r}) is negative.`); put(this._, 27, a, b, c, d, r); },
    rect(x, y, w, h) { if (arguments.length < 4) few('rect', 4, arguments); if (all(x = +x, y = +y, w = +w, h = +h)) put(this._, 28, x, y, w, h); },
    arc(x, y, r, from, to, back) {
      if (arguments.length < 5) few('arc', 5, arguments);
      if (!all(x = +x, y = +y, r = +r, from = +from) || !finite(to = +to)) return;
      if (r < 0) throw fail('IndexSizeError', `Failed to execute 'arc' on '${this._.what}': The radius provided (${r}) is negative.`);
      put(this._, 26, x, y, r, r, 0, from, to, back ? 1 : 0);
    },
    ellipse(x, y, rx, ry, turn, from, to, back) {
      if (arguments.length < 7) few('ellipse', 7, arguments);
      if (!all(x = +x, y = +y, rx = +rx, ry = +ry) || !all(turn = +turn, from = +from, to = +to)) return;
      if (rx < 0 || ry < 0) throw fail('IndexSizeError', `Failed to execute 'ellipse' on '${this._.what}': The ${rx < 0 ? 'major' : 'minor'}-axis radius provided (${rx < 0 ? rx : ry}) is negative.`);
      put(this._, 26, x, y, rx, ry, turn, from, to, back ? 1 : 0);
    },
    roundRect(x, y, w, h, radii) {
      if (arguments.length < 4) few('roundRect', 4, arguments);
      if (!all(x = +x, y = +y, w = +w, h = +h)) return;
      let r = radii === undefined ? [0] : typeof radii === 'object' && radii !== null && typeof radii[Symbol.iterator] === 'function' ? [...radii] : [radii];
      if (r.length < 1 || r.length > 4) throw new RangeError(`Failed to execute 'roundRect' on '${this._.what}': ${r.length} radii provided. Between one and four radii are necessary.`);
      r = r.map((v) => typeof v === 'object' && v !== null ? [v.x === undefined ? 0 : +v.x, v.y === undefined ? 0 : +v.y] : [+v, +v]);
      if (r.some(([a, b]) => !finite(a) || !finite(b))) return;
      for (const [a, b] of r) if (a < 0 || b < 0) throw new RangeError(`Failed to execute 'roundRect' on '${this._.what}': Radius value ${a < 0 ? a : b} is negative.`);
      let [tl, tr, br, bl] = r.length === 1 ? [r[0], r[0], r[0], r[0]] : r.length === 2 ? [r[0], r[1], r[0], r[1]] : r.length === 3 ? [r[0], r[1], r[2], r[1]] : r;
      if (w < 0) { x += w; w = -w; [tl, tr, br, bl] = [tr, tl, bl, br]; }
      if (h < 0) { y += h; h = -h; [tl, tr, br, bl] = [bl, br, tr, tl]; }
      const k = Math.min(1, w / (tl[0] + tr[0]) || 1, w / (bl[0] + br[0]) || 1, h / (tl[1] + bl[1]) || 1, h / (tr[1] + br[1]) || 1);
      [tl, tr, br, bl] = [tl, tr, br, bl].map(([a, b]) => [a * k, b * k]);
      const D = this._, q = Math.PI / 2, corner = (cx, cy, c, from) => { if (c[0] > 0 && c[1] > 0) put(D, 26, cx, cy, c[0], c[1], 0, from, from + q, 0); };
      put(D, 21, x + tl[0], y); put(D, 22, x + w - tr[0], y); corner(x + w - tr[0], y + tr[1], tr, -q); put(D, 22, x + w, y + h - br[1]); corner(x + w - br[0], y + h - br[1], br, 0);
      put(D, 22, x + bl[0], y + h); corner(x + bl[0], y + h - bl[1], bl, q); put(D, 22, x, y + tl[1]); corner(x + tl[0], y + tl[1], tl, Math.PI); put(D, 25, 21, x, y);
    },
  };
  const all = (a, b, c, d) => finite(a) && finite(b) && (c === undefined || finite(c)) && (d === undefined || finite(d));
  const few = (name, n, a) => { throw new TypeError(`Failed to execute '${name}' on 'CanvasRenderingContext2D': ${n} arguments required, but only ${a.length} present.`); };

  // The path of an SVG `d` attribute; what follows a mistake is left out.
  const svgPath = (p, d) => {
    let i = 0, x = 0, y = 0, sx = 0, sy = 0, last = '', cx = 0, cy = 0, first = true;
    const re = /[\s,]*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)/y;
    const num = () => { re.lastIndex = i; const m = re.exec(d); if (!m) return NaN; i = re.lastIndex; return +m[1]; };
    const flag = () => { const m = /[\s,]*([01])/y; m.lastIndex = i; const r = m.exec(d); if (!r) return NaN; i = m.lastIndex; return +r[1]; };
    const more = () => { re.lastIndex = i; return re.test(d); };
    while (i < d.length) {
      const m = /[\s,]*([a-zA-Z])/y; m.lastIndex = i; const r = m.exec(d); if (!r) return; i = m.lastIndex;
      let c = r[1], up = c.toUpperCase(); const rel = c !== up;
      if (first && up !== 'M') return; first = false;
      if (up === 'Z') { p.closePath(); x = sx; y = sy; last = 'Z'; continue; }
      let any = false;
      do {
        const ox = rel ? x : 0, oy = rel ? y : 0;
        if (up === 'M' || up === 'L') { const a = num() + ox, b = num() + oy; if (b !== b) return; if (up === 'M' && !any) { p.moveTo(a, b); sx = a; sy = b; } else p.lineTo(a, b); x = a; y = b; }
        else if (up === 'H') { const a = num() + ox; if (a !== a) return; p.lineTo(a, y); x = a; }
        else if (up === 'V') { const b = num() + oy; if (b !== b) return; p.lineTo(x, b); y = b; }
        else if (up === 'C' || up === 'S') {
          let a = x, b = y; if (up === 'C') { a = num() + ox; b = num() + oy; } else if (last === 'C' || last === 'S') { a = 2 * x - cx; b = 2 * y - cy; }
          const c2 = num() + ox, d2 = num() + oy, e = num() + ox, f = num() + oy; if (f !== f) return; p.bezierCurveTo(a, b, c2, d2, e, f); cx = c2; cy = d2; x = e; y = f;
        } else if (up === 'Q' || up === 'T') {
          let a = x, b = y; if (up === 'Q') { a = num() + ox; b = num() + oy; } else if (last === 'Q' || last === 'T') { a = 2 * x - cx; b = 2 * y - cy; }
          const e = num() + ox, f = num() + oy; if (f !== f) return; p.quadraticCurveTo(a, b, e, f); cx = a; cy = b; x = e; y = f;
        } else if (up === 'A') {
          let rx = Math.abs(num()), ry = Math.abs(num()); const t = num() * Math.PI / 180, big = flag(), sweep = flag(), e = num() + ox, f = num() + oy; if (f !== f) return;
          if (!rx || !ry) p.lineTo(e, f);
          else if (e !== x || f !== y) {
            const C = Math.cos(t), S = Math.sin(t), dx = (x - e) / 2, dy = (y - f) / 2, x1 = C * dx + S * dy, y1 = -S * dx + C * dy, l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
            if (l > 1) { rx *= Math.sqrt(l); ry *= Math.sqrt(l); }
            const q = rx * rx * y1 * y1 + ry * ry * x1 * x1, k = (big === sweep ? -1 : 1) * Math.sqrt(Math.max(0, (rx * rx * ry * ry - q) / q)), a1 = k * rx * y1 / ry, b1 = -k * ry * x1 / rx;
            const mx = C * a1 - S * b1 + (x + e) / 2, my = S * a1 + C * b1 + (y + f) / 2, from = Math.atan2((y1 - b1) / ry, (x1 - a1) / rx), to = Math.atan2((-y1 - b1) / ry, (-x1 - a1) / rx);
            p.ellipse(mx, my, rx, ry, t, from, to, !sweep);
          }
          x = e; y = f;
        } else return;
        any = true; last = up;
      } while (more());
    }
  };
  class Path2D {
    constructor(v) {
      hide(this, '_', { f: new Float64Array(32), n: 0, what: 'Path2D' });
      if (v instanceof Path2D) copy(this._, v._); else if (v !== undefined) svgPath(this, String(v));
    }
    addPath(p, m) {
      if (!(p instanceof Path2D)) throw new TypeError("Failed to execute 'addPath' on 'Path2D': parameter 1 is not of type 'Path2D'.");
      const src = p === this ? { f: p._.f.slice(0, p._.n), n: p._.n } : p._, t = matrixOf(m); if (!t.every(finite)) return;
      put(this._, 31, ...t); copy(this._, src); put(this._, 32);
    }
  }
  methods(Path2D.prototype, Paths); tag(Path2D, 'Path2D');
  const copy = (D, s) => { const f = room(D, s.n); f.set(s.f.subarray(0, s.n), D.n); D.n += s.n; };

  // ---- gradients and patterns ----
  class CanvasGradient {
    constructor(key, kind, at) { if (key !== KEY) throw new TypeError("Failed to construct 'CanvasGradient': Illegal constructor"); hide(this, '_', { kind, at, stops: [], v: 1 }); }
    addColorStop(offset, c) {
      offset = +offset; if (!finite(offset)) throw new TypeError("Failed to execute 'addColorStop' on 'CanvasGradient': The provided double value is non-finite.");
      if (offset < 0 || offset > 1) throw fail('IndexSizeError', `Failed to execute 'addColorStop' on 'CanvasGradient': The provided value (${offset}) is outside the range (0.0, 1.0).`);
      const v = color(c); if (!v) throw fail('SyntaxError', `Failed to execute 'addColorStop' on 'CanvasGradient': The value provided ('${c}') could not be parsed as a color.`);
      this._.stops.push(offset, v[0]); this._.v++;
    }
  }
  class CanvasPattern {
    constructor(key, pic, repeat) { if (key !== KEY) throw new TypeError("Failed to construct 'CanvasPattern': Illegal constructor"); hide(this, '_', { pic, repeat, m: [1, 0, 0, 1, 0, 0], v: 1 }); }
    setTransform(m) { const t = matrixOf(m); if (t.every(finite)) { this._.m = t; this._.v++; } }
  }
  const KEY = {}; tag(CanvasGradient, 'CanvasGradient'); tag(CanvasPattern, 'CanvasPattern');

  // ---- what can be drawn ----
  // A picture the engine holds: its number and size.
  const picture = (r) => { if (!r) return null; const p = { id: r[0], w: r[1], h: r[2] }; hold(p, 'drop', p.id); return p; };
  const bytesPicture = (bytes, clean, url) => bytes.length ? picture(ask('image', 0, null, nums(clean ? 1 : 0), [url || `bytes:${++count}`], bytes)) : null;
  let count = 0;
  const imageSource = (el) => {
    const src = el.currentSrc || (el.getAttribute('src') ? absUrl(el.getAttribute('src')) : '');
    if (!src || !el.complete) return null;
    if (el.__imgOk === false) throw fail('InvalidStateError', "The HTMLImageElement provided is in the 'broken' state.");
    if (el.__pic && el.__pic[0] === src) return el.__pic[1];
    const local = src.startsWith('blob:') ? localUrl(src) : null, p = src.startsWith('blob:') ? local && bytesPicture(local.bytes, true, src) : picture(ask('image', 0, null, null, [src]));
    hide(el, '__pic', [src, p]); return p;
  };
  // Of `v`: what to draw from as { id, w, h }, or null while there is nothing. A canvas has its number below 0.
  const source = (v, D) => {
    if (v instanceof ImageBitmap) { if (!v._) throw fail('InvalidStateError', 'The image source is detached.'); return v._; }
    const isEl = v && v.nodeType === 1, name = isEl ? v.localName : '';
    if (name === 'canvas' || v instanceof OffscreenCanvas) {
      if (!v.width || !v.height) throw fail('InvalidStateError', `The image argument is a canvas element with a width or height of 0.`);
      const c = v.__cv; if (!c || !c.id) return null;
      flush(c);
      return c === D ? picture(ask('picture', c.id)) : { id: -c.id, w: v.width, h: v.height };
    }
    if (name === 'img') return imageSource(v);
    if (name === 'video' || name === 'image') return null;
    throw new TypeError("The provided value is not of type '(CSSImageValue or HTMLCanvasElement or HTMLImageElement or HTMLVideoElement or ImageBitmap or OffscreenCanvas or SVGImageElement or VideoFrame)'.");
  };

  class ImageBitmap {
    constructor(key, p) { if (key !== KEY) throw new TypeError("Failed to construct 'ImageBitmap': Illegal constructor"); hide(this, '_', p); }
    get width() { return this._ ? this._.w : 0; }
    get height() { return this._ ? this._.h : 0; }
    close() { this._ = null; }
  }
  tag(ImageBitmap, 'ImageBitmap');
  class ImageData {
    constructor(a, b, c, o) {
      const own = typeof a === 'object' && a !== null; let w = own ? b : a, h = own ? c : b, data = a;
      w = Math.trunc(+w) >>> 0; if (!w) throw fail('IndexSizeError', "Failed to construct 'ImageData': The source width is zero or not a number.");
      if (own) {
        if (!(a instanceof Uint8ClampedArray)) throw new TypeError("Failed to construct 'ImageData': parameter 1 is not of type 'Uint8ClampedArray'.");
        if (!a.length || a.length % 4) throw fail('InvalidStateError', "Failed to construct 'ImageData': The input data length is not a multiple of 4.");
        const rows = a.length / 4 / w; if (rows % 1) throw fail('IndexSizeError', "Failed to construct 'ImageData': The input data length is not a multiple of (4 * width).");
        if (h !== undefined && (h >>> 0) !== rows) throw fail('IndexSizeError', "Failed to construct 'ImageData': The input data length is not equal to (4 * width * height)."); h = rows;
      } else { h = Math.trunc(+h) >>> 0; if (!h) throw fail('IndexSizeError', "Failed to construct 'ImageData': The source height is zero or not a number."); data = new Uint8ClampedArray(w * h * 4); }
      prop(this, 'width', () => w); prop(this, 'height', () => h); prop(this, 'data', () => data); prop(this, 'colorSpace', () => o && o.colorSpace || 'srgb');
    }
  }
  tag(ImageData, 'ImageData');

  // ---- the context ----
  const fresh = () => ({ m: [1, 0, 0, 1, 0, 0], globalAlpha: 1, globalCompositeOperation: 'source-over', fill: '#000000', stroke: '#000000', fillV: 0, strokeV: 0, lineWidth: 1, lineCap: 'butt', lineJoin: 'miter', miterLimit: 10, dash: [], lineDashOffset: 0, shadowColor: 'rgba(0, 0, 0, 0)', shadowRGBA: 0, shadowBlur: 0, shadowOffsetX: 0, shadowOffsetY: 0, imageSmoothingEnabled: true, imageSmoothingQuality: 'low', font: '10px sans-serif', textAlign: 'start', textBaseline: 'alphabetic', direction: 'inherit', letterSpacing: '0px', wordSpacing: '0px', fontKerning: 'auto', fontStretch: 'normal', fontVariantCaps: 'normal', textRendering: 'auto', textSent: false });
  // `this` of the methods: anything else than a context is a mistake.
  const on = (c) => { const D = c && c._; if (!D || !D.st) throw new TypeError('Illegal invocation'); return D; };
  const matrix = (D, m) => { D.st.m = m; put(D, 3, m[0], m[1], m[2], m[3], m[4], m[5]); };
  // A gradient (or pattern) can change after it was chosen: it is sent when something is drawn with it.
  const style = (D, k) => {
    const st = D.st, v = st[k]; if (typeof v === 'string') return true;
    const s = v._; if (st[k + 'V'] === s.v) return true;
    st[k + 'V'] = s.v; const t = k === 'fill' ? 0 : 1;
    if (s.at) put(D, 14, t, s.kind, ...s.at, s.stops.length / 2, ...s.stops); else put(D, 15, t, s.pic.id, s.repeat, ...s.m);
    return true;
  };
  const rtl = (D) => D.st.direction === 'rtl' || (D.st.direction === 'inherit' && !!D.el && D.el.isConnected === true && g.getComputedStyle(D.el).direction === 'rtl');
  const textState = (D) => { const st = D.st; if (st.textSent) return; st.textSent = true; put(D, 16, D.t.push(st.font) - 1, ALIGN.indexOf(st.textAlign), BASE.indexOf(st.textBaseline), rtl(D) ? 1 : 0, parseFloat(st.letterSpacing), parseFloat(st.wordSpacing)); };
  const clean = (t) => String(t).replace(/[\t\n\v\f\r]/g, ' ');
  const withPath = (D, a, f) => {
    const own = a[0] instanceof Path2D; if (!own && typeof a[0] === 'object' && a[0] !== null) throw new TypeError("parameter 1 is not of type 'Path2D'.");
    const rest = own ? a.slice(1) : a; if (own) { put(D, 29); copy(D, a[0]._); }
    try { return f(rest); } finally { if (own) put(D, 30); }
  };
  const ruleOf = (r) => { if (r !== undefined && r !== 'nonzero' && r !== 'evenodd') throw new TypeError(`The provided value '${r}' is not a valid enum value of type CanvasFillRule.`); return r === 'evenodd' ? 1 : 0; };
  const taint = (D, what) => { flush(D); if (ask('tainted', D.id)[0]) throw fail('SecurityError', what); };
  const text = (o, name) => function (t, x, y, max) {
    if (arguments.length < 3) few(name, 3, arguments);
    const D = on(this); x = +x; y = +y; const limited = arguments.length > 3 && max !== undefined; max = limited ? +max : -1;
    if (!all(x, y, max) || (limited && max <= 0)) return;
    t = clean(t); if (!t) return;
    textState(D); style(D, o === 46 ? 'fill' : 'stroke'); put(D, o, D.t.push(t) - 1, x, y, max);
  };
  class TextMetrics { constructor(key, D, t) { if (key !== KEY) throw new TypeError("Failed to construct 'TextMetrics': Illegal constructor"); const st = D.st; hide(this, '_', { q: [st.font, t], l: parseFloat(st.letterSpacing), s: parseFloat(st.wordSpacing), a: st.textAlign, b: st.textBaseline, r: rtl(D), m: null, all: false }); } get width() { return measured(this, false)[0]; } }
  const measured = (M, ink) => { const d = M._; if (!d.m || (ink && !d.all)) { d.m = ask('measure', 0, null, nums(d.l, d.s, ink ? 1 : 0), d.q) || new Array(9).fill(0); d.all = ink; } return d.m; };
  tag(TextMetrics, 'TextMetrics');
  // How far the text starts left of its anchor, and its baseline is below it.
  const shiftX = (M) => { const { a, r } = M._, w = measured(M, true)[0]; return a === 'center' ? w / 2 : a === 'right' || (a === 'end' && !r) || (a === 'start' && r) ? w : 0; };
  const shiftY = (M) => { const m = measured(M, true); switch (M._.b) { case 'top': return m[7]; case 'hanging': return m[5] * 0.8; case 'middle': return (m[7] - m[8]) / 2; case 'ideographic': return -m[6]; case 'bottom': return -m[8]; default: return 0; } };
  for (const [k, f] of Object.entries({
    actualBoundingBoxLeft: (M, m) => shiftX(M) - m[1], actualBoundingBoxRight: (M, m) => m[3] - shiftX(M), actualBoundingBoxAscent: (M, m) => -m[2] - shiftY(M), actualBoundingBoxDescent: (M, m) => m[4] + shiftY(M),
    fontBoundingBoxAscent: (M, m) => m[5] - shiftY(M), fontBoundingBoxDescent: (M, m) => m[6] + shiftY(M), emHeightAscent: (M, m) => m[7] - shiftY(M), emHeightDescent: (M, m) => m[8] + shiftY(M),
    hangingBaseline: (M, m) => m[5] * 0.8 - shiftY(M), alphabeticBaseline: (M) => -shiftY(M) || 0, ideographicBaseline: (M, m) => -m[6] - shiftY(M),
  })) prop(TextMetrics.prototype, k, function () { return f(this, measured(this, true)); });

  const Drawing = {
    save() { const D = on(this); D.stack.push({ ...D.st }); put(D, 1); },
    restore() { const D = on(this), st = D.stack.pop(); if (st) { D.st = st; put(D, 2); } },
    reset() { const D = on(this); reset(D); },
    isContextLost() { return false; },
    getContextAttributes() { const D = on(this); return { alpha: !D.opaque, colorSpace: 'srgb', desynchronized: false, willReadFrequently: false }; },
    scale(x, y) { x = +x; y = +y; const D = on(this); if (all(x, y)) matrix(D, mul(D.st.m, x, 0, 0, y, 0, 0)); },
    rotate(a) { a = +a; const D = on(this); if (finite(a)) { const c = Math.cos(a), s = Math.sin(a); matrix(D, mul(D.st.m, c, s, -s, c, 0, 0)); } },
    translate(x, y) { x = +x; y = +y; const D = on(this); if (all(x, y)) matrix(D, mul(D.st.m, 1, 0, 0, 1, x, y)); },
    transform(a, b, c, d, e, f) { const t = [+a, +b, +c, +d, +e, +f], D = on(this); if (t.every(finite)) matrix(D, mul(D.st.m, ...t)); },
    setTransform(a, b, c, d, e, f) { const t = arguments.length < 2 ? matrixOf(a) : [+a, +b, +c, +d, +e, +f], D = on(this); if (t.every(finite)) matrix(D, t); },
    resetTransform() { matrix(on(this), [1, 0, 0, 1, 0, 0]); },
    getTransform() { return new DOMMatrix(on(this).st.m); },
    beginPath() { put(on(this), 20); },
    fill(...a) { const D = on(this); if (!a.length) { style(D, 'fill'); put(D, 40, 0); return; } withPath(D, a, ([r]) => { const e = ruleOf(r); style(D, 'fill'); put(D, 40, e); }); },
    stroke(...a) { const D = on(this); if (!a.length) { style(D, 'stroke'); put(D, 41); return; } withPath(D, a, () => { style(D, 'stroke'); put(D, 41); }); },
    clip(...a) { const D = on(this); withPath(D, a, ([r]) => put(D, 42, ruleOf(r))); },
    isPointInPath(...a) { const D = on(this); return withPath(D, a, ([x, y, r]) => { x = +x; y = +y; const e = ruleOf(r); if (!all(x, y)) return false; flush(D); return !!ask('hit', D.id, null, nums(x, y, e, 0))[0]; }); },
    isPointInStroke(...a) { const D = on(this); return withPath(D, a, ([x, y]) => { x = +x; y = +y; if (!all(x, y)) return false; flush(D); return !!ask('hit', D.id, null, nums(x, y, 0, 1))[0]; }); },
    clearRect(x, y, w, h) { if (arguments.length < 4) few('clearRect', 4, arguments); const D = on(this); if (all(x = +x, y = +y, w = +w, h = +h)) put(D, 43, x, y, w, h); },
    fillRect(x, y, w, h) { if (arguments.length < 4) few('fillRect', 4, arguments); const D = on(this); if (all(x = +x, y = +y, w = +w, h = +h) && w && h) { style(D, 'fill'); put(D, 44, x, y, w, h); } },
    strokeRect(x, y, w, h) { if (arguments.length < 4) few('strokeRect', 4, arguments); const D = on(this); if (all(x = +x, y = +y, w = +w, h = +h) && (w || h)) { style(D, 'stroke'); put(D, 45, x, y, w, h); } },
    fillText: text(46, 'fillText'), strokeText: text(47, 'strokeText'),
    measureText(t) { if (!arguments.length) few('measureText', 1, arguments); return new TextMetrics(KEY, on(this), clean(t)); },
    setLineDash(list) {
      const D = on(this); let l = [...list].map(Number); if (l.some((v) => !finite(v) || v < 0)) return; if (l.length % 2) l = l.concat(l);
      D.st.dash = l; dash(D);
    },
    getLineDash() { return on(this).st.dash.slice(); },
    createLinearGradient(a, b, c, d) { if (arguments.length < 4) few('createLinearGradient', 4, arguments); return gradient('createLinearGradient', 0, [+a, +b, +c, +d, 0, 0]); },
    createRadialGradient(a, b, r, c, d, s) {
      if (arguments.length < 6) few('createRadialGradient', 6, arguments);
      const at = [+a, +b, +r, +c, +d, +s]; if (at[2] < 0 || at[5] < 0) throw fail('IndexSizeError', `Failed to execute 'createRadialGradient' on 'CanvasRenderingContext2D': The ${at[2] < 0 ? 'r0' : 'r1'} provided is less than 0.`);
      return gradient('createRadialGradient', 1, at);
    },
    createConicGradient(a, x, y) { if (arguments.length < 3) few('createConicGradient', 3, arguments); return gradient('createConicGradient', 2, [+x, +y, +a, 0, 0, 0]); },
    createPattern(img, repeat) {
      if (arguments.length < 2) few('createPattern', 2, arguments);
      const D = on(this), k = { repeat: 3, 'repeat-x': 1, 'repeat-y': 2, 'no-repeat': 0, '': 3 }[repeat === null ? '' : String(repeat)];
      if (k === undefined) throw fail('SyntaxError', `Failed to execute 'createPattern' on 'CanvasRenderingContext2D': The provided type ('${repeat}') is not one of 'repeat', 'no-repeat', 'repeat-x', or 'repeat-y'.`);
      let p = source(img, D); if (p && p.id < 0) p = picture(ask('picture', -p.id));
      return p ? new CanvasPattern(KEY, p, k) : null;
    },
    drawImage(img, ...a) {
      const D = on(this); if (![2, 4, 8].includes(a.length)) throw new TypeError(`Failed to execute 'drawImage' on 'CanvasRenderingContext2D': ${a.length < 2 ? `3 arguments required, but only ${arguments.length} present.` : 'Valid arities are: [3, 5, 9].'}`);
      const s = source(img, D); a = a.map(Number); if (!s || !a.every(finite)) return;
      if (a.length === 2) a = [0, 0, s.w, s.h, a[0], a[1], s.w, s.h]; else if (a.length === 4) a = [0, 0, s.w, s.h, ...a];
      if (!a[2] || !a[3] || !a[6] || !a[7]) return;
      put(D, 48, s.id, ...a);
      // The other canvas is drawn as it is now; a copy of this one is needed only for this.
      if (s.id < 0 || img === D.el) flush(D);
    },
    createImageData(w, h) { if (w instanceof ImageData) return new ImageData(w.width, w.height); if (arguments.length < 2) few('createImageData', 2, arguments); w = Math.trunc(Math.abs(+w)); h = Math.trunc(Math.abs(+h)); if (!w || !h) throw fail('IndexSizeError', `Failed to execute 'createImageData' on 'CanvasRenderingContext2D': The source ${w ? 'height' : 'width'} is zero or not a number.`); return new ImageData(w, h); },
    getImageData(x, y, w, h) {
      if (arguments.length < 4) few('getImageData', 4, arguments);
      const D = on(this); [x, y, w, h] = [x, y, w, h].map((v) => Math.trunc(+v) || 0);
      if (!w || !h) throw fail('IndexSizeError', `Failed to execute 'getImageData' on 'CanvasRenderingContext2D': The source ${w ? 'height' : 'width'} is 0.`);
      if (w < 0) { x += w; w = -w; } if (h < 0) { y += h; h = -h; }
      if (w * h > 5e8) throw new RangeError("Failed to execute 'getImageData' on 'CanvasRenderingContext2D': Out of memory at ImageData creation.");
      taint(D, "Failed to execute 'getImageData' on 'CanvasRenderingContext2D': The canvas has been tainted by cross-origin data.");
      return new ImageData(new Uint8ClampedArray(ask('read', D.id, null, nums(x, y, w, h))), w, h);
    },
    putImageData(d, x, y, dx, dy, dw, dh) {
      if (!(d instanceof ImageData)) throw new TypeError("Failed to execute 'putImageData' on 'CanvasRenderingContext2D': parameter 1 is not of type 'ImageData'.");
      const D = on(this); x = Math.trunc(+x) || 0; y = Math.trunc(+y) || 0;
      if (arguments.length < 7) { dx = dy = 0; dw = d.width; dh = d.height; } else { [dx, dy, dw, dh] = [dx, dy, dw, dh].map((v) => Math.trunc(+v) || 0); if (dw < 0) { dx += dw; dw = -dw; } if (dh < 0) { dy += dh; dh = -dh; } }
      flush(D); ask('write', D.id, null, nums(d.width, x, y, dx, dy, dw, dh), null, d.data);
    },
    drawFocusIfNeeded() {},
  };
  const gradient = (name, kind, at) => { if (!at.every(finite)) throw new TypeError(`Failed to execute '${name}' on 'CanvasRenderingContext2D': The provided double value is non-finite.`); return new CanvasGradient(KEY, kind, at); };
  const dash = (D) => put(D, 10, D.st.lineDashOffset, D.st.dash.length, ...D.st.dash);
  const shadow = (D) => put(D, 11, D.st.shadowRGBA, D.st.shadowBlur, D.st.shadowOffsetX, D.st.shadowOffsetY);

  const contextClass = (name) => {
    const C = { [name]: function (key) { if (key !== KEY) throw new TypeError(`Failed to construct '${name}': Illegal constructor`); } }[name], P = C.prototype;
    methods(P, Paths); methods(P, Drawing); tag(C, name);
    prop(P, 'canvas', function () { return on(this).el; });
    for (const [k, what] of [['fillStyle', 'fill'], ['strokeStyle', 'stroke']]) prop(P, k, function () { return on(this).st[what]; }, function (v) {
      const D = on(this), st = D.st;
      if (v instanceof CanvasGradient || v instanceof CanvasPattern) { if (st[what] !== v) { st[what] = v; st[what + 'V'] = 0; } return; }
      const c = color(v, D.el); if (!c || st[what] === c[1]) return; st[what] = c[1]; put(D, 13, what === 'fill' ? 0 : 1, c[0]);
    });
    const attr = (k, take, sent) => prop(P, k, function () { return on(this).st[k]; }, function (v) { const D = on(this), st = D.st; v = take(v, D); if (v === undefined || st[k] === v) return; st[k] = v; if (sent) sent(D, v); });
    const oneOf = (list) => (v) => { v = String(v); return list.includes(v) ? v : undefined; }, number = (ok) => (v) => { v = +v; return finite(v) && ok(v) ? v : undefined; }, unsent = (D) => { D.st.textSent = false; };
    attr('globalAlpha', number((v) => v >= 0 && v <= 1), (D, v) => put(D, 4, v)); attr('globalCompositeOperation', oneOf(GCO), (D, v) => put(D, 5, GCO.indexOf(v)));
    attr('lineWidth', number((v) => v > 0), (D, v) => put(D, 6, v)); attr('lineCap', oneOf(CAPS), (D, v) => put(D, 7, CAPS.indexOf(v))); attr('lineJoin', oneOf(JOINS), (D, v) => put(D, 8, JOINS.indexOf(v))); attr('miterLimit', number((v) => v > 0), (D, v) => put(D, 9, v)); attr('lineDashOffset', number(() => true), dash);
    attr('shadowColor', (v, D) => { const c = color(v, D.el); if (!c) return undefined; D.st.shadowRGBA = c[0]; return c[1]; }, shadow); attr('shadowBlur', number((v) => v >= 0), shadow); attr('shadowOffsetX', number(() => true), shadow); attr('shadowOffsetY', number(() => true), shadow);
    attr('imageSmoothingEnabled', Boolean, (D, v) => put(D, 12, v ? 1 : 0)); attr('imageSmoothingQuality', oneOf(['low', 'medium', 'high']));
    attr('font', (v, D) => font(v, D.el) || undefined, unsent); attr('textAlign', oneOf(ALIGN), unsent); attr('textBaseline', oneOf(BASE), unsent); attr('direction', oneOf(['ltr', 'rtl', 'inherit']), unsent);
    const len = (v) => { const m = /^\s*([+-]?(?:\d+\.?\d*|\.\d+))px\s*$/i.exec(v); return m ? `${+m[1]}px` : undefined; }; attr('letterSpacing', len, unsent); attr('wordSpacing', len, unsent);
    attr('fontKerning', oneOf(['auto', 'normal', 'none'])); attr('fontStretch', oneOf(['ultra-condensed', 'extra-condensed', 'condensed', 'semi-condensed', 'normal', 'semi-expanded', 'expanded', 'extra-expanded', 'ultra-expanded'])); attr('fontVariantCaps', oneOf(['normal', 'small-caps', 'all-small-caps', 'petite-caps', 'all-petite-caps', 'unicase', 'titling-caps'])); attr('textRendering', oneOf(['auto', 'optimizeSpeed', 'optimizeLegibility', 'geometricPrecision']));
    hide(g, name, C); return C;
  };
  const CanvasRenderingContext2D = contextClass('CanvasRenderingContext2D'), OffscreenCanvasRenderingContext2D = contextClass('OffscreenCanvasRenderingContext2D');
  const Bitmapped = function ImageBitmapRenderingContext(key) { if (key !== KEY) throw new TypeError("Failed to construct 'ImageBitmapRenderingContext': Illegal constructor"); }; tag(Bitmapped, 'ImageBitmapRenderingContext');
  prop(Bitmapped.prototype, 'canvas', function () { return this._.el; });
  methods(Bitmapped.prototype, { transferFromImageBitmap(b) {
    const D = this._; if (b === null) return reset(D);
    if (!(b instanceof ImageBitmap)) throw new TypeError("Failed to execute 'transferFromImageBitmap' on 'ImageBitmapRenderingContext': parameter 1 is not of type 'ImageBitmap'.");
    const p = b._; if (!p) throw fail('InvalidStateError', 'The input ImageBitmap has been detached'); b._ = null;
    ask('reset', D.id, null, nums(p.w, p.h)); put(D, 48, p.id, 0, 0, p.w, p.h, 0, 0, p.w, p.h); flush(D);
  } });

  // ---- the elements ----
  const reset = (D) => { waiting.delete(D); D.n = 0; D.t = []; D.st = fresh(); D.stack = []; if (D.id) ask('reset', D.id, null, nums(D.el.width, D.el.height)); };
  const getContext = (el, node, C, type, o) => {
    type = String(type); const D = el.__cv;
    if (D) return D.type === type ? D.ctx : null;
    if (type !== '2d' && type !== 'bitmaprenderer') return null;
    const opaque = !!(o && o.alpha === false), r = ask('new', 0, node, nums(el.width, el.height, opaque ? 1 : 0)); if (!r) return null;
    const ctx = Object.create((type === '2d' ? C : Bitmapped).prototype), d = { id: r[0], f: new Float64Array(256), n: 0, t: [], el, type, ctx, opaque, st: fresh(), stack: [], what: 'CanvasRenderingContext2D' };
    hide(ctx, '_', d); hide(el, '__cv', d); if (!node) hold(ctx, 'forget', d.id); return ctx;
  };
  // The file of the pixels: its type and bytes, or null without pixels.
  const encoded = (el, type, q, what) => {
    if (!el.width || !el.height) return null;
    let D = el.__cv; if (!D) { const c = new OffscreenCanvas(el.width, el.height); c.getContext('2d'); D = c.__cv; if (!D) return null; }
    taint(D, `Failed to execute '${what}': Tainted canvases may not be exported.`);
    type = String(type).toLowerCase() === 'image/jpeg' ? 'image/jpeg' : 'image/png'; q = typeof q === 'number' && q >= 0 && q <= 1 ? q : 0.92;
    const b = ask('encode', D.id, null, nums(q), [type]); return b ? { type, bytes: new Uint8Array(b) } : null;
  };
  const CP = typeProto('canvas');
  const resized = (el, n) => { n = String(n).toLowerCase(); if (el.__cv && (n === 'width' || n === 'height')) reset(el.__cv); };
  methods(CP, {
    getContext(type, o) { return getContext(this, this, CanvasRenderingContext2D, type, o); },
    toDataURL(type, q) { const f = encoded(this, type, q, "toDataURL' on 'HTMLCanvasElement"); if (!f) return 'data:,'; let s = ''; for (let i = 0; i < f.bytes.length; i += 8192) s += String.fromCharCode.apply(null, f.bytes.subarray(i, i + 8192)); return `data:${f.type};base64,${g.btoa(s)}`; },
    toBlob(f, type, q) { if (typeof f !== 'function') throw new TypeError("Failed to execute 'toBlob' on 'HTMLCanvasElement': parameter 1 is not of type 'Function'."); const e = encoded(this, type, q, "toBlob' on 'HTMLCanvasElement"); task(() => f(e ? new g.Blob([e.bytes], { type: e.type }) : null)); },
    setAttribute(n, v) { NP.setAttribute.call(this, n, v); resized(this, n); },
    removeAttribute(n) { NP.removeAttribute.call(this, n); resized(this, n); },
  });
  class OffscreenCanvas extends ET {
    constructor(w, h) { super(); if (arguments.length < 2) throw new TypeError(`Failed to construct 'OffscreenCanvas': 2 arguments required, but only ${arguments.length} present.`); hide(this, '_w', w >>> 0); hide(this, '_h', h >>> 0); }
    get width() { return this._w; } set width(v) { this._w = v >>> 0; resized(this, 'width'); }
    get height() { return this._h; } set height(v) { this._h = v >>> 0; resized(this, 'height'); }
    getContext(type, o) { return getContext(this, null, OffscreenCanvasRenderingContext2D, type, o); }
    convertToBlob(o) { try { const e = encoded(this, o && o.type, o && o.quality, "convertToBlob' on 'OffscreenCanvas"); return e ? Promise.resolve(new g.Blob([e.bytes], { type: e.type })) : Promise.reject(fail('IndexSizeError', "Failed to execute 'convertToBlob' on 'OffscreenCanvas': The size of the OffscreenCanvas is zero.")); } catch (e) { return Promise.reject(e); } }
    transferToImageBitmap() { const D = this.__cv; if (!D) throw fail('InvalidStateError', "Failed to execute 'transferToImageBitmap' on 'OffscreenCanvas': Cannot transfer an ImageBitmap from an OffscreenCanvas with no context"); flush(D); const p = picture(ask('picture', D.id)); put(D, 1, 3, 1, 0, 0, 1, 0, 0, 43, 0, 0, this._w, this._h, 2); return new ImageBitmap(KEY, p); }
  }
  tag(OffscreenCanvas, 'OffscreenCanvas');
  Object.entries({ Path2D, CanvasGradient, CanvasPattern, TextMetrics, ImageData, ImageBitmap, ImageBitmapRenderingContext: Bitmapped, OffscreenCanvas }).forEach(([k, C]) => hide(g, k, C));

  hide(g, 'createImageBitmap', function createImageBitmap(src, ...a) {
    return new Promise((ok, no) => task(() => {
      try {
        const o = a.length && typeof a[a.length - 1] === 'object' && a[a.length - 1] !== null ? a.pop() : {}; let p;
        if (src instanceof g.Blob) { p = bytesPicture(src._u, true); if (!p) throw fail('InvalidStateError', 'The source image could not be decoded.'); }
        else if (src instanceof ImageData) p = picture(ask('bitmap', 0, null, nums(src.width, src.height), null, src.data));
        else { p = source(src); if (!p) throw fail('InvalidStateError', 'The source image could not be decoded.'); if (p.id < 0) p = picture(ask('picture', -p.id)); }
        let [x, y, w, h] = a.length >= 4 ? a.map((v) => Math.trunc(+v) || 0) : [0, 0, p.w, p.h];
        if (!w || !h) throw new RangeError(`Failed to execute 'createImageBitmap' on 'Window': The crop rect ${w ? 'height' : 'width'} is 0.`);
        const W = Math.abs(w), H = Math.abs(h), rw = o.resizeWidth, rh = o.resizeHeight, tw = rw || (rh ? Math.ceil(W * rh / H) : W), th = rh || (rw ? Math.ceil(H * rw / W) : H), flip = o.imageOrientation === 'flipY';
        if (x || y || w !== p.w || h !== p.h || tw !== p.w || th !== p.h || flip) {
          const c = new OffscreenCanvas(tw, th), t = c.getContext('2d'), kx = tw / W, ky = th / H; if (o.resizeQuality === 'pixelated') t.imageSmoothingEnabled = false;
          if (flip) t.setTransform(1, 0, 0, -1, 0, th);
          t.drawImage(new ImageBitmap(KEY, p), -(w < 0 ? x + w : x) * kx, -(h < 0 ? y + h : y) * ky, p.w * kx, p.h * ky); flush(c.__cv); p = picture(ask('picture', c.__cv.id));
        }
        ok(new ImageBitmap(KEY, p));
      } catch (e) { no(e); }
    }));
  });

  // ---- pictures scripts wait for ----
  // `src` of an `<img>` that is not in the document: the engine fetches it like the others and tells when it is there.
  // With `crossorigin` it must be allowed to be read, so it is fetched here. False: nobody does.
  hide(g, '__imgLoad', (el) => {
    const src = absUrl(el.getAttribute('src') || ''), done = (p) => { hide(el, '__pic', [src, p]); if (absUrl(el.getAttribute('src') || '') === src) { el.__imgSrc = el.getAttribute('src'); el.__imgOk = !!p; dispatch(el, new g.Event(p ? 'load' : 'error')); } };
    if (/^https?:/.test(src) && el.hasAttribute('crossorigin') && new g.URL(src).origin !== g.origin) {
      const credentials = el.getAttribute('crossorigin') === 'use-credentials' ? 'include' : 'same-origin';
      send('GET', src, {}, null, (r) => done(r && r.status >= 200 && r.status < 300 ? bytesPicture(r.bin ? Uint8Array.from(r.text, (c) => c.charCodeAt(0)) : new g.TextEncoder().encode(r.text), true, src) : null), 'auto', { mode: 'cors', credentials });
      return true;
    }
    if (el.isConnected && /^lazy$/i.test(el.getAttribute('loading') || '')) return true;
    const r = ask('load', 0, el, null, [src]); if (!r) return false;
    if (!r[0]) done(null);
    return true;
  });
  // The size of the picture itself, once it is there; undefined if the engine does not know it.
  hide(g, '__imgSize', (el) => { const src = el.getAttribute('src') || ''; const r = ask('natural', 0, el, null, [src ? absUrl(src) : '']); if (r) return r; return el.__pic && el.__pic[1] ? [el.__pic[1].w, el.__pic[1].h] : undefined; });
  hide(g, '__blobUrl', (u, bytes, type) => { if (!bytes || !type || /^image\//.test(type)) ask('blob', 0, null, null, [u], bytes || new Uint8Array(0)); });
})(globalThis);

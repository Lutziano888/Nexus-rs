(function (g) {
  var pending = {}, next = 1;
  function Headers(init) {
    this._m = {};
    var self = this;
    if (init) {
      if (init instanceof Headers) init.forEach(function (v, k) { self.set(k, v); });
      else if (Array.isArray(init)) init.forEach(function (p) { self.append(p[0], p[1]); });
      else Object.keys(init).forEach(function (k) { self.set(k, init[k]); });
    }
  }
  Headers.prototype.get = function (k) { var v = this._m[String(k).toLowerCase()]; return v === undefined ? null : v; };
  Headers.prototype.has = function (k) { return String(k).toLowerCase() in this._m; };
  Headers.prototype.set = function (k, v) { this._m[String(k).toLowerCase()] = String(v); };
  Headers.prototype.append = function (k, v) { k = String(k).toLowerCase(); this._m[k] = k in this._m ? this._m[k] + ', ' + v : String(v); };
  Headers.prototype.delete = function (k) { delete this._m[String(k).toLowerCase()]; };
  Headers.prototype.forEach = function (f) { for (var k in this._m) f(this._m[k], k, this); };
  function sortedKeys(h) { return Object.keys(h._m).sort(); }
  Headers.prototype.keys = function () { return sortedKeys(this)[Symbol.iterator](); };
  Headers.prototype.values = function () { var m = this._m; return sortedKeys(this).map(function (k) { return m[k]; })[Symbol.iterator](); };
  Headers.prototype.entries = function () { var m = this._m; return sortedKeys(this).map(function (k) { return [k, m[k]]; })[Symbol.iterator](); };
  Headers.prototype[Symbol.iterator] = Headers.prototype.entries;
  g.Headers = Headers;

  function originOf(u) { var m = /^(https?:\/\/[^\/?#]+)/i.exec(u); return m ? m[1].toLowerCase() : ''; }
  function corsOk(abs, r) {
    var here = String((g.location && g.location.origin) || '').toLowerCase(), there = originOf(abs);
    if (!there || there === here || here === 'null' && false) return true;
    var a = r.headers['access-control-allow-origin'];
    return a === '*' || (a !== undefined && a.toLowerCase() === here);
  }
  function send(method, url, headers, body, done, noCors) {
    var id = next++, text = '';
    for (var k in headers) text += k + ':' + headers[k] + '\n';
    var abs = __netSend(id, method, String(url), text, body === null || body === undefined ? '' : String(body));
    if (!abs) { setTimeout(function () { done(false); }, 0); return; }
    pending[id] = { done: done, abs: abs, noCors: !!noCors };
  }
  g.__netDone = function (id, ok, status, url, hdrs, body) {
    var p = pending[id];
    if (!p) return;
    delete pending[id];
    if (!ok) return p.done(false);
    var h = {};
    String(hdrs).split('\n').forEach(function (l) {
      var i = l.indexOf(':');
      if (i > 0) h[l.slice(0, i).trim().toLowerCase()] = l.slice(i + 1).trim();
    });
    var r = { status: status, url: url, headers: h, body: body };
    p.done(p.noCors || corsOk(p.abs, r), r);
  };

  function Response(body, init) {
    init = init || {};
    this._body = body === null || body === undefined ? '' : String(body);
    this.status = init.status === undefined ? 200 : init.status;
    this.ok = this.status >= 200 && this.status < 300;
    this.statusText = init.statusText || '';
    this.headers = new Headers(init.headers);
    this.url = init.url || '';
    this.redirected = false;
    this.type = 'basic';
    this.bodyUsed = false;
  }
  Response.prototype.text = function () { var b = this._body; return Promise.resolve(b); };
  Response.prototype.json = function () { var b = this._body; return Promise.resolve().then(function () { return JSON.parse(b); }); };
  Response.prototype.clone = function () { return new Response(this._body, this); };
  g.Response = Response;
  if (!g.AbortController) g.AbortController = function () { this.signal = { aborted: false, addEventListener: function () {}, removeEventListener: function () {} }; this.abort = function () { this.signal.aborted = true; }; };

  // Scripts that the page inserts (`<script src>`) are fetched like a browser does it: no CORS check.
  g.__loadScriptText = function (url, done) {
    send('GET', url, {}, null, function (ok, r) { done(ok && r.status < 400, r && r.body); }, true);
  };

  g.fetch = function (input, init) {
    init = init || {};
    var isReq = input && typeof input === 'object';
    var url = isReq ? (input.url || String(input)) : String(input);
    var method = String(init.method || (isReq && input.method) || 'GET').toUpperCase();
    var hs = new Headers(init.headers || (isReq && input.headers));
    var body = init.body !== undefined ? init.body : (isReq && input.body !== undefined ? input.body : null);
    return new Promise(function (resolve, reject) {
      send(method, url, hs._m, method === 'GET' || method === 'HEAD' ? null : body, function (ok, r) {
        if (!ok) return reject(new TypeError('Failed to fetch'));
        resolve(new Response(r.body, { status: r.status, headers: r.headers, url: r.url }));
      });
    });
  };

  function XHR() {
    this.readyState = 0; this.status = 0; this.statusText = ''; this.responseText = ''; this.response = ''; this.responseType = '';
    this.responseURL = ''; this.timeout = 0; this.withCredentials = false;
    this._h = {}; this._rh = {}; this._l = {};
  }
  XHR.UNSENT = 0; XHR.OPENED = 1; XHR.HEADERS_RECEIVED = 2; XHR.LOADING = 3; XHR.DONE = 4;
  var P = XHR.prototype;
  P._fire = function (type) {
    var e = { type: type, target: this, currentTarget: this }, f = this['on' + type];
    if (typeof f === 'function') f.call(this, e);
    (this._l[type] || []).slice().forEach(function (h) { h.call(this, e); }, this);
  };
  P.addEventListener = function (t, f) { (this._l[t] = this._l[t] || []).push(f); };
  P.removeEventListener = function (t, f) { this._l[t] = (this._l[t] || []).filter(function (x) { return x !== f; }); };
  P.open = function (m, u) { this._m = String(m).toUpperCase(); this._u = u; this.readyState = 1; this._fire('readystatechange'); };
  P.setRequestHeader = function (k, v) { this._h[k] = v; };
  P.getResponseHeader = function (k) { var v = this._rh[String(k).toLowerCase()]; return v === undefined ? null : v; };
  P.getAllResponseHeaders = function () { var s = ''; for (var k in this._rh) s += k + ': ' + this._rh[k] + '\r\n'; return s; };
  P.overrideMimeType = P.abort = function () {};
  P.send = function (body) {
    var self = this;
    send(this._m, this._u, this._h, this._m === 'GET' || this._m === 'HEAD' ? null : body, function (ok, r) {
      self.readyState = 4;
      if (!ok) { self.status = 0; self._fire('readystatechange'); self._fire('error'); self._fire('loadend'); return; }
      self.status = r.status; self.statusText = ''; self.responseURL = r.url; self._rh = r.headers; self.responseText = r.body;
      var out = r.body;
      if (self.responseType === 'json') { try { out = JSON.parse(r.body); } catch (e) { out = null; } }
      self.response = out;
      self._fire('readystatechange'); self._fire('load'); self._fire('loadend');
    });
  };
  g.XMLHttpRequest = XHR;
})(globalThis);

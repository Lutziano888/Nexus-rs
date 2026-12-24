// See scriptlets.rs. The first functions are used by those that the rules name.

// A rule's pattern: `/…/flags` is a regular expression, anything else a part of the text; empty fits all.
function patternOf(text) {
  text = String(text === undefined ? '' : text).trim();
  if (text === '' || text === '*') return function () { return true; };
  var m = /^\/(.+)\/([a-z]*)$/.exec(text);
  if (!m) return function (s) { return String(s).indexOf(text) !== -1; };
  var re = new RegExp(m[1], m[2].replace('g', ''));
  return function (s) { return re.test(String(s)); };
}

// Takes what the path `parts` (from `at` on) names out of `data`; without `cut` it only looks whether it is there.
// `[]` and `*` stand for all items; `[-]` and `{-}` for those that have the rest of the path, and they go as a whole.
function takeOut(data, parts, at, cut) {
  if (data === null || typeof data !== 'object') return false;
  var part = parts[at], last = at === parts.length - 1, found = false, i, keys;
  if (part === '[-]' || part === '{-}') {
    keys = Object.keys(data);
    for (i = keys.length - 1; i >= 0; i--) {
      if (!takeOut(data[keys[i]], parts, at + 1, false)) continue;
      found = true;
      if (!cut) return true;
      if (Array.isArray(data)) data.splice(Number(keys[i]), 1); else delete data[keys[i]];
    }
    return found;
  }
  if (part === '[]' || part === '*' || part === '{}') {
    if (part === '[]' && !Array.isArray(data)) return false;
    keys = Object.keys(data);
    for (i = 0; i < keys.length; i++) {
      if (last) { found = true; if (cut) delete data[keys[i]]; }
      else if (takeOut(data[keys[i]], parts, at + 1, cut)) found = true;
      if (found && !cut) return true;
    }
    return found;
  }
  if (!Object.prototype.hasOwnProperty.call(data, part)) return false;
  if (!last) return takeOut(data[part], parts, at + 1, cut);
  if (cut) delete data[part];
  return true;
}

// A function that takes the paths out of data that has all of the needed ones; true if there was something to take.
function pruner(paths, needed) {
  var list = function (text) { return String(text || '').split(/\s+/).filter(Boolean).map(function (p) { return p.split('.'); }); };
  paths = list(paths); needed = list(needed);
  return function (data) {
    if (data === null || typeof data !== 'object') return false;
    if (!needed.every(function (p) { return takeOut(data, p, 0, false); })) return false;
    var found = false;
    paths.forEach(function (p) { if (takeOut(data, p, 0, true)) found = true; });
    return found;
  };
}

// What stands after `propsToMatch` in the arguments of a rule: which requests it is about.
function requestsOf(args) {
  var tests = [];
  for (var i = 0; i + 1 < args.length; i += 2) {
    if (args[i] !== 'propsToMatch') continue;
    String(args[i + 1]).split(/\s+/).filter(Boolean).forEach(function (t) {
      var m = /^(url|method):(.*)$/.exec(t);
      tests.push([m ? m[1] : 'url', patternOf(m ? m[2] : t)]);
    });
  }
  return function (request) { return tests.every(function (t) { return t[1](request[t[0]]); }); };
}

// Has `make` look at each value that `owner[name]` gets, also if `name` is a path whose first parts are not there yet.
function onPath(path, trap) {
  var parts = String(path).split('.');
  (function step(owner, at) {
    var name = parts[at];
    if (at === parts.length - 1) return trap(owner, name);
    var value = owner[name];
    if (value !== null && (typeof value === 'object' || typeof value === 'function')) return step(value, at + 1);
    var d = Object.getOwnPropertyDescriptor(owner, name);
    if (d && !d.configurable) return;
    var before = d && d.set;
    Object.defineProperty(owner, name, {
      configurable: true, enumerable: true,
      get: function () { return d && d.get ? d.get.call(this) : value; },
      set: function (v) {
        value = v;
        if (before) before.call(this, v);
        if (v !== null && (typeof v === 'object' || typeof v === 'function')) step(v, at + 1);
      },
    });
  })(window, 0);
}

function setConstant(path, text) {
  var nothing = function () {}, values = {
    'undefined': undefined, 'false': false, 'true': true, 'null': null, '': '', "''": '', 'emptyStr': '', 'yes': 'yes', 'no': 'no',
    'noopFunc': nothing, 'trueFunc': function () { return true; }, 'falseFunc': function () { return false; },
    'throwFunc': function () { throw ''; },
  }, value;
  if (Object.prototype.hasOwnProperty.call(values, text)) value = values[text];
  else if (text === '[]' || text === 'emptyArr') value = [];
  else if (text === '{}' || text === 'emptyObj') value = {};
  else if (/^-?\d+$/.test(text) && Math.abs(Number(text)) <= 0x7fff) value = Number(text);
  else return;
  onPath(path, function (owner, name) {
    var d = Object.getOwnPropertyDescriptor(owner, name);
    if (d && !d.configurable) return;
    // Something of another kind is something else than the rule is about.
    if (d && 'value' in d && d.value !== undefined && d.value !== null && value !== undefined && value !== null && typeof d.value !== typeof value) return;
    Object.defineProperty(owner, name, { configurable: true, enumerable: !d || d.enumerable, get: function () { return value; }, set: nothing });
  });
}

function jsonPrune(paths, needed) {
  var prune = pruner(paths, needed), parse = JSON.parse;
  JSON.parse = { parse: function (text, reviver) { var data = parse.apply(this, arguments); prune(data); return data; } }.parse;
  if (typeof Response !== 'function') return;
  var json = Response.prototype.json;
  Response.prototype.json = { json: function () { return json.apply(this, arguments).then(function (data) { prune(data); return data; }); } }.json;
}

function jsonPruneFetchResponse(paths, needed) {
  var prune = pruner(paths, needed), wanted = requestsOf(Array.prototype.slice.call(arguments, 2)), real = window.fetch;
  window.fetch = { fetch: function (what, init) {
    var answer = real.apply(this, arguments), asked = what && typeof what === 'object' && 'url' in what;
    if (!wanted({ url: asked ? what.url : String(what), method: (init && init.method) || (asked && what.method) || 'GET' })) return answer;
    return answer.then(function (r) {
      return r.clone().text().then(function (text) {
        var data = JSON.parse(text);
        if (!prune(data)) return r;
        var made = new Response(JSON.stringify(data), { status: r.status, statusText: r.statusText, headers: r.headers });
        ['url', 'type', 'redirected'].forEach(function (k) { Object.defineProperty(made, k, { value: r[k] }); });
        return made;
      }).catch(function () { return r; });
    });
  } }.fetch;
}

function jsonPruneXhrResponse(paths, needed) {
  var prune = pruner(paths, needed), wanted = requestsOf(Array.prototype.slice.call(arguments, 2));
  var proto = XMLHttpRequest.prototype, open = proto.open, asked = new WeakSet(), done = new WeakMap();
  proto.open = { open: function (method, url) {
    done.delete(this);
    if (wanted({ url: String(url), method: String(method) })) asked.add(this); else asked.delete(this);
    return open.apply(this, arguments);
  } }.open;
  ['response', 'responseText'].forEach(function (name) {
    var d = Object.getOwnPropertyDescriptor(proto, name);
    if (!d || !d.get) return;
    Object.defineProperty(proto, name, { configurable: true, enumerable: d.enumerable, get: function () {
      var value = d.get.call(this);
      if (!asked.has(this) || this.readyState !== 4) return value;
      var known = done.get(this);
      if (known && known.from === value) return known.to;
      var to = value;
      try {
        if (typeof value === 'string') { var data = JSON.parse(value); if (prune(data)) to = JSON.stringify(data); }
        else prune(value);
      } catch (e) {}
      done.set(this, { from: value, to: to });
      return to;
    } });
  });
}

// The script that touches the property ends there.
function stop() { throw new ReferenceError('blocked'); }

function abortOnPropertyRead(path) {
  onPath(path, function (owner, name) {
    var d = Object.getOwnPropertyDescriptor(owner, name);
    if (d && !d.configurable) return;
    Object.defineProperty(owner, name, { configurable: true, get: stop, set: function () {} });
  });
}

function abortOnPropertyWrite(path) {
  onPath(path, function (owner, name) {
    var d = Object.getOwnPropertyDescriptor(owner, name);
    if (d && !d.configurable) return;
    var value = owner[name];
    Object.defineProperty(owner, name, { configurable: true, get: function () { return value; }, set: stop });
  });
}

// The script whose text fits ends where it touches the property; others go on.
function abortCurrentScript(path, text, src) {
  var fits = patternOf(text), from = patternOf(src);
  var check = function () {
    var script = document.currentScript;
    if (!script || src !== undefined && src !== '' && !from(script.src)) return;
    if (fits(script.src ? '' : script.textContent)) stop();
  };
  onPath(path, function (owner, name) {
    var d = Object.getOwnPropertyDescriptor(owner, name);
    if (d && !d.configurable) return;
    var value = d && d.get ? undefined : owner[name];
    Object.defineProperty(owner, name, {
      configurable: true, enumerable: !d || d.enumerable,
      get: function () { check(); return d && d.get ? d.get.call(this) : value; },
      set: function (v) { check(); if (d && d.get) { if (d.set) d.set.call(this, v); } else value = v; },
    });
  });
}

// Empties the elements of this name whose text fits: a script without text does not run.
function removeNodeText(name, text) {
  name = String(name).toLowerCase();
  // `#text` and patterns would need a look at every node of the page.
  if (!/^[a-z][a-z0-9-]*$/.test(name)) return;
  var fits = patternOf(text), empty = function (n) { if (n.textContent && fits(n.textContent)) n.textContent = ''; };
  document.querySelectorAll(name).forEach(empty);
  new MutationObserver(function (all) {
    all.forEach(function (m) {
      m.addedNodes.forEach(function (n) { if (n.nodeType === 1 && n.localName === name) empty(n); });
    });
  }).observe(document, { childList: true, subtree: true });
}

// Calls of the timer `name` whose function (its text) and delay fit do nothing. Either may be turned around by a `!`.
function noTimerIf(name, text, delay) {
  var not = /^!/.test(text), fits = patternOf(not ? text.slice(1) : text);
  var notDelay = /^!/.test(delay), wanted = delay === undefined ? NaN : parseInt(notDelay ? delay.slice(1) : delay, 10);
  // A rule that names neither would only be for looking on.
  if (!text && wanted !== wanted) return;
  var real = window[name], nothing = function () {};
  window[name] = { timer: function (f, ms) {
    var hit = fits(typeof f === 'function' ? Function.prototype.toString.call(f) : String(f)) !== not;
    if (hit && wanted === wanted) hit = (Number(ms) || 0) === wanted ? !notDelay : notDelay;
    var args = Array.prototype.slice.call(arguments);
    if (hit) args[0] = nothing;
    return real.apply(this === undefined ? window : this, args);
  } }.timer;
}
function noTimeoutIf(text, delay) { noTimerIf('setTimeout', text, delay); }
function noIntervalIf(text, delay) { noTimerIf('setInterval', text, delay); }

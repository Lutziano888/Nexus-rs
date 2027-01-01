// Runs first in a V8 realm: hangs the host's natives (`__natives`, made by Rust) on the node prototype and adds what
// a bare V8 lacks and the Nexus engine's prelude brings along (timers, job queue, `performance`).
(function (g) {
  'use strict';
  var N = g.__natives; delete g.__natives;
  var NP = g.__NodeProto, CP = g.__CDataProto;
  function acc(o, name, get, set) { Object.defineProperty(o, name, { get: get, set: set, configurable: true, enumerable: true }); }
  [['tagName', 'tagName'], ['nodeName', 'tagName'], ['nodeType', 'nodeType'], ['parentNode', 'parentNode'], ['parentElement', 'parentElement'],
   ['firstChild', 'firstChild'], ['lastChild', 'lastChild'], ['nextSibling', 'nextSibling'], ['previousSibling', 'previousSibling'],
   ['firstElementChild', 'firstElementChild'], ['childNodes', 'childNodes'], ['children', 'children'], ['outerHTML', 'outerHTML'],
   ['content', 'content'], ['body', 'body'], ['head', 'head'], ['documentElement', 'documentElement']].forEach(function (p) { acc(NP, p[0], N[p[1]]); });
  [['textContent', 'text'], ['innerHTML', 'innerHTML'], ['id', 'id'], ['className', 'className'], ['nodeValue', 'text'], ['innerText', 'text']].forEach(function (p) { acc(NP, p[0], N[p[1]], N['set_' + p[1]]); });
  Object.defineProperty(NP, '__root', { get: N.__root }); // the top of the node's tree
  acc(CP, 'data', N.text, N.set_text);
  ['getAttribute', 'setAttribute', 'removeAttribute', 'hasAttribute', 'getAttributeNames', 'appendChild', 'insertBefore', 'removeChild', 'remove',
   'replaceChild', 'cloneNode', 'querySelector', 'querySelectorAll', 'getElementsByTagName', '__ceFind', 'getElementsByClassName', 'getElementById',
   'matches', 'closest', 'contains', 'createElement', 'createTextNode', 'createComment', 'createDocumentFragment'].forEach(function (n) { NP[n] = N[n]; });
  g.__nodeBasics = N; // webstd.js takes what it needs
  g.__location = {}; acc(g.__location, 'href', N.locationHref);

  // ---- job queue: V8's own microtasks, run by the host (explicit policy) ----
  g.__runJobs = N.runJobs;
  g.queueMicrotask = function (f) { Promise.resolve().then(f); };

  // Module scripts the page inserts (the Nexus engine has no modules, so vmdom.js asks whether this exists).
  g.__importModule = function (address) { return import(address); };

  // ---- timers (the host runs `__runTimers(now)`; the same code as the Nexus engine's prelude) ----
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
      try { t.f.apply(undefined, t.a); } catch (e) { if (g.__reportError) g.__reportError(e); else N.report(e && e.stack ? e.stack : e); }
      ran++;
      g.__runJobs();
    }
    return ran;
  };

  // In steps of 0.1 ms, as in Chrome.
  var steps = N.now, t0 = steps();
  g.performance = { now: function () { return (steps() - t0) / 10; } };
})(globalThis);

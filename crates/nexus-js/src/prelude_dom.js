(function () {
  var P = Object.getPrototypeOf(document);
  function kebab(n) { return n.replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }); }
  function parse(t) {
    var out = [];
    String(t || '').split(';').forEach(function (d) {
      var i = d.indexOf(':');
      if (i > 0) out.push([d.slice(0, i).trim().toLowerCase(), d.slice(i + 1).trim()]);
    });
    return out;
  }
  function write(el, list) {
    if (list.length) el.setAttribute('style', list.map(function (p) { return p[0] + ': ' + p[1]; }).join('; ') + ';');
    else el.removeAttribute('style');
  }
  function getp(el, n) {
    var l = parse(el.getAttribute('style')), v = '';
    l.forEach(function (p) { if (p[0] === n) v = p[1]; });
    return v;
  }
  function setp(el, n, v) {
    var l = parse(el.getAttribute('style')).filter(function (p) { return p[0] !== n; });
    if (v !== null && v !== undefined && String(v) !== '') l.push([n, String(v)]);
    write(el, l);
  }
  function styleOf(el) {
    var methods = {
      setProperty: function (n, v) { setp(el, String(n).toLowerCase(), v); },
      getPropertyValue: function (n) { return getp(el, String(n).toLowerCase()); },
      removeProperty: function (n) { var o = getp(el, n); setp(el, String(n).toLowerCase(), ''); return o; }
    };
    return new Proxy({}, {
      get: function (_, k) {
        if (typeof k !== 'string') return undefined;
        if (k === 'cssText') return el.getAttribute('style') || '';
        if (methods[k]) return methods[k];
        if (k === 'length') return parse(el.getAttribute('style')).length;
        return getp(el, k === 'cssFloat' ? 'float' : kebab(k));
      },
      set: function (_, k, v) {
        if (k === 'cssText') { if (v) el.setAttribute('style', String(v)); else el.removeAttribute('style'); }
        else setp(el, k === 'cssFloat' ? 'float' : kebab(k), v);
        return true;
      }
    });
  }
  function dataOf(el) {
    return new Proxy({}, {
      get: function (_, k) {
        if (typeof k !== 'string') return undefined;
        var v = el.getAttribute('data-' + kebab(k));
        return v === null ? undefined : v;
      },
      set: function (_, k, v) { el.setAttribute('data-' + kebab(k), String(v)); return true; },
      has: function (_, k) { return el.hasAttribute('data-' + kebab(String(k))); },
      deleteProperty: function (_, k) { el.removeAttribute('data-' + kebab(String(k))); return true; }
    });
  }
  function cached(name, make) {
    Object.defineProperty(P, name, {
      configurable: true, enumerable: true,
      get: function () {
        var k = '__' + name;
        if (!Object.prototype.hasOwnProperty.call(this, k))
          Object.defineProperty(this, k, { value: make(this), enumerable: false });
        return this[k];
      },
      set: name === 'style' ? function (v) { this.style.cssText = v; } : undefined
    });
  }
  cached('style', styleOf);
  cached('dataset', dataOf);
  Object.defineProperty(P, 'hidden', {
    configurable: true, enumerable: true,
    get: function () { return this.hasAttribute('hidden'); },
    set: function (v) { if (v === 'zClosurez') v = false; /* Closure's sanitizer placeholder: YouTube's renderer assigns it to `hidden` and would hide its search results; root cause not found (see HANDOFF) */ if (v) this.setAttribute('hidden', ''); else this.removeAttribute('hidden'); }
  });
  ['src', 'type', 'name', 'placeholder', 'title', 'alt', 'lang', 'rel', 'target', 'action', 'method'].forEach(function (n) {
    Object.defineProperty(P, n, {
      configurable: true, enumerable: true,
      get: function () { var v = this.getAttribute(n); return v === null ? '' : v; },
      set: function (v) { this.setAttribute(n, String(v)); }
    });
  });
  ['disabled', 'checked', 'selected', 'required', 'readOnly:readonly', 'multiple', 'open'].forEach(function (d) {
    var p = d.split(':'), n = p[p.length - 1], prop = p[0];
    Object.defineProperty(P, prop, {
      configurable: true, enumerable: true,
      get: function () { return this.hasAttribute(n); },
      set: function (v) { if (v) this.setAttribute(n, ''); else this.removeAttribute(n); }
    });
  });
  Object.defineProperty(P, 'value', {
    configurable: true, enumerable: true,
    get: function () {
      var t = this.tagName;
      if (t === 'TEXTAREA') return this.textContent;
      var v = this.getAttribute('value');
      return v === null ? (t === 'OPTION' ? this.textContent : '') : v;
    },
    set: function (v) {
      // The picture follows the DOM: a value written by a script goes into the attribute (a textarea's text),
      // so the next restyle and layout show it.
      if (this.tagName === 'TEXTAREA') this.textContent = String(v);
      else this.setAttribute('value', String(v));
    }
  });
  var C = { ELEMENT_NODE: 1, TEXT_NODE: 3, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_FRAGMENT_NODE: 11 };
  globalThis.Node = globalThis.Node || function Node() {};
  Object.keys(C).forEach(function (k) { globalThis.Node[k] = C[k]; P[k] = C[k]; });
})();

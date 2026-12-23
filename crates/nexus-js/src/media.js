// Whether a media query holds for the window (`g.innerWidth` × `g.innerHeight`), for `matchMedia` of both engines.
(function (g) {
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
      case 'prefers-color-scheme': return v === undefined || v === (g.__prefersDark() ? 'dark' : 'light');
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
  g.__matchesMedia = function (q) {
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
  };
})(globalThis);

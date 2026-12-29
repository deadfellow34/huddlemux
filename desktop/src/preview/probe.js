// Runs in a world of its own beside the page: it sees the same elements, but nothing that
// the page has changed about the language or the browser. It changes nothing.
(x, y, whole) => {
  const cut = (s, n) => { s = String(s ?? '').replace(/\s+/g, ' ').trim(); return s.length > n ? s.slice(0, n) + '…' : s };
  const view = window.visualViewport;
  const scale = view ? view.scale : 1;
  let left = view ? view.offsetLeft : 0, top = view ? view.offsetTop : 0;
  let px = x / scale + left, py = y / scale + top;
  let el = document.elementFromPoint(px, py);
  let dx = 0, dy = 0;
  for (let i = 0; el && i < 20; i++) {
    let next = null;
    if (el.shadowRoot) next = el.shadowRoot.elementFromPoint(px, py);
    else if (el.tagName === 'IFRAME') {
      try {
        const box = el.getBoundingClientRect();
        const own = el.contentDocument;
        if (own) {
          const ox = box.left + el.clientLeft, oy = box.top + el.clientTop;
          next = own.elementFromPoint(px - ox, py - oy);
          if (next) { px -= ox; py -= oy; dx += ox; dy += oy }
        }
      } catch { }
    }
    if (!next || next === el) break;
    el = next;
  }
  if (!el) return null;
  const box = el.getBoundingClientRect();
  const name = e => {
    let s = e.tagName.toLowerCase();
    if (e.id) s += '#' + cut(e.id, 60);
    const list = [...e.classList].slice(0, 4);
    if (list.length) s += '.' + list.map(c => cut(c, 40)).join('.');
    return s;
  };
  const seen = {
    name: name(el),
    x: (box.left + dx - left) * scale, y: (box.top + dy - top) * scale,
    w: box.width * scale, h: box.height * scale,
  };
  if (!whole) return seen;
  const css = getComputedStyle(el);
  const styles = {};
  for (const key of ['display', 'position', 'color', 'background-color', 'font-family', 'font-size', 'font-weight', 'line-height', 'text-align', 'margin', 'padding', 'border', 'border-radius', 'box-shadow', 'opacity', 'gap', 'flex-direction', 'justify-content', 'align-items', 'grid-template-columns', 'overflow', 'z-index', 'transform']) {
    const v = css.getPropertyValue(key);
    if (v && !['none', 'normal', 'auto', 'static', 'visible', '0px', 'start', 'row', 'rgba(0, 0, 0, 0)'].includes(v) && !(key === 'opacity' && v === '1')) styles[key] = cut(v, 160);
  }
  let left_over = 60;
  // What somebody has typed into the page stays there, and so do hidden values.
  const silent = /^(value|nonce|integrity|srcdoc|on.*|.*(token|secret|password|csrf|auth).*)$/i;
  const outline = (e, depth) => {
    if (left_over-- <= 0) return '…';
    const pad = '  '.repeat(depth);
    const tag = e.tagName.toLowerCase();
    let head = '<' + tag;
    for (const a of [...e.attributes].slice(0, 14)) {
      if (silent.test(a.name) || (tag === 'input' && e.type === 'hidden' && a.name !== 'name' && a.name !== 'type')) continue;
      head += ` ${cut(a.name, 40)}="${cut(a.name === 'src' || a.name === 'href' ? a.value.split(/[?#]/)[0].slice(0, 120) : a.value, a.name === 'class' ? 200 : 80)}"`;
    }
    head += '>';
    if (['script', 'style', 'svg', 'textarea'].includes(tag)) return pad + head + '…';
    const kids = [...e.childNodes].filter(n => n.nodeType === 1 || (n.nodeType === 3 && n.data.trim()));
    if (!kids.length) return pad + head;
    if (depth >= 5) return pad + head + '…';
    if (kids.length === 1 && kids[0].nodeType === 3) return pad + head + cut(kids[0].data, 100);
    const lines = [pad + head];
    for (const kid of kids.slice(0, 20)) lines.push(kid.nodeType === 3 ? pad + '  ' + cut(kid.data, 100) : outline(kid, depth + 1));
    if (kids.length > 20) lines.push(pad + '  …');
    return lines.join('\n');
  };
  const above = [];
  for (let e = el.parentElement; e && above.length < 6 && e !== e.ownerDocument.documentElement; e = e.parentElement) above.push(name(e));
  const marks = {};
  for (let e = el, i = 0; e && i < 12; e = e.parentElement, i++) {
    for (const a of e.attributes) {
      if (/^(data-(source|src-loc|source-file|source-loc|inspector-.*|v-inspector|astro-source-.*|locatorjs.*|component|testid|sentry-(component|source-file)))$/.test(a.name) && !(a.name in marks)) marks[a.name] = cut(a.value, 200);
    }
  }
  return {
    ...seen, styles, marks, above,
    tag: el.tagName.toLowerCase(), id: cut(el.id, 80), classes: [...el.classList].slice(0, 30).map(c => cut(c, 60)),
    label: cut(el.getAttribute('aria-label') || el.getAttribute('alt') || el.getAttribute('title') || el.getAttribute('placeholder'), 120),
    role: cut(el.getAttribute('role'), 40),
    text: ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) ? '' : cut((el.innerText ?? el.textContent ?? '').slice(0, 2000), 400),
    html: outline(el, 0).slice(0, 6000),
    cw: Math.round(innerWidth), ch: Math.round(innerHeight),
  };
}

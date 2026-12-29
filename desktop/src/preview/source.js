// Runs in the page itself, where frameworks leave notes about their source on the elements.
(x, y) => {
  const out = {};
  try {
    const view = window.visualViewport;
    let el = document.elementFromPoint(x / view.scale + view.offsetLeft, y / view.scale + view.offsetTop);
    const say = (key, v) => { if (typeof v === 'string' && v && !(key in out)) out[key] = v.slice(0, 300) };
    const path = u => { try { return new URL(u).pathname } catch { return u } };
    for (let i = 0; el && i < 12 && !out.file; el = el.parentElement, i++) {
      const fiber = Object.keys(el).find(k => k.startsWith('__reactFiber$') || k.startsWith('__reactInternalInstance$'));
      if (fiber) {
        let f = el[fiber];
        for (let n = 0; f && n < 15 && !out.file; f = f._debugOwner || f.return, n++) {
          const type = f.type;
          if (typeof type === 'function') say('component', type.displayName || type.name);
          if (f._debugSource) say('file', `${f._debugSource.fileName}:${f._debugSource.lineNumber}`);
          else if (f._debugStack && typeof f._debugStack.stack === 'string') {
            const line = f._debugStack.stack.split('\n').map(l => l.match(/(https?:\/\/[^\s)]+?)(?::(\d+))?(?::\d+)?\)?$/)).find(m => m && !/node_modules|\/@|react-dom|jsx-(dev-)?runtime|\/chunk-/.test(m[1]));
            if (line) say('file', path(line[1]) + (line[2] ? ':' + line[2] : ''));
          }
        }
      }
      const vue = el.__vueParentComponent || el.__vue__;
      if (vue) {
        const type = vue.type || vue.$options || {};
        say('component', type.name || type.__name); say('file', type.__file);
      }
      const svelte = el.__svelte_meta;
      if (svelte && svelte.loc) say('file', `${svelte.loc.file}:${svelte.loc.line}`);
    }
  } catch { }
  return out;
}

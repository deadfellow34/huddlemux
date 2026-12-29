// Runs beside every page, before the page itself. Only web pages may follow a page: an
// address such as "mailto:" or "steam:" would start a program on this computer. Windows of
// its own are blocked by the sandbox of the page, so a link that asks for one opens here.
(() => {
  const web = u => { try { return ['http:', 'https:', 'about:', 'blob:', 'data:', 'javascript:'].includes(new URL(u, location.href).protocol) } catch { return false } };
  const link = e => e.composedPath().find(n => n.tagName === 'A' || n.tagName === 'AREA');
  const tell = u => { try { huddlemuxTold(String(u).slice(0, 40)) } catch { } };
  if (self.navigation) navigation.addEventListener('navigate', e => {
    if (!web(e.destination.url) && e.cancelable) { e.preventDefault(); tell(e.destination.url) }
  });
  addEventListener('click', e => {
    const a = link(e), to = a && a.href;
    if (to && !web(String(to))) { e.preventDefault(); tell(to) }
    // The sandbox stops this one too, but without a word.
    else if (to && a.hasAttribute('download')) { e.preventDefault(); tell('download') }
  }, true);
  addEventListener('click', e => {
    const a = link(e), to = a && a.href;
    if (!to || e.defaultPrevented || !a.target || /^_(self|top|parent)$/i.test(a.target) || a.hasAttribute('download')) return;
    if (/^https?:/.test(String(to))) { e.preventDefault(); location.href = String(to) }
  });
})()

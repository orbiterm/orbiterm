'use strict';
// What wrapped.js finds in the app's own page, given to it here: the server's answer (window.__orbited, put there by story.rs
// before this runs), the native side's calls, and a word to the app when the story is started and closed.
(() => {
  const given = window.__orbited;
  const real = window.webkit?.messageHandlers?.ipc;
  const tell = (m) => (real || window.ipc).postMessage(JSON.stringify(m));
  const waiting = new Map();
  let last = 0;
  window.__answer = (id, r) => { waiting.get(id)?.(r); waiting.delete(id); };
  const native = (body) => {
    if (body.type === 'orbited' && body.op === 'sync') return Promise.resolve(given.film || { state: 'none' });
    return new Promise((done) => { waiting.set(++last, done); tell({ type: 'ask', id: last, body }); });
  };
  // `webkit` is writable but not configurable (WebKit's own): assigned, not defined.
  window.webkit = { messageHandlers: { ...(real ? { ipc: real } : {}), cloud: { postMessage: native } } };
  window.I18N = { t: (k) => k, html: (k) => k };
  window.Social = {
    call: async (method) => {
      if (method === 'GET') return given.wrapped;
      tell({ type: 'watched' });
      return { ok: true };
    },
    on: () => {},
  };
  addEventListener('contextmenu', (e) => e.preventDefault());
  addEventListener('DOMContentLoaded', async () => {
    const W = window.Wrapped;
    let opened = false;
    try { await W.check(false); W.open(); opened = W.isOpen(); } catch (e) { tell({ type: 'log', text: String(e) }); }
    if (!opened) return tell({ type: 'close' });
    // A story that couldn't play opens the next kind in the same breath, so one look after each change is enough.
    const watch = new MutationObserver(() => { if (!W.isOpen()) { watch.disconnect(); tell({ type: 'close' }); } });
    watch.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['hidden'] });
  });
})();

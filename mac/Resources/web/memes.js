'use strict';
// Meme GIFs for friends (the API's meme.ts): the picker you send one from (a friend's chat and their profile card) and the
// art both the picker and the alert on their screen draw (messages.js memeAlert). The memes are the API's list (memecatalog.ts,
// GET v1/friends/memes): the app sends an id, never a picture or a link. A meme with a GIF (`url`, https only) shows the picture;
// until it has one, its emoji and caption are its art. Needs social.js (and i18n.js) before it.
window.Memes = (() => {
  const t = (k, v) => I18N.t(k, v);
  const esc = (s) => String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  const ICON = '<svg class="mm-g" viewBox="0 0 16 16" aria-hidden="true"><rect x="1.6" y="3.4" width="12.8" height="9.2" rx="1.8"/><path d="M6.6 6.6H5.4c-.6 0-.9.4-.9 1.4s.3 1.4.9 1.4h1.2V8.2H5.8M8.2 6.6v2.8M10 9.4V6.6h1.6M10 8h1.2"/></svg>';

  // Only an https picture: anything else the list might hold is drawn from its emoji instead.
  const safeUrl = (u) => {
    try {
      const x = new URL(u);
      return x.protocol === 'https:' ? x.href : null;
    } catch {
      return null;
    }
  };
  const label = (m) => (m && m.label && (m.label[I18N.lang] || m.label.en)) || (m && m.id) || '';
  let list = [];
  const byId = (id) => list.find((m) => m.id === id) || null;
  const load = () => Social.memes().then((l) => (list = l));

  // A meme's art: its GIF, or its emoji over its caption. `big` for the alert.
  function art(m, big) {
    const url = m && safeUrl(m.url);
    const pic = url ? `<img src="${esc(url)}" alt="" referrerpolicy="no-referrer" draggable="false">` : `<span class="mm-emoji">${esc((m && m.emoji) || '🎁')}</span>`;
    return `<span class="mm-art${big ? ' big' : ''}${url ? ' pic' : ''}">${pic}<b class="mm-cap">${esc(label(m))}</b></span>`;
  }

  const clock = (s) => (s >= 3600 ? `${Math.ceil(s / 3600)}h` : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`);
  // Why a friend can't get one now (social.js memeState), in words; null when they can.
  function reason(st) {
    switch (st.k) {
      case 'ready': return null;
      case 'wait': return t('messages.meme.why.wait', { time: clock(st.left) });
      case 'daily_max': return t('messages.meme.why.daily_max', { time: clock(st.left) });
      default: return t(`messages.meme.why.${st.k}`);
    }
  }
  // What an answer's refusal says (a refusal the state didn't know about yet).
  const answerText = (r) => (!r || r.error ? t('messages.meme.why.down') : r.why === 'cooldown' || r.why === 'daily_max' ? null : t(`messages.meme.why.${r.why}`));

  // ---------- the picker ----------
  let pick = null; // { el, id, anchor, off, timer, busy, note }
  function close() {
    if (!pick) return;
    clearInterval(pick.timer);
    pick.off();
    pick.el.remove();
    document.removeEventListener('mousedown', outside, true);
    document.removeEventListener('keydown', onKey, true);
    pick = null;
  }
  const outside = (e) => pick && !pick.el.contains(e.target) && !pick.anchor.contains(e.target) && close();
  const onKey = (e) => {
    if (e.key === 'Escape' && pick) {
      e.stopPropagation();
      close();
    }
  };
  function place() {
    const { el, anchor } = pick;
    const a = anchor.getBoundingClientRect();
    const w = el.offsetWidth, h = el.offsetHeight;
    const left = Math.max(8, Math.min(a.right - w, innerWidth - w - 8));
    const above = a.top - h - 6;
    el.style.left = left + 'px';
    el.style.top = (above >= 8 ? above : Math.min(a.bottom + 6, innerHeight - h - 8)) + 'px';
  }
  function paint() {
    if (!pick) return;
    const f = Social.friend(pick.id);
    const st = Social.memeState(f);
    const o = Social.orb();
    const why = pick.note || reason(st);
    pick.el.querySelector('.mm-orb').textContent = o && Number.isFinite(o.memePrice)
      ? t('messages.meme.orb', { price: Social.orbText(o.memePrice), balance: Social.orbText(o.balance) })
      : '';
    const line = pick.el.querySelector('.mm-why');
    line.textContent = why || t('messages.meme.hint');
    line.classList.toggle('no', !!why);
    for (const b of pick.el.querySelectorAll('.mm-one')) b.disabled = pick.busy || st.k !== 'ready';
  }
  async function send(memeId) {
    if (!pick || pick.busy) return;
    const p = pick;
    p.busy = true;
    p.note = null;
    paint();
    const r = await Social.sendMeme(p.id, memeId);
    if (pick !== p) return;
    p.busy = false;
    if (r && r.sent) {
      p.note = null;
      close();
      const said = t('messages.meme.sent', { name: Social.label(Social.friend(p.id) || { id: p.id }) });
      if (p.sent) p.sent(said);
      else if (typeof window.toast === 'function') window.toast(said);
      return;
    }
    p.note = answerText(r);
    paint();
  }

  // Opens the picker for friend `id` by `anchor` (a button); a second click on it closes it. `sent(text)`: how the page says
  // it went (the chat's own flash; else the app's toast).
  async function open(id, anchor, sent) {
    if (pick && pick.anchor === anchor) return close();
    close();
    const el = document.createElement('div');
    el.className = 'mm-pick';
    el.setAttribute('role', 'dialog');
    el.setAttribute('aria-label', t('messages.meme.title'));
    el.innerHTML = `<div class="mm-head"><b>${esc(t('messages.meme.title'))}</b><span class="mm-orb"></span></div>` +
      `<div class="mm-grid"><span class="mm-load">${esc(t('messages.meme.loading'))}</span></div><p class="mm-why"></p>`;
    document.body.appendChild(el);
    pick = { el, id, anchor, sent, busy: false, note: null, timer: setInterval(paint, 1000), off: Social.on(() => paint()) };
    document.addEventListener('mousedown', outside, true);
    document.addEventListener('keydown', onKey, true);
    el.addEventListener('click', (e) => {
      const b = e.target.closest('.mm-one');
      if (b && !b.disabled) send(b.dataset.meme);
    });
    paint();
    place();
    const memes = await load();
    if (!pick || pick.el !== el) return;
    el.querySelector('.mm-grid').innerHTML = memes.length
      ? memes.map((m) => `<button type="button" class="mm-one" data-meme="${esc(m.id)}" title="${esc(label(m))}">${art(m)}</button>`).join('')
      : `<span class="mm-load">${esc(t('messages.meme.why.down'))}</span>`;
    paint();
    place();
  }

  return { ICON, art, label, byId, load, reason, open, close };
})();

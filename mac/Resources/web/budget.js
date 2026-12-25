'use strict';
// The spend budgets and the limits' forecast on the page (the Windows app's budget.js and limitpace.js keep and work them
// out): the group in Settings › Chats, the budgets' line in spend.ledger, and "at this pace the limit runs out in about
// 40 min" for the limits popover and the top bar's tooltips. Only where the app answers: the Mac app has none of it, so
// window.Budget isn't there and the pages stay as they were.
(() => {
  if (window.__platform !== 'win32') return;
  const H = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.spend;
  if (!H) return;
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  // Money as spend.ledger writes it (app.js).
  const usd = (n) => (typeof fmtUsd === 'function' ? fmtUsd(n) : `$${(n || 0).toFixed(2)}`);
  const whole = (n) => (Number.isInteger(n) && n < 1000 ? `$${n}` : usd(n));

  let st = null; // { day: { budget, spent }, week: { budget, spent }, limits }, as the app sends it
  let page = null;

  const pct = (p) => Math.floor((p.spent / p.budget) * 100 + 1e-6);
  const set = (p) => !!p && p.budget > 0 && Number.isFinite(p.spent);

  const ask = (msg) => Promise.resolve(H.postMessage(msg)).then((s) => {
    if (!s || !s.day) return null;
    update(s);
    return s;
  }, () => null);

  function update(s) {
    if (!s || !s.day || !s.week) return;
    st = s;
    paint();
    if (typeof STATE !== 'undefined' && STATE && typeof renderSpend === 'function') renderSpend();
  }

  // ---------- spend.ledger ----------
  /** The budgets set, for the line under today's spend: "day budget 62% of $20". */
  function kv() {
    if (!st) return '';
    return ['day', 'week'].filter((k) => set(st[k])).map((k) => {
      const p = st[k], n = pct(p);
      // The panel's own colours: green is what's saved there, amber what is spent.
      const hot = n >= 100 ? ' style="color:var(--red)"' : n >= 80 ? ' style="color:var(--amber)"' : '';
      return `<span title="${esc(t('budget.k.tip', { spent: usd(p.spent), budget: whole(p.budget) }))}">${esc(t(`budget.k.${k}`))} <b${hot}>${I18N.fmtNumber(n / 100, { style: 'percent' })}</b> ${esc(t('budget.k.of', { usd: whole(p.budget) }))}</span>`;
    }).join('');
  }

  // ---------- the limits' forecast ----------
  /** "40 min", "2.5 h", "3 days", as the notice says it (budget.js in the app). */
  function about(ms) {
    const m = Math.max(1, Math.round(ms / 60_000));
    if (m < 60) return t('budget.in.min', { n: m < 10 ? m : Math.round(m / 5) * 5 });
    if (m < 36 * 60) return t('budget.in.hour', { n: I18N.fmtNumber(Math.round(m / 30) / 2) });
    return t('budget.in.day', { count: Math.round(m / 1440) });
  }
  /** When a window of the limits fills at the recent pace, in words; empty when the app can't tell. */
  const pace = (w, long) => {
    const left = w && Number.isFinite(w.fillsAt) ? w.fillsAt - Date.now() : 0;
    if (!(left > 0) || !(w.resetsAt > w.fillsAt)) return '';
    return long ? t('budget.pace.tip', { long, in: about(left) }) : t('budget.pace', { in: about(left) });
  };

  // ---------- Settings › Chats ----------
  /** The group, drawn with Settings' own pieces (settings.js): { group, row, sw }. */
  function settingsHTML({ group, row, sw }) {
    const box = (k) => `<label class="st-amt"><span aria-hidden="true">$</span><input type="text" inputmode="decimal" class="bg-${k}" maxlength="12" placeholder="${esc(t('budget.off'))}" aria-label="${esc(t(`budget.${k}.aria`))}" spellcheck="false" autocomplete="off"></label>`;
    return group(esc(t('budget.group')),
      row(esc(t('budget.day')), { cls: 'bg-day-note', text: esc(t('budget.day.hint')) }, box('day')) +
      row(esc(t('budget.week')), { cls: 'bg-week-note', text: esc(t('budget.week.hint')) }, box('week')) +
      row(esc(t('budget.limits')), esc(t('budget.limits.hint')), sw('bg-limits', t('budget.limits.tip'), false))) +
      `<p class="st-note">${esc(t('budget.note'))}</p>`;
  }
  function paint() {
    if (!page || !page.isConnected || !st) return;
    for (const k of ['day', 'week']) {
      const input = page.querySelector(`.bg-${k}`), note = page.querySelector(`.bg-${k}-note`);
      // Not under the fingers.
      if (input && document.activeElement !== input) input.value = st[k].budget ? String(st[k].budget) : '';
      const hint = t(`budget.${k}.hint`);
      const text = set(st[k]) ? `${hint} · ${t(`budget.${k}.now`, { usd: usd(st[k].spent), pct: pct(st[k]) })}` : hint;
      if (note && note.textContent !== text) note.textContent = text;
    }
    const b = page.querySelector('.bg-limits');
    if (b) {
      b.classList.toggle('on', st.limits === true);
      b.setAttribute('aria-checked', String(st.limits === true));
    }
  }
  function mountSettings(el) {
    page = el;
    for (const k of ['day', 'week']) {
      const input = el.querySelector(`.bg-${k}`);
      if (!input) return;
      const save = async () => {
        const s = await ask({ type: 'budgetSet', [k]: input.value });
        if (s && s.bad && typeof toast === 'function') toast(t('budget.bad'));
        // As it was understood ("12,50" is 12.5), or as it was.
        if (document.activeElement !== input) paint();
        else if (s) input.value = s[k].budget ? String(s[k].budget) : '';
      };
      input.onchange = save;
      input.onkeydown = (e) => {
        if (e.key === 'Enter') input.blur();
      };
    }
    const b = el.querySelector('.bg-limits');
    if (b) b.onclick = () => ask({ type: 'budgetSet', limits: b.getAttribute('aria-checked') !== 'true' });
    paint();
    ask({ type: 'budget' });
  }

  window.Budget = { update, kv, pace, settingsHTML, mountSettings };
  ask({ type: 'budget' });
})();

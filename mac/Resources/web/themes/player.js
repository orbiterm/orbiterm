'use strict';

// Marcus7z's card (marcus7z.css): the theme's player at the top of the right column, next to your name, your level as a
// line of checkpoints and today's time. It is on the page only while the theme is; cloud.js hands paint() each state it
// gets, and layout.js steps over it as over the Orbited card (it isn't a panel).
window.PlayerCard = (() => {
  const esc = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  let card = null, state = null, key = '';

  // The level before yours, yours, and the three to come; the line filled to where you are between yours and the next.
  function checkpoints(x) {
    const from = Math.max(1, x.level - 1), at = x.level - from, last = !x.to;
    const done = last ? at : at + Xp.pct(x) / 100;
    const list = Array.from({ length: 5 }, (_, i) => from + i).filter((l) => !last || l <= x.level);
    const steps = Math.max(1, list.length - 1);
    return `<span class="m7-cp" aria-hidden="true" style="--at:${((done / steps) * 100).toFixed(1)}%">` +
      list.map((l) => `<i class="${l <= x.level ? 'ok' : l === x.level + 1 ? 'next' : ''}"><em>${l}</em></i>`).join('') + '<u></u></span>';
  }

  function paint(s) {
    if (s) state = s;
    if (!card) return;
    const st = state || {}, x = st.xp && st.xp.level ? st.xp : null, r = x ? Xp.rank(x.level) : null;
    const name = st.hackerName || t('app.player.guest');
    const next = [name, st.tag, x && [x.level, x.xp, x.from, x.to, x.today].join()].join('|');
    if (next === key) return;
    key = next;
    const xp = !x || x.xp == null ? '' : x.to ? `${Xp.num(x.xp - x.from)} / ${Xp.num(x.to - x.from)} XP` : `${Xp.num(x.xp)} XP`;
    card.querySelector('.m7-in').innerHTML =
      `<span class="m7-h"><b>${esc(t('app.player.tag'))}</b>${r ? `<em>${esc(r.name)}</em>` : ''}</span>` +
      `<span class="m7-n"><b>${esc(name)}</b>${x ? `<span class="m7-lv"><small>${esc(t('cloud.id.lv', { level: '' }).trim())}</small> ${x.level}</span>` : ''}</span>` +
      (x ? `${checkpoints(x)}<span class="m7-f"><span>${esc(xp)}</span><span>${esc(t('xp.today'))} <b>${esc(Xp.dur(x.today))}</b></span></span>` : '');
    card.setAttribute('aria-label', `${t('cloud.brand.profile')}: ${name}${r ? `, ${t('cloud.id.lv', { level: x.level })}, ${r.name}` : ''}`);
  }

  function sync() {
    const right = document.getElementById('right');
    const on = !!right && getComputedStyle(document.documentElement).getPropertyValue('--theme-id').trim() === 'marcus7z';
    if (!on) { card?.remove(); card = null; return; }
    if (card) return;
    card = document.createElement('button');
    card.type = 'button';
    card.className = 'm7-card';
    card.title = t('cloud.brand.profile');
    // it blinks now and then (the picture's own frames); still for whoever asked for less motion
    card.innerHTML = '<picture class="m7-pic"><source srcset="themes/marcus7z-still.png" media="(prefers-reduced-motion: reduce)"><img src="themes/marcus7z.png" alt="" draggable="false"></picture><span class="m7-in"></span>';
    card.addEventListener('click', () => window.Cloud?.openProfile?.());
    right.prepend(card);
    key = '';
    paint(window.Cloud?.state?.());
  }
  addEventListener('themechange', sync);
  sync();
  return { paint };
})();

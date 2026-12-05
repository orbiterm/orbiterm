'use strict';

// Levels and ranks as they look (the API decides them: api/src/xp.ts). Shared by the dashboard (top bar, profile,
// friends) and the message panels (badges, the level-up fanfare).
window.Xp = (() => {
  // Naruto's ninja ranks: the levels each one spans, and its colour (r, g, b, for CSS's rgb(var(--rc))). All in the
  // app's warm tones, heating up rank by rank: sand, light orange, the app's orange, amber, red-orange, red, white-gold.
  const RANKS = [
    { id: 'academy', en: 'Academy Student', name: t('xp.rank.academy'), from: 1, to: 4, color: '196, 168, 140' },
    { id: 'genin', en: 'Genin', name: t('xp.rank.genin'), from: 5, to: 14, color: '255, 176, 87' },
    { id: 'chunin', en: 'Chunin', name: t('xp.rank.chunin'), from: 15, to: 24, color: '248, 128, 8' },
    { id: 'jonin', en: 'Jonin', name: t('xp.rank.jonin'), from: 25, to: 34, color: '255, 210, 63' },
    { id: 'anbu', en: 'ANBU', name: t('xp.rank.anbu'), from: 35, to: 44, color: '255, 99, 56' },
    { id: 'sannin', en: 'Sannin', name: t('xp.rank.sannin'), from: 45, to: 54, color: '255, 77, 77' },
    { id: 'kage', en: 'Kage', name: t('xp.rank.kage'), from: 55, to: 60, color: '255, 236, 179' },
  ];
  const esc = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  // `name` is shown; `id` and `en` (the English name) stay the same in every language, for code and themes (data-rank).
  const rank = (level) => [...RANKS].reverse().find((r) => level >= r.from) || RANKS[0];

  // 2h 40m · 2h · 45m
  const dur = (s) => {
    const m = Math.floor((s || 0) / 60);
    if (m < 60) return t('xp.dur.m', { m });
    return m % 60 ? t('xp.dur.hm', { h: Math.floor(m / 60), m: m % 60 }) : t('xp.dur.h', { h: m / 60 });
  };
  // Time ever: whole hours once there are many.
  const hours = (s) => (s >= 36_000 ? t('xp.dur.h', { h: I18N.fmtNumber(Math.floor(s / 3600)) }) : dur(s));
  const num = (n) => I18N.fmtNumber(Number(n || 0));
  // How far into the current level, 0–100 (full at the last level).
  const pct = (x) => (x.to ? Math.max(0, Math.min(100, ((x.xp - x.from) / (x.to - x.from)) * 100)) : 100);

  // The last 7 days' active time as bars, today last (a hidden day, null, stays empty), in the rank's colour, each
  // named by its weekday and date. Someone else's days are theirs, in their time zone: `end` is their today
  // (YYYY-MM-DD); "today" shows only when it's yours too, and a note says which day it is for them when it isn't.
  // (The dates are UTC noon of the day in question, so the weekday and date are the day's own whatever this computer's zone.)
  const short = (d) => I18N.fmtDate(d, { weekday: 'short', day: 'numeric', timeZone: 'UTC' });
  const full = (d) => I18N.fmtDate(d, { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' });
  // `fmt` and `floor`: another measure on the same bars (the leaderboard's tokens), its numbers and the least top.
  const week = (days, color, end, fmt = dur, floor = 4 * 3600) => {
    if (!days || !days.length) return '';
    const max = Math.max(floor, ...days.filter((s) => s != null));
    const yours = new Date().toLocaleDateString('sv');
    const mine = !end || end === yours;
    const last = new Date(`${end || yours}T12:00:00Z`);
    const dayOf = (back) => new Date(last.getTime() - back * 86_400_000);
    return (
      `<div class="xw" style="--rc:${color}">` +
      days
        .map((s, i) => {
          const d = dayOf(days.length - 1 - i);
          const isLast = i === days.length - 1;
          const name = isLast && mine ? t('xp.today') : short(d);
          const h = s ? Math.max(3, (s / max) * 100) : 0;
          return `<div class="xw-d${isLast ? ' today' : ''}" title="${esc(t('xp.week.day', { day: I18N.fmtDate(d, { weekday: 'short', day: 'numeric', month: 'long', timeZone: 'UTC' }), value: s == null ? t('xp.hidden') : fmt(s) }))}"><em>${s ? fmt(s) : ''}</em>` +
            `<b><i style="height:${h.toFixed(1)}%"></i></b><span>${name}</span></div>`;
        })
        .join('') +
      '</div>' +
      (mine ? '' : `<p class="xw-note">${esc(t('xp.week.note', { date: full(last) }))}</p>`)
    );
  };

  // "Lv 23" in the rank's colour, next to a name.
  const badge = (level, act) => {
    const r = rank(level);
    return `<span class="lvb" style="--rc:${r.color}" title="${esc(t('xp.level.title', { level, rank: r.name }))}"${act ? ` data-act="${act}"` : ''}>${esc(t('xp.level.short', { level }))}</span>`;
  };

  // A ninja headband in the rank's colour: a polished metal plate with the app's logo engraved, on a stitched cloth
  // band with its tails trailing. The engraving is the logo's shape in dark metal over a light edge; each headband has
  // its own filters, since one with the same id inside a hidden page wouldn't apply.
  let seq = 0;
  const headband = (level, cls = '') => {
    const id = `hb${++seq}`;
    const logo = (filter, shift) => `<image href="logo.png" x="61" y="16" width="38" height="30" filter="url(#${id}${filter})"${shift ? ' transform="translate(0.8 0.9)"' : ''}/>`;
    return (
      `<svg class="hb ${cls}" viewBox="0 0 160 64" style="--rc:${rank(level).color}" aria-hidden="true"><defs>` +
      `<filter id="${id}d" color-interpolation-filters="sRGB"><feColorMatrix values="0 0 0 0 0.22 0 0 0 0 0.25 0 0 0 0 0.29 0 0 0 1 0"/></filter>` +
      `<filter id="${id}l" color-interpolation-filters="sRGB"><feColorMatrix values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 0.7 0"/></filter></defs>` +
      '<path class="hb-tail" d="M146 26c8 4 12 12 11 24h-6c0-10-3-16-9-19z"/>' +
      '<path class="hb-tail" d="M144 31c6 7 7 16 4 27l-6-2c3-9 2-16-3-21z"/>' +
      '<path class="hb-cloth" d="M4 22Q80 14 156 22v20Q80 34 4 42z"/>' +
      '<path class="hb-fold" d="M4 34Q80 26 156 34v8Q80 34 4 42z"/>' +
      '<path class="hb-seam" d="M6 25.5Q80 17.5 154 25.5M6 39Q80 31 154 39"/>' +
      '<rect class="hb-plate" x="36" y="10" width="88" height="42" rx="5"/>' +
      '<rect class="hb-hi" x="38" y="12" width="84" height="17" rx="4"/>' +
      '<rect class="hb-lo" x="38" y="36" width="84" height="14" rx="4"/>' +
      '<path class="hb-sheen" d="M60 12h15L55 50H40z"/>' +
      '<rect class="hb-bevel" x="39.5" y="13.5" width="81" height="35" rx="3.5"/>' +
      '<g class="hb-rivets"><circle cx="42" cy="16" r="1.8"/><circle cx="118" cy="16" r="1.8"/><circle cx="42" cy="46" r="1.8"/><circle cx="118" cy="46" r="1.8"/></g>' +
      `${logo('l', true)}${logo('d', false)}</svg>`
    );
  };

  return { RANKS, rank, dur, hours, num, pct, badge, headband, week };
})();

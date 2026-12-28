'use strict';

// The orbit map's page (a window of its own). What the dashboard's app.js does for the map, and nothing else: the engine's
// state and events arrive through window.__radar (the app calls it), orbit.js draws them, and the page tells the app only what
// the user did here (window.webkit.messageHandlers.radar). Streamer and party mode's made-up names come in the data itself:
// the app makes them up before it sends them.

// ---------- constants ----------
const CAT = {
  web: { color: '#38bdf8', css: 'var(--sky)', label: t('app.cat.web'), station: t('app.station.web') },
  browser: { color: '#5b8cff', css: 'var(--blue)', label: t('app.cat.browser'), station: t('app.station.browser') },
  read: { color: '#3dffa8', css: 'var(--green)', label: t('app.cat.read'), station: t('app.station.read') },
  search: { color: '#b8ff3d', css: 'var(--lime)', label: t('app.cat.search'), station: t('app.station.search') },
  edit: { color: '#ffd23f', css: 'var(--amber)', label: t('app.cat.edit'), station: t('app.station.edit') },
  bash: { color: '#ff5c8a', css: 'var(--orange)', label: t('app.cat.bash'), station: t('app.station.bash') },
  agent: { color: '#9d6bff', css: 'var(--violet)', label: t('app.cat.agent'), station: t('app.station.agent') },
  mcp: { color: '#e879f9', css: 'var(--magenta)', label: t('app.cat.mcp'), station: t('app.station.mcp') },
  plan: { color: '#a99bc4', css: 'var(--lavender)', label: t('app.cat.plan'), station: t('app.station.plan') },
};
const CATS = Object.keys(CAT);
const STATUS = {
  busy: { color: '#f88008', label: t('app.status.busy') },
  waiting: { color: '#ff2e63', label: t('app.status.waiting') },
  idle: { color: '#00e5ff', label: t('app.status.idle') },
  ended: { color: '#5c4d40', label: t('app.status.ended') },
};
const HUES = ['#ffb057', '#00e5ff', '#9d6bff', '#3dffa8', '#ff5c8a', '#5b8cff', '#ffd23f', '#b8ff3d', '#e879f9', '#f5ebe0'];
const FONT = '"SF Mono", Menlo, Monaco, Consolas, monospace';

// The texts of what the engines wait for keep an English prefix as data ("approval: …"); shown in the user's language.
const waitShown = (w) => {
  if (!w) return w;
  for (const k of ['approval', 'question']) if (w.startsWith(k + ': ')) return t('notify.waiting.prefix.' + k, { what: w.slice(k.length + 2) });
  return w;
};

// ---------- native app bridge ----------
function native(msg) {
  try {
    window.webkit.messageHandlers.radar.postMessage(msg);
  } catch {}
}
window.addEventListener('error', (e) => native({ type: 'log', msg: `${e.message} @ ${e.filename}:${e.lineno}` }));

// ---------- helpers ----------
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const clipT = (s, n) => {
  s = String(s ?? '');
  return s.length > n ? s.slice(0, Math.max(1, n - 1)) + '…' : s;
};
function setText(el, v) {
  v = String(v ?? '');
  if (el && el.textContent !== v) el.textContent = v;
}
function setHTML(el, v) {
  if (el && el.__h !== v) {
    el.innerHTML = v;
    el.__h = v;
  }
}
function hexA(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},${a})`;
}
function memText(s) {
  const bytes = s.memTree != null ? s.memTree : (s.mem || 0) * 1048576;
  if (!bytes) return { text: '', heavy: false, title: '' };
  const g = bytes / 1073741824;
  const text = g >= 1 ? `${g >= 10 ? Math.round(g) : g.toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1048576))} MB`;
  return { text, heavy: g >= 2, title: '' };
}
function fmtTok(n) {
  n = n || 0;
  if (n >= 1e9) return (n / 1e9).toFixed(2) + 'B';
  if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e8 ? 0 : 1) + 'M';
  if (n >= 1e4) return Math.round(n / 1e3) + 'k';
  if (n >= 1e3) return (n / 1e3).toFixed(1) + 'k';
  return String(Math.round(n));
}
function fmtUsd(n) {
  n = n || 0;
  if (n >= 1000) return '$' + I18N.fmtNumber(Math.round(n));
  if (n >= 100) return '$' + n.toFixed(0);
  if (n >= 0.01) return '$' + n.toFixed(2);
  return n > 0 ? '$' + n.toFixed(3) : '$0';
}
function fmtDur(ms) {
  if (ms == null) return '';
  if (ms < 1000) return Math.round(ms) + t('app.unit.ms');
  const s = Math.round(ms / 1000);
  if (s < 60) return s + t('app.unit.s');
  const m = Math.floor(s / 60);
  if (m < 60) return m + t('app.unit.m') + String(s % 60).padStart(2, '0');
  const h = Math.floor(m / 60);
  return h + t('app.unit.h') + String(m % 60).padStart(2, '0');
}
function clock(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
  return (h ? h + ':' + String(m).padStart(2, '0') : String(m)) + ':' + String(x).padStart(2, '0');
}
const ago = (at) => (at ? fmtDur(Math.max(0, Date.now() - at)) : '');
const agoText = (at) => t('app.ago', { dur: ago(at) });
const ctxColor = (p) => (p < 0.5 ? '#f88008' : p < 0.8 ? '#ffd23f' : '#ff4d4d');

const colorIdx = new Map();
function colorIndex(sid) {
  if (!colorIdx.has(sid)) colorIdx.set(sid, colorIdx.size);
  return colorIdx.get(sid);
}
const sessColor = (sid) => HUES[colorIndex(sid || '?') % HUES.length];

// A session's name: its own (the app made it up in streamer and party mode), else the start of its id.
const NAMES = new Map();
const sessName = (sid) => (sid && NAMES.get(sid)) || String(sid || '?').slice(0, 6);

// ---------- live data ----------
let STATE = null;
const lastStatus = new Map();

function handleInit(d) {
  STATE = d.state;
  for (const s of STATE.sessions) {
    NAMES.set(s.id, s.name);
    colorIndex(s.id);
    lastStatus.set(s.id, s.status);
  }
  map('seed', d.log);
  renderAll();
}
function handleState(next) {
  for (const s of next.sessions) NAMES.set(s.id, s.name);
  transitions(next);
  STATE = next;
  renderAll();
}
function renderAll() {
  if (!STATE) return;
  map('state', STATE);
  const T = STATE.totals;
  setText($('m-map'), t('app.map.meta', { live: T.live, agents: T.runningAgents, sessions: T.sessionsToday }));
}
function transitions(next) {
  for (const s of next.sessions) {
    const prev = lastStatus.get(s.id);
    if (prev !== undefined && prev !== s.status) map('status', s.id, s.status, prev);
    lastStatus.set(s.id, s.status);
  }
  const here = new Set(next.sessions.map((s) => s.id));
  for (const id of [...lastStatus.keys()]) if (!here.has(id)) lastStatus.delete(id);
}
function onEvent(ev) {
  map('event', ev);
}

// What the user can see decides the work: the app says whether the window is visible and in front; a hidden page pauses
// CSS animations and the 3D view.
function setVisibility(visible, focused, covered) {
  document.documentElement.classList.toggle('paused', !visible);
  document.documentElement.classList.toggle('behind', visible && !focused);
  document.documentElement.classList.toggle('covered', visible && !!covered);
  map('activity', visible, focused, covered);
}

// The map's two switches: streamer mode and party mode. The app keeps them (it makes the names up and runs the show) and tells
// the page which are on.
let madeUp = null;
function setModes(m) {
  document.documentElement.classList.toggle('streamer', !!m.streamer);
  for (const [id, on] of [['strm', m.wanted], ['party', m.party]]) {
    $(id).classList.toggle('on', !!on);
    $(id).setAttribute('aria-checked', String(!!on));
  }
  hideTip();
  // Names that changed: each station's last call is written again, not left under the name before.
  if (madeUp !== null && madeUp !== !!m.streamer) window.Orbit?.relabel?.();
  madeUp = !!m.streamer;
}
$('strm').addEventListener('click', () => native({ type: 'streamer', on: !$('strm').classList.contains('on') }));
$('party').addEventListener('click', () => native({ type: 'party', on: !$('party').classList.contains('on') }));

// Power save (the app decides and keeps it): the switch at the map's top right, on when the map draws fewer and smaller frames,
// with why when it came on by itself (a low battery, the system's own saver).
const saverName = (s) => s.saver || 'Low Power Mode';
function setPowerSave(s) {
  window.__powerSave = s;
  const b = $('pwr');
  b.hidden = false;
  b.classList.toggle('on', s.on);
  b.setAttribute('aria-checked', String(s.on));
  setText(b.querySelector('em'), s.automatic ? (s.lowPower ? t('app.power.auto.saver', { saver: saverName(s).toLowerCase() }) : t('app.power.auto.battery', { n: s.battery })) : '');
  if ($('pwr-tip').classList.contains('show')) powerTip();
}
// Hovered, the switch says what power save changes, in the map's own numbers (QUALITY in orbit/index.js).
function powerTip() {
  const s = window.__powerSave, Q = window.Orbit?.quality;
  if (!s || !Q) return;
  const full = Math.min(Q.front.dpr, devicePixelRatio || 1), saved = Math.min(Q.saver.dpr, full);
  const row = (what, off, on) => `<div class="r"><span>${what}</span>${off} → <b>${on}</b></div>`;
  const why = s.automatic ? (s.lowPower ? t('app.power.why.saver', { saver: saverName(s) }) : t('app.power.why.battery', { n: s.battery })) : '';
  setHTML(
    $('pwr-tip'),
    `<div class="h">${esc(t('app.power.head', { state: s.on ? t('app.power.on') : t('app.power.off') }))}${why ? ` <i>${esc(why)}</i>` : ''}</div>` +
      `<div class="d">${esc(t('app.power.intro'))}</div>` +
      row(esc(t('app.power.fps')), t('app.power.fpsVal', { n: Q.front.fps }), t('app.power.fpsVal', { n: Q.saver.fps })) +
      (saved < full ? row(esc(t('app.power.res')), `${full}×`, t('app.power.resVal', { saved, pct: Math.round(100 * (1 - (saved / full) ** 2)) })) : '') +
      row(esc(t('app.power.tour')), esc(t('app.power.tour.away')), t('app.power.tour.never')) +
      `<div class="d gap">${esc(t('app.power.same', { bfps: Q.behind.fps, bdpr: Q.behind.dpr, ffps: Q.front.fps }))}</div>` +
      `<div class="d">${esc(s.auto ? t('app.power.auto.on', { n: s.threshold, saver: saverName(s) }) : t('app.power.auto.off'))} · ${esc(t('app.power.settings'))}</div>` +
      `<div class="d">${esc(s.on ? t('app.power.clickOff') : t('app.power.clickOn'))}</div>`,
  );
}
$('pwr').addEventListener('click', () => native({ type: 'powerSave', on: !window.__powerSave?.on }));
for (const [ev, show] of [['mouseenter', true], ['focus', true], ['mouseleave', false], ['blur', false]]) {
  $('pwr').addEventListener(ev, () => {
    if (show) powerTip();
    $('pwr-tip').classList.toggle('show', show);
  });
}

// The cinematic camera's switch (orbit.js keeps it in the page's storage, which goes with the page): the app keeps it too.
$('viewctl').addEventListener('click', (e) => {
  if (e.target.closest('[data-v="cine"]')) setTimeout(() => native({ type: 'cinematic', on: localStorage.getItem('cinematic') !== 'off' }));
});

// orbit.js opens the menu of a subagent; a click elsewhere or Escape closes it. Nothing here has the web view's own menu.
document.addEventListener('contextmenu', (e) => e.preventDefault());
document.addEventListener('mousedown', (e) => {
  if (!e.target.closest('.pn-ctx')) document.querySelector('.pn-ctx')?.remove();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') document.querySelector('.pn-ctx')?.remove();
});

// The app's side of the page.
window.__radar = {
  init: handleInit,
  state: handleState,
  events: (list) => list.forEach(onEvent),
  visibility: setVisibility,
  power: (on) => map('power', on),
  powerSave: setPowerSave,
  modes: setModes,
  terminals: (list) => map('terminals', list),
  terminalGone: (id) => map('terminalGone', id),
  idle: (s) => map('idle', s),
  runaways: (list) => map('runaways', list),
  focusRunaway: (pid) => map('focusRunaway', pid),
  blowUp: (pid) => map('blowUp', pid),
  nudgeCore: () => window.Orbit?.nudge?.(),
  attack: (...args) => window.Orbit?.attack?.(...args),
};

// ---------- 3D orbit map (orbit.js) ----------
// orbit.js draws the map; calls made before it has loaded are queued.
const MAPQ = [];
function map(fn, ...args) {
  if (window.Orbit) window.Orbit[fn](...args);
  else MAPQ.push([fn, args]);
}

// ---------- tooltip ----------
function sessionTip(s) {
  const pct = s.ctxMax ? ` (${I18N.fmtNumber((Math.round((s.ctx / s.ctxMax) * 100)) / 100, { style: 'percent' })})` : '';
  const p = s.pending[0];
  const sys = [s.model, s.effort, s.tty && s.tty.replace('/dev/', ''), s.cpu ? t('app.tip.cpu', { n: s.cpu.toFixed(0) }) : '', memText(s).text].filter(Boolean).join(' · ');
  return (
    `<div class="h" style="color:${STATUS[s.status].color}">${esc(s.name)} · ${STATUS[s.status].label}${s.waitingFor ? ' · ' + esc(waitShown(s.waitingFor)) : ''}</div>` +
    (s.title ? `<div class="r">${esc(s.title)}</div>` : '') +
    (s.lastPrompt ? `<div class="d">› ${esc(clipT(s.lastPrompt, 170))}</div>` : '') +
    (s.wt
      ? `<div class="d">${esc(s.wt.main + (s.wt.sub ? '/' + s.wt.sub : ''))} <span class="w">${esc(t('app.tip.worktree', { branch: s.wt.branch }))}</span></div>`
      : `<div class="d">${esc(s.cwd)}${s.branch ? ' ⎇ ' + esc(s.branch) : ''}</div>`) +
    (sys ? `<div class="d">${esc(sys)}</div>` : '') +
    `<div class="r">${esc(t('app.tip.stats', { ctx: fmtTok(s.ctx), pct, cost: s.tool && s.tool !== 'Claude Code' ? '' : ` · ${fmtUsd(s.cost)}`, tools: s.tools, web: s.web, errors: s.errors, prompts: s.prompts }))}</div>` +
    (p ? `<div class="r" style="color:${CAT[p.c]?.color}">▸ ${esc(p.n)} ${esc(p.l)} · ${fmtDur(Date.now() - p.t)}</div>` : '') +
    `<div class="d">${esc(t('app.tip.open'))}</div>`
  );
}
function agentTip(a, parent) {
  const p = a.pending[0] || a.last;
  return (
    `<div class="h" style="color:#9d6bff">◆ ${esc(a.desc)}</div>` +
    `<div class="d">${esc([a.type, a.model, a.bg ? t('app.tip.background') : '', parent ? t('app.tip.from', { name: parent.name }) : ''].filter(Boolean).join(' · '))}</div>` +
    `<div class="r">${esc(t('app.tip.agentStats', { state: a.running ? t('app.tip.running', { dur: clock(Date.now() - a.firstTs) }) : a.parked ? t('app.tip.parked', { dur: ago(a.lastTs) }) : t('app.tip.finished', { ago: agoText(a.lastTs) }), tools: a.tools, cost: fmtUsd(a.cost), errors: a.errors }))}</div>` +
    (p ? `<div class="r" style="color:${CAT[p.c]?.color}">▸ ${esc(p.n)} ${esc(p.l)}</div>` : '')
  );
}
function stationTip(c) {
  const last = STATE?.lastByCat?.[c];
  return (
    `<div class="h" style="color:${CAT[c].color}">${CAT[c].station}</div>` +
    `<div class="r">${esc(t('app.tip.station', { calls: STATE?.byCat?.[c] ?? 0, running: STATE?.pendingByCat?.[c] || 0 }))}</div>` +
    (last ? `<div class="d">${esc(t('app.tip.last', { what: last.l, who: sessName(last.s), ago: agoText(last.t) }))}</div>` : '')
  );
}
function terminalTip(tm) {
  if (tm.left) {
    return (
      `<div class="h" style="color:#ffa040">▸ ${esc(tm.cmd)}</div>` +
      `<div class="r">${esc(tm.cwd)}</div>` +
      `<div class="d">${esc(t('app.tip.term.left'))}</div>`
    );
  }
  return (
    `<div class="h" style="color:#8fd3ff">▸ ${esc(tm.running ? tm.cmd : t('chats.term.label'))}</div>` +
    `<div class="r">${esc(tm.cwd)}</div>` +
    `<div class="d">${esc(t('app.tip.term.open', { state: tm.running ? `${t('app.tip.term.running')}${tm.cpu >= 1 ? ` · ${t('app.tip.cpu', { n: Math.round(tm.cpu) })}` : ''}` : t('app.tip.term.idle') }))}</div>`
  );
}
// A session's planet was clicked: the app shows that chat.
function focusSession(sid) {
  // Party mode's sessions are only drawn: nothing to open.
  if (sid && !String(sid).startsWith('party:')) native({ type: 'open', sid });
}
// A terminal car was clicked: the app shows that terminal.
function openTerminal(id) {
  native({ type: 'openTerminal', id });
}
function showTip(html, x, y) {
  const t = $('tip');
  t.innerHTML = html;
  t.style.display = 'block';
  const W = $('mapwrap').clientWidth, H = $('mapwrap').clientHeight;
  const tw = t.offsetWidth, th = t.offsetHeight;
  let lx = x + 16, ly = y + 14;
  if (lx + tw > W - 6) lx = x - tw - 16;
  if (ly + th > H - 6) ly = y - th - 14;
  t.style.left = Math.max(6, lx) + 'px';
  t.style.top = Math.max(22, ly) + 'px';
}
function hideTip() {
  $('tip').style.display = 'none';
}

// What the runaway boxes and the left-running cars open on the dashboard (danger.js) is the app's: it gets the click. The
// camera goes to the box, as there.
window.Danger = {
  open(pid) {
    map('focusRunaway', pid);
    native({ type: 'openDanger', pid: pid ?? null });
  },
  openLeft: (t) => native({ type: 'openDanger', pid: t?.pid ?? null, left: true, started: t?.started ?? null }),
};

// Shared with orbit.js.
window.RADAR = { CAT, CATS, STATUS, FONT, MAPQ, sessColor, colorIndex, sessName, hexA, fmtTok, fmtUsd, fmtDur, clock, ago, clipT, esc, ctxColor, focusSession, sessionTip, agentTip, stationTip, terminalTip, openTerminal, showTip, hideTip };

native({ type: 'ready' });

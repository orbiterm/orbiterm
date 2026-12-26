'use strict';
// The spend budgets (Settings › Chats, web/budget.js): a day's and a week's, off until the user types an amount, against
// what Claude Code used at API list prices (ledger.js), an estimate and not a bill. One quiet notice in the corner at 80%
// and one at 100% of each day's or week's, and, when the user turns it on, one when a usage limit is about to fill at the
// pace of recent use (limitpace.js). It only tells: nothing is stopped or slowed.
// What was told is kept by the day, the week or the limit's window it was about, so a restart, a clock set back and forth,
// or a trip across time zones tells nothing twice, and a new day or week starts over.
const i18n = require('./i18n');

const MIN = 60_000;
const LEVELS = [100, 80];
// This near its end at this pace, a limit is worth a notice.
const SOON = { fiveHour: 60 * MIN, week: 24 * 60 * MIN };
const MAX = 1_000_000;
// Days, weeks and limit windows remembered as told.
const KEEP = 32;

/** An amount as typed ("20", "12,50", "$1.200", "1,234.5"): dollars, null for none (empty or 0), undefined when it isn't one. */
function parseAmount(v) {
  if (v === null || v === undefined) return null;
  if (typeof v !== 'number' && typeof v !== 'string') return undefined;
  let s = String(v).replace(/[\s$]/g, '');
  if (!s) return null;
  if (/^0+[.,]\d+$/.test(s)) s = s.replace(',', '.');
  else if (/^\d{1,3}(?:[.,]\d{3})+$/.test(s)) s = s.replace(/[.,]/g, '');
  else {
    // The last mark is the decimal one, those before it part the thousands.
    const m = /^(\d+(?:[.,]\d{3})*)(?:[.,](\d{0,2}))?$/.exec(s) || /^()[.,](\d{1,2})$/.exec(s);
    if (!m) return undefined;
    s = `${m[1].replace(/[.,]/g, '') || 0}.${m[2] || 0}`;
  }
  const n = Number(s);
  if (!Number.isFinite(n) || n > MAX) return undefined;
  return n > 0 ? n : null;
}
const amount = (v) => (typeof v === 'number' && Number.isFinite(v) && v > 0 && v <= MAX ? v : null);

/** The level a spend has reached of a budget: 100, 80 or 0. */
const levelOf = (cost, budget) => LEVELS.find((l) => cost * 100 >= budget * l - 1e-6) || 0;

const num = (n) => new Intl.NumberFormat(i18n.locale()).format(n);
const usd = (n) => (n >= 1000 ? `$${num(Math.round(n))}` : `$${Number.isInteger(n) ? n : n.toFixed(2)}`);

/** The words for a stretch of time, as the page has them (web/budget.js): "40 min", "2.5 h", "3 days". */
function about(ms) {
  const m = Math.max(1, Math.round(ms / MIN));
  if (m < 60) return i18n.t('budget.in.min', { n: m < 10 ? m : Math.round(m / 5) * 5 });
  if (m < 36 * 60) return i18n.t('budget.in.hour', { n: num(Math.round(m / 30) / 2) });
  return i18n.t('budget.in.day', { count: Math.round(m / 1440) });
}

/**
 * `settings`: { get, set }. `spent()`: the engine's figures, or null while it still reads (ledger.js `spent`). `pace`:
 * limitpace.js. `notify({ title, body })`: the corner's notice. `push(state)`: to the dashboard, when what it shows changed.
 * `hideNames()`: streamer mode, no account's name in a notice.
 */
function createBudget({ settings, spent, pace, notify, push = () => {}, hideNames = () => false, now = Date.now }) {
  let pushed = '';
  const saved = (k) => amount(settings.get(k));
  const KEYS = { day: 'budgetDaily', week: 'budgetWeekly' };

  // What was told: { day: [[key, level], …], week: […], limits: [[pool|window, reset], …] }, the latest last.
  const told = (() => {
    const t = settings.get('budgetTold') || {};
    const list = (v, ok) => (Array.isArray(v) ? v.filter((x) => Array.isArray(x) && typeof x[0] === 'string' && ok(x[1])).map((x) => [x[0], x[1]]) : []);
    return { day: list(t.day, (l) => l === 80 || l === 100 || l === 0), week: list(t.week, (l) => l === 80 || l === 100 || l === 0), limits: list(t.limits, Number.isFinite) };
  })();
  const keep = () => settings.set('budgetTold', { day: told.day, week: told.week, limits: told.limits });
  const levelTold = (span, key) => (told[span].find(([k]) => k === key) || [key, 0])[1];
  function mark(span, key, level) {
    told[span] = [...told[span].filter(([k]) => k !== key), [key, level]].slice(-KEEP);
  }

  function state() {
    const s = spent();
    const part = (span) => ({ budget: saved(KEYS[span]), spent: s ? Math.round(s[span].cost * 10_000) / 10_000 : null });
    return { day: part('day'), week: part('week'), limits: settings.get('limitForecast') === true };
  }
  function show(force) {
    const st = state();
    // Nothing on: the page has nothing to draw, only Settings asks (`handle`).
    if (!force && !st.day.budget && !st.week.budget) return;
    const js = JSON.stringify(st);
    if (js === pushed) return;
    pushed = js;
    push(st);
  }

  function look() {
    const s = spent();
    if (s) {
      for (const span of ['day', 'week']) {
        const budget = saved(KEYS[span]);
        // The days of a first launch are still being read: the week isn't whole yet.
        if (!budget || (span === 'week' && s.reading)) continue;
        const { key, cost } = s[span];
        const level = levelOf(cost, budget);
        if (level <= levelTold(span, key)) continue;
        // Kept first: a notice is never said twice, whatever comes next.
        mark(span, key, level);
        keep();
        // The card is one narrow strip: a short title, and the few words that say it's no bill always in sight.
        notify({
          title: i18n.t(`budget.${span}.${level}`, { pct: Math.floor((cost / budget) * 100 + 1e-6) }),
          body: i18n.t('budget.notice.body', { spent: usd(cost), budget: usd(budget) }),
        });
      }
    }
    if (settings.get('limitForecast') !== true) return;
    for (const f of pace.latest()) {
      const left = f.fillsAt - now();
      if (left <= 0 || left > SOON[f.window]) continue;
      const id = `${f.id}|${f.window}`;
      // The same window's reset may be given a few seconds apart.
      if (told.limits.some(([k, r]) => k === id && Math.abs(r - f.resetsAt) < 10 * MIN)) continue;
      told.limits = [...told.limits, [id, f.resetsAt]].slice(-KEEP);
      keep();
      const whose = !hideNames() && f.accounts && f.accounts.length ? ` (${f.accounts.map((a) => a.label).join(', ')})` : '';
      notify({ title: i18n.t(`budget.limit.${f.window}`), body: i18n.t('budget.limit.body', { in: about(left), tool: `${f.tool}${whose}` }) });
    }
  }

  function set(msg) {
    const s = spent();
    let bad = false;
    for (const span of ['day', 'week']) {
      if (!(span in msg)) continue;
      const v = parseAmount(msg[span]);
      if (v === undefined) {
        bad = true;
        continue;
      }
      if (v === saved(KEYS[span])) continue;
      settings.set(KEYS[span], v);
      // Against the new amount from here on: what is already past it shows in Settings, where the user is, and isn't news.
      if (v && s) {
        mark(span, s[span].key, levelOf(s[span].cost, v));
        keep();
      }
    }
    if (typeof msg.limits === 'boolean') settings.set('limitForecast', msg.limits);
    show(true);
    return bad ? { ...state(), bad: true } : state();
  }

  let timer = null;
  return {
    handles: (type) => type === 'budget' || type === 'budgetSet',
    /** The dashboard's requests: `budget`, how things stand; `budgetSet` { day, week, limits }: amounts as typed. */
    handle: (msg) => (msg.type === 'budgetSet' ? set(msg) : state()),
    tick() {
      try {
        look();
        show();
      } catch (e) {
        console.error('budget:', e);
      }
    },
    start() {
      if (timer) return;
      timer = setInterval(() => this.tick(), 15_000);
      if (timer.unref) timer.unref();
    },
    stop() {
      clearInterval(timer);
      timer = null;
    },
  };
}

module.exports = { createBudget, parseAmount, levelOf };

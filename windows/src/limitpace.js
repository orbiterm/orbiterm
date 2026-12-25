'use strict';
// When a usage limit fills at the pace of its recent use ("at this pace the limit runs out in about 40 min"), for the limits
// popover and the notice (budget.js). The engine hands over the limits as the top bar shows them (engine.js limitsByAI); a
// few readings of each 5-hour and weekly window are kept, and the pace is the line from the oldest recent one to the newest.
// It says nothing it can't tell: too few readings or too little used, a reading too old, a limit that starts over before it
// would fill, one whose reset isn't known. The readings (a time and a percentage each, no name) are kept across launches.
const fs = require('fs');
const path = require('path');

const MIN = 60_000;
const HOUR = 60 * MIN;
// `back`: how far the pace looks; `span` and `rise`: the least time and percentage points it needs in there; `stale`: a last
// reading older than this says nothing about now.
const WINDOWS = {
  fiveHour: { back: HOUR, span: 10 * MIN, rise: 3, stale: 10 * MIN },
  week: { back: 24 * HOUR, span: 6 * HOUR, rise: 3, stale: HOUR },
};
// Two resets this close are the same window's (a tool may give the time a little different each time).
const SAME = 10 * MIN;
// A reading's time this far ahead is a clock that was set back since.
const AHEAD = 2 * MIN;
const KEEP = 400;

/** When the window of `s` ({ resetsAt, r: [[time, pct], …], oldest first }) fills at its recent pace (ms), or null. */
function fillsAt(s, w, now) {
  const r = s.r, last = r[r.length - 1];
  if (!last || !(s.resetsAt > now) || last[1] >= 100) return null;
  if (now - last[0] > w.stale || last[0] - now > AHEAD) return null;
  const from = r.findIndex(([t]) => t >= last[0] - w.back);
  const first = r[from];
  // Three readings at least: two are one step, not a pace.
  if (r.length - from < 3 || last[0] - first[0] < w.span || last[1] - first[1] < w.rise) return null;
  const at = last[0] + ((100 - last[1]) * (last[0] - first[0])) / (last[1] - first[1]);
  if (at <= now || at >= s.resetsAt) return null;
  return Math.round(at / MIN) * MIN;
}

/** `file`: where the readings are kept (null: nowhere). `now`: the clock, a test's own. */
function createPace({ file = null, now = Date.now } = {}) {
  const series = new Map(); // "<pool>|<window>" -> { resetsAt, r }
  let savedAt = 0, writing = false, more = false, latest = [];
  try {
    const saved = file ? JSON.parse(fs.readFileSync(file, 'utf8')) : null;
    for (const [k, s] of Object.entries((saved && saved.series) || {})) {
      if (!s || !(s.resetsAt > now()) || !Array.isArray(s.r)) continue;
      const r = s.r.filter((x) => Array.isArray(x) && Number.isFinite(x[0]) && Number.isFinite(x[1]) && x[0] <= now() + AHEAD).slice(-KEEP);
      if (r.every((x, i) => !i || x[0] > r[i - 1][0])) series.set(k, { resetsAt: s.resetsAt, r });
    }
  } catch {}

  // Once a minute at most, and one write at a time: what comes meanwhile goes with one more.
  function save(again) {
    if (!file || (!again && now() >= savedAt && now() - savedAt < MIN)) return;
    if (writing) return void (more = true);
    writing = true;
    more = false;
    savedAt = now();
    for (const [k, s] of series) if (!(s.resetsAt > now() - 24 * HOUR)) series.delete(k);
    const text = JSON.stringify({ version: 1, series: Object.fromEntries(series) }), tmp = `${file}.${process.pid}.tmp`;
    fs.promises.mkdir(path.dirname(file), { recursive: true })
      .then(() => fs.promises.writeFile(tmp, text))
      .then(() => fs.promises.rename(tmp, file))
      .catch((e) => console.error('limit pace:', e.message))
      .then(() => {
        writing = false;
        if (more) save(true);
      });
  }

  function add(key, at, pct, resetsAt) {
    let s = series.get(key);
    const last = s && s.r[s.r.length - 1];
    // The same reading as before.
    if (last && last[0] === at && Math.abs(s.resetsAt - resetsAt) < SAME) return s;
    // Another window, one that was given back, or a clock set back: from the start.
    if (!s || Math.abs(s.resetsAt - resetsAt) >= SAME || (last && (at < last[0] || pct < last[1] - 2))) series.set(key, (s = { resetsAt, r: [] }));
    // A little less than before is another session's older reading: a limit only fills.
    else if (last && pct < last[1]) pct = last[1];
    s.resetsAt = resetsAt;
    const r = s.r, n = r.length;
    // The same percentage again only moves the time it was last seen at.
    if (n > 1 && r[n - 1][1] === pct && r[n - 2][1] === pct) r[n - 1][0] = at;
    else r.push([at, pct]);
    if (r.length > KEEP) r.splice(0, r.length - KEEP);
    save();
    return s;
  }

  return {
    /** The limits as the engine is about to send them: read, and `fillsAt` put on the windows it can be told for. */
    observe(pools) {
      latest = [];
      try {
        for (const p of pools) {
          // Cursor's is a month's, with no pace to tell by the hour.
          if (!p || p.monthly || !Number.isFinite(p.at) || p.at - now() > AHEAD) continue;
          for (const [k, w] of Object.entries(WINDOWS)) {
            const v = p[k];
            if (!v || !Number.isFinite(v.pct) || !(v.resetsAt > now())) continue;
            const s = add(`${p.id}|${k}`, p.at, v.pct, v.resetsAt);
            const at = fillsAt(s, w, now());
            if (at === null) continue;
            // A copy: the engine keeps its own object from one state to the next.
            p[k] = { ...v, fillsAt: at };
            latest.push({ id: p.id, tool: p.tool, accounts: p.accounts || null, group: p.name, window: k, fillsAt: at, resetsAt: v.resetsAt });
          }
        }
      } catch (e) {
        console.error('limit pace:', e.message);
      }
    },
    /** What the last look could tell: { id, tool, accounts, group, window, fillsAt, resetsAt }. */
    latest: () => latest,
  };
}

module.exports = { createPace, fillsAt, WINDOWS };

'use strict';
// budget.js, limitpace.js and ledger.js's `spent`: amounts as typed, one notice at 80% and one at 100% of a day's and a week's
// budget (over restarts, a new day or week, a clock set back, another time zone, a daylight saving night), and when a limit
// fills at its recent pace, or nothing where that can't be told.
//   node tests/budget.selfcheck.js
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'budget-selfcheck-'));
const i18n = require('../src/i18n');
let language = 'en';
i18n.init({ settings: { get: () => language, set() {} }, web: path.join(__dirname, '..', '..', 'mac', 'Resources', 'web') });
const { createBudget, parseAmount, levelOf } = require('../src/budget');
const { createPace, fillsAt, WINDOWS } = require('../src/limitpace');
const { createLedger } = require('../src/ledger');

const MIN = 60_000, HOUR = 60 * MIN, DAY = 24 * HOUR;

async function main() {
  // ---------- amounts ----------
  for (const [typed, want] of [['20', 20], [' $20 ', 20], ['12,50', 12.5], ['12.5', 12.5], ['1.000', 1000], ['1,234.5', 1234.5], ['1.234,50', 1234.5], ['.5', 0.5], ['0.125', 0.125], ['0,500', 0.5], ['', null], ['0', null], ['0,00', null], [null, null], [15, 15],
    ['abc', undefined], ['-5', undefined], ['1e9', undefined], ['12.345.6', 12345.6], ['1.23.4', undefined], ['99999999', undefined], [NaN, undefined], [{}, undefined], [true, undefined]]) {
    assert.strictEqual(parseAmount(typed), want, `amount ${JSON.stringify(typed)}`);
  }
  assert.deepStrictEqual([0, 7.99, 8, 9.999, 10, 25].map((c) => levelOf(c, 10)), [0, 0, 80, 80, 100, 100]);

  // ---------- thresholds, once each ----------
  // The settings live in a string, as on the disk: a "restart" reads them back.
  let disk = '{}';
  const settings = () => {
    const data = JSON.parse(disk);
    return { get: (k) => data[k], set: (k, v) => ((data[k] = v), (disk = JSON.stringify(data))) };
  };
  let figures = null, forecasts = [], clock = Date.parse('2026-06-10T12:00:00Z');
  let notices = [], pushes = [];
  const launch = (more) => createBudget({
    settings: settings(), spent: () => figures, pace: { latest: () => forecasts }, notify: (n) => notices.push(n), push: (s) => pushes.push(s), now: () => clock, ...more,
  });
  const at = (day, d, week, w, reading = false) => (figures = { day: { key: day, cost: d }, week: { key: week, cost: w }, reading });
  const told = () => notices.splice(0).map((n) => n.title);

  let b = launch();
  at('2026-06-10', 500, '2026-06-08', 900);
  b.tick();
  assert.deepStrictEqual([told(), pushes], [[], []], 'off until an amount is set');
  assert.deepStrictEqual(b.handle({ type: 'budget' }), { day: { budget: null, spent: 500 }, week: { budget: null, spent: 900 }, limits: false });

  at('2026-06-10', 1, '2026-06-08', 1);
  b.handle({ type: 'budgetSet', day: '10', week: '' });
  b.tick();
  assert.deepStrictEqual(told(), [], 'under 80%');
  at('2026-06-10', 8.3, '2026-06-08', 8.3);
  b.tick();
  b.tick();
  assert.deepStrictEqual(notices, [{ title: 'Day budget 83%', body: '$8.30 of $10 at API list prices, not your bill' }]);
  assert(notices.every((n) => n.body.length <= 60), 'the card cuts a longer one');
  told();
  b = launch();
  figures = null;
  b.tick(); // still reading the day's transcripts
  at('2026-06-10', 8.4, '2026-06-08', 8.4);
  b.tick();
  assert.deepStrictEqual(told(), [], 'a restart says it no second time');
  at('2026-06-10', 11, '2026-06-08', 11);
  b.tick();
  b = launch();
  b.tick();
  assert.deepStrictEqual(told(), ['Day budget reached'], '100% once, over a restart');

  // A new day starts over; past both at once is one notice; the clock back to yesterday says nothing.
  at('2026-06-11', 0.1, '2026-06-08', 11.1);
  b.tick();
  at('2026-06-11', 14, '2026-06-08', 25);
  b.tick();
  b.tick();
  assert.deepStrictEqual(told(), ['Day budget reached'], 'from under 80% past 100%: the one that counts');
  at('2026-06-10', 14, '2026-06-08', 25);
  b.tick();
  at('2026-06-11', 14, '2026-06-08', 25);
  b.tick();
  assert.deepStrictEqual(told(), [], 'a clock set back, or west across midnight, repeats nothing');

  // The week, and a week still being read.
  b.handle({ type: 'budgetSet', day: '', week: '100' });
  at('2026-06-12', 3, '2026-06-08', 85, true);
  b.tick();
  assert.deepStrictEqual(told(), [], 'a week not read yet waits');
  at('2026-06-12', 3, '2026-06-08', 85);
  b.tick();
  b.tick();
  assert.deepStrictEqual(told(), ['Week budget 85%'], 'and is told then, not lost');
  at('2026-06-15', 3, '2026-06-15', 3);
  b.tick();
  at('2026-06-17', 90, '2026-06-15', 120);
  b.tick();
  assert.deepStrictEqual(told(), ['Week budget reached'], 'a new week starts over');

  // Another amount: what's past it already isn't news, what comes is.
  b.handle({ type: 'budgetSet', week: '130' });
  b.tick();
  assert.deepStrictEqual(told(), [], '92% of the new amount, set by the user just now');
  at('2026-06-17', 100, '2026-06-15', 130);
  b.tick();
  assert.deepStrictEqual(told(), ['Week budget reached']);
  const before = disk;
  const bad = b.handle({ type: 'budgetSet', week: 'lots' });
  assert.deepStrictEqual([bad.bad, bad.week.budget, disk], [true, 130, before], 'no amount: nothing changes');
  b.handle({ type: 'budgetSet', limits: 'yes', day: undefined });
  assert.strictEqual(b.handle({ type: 'budget' }).limits, false, 'only true or false');
  // Settings written by hand, or broken.
  disk = JSON.stringify({ budgetDaily: 'x', budgetWeekly: -3, budgetTold: { day: 7, week: [[1, 2], null, ['a', 80]] } });
  b = launch();
  b.tick();
  assert.deepStrictEqual([told(), b.handle({ type: 'budget' }).week.budget], [[], null]);
  // Many days: only the last ones are remembered.
  disk = JSON.stringify({ budgetDaily: 1 });
  b = launch();
  for (let i = 0; i < 100; i++) {
    at(`d${i}`, 2, 'w', 2);
    b.tick();
  }
  assert.strictEqual(told().length, 100);
  assert.strictEqual(JSON.parse(disk).budgetTold.day.length, 32);

  // ---------- the limits' notice ----------
  disk = '{}';
  b = launch();
  const f = (min, resetsAt, more) => ({ id: 'claude', tool: 'Claude Code', accounts: null, window: 'fiveHour', fillsAt: clock + min * MIN, resetsAt, ...more });
  const reset = clock + 3 * HOUR;
  forecasts = [f(40, reset)];
  b.tick();
  assert.deepStrictEqual(told(), [], 'off until turned on');
  b.handle({ type: 'budgetSet', limits: true });
  forecasts = [f(90, reset)];
  b.tick();
  assert.deepStrictEqual(told(), [], 'not within the hour');
  forecasts = [f(41, reset)];
  b.tick();
  forecasts = [f(30, reset + 20_000)];
  b.tick();
  b = launch();
  b.tick();
  assert.deepStrictEqual(notices.splice(0), [{ title: '5-hour limit', body: 'runs out in about 40 min at this pace · Claude Code' }], 'once per window, over a restart');
  forecasts = [f(50, reset + 5 * HOUR)];
  b.tick();
  assert.strictEqual(told().length, 1, 'the next window is another');
  const named = { accounts: [{ label: 'Work' }], id: 'claude:x', window: 'week', fillsAt: clock + 20 * HOUR };
  language = 'tr';
  forecasts = [f(0, reset + 9 * DAY, named)];
  b.tick();
  assert.deepStrictEqual(notices.splice(0), [{ title: 'Haftalık limit', body: 'bu hızla yaklaşık 20 saat içinde biter · Claude Code (Work)' }]);
  b = launch({ hideNames: () => true });
  forecasts = [f(0, reset + 19 * DAY, named)];
  b.tick();
  assert.strictEqual(notices.length, 1);
  assert(!notices[0].body.includes('Work'), "streamer mode: no account's name");
  told();
  language = 'en';

  // ---------- the pace ----------
  const R = clock + 3 * HOUR;
  const s = (list, resetsAt = R) => ({ resetsAt, r: list.map(([min, pct]) => [clock - min * MIN, pct]) });
  const five = (list, resetsAt, now = clock) => {
    const v = fillsAt(s(list, resetsAt), WINDOWS.fiveHour, now);
    return v === null ? null : Math.round((v - clock) / MIN);
  };
  assert.strictEqual(five([[30, 40], [15, 55], [0, 70]]), 30, '1 point a minute, 30 to go');
  assert.strictEqual(five([[100, 0], [30, 40], [15, 55], [0, 70]]), 30, 'only the last hour counts');
  assert.strictEqual(five([]), null);
  assert.strictEqual(five([[30, 40], [0, 70]]), null, 'two readings are no pace');
  assert.strictEqual(five([[8, 40], [4, 55], [0, 70]]), null, 'under ten minutes');
  assert.strictEqual(five([[30, 68], [15, 69], [0, 70]]), null, 'hardly used');
  assert.strictEqual(five([[45, 40], [30, 55], [11, 70]]), null, 'a reading too old');
  assert.strictEqual(five([[30, 80], [15, 90], [0, 100]]), null, 'full already');
  assert.strictEqual(five([[30, 40], [15, 55], [0, 70]], clock + 29 * MIN), null, 'the reset comes first');
  assert.strictEqual(five([[30, 40], [15, 55], [0, 70]], 0), null, 'no reset known');
  assert.strictEqual(five([[30, 40], [15, 55], [0, 70]], R, clock - 5 * MIN), null, 'the clock was set back');
  assert.strictEqual(five([[30, 95], [15, 97], [8, 99.9]]), null, 'it should be full by now');

  // As the engine hands the limits over, state after state, and over a restart.
  const file = path.join(tmp, 'pace.json');
  let pace = createPace({ file, now: () => clock });
  const pool = (pct, more) => [{ id: 'claude', tool: 'Claude Code', name: 'claude', at: clock, fiveHour: { pct, resetsAt: R + (clock % 3) * 1000 }, week: { pct: 5, resetsAt: clock + 3 * DAY }, ...more }];
  let last;
  const run = (from, to, step = 1) => {
    for (let p = from; p <= to; p += step) {
      clock += MIN;
      last = pool(p);
      const own = last[0].fiveHour;
      pace.observe(last);
      pace.observe([{ ...last[0], fiveHour: own }]); // the same reading again
      assert(!('fillsAt' in own), "the engine's own object is left alone");
    }
  };
  run(20, 40);
  const left = () => Math.round((last[0].fiveHour.fillsAt - clock) / MIN);
  assert.strictEqual(left(), 60);
  assert.strictEqual(last[0].week.fillsAt, undefined, 'the week: too little to tell');
  assert.deepStrictEqual(pace.latest().map((x) => [x.id, x.window]), [['claude', 'fiveHour']]);
  await new Promise((r) => setTimeout(r, 100));
  assert(!/claude\.ai|@|Claude Code/.test(fs.readFileSync(file, 'utf8')), 'times and percentages only');
  pace = createPace({ file, now: () => clock });
  run(41, 42);
  assert.strictEqual(left(), 58, 'kept over a restart');
  // Given back, or another window: from the start.
  run(5, 6);
  assert.strictEqual(last[0].fiveHour.fillsAt, undefined);
  // Nothing to tell from: no reading's time, a monthly one, a clock behind the reading, junk.
  run(7, 30);
  assert(last[0].fiveHour.fillsAt);
  for (const more of [{ at: undefined }, { monthly: true }, { at: clock + HOUR }, { fiveHour: null, week: 'x' }, { fiveHour: { pct: NaN, resetsAt: R } }]) {
    const list = pool(31, more);
    pace.observe(list);
    assert(!(list[0].fiveHour && list[0].fiveHour.fillsAt), JSON.stringify(more));
  }
  // A week of steady use, a reading every half hour.
  pace = createPace({ now: () => clock });
  for (let i = 0; i <= 48; i++) {
    clock += 30 * MIN;
    last = [{ id: 'codex', tool: 'Codex', at: clock, week: { pct: 40 + i, resetsAt: Date.parse('2026-06-20T00:00:00Z') } }];
    pace.observe(last);
  }
  assert.strictEqual(Math.round((last[0].week.fillsAt - clock) / HOUR), 6, '2 points an hour, 12 to go');
  // A broken file is none.
  fs.writeFileSync(file, '{"series":{"a":{"resetsAt":9e15,"r":[["x"],null,[1,2],[1,3]]},"b":7}');
  createPace({ file }).observe([]);

  // ---------- the ledger's day and week ----------
  const zone = process.env.TZ;
  const book = (days) => {
    const p = path.join(tmp, `ledger-${Math.random()}.json`);
    fs.writeFileSync(p, JSON.stringify({ version: 1, frozenThrough: '2026-01-01', days: Object.fromEntries(Object.entries(days).map(([k, c]) => [k, { 'C:\\p': { opus: { c } } }])) }));
    return createLedger({ file: p });
  };
  const today = { 'C:\\p': { opus: { c: 1 }, haiku: { c: 0.5 } }, 'C:\\q': { opus: { c: 0.5 } } };
  try {
    // Berlin: the clocks go forward on Sunday 29 March 2026 and back on Sunday 25 October.
    process.env.TZ = 'Europe/Berlin';
    const L = book({ '2026-03-22': 1000, '2026-03-23': 10, '2026-03-28': 20, '2026-03-29': 40, '2026-10-18': 1000, '2026-10-19': 3, '2026-10-25': 5 });
    const day0 = (y, m, d) => new Date(y, m - 1, d).getTime();
    assert.deepStrictEqual(L.spent(day0(2026, 3, 29), today), { day: { key: '2026-03-29', cost: 2 }, week: { key: '2026-03-23', cost: 32 }, reading: false }, 'a 23-hour Sunday is its week’s');
    assert.deepStrictEqual(L.spent(day0(2026, 3, 30), today).week, { key: '2026-03-30', cost: 2 }, 'Monday starts over');
    assert.deepStrictEqual(L.spent(day0(2026, 10, 25), today).week, { key: '2026-10-19', cost: 5 }, 'a 25-hour Sunday');
    assert.deepStrictEqual(L.spent(day0(2026, 10, 26), {}).week, { key: '2026-10-26', cost: 0 });
    // The same moment further east is already the next day, with its own key.
    const t = Date.parse('2026-06-10T22:30:00Z');
    const start = () => new Date(t).setHours(0, 0, 0, 0);
    const west = L.spent(start(), today).day.key;
    process.env.TZ = 'Asia/Tokyo';
    assert.deepStrictEqual([west, L.spent(start(), today).day.key], ['2026-06-11', '2026-06-11']);
    process.env.TZ = 'America/New_York';
    assert.strictEqual(L.spent(start(), today).day.key, '2026-06-10');
    // Yesterday, as the engine counted it, until its transcripts are read.
    process.env.TZ = 'Europe/Istanbul';
    const M = book({});
    M.holdProvisional({ 'C:\\p': { opus: { c: 7 } } }, day0(2026, 6, 9));
    assert.strictEqual(M.spent(day0(2026, 6, 10), today).week.cost, 9);
  } finally {
    if (zone === undefined) delete process.env.TZ;
    else process.env.TZ = zone;
  }
  console.log('budget selfcheck: ok');
}

main().then(() => setTimeout(() => fs.rmSync(tmp, { recursive: true, force: true }), 200), (e) => {
  fs.rmSync(tmp, { recursive: true, force: true });
  console.error(e);
  process.exit(1);
});

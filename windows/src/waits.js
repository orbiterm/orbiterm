'use strict';
// Every session waiting for the user in one list on the dashboard (web/waits.js), oldest first, with what each asks in
// full, and Allow / Deny for the ones that can be answered from there.
//
// Answering types into a terminal, so nothing here trusts what it saw a moment ago. A session can be answered only when
// it runs in one of the app's own terminals, the prompt on that terminal's screen is one promptscreen.js knows line by
// line, and it asks about exactly one call of the session's own records, whose whole text is on that screen. The page gets
// a token for that very prompt; an answer names the token, and just before the key goes out all of it is read again and
// must be the same, with nothing printed since. The key is the number the screen gives the plain "Yes" or the plain "No".
// A token works once, whatever comes of it; a prompt that just came can't be answered for a moment (the key was meant for
// the one before); and every answer spends a key press or click of the user's own, which the app sees itself. When any of
// it can't be told, only "Open terminal" is left.
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');
const { readPrompt, shows, fold } = require('./promptscreen');
const { readRecords, subagentFiles, openCalls, askOf, codexAsk } = require('./sessionrecords');

const ARM_MS = 600; // how long a prompt has been on the page before it can be answered
const PRESS_MS = 1500; // how long a key press or click counts for an answer
const TOKEN = /^[0-9a-f]{32}$/;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * deps: engine (live, transcriptPath), terminals (has, write), page(id) (the terminal's webContents, or null), held(id)
 * (its keys are kept back for a moment, an account switch), streamer, codexDir (codexhooks.js's `dir`), ipcMain,
 * push(json), typed(id) (Clean Up's idle time), now (tests).
 */
function createWaits({ engine, terminals, page, held = () => false, streamer, codexDir, ipcMain, push, typed = () => {}, now = Date.now }) {
  // ---------- the terminal's screen ----------
  // How often each terminal was printed to or typed in: a screen read counts only while this stands still.
  const moves = new Map();
  const touched = (id) => moves.set(id, (moves.get(id) || 0) + 1);
  const asked = new Map(); // rid -> { wc, done }
  let rids = 0;
  ipcMain.on('term:rows', (e, m) => {
    const w = m && asked.get(String(m.rid));
    if (!w || w.wc !== e.sender) return;
    asked.delete(String(m.rid));
    w.done(Array.isArray(m.rows) && m.rows.length <= 1000 && m.rows.every((r) => typeof r === 'string') ? m.rows : null);
  });
  function rowsOf(id) {
    const wc = page(id);
    if (!wc || wc.isDestroyed() || wc.isLoadingMainFrame()) return Promise.resolve(null);
    const rid = String(++rids);
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        asked.delete(rid);
        resolve(null);
      }, 2000);
      asked.set(rid, { wc, done: (rows) => (clearTimeout(timer), resolve(rows)) });
      wc.send('term:rows', rid);
    });
  }
  /** What terminal `id` shows, with nothing printed while it was read: { rows, move }, or null. */
  async function screenOf(id) {
    for (let i = 0; i < 6; i++) {
      const move = moves.get(id) || 0;
      const rows = await rowsOf(id);
      if (!rows) return null;
      if ((moves.get(id) || 0) === move) return { rows, move };
      await sleep(40);
    }
    return null;
  }

  // ---------- what a session asks ----------
  const calls = new Map(); // transcript -> { key, list }: read again only once it changed
  async function claudeCalls(sid) {
    const file = engine.transcriptPath(sid);
    if (!file) return [];
    const files = [file, ...(await subagentFiles(file, now() - 3 * 3_600_000))];
    const out = [];
    for (const f of files) {
      let key;
      try {
        const st = fs.statSync(f);
        key = `${st.size}:${st.mtimeMs}`;
      } catch {
        continue;
      }
      let c = calls.get(f);
      if (!c || c.key !== key) calls.set(f, (c = { key, list: openCalls(await readRecords(f)) }));
      out.push(...c.list);
    }
    if (calls.size > 200) calls.clear();
    // A subagent's own call is open for as long as it runs: it asks nothing itself, what it runs does.
    const rest = out.filter((c) => c.name !== 'Agent' && c.name !== 'Task');
    return (rest.length ? rest : out).sort((a, b) => a.t - b.t);
  }

  const live = (sid) => engine.live().find((s) => s.sessionId === sid);
  const answered = new Set(); // calls a key went out for: never a second one

  /**
   * A waiting session read now: { asks, partial, others, why, call, prompt, key, move }. `why` says why it can only be
   * answered in its terminal; without it, `key` is the prompt's own, the same as long as the prompt is.
   */
  async function inspect(s) {
    const ours = typeof s.tab === 'string' && terminals.has(s.tab);
    if (s.ai) {
      const conv = typeof s.convId === 'string' && /^[A-Za-z0-9._-]{1,128}$/.test(s.convId) ? s.convId : null;
      const ask = s.name === 'Codex' && conv && codexDir ? codexAsk(path.join(codexDir, `${conv}.json`)) : null;
      if (ask) return { asks: [ask], why: ours ? 'tool' : 'elsewhere' };
      return { asks: [{ type: 'said', text: said(s) }], partial: true, why: ours ? 'tool' : 'elsewhere' };
    }
    const open = await claudeCalls(s.sessionId);
    const all = { asks: open.length ? open.map((c) => askOf(c.name, c.input)) : [{ type: 'said', text: said(s) }], partial: !open.length, several: open.length > 1 };
    if (!ours) return { ...all, why: 'elsewhere' };
    if (held(s.tab)) return { ...all, why: 'moving' };
    const screen = await screenOf(s.tab);
    if (!screen) return { ...all, why: 'unread' };
    const prompt = readPrompt(screen.rows);
    if (!prompt) return { ...all, why: open.length === 1 && open[0].name === 'AskUserQuestion' ? 'question' : 'unknown' };
    const hits = open.filter((c) => c.name === prompt.tool && shows(prompt.body, c.input.command) && fold(typeof c.input.description === 'string' ? c.input.description : '') === prompt.about);
    if (hits.length !== 1) return { ...all, why: 'mismatch' };
    const call = hits[0];
    const one = { asks: [askOf(call.name, call.input)], others: open.length - 1, notes: prompt.notes, call, prompt, move: screen.move };
    if (answered.has(call.id)) return { ...one, why: 'sent' };
    const key = crypto.createHash('sha256')
      .update(JSON.stringify([s.sessionId, s.pid, s.tab, call.id, call.input.command, prompt.about, prompt.notes, prompt.options])).digest('hex');
    return { ...one, key };
  }
  // The engine's own words for a wait ("approval: …"), without the prefix; they can be cut short.
  const said = (s) => String(s.waitingFor || s.actionLabel || '').replace(/^(approval|question): /, '');

  // ---------- the tokens ----------
  const tokens = new Map(); // session -> { token, key, at, used }
  function tokenFor(sid, key) {
    const t = tokens.get(sid);
    if (t && t.key === key && !t.used) return t.token;
    const token = crypto.randomBytes(16).toString('hex');
    tokens.set(sid, { token, key, at: now(), used: false });
    return token;
  }

  // ---------- the user's own presses, as the app sees them ----------
  let press = 0;
  /** Follows the dashboard page's input: an answer needs a press of the user's, and one press answers one. */
  function watch(wc) {
    wc.on('input-event', (_e, i) => {
      if (!i) return;
      const again = Array.isArray(i.modifiers) && i.modifiers.some((m) => String(m).toLowerCase() === 'isautorepeat');
      if ((i.type === 'mouseUp' || i.type === 'keyDown' || i.type === 'rawKeyDown') && !again) press = now();
    });
  }
  const spend = () => {
    const ok = press > 0 && now() - press <= PRESS_MS;
    press = 0;
    return ok;
  };

  // ---------- the list ----------
  function shown(s, x) {
    const on = !!(streamer && streamer.on);
    const folder = path.basename(String(s.cwd || '').replace(/[\\/]+$/, '')) || String(s.cwd || '');
    const base = {
      id: s.sessionId, tool: s.ai ? s.name : 'Claude Code', since: s.statusSince || 0, here: typeof s.tab === 'string' && terminals.has(s.tab),
      name: on ? streamer.name(s.name) : s.name || '', title: on ? streamer.fake('title', s.title) : s.title || '', project: on ? streamer.project(s.cwd) : folder,
    };
    // Made-up names (streamer mode): what is asked is made up too, and nobody can answer what they can't read.
    if (on) return { ...base, asks: [{ type: 'said', text: streamer.fake('wait', said(s) || s.sessionId).replace(/^(approval|question): /, '') }], partial: false, why: 'streamer' };
    const out = { ...base, asks: x.asks, partial: !!x.partial, several: !!x.several, others: x.others || 0, notes: x.notes || '' };
    if (x.why) return { ...out, why: x.why };
    return { ...out, token: tokenFor(s.sessionId, x.key), answers: { allow: `${x.prompt.allow}. ${x.prompt.options[x.prompt.allow - 1]}`, deny: `${x.prompt.deny}. ${x.prompt.options[x.prompt.deny - 1]}` } };
  }
  async function list() {
    const waiting = engine.live().filter((s) => s.status === 'waiting').sort((a, b) => (a.statusSince || 0) - (b.statusSince || 0));
    const out = await Promise.all(waiting.map(async (s) => shown(s, streamer && streamer.on ? {} : await inspect(s))));
    const here = new Set(waiting.map((s) => s.sessionId));
    for (const sid of [...tokens.keys()]) if (!here.has(sid)) tokens.delete(sid);
    return out;
  }

  // Read while the window is open, once a second and with every state of the engine; nothing runs while it's closed.
  let open = false, timer = null, busy = false, again = false, last = '';
  async function refresh(force) {
    if (!open) return;
    if (busy) return void (again = true);
    busy = true;
    try {
      const json = JSON.stringify({ items: await list() });
      if (open && (force || json !== last)) push((last = json));
    } catch (e) {
      console.error('waits:', e.message);
    } finally {
      busy = false;
      if (again) {
        again = false;
        setImmediate(refresh);
      }
    }
  }
  function show(on) {
    open = on === true;
    clearInterval(timer);
    timer = null;
    if (!open) return tokens.clear();
    last = '';
    timer = setInterval(refresh, 1000);
    if (timer.unref) timer.unref();
    refresh(true);
  }

  // ---------- an answer ----------
  const typing = new Set(); // terminals an answer is on its way to
  /**
   * The page's answer to what it shows: { sid, token, choice }. { ok: true } once the prompt has left the screen,
   * { ok: true, unsure: true } when the key went out and it's still there, else { ok: false, why } with nothing typed.
   */
  async function answer(msg) {
    const no = (why) => ({ ok: false, why });
    const { sid, token, choice } = msg || {};
    if (typeof sid !== 'string' || typeof token !== 'string' || !TOKEN.test(token) || (choice !== 'allow' && choice !== 'deny')) return no('changed');
    if (!spend()) return no('press');
    const t = tokens.get(sid);
    if (!t || t.token !== token || t.used) return no('changed');
    if (streamer && streamer.on) return no('streamer');
    if (now() - t.at < ARM_MS) return no('fresh');
    const s = live(sid);
    if (!s || s.status !== 'waiting' || !s.tab || typing.has(s.tab)) return no('changed');
    t.used = true;
    typing.add(s.tab);
    try {
      const x = await inspect(s);
      if (x.why || x.key !== t.key) return no('changed');
      // From here to the key nothing waits: what was read is what is answered.
      const cur = live(sid);
      if (!cur || cur.status !== 'waiting' || cur.tab !== s.tab || cur.pid !== s.pid) return no('changed');
      if (!terminals.has(s.tab) || held(s.tab) || (moves.get(s.tab) || 0) !== x.move || (streamer && streamer.on)) return no('changed');
      const n = x.prompt[choice];
      if (!Number.isInteger(n) || n < 1 || n > 9) return no('changed');
      answered.add(x.call.id);
      if (answered.size > 500) answered.delete(answered.values().next().value);
      typed(s.tab);
      touched(s.tab);
      terminals.write(s.tab, String(n));
      for (let i = 0; i < 12; i++) {
        await sleep(200);
        const after = await screenOf(s.tab);
        const p = after && readPrompt(after.rows);
        if (after && !(p && p.tool === x.prompt.tool && shows(p.body, x.call.input.command))) return { ok: true };
      }
      return { ok: true, unsure: true };
    } finally {
      typing.delete(s.tab);
      refresh(true);
    }
  }

  return { touched, watch, show, answer, list, refresh: () => refresh(false) };
}

module.exports = { createWaits, ARM_MS };

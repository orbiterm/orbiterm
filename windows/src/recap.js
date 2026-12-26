'use strict';
// "While you were away": what each AI session did since a moment, from its own records on this PC, for the dashboard's
// window (web/waits.js). Plain rules over plain records: no AI is asked and nothing leaves the PC. It is read when the
// window opens; until then this only keeps when the user was last away, and which sessions moved meanwhile, so that the
// dashboard can offer it with a quiet line. Nothing here opens, raises or focuses anything.
const fsp = require('fs/promises');
const path = require('path');
const { readRecords, subagentFiles, promptOf, interrupted, blocks, isObj } = require('./sessionrecords');
const { commandFiles } = require('./shellfiles');

const AWAY_MS = 5 * 60_000; // away from the keyboard this long: there's something to catch up on
const HIDDEN_MS = 15 * 60_000; // the app out of sight this long while the user worked elsewhere
const MAX_READ = 256 << 20;
const MOST_SAVED = 40; // chats that ended before the app started, the newest ones
const DAY = 86_400_000;

// ---------- a command's kind and end ----------
const TEST = [
  /^(npm|pnpm|yarn|bun)( run)? (test|t)\b/, /^(npm|pnpm|yarn|bun) run [\w:.-]*\b(test|check|selfcheck|e2e|spec)\b/, /^(npx |pnpm (exec|dlx) |bunx |yarn )?(vitest|jest|mocha|ava|cypress run|playwright test)\b/,
  /^node (--test\b|\S*[./\\](test|spec|selfcheck)\.[cm]?js\b)/, /^deno test\b/, /^(python[\d.]*|py) -m (pytest|unittest)\b/, /^(uv run |poetry run )?(pytest|tox|nox)\b/, /^go test\b/, /^cargo (test|nextest)\b/,
  /^dotnet test\b/, /^swift test\b/, /^(mvn|\.?[\\/]?mvnw)\b.*\b(test|verify)\b/, /^(gradle|\.?[\\/]?gradlew(\.bat)?)\b.*\b(test|check)\b/, /^(bundle exec )?(rspec|rake test)\b/, /^(\.?[\\/]?vendor[\\/]bin[\\/])?(phpunit|pest)\b/,
  /^php artisan test\b/, /^(ctest|make (test|check))\b/, /^flutter test\b/,
];
/** Whether a command runs tests: one of its parts is a test runner (`cd x && npm test`), not a word in another's. */
const isTest = (command) => split(command).some((p) => runsTests(p.text));
const runsTests = (part) => {
  const words = part.trim().replace(/^[({]\s*/, '').replace(/^(\w+=\S+\s+)+/, '').replace(/^timeout (-\S+ )*\S+ /, '').replace(/^(\w+)\.cmd\b/, '$1').replace(/\s+/g, ' ');
  // Asked for its help, its version or a list, a runner runs no test.
  return TEST.some((re) => re.test(words)) && !/ (--version|--help|--collect-only|--co|--listTests|--list)(?=[ =)]|$)/.test(words);
};
// A command's parts, each with what joins it to the one before (`by`) and whether it's left running (`bg`); what is
// written in quotes, a comment or a here-document isn't run.
function split(command) {
  const text = String(command);
  // A file written whole on the command line, most likely; not worth holding the app up for.
  if (text.length > 256 << 10) return [];
  const bare = text.replace(/\\\r?\n/g, ' ')
    .replace(/(?<!<)<<-?[ \t]*(['"]?)([A-Za-z_]\w*)\1([^\n]*)\n[^]*?(\n[ \t]*\2(?=[ \t\r]*(\n|$))|$)/g, ' $3')
    .replace(/'[^']*'|"(?:[^"\\]|\\.)*"|(^|[\s;&|(])#[^\n]*/gm, (q, before) => (before !== undefined ? before : /[\s|;&<>#]/.test(q) ? '""' : q.slice(1, -1)));
  const out = [];
  let by = '', at = 0;
  for (const m of [...bare.matchAll(/&&|\|\||[;\n|]|(?<![>&])&(?![&>])/g), { 0: '', index: bare.length }]) {
    const part = bare.slice(at, m.index).trim();
    if (part) {
      out.push({ text: part, by, bg: m[0] === '&' });
      by = m[0];
    } else if (m[0] !== '\n') by = m[0];
    at = m.index + m[0].length;
  }
  return out;
}
/** What a command's end ('ok', 'failed' …) says of the tests it ran: the same, or 'unknown' where it can be another part's. */
function testedOf(command, end) {
  if (end !== 'ok' && end !== 'failed') return end;
  const parts = split(command);
  const at = parts.findLastIndex((p) => runsTests(p.text));
  if (at < 0 || parts[at].bg) return 'unknown';
  const after = parts.slice(at + 1).map((p) => p.by);
  if (end === 'ok') return parts[at].by !== '||' && after.every((by) => by === '&&') && !parts.at(-1).bg ? 'ok' : 'unknown';
  // Failed: the tests, when nothing comes after them and nothing before could have stopped it.
  let k = at;
  while (k > 0 && parts[k].by === '&&' && /^(cd|pushd|export|set|source|\.|Set-Location)\s/.test(parts[k - 1].text)) k--;
  return !after.length && parts[k].by !== '&&' && parts[k].by !== '|' ? 'failed' : 'unknown';
}
const textOf = (c) => (typeof c === 'string' ? c : Array.isArray(c) ? c.filter(isObj).map((b) => (typeof b.text === 'string' ? b.text : '')).join('\n') : '');
/** How a call ended: 'ok' | 'failed' | 'denied' | 'unknown'. */
function endOf(result, command, background) {
  if (!result) return 'unknown';
  const text = textOf(result.content);
  if (result.is_error === true) return /^(The user doesn't want to|Permission to use|\[Request interrupted)/.test(text.trim()) ? 'denied' : 'failed';
  return background ? 'unknown' : 'ok';
}

// A tool's result can be long: how it ended is told at its start. The rest isn't kept.
function slimClaude(rec) {
  delete rec.toolUseResult;
  for (const b of blocks(rec, 'tool_result')) b.content = textOf(b.content).slice(0, 400);
  return rec;
}

const blank = () => ({ cut: false, asked: '', askedAt: 0, prompts: 0, reply: '', replyAt: 0, end: '', files: new Map(), commands: [], open: [], tokensIn: 0, tokensOut: 0, cost: 0, priced: true, last: 0, editedAt: 0 });

function touch(sum, file, kind, t, add = 0, del = 0) {
  const key = process.platform === 'win32' ? file.toLowerCase() : file;
  const f = sum.files.get(key) || { path: file, add: 0, del: 0, shell: true };
  f.add += add;
  f.del += del;
  if (kind === 'edit') f.shell = false;
  sum.files.set(key, f);
  sum.editedAt = Math.max(sum.editedAt, t);
}
const count = (s) => (typeof s === 'string' && s ? s.replace(/\n$/, '').split('\n').length : 0);

/** Adds a Claude transcript's records since `since` to `sum`; `sub`: a subagent's, whose words are not the session's. */
function addClaude(sum, records, { since, cwd, costOf, sub = false }) {
  const results = new Map(), usage = new Map();
  for (const rec of records) for (const b of blocks(rec, 'tool_result')) results.set(b.tool_use_id, { ...b, t: Date.parse(rec.timestamp) || 0 });
  for (const rec of records) {
    const t = Date.parse(rec.timestamp) || 0;
    if (t < since) continue;
    if (rec.type === 'user') {
      sum.last = Math.max(sum.last, t);
      if (sub) continue;
      const p = promptOf(rec);
      if (p) {
        sum.prompts++;
        sum.asked = p;
        sum.askedAt = t;
        sum.end = '';
      } else if (interrupted(rec)) sum.end = 'interrupted';
      continue;
    }
    if (rec.type !== 'assistant' || !isObj(rec.message)) continue;
    sum.last = Math.max(sum.last, t);
    const error = rec.isApiErrorMessage === true;
    const say = blocks(rec, 'text').map((b) => (typeof b.text === 'string' ? b.text : '')).join('\n').trim();
    if (!sub && say) {
      sum.reply = say;
      sum.replyAt = t;
      sum.end = error ? 'error' : '';
    }
    // One message is written in several records with the same usage: the newest counts, once.
    const u = rec.message.usage;
    if (!error && isObj(u) && rec.message.model !== '<synthetic>') usage.set(rec.message.id || rec.uuid || `${t}`, { model: rec.message.model, u });
    for (const b of blocks(rec, 'tool_use')) {
      const i = isObj(b.input) ? b.input : {};
      const res = results.get(b.id);
      const at = res ? res.t : t;
      const command = (b.name === 'Bash' || b.name === 'PowerShell') && typeof i.command === 'string' ? i.command : null;
      const end = endOf(res, command || '', i.run_in_background === true);
      if (command !== null) {
        if (!res) sum.open.push(command);
        else {
          sum.commands.push({ text: command, end, test: isTest(command), tested: isTest(command) ? testedOf(command, end) : '', t: at, code: Number((/^Exit code (\d+)/.exec(textOf(res.content).trim()) || [])[1]) || 0 });
          if (end !== 'denied') for (const f of commandFiles(command, typeof rec.cwd === 'string' && rec.cwd ? rec.cwd : cwd)) touch(sum, f, 'shell', at);
        }
        continue;
      }
      if (!res || res.is_error === true) continue;
      const file = b.name === 'NotebookEdit' ? i.notebook_path : i.file_path;
      if (typeof file !== 'string' || !file) continue;
      if (b.name === 'Edit') touch(sum, file, 'edit', at, count(i.new_string), count(i.old_string));
      else if (b.name === 'MultiEdit') for (const e of Array.isArray(i.edits) ? i.edits.filter(isObj) : []) touch(sum, file, 'edit', at, count(e.new_string), count(e.old_string));
      else if (b.name === 'Write') touch(sum, file, 'edit', at, count(i.content));
      else if (b.name === 'NotebookEdit') touch(sum, file, 'edit', at, count(i.new_source));
    }
  }
  for (const { model, u } of usage.values()) {
    const n = (k) => Number(u[k]) || 0;
    sum.tokensIn += n('input_tokens') + n('cache_read_input_tokens') + n('cache_creation_input_tokens');
    sum.tokensOut += n('output_tokens');
    sum.cost += costOf(model, u);
  }
  return sum;
}

/** The same from a Codex log. `codex`: engine.js's readers of its calls ({ call, ok, changes }). */
function addCodex(sum, records, { since, cwd, codex }) {
  let dir = cwd, total = '';
  const outputs = new Map(), said = new Set();
  sum.priced = false; // its log has no price
  for (const r of records) if (r.type === 'response_item' && isObj(r.payload) && String(r.payload.type).endsWith('_call_output')) outputs.set(r.payload.call_id, r.payload.output);
  const words = (p) => (p.item && Array.isArray(p.item.content) ? p.item.content.map((c) => c && c.text).find(Boolean) : p.message);
  for (const r of records) {
    const p = isObj(r.payload) ? r.payload : {};
    const t = Date.parse(r.timestamp) || 0;
    if ((r.type === 'session_meta' || r.type === 'turn_context') && typeof p.cwd === 'string' && p.cwd) dir = p.cwd;
    if (t < since) continue;
    if (r.type === 'event_msg') {
      const kind = p.type === 'item_completed' && p.item ? p.item.type : p.type;
      const text = String(words(p) || '').trim();
      if (kind === 'task_started') said.clear();
      if ((kind === 'UserMessage' || kind === 'user_message') && text && !said.has(`in:${text}`)) {
        said.add(`in:${text}`);
        sum.prompts++;
        sum.asked = text;
        sum.askedAt = t;
        sum.end = '';
      } else if ((kind === 'AgentMessage' || kind === 'agent_message') && text) {
        sum.reply = text;
        sum.replyAt = t;
        sum.end = '';
      } else if (kind === 'turn_aborted') sum.end = 'interrupted';
      else if (kind === 'token_count' && isObj(p.info) && isObj(p.info.last_token_usage)) {
        const mark = JSON.stringify(p.info.total_token_usage || t);
        if (mark !== total) {
          sum.tokensIn += Number(p.info.last_token_usage.input_tokens) || 0;
          sum.tokensOut += Number(p.info.last_token_usage.output_tokens) || 0;
        }
        total = mark;
      } else continue;
      sum.last = Math.max(sum.last, t);
    } else if (r.type === 'response_item' && typeof p.type === 'string' && p.type.endsWith('_call') && p.type !== 'web_search_call') {
      sum.last = Math.max(sum.last, t);
      const call = codex.call(p.name || p.type, p, t);
      const done = outputs.has(p.call_id);
      const ok = done && codex.ok(outputs.get(p.call_id));
      const { files, shell } = codex.changes(p, dir);
      if (call.c === 'bash') {
        if (!done) sum.open.push(call.l);
        else {
          // The command whole: its label is cut, and on one line. With no exit code it still runs, or nothing says how it went.
          const text = codex.command(p) || call.l, code = codex.exit(outputs.get(p.call_id));
          const end = code === null ? 'unknown' : code ? 'failed' : 'ok', test = isTest(text);
          sum.commands.push({ text, end, test, tested: test ? testedOf(text, end) : '', t, code: 0 });
        }
      }
      if (done && ok) for (const f of files) touch(sum, f, 'edit', t);
      if (done) for (const f of shell) touch(sum, f, 'shell', t);
    }
  }
  return sum;
}

/** What to do next with a session: a rule's name, for the page to say. */
function nextOf(s, sum) {
  if (s.status === 'waiting') return 'answer';
  if (s.status === 'busy') return 'working';
  if (sum.end === 'error') return 'retry';
  if (sum.end === 'interrupted') return 'interrupted';
  // Each test command by its last run: one that failed and then passed is fine.
  const runs = new Map();
  for (const c of [...sum.commands].sort((a, b) => a.t - b.t)) if (c.test && c.tested !== 'denied') runs.set(c.text, c);
  const tests = [...runs.values()];
  if (tests.some((c) => c.tested === 'failed')) return 'tests';
  if (sum.files.size) return tests.some((c) => c.tested === 'ok' && c.t >= sum.editedAt) ? 'review' : 'reviewUntested';
  return s.status === 'ended' ? 'ended' : 'reply';
}

/**
 * deps: engine (live, transcriptPath, otherLog), tools (engine.js's costOf, seekTime, trim, redact, codexCall,
 * codexCommand, codexExit, codexOk, codexChanges), streamer, push(json) (the offer, or null), saved() (the chats list's Claude and Codex chats, newest first:
 * { id, tool, title, cwd, path, mtime }), hides(id) (a chat the user deleted or archived), now (tests).
 */
function createRecap({ engine, tools, streamer, push, saved = () => [], hides = () => false, now = Date.now }) {
  // ---------- when the user was away ----------
  const seen = new Map(); // session -> its last state here: one that ended is told about too
  let away = null; // { since }
  let hiddenAt = 0;
  let last = null; // the last time away: { since, until }
  let offer = null;
  const locked = new Set(); // 'lock', 'sleep': a PC that wakes up can still be locked

  /** The engine's sessions, as each state has them. */
  function sessions(list) {
    const t = now(), here = new Set();
    for (const s of list) {
      here.add(s.sessionId);
      const was = seen.get(s.sessionId);
      const moved = !was || was.s.status !== s.status || was.s.statusSince !== s.statusSince;
      seen.set(s.sessionId, { s, at: moved ? t : was.at, gone: 0 });
    }
    for (const [id, v] of seen) {
      if (here.has(id)) continue;
      if (!v.gone) Object.assign(v, { gone: t, at: t });
      else if (t - v.gone > DAY) seen.delete(id);
    }
  }
  /** Asked every two seconds: the seconds without input, and whether the dashboard or a terminal of the app is on screen. */
  function tick(idle, visible) {
    const t = now();
    if (locked.size) return;
    if (!away && idle * 1000 >= AWAY_MS) away = { since: t - idle * 1000 };
    if (away && idle * 1000 < AWAY_MS) return back(away.since);
    if (away) return;
    if (!visible) hiddenAt ||= t;
    else if (hiddenAt) {
      const since = hiddenAt;
      hiddenAt = 0;
      if (t - since >= HIDDEN_MS) back(since);
    }
  }
  /** The PC is locked or asleep (`why`: 'lock' or 'sleep'), or not any more. */
  function setLocked(why, on) {
    if (on) {
      locked.add(why);
      away ||= { since: now() };
      return;
    }
    locked.delete(why);
    if (!locked.size && away && now() - away.since < AWAY_MS) away = null;
  }
  function back(since) {
    away = null;
    hiddenAt = 0;
    last = { since, until: now() };
    // Something ended, asks, or finished its turn meanwhile: else there's nothing to say.
    const n = [...seen.values()].filter((v) => v.at >= since && (v.gone || v.s.status !== 'busy')).length;
    set(n ? { ...last, n } : null);
  }
  function set(o) {
    offer = o;
    pushOffer();
  }
  const pushOffer = () => push(JSON.stringify(offer));

  // ---------- the recap ----------
  async function read(sum, file, since, slim) {
    let from = 0;
    try {
      const { size } = await fsp.stat(file);
      if (size > 2 << 20) from = await tools.seekTime(file, size, since);
    } catch {
      return [];
    }
    const records = await readRecords(file, { from, max: MAX_READ, trim: tools.trim, slim });
    if (records.cut) sum.cut = true;
    return records;
  }

  async function one(s, since) {
    const sum = blank();
    let known = true;
    if (!s.ai) {
      const file = s.log || engine.transcriptPath(s.sessionId);
      if (file) {
        addClaude(sum, await read(sum, file, since, slimClaude), { since, cwd: s.cwd, costOf: tools.costOf });
        for (const f of await subagentFiles(file, since)) addClaude(sum, await read(sum, f, since, slimClaude), { since, cwd: s.cwd, costOf: tools.costOf, sub: true });
      }
    } else if (s.name === 'Codex') {
      const file = engine.otherLog(s.sessionId) || s.log;
      if (file) addCodex(sum, await read(sum, file, since), { since, cwd: s.cwd, codex: { call: tools.codexCall, command: tools.codexCommand, exit: tools.codexExit, ok: tools.codexOk, changes: tools.codexChanges } });
    } else known = false; // no records of its own that say more than its state
    return { sum, known };
  }

  const cut = (text, n) => {
    const s = String(text).trim();
    return s.length > n ? `${s.slice(0, n).trimEnd()}…` : s;
  };
  const clean = (text, n) => cut(tools.redact(String(text || '')), n);

  function shown(s, sum, known, since) {
    const on = !!(streamer && streamer.on);
    const fake = (kind, v) => (v ? streamer.fake(kind, v) : '');
    const where = (f) => {
      const r = s.cwd ? path.relative(s.cwd, f) : f;
      return r && !r.startsWith('..') && !path.isAbsolute(r) ? r : f;
    };
    const folder = path.basename(String(s.cwd || '').replace(/[\\/]+$/, '')) || String(s.cwd || '');
    const what = String(s.waitingFor || s.actionLabel || '').replace(/^(approval|question): /, '');
    const bad = sum.commands.filter((c) => c.end === 'failed');
    const tests = sum.commands.filter((c) => c.test && c.tested !== 'denied');
    const asked = sum.asked || s.prompt || '';
    return {
      id: s.sessionId, tool: s.ai ? s.name : 'Claude Code', status: s.status, here: s.status !== 'ended',
      name: on ? streamer.name(s.name) : s.name || '', title: on ? fake('title', s.title) : s.title || '', project: on ? streamer.project(s.cwd) : folder,
      known, cut: sum.cut, asked: on ? fake('title', asked) : clean(asked, 600), before: !sum.asked, prompts: sum.prompts,
      waits: s.status !== 'waiting' ? '' : on ? fake('wait', what || s.sessionId).replace(/^(approval|question): /, '') : clean(what, 600),
      reply: on ? fake('reply', sum.reply) : clean(sum.reply, 900), end: sum.end,
      files: [...sum.files.values()].map((f) => ({ path: on ? fake('file', f.path) : where(f.path), add: f.add, del: f.del, shell: f.shell })),
      commands: sum.commands.length, denied: sum.commands.filter((c) => c.end === 'denied').length,
      failed: bad.slice(-5).reverse().map((c) => ({ text: on ? fake('cmd', c.text) : clean(c.text, 300), code: c.code, test: c.test })), failedN: bad.length,
      tests: { n: tests.length, failed: tests.filter((c) => c.tested === 'failed').length, unknown: tests.filter((c) => c.tested === 'unknown').length },
      tokensIn: sum.tokensIn, tokensOut: sum.tokensOut, cost: sum.priced ? sum.cost : null,
      last: Math.max(sum.last, s.status === 'ended' ? s.endedAt || 0 : 0), since, next: nextOf(s, sum),
    };
  }

  /** The window's answer: { since, until, away, items, quiet }. `span`: 'away' (the last time away), '1h', '4h' or 'day'. */
  async function get(span) {
    const t = now();
    const hours = { '1h': 1, '4h': 4, day: 24 }[span];
    const range = !hours && last ? last : { since: t - (hours || 1) * 3_600_000, until: t };
    const live = engine.live();
    const ids = new Set(live.map((s) => s.sessionId));
    const all = [...live, ...[...seen.values()].filter((v) => v.gone >= range.since && !ids.has(v.s.sessionId) && !hides(v.s.sessionId) && !hides(v.s.convId)).map((v) => ({ ...v.s, status: 'ended', endedAt: v.gone, waitingFor: null }))];
    // Those that ended before the app started, from the chats list.
    for (const s of all) ids.add(s.sessionId).add(s.convId);
    for (const c of saved().filter((x) => x.mtime >= range.since && !ids.has(x.id)).slice(0, MOST_SAVED)) {
      all.push({ sessionId: c.id, ai: c.tool !== 'claude', name: c.tool === 'codex' ? 'Codex' : c.tool === 'claude' ? '' : c.tool, title: c.title, cwd: c.cwd, log: c.path, status: 'ended', endedAt: 0, saved: true });
    }
    const items = [];
    let quiet = 0;
    for (const s of all) {
      const { sum, known } = await one(s, range.since);
      // Its file can be newer than anything said in it.
      if (s.saved && !sum.last) continue;
      const did = sum.last > 0 || s.status === 'ended' || s.status === 'waiting' || (!known && (s.statusSince || 0) >= range.since);
      if (did) items.push(shown(s, sum, known, range.since));
      else quiet++;
    }
    // What needs the user first, then what went wrong, then what's done, then what still runs.
    const rank = { answer: 0, retry: 1, tests: 1, interrupted: 2, reviewUntested: 3, review: 3, reply: 4, ended: 5, working: 6 };
    items.sort((a, b) => rank[a.next] - rank[b.next] || b.last - a.last);
    return { since: range.since, until: range.until, span: hours ? span : last ? 'away' : '1h', away: !!last, items, quiet };
  }

  return {
    sessions, tick, setLocked, get, pushOffer,
    /** The line was closed, or the recap opened: it isn't offered again until the next time away. */
    seenOffer: () => set(null),
  };
}

module.exports = { createRecap, addClaude, addCodex, nextOf, isTest, testedOf, blank, AWAY_MS, HIDDEN_MS };

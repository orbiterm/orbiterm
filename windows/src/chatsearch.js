'use strict';
// The chats list's search inside the conversations (web/chats.js): what was said in the saved chats of Claude Code, Codex
// and Antigravity, the prompts and the replies, not the tools' output. The list's own search (titles, prompts, folders)
// stays the page's and doesn't wait for this one.
// The files are read on a worker thread, the newest chat first, a piece at a time: the app's main process only starts it,
// masks the few words around each match and hands them to the page. A new search (or `stop`) ends the one under way at its
// next piece. Limits on the time, on what is read of a file and on a line's length keep a huge or odd record from holding
// it; a file that is locked, gone or broken is passed over. Nothing read is kept or written anywhere: each search reads
// the files again.
const fs = require('fs');
const path = require('path');
const { Worker, isMainThread, parentPort, workerData } = require('worker_threads');

const LIMITS = {
  ms: 15_000, // one search
  file: 256 << 20, // read of one file: a longer one's end, its newest part
  line: 8 << 20, // a longer line is passed over
  chunk: 4 << 20,
  hits: 50, // chats found
};
// The words typed: fewer match everywhere, and more are cut.
const MIN = 3;
const MAX = 200;
// Kept around a match for the secrets in it to be masked whole (never shown): this far on both sides, then on to the
// next space at most this much further.
const SPAN = 600;
const WORD = 4000;
// Shown before and after the match.
const BEFORE = 28;
const AFTER = 140;

const isObj = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);

// ---------- the words ----------
// What the user typed as a pattern: any case, any run of spaces between the words. The four i's (i, I, İ, ı) are one, as a
// Turkish chat has "ISI", "ısı" and "İstanbul", "ISTANBUL" for the same words, and JavaScript's own case rules don't pair
// them; İ in lower case can also be an i with a dot over it (U+0307).
const escapeRx = (s) => s.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');
const wordRx = (w) => [...w].map((c) => ('iIİı'.includes(c) ? '[iIİı]\\u0307?' : escapeRx(c))).join('');
const cleanQuery = (q) => (typeof q === 'string' ? q.normalize('NFC').replace(/[\s\u0000-\u001f]+/g, ' ').trim().slice(0, MAX).trim() : '');

/** { text: finds the words in a text, raw: finds a line worth parsing in the file as it is written, or null }. */
function matcher(query) {
  const q = cleanQuery(query).replace(/i\u0307/g, 'i');
  const text = new RegExp(q.split(' ').map(wordRx).join('\\s+'), 'giu');
  // The longest piece JSON writes as it is (a quote, a backslash or < may be escaped there): parsing only the lines that
  // have it is most of the speed.
  const piece = (q.match(/[\p{L}\p{N}_-]+/gu) || []).sort((a, b) => b.length - a.length)[0];
  return { text, raw: piece ? new RegExp(wordRx(piece), 'giu') : null };
}

// ---------- what was said, by tool ----------
const textOf = (content) => (Array.isArray(content) ? content : []).filter((c) => isObj(c) && typeof c.text === 'string').map((c) => c.text);
// What the tools put in a prompt themselves (a command's tags, an environment note, a project's instructions) isn't the user's.
const typed = (s) => !/^\s*(?:<|Caveat:|# AGENTS\.md instructions|\[Request interrupted)/.test(s);
const REMINDER = /<system-reminder>[\s\S]*?(?:<\/system-reminder>|$)/g;

const TOOLS = {
  claude: {
    worth: (line) => line.includes('"type":"user"') || line.includes('"type":"assistant"') || line.includes('"type": "'),
    said(rec) {
      if (rec.isMeta === true || rec.isSidechain === true || !isObj(rec.message)) return [];
      const content = rec.message.content;
      if (rec.type === 'assistant') return (Array.isArray(content) ? content : []).filter((b) => isObj(b) && b.type === 'text' && typeof b.text === 'string').map((b) => b.text);
      if (rec.type !== 'user') return [];
      const list = typeof content === 'string' ? [content] : (Array.isArray(content) ? content : []).filter((b) => isObj(b) && b.type === 'text' && typeof b.text === 'string').map((b) => b.text);
      return list.map((s) => s.replace(REMINDER, ' ')).filter(typed);
    },
  },
  // Codex writes a turn's words as an event, as an item, or both (engine.js, readCodex): any of them does.
  codex: {
    worth: () => true,
    said(rec) {
      const p = rec.payload;
      if (!isObj(p)) return [];
      if (rec.type === 'event_msg') {
        if (p.type === 'user_message' || p.type === 'agent_message') return typeof p.message === 'string' ? [p.message] : [];
        if (p.type === 'item_completed' && isObj(p.item) && (p.item.type === 'UserMessage' || p.item.type === 'AgentMessage')) return textOf(p.item.content);
      } else if (rec.type === 'response_item' && p.type === 'message') {
        if (p.role === 'assistant') return textOf(p.content);
        if (p.role === 'user') return textOf(p.content).filter(typed);
      }
      return [];
    },
  },
  antigravity: {
    worth: (line) => line.includes('USER_INPUT') || line.includes('PLANNER_RESPONSE'),
    said(rec) {
      if (typeof rec.content !== 'string') return [];
      if (rec.type === 'PLANNER_RESPONSE') return [rec.content];
      if (rec.type !== 'USER_INPUT') return [];
      const m = /<USER_REQUEST>([\s\S]*?)<\/USER_REQUEST>/.exec(rec.content);
      return [m ? m[1] : rec.content];
    },
  },
};

// ---------- a match's surroundings ----------
/** The text around a match: { text, at, len }, cut only at spaces and never inside a key block, so that a secret in it is
 *  whole when it's masked. Null where there is no such cut (a page of minified code): the chat is found, without its words. */
function around(text, at, len) {
  let from = at - SPAN, to = at + len + SPAN;
  const begin = text.lastIndexOf('-----BEGIN', at);
  if (begin >= 0 && begin < from) {
    const end = text.indexOf('-----END', begin);
    if (end < 0 || end > from) {
      if (at - begin > 4 * WORD) return null;
      from = begin;
    }
  }
  if (from <= 0) from = 0;
  else for (const stop = Math.max(0, from - WORD); from > 0 && !/\s/.test(text[from - 1]); from--) if (from <= stop) return null;
  if (to >= text.length) to = text.length;
  else for (const stop = Math.min(text.length, to + WORD); to < text.length && !/\s/.test(text[to]); to++) if (to >= stop) return null;
  return { text: text.slice(from, to), at: at - from, len };
}

const oneLine = (s) => s.replace(/[\s\u0000-\u001f\u007f\u200e\u200f\u202a-\u202e\u2066-\u2069]+/g, ' ');
// A cut in the middle of a character (an emoji's two halves) leaves half of one.
const whole = (s) => s.replace(/^[\udc00-\udfff]/, '').replace(/[\ud800-\udbff]$/, '');

/** The snippet the page shows, { before, match, after }, from a masked copy of the surroundings. The match is looked for
 *  again in that copy: inside a secret it is gone, and only the masked words around it show. */
function snippet(ctx, query, mask) {
  if (!ctx) return null;
  const text = mask(ctx.text);
  // About where the match is now: masking moved it.
  const near = mask(ctx.text.slice(0, ctx.at)).length;
  let best = null;
  for (const m of text.matchAll(matcher(query).text)) if (!best || Math.abs(m.index - near) < Math.abs(best.index - near)) best = m;
  const at = best ? best.index : Math.min(near, text.length), end = best ? at + best[0].length : at;
  const from = Math.max(0, at - BEFORE);
  let before = oneLine(whole(text.slice(from, at)));
  // From a whole word on, where there is one.
  if (from > 0) before = `…${/^\S*\s\S/.test(before) ? before.replace(/^\S*\s/, '') : before}`;
  const after = oneLine(whole(text.slice(end, end + AFTER)));
  return { before: before.replace(/^\s+/, ''), match: best ? oneLine(best[0]) : '', after: end + AFTER < text.length ? `${after}…` : after.replace(/\s+$/, '') };
}

// ---------- reading (the worker) ----------
// A picture pasted in a prompt is megabytes of its line.
const PICTURE = /"data":\s*"[A-Za-z0-9+/=]{1000,}"/g;

/** The first match in what was said in a line; undefined for none. */
function searchLine(line, tool, rx) {
  if (!tool.worth(line)) return undefined;
  let rec;
  try {
    rec = JSON.parse(line.length > 32 << 10 ? line.replace(PICTURE, '"data":""') : line);
  } catch {
    return undefined;
  }
  if (!isObj(rec)) return undefined;
  for (const s of tool.said(rec)) {
    rx.text.lastIndex = 0;
    const m = rx.text.exec(s);
    if (m) return around(s, m.index, m[0].length);
  }
  return undefined;
}

/** One conversation: { hit: the match's surroundings (or null without them) } when it has the words; `cut`: not all of it was
 *  read; `stopped`: `stop()` said so. A file that can't be read is one without the words. */
function searchFile(file, tool, rx, buf, L, stop) {
  const out = { hit: undefined, cut: false, stopped: false };
  let fd;
  try {
    fd = fs.openSync(file, 'r');
  } catch {
    return out;
  }
  try {
    const st = fs.fstatSync(fd);
    if (!st.isFile()) return out;
    let pos = Math.max(0, st.size - L.file), have = 0;
    let skipping = pos > 0; // up to the next line's start
    out.cut = pos > 0;
    const look = (text) => {
      if (!rx.raw) {
        for (const line of text.split('\n')) {
          if (stop()) return void (out.stopped = true);
          out.hit = searchLine(line, tool, rx);
          if (out.hit !== undefined) return;
        }
        return;
      }
      rx.raw.lastIndex = 0;
      for (let m; (m = rx.raw.exec(text)); ) {
        if (stop()) return void (out.stopped = true);
        const from = m.index ? text.lastIndexOf('\n', m.index - 1) + 1 : 0;
        let to = text.indexOf('\n', m.index);
        if (to < 0) to = text.length;
        out.hit = searchLine(text.slice(from, to), tool, rx);
        if (out.hit !== undefined) return;
        rx.raw.lastIndex = to;
      }
    };
    // No further than it was when opened: a chat being written to never keeps it here.
    while (pos < st.size) {
      if (stop()) {
        out.stopped = true;
        return out;
      }
      const n = fs.readSync(fd, buf, have, Math.min(L.chunk, st.size - pos), pos);
      if (!n) break;
      pos += n;
      let start = 0;
      const end = have + n;
      if (skipping) {
        const nl = buf.subarray(have, end).indexOf(10);
        if (nl < 0) continue;
        start = have + nl + 1;
        skipping = false;
      }
      const last = buf.subarray(start, end).lastIndexOf(10);
      if (last >= 0) {
        look(buf.toString('utf8', start, start + last));
        if (out.stopped || out.hit !== undefined) return out;
        start += last + 1;
      }
      // The line that goes on in the next piece, kept unless it is too long.
      have = end - start;
      if (have > L.line) {
        // Always a tool's output or a picture: not "part of it wasn't read".
        have = 0;
        skipping = true;
      } else if (have && start) buf.copyWithin(0, start, end);
    }
    if (have && !skipping) look(buf.toString('utf8', 0, have));
    return out;
  } catch {
    return out;
  } finally {
    try {
      fs.closeSync(fd);
    } catch {}
  }
}

/** Every conversation of `files` ([[tool, path], …]) in turn: `found(i, ctx)` for each with the words; resolves to
 *  { part: something wasn't read, more: enough were found }. */
function searchAll({ query, files, limits }, stop, found) {
  const L = { ...LIMITS, ...limits };
  const rx = matcher(query), buf = Buffer.allocUnsafe(L.line + L.chunk), until = Date.now() + L.ms;
  let late = false, part = false, hits = 0;
  const over = () => stop() || (late = Date.now() > until);
  for (let i = 0; i < files.length; i++) {
    const tool = TOOLS[files[i][0]];
    if (!tool) continue;
    const r = searchFile(files[i][1], tool, rx, buf, L, over);
    if (r.stopped) return { part: late, more: false };
    if (r.hit !== undefined) {
      found(i, r.hit);
      if (++hits >= L.hits) return { part, more: i < files.length - 1 };
    } else if (r.cut) part = true;
  }
  return { part, more: false };
}

if (!isMainThread && workerData && workerData.chatSearch) {
  // The number of the search wanted now, shared with the app: another one, and this one stops.
  const wanted = new Int32Array(workerData.wanted);
  parentPort.on('message', (job) => {
    const stop = () => Atomics.load(wanted, 0) !== job.id;
    if (stop()) return;
    const r = searchAll(job, stop, (i, ctx) => parentPort.postMessage({ id: job.id, i, ctx }));
    parentPort.postMessage({ id: job.id, done: true, ...r });
  });
}

// ---------- the app's side ----------
/**
 * `items()`: the chats to look in, newest first ({ id, tool, path }: chatlist.js `searchable`); `mask(text)`: its secrets
 * masked; `madeUp(text)`: streamer mode's words for it, or null while that is off; `send({ n, hits, … })`: to the page, `n` its
 * own number for the search. `limits`: a test's own.
 */
function createChatSearch({ items, mask, madeUp = () => null, send, limits = {} }) {
  const L = { ...LIMITS, ...limits };
  const wanted = new Int32Array(new SharedArrayBuffer(4));
  let worker = null, idle = null, job = null;

  function drop() {
    const w = worker;
    worker = null;
    clearTimeout(idle);
    if (w) w.terminate().catch(() => {});
  }
  function begin() {
    // Run from its text, as envfiles.js's is: a worker doesn't open files inside the app's archive.
    const w = new Worker(fs.readFileSync(__filename, 'utf8'), {
      eval: true, workerData: { chatSearch: true, wanted: wanted.buffer }, resourceLimits: { maxOldGenerationSizeMb: 256 },
    });
    w.unref();
    w.on('message', (m) => worker === w && heard(m));
    // Out of memory, or anything else: what was found so far stands.
    const gone = () => {
      if (worker !== w) return;
      worker = null;
      if (job && !job.done) finish({ part: true });
    };
    w.on('error', gone);
    w.on('exit', gone);
    return (worker = w);
  }

  function flush(last) {
    if (!job) return;
    clearTimeout(job.timer);
    job.timer = null;
    const hits = job.out.splice(0);
    if (hits.length || last) send({ n: job.n, hits, ...(last || {}) });
  }
  function finish(r) {
    clearTimeout(job.guard);
    job.done = true;
    flush({ done: true, part: r.part === true, more: r.more === true });
    rest();
  }
  // The worker goes after half a minute without a search.
  function rest() {
    clearTimeout(idle);
    idle = setTimeout(() => (!job || job.done) && drop(), 30_000);
    idle.unref();
  }
  function heard(m) {
    if (!job || m.id !== job.id || job.done) return;
    if (m.done) return finish(m);
    const chat = job.list[m.i];
    if (!chat) return;
    let words = null;
    try {
      words = snippet(m.ctx, job.query, mask);
    } catch (e) {
      console.error('chat search:', e.message);
    }
    // Streamer mode: made-up words, and no match in them.
    const fake = words && madeUp(`${words.before}${words.match}${words.after}`);
    if (fake != null) words = { before: '', match: '', after: String(fake), made: true };
    job.out.push({ id: chat.id, ...words });
    // A few at a time: the list is drawn again for each batch.
    if (!job.timer) job.timer = setTimeout(flush, 120);
  }

  function stop() {
    Atomics.add(wanted, 0, 1);
    if (job) {
      clearTimeout(job.timer);
      clearTimeout(job.guard);
    }
    job = null;
    if (worker) rest();
    return true;
  }

  function start(q, n, fresh = false) {
    stop();
    const query = cleanQuery(q);
    if (!Number.isSafeInteger(n) || query.length < MIN) return false;
    // Only what the app itself lists, on this PC's own disks (looking at a share hands its host the user's hash).
    const list = items().filter((c) => c && TOOLS[c.tool || 'claude'] && typeof c.path === 'string' && path.isAbsolute(c.path) && !/^[\\/]{2}/.test(c.path));
    const id = Atomics.load(wanted, 0);
    job = { id, n, query, list, out: [], timer: null, guard: null, done: false };
    // What the page shows goes now, not with the first words found.
    if (fresh) send({ n, hits: [], fresh: true });
    clearTimeout(idle);
    try {
      (worker || begin()).postMessage({ id, query, files: list.map((c) => [c.tool || 'claude', c.path]), limits });
    } catch (e) {
      console.error('chat search:', e.message);
      job = null;
      return false;
    }
    // A disk that doesn't answer: the worker is ended, and what was found stands.
    job.guard = setTimeout(() => {
      drop();
      if (job && job.id === id && !job.done) finish({ part: true });
    }, L.ms + 3000);
    job.guard.unref();
    return true;
  }

  return {
    /** Looks for `q`; false when it is too short to. What it finds goes to `send`. */
    start: (q, n) => start(q, n),
    stop,
    /** The search on screen once more, from nothing: streamer mode went on or off, and its words with it. */
    again: () => (job ? start(job.query, job.n, true) : false),
    close() {
      stop();
      drop();
    },
  };
}

module.exports = { createChatSearch, matcher, cleanQuery, around, snippet, searchAll, LIMITS, MIN };

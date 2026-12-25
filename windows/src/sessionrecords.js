'use strict';
// What the AI tools' own records say, whole, for the dashboard's two windows over them: the tool calls that still wait
// for an answer with everything they ask (waits.js), and what a session did since a moment (recap.js). The engine keeps
// short labels of the same records for the panels; nobody can approve a command from a label.
const fs = require('fs');
const fsp = require('fs/promises');
const path = require('path');

const isObj = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const str = (v) => (typeof v === 'string' ? v : '');
const list = (v) => (Array.isArray(v) ? v : []);

const PIECE = 8 << 20;
/** The records in a JSON-lines file from byte `from` on (the first line is dropped when it begins inside one), the last
 *  `max` bytes at most (the list's `cut` says it began later than asked). [] when it can't be read. Read a piece at a
 *  time; `slim` leaves out of a record what isn't needed before the next piece is read. */
async function readRecords(file, { from = 0, max = 4 << 20, trim, slim } = {}) {
  let fh;
  const out = [];
  const take = (line) => {
    if (line.length < 2) return;
    try {
      const j = JSON.parse((trim && line.length > 32 << 10 ? trim(line) : line).toString('utf8'));
      if (isObj(j)) out.push(slim ? slim(j) : j);
    } catch {}
  };
  try {
    fh = await fsp.open(file, 'r');
    const { size } = await fh.stat();
    const start = Math.max(from, size - max, 0);
    if (start > from) out.cut = true;
    let pos = start, inside = start > 0;
    let held = []; // a line's beginning, from the pieces before
    while (pos < size) {
      const buf = Buffer.allocUnsafe(Math.min(PIECE, size - pos));
      const { bytesRead } = await fh.read(buf, 0, buf.length, pos);
      if (!bytesRead) break;
      pos += bytesRead;
      let at = 0;
      for (let end; (end = buf.indexOf(10, at)) >= 0 && end < bytesRead; at = end + 1) {
        const line = buf.subarray(at, end);
        if (inside) inside = false;
        else take(held.length ? Buffer.concat([...held, line]) : line);
        held = [];
      }
      if (!inside && at < bytesRead) held.push(buf.subarray(at, bytesRead));
    }
    if (held.length) take(Buffer.concat(held));
    return out;
  } catch {
    return [];
  } finally {
    if (fh) await fh.close().catch(() => {});
  }
}

/** A Claude session's subagents' transcripts (<project>/<session>/…/agent-<id>.jsonl) written since `since` (ms). */
async function subagentFiles(transcript, since = 0) {
  const dir = String(transcript || '').replace(/\.jsonl$/, '');
  let names = [];
  try {
    names = await fsp.readdir(dir, { recursive: true });
  } catch {
    return [];
  }
  const out = [];
  for (const n of names) {
    if (!/^agent-[^\\/]+\.jsonl$/.test(path.basename(n))) continue;
    const f = path.join(dir, n);
    try {
      if (fs.statSync(f).mtimeMs >= since) out.push(f);
    } catch {}
  }
  return out;
}

// ---------- Claude Code's records ----------
/** What the user typed in a `user` record, '' for one that isn't theirs (a tool's result, a command's, a notification). */
function promptOf(rec) {
  // Nor the summary a long chat goes on from.
  if (rec.type !== 'user' || rec.isMeta === true || rec.isCompactSummary === true || rec.isVisibleInTranscriptOnly === true) return '';
  const c = isObj(rec.message) ? rec.message.content : undefined;
  let text = '';
  if (typeof c === 'string') text = c;
  else if (Array.isArray(c)) {
    if (c.some((b) => isObj(b) && b.type === 'tool_result')) return '';
    text = c.filter((b) => isObj(b) && b.type === 'text').map((b) => str(b.text)).join(' ');
  }
  text = text.trim();
  return !text || text.startsWith('<') || text.startsWith('Caveat:') || text.startsWith('[Request interrupted') ? '' : text;
}
const interrupted = (rec) => {
  const c = rec.type === 'user' && isObj(rec.message) ? rec.message.content : undefined;
  const text = typeof c === 'string' ? c : list(c).filter((b) => isObj(b) && b.type === 'text').map((b) => str(b.text)).join(' ');
  return text.trim().startsWith('[Request interrupted');
};
const blocks = (rec, type) => list(isObj(rec.message) ? rec.message.content : null).filter((b) => isObj(b) && b.type === type);

/** The tool calls with no result yet, oldest first: [{ id, name, input, t, cwd }]. A new prompt or an interrupt ends them. */
function openCalls(records) {
  const open = new Map();
  for (const rec of records) {
    if (rec.type === 'assistant') {
      for (const b of blocks(rec, 'tool_use')) {
        if (typeof b.id === 'string') open.set(b.id, { id: b.id, name: str(b.name), input: isObj(b.input) ? b.input : {}, t: Date.parse(rec.timestamp) || 0, cwd: str(rec.cwd) });
      }
    } else if (rec.type === 'user') {
      for (const b of blocks(rec, 'tool_result')) open.delete(b.tool_use_id);
      if (promptOf(rec) || interrupted(rec) || rec.isCompactSummary === true) open.clear();
    }
  }
  return [...open.values()];
}

// ---------- a call as something to read ----------
const lines = (s) => {
  const a = String(s).replace(/\r\n/g, '\n').split('\n');
  if (a.length > 1 && a[a.length - 1] === '') a.pop();
  return a;
};
/** Two texts as one list of lines, [{ k: ' ' | '-' | '+', t }]: the same ones, the ones that go, the ones that come. */
function lineDiff(before, after) {
  const a = before === '' ? [] : lines(before), b = after === '' ? [] : lines(after);
  let s = 0, e = 0;
  while (s < a.length && s < b.length && a[s] === b[s]) s++;
  while (e < a.length - s && e < b.length - s && a[a.length - 1 - e] === b[b.length - 1 - e]) e++;
  const x = a.slice(s, a.length - e), y = b.slice(s, b.length - e);
  const out = a.slice(0, s).map((t) => ({ k: ' ', t }));
  if (x.length * y.length > 400_000) {
    // Too much to line up: what goes, then what comes.
    out.push(...x.map((t) => ({ k: '-', t })), ...y.map((t) => ({ k: '+', t })));
  } else {
    const w = y.length + 1;
    const lcs = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) lcs[i * w + j] = x[i] === y[j] ? lcs[(i + 1) * w + j + 1] + 1 : Math.max(lcs[(i + 1) * w + j], lcs[i * w + j + 1]);
    let i = 0, j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) {
        out.push({ k: ' ', t: x[i++] });
        j++;
      } else if (i < x.length && (j >= y.length || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1])) out.push({ k: '-', t: x[i++] });
      else out.push({ k: '+', t: y[j++] });
    }
  }
  out.push(...a.slice(a.length - e).map((t) => ({ k: ' ', t })));
  return out;
}
/** A patch's own text ("*** Update File: x", "+new", "-old") as such a list. */
const patchLines = (text) => lines(text).map((t) => ({ k: /^\+(?!\+\+ )/.test(t) ? '+' : /^-(?!-- )/.test(t) ? '-' : t.startsWith('***') || t.startsWith('@@') ? '@' : ' ', t: /^[+-]/.test(t) || t.startsWith(' ') ? t.slice(1) : t }));

/** What a call asks, whole: { type: 'command' | 'diff' | 'question' | 'plan' | 'other', … }. */
function askOf(name, input) {
  const i = isObj(input) ? input : {};
  switch (name) {
    case 'Bash':
    case 'PowerShell':
      return { type: 'command', name, text: str(i.command), about: str(i.description) };
    case 'Edit':
      return { type: 'diff', name, file: str(i.file_path), lines: lineDiff(str(i.old_string), str(i.new_string)), all: i.replace_all === true };
    case 'MultiEdit': {
      const parts = list(i.edits).filter(isObj).map((e) => lineDiff(str(e.old_string), str(e.new_string)));
      return { type: 'diff', name, file: str(i.file_path), lines: parts.flatMap((p, k) => (k ? [{ k: '@', t: '' }, ...p] : p)) };
    }
    case 'Write':
      return { type: 'diff', name, file: str(i.file_path), lines: lineDiff('', str(i.content)), whole: true };
    case 'NotebookEdit':
      return { type: 'diff', name, file: str(i.notebook_path), lines: lineDiff('', str(i.new_source)), whole: true };
    case 'AskUserQuestion':
      return {
        type: 'question', name,
        questions: list(i.questions).filter(isObj).map((q) => ({ q: str(q.question), options: list(q.options).filter(isObj).map((o) => ({ label: str(o.label), about: str(o.description) })) })),
      };
    case 'ExitPlanMode':
      return { type: 'plan', name, text: str(i.plan) };
    default:
      return { type: 'other', name, text: JSON.stringify(i, null, 2) };
  }
}

/** A Codex approval request as its hook keeps it (codexhooks.js), whole; null when there is none. */
function codexAsk(file) {
  let j;
  try {
    j = JSON.parse(fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, ''));
  } catch {
    return null;
  }
  if (!isObj(j)) return null;
  const i = isObj(j.tool_input) ? j.tool_input : {};
  const text = typeof i.command === 'string' ? i.command : Array.isArray(i.command) ? i.command.map(String).join(' ') : '';
  const name = str(j.tool_name);
  if (text.includes('*** Begin Patch')) return { type: 'diff', name, file: '', lines: patchLines(text) };
  if (text) return { type: 'command', name, text, about: str(i.description) };
  return { type: 'other', name, text: JSON.stringify(i, null, 2) };
}

module.exports = { readRecords, subagentFiles, promptOf, interrupted, blocks, openCalls, lineDiff, askOf, codexAsk, isObj };

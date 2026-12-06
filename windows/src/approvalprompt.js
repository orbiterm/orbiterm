'use strict';
// An approval menu at the bottom of an AI session's screen (Claude Code's, Codex's, Antigravity's or Gemini CLI's), read for what it asks (a Gemini CLI's
// question marks its session as waiting; the web remote control that once offered Yes and No is gone). The Mac's
// ApprovalPrompt.swift, line for line: the same screens give the same menu, the same options and the same fingerprint
// (tests/approvalprompt.selfcheck.js reads the Mac's fixtures, mac/tests/approval/fixtures).
//
// Only a menu in the exact form checked by hand is read; anything else (another tool, another layout) is null. An option too long for the terminal wraps onto lines indented under its label: they're
// read as its rest. Only Yes and No are ever offered, never an option that keeps a permission ("always allow", "don't ask
// again"), switches a mode ("auto mode", "accept edits") or that a later version adds: a list of what's allowed, not of
// what isn't.
const crypto = require('crypto');

const DENY = ['always', "don't ask", 'dont ask', 'do not ask', 'bypass', 'auto', 'accept edits', 'allow all',
  'remember', 'session', 'permanent', 'trust'];
// Swift's CharacterSet.whitespaces (Unicode's Zs and the tab; the no-break space is one of them).
const trim = (s) => s.replace(/^[\t\p{Zs}]+|[\t\p{Zs}]+$/gu, '');
const chars = (s) => Array.from(s);
const graphemes = new Intl.Segmenter('en', { granularity: 'grapheme' });
// As Swift counts a String: whole graphemes.
const letters = (s) => Array.from(graphemes.segment(s), (x) => x.segment);

/** "❯ 2. Yes, and …" or "3. No": the number and the label. */
function option(line, marker) {
  let l = chars(line);
  if (l[0] === marker) {
    l = l.slice(1);
    while (l[0] === ' ') l = l.slice(1);
  }
  if (!/^[0-9]$/.test(l[0] || '') || l[1] !== '.' || l[2] !== ' ') return null;
  const label = trim(l.slice(3).join(''));
  return label ? { n: Number(l[0]), label } : null;
}

/** Codex's "Yes, proceed (y)": the label and its key. */
function shortcut(label) {
  if (!label.endsWith(')')) return null;
  const open = label.lastIndexOf('(');
  if (open < 0) return null;
  const key = label.slice(open + 1, -1);
  if (!key || chars(key).length > 5 || !/^[a-z]+$/.test(key)) return null;
  return { label: trim(label.slice(0, open)), key };
}

const isRule = (line, ch) => {
  const c = chars(line);
  return c.length >= 20 && c.every((x) => x === ch);
};

/**
 * The menu on `screen` (the terminal's text, rows joined by \n) of a `kind` ('claude', 'codex', 'agy' or 'gemini') session, or null:
 * { question, detail: [the lines that say what's asked, at most 12], options: [{ n, label: 'Yes' | 'No', key }],
 *   fingerprint: the whole menu's SHA-256 (every option, offered or not, the question, the details), above: the screen
 *   above the menu (the bypass check reads it, and an option's words aren't the session's mode) }.
 */
function parse(screen, kind) {
  if (kind === 'gemini') return gemini(screen);
  const all = String(screen ?? '').split('\n');
  const lines = all.map(trim);
  while (lines.length && !lines[lines.length - 1]) lines.pop();
  // How far each line is indented (a wrapped option's rest is, deeper than any option's number).
  const indent = all.slice(0, lines.length).map((l) => {
    let n = 0;
    for (const c of l) {
      if (c !== ' ' && c !== ' ') break;
      n++;
    }
    return n;
  });
  if (!lines.length) return null;
  const footer = lines[lines.length - 1];
  let menu;
  if (kind === 'claude') menu = { marker: '❯', question: 'Do you want to ', footer: (l) => l.startsWith('Esc to cancel') };
  else if (kind === 'codex') menu = { marker: '›', question: 'Would you like to ', footer: (l) => l === 'Press enter to confirm or esc to cancel' };
  else if (kind === 'agy') menu = { marker: '>', question: '', footer: (l) => l.startsWith('esc to cancel') };
  else return null;
  if (!menu.footer(footer)) return null;

  // The options, bottom up, from just above the footer (at most one empty line between; Antigravity's hint line too).
  let i = lines.length - 2;
  if (i >= 0 && !lines[i]) i--;
  if (kind === 'agy') {
    if (!(i >= 0 && lines[i].startsWith('↑/↓ Navigate'))) return null;
    i--;
    if (i >= 0 && !lines[i]) i--;
  }
  const raw = [];
  let rest = []; // lines under an option not reached yet: its wrapped rest
  while (i >= 0) {
    const o = option(lines[i], menu.marker);
    if (o) {
      const tail = rest.join(' ');
      raw.unshift({ n: o.n, label: tail ? `${o.label} ${tail}` : o.label, line: [lines[i], ...rest].join('\n') });
      rest = [];
    } else if (lines[i] && indent[i] >= 5 && raw.length + rest.length < 30) {
      rest.unshift(lines[i]);
    } else break;
    i--;
  }
  if (rest.length || !raw.length || raw.length > 9 || raw.some((o, k) => o.n !== k + 1)) return null;

  // The question: right above for Claude; above its details (Environment, Reason, the command) for Codex.
  let q = i;
  if (kind === 'codex') while (q >= 0 && q > i - 16 && !lines[q].startsWith(menu.question)) q--;
  if (!(q >= 0 && q > i - 16 && lines[q].startsWith(menu.question) && lines[q].endsWith('?'))) return null;
  if (kind === 'agy' && !AGY_QUESTIONS.has(lines[q])) return null;

  let detail = [];
  let top = q;
  if (kind === 'codex') {
    detail = q < i ? lines.slice(q + 1, i + 1).filter(Boolean) : [];
  } else {
    // Claude's and Antigravity's dialog starts at a rule of ─ across; ╌ rules frame the command or the file inside
    // Claude's. Antigravity's hint to switch its mode isn't what's asked.
    let r = q - 1;
    while (r >= 0 && r > q - 40 && !isRule(lines[r], '─')) r--;
    if (!(r >= 0 && isRule(lines[r], '─'))) return null;
    top = r;
    detail = lines.slice(r + 1, q).filter((l) => l && !isRule(l, '╌') && !l.startsWith('shift+tab to '));
  }

  const options = [];
  for (const o of raw) {
    const low = o.label.toLowerCase();
    if (DENY.some((d) => low.includes(d))) continue;
    if (kind === 'claude') {
      if (o.label === 'Yes' || o.label === 'No' || o.label.startsWith('No, and tell Claude what to do differently')) {
        options.push({ n: o.n, label: o.label.startsWith('No') ? 'No' : 'Yes', key: String(o.n) });
      }
    } else if (kind === 'agy') {
      const yes = AGY_LABELS.get(o.label);
      if (yes !== undefined) options.push({ n: o.n, label: yes ? 'Yes' : 'No', key: String(o.n) });
    } else {
      const k = shortcut(o.label);
      if (!k) continue;
      if (k.label === 'Yes, proceed' && k.key === 'y') options.push({ n: o.n, label: 'Yes', key: 'y' });
      if (k.label.startsWith('No, and tell Codex what to do differently') && k.key === 'esc') options.push({ n: o.n, label: 'No', key: '\x1b' });
    }
  }
  if (!options.length) return null;
  return make(lines[q], detail, raw.map((o) => o.line), options, lines.slice(0, top).join('\n'));
}

function make(question, detail, raw, options, above) {
  const whole = [question, ...detail, ...raw].join('\n');
  return {
    question,
    detail: detail.slice(0, 12),
    options,
    fingerprint: crypto.createHash('sha256').update(whole, 'utf8').digest('hex'),
    above,
  };
}

// Antigravity's questions checked by hand, and its labels: true for Yes, false for No.
const AGY_QUESTIONS = new Set(['Run this command?', 'Allow creation of this file?', 'Accept this file edit?']);
const AGY_LABELS = new Map([['Yes, run command', true], ['Yes, allow creation', true], ['Yes, accept this change', true],
  ['No, cancel', false], ['No, deny creation', false], ['No, reject this change', false]]);

/**
 * Gemini CLI's dialog: the box last on the screen (only empty lines after it). Its lines inside the frame (each "│ … │",
 * the frame cut off and the rest kept as it is, for its indents) and where it starts. Null when the screen ends otherwise.
 */
function geminiBox(screen) {
  const lines = String(screen ?? '').split('\n').map((l) => l.replace(/[ \u00a0]+$/u, ''));
  let b = lines.length - 1;
  while (b >= 0 && !trim(lines[b])) b--;
  const isEdge = (l, open, close) => {
    const c = letters(l);
    return c.length >= 22 && c[0] === open && c[c.length - 1] === close && c.slice(1, -1).every((x) => x === '─');
  };
  if (!(b >= 0 && isEdge(lines[b], '╰', '╯'))) return null;
  const width = letters(lines[b]).length;
  const inner = [];
  for (let t = b - 1; t >= 0 && b - t <= 80; t--) {
    const l = letters(lines[t]);
    if (isEdge(lines[t], '╭', '╮') && l.length === width) return { inner, top: t, lines };
    if (!(l.length === width && l[0] === '│' && l[l.length - 1] === '│')) return null;
    inner.unshift(l.slice(1, -1).join(''));
  }
  return null;
}

/**
 * What a Gemini CLI waits for, when its screen ends with a dialog that asks (a question, numbered options): its question.
 * For the session's status; whether the web may answer it is `parse`'s, stricter.
 */
function geminiWaiting(screen) {
  const box = geminiBox(screen);
  if (!box) return null;
  const inner = box.inner.map(trim);
  if (!inner.some((l) => option(l, '●'))) return null;
  for (let k = inner.length - 1; k >= 0; k--) if (inner[k].endsWith('?')) return inner[k];
  return null;
}

function gemini(screen) {
  const box = geminiBox(screen);
  if (!box) return null;
  const inner = box.inner.map(trim);
  const indent = box.inner.map((l) => /^ */.exec(l)[0].length);
  const header = inner[0];
  if (!header || !header.startsWith('? ')) return null;
  const tool = /^[^ ]*/.exec(header.slice(2))[0];
  if (tool !== 'Shell' && tool !== 'WriteFile') return null;
  // The options, bottom up, from the frame's end (empty lines between allowed).
  let i = inner.length - 1;
  while (i >= 0 && !inner[i]) i--;
  const raw = [];
  let rest = [];
  while (i >= 0) {
    const o = option(inner[i], '●');
    if (o) {
      const tail = rest.join(' ');
      raw.unshift({ n: o.n, label: tail ? `${o.label} ${tail}` : o.label, line: [inner[i], ...rest].join('\n') });
      rest = [];
    } else if (inner[i] && indent[i] >= 6 && raw.length + rest.length < 30) {
      rest.unshift(inner[i]);
    } else break;
    i--;
  }
  if (rest.length || !raw.length || raw.length > 9 || raw.some((o, k) => o.n !== k + 1)) return null;
  if (i >= 0 && !inner[i]) i--;
  if (i < 1) return null;
  const question = inner[i];
  if (!(tool === 'Shell' ? question.startsWith('Allow execution of ') && question.endsWith('?') : question === 'Apply this change?')) return null;
  // What's asked: the header, and what its own box shows (the command, the file's lines).
  const detail = [header.slice(2)];
  for (const l of inner.slice(1, i)) {
    if (!l || l.startsWith('╭') || l.startsWith('╰')) continue;
    let t = letters(l);
    if (t[0] === '│') t = t.slice(1);
    if (t[t.length - 1] === '│') t = t.slice(0, -1);
    const s = trim(t.join(''));
    if (s) detail.push(s);
  }
  const options = [];
  for (const o of raw) {
    const low = o.label.toLowerCase();
    if (DENY.some((d) => low.includes(d))) continue;
    if (o.n === 1 && o.label === 'Allow once') options.push({ n: o.n, label: 'Yes', key: '1' });
    if (o.label.startsWith('No, suggest changes') && o.label.endsWith('(esc)')) options.push({ n: o.n, label: 'No', key: '\x1b' });
  }
  if (!options.length) return null;
  return make(question, detail, raw.map((o) => o.line), options, box.lines.slice(0, box.top).map(trim).join('\n'));
}

module.exports = { parse, geminiWaiting };

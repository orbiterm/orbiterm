'use strict';
// What an AI's approval prompt says on its terminal's screen, read strictly, for answering it from the dashboard
// (waits.js). A wrong key would approve something nobody read, so a layout counts only when every line of it is one this
// file knows; anything else is null, and the page then offers the terminal alone.
//
// Known layouts: Claude Code's shell command prompt, as 2.1.358 draws it (the answers' numbers are read, never assumed:
// "No" is 3 in one prompt and 4 in the next, where 3 turns on auto mode):
//
//   ────────────────────────────────────────
//    Bash command
//    Install left-pad
//   ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌
//    npm install left-pad                        (one row, or each row after " │ ")
//   ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌
//    Do you want to proceed?
//    > 1. Yes
//      2. Yes, and don't ask again for: npm install *
//      3. Yes, and switch to auto mode · auto mode handles these prompts for you
//      4. No
//
//    tab to amend · esc to cancel

const SOLID = /^─{10,}$/;
const DASHED = /^╌{10,}$/;
const OPTION = /^ [ >❯] ([1-9])\. (\S.*)$/;
const MORE = /^ {6}\S/; // an option's text going on in the next row
const FOOT = new Set(['tab to amend', 'esc to cancel']);

// A prompt's title -> the tool whose call it asks about. A tool's prompt goes in here only once its layout has been seen.
const TITLES = new Map([['Bash command', 'Bash']]);
const QUESTION = 'Do you want to proceed?';
// The one answer each button may give, to the letter: "Yes, and don't ask again…" is no "Yes".
const ALLOW = 'Yes', DENY = 'No';

const fold = (s) => String(s).split(/\s+/).filter(Boolean).join(' ');

/**
 * The prompt at the bottom of `rows` (the terminal's visible rows, top to bottom), or null when there is none or any part
 * of it isn't as known: { tool, about, body: [row…], notes, options: [text…], allow, deny }, `allow` and `deny` the
 * numbers of the plain Yes and the plain No.
 */
function readPrompt(rows) {
  if (!Array.isArray(rows) || rows.some((r) => typeof r !== 'string')) return null;
  const at = rows.map((r) => r.replace(/\s+$/, ''));
  let i = at.length - 1;
  const blank = () => {
    while (i >= 0 && !at[i]) i--;
  };
  // The hint is the last thing on the screen: anything under it, and the prompt isn't what has the keys.
  blank();
  if (i < 0) return null;
  const foot = at[i].trim().split(' · ');
  if (!foot.includes('esc to cancel') || !foot.every((p) => FOOT.has(p))) return null;
  i--;
  blank();

  // The answers, up to the question right above them.
  const list = [];
  let rest = [];
  for (; i >= 0 && at[i].trim() !== QUESTION; i--) {
    const m = OPTION.exec(at[i]);
    if (m) {
      list.unshift({ n: Number(m[1]), text: fold([m[2], ...rest].join(' ')), here: at[i][1] !== ' ' });
      rest = [];
    } else if (MORE.test(at[i])) rest.unshift(at[i]);
    else return null;
  }
  if (i < 0 || rest.length || list.length < 2) return null;
  if (!list.every((o, k) => o.n === k + 1) || list.filter((o) => o.here).length !== 1) return null;
  const only = (text) => {
    const hits = list.filter((o) => o.text === text);
    return hits.length === 1 ? hits[0].n : 0;
  };
  const allow = only(ALLOW), deny = only(DENY);
  // The plain Yes comes first and the plain No last.
  if (allow !== 1 || deny !== list.length) return null;
  i--;

  // What Claude Code says about the command between it and the question, then the command between its two dashed lines.
  const notes = [];
  for (; i >= 0 && !DASHED.test(at[i]); i--) {
    if (SOLID.test(at[i])) return null;
    if (at[i].trim()) notes.unshift(at[i].trim());
  }
  i--;
  const body = [];
  for (; i >= 0 && !DASHED.test(at[i]); i--) {
    if (SOLID.test(at[i])) return null;
    body.unshift(at[i]);
  }
  if (i < 0 || !body.some((r) => r.trim())) return null;
  i--;
  const head = [];
  for (; i >= 0 && !SOLID.test(at[i]); i--) {
    if (DASHED.test(at[i])) return null;
    if (at[i].trim()) head.unshift(at[i].trim());
  }
  // The box's top line has to show: a prompt taller than the window has lost its start.
  if (i < 0 || !head.length) return null;
  const tool = TITLES.get(head[0]);
  if (!tool) return null;
  return { tool, about: fold(head.slice(1).join(' ')), body, notes: fold(notes.join(' ')), options: list.map((o) => o.text), allow, deny };
}

const SPACE = /[ \t\n]/;
const spaces = (s, from) => {
  let k = from;
  while (k < s.length && SPACE.test(s[k])) k++;
  return k;
};

/**
 * Whether `body` (readPrompt's) shows `command`, all of it and nothing else. Inside a row every character counts; between
 * two rows the terminal wrapped the line, so the command may have any blank there but not none where the rows show one.
 */
function shows(body, command) {
  if (typeof command !== 'string') return false;
  const want = command.replace(/\r\n/g, '\n').replace(/^[ \t\n]+|[ \t\n]+$/g, '');
  if (!want) return false;
  const barred = body.every((r) => /^ │( |$)/.test(r));
  const lines = body.map((r) => (barred ? r.slice(3) : r.startsWith(' ') ? r.slice(1) : r));
  if (!barred && body.some((r) => r && !r.startsWith(' '))) return false;
  let at = 0, first = true;
  for (const line of lines) {
    if (!line.trim()) continue;
    const lead = spaces(line, 0);
    const text = line.slice(lead);
    if (!first) {
      const next = spaces(want, at);
      if (next === at && lead > 0) return false;
      at = next;
    }
    first = false;
    if (!want.startsWith(text, at)) return false;
    at += text.length;
  }
  return spaces(want, at) === want.length;
}

module.exports = { readPrompt, shows, fold };

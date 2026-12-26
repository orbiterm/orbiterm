'use strict';
// What the user set for a repo's worktrees (New Worktree, worktreenew.js, and the merge check, mergecheck.js): the setup
// command, the test command, whether a new worktree gets a port of its own, which files aren't copied. Kept in the app's
// own settings (`worktreeRepos`), by the repo's main folder: never in the repo, and never read from it. A repo can only
// suggest a command (its package.json), as text the user takes with a click and sees in full before anything runs.

const fs = require('node:fs');
const path = require('node:path');

const KEY = 'worktreeRepos';
const MAX = 1000;

/**
 * A command as it is kept and run, or null when it can't be one: one line, at most 1000 characters, nothing in it that
 * a text field doesn't show as it is (control, zero-width and direction characters), so what is read is what runs.
 */
function validCommand(raw) {
  const s = typeof raw === 'string' ? raw.trim() : '';
  if (!s || s.length > MAX || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Cs}]/u.test(s)) return null;
  return s;
}

// A plain file's text (no link, 1 MB at most), or null.
function smallFile(p) {
  try {
    const st = fs.lstatSync(p);
    return st.isFile() && st.size <= 1 << 20 ? fs.readFileSync(p, 'utf8') : null;
  } catch {
    return null;
  }
}

/**
 * What the repo's package.json hints at, as text to show only: { setup: 'npm install', test: 'npm test', script } where
 * `script` is what that test script says. Null where there is nothing to hint at.
 */
function suggest(top) {
  let pkg = null;
  try {
    pkg = JSON.parse(String(smallFile(path.join(top, 'package.json')) || '').replace(/^\uFEFF/, ''));
  } catch {}
  if (!pkg || typeof pkg !== 'object' || Array.isArray(pkg)) return { setup: null, test: null, script: null };
  const has = (f) => fs.existsSync(path.join(top, f));
  const tool = has('pnpm-lock.yaml') ? 'pnpm' : has('yarn.lock') ? 'yarn' : has('bun.lock') || has('bun.lockb') ? 'bun' : 'npm';
  const deps = ['dependencies', 'devDependencies', 'optionalDependencies', 'workspaces'].some((k) => pkg[k] && typeof pkg[k] === 'object' && Object.keys(pkg[k]).length);
  const raw = pkg.scripts && typeof pkg.scripts === 'object' && typeof pkg.scripts.test === 'string' ? pkg.scripts.test : '';
  // npm's own placeholder ("Error: no test specified") is no test.
  const script = raw && !/no test specified/i.test(raw) ? raw.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Cs}]/gu, ' ').trim().slice(0, 300) : '';
  return { setup: deps ? `${tool} install` : null, test: script ? (tool === 'bun' ? 'bun run test' : `${tool} test`) : null, script: script || null };
}

function createWorktreePrefs({ settings, norm }) {
  const all = () => {
    const m = settings.get(KEY);
    return m && typeof m === 'object' && !Array.isArray(m) ? m : {};
  };
  /** { setup, test, port, skip } of the repo `main`: a value that isn't as it should be reads as not set. */
  function get(main) {
    const k = norm(main);
    const m = all();
    const p = Object.prototype.hasOwnProperty.call(m, k) && m[k] && typeof m[k] === 'object' ? m[k] : {};
    return {
      setup: validCommand(p.setup) || '', test: validCommand(p.test) || '', port: p.port === true,
      skip: Array.isArray(p.skip) ? p.skip.filter((x) => typeof x === 'string') : [],
    };
  }
  function set(main, patch) {
    const next = { ...get(main), ...patch };
    const m = { ...all() };
    const keep = {};
    for (const k of ['setup', 'test']) if (validCommand(next[k])) keep[k] = validCommand(next[k]);
    if (next.port === true) keep.port = true;
    if (next.skip && next.skip.length) keep.skip = next.skip.slice(0, 200);
    if (Object.keys(keep).length) m[norm(main)] = keep;
    else delete m[norm(main)];
    settings.set(KEY, m);
  }
  return { get, set };
}

module.exports = { createWorktreePrefs, validCommand, suggest };

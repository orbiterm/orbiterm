'use strict';
// Where Claude Code's command-line program is. The app may have started with a PATH that doesn't have it yet (the native
// installer adds ~/.local/bin for new shells, npm's folder may be missing), so the places the installers use are tried
// too, as mcp.js and notesai.js do. Looked for off the main thread, once per sign-in.
const fs = require('fs');
const os = require('os');
const path = require('path');

// A Windows folder written out in full: on a drive (C:\…, C:/…), on a share (\\host\share…), or either behind \\?\.
// Anything else (\bin, \\host, bin) would depend on the current drive or folder.
const fullWin = (d) =>
  /^[A-Za-z]:[\\/]/.test(d) || /^\\\\(?!\?\\)[^\\/]+\\[^\\/]+/.test(d) || /^\\\\\?\\(?:[A-Za-z]:\\|UNC\\[^\\/]+\\[^\\/]+)/i.test(d);

/**
 * A program on PATH, or null: terminals.js's `which` without blocking. PATH is read here rather than from where.exe, whose
 * output comes in the console's code page and loses a folder name's non-ASCII letters (C:\Users\Örnek\…). Only PATH's
 * own fully written folders are searched, never the current one, so a claude.exe left in the app's folder isn't taken.
 * On Windows a name without an extension is tried with PATHEXT's. A look takes 3 s at most (an offline share can hang
 * stat): then it's null, as where.exe's timeout was. `opts` (env, platform, stat, timeout) stand in for the system in tests.
 */
async function whichAsync(name, opts = {}) {
  if (typeof name !== 'string' || !name || /[\\/]/.test(name)) return null;
  const win = (opts.platform || process.platform) === 'win32';
  const env = opts.env || process.env;
  const stat = opts.stat || fs.promises.stat;
  const P = win ? path.win32 : path.posix;
  // Windows' variables don't mind case (PATH, Path): the first such name with a value.
  const get = (k) => {
    if (!win) return env[k];
    const key = Object.keys(env).find((x) => x.toUpperCase() === k.toUpperCase() && env[x]);
    return key === undefined ? undefined : env[key];
  };
  const raw = String(get('PATH') || '');
  // Windows: a ; inside double quotes is part of the folder, and the quotes go ("C:\a;b\bin", "C:\Program Files"\PowerShell\7);
  // %VAR% is filled in from the environment, an unknown one left as it is.
  const entries = win
    ? (raw.match(/(?:"[^"]*"?|[^;"])+/g) || []).map((d) => d.replace(/"/g, '').replace(/%([^%]+)%/g, (m, k) => get(k) || m))
    : raw.split(P.delimiter);
  const dirs = [];
  const had = new Set();
  for (const d of entries) {
    if (!d || !(win ? fullWin(d) : P.isAbsolute(d))) continue;
    const key = (win ? d.toLowerCase() : d).replace(/[\\/]+$/, '');
    if (!had.has(key)) (had.add(key), dirs.push(d));
  }
  let exts = [''];
  if (win && !P.extname(name)) {
    const seen = new Set();
    exts = String(get('PATHEXT') || '')
      .split(';')
      .map((e) => e.trim())
      .filter((e) => e.length > 1 && e.startsWith('.') && !seen.has(e.toUpperCase()) && seen.add(e.toUpperCase()));
    if (!exts.length) exts = ['.COM', '.EXE', '.BAT', '.CMD'];
  }
  const scan = async () => {
    for (const dir of dirs) {
      for (const ext of exts) {
        const file = P.join(dir, name + ext);
        if (await stat(file).then((s) => s.isFile(), () => false)) return file;
      }
    }
    return null;
  };
  let timer;
  const late = new Promise((resolve) => (timer = setTimeout(() => resolve(null), opts.timeout ?? 3000)));
  try {
    return await Promise.race([scan(), late]);
  } finally {
    clearTimeout(timer);
  }
}

const existsAsync = (p) => fs.promises.stat(p).then((s) => s.isFile(), () => false);

// What the last look found (null: nothing), for the sign-in's terminal and its status checks.
let found = null;

// The look under way, if any: calls made meanwhile share it, so an older, slower look can't overwrite a newer one.
let looking = null;

/** The full path of `claude`, or null, looked for now and remembered. `deps` stand in for the system in tests. */
function findClaudeAsync(deps) {
  if (deps) return look(deps);
  if (!looking) looking = look({}).finally(() => (looking = null));
  return looking;
}
async function look(deps) {
  const which = deps.which || whichAsync;
  const exists = deps.exists || existsAsync;
  const platform = deps.platform || process.platform;
  if (platform !== 'win32') return (found = await which('claude'));
  const home = deps.home || os.homedir();
  const appData = deps.appData || process.env.APPDATA || path.win32.join(home, 'AppData', 'Roaming');
  const own = path.win32.join(home, '.local', 'bin', 'claude.exe');
  const npm = path.win32.join(appData, 'npm', 'claude.cmd');
  found = (await which('claude.exe')) || ((await exists(own)) ? own : null) || (await which('claude.cmd')) || ((await exists(npm)) ? npm : null);
  return found;
}

/** The path the last look found, without looking again. */
const lastFound = () => found;

/** `claude` as the first word of a shell command: PowerShell's call operator on a quoted path on Windows, the quoted path
 *  elsewhere, or the bare name when there is no path (the shell's PATH may still have it). */
function commandFor(p, platform = process.platform) {
  if (typeof p !== 'string' || !p.trim()) return 'claude';
  return platform === 'win32' ? `& ${quoteFor(p, platform)}` : quoteFor(p, platform);
}

/** A shell-safe word for `platform`: PowerShell's single quotes on Windows, POSIX ones elsewhere (terminals.js's `quote`).
 *  PowerShell ends a single-quoted string at the typographic single quotes too: each of them is doubled, as ' is. */
const quoteFor = (s, platform) =>
  platform === 'win32' ? `'${String(s).replace(/['\u2018\u2019\u201A\u201B]/g, '$&$&')}'` : `'${String(s).replace(/'/g, `'\\''`)}'`;

module.exports = { findClaudeAsync, lastFound, commandFor, quoteFor, whichAsync, existsAsync };

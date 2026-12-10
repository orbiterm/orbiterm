'use strict';
// A path on another PC (\\host\share, //host/share) is never looked up: no file system call and no git names it. The
// engine leaves such folders and files out of Source Control's sources, git.js finds no repository there, the overlay
// takes it for no folder and doesn't follow a .git file's gitdir to one, and the share card doesn't show one. Local
// paths work as before. Real files in a temp folder; every fs and child_process call that names the share is noted.
//   node tests/unc-paths.selfcheck.js
const Module = require('module');
const fs = require('fs');
const os = require('os');
const path = require('path');

const tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'unc-paths-')));
const home = path.join(tmp, 'home');
fs.mkdirSync(home);
os.homedir = () => home;

const touched = [];
const named = (args) => args.some((a) => (typeof a === 'string' && a.includes('fileserver')) || (Array.isArray(a) && named(a)));
const spy = (obj, name, label) => {
  const orig = obj[name];
  const wrapped = function (...args) {
    if (named(args)) touched.push(`${label}(${args[0]})`);
    return orig.apply(this, args);
  };
  Object.assign(wrapped, orig);
  obj[name] = wrapped;
};
for (const n of ['stat', 'lstat', 'realpath', 'readFile', 'readdir', 'open', 'access']) spy(fs.promises, n, `fsp.${n}`);
for (const n of ['statSync', 'lstatSync', 'existsSync', 'readFileSync', 'readdirSync', 'openSync']) spy(fs, n, `fs.${n}`);
spy(fs.realpathSync, 'native', 'fs.realpathSync.native');
spy(fs, 'realpathSync', 'fs.realpathSync');
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  const m = realLoad.call(this, request, ...rest);
  if (request !== 'child_process' && request !== 'node:child_process') return m;
  const out = { ...m };
  for (const n of ['spawn', 'execFile']) spy(out, n, n);
  return out;
};

const { createEngine } = require('../src/engine');
const { createGit } = require('../src/git');
const { createOverlay } = require('../src/overlay');
const { createShareCard } = require('../src/sharecard');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};
const noneTouched = (what) => {
  check(touched.length === 0, `${what}: nothing named the share${touched.length ? ` (${touched.join(', ')})` : ''}`);
  touched.length = 0;
};

const SHARE = '\\\\fileserver\\share\\proj';
const SHARE_FWD = '//fileserver/share/proj';
const local = path.join(tmp, 'proj');
fs.mkdirSync(local);
const file = path.join(local, 'a.js');
fs.writeFileSync(file, '');

(async () => {
  // ---- engine: Source Control's sources ----
  // The engine's own object, caught as its constructor sets its globals, so its sessions and files can be set here.
  let engine = null;
  Object.defineProperty(Object.prototype, 'G', {
    configurable: true,
    set(v) {
      if (this.constructor && this.constructor.name === 'RadarEngine') engine = this;
      Object.defineProperty(this, 'G', { value: v, writable: true, enumerable: true, configurable: true });
    },
  });
  const api = createEngine({ claudeDir: path.join(tmp, 'claude'), ledgerFile: path.join(tmp, 'ledger.json'), limitsDir: tmp, codexHooks: {}, cursorHooks: {}, cursorDir: path.join(tmp, 'cursor') });
  delete Object.prototype.G;
  const now = Date.now();
  engine.sessions.set('s1', { cwd: SHARE, live: true, lastTs: now });
  engine.sessions.set('s2', { cwd: SHARE_FWD, live: true, lastTs: now });
  engine.sessions.set('s3', { cwd: local, live: true, lastTs: now });
  const wrote = (p, s) => ({ p, w: 1, editors: new Map([[s, { s }]]) });
  engine.G.files.set('f1', wrote(`${SHARE_FWD}/b.js`, 's2'));
  engine.G.files.set('f2', wrote(file, 's3'));
  check(JSON.stringify(api.gitSources()) === JSON.stringify([local]), `gitSources leaves out the share's folders (${JSON.stringify(api.gitSources())})`);
  check(JSON.stringify(api.written()) === JSON.stringify({ [file]: ['s3'] }), `written leaves out the share's files (${JSON.stringify(api.written())})`);

  // ---- git.js: no repository on a share ----
  const r = await createGit({ folders: () => [SHARE, SHARE_FWD] }).handle({ type: 'repos' });
  check(Array.isArray(r.repos) && r.repos.length === 0, 'Source Control finds no repository on a share');
  noneTouched('git.js');

  // ---- overlay ----
  fs.mkdirSync(path.join(home, 'docs'));
  const accounts = { webJSON: () => ({}), lastAccount: () => 'acct' };
  const overlay = createOverlay({ dataDir: path.join(tmp, 'data'), claudeDir: path.join(tmp, 'claude'), live: () => [], accounts });
  check(overlay.expand(SHARE) === '' && overlay.expand(SHARE_FWD) === '', 'expand: a share is no folder');
  check(overlay.expand('~/docs') === path.join(home, 'docs') && overlay.expand(local) === local, 'expand: local folders as before');
  check((await overlay.locate(SHARE)) === '', 'locate: a share is not found');
  check((await overlay.locate(local)) === local, 'locate: a local folder is');
  const list = await overlay.handle({ type: 'listDir', path: SHARE_FWD });
  check(list.path === home, `listDir: a share opens at home (${list.path})`);
  const info = await overlay.handle({ type: 'gitInfo', path: SHARE });
  check(info.repo === false, 'gitInfo: a share is no repo');
  const acct = await overlay.handle({ type: 'claudeAccounts', dir: SHARE_FWD });
  check(acct && acct.last === undefined, 'claudeAccounts: a share has no repo to remember an account for');
  const slots = [{ dir: SHARE, name: 'net' }, null, null, null, null];
  const saved = await overlay.handle({ type: 'saveSlots', slots });
  check(!!saved.error && !fs.existsSync(path.join(tmp, 'data', 'shortcuts.json')), 'saveSlots: a share is not saved as a new shortcut');
  check((await overlay.top(SHARE)) === null && (await overlay.top(SHARE_FWD)) === null, 'top: a chat in a share has no repo');
  noneTouched('overlay');

  // A .git file whose gitdir is on a share isn't followed, written either way; a local one is.
  const linked = (name, target) => {
    const dir = path.join(tmp, name);
    fs.mkdirSync(dir);
    fs.writeFileSync(path.join(dir, '.git'), `gitdir: ${target}\n`);
    return dir;
  };
  check((await overlay.handle({ type: 'gitInfo', path: linked('wt1', `${SHARE}\\.git\\worktrees\\wt1`) })).repo === false, 'gitdir on a share (\\\\): not followed');
  check((await overlay.handle({ type: 'gitInfo', path: linked('wt2', `${SHARE_FWD}/.git/worktrees/wt2`) })).repo === false, 'gitdir on a share (//): not followed');
  // A relative gitdir that only becomes a share once resolved, as on Windows for a folder on one. A POSIX resolve never
  // gives a "//" path, so it's made to here, for that folder's gitdir alone.
  const wt5 = linked('wt5', '../gd5');
  const resolve = path.resolve;
  path.resolve = (...a) => (a.length === 2 && a[0] === wt5 && a[1] === '../gd5' ? `${SHARE_FWD}/.git/worktrees/wt5` : resolve(...a));
  try {
    check((await overlay.handle({ type: 'gitInfo', path: wt5 })).repo === false, 'gitdir that resolves to a share: not followed');
  } finally {
    path.resolve = resolve;
  }
  noneTouched('gitdir');
  const gd = path.join(tmp, 'main', '.git', 'worktrees', 'wt3');
  fs.mkdirSync(gd, { recursive: true });
  fs.writeFileSync(path.join(gd, 'HEAD'), 'ref: refs/heads/feature\n');
  const wt3 = await overlay.handle({ type: 'gitInfo', path: linked('wt3', '../main/.git/worktrees/wt3') });
  check(wt3.repo === true && wt3.worktree === true && wt3.branch === 'feature', 'a local gitdir is followed as before');
  const okSlots = await overlay.handle({ type: 'saveSlots', slots: [{ dir: local, name: 'proj' }, null, null, null, null] });
  check(Array.isArray(okSlots.slots) && okSlots.slots[0] && okSlots.slots[0].dir === local, 'saveSlots: a local folder is saved');

  // ---- share card: shown in Explorer only from Downloads, never from a share ----
  const downloads = path.join(tmp, 'Downloads');
  fs.mkdirSync(downloads);
  const card = path.join(downloads, 'card.png');
  fs.writeFileSync(card, 'x');
  const shown = [];
  const share = createShareCard({ shell: { showItemInFolder: (p) => shown.push(p) }, downloads: () => downloads, apiBase: 'https://api.example.test' });
  check((await share.handle({ type: 'revealFile', path: `${SHARE}\\card.png` })) === false, 'revealFile: a file on a share is refused');
  check((await share.handle({ type: 'revealFile', path: `${SHARE_FWD}/card.png` })) === false, 'revealFile: //host/share too');
  noneTouched('share card');
  check((await share.handle({ type: 'revealFile', path: card })) === true && shown[0] === card, 'revealFile: a saved card in Downloads is shown');

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

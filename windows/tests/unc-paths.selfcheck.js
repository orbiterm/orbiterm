'use strict';
// A path on another PC (\\host\share, //host/share, \??\UNC\host\share) is never looked up: no file system call and no git names it. The
// engine leaves such folders and files out of Source Control's sources, git.js finds no repository there, the overlay
// takes it for no folder, shows a saved shortcut there as missing and doesn't follow a .git file's gitdir to one (nor do
// the worktree look, Clean Up and the notes' projects), git isn't run where finding the repo would open one, and the
// share card doesn't show one. Local paths work as before. Real files in a temp folder (git with no global or system
// config); every fs and child_process call that names the share is noted, and every program started.
//   node tests/unc-paths.selfcheck.js
const Module = require('module');
const fs = require('fs');
const os = require('os');
const path = require('path');

const tmp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'unc-paths-')));
const home = path.join(tmp, 'home');
fs.mkdirSync(home);
os.homedir = () => home;
fs.writeFileSync(path.join(tmp, 'gitconfig'), '');
process.env.GIT_CONFIG_GLOBAL = path.join(tmp, 'gitconfig');
process.env.GIT_CONFIG_NOSYSTEM = '1';

const touched = [];
const started = [];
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
  const noted = out.spawn;
  out.spawn = (file, args, ...rest) => (started.push(args || []), noted(file, args, ...rest));
  return out;
};

const { createEngine } = require('../src/engine');
const { createGit, readGuards } = require('../src/git');
const { createOverlay } = require('../src/overlay');
const { createShareCard } = require('../src/sharecard');
const { info: shipInfo, createGitShip } = require('../src/gitship');
const { worktreeOf } = require('../src/cleanup');
const { projectDir } = require('../src/notesprojects');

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
const SHARE_NT = '\\??\\UNC\\fileserver\\share\\proj';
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
  // A shortcut saved on a share before such ones were refused: shown as missing, never looked at.
  fs.writeFileSync(path.join(tmp, 'data', 'shortcuts.json'), JSON.stringify([{ name: 'net', dir: SHARE, ino: '5', dev: '7' }, { name: 'net2', dir: SHARE_FWD }, null, null, null]));
  const got = (await overlay.handle({ type: 'getSlots' })).slots;
  check(got[0].missing === true && got[1].missing === true && got[0].dir === SHARE, 'getSlots: a saved shortcut on a share shows as missing');
  noneTouched('saved shortcuts');

  // The same .git files, read by the worktree look (gitship.js), Clean Up and the notes' projects: not followed.
  for (const [name, target] of [['wt6', `${SHARE}\\.git\\worktrees\\wt6`], ['wt7', `${SHARE_FWD}/.git/worktrees/wt7`]]) {
    const dir = linked(name, target);
    check(shipInfo(dir) === null, `gitship info: a gitdir on a share is not followed (${name})`);
    const wt = worktreeOf(dir);
    check(!!wt && wt.main === dir && wt.linked === false, `Clean Up: a gitdir on a share is not followed (${name})`);
    check(projectDir(dir) === dir, `notes' project: a gitdir on a share is not followed, the folder is its own (${name})`);
  }
  // A worktree's own git folder whose commondir names a share: that is no project either.
  const gd8 = path.join(tmp, 'main8', '.git', 'worktrees', 'wt8');
  fs.mkdirSync(gd8, { recursive: true });
  fs.writeFileSync(path.join(gd8, 'commondir'), `${SHARE}\\.git\n`);
  const wt8 = linked('wt8', gd8);
  const project8 = projectDir(wt8);
  check(project8 === wt8, `notes' project: a commondir on a share is not taken (${project8})`);
  // A bare repo's worktree: its folder is the one its commondir names. Not when that is on a share.
  const bareTree = (name, common) => {
    const gd = path.join(tmp, 'bare', 'worktrees', name);
    fs.mkdirSync(gd, { recursive: true });
    fs.writeFileSync(path.join(gd, 'HEAD'), 'ref: refs/heads/feature\n');
    fs.writeFileSync(path.join(gd, 'commondir'), `${common}\n`);
    return linked(name, gd);
  };
  for (const [name, common] of [['wt10', `${SHARE}\\.git`], ['wt11', `${SHARE_FWD}/.git`]]) {
    const got = shipInfo(bareTree(name, common));
    check(got === null, `gitship info: a commondir on a share is not taken (${name}: ${JSON.stringify(got)})`);
  }
  noneTouched('gitdir in gitship, Clean Up and the notes');
  const wt3info = shipInfo(path.join(tmp, 'wt3'));
  check(!!wt3info && wt3info.linked === true && wt3info.branch === 'feature' && wt3info.main === path.join(tmp, 'main'), 'gitship info: a local gitdir is followed as before');
  const wt12info = shipInfo(bareTree('wt12', '../..'));
  check(!!wt12info && wt12info.linked === true && wt12info.main === path.join(tmp, 'bare'), "gitship info: a local commondir is taken as before");
  const wt9 = worktreeOf(linked('wt9', gd));
  check(!!wt9 && wt9.linked === true && wt9.branch === 'feature' && wt9.main === path.join(tmp, 'main'), 'Clean Up: a local gitdir is followed as before');
  check(shipInfo(SHARE) === null && shipInfo(SHARE_FWD) === null, 'gitship info: a folder on a share is no repo');
  noneTouched('gitship info');

  // ---- git itself: finding a repo, it follows a .git file's gitdir, a git folder's commondir and (git worktree list)
  // the worktrees a repo lists; git isn't run where one of them is on a share ----
  const ranIn = (dir) => started.some((args) => args.some((a) => typeof a === 'string' && a.includes(dir)));
  const put = (file, text) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
    return path.dirname(file);
  };
  const g1 = path.join(put(path.join(tmp, 'g1', '.git'), `gitdir: ${SHARE}\\.git\n`), 'src');
  fs.mkdirSync(g1);
  const g2 = put(path.join(tmp, 'g2', '.git'), `gitdir: ${SHARE_FWD}/.git\n`);
  put(path.join(tmp, 'g3-git', 'commondir'), `${SHARE_FWD}/.git\n`);
  const g3 = put(path.join(tmp, 'g3', '.git'), `gitdir: ${path.join(tmp, 'g3-git')}\n`);
  const g4 = path.dirname(put(path.join(tmp, 'g4', '.git', 'commondir'), `${SHARE}\\.git\n`));
  put(path.join(tmp, 'g5', 'HEAD'), 'ref: refs/heads/main\n');
  const g5 = path.join(put(path.join(tmp, 'g5', 'commondir'), `${SHARE_FWD}/.git\n`), 'sub');
  fs.mkdirSync(g5);
  const g6 = path.join(put(path.join(tmp, 'g6', '.git'), `gitdir: ${SHARE_FWD}/.git\n`), 'inner');
  fs.mkdirSync(path.join(g6, '.git'), { recursive: true });
  const g7 = path.dirname(path.dirname(path.dirname(put(path.join(tmp, 'g7', '.git', 'worktrees', 'x', 'gitdir'), `${SHARE}\\x\\.git\n`))));
  const g8 = path.join(tmp, 'g8');
  fs.mkdirSync(g8);
  // A folder link: without the type, Node on Windows would look the share up to tell.
  fs.symlinkSync(`${SHARE_FWD}/.git`, path.join(g8, '.git'), 'dir');
  const g9 = put(path.join(tmp, 'g9', '.git'), `gitdir: ${SHARE_NT}\\.git\n`);
  const why = {
    [g1]: "a .git file above it whose gitdir is on a share (\\\\)", [g2]: 'a .git file whose gitdir is on a share (//)',
    [g3]: 'a .git file whose git folder has its commondir on a share', [g4]: 'a .git folder whose commondir is on a share',
    [g5]: 'a folder above it shaped as a repo, its commondir on a share', [g6]: "an empty .git folder below a .git file naming a share",
    [g7]: 'a repo listing a worktree on a share', [g8]: 'a .git that is a link',
    [g9]: 'a .git file whose gitdir is on a share (\\??\\UNC)',
  };
  check((await readGuards(SHARE)) === null && (await readGuards(SHARE_FWD)) === null, 'git not run: a folder on a share');
  for (const [dir, what] of Object.entries(why)) check((await readGuards(dir)) === null && !ranIn(dir), `git not run: ${what}`);
  const sc = await createGit({ folders: () => Object.keys(why) }).handle({ type: 'repos' });
  check(Array.isArray(sc.repos) && sc.repos.length === 0 && !Object.keys(why).some(ranIn), 'Source Control: no repository found in them, and git not run there');
  const merged = { top: g2, pr: { state: 'MERGED', headSha: 'f'.repeat(40) }, gone: false, detached: false };
  const kept = await createGitShip({ trash: async () => {} }).revalidate(merged);
  check(kept.pr.state === 'MERGED' && !ranIn(g2), "a merged pull request's check: not run there, the answer kept");
  noneTouched('git where finding the repo would open a share');
  check(!!(await readGuards(local)) && ranIn(local), 'git is run in a local folder as before');
  const wt3dir = path.join(tmp, 'wt3');
  const before = ranIn(wt3dir);
  await readGuards(wt3dir);
  check(!before && ranIn(wt3dir), '...and where a .git file names a local git folder');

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

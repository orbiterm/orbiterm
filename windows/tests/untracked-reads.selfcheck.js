'use strict';
// git.js reads a new (untracked) file for Source Control's line count and its diff only when the file it really is
// (links followed) is inside the repository: a link in the repo to a file outside it, or a path through a linked folder
// (Git for Windows lists the files inside a junction), is never read. A plain new file, and a link to another file in
// the repo, are shown as before. Real git in a temp repo (no global or system config); its status is wrapped to also
// list a file through a linked folder, as it would be on Windows. The wrapper is a Node script, so it runs on Windows
// too (which starts no shell script).
//   node tests/untracked-reads.selfcheck.js
const Module = require('module');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const tmp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'untracked-')));
fs.writeFileSync(path.join(tmp, 'gitconfig'), '');
process.env.GIT_CONFIG_GLOBAL = path.join(tmp, 'gitconfig');
process.env.GIT_CONFIG_NOSYSTEM = '1';
const wrapper = path.join(tmp, 'git-wrapper.js');
fs.writeFileSync(wrapper, [
  "const r = require('child_process').spawnSync(process.argv[2], process.argv.slice(3), { stdio: 'inherit' });",
  "if (process.argv.slice(3).includes('status')) require('fs').writeSync(1, '?? linked/outside.txt\\0');",
  'process.exit(r.status === null ? 1 : r.status);',
  '',
].join('\n'));
// Each git git.js starts runs through the wrapper: node <wrapper> <git> <args>.
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  const m = realLoad.call(this, request, ...rest);
  if (request !== 'child_process' && request !== 'node:child_process') return m;
  return { ...m, spawn: (exe, args, opts) => m.spawn(process.execPath, [wrapper, exe, ...args], opts) };
};
const { createGit } = require('../src/git');
const i18n = require('../src/i18n');
i18n.init({ settings: { get: () => 'en' }, web: path.join(__dirname, '..', '..', 'mac', 'Resources', 'web') });

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

const repo = path.join(tmp, 'repo');
const outside = path.join(tmp, 'outside');
fs.mkdirSync(outside);
fs.writeFileSync(path.join(outside, 'outside.txt'), 'one\ntwo\n');
const env = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.test', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.test' };
const git = (...args) => cp.execFileSync('git', args, { cwd: repo, env, stdio: ['ignore', 'pipe', 'pipe'] });
cp.execFileSync('git', ['init', '-q', '-b', 'main', repo], { env });
fs.writeFileSync(path.join(repo, 'tracked.txt'), 'kept\n');
git('add', '.');
git('commit', '-qm', 'first');
fs.writeFileSync(path.join(repo, 'plain.txt'), 'a\nb\nc\n');
fs.writeFileSync(path.join(repo, 'notes.txt'), 'inside\n');
fs.symlinkSync(path.join(outside, 'outside.txt'), path.join(repo, 'away.txt'));
fs.symlinkSync('notes.txt', path.join(repo, 'near.txt'));
fs.symlinkSync(outside, path.join(repo, 'linked'));
// A folder beside the repo whose name starts with the repo's: still outside it.
fs.mkdirSync(path.join(tmp, 'repo2'));
fs.writeFileSync(path.join(tmp, 'repo2', 'outside.txt'), 'beside\n');
fs.symlinkSync(path.join(tmp, 'repo2', 'outside.txt'), path.join(repo, 'beside.txt'));

(async () => {
  const sc = createGit({ folders: () => [repo] });
  const listed = await sc.handle({ type: 'repos' });
  const r = (listed.repos || [])[0];
  check(!!r, 'the repo is listed');
  const file = (p) => (r ? r.files.find((f) => f.path === p) : null);
  check(file('plain.txt') && file('plain.txt').add === 3, 'a plain new file: its lines counted');
  check(file('linked/outside.txt') && file('linked/outside.txt').add === null, 'a new file through a linked folder: not read (no count)');

  const diff = (p) => sc.handle({ type: 'diff', root: r.root, path: p });
  const noDiff = i18n.t('gitNative.note.noDiff');
  let d = await diff('plain.txt');
  check(d.untracked === true && d.diff.includes('+a\n+b\n+c'), 'a plain new file: its whole text as the diff');
  d = await diff('away.txt');
  check(!d.diff && d.note === noDiff, 'a new link to a file outside the repo: not read');
  d = await diff('linked/outside.txt');
  check(!d.diff && d.note === noDiff, 'a file through a link to a folder outside the repo: not read');
  d = await diff('beside.txt');
  check(!d.diff && d.note === noDiff, 'a new link to a file in a folder beside the repo, named like it: not read');
  d = await diff('near.txt');
  check(d.untracked === true && d.diff.includes('+inside'), 'a new link to a file inside the repo: shown');

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

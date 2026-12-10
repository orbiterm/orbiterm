'use strict';
// git.js readGuards and gitship.js mergeDriverGuards: a repo's own filter and merge drivers are switched off with `-c`
// pairs, which git splits at the first "=". A driver whose name holds "=" can't be switched off that way, so that repo
// gets no reads, no gh and no merge-tree check at all; drivers with ordinary names get the same pairs as before. Real
// git in temp repos (no global or system config); gh is a stand-in script on PATH.
//   node tests/git-guards.selfcheck.js
const Module = require('module');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'git-guards-')));
fs.writeFileSync(path.join(tmp, 'gitconfig'), '');
process.env.GIT_CONFIG_GLOBAL = path.join(tmp, 'gitconfig');
process.env.GIT_CONFIG_NOSYSTEM = '1';
const bin = path.join(tmp, 'bin');
fs.mkdirSync(bin);
fs.writeFileSync(path.join(bin, 'gh'), [
  '#!/bin/sh',
  'case "$1 $2" in',
  '  "pr view") echo \'{"number":7,"url":"https://example.test/o/r/pull/7","title":"t","state":"OPEN"}\' ;;',
  '  "repo view") echo \'{"mergeCommitAllowed":false,"squashMergeAllowed":true,"rebaseMergeAllowed":true}\' ;;',
  'esac',
  'exit 0',
  '',
].join('\n'), { mode: 0o755 });
process.env.PATH = `${bin}${path.delimiter}${process.env.PATH}`;

// Every program git.js and gitship.js start is noted: what, with which arguments and environment.
const started = [];
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  const m = realLoad.call(this, request, ...rest);
  if (request !== 'child_process' && request !== 'node:child_process') return m;
  return { ...m, spawn: (exe, args, opts) => (started.push({ exe, args, opts }), m.spawn(exe, args, opts)) };
};
const { readGuards, createGit } = require('../src/git');
const { createGitShip, ghEnv } = require('../src/gitship');
require('../src/i18n').init({ settings: { get: () => 'en' }, web: path.join(__dirname, '..', '..', 'mac', 'Resources', 'web') });
const ship = createGitShip({ trash: async () => {} });

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

const env = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.test', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.test' };
const git = (dir, ...args) => cp.execFileSync('git', args, { cwd: dir, env, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
// A repo whose main and feature branches both change a.txt, with the given local config; its .txt files use `merge`.
function repo(name, config, merge) {
  const dir = path.join(tmp, name);
  git(tmp, 'init', '-q', '-b', 'main', dir);
  fs.writeFileSync(path.join(dir, '.gitattributes'), `*.txt merge=${merge}\n`);
  fs.writeFileSync(path.join(dir, 'a.txt'), 'base\n');
  git(dir, 'add', '.');
  git(dir, 'commit', '-qm', 'base');
  git(dir, 'branch', 'feature');
  fs.writeFileSync(path.join(dir, 'a.txt'), 'main\n');
  git(dir, 'commit', '-qam', 'main');
  git(dir, 'worktree', 'add', '-q', path.join(tmp, `${name}-wt`), 'feature');
  fs.writeFileSync(path.join(tmp, `${name}-wt`, 'a.txt'), 'feature\n');
  git(path.join(tmp, `${name}-wt`), 'commit', '-qam', 'feature');
  git(dir, 'update-ref', 'refs/remotes/origin/main', 'main');
  for (const [k, v] of config) git(dir, 'config', k, v);
  return dir;
}
const plain = repo('plain', [['filter.tidy.clean', 'cat'], ['filter.tidy.smudge', 'cat'], ['merge.keep.driver', 'true']], 'keep');
const eqFilter = repo('eqfilter', [['filter.a=b.clean', 'cat']], 'keep');
const eqMerge = repo('eqmerge', [['merge.x=y.driver', 'true']], 'x=y');
// What ran in `dir`: git's (-C dir) and gh's (its cwd).
const ranIn = (dir, from = 0) => started.slice(from).filter((c) => c.args[1] === dir || (c.opts && c.opts.cwd === dir));
const gitWords = (c) => c.args.filter((a, i) => i > 1 && c.args[i - 1] !== '-c' && a !== '-c');

(async () => {
  // ---- readGuards ----
  const plainGuards = await readGuards(plain);
  check(JSON.stringify(plainGuards) === JSON.stringify(['-c', 'log.showSignature=false', '-c', 'filter.tidy.clean=', '-c', 'filter.tidy.smudge=']),
    `ordinary filter names: the same guards as before (${JSON.stringify(plainGuards)})`);
  check((await readGuards(eqFilter)) === null, 'a filter named with "=": no guards (null)');
  let at = started.length;
  check((await readGuards(eqFilter)) === null && ranIn(eqFilter, at).length === 0, 'that answer is kept: asked again, git is not run');

  // ---- Source Control's reads (git.js read) ----
  at = started.length;
  const listed = await createGit({ folders: () => [plain, eqFilter] }).handle({ type: 'repos' });
  const roots = (listed.repos || []).map((r) => r.root);
  check(roots.length === 1 && path.normalize(roots[0]) === plain, `only the repo whose reads can be guarded is listed (${JSON.stringify(roots)})`);
  const eqWords = ranIn(eqFilter, at).map(gitWords);
  check(eqWords.every((w) => w[0] === 'config'), `no git command but the config read ran in it (${JSON.stringify(eqWords)})`);
  const status = ranIn(plain, at).find((c) => c.args.includes('status'));
  check(!!status && status.args.join(' ').includes('-c filter.tidy.clean= -c filter.tidy.smudge= status'), 'the other repo\'s status runs with its guards');

  // ---- a worktree's status (gitship.js) ----
  const wt = path.join(tmp, 'eqfilter-wt');
  const known = { kept: true };
  at = started.length;
  check((await ship.worktreeStatus(wt, known)) === known, 'worktree status that can\'t be guarded: unknown, the last known state stays');
  check((await ship.worktreeStatus(wt, known, true)) === null, '...and null when asked strictly');
  check(!ranIn(wt, at).some((c) => c.args.includes('status')), '...and git status never ran there');
  const ws = await ship.worktreeStatus(path.join(tmp, 'plain-wt'));
  check(!!ws && ws.branch === 'feature', 'a worktree with ordinary drivers is read');
  // gitship's other reads (the Delete sheet's: commits only a detached HEAD holds, the worktrees).
  const detached = (top) => ({ top, main: top, detached: true, gone: false, localSha: '', branch: '', ahead: 0, upstream: null, pr: null });
  at = started.length;
  const del = await ship.deletePage(detached(eqFilter));
  const delWords = ranIn(eqFilter, at).map(gitWords);
  check(del.orphans === 0 && delWords.every((w) => w[0] === 'config'), `gitship's reads where they can't be guarded: none run (${JSON.stringify(delWords)})`);
  at = started.length;
  await ship.deletePage(detached(plain));
  check(ranIn(plain, at).some((c) => c.args.includes('rev-list')), '...and run with ordinary drivers');

  // ---- gh in a worktree ----
  const remote = { name: 'origin', owner: 'o', repo: 'r', host: 'github.com', kind: 'github' };
  const prOf = (top) => ({ top, ghSignedIn: true, remote, detached: false, gone: false, upstream: 'origin/feature', branch: 'feature', pushRemote: null, pr: null });
  at = started.length;
  let pr = await ship.prStatus(prOf(eqFilter));
  check(pr.pr === null && pr.ok === false, 'gh pr view where the reads can\'t be guarded: not told (its failure answer)');
  check(ranIn(eqFilter, at).every((c) => !/gh$/.test(c.exe)), '...and gh never ran there');
  at = started.length;
  pr = await ship.prStatus(prOf(plain));
  const ghRun = ranIn(plain, at).find((c) => /gh$/.test(c.exe));
  check(pr.ok === true && pr.pr && pr.pr.number === 7, 'gh pr view with ordinary drivers is asked');
  const pairs = ghRun ? Array.from({ length: Number(ghRun.opts.env.GIT_CONFIG_COUNT) }, (_, i) => `${ghRun.opts.env[`GIT_CONFIG_KEY_${i}`]}=${ghRun.opts.env[`GIT_CONFIG_VALUE_${i}`]}`) : [];
  check(JSON.stringify(pairs) === JSON.stringify(['core.fsmonitor=false', 'core.longpaths=true', 'log.showSignature=false', 'filter.tidy.clean=', 'filter.tidy.smudge=']),
    `...with the folder's guards in its environment (${JSON.stringify(pairs)})`);
  const e = ghEnv('example.test', ['-c', 'log.showSignature=false', '-c', 'filter.tidy.clean=']);
  check(e.GH_HOST === 'example.test' && e.GIT_CONFIG_COUNT === '4' && e.GIT_CONFIG_KEY_3 === 'filter.tidy.clean' && e.GIT_CONFIG_VALUE_3 === '',
    'ghEnv: an ordinary guard becomes its key and value');

  // ---- merge-tree ----
  const mergeOf = (top) => ({ top, baseRev: 'main', base: 'main', branch: 'feature', detached: false, baseFolder: null, ahead: 1, dirty: 0, remote, pr: { mergeable: 'CONFLICTING', base: 'main' } });
  at = started.length;
  let m = await ship.mergeCheck(mergeOf(eqMerge));
  check(!!m.problem && m.conflicts.length === 0, `merge check where a merge driver is named with "=": a problem, never "clean" (${m.problem})`);
  check(!ranIn(eqMerge, at).some((c) => c.args.includes('merge-tree')), '...and merge-tree never ran there');
  at = started.length;
  m = await ship.mergeCheck(mergeOf(plain));
  const mt = ranIn(plain, at).find((c) => c.args.includes('merge-tree'));
  check(JSON.stringify(m.conflicts) === '["a.txt"]' && !m.problem, 'a merge driver with an ordinary name: replaced by false, so the conflict shows');
  check(!!mt && mt.args.join(' ').includes('-c merge.keep.driver=false merge-tree'), '...its guard as before');

  at = started.length;
  let page = await ship.prMergePage(mergeOf(eqFilter));
  check(page.method === 'merge' && !ranIn(eqFilter, at).some((c) => /gh$/.test(c.exe)), 'merge-PR sheet where the reads can\'t be guarded: gh not run, the usual way kept');
  at = started.length;
  page = await ship.prMergePage(mergeOf(eqMerge));
  check(page.method === 'squash' && page.conflicts === undefined && !ranIn(eqMerge, at).some((c) => c.args.includes('merge-tree')),
    'merge-PR sheet where a merge driver is named with "=": no conflict list, merge-tree not run');
  page = await ship.prMergePage(mergeOf(plain));
  check(JSON.stringify(page.conflicts) === '["a.txt"]', 'merge-PR sheet with ordinary drivers lists the conflict');

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

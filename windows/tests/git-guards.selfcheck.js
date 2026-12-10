'use strict';
// git.js readGuards and gitship.js mergeDriverGuards: a repo's own filter and merge drivers are switched off with `-c`
// pairs, which git splits at the first "=". A driver whose name holds "=", a tab or bytes that aren't UTF-8 can't be
// switched off that way, nor can any when git can't list them (a broken config): that repo gets no reads, no gh and no
// merge-tree check at all. Drivers with ordinary names get the same pairs as before, one with an empty name too. Reads
// run none of the repo's hooks and don't look inside a submodule, and merge-tree has the reads' guards as well (with
// merge.renormalize it runs filters). Real git in temp repos (no global or system config); gh is a stand-in on PATH (a
// Node script started in its place, so Windows runs it too); a driver or hook that runs leaves a file behind.
//   node tests/git-guards.selfcheck.js
const Module = require('module');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const tmp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'git-guards-')));
fs.writeFileSync(path.join(tmp, 'gitconfig'), '');
process.env.GIT_CONFIG_GLOBAL = path.join(tmp, 'gitconfig');
process.env.GIT_CONFIG_NOSYSTEM = '1';
const bin = path.join(tmp, 'bin');
fs.mkdirSync(bin);
// gh where gitship looks for it (gh.exe on Windows); what runs in its place is gh.js, with Node.
const GH = path.join(bin, process.platform === 'win32' ? 'gh.exe' : 'gh');
fs.writeFileSync(GH, '');
const ghScript = path.join(tmp, 'gh.js');
fs.writeFileSync(ghScript, [
  'const said = process.argv.slice(2, 4).join(" ");',
  'if (said === "pr view") console.log(\'{"number":7,"url":"https://example.test/o/r/pull/7","title":"t","state":"OPEN"}\');',
  'if (said === "repo view") console.log(\'{"mergeCommitAllowed":false,"squashMergeAllowed":true,"rebaseMergeAllowed":true}\');',
  '',
].join('\n'));
const isGh = (c) => c.exe === GH;
process.env.PATH = `${bin}${path.delimiter}${process.env.PATH}`;

// Every program git.js and gitship.js start is noted: what, with which arguments and environment.
const started = [];
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  const m = realLoad.call(this, request, ...rest);
  if (request !== 'child_process' && request !== 'node:child_process') return m;
  const run = (exe, args, opts) => (exe === GH ? m.spawn(process.execPath, [ghScript, ...args], opts) : m.spawn(exe, args, opts));
  return { ...m, spawn: (exe, args, opts) => (started.push({ exe, args, opts }), run(exe, args, opts)) };
};
const { readGuards, createGit, NO_HOOKS } = require('../src/git');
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
// A repo with a.txt committed, and nothing else.
function small(name) {
  const dir = path.join(tmp, name);
  git(tmp, 'init', '-q', '-b', 'main', dir);
  fs.writeFileSync(path.join(dir, 'a.txt'), 'base\n');
  git(dir, 'add', '.');
  git(dir, 'commit', '-qm', 'base');
  return dir;
}
// A command that leaves `marks/<name>` behind (a filter's: it passes its input through), and whether it ran (and forgets it).
fs.mkdirSync(path.join(tmp, 'marks'));
const mark = (name) => `touch '${path.join(tmp, 'marks', name)}'; cat`;
const ran = (name) => {
  const p = path.join(tmp, 'marks', name);
  const was = fs.existsSync(p);
  fs.rmSync(p, { force: true });
  return was;
};
// a.txt as changed for git (its time), not for its size: what's in it is read again, through the filters.
let tick = 0;
const touch = (dir) => {
  const t = new Date(Date.UTC(2020, 0, 1) + ++tick * 60_000);
  fs.utimesSync(path.join(dir, 'a.txt'), t, t);
};
const sourceControl = (dir) => createGit({ folders: () => [dir] }).handle({ type: 'repos' });

const plain = repo('plain', [['filter.tidy.clean', 'cat'], ['filter.tidy.smudge', 'cat'], ['merge.keep.driver', 'true']], 'keep');
const eqFilter = repo('eqfilter', [['filter.a=b.clean', 'cat']], 'keep');
const eqMerge = repo('eqmerge', [['merge.x=y.driver', 'true']], 'x=y');
// What ran in `dir`: git's (-C dir) and gh's (its cwd).
const ranIn = (dir, from = 0) => started.slice(from).filter((c) => c.args[1] === dir || (c.opts && c.opts.cwd === dir));
const gitWords = (c) => c.args.filter((a, i) => i > 1 && c.args[i - 1] !== '-c' && a !== '-c');
const BASE = ['-c', 'log.showSignature=false', '-c', `core.hooksPath=${NO_HOOKS}`];

(async () => {
  // ---- readGuards ----
  const plainGuards = await readGuards(plain);
  check(JSON.stringify(plainGuards) === JSON.stringify([...BASE, '-c', 'filter.tidy.clean=', '-c', 'filter.tidy.smudge=']),
    `ordinary filter names: the same guards as before, with no hooks (${JSON.stringify(plainGuards)})`);
  check((await readGuards(eqFilter)) === null, 'a filter named with "=": no guards (null)');
  let at = started.length;
  check((await readGuards(eqFilter)) === null && ranIn(eqFilter, at).length === 0, 'that answer is kept: asked again, git is not run');
  const tabbed = small('tabbed');
  fs.appendFileSync(path.join(tabbed, '.git', 'config'), '[filter "a\tb"]\n\tclean = cat\n');
  check((await readGuards(tabbed)) === null, 'a filter named with a tab: null');
  const bytes = small('bytes');
  fs.appendFileSync(path.join(bytes, '.git', 'config'), Buffer.concat([Buffer.from('[filter "'), Buffer.from([0xff]), Buffer.from('"]\n\tclean = cat\n')]));
  check((await readGuards(bytes)) === null, 'a filter named with bytes that are not UTF-8: null');
  const broken = small('broken');
  fs.appendFileSync(path.join(broken, '.git', 'config'), '[broken\n');
  check((await readGuards(broken)) === null, 'a config git can\'t read: null');

  // A filter with an empty name (`[filter ""]`, `* filter=`) is switched off like any other.
  const blank = small('blank');
  fs.writeFileSync(path.join(blank, '.gitattributes'), '* filter=\n');
  git(blank, 'config', 'filter..clean', mark('blank'));
  const blankGuards = await readGuards(blank);
  check(!!blankGuards && blankGuards.join(' ').endsWith('-c filter..clean='), `a filter with an empty name gets its guard (${JSON.stringify(blankGuards)})`);
  touch(blank);
  await sourceControl(blank);
  check(!ran('blank'), '...and Source Control\'s status and diffs don\'t run it');
  touch(blank);
  git(blank, 'status', '--porcelain');
  check(ran('blank'), '...which a status without the guards does');

  // ---- hooks: a diff of a file whose time changed writes the index, which runs post-index-change ----
  const hooked = small('hooked');
  fs.writeFileSync(path.join(hooked, '.git', 'hooks', 'post-index-change'), `#!/bin/sh\n${mark('hook')}\n`, { mode: 0o755 });
  check(JSON.stringify(await readGuards(hooked)) === JSON.stringify(BASE), 'no filter driver at all (git config says 1): the base guards');
  touch(hooked);
  await sourceControl(hooked);
  check(!ran('hook'), 'Source Control\'s reads run none of the repo\'s hooks');
  touch(hooked);
  git(hooked, 'diff', '--numstat');
  check(ran('hook'), '...which a diff without the guards runs');

  // ---- submodules: their own drivers aren't the superproject's ----
  const sub = small('sub');
  const sup = small('super');
  git(sup, '-c', 'protocol.file.allow=always', 'submodule', 'add', '-q', sub, 'sub');
  git(sup, 'commit', '-qm', 'sub');
  const inSub = path.join(sup, 'sub');
  fs.writeFileSync(path.join(inSub, '.gitattributes'), '* filter=mark\n');
  git(inSub, 'config', 'filter.mark.clean', mark('sub'));
  touch(inSub);
  const supRepos = await sourceControl(sup);
  check((supRepos.repos || []).length === 1 && !ran('sub'), 'Source Control\'s status and diffs of a superproject don\'t run a submodule\'s filter');
  touch(inSub);
  git(sup, 'status', '--porcelain');
  check(ran('sub'), '...which a status that looks inside the submodule does');

  // ---- Source Control's reads (git.js read) ----
  at = started.length;
  const listed = await createGit({ folders: () => [plain, eqFilter] }).handle({ type: 'repos' });
  const roots = (listed.repos || []).map((r) => r.root);
  check(roots.length === 1 && path.normalize(roots[0]) === plain, `only the repo whose reads can be guarded is listed (${JSON.stringify(roots)})`);
  const eqWords = ranIn(eqFilter, at).map(gitWords);
  check(eqWords.every((w) => w[0] === 'config'), `no git command but the config read ran in it (${JSON.stringify(eqWords)})`);
  const status = ranIn(plain, at).find((c) => c.args.includes('status'));
  check(!!status && status.args.join(' ').includes('-c filter.tidy.clean= -c filter.tidy.smudge= status'), 'the other repo\'s status runs with its guards');
  const sc = createGit({ folders: () => [plain] });
  await sc.handle({ type: 'repos' });
  await sc.handle({ type: 'diff', root: roots[0], path: 'a.txt' });
  await sc.handle({ type: 'discard', root: roots[0], paths: ['nothing.txt'] });

  // ---- a worktree's status (gitship.js) ----
  const wt = path.join(tmp, 'eqfilter-wt');
  const known = { kept: true };
  at = started.length;
  check((await ship.worktreeStatus(wt, known)) === known, 'worktree status that can\'t be guarded: unknown, the last known state stays');
  check((await ship.worktreeStatus(wt, known, true)) === null, '...and null when asked strictly');
  check(!ranIn(wt, at).some((c) => c.args.includes('status')), '...and git status never ran there');
  const ws = await ship.worktreeStatus(path.join(tmp, 'plain-wt'));
  check(!!ws && ws.branch === 'feature', 'a worktree with ordinary drivers is read');
  await ship.createPage(ws);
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
  check(ranIn(eqFilter, at).every((c) => !isGh(c)), '...and gh never ran there');
  at = started.length;
  pr = await ship.prStatus(prOf(plain));
  const ghRun = ranIn(plain, at).find(isGh);
  check(pr.ok === true && pr.pr && pr.pr.number === 7, 'gh pr view with ordinary drivers is asked');
  const pairs = ghRun ? Array.from({ length: Number(ghRun.opts.env.GIT_CONFIG_COUNT) }, (_, i) => `${ghRun.opts.env[`GIT_CONFIG_KEY_${i}`]}=${ghRun.opts.env[`GIT_CONFIG_VALUE_${i}`]}`) : [];
  check(JSON.stringify(pairs) === JSON.stringify(['core.fsmonitor=false', 'core.longpaths=true', 'log.showSignature=false', `core.hooksPath=${NO_HOOKS}`, 'filter.tidy.clean=', 'filter.tidy.smudge=']),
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
  m = await ship.mergeCheck(mergeOf(eqFilter));
  check(!!m.problem && !ranIn(eqFilter, at).some((c) => c.args.includes('merge-tree')), 'merge check where the reads can\'t be guarded: a problem, and merge-tree never ran there');
  at = started.length;
  m = await ship.mergeCheck(mergeOf(plain));
  const mt = ranIn(plain, at).find((c) => c.args.includes('merge-tree'));
  check(JSON.stringify(m.conflicts) === '["a.txt"]' && !m.problem, 'a merge driver with an ordinary name: replaced by false, so the conflict shows');
  check(!!mt && mt.args.join(' ').includes('-c merge.keep.driver=false merge-tree'), '...its guard as before');
  check(!!mt && mt.args.join(' ').includes('-c filter.tidy.clean= -c filter.tidy.smudge='), '...with the reads\' guards too');
  await ship.mergeCheck({ ...mergeOf(plain), baseFolder: plain });
  // With merge.renormalize the merge itself runs the repo's filters.
  const renorm = repo('renorm', [['merge.renormalize', 'true'], ['filter.mark.clean', mark('renorm')], ['filter.mark.smudge', mark('renorm')]], 'text filter=mark');
  m = await ship.mergeCheck(mergeOf(renorm));
  check(JSON.stringify(m.conflicts) === '["a.txt"]' && !ran('renorm'), 'merge check with merge.renormalize: the repo\'s filters don\'t run');
  try {
    git(renorm, 'merge-tree', '--write-tree', 'main', 'feature');
  } catch {} // 1: the conflict
  check(ran('renorm'), '...which a merge-tree without the guards runs');

  at = started.length;
  let page = await ship.prMergePage(mergeOf(eqFilter));
  check(page.method === 'merge' && !ranIn(eqFilter, at).some(isGh), 'merge-PR sheet where the reads can\'t be guarded: gh not run, the usual way kept');
  at = started.length;
  page = await ship.prMergePage(mergeOf(eqMerge));
  check(page.method === 'squash' && page.conflicts === undefined && !ranIn(eqMerge, at).some((c) => c.args.includes('merge-tree')),
    'merge-PR sheet where a merge driver is named with "=": no conflict list, merge-tree not run');
  page = await ship.prMergePage(mergeOf(plain));
  check(JSON.stringify(page.conflicts) === '["a.txt"]', 'merge-PR sheet with ordinary drivers lists the conflict');

  // ---- every status, and every diff of the working tree, that ran: never inside a submodule ----
  const looks = started.filter((c) => !isGh(c)).map(gitWords)
    .filter((w) => w[0] === 'status' || (w[0] === 'diff' && !w.includes('--cached') && !w.some((a) => a.includes('...'))));
  const inside = looks.filter((w) => w[1] !== '--ignore-submodules=dirty');
  check(looks.length > 0 && !inside.length, `every status and diff of the working tree skips submodules' files (${inside.length ? JSON.stringify(inside) : `${looks.length} runs`})`);

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

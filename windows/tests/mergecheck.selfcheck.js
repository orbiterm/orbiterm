'use strict';
// Checks mergecheck.js (Check Merges) with real git in throwaway repos: clean merges, conflicts with the base and between
// worktrees, uncommitted and behind work, the order, results that went stale, test runs, and repos that try to run
// something. Nothing a check does may move a branch or touch a folder. Run: node windows/tests/mergecheck.selfcheck.js

const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const base = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'wtcheck-')));
Object.assign(process.env, { GIT_CONFIG_GLOBAL: path.join(base, 'gitconfig'), GIT_CONFIG_NOSYSTEM: '1' });
fs.writeFileSync(process.env.GIT_CONFIG_GLOBAL, '[user]\n\tname = Test\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n');
require('../src/i18n').init({ settings: { get: () => 'en' }, web: path.join(__dirname, '../../mac/Resources/web') });
const git = require('../src/gitship');
const { createMergeCheck, suggestOrder } = require('../src/mergecheck');
const { createTestRuns, plain } = require('../src/worktreetests');

let failed = 0;
async function check(name, fn) {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed++;
    console.log(`FAIL ${name}: ${e.stack}`);
  }
}
const g = (dir, ...args) => execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const write = (dir, rel, text) => {
  const p = path.join(dir, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, text);
};
const lines = (n, at, text) => Array.from({ length: n }, (_, i) => (i === at ? text : `line ${i}`)).join('\n') + '\n';
let n = 0;
function repo() {
  const dir = path.join(base, String(++n), 'proj');
  fs.mkdirSync(dir, { recursive: true });
  g(dir, 'init', '-q');
  write(dir, 'a.txt', lines(20, -1, ''));
  write(dir, 'b.txt', lines(20, -1, ''));
  g(dir, 'add', '-A');
  g(dir, 'commit', '-qm', 'first');
  return dir;
}
/** A worktree `name` beside the repo, with `files` committed in it. */
function tree(dir, name, files = {}, from = 'main') {
  const top = path.join(path.dirname(dir), `proj-${name.replace(/\//g, '-')}`);
  g(dir, 'worktree', 'add', '-q', '-b', name, top, from);
  g(dir, 'config', `branch.${name}.vscode-merge-base`, from);
  if (Object.keys(files).length) commit(top, files);
  return top;
}
function commit(top, files) {
  for (const [f, text] of Object.entries(files)) write(top, f, text);
  g(top, 'add', '-A');
  g(top, 'commit', '-qm', 'work');
}
// Everything a check must leave alone: the branches, the worktrees, their index and their files.
function state(dir) {
  const tops = g(dir, 'worktree', 'list', '--porcelain').split('\n').filter((l) => l.startsWith('worktree ')).map((l) => l.slice(9));
  return JSON.stringify([g(dir, 'for-each-ref', '--format=%(refname) %(objectname)'), tops.map((t) => [t, g(t, 'rev-parse', 'HEAD'), g(t, 'status', '--porcelain'), g(t, 'ls-files', '-s'), fs.readdirSync(t)])]);
}
const streamer = { on: false, fake: (kind, v) => `fake-${kind}-${v.length}` };
const store = () => {
  const m = {};
  return { all: m, get: (k) => m[k], set: (k, v) => (m[k] = v) };
};
function make(more = {}) {
  const said = { sheets: [], merges: [] };
  const c = createMergeCheck({ git, settings: store(), streamer, hooks: { known: () => null, showSheet: (...a) => said.sheets.push(a), merge: (top) => (said.merges.push(top), true) }, ...more });
  return Object.assign(c, { said, info: async (dir) => (c.open(dir), git.forget(), c.handle({ type: 'shipInfo', kind: 'check', top: dir })) });
}
const row = (d, name) => d.rows.find((r) => r.branch === name);
const order = (d) => d.groups.map((x) => [x.base, ...x.order.map((o) => row(d, d.rows.find((r) => r.top === o.top).branch).branch)]);

(async () => {
  await check('clean merges', async () => {
    const dir = repo();
    tree(dir, 'one', { 'a.txt': lines(20, 1, 'ONE') });
    tree(dir, 'two', { 'a.txt': lines(20, 15, 'TWO'), 'c.txt': 'c\n' });
    const c = make();
    const before = state(dir);
    const d = await c.info(dir);
    assert.strictEqual(state(dir), before);
    assert.deepStrictEqual(d.rows.map((r) => [r.branch, r.state, r.conflicts, r.with, r.base]), [['one', 'ready', [], [], 'main'], ['two', 'ready', [], [], 'main']]);
    assert.deepStrictEqual(order(d), [['main', 'one', 'two']]);
    assert.ok(d.groups[0].order.every((o) => !o.files.length && !o.after.length));
    assert.ok(!JSON.stringify(d).includes('baseRev'));
    // The same look again makes no new objects.
    const count = () => g(dir, 'count-objects', '-v');
    const had = count();
    await c.info(dir);
    assert.strictEqual(count(), had);
  });

  await check('a conflict with the base, and where', async () => {
    const dir = repo();
    const bad = tree(dir, 'bad', { 'a.txt': lines(20, 5, 'MINE'), 'b.txt': lines(20, 5, 'MINE') });
    tree(dir, 'good', { 'c.txt': lines(200, 1, 'big') });
    commit(dir, { 'a.txt': lines(20, 5, 'BASE') });
    const before = state(dir);
    const d = await make().info(dir);
    assert.strictEqual(state(dir), before);
    assert.deepStrictEqual(row(d, 'bad').conflicts, ['a.txt']);
    assert.deepStrictEqual([row(d, 'bad').behind, row(d, 'good').behind, row(d, 'good').conflicts], [1, 1, []]);
    assert.deepStrictEqual(order(d), [['main', 'good', 'bad']]);
    assert.strictEqual(g(bad, 'status', '--porcelain'), '');
  });

  await check('conflicts between worktrees, and the order they give', async () => {
    const dir = repo();
    const small = tree(dir, 'small', { 'a.txt': lines(20, 5, 'SMALL') });
    const big = tree(dir, 'big', { 'a.txt': lines(20, 5, 'BIG'), 'new.txt': lines(50, 1, 'x') });
    tree(dir, 'alone', { 'b.txt': lines(20, 5, 'ALONE') });
    const before = state(dir);
    const d = await make().info(dir);
    assert.strictEqual(state(dir), before);
    assert.deepStrictEqual(row(d, 'small').with, [{ top: big, files: ['a.txt'] }]);
    assert.deepStrictEqual(row(d, 'big').with, [{ top: small, files: ['a.txt'] }]);
    assert.deepStrictEqual(row(d, 'alone').with, []);
    assert.deepStrictEqual(order(d), [['main', 'alone', 'small', 'big']]);
    assert.deepStrictEqual(d.groups[0].order[2], { top: big, after: [small], files: ['a.txt'] });
    // As it goes in real life: the first two merge, the third conflicts there and only there.
    g(dir, 'merge', '-q', '--no-edit', 'alone');
    g(dir, 'merge', '-q', '--no-edit', 'small');
    assert.throws(() => g(dir, 'merge', '-q', '--no-edit', 'big'));
    assert.strictEqual(g(dir, 'diff', '--name-only', '--diff-filter=U'), 'a.txt');
  });

  await check('uncommitted, merged, empty, detached and gone worktrees; a base that is a worktree', async () => {
    const dir = repo();
    const dirty = tree(dir, 'dirty', { 'a.txt': lines(20, 2, 'D') });
    write(dirty, 'loose.txt', 'x');
    write(tree(dir, 'loose'), 'only.txt', 'x');
    tree(dir, 'empty');
    tree(dir, 'done', { 'done.txt': 'd' });
    g(dir, 'merge', '-q', '--ff-only', 'done');
    const det = tree(dir, 'det', { 'x.txt': 'x' });
    g(det, 'checkout', '-q', '--detach');
    const gone = tree(dir, 'gone', { 'y.txt': 'y' });
    fs.rmSync(gone, { recursive: true });
    tree(dir, 'child', { 'z.txt': 'z' }, 'dirty');
    git.forget();
    const before = g(dir, 'for-each-ref');
    const d = await make().info(dir);
    assert.strictEqual(g(dir, 'for-each-ref'), before);
    const st = Object.fromEntries(d.rows.map((r) => [r.folder.replace('proj-', ''), r.state]));
    assert.deepStrictEqual(st, { dirty: 'ready', loose: 'uncommitted', empty: 'nothing', done: 'merged', det: 'detached', gone: 'gone', child: 'ready' });
    assert.deepStrictEqual([row(d, 'dirty').dirty, row(d, 'loose').dirty], [1, 1]);
    // What goes into "dirty" comes before "dirty" goes into main.
    assert.deepStrictEqual(order(d), [['dirty', 'child'], ['main', 'dirty']]);
  });

  await check('the order: fewest conflicts, finished before unfinished, then the smaller', () => {
    const r = (branch, o = {}) => ({ branch, conflicts: [], with: [], dirty: 0, add: 0, del: 0, ...o });
    const names = suggestOrder([r('base', { conflicts: ['x'] }), r('two', { with: [1, 2] }), r('unfinished', { dirty: 3 }), r('b', { add: 5 }), r('one', { with: [1] }), r('a', { add: 5 }), r('tiny', { add: 1 })]).map((x) => x.branch);
    assert.deepStrictEqual(names, ['tiny', 'a', 'b', 'unfinished', 'one', 'two', 'base']);
  });

  await check('a result says when it is old', async () => {
    const dir = repo();
    const one = tree(dir, 'one', { 'a.txt': lines(20, 1, 'ONE') });
    const c = make();
    await c.info(dir);
    const moved = async () => (await c.handle({ type: 'shipCheckState', top: dir })).moved.map((m) => m.name);
    assert.deepStrictEqual(await moved(), []);
    commit(one, { 'q.txt': 'q' });
    assert.deepStrictEqual(await moved(), ['one']);
    await c.info(dir);
    assert.deepStrictEqual(await moved(), []);
    commit(dir, { 'r.txt': 'r' });
    assert.deepStrictEqual(await moved(), ['main']);
    await c.info(dir);
    tree(dir, 'late');
    assert.deepStrictEqual(await moved(), ['late']);
    await c.info(dir);
    g(dir, 'worktree', 'remove', '--force', one);
    assert.deepStrictEqual(await moved(), ['one']);
  });

  await check('hostile names and settings: nothing of the repo runs, nothing outside it is asked', async () => {
    const dir = repo();
    const ran = path.join(base, 'ran.txt').replace(/\\/g, '/');
    const cmd = `sh -c 'echo x >> "${ran}"; exit 0'`;
    write(dir, '.gitattributes', 'a.txt merge=evil\nb.txt merge=e=vil\nc.txt filter=evil\n');
    g(dir, 'add', '-A');
    g(dir, 'commit', '-qm', 'attributes');
    const one = tree(dir, 'one', { 'a.txt': lines(20, 5, 'ONE'), 'b.txt': lines(20, 5, 'ONE'), 'c.txt': 'c' });
    const ugly = tree(dir, "x'$(calc)", { 'a.txt': lines(20, 5, 'TWO'), 'b.txt': lines(20, 5, 'TWO'), 'c.txt': 'c' });
    for (const d of ['evil', 'e=vil']) {
      g(dir, 'config', `merge.${d}.driver`, `${cmd} %A`);
      g(dir, 'config', `merge.${d}.name`, 'x');
    }
    g(dir, 'config', 'filter.evil.smudge', cmd);
    g(dir, 'config', 'filter.evil.clean', cmd);
    g(dir, 'config', 'merge.renormalize', 'true');
    g(dir, 'config', 'core.fsmonitor', cmd);
    g(dir, 'config', 'gpg.program', cmd);
    g(dir, 'config', 'commit.gpgSign', 'true');
    g(dir, 'config', 'branch.one.vscode-merge-base', '--output=out.txt');
    write(dir, '.git/hooks/reference-transaction', `#!/bin/sh\necho x >> "${ran}"\n`);
    git.forgetShip(one);
    fs.rmSync(ran, { force: true });
    const c = make();
    const d = await c.info(dir);
    assert.ok(!fs.existsSync(ran), 'something of the repo ran');
    assert.strictEqual(row(d, 'one').base, 'main');
    assert.deepStrictEqual(row(d, 'one').with, [{ top: ugly, files: ['a.txt', 'b.txt'] }]);
    // Only the repo the app opened it for, and only its worktrees.
    const no = await c.handle({ type: 'shipInfo', kind: 'check', top: path.dirname(dir) });
    assert.ok(no.error);
    assert.ok((await c.handle({ type: 'shipCheckTest', top: dir, wts: [dir, base, null], command: 'echo hi' })).error);
    assert.deepStrictEqual(await c.handle({ type: 'shipCheckMerge', top: dir, wt: base }), { ok: false });
    assert.deepStrictEqual(await c.handle({ type: 'shipCheckMerge', top: dir, wt: one }), { ok: true });
    assert.deepStrictEqual(c.said.merges, [one]);
    assert.strictEqual(make().open(base), false);
    // Streamer mode: every name that shows has a made-up one, and there is nothing to run.
    streamer.on = true;
    const s = await c.info(dir);
    const e = await c.handle({ type: 'shipCheckTest', top: dir, wts: [one], command: 'echo hi' });
    streamer.on = false;
    for (const name of ['proj', 'one', 'main', "x'$(calc)", 'a.txt']) assert.ok(s.mask[name], name);
    assert.ok(s.test.off && e.error);
  });

  await check('tests: only the command given, in that worktree, with its output kept', async () => {
    const dir = repo();
    const one = tree(dir, 'one', { 't.js': "require('fs').writeFileSync('made.txt', 'x'); console.log('\\x1b[32mhere ✓ ' + process.cwd() + ' ' + process.env.PORT + '\\x1b[0m'); process.exit(Number(process.argv[2] || 0));\n" });
    const two = tree(dir, 'two', { 'x.txt': 'x' });
    write(dir, 'package.json', JSON.stringify({ scripts: { test: 'node t.js' } }));
    const settings = store();
    const c = make({ settings, env: (top) => ({ ...process.env, PORT: top === one ? '3110' : '' }) });
    const d = await c.info(dir);
    assert.deepStrictEqual([d.test.command, d.test.hint, d.tests], ['', 'npm test', {}]);
    const ask = (type, more) => c.handle({ type, top: dir, ...more });
    for (const command of ['', 'a\nb', null, 'a\u202eb']) assert.ok((await ask('shipCheckTest', { wts: [one], command })).error);
    assert.deepStrictEqual(settings.all, {});
    const wait = async (top) => {
      for (;;) {
        const t = (await ask('shipCheckState')).tests[top];
        if (!['running', 'waiting'].includes(t.state)) return t;
        await new Promise((r) => setTimeout(r, 100));
      }
    };
    const started = await ask('shipCheckTest', { wts: [one, two], command: 'node t.js' });
    assert.strictEqual(started.tests[two].state, 'waiting');
    assert.deepStrictEqual([(await wait(one)).state, (await wait(two)).state], ['passed', 'failed']);
    const out = await ask('shipCheckOutput', { wt: one });
    assert.strictEqual(out.text.trim(), `here ✓ ${one} 3110`);
    assert.strictEqual((await ask('shipCheckOutput', { wt: base })).text, '');
    // A file the tests made themselves doesn't make the result old; work done since does.
    assert.strictEqual((await ask('shipCheckState')).tests[one].old, false);
    write(one, 'more.txt', 'm');
    assert.strictEqual((await ask('shipCheckState')).tests[one].old, true);
    assert.strictEqual((await c.info(dir)).test.command, 'node t.js');
    await ask('shipCheckTest', { wts: [one], command: 'node t.js 3' });
    assert.strictEqual((await wait(one)).state, 'failed');
  });

  await check('tests: stopped and timed out with everything they started', async () => {
    const dir = repo();
    // A child of its own that writes for as long as it lives.
    write(dir, 'slow.js', "require('child_process').spawn(process.execPath, ['-e', \"setInterval(() => require('fs').writeFileSync('alive.txt', String(Date.now())), 50)\"], { stdio: 'inherit' }); setInterval(() => {}, 1000);\n");
    const alive = async () => {
      const read = () => fs.readFileSync(path.join(dir, 'alive.txt'), 'utf8');
      const was = read();
      await new Promise((r) => setTimeout(r, 400));
      return read() !== was;
    };
    const until = async (fn) => {
      for (let i = 0; i < 100 && !fn(); i++) await new Promise((r) => setTimeout(r, 100));
    };
    const mark = async () => 'x:y';
    const runs = createTestRuns({ limit: 60_000 });
    const all = runs.start([dir, base], 'node slow.js', mark, mark);
    await until(() => fs.existsSync(path.join(dir, 'alive.txt')));
    runs.stop();
    await all;
    await new Promise((r) => setTimeout(r, 800));
    assert.deepStrictEqual([runs.get(dir).state, runs.get(base), runs.running()], ['stopped', null, false]);
    assert.strictEqual(await alive(), false);
    fs.rmSync(path.join(dir, 'alive.txt'));
    // A folder about to be deleted is let go of: it can be renamed right after.
    const held = path.join(base, 'held');
    fs.mkdirSync(held);
    fs.writeFileSync(path.join(held, 't.js'), "require('fs').writeFileSync('up', ''); setInterval(() => {}, 1000);");
    runs.start([held], 'node t.js', async () => 'x', async () => 'x');
    for (let i = 0; i < 100 && !fs.existsSync(path.join(held, 'up')); i++) await new Promise((r) => setTimeout(r, 100));
    assert.ok(fs.existsSync(path.join(held, 'up')));
    await runs.release((x) => x === held);
    fs.renameSync(held, `${held}-gone`);
    const short = createTestRuns({ limit: 4000 });
    await short.start([dir], 'node slow.js', mark, mark);
    assert.strictEqual(short.get(dir).state, 'timeout');
    // Nor is its own git still at work in there.
    let looking = 0;
    const slow = createTestRuns({});
    slow.start([dir], 'node slow.js', async () => (looking++, await new Promise((r) => setTimeout(r, 400)), looking--, 'x'), mark);
    await slow.release((x) => x === dir);
    assert.strictEqual(looking, 0);
    // Stopped while it was still being looked at: it never starts.
    await new Promise((r) => setTimeout(r, 800));
    fs.rmSync(path.join(dir, 'alive.txt'), { force: true });
    const early = createTestRuns({});
    const p = early.start([dir], 'node slow.js', async () => new Promise((r) => setTimeout(() => r('x:y'), 100)), mark);
    early.stop();
    await p;
    assert.strictEqual(early.get(dir).state, 'stopped');
    assert.ok(!fs.existsSync(path.join(dir, 'alive.txt')));
  });

  await check('output as plain text', () => {
    assert.strictEqual(plain('\x1b[1;32mok\x1b[0m\r\r\n10%\r50%\r100%\n\x1b]0;title\x07a\u202eb\x00c\td'), 'ok\n100%\nabc\td');
  });

  fs.rmSync(base, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

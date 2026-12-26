'use strict';
// Checks worktreenew.js (New Worktree) with real git in throwaway repos: names, the branch and folder it makes, what it
// copies and refuses to, ports, the kept commands, a failed run's clean-up and repos that try to run something. Run:
// node windows/tests/worktreenew.selfcheck.js

const assert = require('node:assert');
const fs = require('node:fs');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const git = require('../src/gitship');
const { createWorktreeNew, validateName, suggestName, copyInto } = require('../src/worktreenew');
const { validCommand, suggest, createWorktreePrefs } = require('../src/worktreeprefs');
const ports = require('../src/worktreeports');

require('../src/i18n').init({ settings: { get: () => 'en' }, web: path.join(__dirname, '../../mac/Resources/web') });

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

const base = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'wtnew-')));
const env = { ...process.env, GIT_CONFIG_GLOBAL: path.join(base, 'gitconfig'), GIT_CONFIG_NOSYSTEM: '1' };
Object.assign(process.env, { GIT_CONFIG_GLOBAL: env.GIT_CONFIG_GLOBAL, GIT_CONFIG_NOSYSTEM: '1' });
fs.writeFileSync(env.GIT_CONFIG_GLOBAL, '[user]\n\tname = Test\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n');
const g = (dir, ...args) => execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const write = (dir, rel, text) => {
  const p = path.join(dir, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, text);
};
let n = 0;
/** A repo of its own folder: `<base>/<n>/proj`, with one commit. */
function repo(files = {}) {
  const dir = path.join(base, String(++n), 'proj');
  fs.mkdirSync(dir, { recursive: true });
  g(dir, 'init', '-q');
  write(dir, 'readme.txt', 'one\n');
  write(dir, '.gitignore', '.env*\nlocal/\n');
  for (const [f, text] of Object.entries(files)) write(dir, f, text);
  g(dir, 'add', '-A');
  g(dir, 'commit', '-qm', 'first');
  return dir;
}
const store = () => {
  const m = {};
  return { all: m, get: (k) => m[k], set: (k, v) => (m[k] = JSON.parse(JSON.stringify(v))) };
};
const streamer = { on: false, fake: (kind, v) => `fake-${kind}-${String(v).length}` };
const make = (settings = store(), more = {}) => createWorktreeNew({ git, settings, streamer, ...more });
const state = (dir) => JSON.stringify([g(dir, 'for-each-ref', '--format=%(refname) %(objectname)'), g(dir, 'worktree', 'list', '--porcelain'), fs.readdirSync(path.dirname(dir)).sort()]);

(async () => {
  await check('names', () => {
    for (const x of ['fix-login', 'feature/x', 'a.b', 'A_1', 'console', 'x'.repeat(60)]) assert.strictEqual(validateName(x), null, x);
    const bad = ['', '-x', '--upload-pack=x', '.x', '/x', 'x/', 'x.', 'a..b', 'a//b', 'a/.b', 'a.lock', 'a.lock/b', 'a b', 'a;b', 'a&b', '$(x)', '`x`', 'a\nb', 'a\\b', 'C:x', 'ş', '@', '@{-1}', 'a"b', "a'b", '%PATH%', 'nul', 'con.txt', 'a/aux', 'COM1', 'x'.repeat(61), null, 5, {}];
    for (const x of bad) assert.ok(validateName(x), String(x));
    assert.strictEqual(suggestName([], [], 'proj'), 'vega');
    assert.strictEqual(suggestName(['Vega'], ['PROJ-rigel'], 'proj'), 'lyra');
  });

  await check("the .env files packages bring aren't copied, unless .worktreeinclude asks", async () => {
    const dir = repo({ '.gitignore': '.env*\nnode_modules/\n' });
    for (const f of ['.env', 'web/.env.local', 'node_modules/foo/.env.example', 'web/node_modules/bar/.env']) write(dir, f, 'A=1\n');
    assert.deepStrictEqual((await make().describe(dir)).copy.sort(), ['.env', 'web/.env.local']);
    write(dir, '.worktreeinclude', 'node_modules/foo/.env.example\n');
    assert.ok((await make().describe(dir)).copy.some((f) => f.startsWith('node_modules/')));
  });

  await check('makes a branch and a folder next to the repo, and the sheet knows them', async () => {
    const dir = repo({ 'web/a.txt': 'a\n' });
    write(dir, 'readme.txt', 'changed\n');
    const wt = make();
    const d = await wt.describe(path.join(dir, 'web'));
    assert.deepStrictEqual([d.repo, d.base, d.sub, d.dirty, d.suggest, d.setup.portOn, d.setup.command], ['proj', 'main', 'web', 1, 'vega', false, '']);
    const steps = [];
    const r = await wt.create(path.join(dir, 'web'), 'feature/x', { ai: 'codex' }, (s) => steps.push(s));
    assert.ok(r.ok, JSON.stringify(r));
    const folder = path.join(path.dirname(dir), 'proj-feature-x');
    assert.strictEqual(r.path, folder);
    assert.strictEqual(r.open, path.join(folder, 'web'));
    assert.deepStrictEqual(steps, ['made', 'copied']);
    assert.strictEqual(g(folder, 'symbolic-ref', '--short', 'HEAD'), 'feature/x');
    assert.strictEqual(g(dir, 'config', 'branch.feature/x.vscode-merge-base'), 'main');
    assert.strictEqual(fs.readFileSync(path.join(folder, 'readme.txt'), 'utf8'), 'one\n');
    assert.strictEqual(fs.readFileSync(path.join(dir, 'readme.txt'), 'utf8'), 'changed\n');
    assert.ok(wt.knows(r.path) && wt.knows(r.open) && !wt.knows(dir) && !wt.knows(base));
    const again = await wt.describe(folder);
    assert.deepStrictEqual([again.linked, again.repo, again.lastAI], [true, 'proj', 'codex']);
    assert.strictEqual((await wt.create(dir, 'feature/x')).kind, 'branch');
    assert.strictEqual((await wt.create(dir, 'FEATURE/X')).kind, 'branch');
    assert.strictEqual((await wt.create(dir, 'feature-x')).kind, 'folder');
  });

  await check('says no without touching anything', async () => {
    const dir = repo();
    const wt = make();
    const before = state(dir);
    for (const name of ['--help', '-b', 'a..b', 'HEAD', '', 'x\ny', '../out', 'nul']) assert.strictEqual((await wt.create(dir, name)).kind, 'name', name);
    assert.strictEqual((await wt.create(dir, 'a', { command: 'one\ntwo' })).kind, 'command');
    for (const port of [80, 70000, 3000.5, '3000']) assert.strictEqual((await wt.create(dir, 'a', { port })).kind, 'port');
    assert.strictEqual((await wt.create(base, 'a')).kind, 'repo');
    assert.strictEqual((await wt.create('\\\\host\\share\\x', 'a')).kind, 'repo');
    assert.deepStrictEqual(await wt.describe('relative'), { error: 'gone' });
    assert.deepStrictEqual(await wt.describe(base), { error: 'not-a-repo' });
    // A folder of that name that is there already stays as it is.
    write(path.dirname(dir), 'proj-keep/mine.txt', 'mine');
    assert.strictEqual((await wt.create(dir, 'keep')).kind, 'folder');
    assert.strictEqual(fs.readFileSync(path.join(path.dirname(dir), 'proj-keep', 'mine.txt'), 'utf8'), 'mine');
    fs.rmSync(path.join(path.dirname(dir), 'proj-keep'), { recursive: true });
    assert.strictEqual(state(dir), before);
    const empty = path.join(base, 'empty', 'proj');
    fs.mkdirSync(empty, { recursive: true });
    g(empty, 'init', '-q');
    assert.strictEqual((await wt.describe(empty)).problem, 'no-commits');
    assert.strictEqual((await wt.create(empty, 'a')).kind, 'commits');
  });

  await check('copies what was ticked, and only what git ignores', async () => {
    const dir = repo();
    write(dir, '.env', 'KEY=secret-value\n');
    write(dir, '.env.local', 'L=1\n');
    write(dir, 'app/.env', 'A=1\n');
    const settings = store();
    const wt = make(settings);
    const d = await wt.describe(dir);
    assert.deepStrictEqual([...d.copy].sort(), ['.env', '.env.local', 'app/.env']);
    const r = await wt.create(dir, 'one', { copy: ['.env', 'app/.env', 'readme.txt', '../x', '.git/config'] });
    assert.ok(r.ok && r.copied === 2 && !r.warnings.length, JSON.stringify(r));
    assert.strictEqual(fs.readFileSync(path.join(r.path, '.env'), 'utf8'), 'KEY=secret-value\n');
    assert.ok(fs.existsSync(path.join(r.path, 'app', '.env')) && !fs.existsSync(path.join(r.path, '.env.local')));
    assert.deepStrictEqual((await wt.describe(dir)).setup.skip, ['.env.local']);
    assert.ok(!JSON.stringify(settings.all).includes('secret-value'));
    const none = await wt.create(dir, 'two', { copy: [] });
    assert.ok(none.ok && none.copied === 0 && !fs.existsSync(path.join(none.path, '.env')));
    // The repo's own list.
    write(dir, '.worktreeinclude', 'local/\n');
    write(dir, 'local/deep/x.txt', 'x');
    const inc = await wt.create(dir, 'three');
    assert.ok(inc.ok && fs.existsSync(path.join(inc.path, 'local', 'deep', 'x.txt')) && !fs.existsSync(path.join(inc.path, '.env')), JSON.stringify(inc));
  });

  await check('refuses to copy out of the repo, through a link or over a file', async () => {
    const dir = path.join(base, 'copy', 'src'), dst = path.join(base, 'copy', 'dst'), out = path.join(base, 'copy', 'outside');
    write(out, 'secret.env', 'S=1');
    write(dir, '.env', 'NEW=1');
    write(dir, 'ok/.env', 'OK=1');
    write(dst, '.env', 'OLD=1');
    fs.symlinkSync(out, path.join(dir, 'link'), 'junction');
    fs.symlinkSync(out, path.join(dir, 'ok', 'inner'), 'junction');
    write(dir, 'to/.env', 'T=1');
    fs.symlinkSync(out, path.join(dst, 'to'), 'junction');
    const r = await copyInto(['.env', 'ok/', 'link/', 'link', 'link/secret.env', 'to/.env', '../outside/secret.env', '/etc/x', 'C:/x', 'ok/.env:stream', '.git/config', 'a//b', '.', 'gone.env'], dir, dst, git);
    assert.strictEqual(r.copied, 1, JSON.stringify(r));
    assert.strictEqual(r.warnings.length, 12, JSON.stringify(r.warnings));
    assert.strictEqual(fs.readFileSync(path.join(dst, '.env'), 'utf8'), 'OLD=1');
    assert.deepStrictEqual(fs.readdirSync(path.join(dst, 'ok')), ['.env']);
    assert.deepStrictEqual(fs.readdirSync(out), ['secret.env']);
    assert.ok(!/OLD=1|NEW=1|S=1/.test(r.warnings.join('\n')));
  });

  await check('ports', async () => {
    assert.deepStrictEqual([...ports.parseListening('  TCP    0.0.0.0:135   0.0.0.0:0   ABHÖREN\r\n  TCP    [::]:445   [::]:0   LISTENING\r\n  TCP    10.0.0.1:5000   1.2.3.4:443   ESTABLISHED\r\n  UDP    0.0.0.0:53  *:*\r\n')].sort(), [135, 445]);
    const free = { used: async () => new Set([3110, 3130]), can: async (p) => p !== 3140 };
    assert.strictEqual(await ports.pickPort(new Set([3120]), free), 3150);
    assert.strictEqual(await ports.isFree(3110, new Set(), free), false);
    assert.strictEqual(await ports.isFree(3120, new Set([3120]), free), false);
    assert.strictEqual(await ports.isFree(3160, new Set(), free), true);
    assert.strictEqual(await ports.pickPort(new Set(), { used: async () => new Set(), can: async () => false }), null);
    // One that is really in use here.
    const server = net.createServer();
    await new Promise((r) => server.listen(0, '127.0.0.1', r));
    const busy = server.address().port;
    assert.strictEqual(await ports.isFree(busy), false);
    const dir = repo();
    const settings = store();
    const wt = make(settings);
    assert.strictEqual((await wt.create(dir, 'busy', { port: busy })).kind, 'port');
    server.close();
    const d = await wt.describe(dir);
    const a = await wt.create(dir, 'a', { port: d.setup.port });
    assert.ok(a.ok, JSON.stringify(a));
    assert.deepStrictEqual(wt.envFor(path.join(a.path, 'anything')), { PORT: String(d.setup.port) });
    assert.strictEqual(wt.envFor(dir), null);
    const next = await wt.describe(dir);
    assert.ok(next.setup.portOn && next.setup.port !== d.setup.port);
    assert.strictEqual((await wt.create(dir, 'b', { port: d.setup.port })).kind, 'port');
    // Deleted: its port is free again, and a worktree made there again starts without one.
    g(dir, 'worktree', 'remove', '--force', a.path);
    git.forget();
    assert.strictEqual((await wt.describe(dir)).setup.port, d.setup.port);
    assert.deepStrictEqual(settings.get('worktreePorts'), {});
  });

  await check('commands: only what the user wrote, never read from the repo', async () => {
    for (const x of ['', '  ', 'a\nb', 'a\rb', 'a\u0000b', 'a\u202eb', 'a\u200bb', 'a\u2028b', 'x'.repeat(1001), null, {}, 5]) assert.strictEqual(validCommand(x), null);
    assert.strictEqual(validCommand('  npm run a && echo "ş"  '), 'npm run a && echo "ş"');
    const dir = repo({ 'package.json': JSON.stringify({ scripts: { test: 'node\u202e --test' }, dependencies: { a: '1' } }), 'pnpm-lock.yaml': '', '.orbiterm.json': '{"setup":"calc"}' });
    assert.deepStrictEqual(suggest(dir), { setup: 'pnpm install', test: 'pnpm test', script: 'node  --test' });
    const settings = store();
    const wt = make(settings);
    const d = await wt.describe(dir);
    assert.deepStrictEqual([d.setup.command, d.setup.hint], ['', 'pnpm install']);
    // A hint that wasn't taken is nothing to run.
    assert.strictEqual((await wt.create(dir, 'a', { command: '' })).setup, null);
    const b = await wt.create(dir, 'b', { command: 'echo hi' });
    assert.strictEqual(b.setup, 'echo hi');
    // It is handed over once, and only for a folder made here.
    assert.strictEqual(wt.takeSetup(dir), null);
    assert.strictEqual(wt.takeSetup(b.open).command, 'echo hi');
    assert.strictEqual(wt.takeSetup(b.open), null);
    assert.strictEqual((await wt.describe(dir)).setup.command, 'echo hi');
    assert.strictEqual((await wt.describe(repo())).setup.command, '');
    // A kept value someone broke reads as none.
    settings.all.worktreeRepos[git.norm(dir)].setup = 'a\nb';
    assert.strictEqual(createWorktreePrefs({ settings, norm: git.norm }).get(dir).setup, '');
    for (const text of ['null', '[]', '{"scripts":5}', '{"scripts":{"test":7}}', 'not json']) {
      write(dir, 'package.json', text);
      assert.strictEqual(suggest(dir).test, null);
    }
    streamer.on = true;
    const s = await wt.describe(dir);
    streamer.on = false;
    assert.ok(s.setup.off && !s.setup.command && s.mask.proj && !s.parent.includes('wtnew'), JSON.stringify(s));
  });

  await check("a repo's own commands don't run", async () => {
    const dir = repo({ '.gitattributes': 'a.dat filter=evil\nb.dat filter=e=vil\n', 'a.dat': 'a\n', 'b.dat': 'b\n' });
    const ran = path.join(base, 'ran.txt').replace(/\\/g, '/');
    const cmd = `sh -c 'echo x >> "${ran}"; cat'`;
    for (const f of ['filter.evil', 'filter.e=vil']) {
      g(dir, 'config', `${f}.smudge`, cmd);
      g(dir, 'config', `${f}.clean`, cmd);
      g(dir, 'config', `${f}.required`, 'true');
    }
    g(dir, 'config', 'core.fsmonitor', cmd);
    g(dir, 'config', 'hook.evil.command', cmd);
    g(dir, 'config', '--add', 'hook.evil.event', 'post-checkout');
    g(dir, 'config', '--add', 'hook.evil.event', 'reference-transaction');
    write(dir, '.git/hooks/post-checkout', `#!/bin/sh\necho x >> "${ran}"\n`);
    write(dir, '.git/hooks/reference-transaction', `#!/bin/sh\necho x >> "${ran}"\n`);
    fs.rmSync(ran, { force: true });
    const wt = make();
    await wt.describe(dir);
    fs.rmSync(ran, { force: true }); // git.js's reads (readGuards) are another module's
    const r = await wt.create(dir, 'safe');
    assert.ok(r.ok, JSON.stringify(r));
    assert.strictEqual(fs.readFileSync(path.join(r.path, 'a.dat'), 'utf8'), 'a\n');
    assert.ok(!fs.existsSync(ran), 'something of the repo ran');
    assert.deepStrictEqual([r.warnings, r.filters.sort()], [[], ['e=vil', 'evil']]);
  });

  await check('a run that fails half way leaves nothing behind, and nothing else is touched', async () => {
    const dir = repo({ 'a.txt': 'a\n', 'big/b.txt': 'b\n' });
    const before = state(dir);
    // A commit whose tree can't be checked out: one of its files is missing from the repo.
    const blob = g(dir, 'rev-parse', 'HEAD:big/b.txt');
    const obj = path.join(dir, '.git', 'objects', blob.slice(0, 2), blob.slice(2));
    const bytes = fs.readFileSync(obj);
    fs.chmodSync(obj, 0o666);
    fs.rmSync(obj);
    const r = await make().create(dir, 'broken');
    fs.writeFileSync(obj, bytes);
    assert.strictEqual(r.kind, 'git', JSON.stringify(r));
    assert.ok(r.error);
    assert.strictEqual(state(dir), before);
    // A branch in the way of the name ("x" and "x/y" can't both be): no folder is left.
    g(dir, 'branch', 'x');
    const mid = state(dir);
    assert.strictEqual((await make().create(dir, 'x/y')).kind, 'git');
    assert.strictEqual(state(dir), mid);
    // An old record of a worktree whose folder was deleted by hand keeps it.
    const gone = await make().create(dir, 'old');
    fs.rmSync(gone.path, { recursive: true });
    g(dir, 'update-ref', '-d', 'refs/heads/old');
    git.forget();
    const rec = state(dir);
    assert.strictEqual((await make().create(dir, 'old')).kind, 'folder');
    assert.strictEqual(state(dir), rec);
  });

  fs.rmSync(base, { recursive: true, force: true, maxRetries: 5 });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exitCode = failed ? 1 : 0;
})();

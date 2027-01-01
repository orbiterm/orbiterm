'use strict';
// claudecli.js finds Claude Code where its installers put it when the PATH doesn't have it, and engine.js says why no
// session is live. The system is mostly a stand-in; the PATH scan also runs on a temporary folder tree on disk.
//   node tests/claudecli.selfcheck.js
const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');
const { findClaudeAsync, lastFound, commandFor, quoteFor, existsAsync, whichAsync } = require('../src/claudecli');
const { isChatEntry, liveHint } = require('../src/engine');

// Checks run one after another (the lookup's remembered path is shared).
const checks = [];
const check = (what, f) => checks.push([what, f]);

const HOME = 'C:\\Users\\u';
const APPDATA = 'C:\\Users\\u\\AppData\\Roaming';
const OWN = 'C:\\Users\\u\\.local\\bin\\claude.exe';
const NPM = 'C:\\Users\\u\\AppData\\Roaming\\npm\\claude.cmd';
// `onPath`: name -> path the PATH scan answers; `files`: paths that exist. `asked` counts the scans.
const win = (onPath = {}, files = []) => {
  const deps = {
    platform: 'win32', home: HOME, appData: APPDATA, asked: 0,
    which: async (n) => (deps.asked++, onPath[n] || null),
    exists: async (p) => files.includes(p),
  };
  return deps;
};
const find = (deps) => findClaudeAsync(deps);

check('claude.exe on the PATH comes first', async () =>
  assert.strictEqual(await find(win({ 'claude.exe': 'C:\\bin\\claude.exe', 'claude.cmd': 'C:\\npm\\claude.cmd' }, [OWN, NPM])), 'C:\\bin\\claude.exe'));
check("then the native installer's ~/.local/bin/claude.exe", async () =>
  assert.strictEqual(await find(win({ 'claude.cmd': 'C:\\npm\\claude.cmd' }, [OWN, NPM])), OWN));
check('then claude.cmd on the PATH', async () =>
  assert.strictEqual(await find(win({ 'claude.cmd': 'C:\\npm\\claude.cmd' }, [NPM])), 'C:\\npm\\claude.cmd'));
check("then npm's %APPDATA%\\npm\\claude.cmd", async () => assert.strictEqual(await find(win({}, [NPM])), NPM));
check('nothing anywhere: null, and nothing remembered', async () => {
  assert.strictEqual(await find(win()), null);
  assert.strictEqual(lastFound(), null);
});
check('elsewhere only `which claude`', async () => {
  const asked = [];
  const deps = { platform: 'darwin', which: async (n) => (asked.push(n), n === 'claude' ? '/usr/local/bin/claude' : null), exists: async () => true };
  assert.strictEqual(await find(deps), '/usr/local/bin/claude');
  assert.deepStrictEqual(asked, ['claude']);
});
check('a miss, then installed: the next look finds it', async () => {
  assert.strictEqual(await find(win()), null);
  assert.strictEqual(await find(win({}, [OWN])), OWN);
  assert.strictEqual(lastFound(), OWN);
});
check('the remembered path is used without looking again', async () => {
  const deps = win({ 'claude.exe': 'C:\\bin\\claude.exe' });
  await find(deps);
  const runs = deps.asked;
  for (let i = 0; i < 3; i++) assert.strictEqual(commandFor(lastFound(), 'win32'), `& 'C:\\bin\\claude.exe'`);
  assert.strictEqual(deps.asked, runs);
});

// PowerShell's rule for a single-quoted string: any of its quote characters twice stands for one.
const PSQ = /['\u2018\u2019\u201A\u201B]/;
const unquotePS = (cmd) => {
  const m = /^& '([\s\S]*)'$/.exec(cmd);
  assert.ok(m, `not a call: ${cmd}`);
  let out = '';
  const body = m[1];
  for (let i = 0; i < body.length; i++) {
    if (PSQ.test(body[i])) {
      assert.ok(i + 1 < body.length && PSQ.test(body[i + 1]), `a lone quote ends the string early: ${cmd}`);
      i++;
    }
    out += body[i];
  }
  return out;
};
const paths = [
  'C:\\Program Files\\Claude Code\\claude.exe',
  "C:\\Users\\O'Brien\\.local\\bin\\claude.exe",
  'C:\\Users\\O\u2019Brien\\.local\\bin\\claude.exe',
  'C:\\a\u2018b\u201Ac\u201Bd\\claude.cmd',
];
check('Windows: spaces need nothing inside the quotes', () =>
  assert.strictEqual(commandFor(paths[0], 'win32'), `& 'C:\\Program Files\\Claude Code\\claude.exe'`));
check("Windows: ' is doubled", () =>
  assert.strictEqual(commandFor(paths[1], 'win32'), `& 'C:\\Users\\O''Brien\\.local\\bin\\claude.exe'`));
check('Windows: \u2019 is doubled with itself', () =>
  assert.strictEqual(commandFor(paths[2], 'win32'), `& 'C:\\Users\\O\u2019\u2019Brien\\.local\\bin\\claude.exe'`));
check('Windows: every path reads back as itself', () => {
  for (const p of paths) assert.strictEqual(unquotePS(commandFor(p, 'win32')), p);
});
check('elsewhere: a POSIX-quoted path', () => assert.strictEqual(commandFor("/home/o'b/claude", 'linux'), `'/home/o'\\''b/claude'`));
check('no path: the bare name', () => {
  for (const p of [null, undefined, '', '   ', 42, {}]) {
    assert.strictEqual(commandFor(p, 'win32'), 'claude');
    assert.strictEqual(commandFor(p, 'darwin'), 'claude');
  }
});
check("an account's folder with \u2019 reads back as itself in PowerShell", () => {
  const dir = 'C:\\Users\\O\u2019Brien\\.claude-accounts\\x';
  assert.strictEqual(unquotePS(`& ${quoteFor(dir, 'win32')}`), dir);
});
check("terminals.js's quote and accountPrefix use the same rule", () => {
  // node-pty isn't built for plain node: a stand-in, as quit.selfcheck.js has.
  const realLoad = Module._load;
  Module._load = function (request, ...rest) {
    return request === 'node-pty' ? {} : realLoad.call(this, request, ...rest);
  };
  const { quote, accountPrefix } = require('../src/terminals');
  Module._load = realLoad;
  const dir = 'C:\\a\u2019b';
  assert.strictEqual(quote(dir), quoteFor(dir, process.platform));
  assert.ok(accountPrefix(dir).includes(quoteFor(dir, process.platform)));
});
check('calls without stand-ins share one look', () => {
  const a = findClaudeAsync();
  assert.strictEqual(findClaudeAsync(), a);
  return a;
});
check('a folder is not the program', async () => {
  assert.strictEqual(await existsAsync(__filename), true);
  assert.strictEqual(await existsAsync(__dirname), false);
});

// The PATH scan on this computer's own disk: folder names with non-ASCII letters and quotes come back byte for byte.
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'claudecli-'));
const named = ['Örnek Kullanıcı', 'Şükrü Ğıöç Test', 'O\'Brien\u2019s dir'].map((who, i) => {
  const dir = path.join(tmp, who, i === 2 ? 'bin with space' : 'bin');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'claude.exe'), '');
  return dir;
});
const onDisk = (...dirs) => ({ env: { PATH: dirs.join(path.delimiter), PATHEXT: '.EXE' } });
check('PATH scan: non-ASCII and quoted folder names come back as they are', async () => {
  for (const dir of named) {
    const got = await whichAsync('claude.exe', onDisk(dir));
    assert.strictEqual(got, path.join(dir, 'claude.exe'));
    assert.strictEqual(await existsAsync(got), true);
  }
});
check('PATH scan: the first folder on PATH wins', async () =>
  assert.strictEqual(await whichAsync('claude.exe', onDisk(path.join(tmp, 'none'), named[1], named[0])), path.join(named[1], 'claude.exe')));
check('PATH scan: those paths read back as themselves in PowerShell', () => {
  for (const dir of named) {
    const p = path.win32.join('C:\\Users', path.basename(path.dirname(dir)), path.basename(dir), 'claude.exe');
    assert.strictEqual(unquotePS(commandFor(p, 'win32')), p);
  }
});

check('findClaudeAsync with the real PATH scan finds claude on disk', async () => {
  const bin = path.join(tmp, 'Örnek Kullanıcı', 'cli');
  fs.mkdirSync(bin, { recursive: true });
  // The host's own rules: claude.exe found on Windows, plain claude elsewhere (no fallback folders under `tmp`).
  const prog = process.platform === 'win32' ? 'claude.exe' : 'claude';
  fs.writeFileSync(path.join(bin, prog), '');
  const env = { PATH: [path.join(tmp, 'none'), bin].join(path.delimiter) };
  const got = await findClaudeAsync({ home: path.join(tmp, 'no-home'), appData: path.join(tmp, 'no-appdata'), which: (n) => whichAsync(n, { env }) });
  assert.strictEqual(got, path.join(bin, prog));
});

// Windows, simulated: `files` and `dirs` are what stat finds (Windows' names don't mind case).
const winScan = (env, files, dirs = []) => ({
  platform: 'win32', env,
  stat: async (p) => {
    const has = (list) => list.some((x) => x.toLowerCase() === p.toLowerCase());
    if (has(files)) return { isFile: () => true };
    if (has(dirs)) return { isFile: () => false };
    throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
  },
});
check('Windows PATH scan: a name without extension takes PATHEXT\'s, in order', async () => {
  const o = winScan({ PATH: 'C:\\a;C:\\b', PATHEXT: '.COM;.EXE;.CMD' }, ['C:\\a\\claude.CMD', 'C:\\a\\claude.EXE', 'C:\\b\\claude.COM']);
  assert.strictEqual(await whichAsync('claude', o), 'C:\\a\\claude.EXE');
});
check('Windows PATH scan: no PATHEXT, the default list', async () =>
  assert.strictEqual(await whichAsync('claude', winScan({ PATH: 'C:\\a' }, ['C:\\a\\claude.CMD'])), 'C:\\a\\claude.CMD'));
check('Windows PATH scan: a name with an extension is taken as given', async () => {
  assert.strictEqual(await whichAsync('claude.exe', winScan({ PATH: 'C:\\a' }, ['C:\\a\\claude.exe.EXE'])), null);
  assert.strictEqual(await whichAsync('pwsh.exe', winScan({ PATH: 'C:\\a' }, ['C:\\a\\pwsh.exe'])), 'C:\\a\\pwsh.exe');
});
check('Windows PATH scan: quoted and empty entries, a folder named claude.exe', async () => {
  const o = winScan({ PATH: ';;"C:\\Program Files\\X";;C:\\Y;' }, ['C:\\Y\\claude.exe'], ['C:\\Program Files\\X\\claude.exe']);
  assert.strictEqual(await whichAsync('claude.exe', o), 'C:\\Y\\claude.exe');
  const q = winScan({ PATH: '"C:\\Program Files\\X"' }, ['C:\\Program Files\\X\\claude.exe']);
  assert.strictEqual(await whichAsync('claude.exe', q), 'C:\\Program Files\\X\\claude.exe');
});
check('Windows PATH scan: Path as well as PATH; a relative entry is not searched', async () => {
  assert.strictEqual(await whichAsync('claude.exe', winScan({ Path: 'C:\\a' }, ['C:\\a\\claude.exe'])), 'C:\\a\\claude.exe');
  assert.strictEqual(await whichAsync('claude.exe', winScan({ PATH: '.;bin' }, ['.\\claude.exe', 'bin\\claude.exe'])), null);
});
check('Windows PATH scan: a non-ASCII folder comes back as it is', async () => {
  const f = 'C:\\Users\\Şükrü Ğıöç Test\\.local\\bin\\claude.exe';
  assert.strictEqual(await whichAsync('claude.exe', winScan({ Path: 'C:\\Users\\Şükrü Ğıöç Test\\.local\\bin' }, [f])), f);
});
check('Windows PATH scan: only fully written folders', async () => {
  const all = ['\\bin', '/usr/bin', '\\\\', '\\\\host', 'C:bin'].map((d) => d + '\\claude.exe');
  const bad = winScan({ PATH: '\\bin;/usr/bin;\\\\;\\\\host;C:bin' }, all);
  assert.strictEqual(await whichAsync('claude.exe', bad), null);
  for (const d of ['C:\\a', 'C:/a', '\\\\host\\share\\bin', '\\\\?\\C:\\a', '\\\\?\\UNC\\host\\share']) {
    const f = path.win32.join(d, 'claude.exe');
    assert.strictEqual(await whichAsync('claude.exe', winScan({ PATH: d }, [f])), f, d);
  }
});
check('Windows PATH scan: %VAR% is filled in, any case; an unknown one is not searched', async () => {
  const env = { PATH: '%nope%\\bin;%LocalAppData%\\x', LOCALAPPDATA: 'C:\\L' };
  assert.strictEqual(await whichAsync('claude.exe', winScan(env, ['%nope%\\bin\\claude.exe', 'C:\\L\\x\\claude.exe'])), 'C:\\L\\x\\claude.exe');
});
check('Windows PATH scan: ; inside quotes, quotes in the middle', async () => {
  assert.strictEqual(await whichAsync('claude.exe', winScan({ PATH: '"C:\\a;b\\bin"' }, ['C:\\a;b\\bin\\claude.exe'])), 'C:\\a;b\\bin\\claude.exe');
  const f = 'C:\\Program Files\\PowerShell\\7\\pwsh.exe';
  assert.strictEqual(await whichAsync('pwsh.exe', winScan({ PATH: 'C:\\x;"C:\\Program Files"\\PowerShell\\7' }, [f])), f);
});
check('POSIX PATH scan: quotes are part of the name', async () => {
  const o = { platform: 'linux', env: { PATH: '"/q"' }, stat: async (p) => ({ isFile: () => p === '/q/claude' }) };
  assert.strictEqual(await whichAsync('claude', o), null);
});
check('Windows PATHEXT: trimmed, dotted only, once each; nothing valid is the default list', async () => {
  const tried = [];
  const o = { platform: 'win32', env: { PATH: 'C:\\a', PATHEXT: ' .cmd ; exe;;.CMD;.;.Exe' }, stat: async (p) => (tried.push(p), Promise.reject(new Error('no'))) };
  await whichAsync('claude', o);
  assert.deepStrictEqual(tried, ['C:\\a\\claude.cmd', 'C:\\a\\claude.Exe']);
  assert.strictEqual(await whichAsync('claude', winScan({ PATH: 'C:\\a', PATHEXT: 'x;;.' }, ['C:\\a\\claude.BAT'])), 'C:\\a\\claude.BAT');
});
check('Windows PATH scan: a folder listed twice is looked in once', async () => {
  const tried = [];
  const o = { platform: 'win32', env: { PATH: 'C:\\A;c:\\a\\;C:\\b' }, stat: async (p) => (tried.push(p), Promise.reject(new Error('no'))) };
  await whichAsync('claude.exe', o);
  assert.deepStrictEqual(tried, ['C:\\A\\claude.exe', 'C:\\b\\claude.exe']);
});
check('PATH scan: no name, or a name with a folder in it, is null', async () => {
  const o = winScan({ PATH: 'C:\\a' }, ['C:\\a\\claude.exe', 'C:\\a\\x\\claude.exe']);
  for (const n of [null, undefined, '', 42, 'x\\claude.exe', 'x/claude.exe']) assert.strictEqual(await whichAsync(n, o), null);
});
check('PATH scan: a folder that never answers ends the look in time', async () => {
  const o = { platform: 'win32', env: { PATH: '\\\\offline\\share;C:\\a' }, timeout: 200,
    stat: (p) => (p.startsWith('\\\\offline') ? new Promise(() => {}) : Promise.resolve({ isFile: () => true })) };
  const at = Date.now();
  assert.strictEqual(await whichAsync('claude.exe', o), null);
  assert.ok(Date.now() - at < 1000);
});

check('isChatEntry: no kind is a chat', () => assert.strictEqual(isChatEntry({}), true));
check('isChatEntry: kind interactive is a chat', () => assert.strictEqual(isChatEntry({ kind: 'interactive' }), true));
check('isChatEntry: another kind is not', () => assert.strictEqual(isChatEntry({ kind: 'sdk-ts' }), false));
check('isChatEntry: a spare process is not', () => assert.strictEqual(isChatEntry({ spare: true }), false));
check('isChatEntry: a hosted session is not', () => assert.strictEqual(isChatEntry({ hostSessionId: 'abc' }), false));

const r = (o) => ({ folders: 1, files: 0, otherLive: 0, dead: 0, live: 0, ...o });
check('liveHint: no stats yet', () => assert.strictEqual(liveHint(undefined), null));
check('liveHint: no folder', () => assert.strictEqual(liveHint(r({ folders: 0 })), 'noFolder'));
check('liveHint: an empty folder', () => assert.strictEqual(liveHint(r()), 'noEntries'));
check('liveHint: only other kinds running', () => assert.strictEqual(liveHint(r({ files: 2, otherLive: 1, dead: 1 })), 'notInteractive'));
check('liveHint: chats whose process ended', () => assert.strictEqual(liveHint(r({ files: 1, dead: 1 })), 'notRunning'));
check('liveHint: a live chat', () => assert.strictEqual(liveHint(r({ files: 3, live: 1, dead: 1, otherLive: 1 })), null));
check('liveHint: a chat still being matched says nothing yet', () =>
  assert.strictEqual(liveHint(r({ files: 3, pending: 1, dead: 1, otherLive: 1 })), null));
check('liveHint: entries that say nothing', () => assert.strictEqual(liveHint(r({ files: 1 })), null));

(async () => {
  let failed = 0;
  try {
    for (const [what, f] of checks) {
      try {
        await f();
        console.log(`ok   ${what}`);
      } catch (e) {
        failed++;
        console.log(`FAIL ${what}: ${e.message}`);
      }
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

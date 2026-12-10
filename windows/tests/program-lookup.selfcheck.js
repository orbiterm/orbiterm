'use strict';
// Programs are never looked for in the current folder: main.js sets NoDefaultCurrentDirectoryInExePath for the app and
// what it starts, before anything else runs (the user's terminals keep their own setting, and the app's own commands
// built from a terminal's environment, an account's `claude auth` and the AI tools' `mcp add`, set it again), and the
// overlay's hidden-folder listing starts cmd.exe by its full path (it runs in the folder being listed). child_process
// is a stand-in; the platform is taken for Windows while the listing runs.
//   node tests/program-lookup.selfcheck.js
const Module = require('module');
const { EventEmitter } = require('events');
const fs = require('fs');
const os = require('os');
const path = require('path');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

// ---- main.js: the setting comes first ----
const main = fs.readFileSync(path.join(__dirname, '..', 'src', 'main.js'), 'utf8');
const set = main.search(/^process\.env\.NoDefaultCurrentDirectoryInExePath = '1';$/m);
const firstRequire = main.search(/\brequire\(/);
check(set > 0, 'main.js sets NoDefaultCurrentDirectoryInExePath');
check(set > 0 && set < firstRequire, 'it is set before the first require');
const before = main.slice(0, set).replace(/\/\/.*$/gm, '').split('\n').map((l) => l.trim()).filter(Boolean);
const NOTE = "if (process.env.NoDefaultCurrentDirectoryInExePath === undefined) process.env.ORBITERM_SET_NO_CWD_LOOKUP = '1';";
check(set > 0 && before.length === 2 && before[0] === "'use strict';" && before[1] === NOTE, 'only "use strict" and the note of who set it run before it');
// Those lines, on a stand-in process: the note is there only when the app added the setting.
const runHead = (env) => (new Function('process', `${NOTE}\nprocess.env.NoDefaultCurrentDirectoryInExePath = '1';`)({ env }), env);
const fresh = runHead({});
check(fresh.NoDefaultCurrentDirectoryInExePath === '1' && fresh.ORBITERM_SET_NO_CWD_LOOKUP === '1', "without the user's own setting: set, and noted as the app's");
const own = runHead({ NoDefaultCurrentDirectoryInExePath: '1' });
check(own.NoDefaultCurrentDirectoryInExePath === '1' && own.ORBITERM_SET_NO_CWD_LOOKUP === undefined, "with the user's own: kept, and not noted");

// ---- terminals.js: the user's shells look programs up as they always did ----
const prior = { lookup: process.env.NoDefaultCurrentDirectoryInExePath, note: process.env.ORBITERM_SET_NO_CWD_LOOKUP, pty: process.env.ORBITERM_NO_PTY };
process.env.ORBITERM_NO_PTY = '1';
const { childEnvironment } = require('../src/terminals');
process.env.NoDefaultCurrentDirectoryInExePath = '1';
process.env.ORBITERM_SET_NO_CWD_LOOKUP = '1';
const appSet = childEnvironment('', null);
check(!('NoDefaultCurrentDirectoryInExePath' in appSet) && !('ORBITERM_SET_NO_CWD_LOOKUP' in appSet), "a terminal doesn't get the app's own setting");
delete process.env.ORBITERM_SET_NO_CWD_LOOKUP;
const userSet = childEnvironment('', null);
check(userSet.NoDefaultCurrentDirectoryInExePath === '1', "the user's own setting reaches their terminals");
for (const [k, v] of [['NoDefaultCurrentDirectoryInExePath', prior.lookup], ['ORBITERM_SET_NO_CWD_LOOKUP', prior.note], ['ORBITERM_NO_PTY', prior.pty]]) {
  if (v === undefined) delete process.env[k];
  else process.env[k] = v;
}

// ---- overlay.js: cmd.exe by its full path ----
const runs = [];
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  const m = realLoad.call(this, request, ...rest);
  if (request !== 'child_process' && request !== 'node:child_process') return m;
  const spawn = (file, args, opts) => {
    runs.push({ file, args, opts });
    const child = Object.assign(new EventEmitter(), { stdout: new EventEmitter(), kill() {} });
    setImmediate(() => child.emit('close', 0));
    return child;
  };
  return { ...m, spawn, execFile: (file, args, opts, done) => (runs.push({ file, args, opts }), done(null, ''), {}) };
};
const { createOverlay } = require('../src/overlay');
const tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'program-lookup-')));
const overlay = createOverlay({ dataDir: tmp, claudeDir: tmp, live: () => [] });
const platform = Object.getOwnPropertyDescriptor(process, 'platform');

(async () => {
  Object.defineProperty(process, 'platform', { value: 'win32' });
  const root = process.env.SystemRoot;
  try {
    process.env.SystemRoot = path.join(tmp, 'Windows');
    await overlay.handle({ type: 'listDir', path: tmp });
    delete process.env.SystemRoot;
    await overlay.handle({ type: 'listDir', path: tmp });
  } finally {
    Object.defineProperty(process, 'platform', platform);
    if (root === undefined) delete process.env.SystemRoot;
    else process.env.SystemRoot = root;
  }
  check(runs.length === 2 && runs.every((r) => r.opts.cwd === tmp), 'the listing runs cmd.exe in the folder listed');
  check(runs[0] && runs[0].file === path.join(tmp, 'Windows', 'System32', 'cmd.exe'), `cmd.exe from %SystemRoot%\\System32 (${runs[0] && runs[0].file})`);
  check(runs[1] && runs[1].file === path.join('C:\\Windows', 'System32', 'cmd.exe'), `without %SystemRoot%, C:\\Windows\\System32's (${runs[1] && runs[1].file})`);
  check(runs.every((r) => r.file !== 'cmd.exe'), 'never by its bare name');

  // ---- the app's own commands, from a terminal's environment: the setting is put back ----
  const saved = Object.fromEntries(['NoDefaultCurrentDirectoryInExePath', 'ORBITERM_SET_NO_CWD_LOOKUP', 'CLAUDE_CONFIG_DIR', 'CODEX_HOME', 'CURSOR_CONFIG_DIR'].map((k) => [k, process.env[k]]));
  const homedir = os.homedir;
  try {
    // As the app has it: the setting is its own, so childEnvironment leaves it out.
    Object.assign(process.env, { NoDefaultCurrentDirectoryInExePath: '1', ORBITERM_SET_NO_CWD_LOOKUP: '1' });
    runs.length = 0;
    const accounts = require('../src/claudeaccounts').createClaudeAccounts({ dataDir: tmp, claudeDir: tmp, limitsFile: path.join(tmp, 'limits.json') });
    await new Promise((done) => accounts.runClaude('auth status --json', null, done));
    check(runs.length === 1 && runs[0].opts.env.NoDefaultCurrentDirectoryInExePath === '1', "claudeaccounts runClaude: Claude Code's own commands look programs up on the PATH only");
    // notesai.js adds its server to Claude Code through npm's claude.cmd: a home of its own, where only Claude is.
    const home = path.join(tmp, 'home');
    fs.mkdirSync(path.join(tmp, 'claude'), { recursive: true });
    fs.mkdirSync(home);
    os.homedir = () => home;
    Object.assign(process.env, { CLAUDE_CONFIG_DIR: path.join(tmp, 'claude'), CODEX_HOME: path.join(tmp, 'none'), CURSOR_CONFIG_DIR: path.join(tmp, 'none') });
    runs.length = 0;
    const mcp = { register() {}, serverName: () => 'orbiterm-notes', ensureBridge: async () => path.join(tmp, 'bridge.exe') };
    const notesAI = require('../src/notesai').createNotesAI({
      settings: { get: () => 'read', set() {} }, usable: true, mcp, childEnvironment, notesStore: {}, dataDir: tmp,
      which: (name) => (name === 'claude.cmd' ? path.join(tmp, 'claude.cmd') : null),
    });
    await notesAI.autoStart();
    check(runs.length === 1 && runs[0].args.join(' ').includes('mcp add') && runs[0].opts.env.NoDefaultCurrentDirectoryInExePath === '1',
      `notesai runTool: the AI tools' own commands look programs up on the PATH only (${runs.length} run)`);
  } finally {
    os.homedir = homedir;
    for (const [k, v] of Object.entries(saved)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  }

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

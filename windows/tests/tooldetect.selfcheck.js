'use strict';
// Why a Windows PC sent the API no AI tool at work (heartbeat `tools: []`, so no tool time and nothing on the Tokens board):
//  - vendor.js's genuine: a program it can't read (PowerShell's lookup blocked, the signature check never answering, a
//    file it can't stat) counts, unverified, instead of throwing the tool's time away; a program that is read and isn't
//    its maker's (or isn't signed) still doesn't count;
//  - engine.js's statusOf: a live chat whose registry entry has no status is at work while its transcript was written in
//    the last 90 s, idle after; an entry that says "idle" stays idle;
//  - the engine reads the Claude folder it's given (main.js passes CLAUDE_CONFIG_DIR when set).
// PowerShell is a stand-in, and so is the platform for vendor.js (it checks only on Windows).
//   node tests/tooldetect.selfcheck.js
const Module = require('module');
const fs = require('fs');
const os = require('os');
const path = require('path');
const cp = require('child_process');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const settle = async () => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r));
};
const TMP = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'tooldetect-')));

// ---------- vendor.js ----------
// PowerShell, as the scenario has it: the program lookup (ATL_VENDOR_PID) answers `image[pid]` (undefined: PowerShell
// failed), the signature check (ATL_VENDOR_FILE) `signature[file]` (undefined: no answer).
const image = {};
const signature = {};
const calls = { image: 0, signature: 0 };
const fakeCp = {
  ...cp,
  execFile(file, args, opts, done) {
    const env = (opts && opts.env) || {};
    let out;
    if (env.ATL_VENDOR_PID) {
      calls.image++;
      out = image[env.ATL_VENDOR_PID];
    } else if (env.ATL_VENDOR_FILE) {
      calls.signature++;
      out = signature[env.ATL_VENDOR_FILE];
    }
    setImmediate(() => (out === undefined ? done(new Error('blocked')) : done(null, out)));
  },
};
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  if (request === 'child_process' || request === 'node:child_process') return fakeCp;
  return realLoad.call(this, request, ...rest);
};
const realPlatform = Object.getOwnPropertyDescriptor(process, 'platform');
Object.defineProperty(process, 'platform', { value: 'win32' });
const { genuine } = require('../src/vendor');
Object.defineProperty(process, 'platform', realPlatform);
Module._load = realLoad;
// The clock, moved on for the retries (30 s apart).
const realNow = Date.now;
let ahead = 0;
Date.now = () => realNow() + ahead;
// vendor.js checks the platform on every call.
const asWindows = (f) => {
  Object.defineProperty(process, 'platform', { value: 'win32' });
  try {
    return f();
  } finally {
    Object.defineProperty(process, 'platform', realPlatform);
  }
};
const g = (tool, pid) => asWindows(() => genuine(tool, pid));
// One program file each (statSync reads it): the verdict is kept by its path, size and time.
const prog = (name) => {
  const f = path.join(TMP, name);
  fs.writeFileSync(f, name);
  return f;
};

async function vendorChecks() {
  const warns = [];
  const realWarn = console.warn;
  console.warn = (m) => warns.push(String(m));

  // Add-Type blocked (Constrained Language Mode): the lookup answers nothing.
  image[101] = '';
  check(g('claude', 101) === true, 'a pid not looked up yet counts (as before)');
  await settle();
  check(g('claude', 101) === true, 'a program the lookup could not read counts (it was thrown away)');
  check(warns.some((w) => /claude counts unverified: its program could not be read/.test(w)), 'and the log says it counted unverified');
  const once = warns.length;
  g('claude', 101);
  check(warns.length === once, 'said once, not every second');

  // PowerShell itself failing for the lookup.
  g('codex', 102);
  await settle();
  check(g('codex', 102) === true, 'PowerShell failing to run the lookup at all: it counts');

  // The program read, its signature check never answering: counts while it is asked, and after the last try too.
  const silent = prog('claude-silent.exe');
  image[103] = silent;
  g('claude', 103);
  await settle();
  for (let i = 0; i < 3; i++) {
    check(g('claude', 103) === true, `a signature check that doesn't answer (try ${i + 1}): it counts`);
    await settle();
    ahead += 31_000;
  }
  const asked = calls.signature;
  check(g('claude', 103) === true && g('claude', 103) === true, 'after the last try it counts, unverified');
  await settle();
  ahead += 31_000;
  g('claude', 103);
  await settle();
  check(calls.signature === asked, 'and its signature is not asked for again');

  // A program file that can't be looked at (stat fails).
  image[104] = path.join(TMP, 'not-there', 'claude.exe');
  g('claude', 104);
  await settle();
  check(g('claude', 104) === true, 'a program file that cannot be read counts');

  // What still doesn't count: read, and not the maker's.
  const fake = prog('claude-fake.exe');
  image[105] = fake;
  signature[fake] = 'Valid\nCN=Someone Else, O=Someone Else, C=US';
  g('claude', 105);
  await settle();
  g('claude', 105);
  await settle();
  check(g('claude', 105) === false, "a program signed by someone else doesn't count");
  const unsigned = prog('codex-unsigned.exe');
  image[106] = unsigned;
  signature[unsigned] = 'NotSigned\n';
  g('codex', 106);
  await settle();
  g('codex', 106);
  await settle();
  check(g('codex', 106) === false, "an unsigned program doesn't count");
  const real = prog('claude-real.exe');
  image[107] = real;
  signature[real] = 'Valid\nCN="Anthropic, PBC", O="Anthropic, PBC", L=San Francisco, S=California, C=US';
  g('claude', 107);
  await settle();
  g('claude', 107);
  await settle();
  check(g('claude', 107) === true, "the maker's own signed program counts");
  image[108] = path.join(TMP, 'agent.exe');
  g('cursor', 108);
  await settle();
  check(g('cursor', 108) === false, "Cursor's CLI outside its own folder doesn't count (as before)");
  check(g('claude', null) === false && g('claude', 0) === false, 'no pid: no count (as before)');
  check(genuine('claude', 101) === true, 'off Windows nothing is checked');

  console.warn = realWarn;
}

// ---------- engine.js ----------
async function engineChecks() {
  // Everything the engine reads, in the temporary folder: Claude's (given as main.js gives CLAUDE_CONFIG_DIR), and
  // the home the others (Codex, Antigravity, Cursor) are looked for in.
  const home = path.join(TMP, 'home');
  const claudeDir = path.join(TMP, 'claude-config');
  fs.mkdirSync(path.join(claudeDir, 'sessions'), { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  for (const k of ['HOME', 'USERPROFILE']) process.env[k] = home;
  process.env.LOCALAPPDATA = path.join(home, 'AppData', 'Local');
  process.env.APPDATA = path.join(home, 'AppData', 'Roaming');
  process.env.CODEX_HOME = path.join(home, '.codex');
  process.env.CLAUDE_CONFIG_DIR = claudeDir;
  const { createEngine } = require('../src/engine');

  // Three live Claude processes (stand-ins that just wait), each with its registry entry and transcript.
  const kids = [];
  const live = () => {
    const k = cp.spawn(process.execPath, ['-e', 'setTimeout(() => {}, 120000)'], { stdio: 'ignore' });
    kids.push(k);
    return k.pid;
  };
  const cwd = path.join(TMP, 'proj');
  fs.mkdirSync(cwd, { recursive: true });
  const projDir = path.join(claudeDir, 'projects', cwd.replace(/[^A-Za-z0-9]/g, '-'));
  fs.mkdirSync(projDir, { recursive: true });
  let n = 0;
  const chat = (sid, status, lastAt) => {
    const pid = live();
    const entry = { pid, sessionId: sid, cwd, startedAt: realNow() - 600_000, kind: 'interactive', updatedAt: realNow() };
    if (status) entry.status = status;
    fs.writeFileSync(path.join(claudeDir, 'sessions', `${pid}.json`), JSON.stringify(entry));
    const rec = (type, at) => JSON.stringify({
      type, sessionId: sid, uuid: `00000000-0000-4000-8000-${String(++n).padStart(12, '0')}`, timestamp: new Date(at).toISOString(), cwd,
      message: type === 'user' ? { role: 'user', content: 'hello' } : { role: 'assistant', model: 'claude-opus-5-5', content: [{ type: 'text', text: 'hi' }], usage: { input_tokens: 1, output_tokens: 1 } },
    });
    fs.writeFileSync(path.join(projDir, `${sid}.jsonl`), [rec('user', lastAt - 1000), rec('assistant', lastAt)].join('\n') + '\n');
    return pid;
  };
  const S1 = '11111111-1111-4111-8111-111111111111';
  const S2 = '22222222-2222-4222-8222-222222222222';
  const S3 = '33333333-3333-4333-8333-333333333333';
  chat(S1, null, realNow() - 5_000); // no status, transcript just written
  chat(S2, null, realNow() - 300_000); // no status, transcript 5 minutes old
  chat(S3, 'idle', realNow() - 5_000); // says idle, transcript just written

  ahead = 0;
  const e = createEngine({ ledgerFile: path.join(TMP, 'ledger.json') });
  e.start();
  let seen = [];
  for (let i = 0; i < 40 && seen.length < 3; i++) {
    await sleep(250);
    seen = e.live();
  }
  const st = (sid) => (seen.find((s) => s.sessionId === sid) || {}).status;
  check(seen.length === 3, `the three live chats are found in CLAUDE_CONFIG_DIR's registry (${seen.length})`);
  check(st(S1) === 'busy', `no status, transcript written 5 s ago: at work (${st(S1)})`);
  check(st(S2) === 'idle', `no status, transcript 5 minutes old: idle (${st(S2)})`);
  check(st(S3) === 'idle', `a status that says idle stays idle, whatever the transcript (${st(S3)})`);
  // Time goes by with nothing written: the first one is idle too.
  ahead = 120_000;
  const later = e.live().find((s) => s.sessionId === S1);
  check(later && later.status === 'idle', `no status, nothing written for 2 minutes: idle (${later && later.status})`);
  ahead = 0;
  e.stop();
  for (const k of kids) k.kill();
}

(async () => {
  await vendorChecks();
  await engineChecks();
  Date.now = realNow;
  fs.rmSync(TMP, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL ${e.stack || e}`);
  process.exit(1);
});

'use strict';
// engine.js's codexLog: a Codex session's log is found by the folder it began in, also when Codex writes that folder
// with \\?\ before it (Windows) and the process's own folder has none.
//   node tests/codexlog.selfcheck.js
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const home = fs.mkdtempSync(path.join(os.tmpdir(), 'codexlog-'));
try {
  process.env.CODEX_HOME = home;
  const { codexLog } = require('../src/engine');

  const now = new Date();
  const day = path.join(home, 'sessions', String(now.getFullYear()), String(now.getMonth() + 1).padStart(2, '0'), String(now.getDate()).padStart(2, '0'));
  fs.mkdirSync(day, { recursive: true });
  const write = (id, cwd, created = now) => {
    const file = path.join(day, `rollout-2026-01-01T00-00-00-${id}.jsonl`);
    fs.writeFileSync(file, JSON.stringify({ timestamp: created.toISOString(), type: 'session_meta', payload: { id, cwd } }) + '\n');
    return file;
  };

  const since = Date.now() - 1000;
  const local = write('00000000-0000-0000-0000-000000000001', '\\\\?\\C:\\Users\\dev\\proj', new Date(since));
  const second = write('00000000-0000-0000-0000-000000000004', 'C:\\Users\\dev\\proj', new Date(since - 60_000));
  const unc = write('00000000-0000-0000-0000-000000000002', '\\\\?\\UNC\\server\\share\\proj');
  write('00000000-0000-0000-0000-000000000003', '\\\\?\\C:\\Users\\dev\\other');
  write('00000000-0000-0000-0000-000000000005', '\\\\?\\');

  assert.strictEqual(codexLog('C:\\Users\\dev\\proj', since), local, 'a \\\\?\\ cwd matches the plain folder');
  assert.strictEqual(codexLog('c:\\users\\dev\\PROJ', since), local, 'case does not matter');
  assert.strictEqual(codexLog('\\\\server\\share\\proj', since), unc, 'a \\\\?\\UNC\\ cwd matches the share');
  assert.strictEqual(codexLog('\\\\SERVER\\Share\\PROJ', since), unc, 'case does not matter on a share either');
  assert.strictEqual(codexLog('C:\\Users\\dev\\nowhere', since), null, 'another folder matches nothing');
  assert.strictEqual(codexLog('C:\\Users\\dev\\proj', since, new Set([local])), second, 'a claimed log gives way to the next one');
  assert.strictEqual(codexLog('', since), null, 'no folder matches nothing');

  // A conversation resumed from a log older than a week (ORBTM-17): only found when given as `saved`, by the same folder match.
  const resumed = (id, cwd) => {
    const dir = path.join(home, 'sessions', '2025', '01', '01');
    fs.mkdirSync(dir, { recursive: true });
    const file = path.join(dir, `rollout-2025-01-01T00-00-00-${id}.jsonl`);
    fs.writeFileSync(file, JSON.stringify({ timestamp: '2025-01-01T00:00:00.000Z', type: 'session_meta', payload: { id, cwd } }) + '\n');
    return file;
  };
  const old = resumed('00000000-0000-0000-0000-000000000006', '\\\\?\\C:\\Users\\dev\\old');
  const oldUnc = resumed('00000000-0000-0000-0000-000000000007', '\\\\?\\UNC\\server\\share\\old');
  assert.strictEqual(codexLog('C:\\Users\\dev\\old', since), null, 'a log older than a week is not looked for by itself');
  assert.strictEqual(codexLog('C:\\Users\\dev\\old', since, new Set(), [old]), old, 'a saved \\\\?\\ log matches the plain folder');
  assert.strictEqual(codexLog('\\\\server\\share\\old', since, new Set(), [oldUnc]), oldUnc, 'a saved \\\\?\\UNC\\ log matches the share');
  assert.strictEqual(codexLog('C:\\Users\\dev\\else', since, new Set(), [old]), null, "a saved log of another folder isn't taken");
  assert.strictEqual(codexLog('C:\\Users\\dev\\old', since, new Set([old]), [old]), null, 'a claimed saved log is not taken twice');
  console.log('codexlog selfcheck: ok');
} finally {
  fs.rmSync(home, { recursive: true, force: true });
}

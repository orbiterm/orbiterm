'use strict';
// The notes' secret finder (web/notes-secrets.js): what notes.js shows as dots, and what it leaves alone.
//   node tests/notes-secrets.selfcheck.js
const assert = require('assert');
const secretsIn = require('../../mac/Resources/web/notes-secrets.js');

const found = (text) => secretsIn(text).map((k) => text.slice(k.s, k.e));
const cases = [
  ['password: hunter2', ['hunter2']],
  ['Password:hunter2 and more', ['hunter2']],
  ['db_password=s3cr3t!', ['s3cr3t!']],
  ['pwd = abc123', ['abc123']],
  ['api key: AbC-123', ['AbC-123']],
  ['apikey=xyz789', ['xyz789']],
  ['TOKEN_SECRET=tt99', ['tt99']],
  ['token: "two words"', ['two words']],
  ['Wi-Fi şifresi: Kedi123', ['Kedi123']],
  ['ŞİFRE = Ankara06', ['Ankara06']],
  ['sifre: deneme', ['deneme']],
  ['parola: x9y8', ['x9y8']],
  ['modem parolası=gizli', ['gizli']],
  ['use ghp_abcdefghijklmnopqrstuvwx1234 here', ['ghp_abcdefghijklmnopqrstuvwx1234']],
  ['Authorization: Bearer abcdefgh12345', ['abcdefgh12345']],
  ['postgres://user:pw123@host/db', ['pw123']],
  ['password: sk-ant-abcdefghijklmnop', ['sk-ant-abcdefghijklmnop']],
  ['first password: a1\nsecond pass=b2', ['a1', 'b2']],
  ['{"password": "hunter2"}', ['hunter2']],
  ["{'api_key': 'x'}", ['x']],
  ['secret = `in ticks`', ['in ticks']],
  ['pass the salt', []],
  ['token economy', []],
  ['the password is in the drawer', []],
  ['bypass: yes', []],
  ['Passport: TR123', []],
  ['commit 3f2a9c1d8e7b6a5f4c3d2e1f0a9b8c7d6e5f4a3b', []],
  ['', []],
];
for (const [text, want] of cases) assert.deepStrictEqual(found(text), want, JSON.stringify(text));
assert.strictEqual(secretsIn.veil('wifi şifre: Kedi123!'), 'wifi şifre: ••••••••');
// Long runs the patterns could try again from each character: linear, not seconds.
for (const long of ['a-'.repeat(25000), 'a.'.repeat(25000), 'a'.repeat(50000), 'password-'.repeat(6000)]) {
  const t0 = process.hrtime.bigint();
  secretsIn(long);
  const ms = Number(process.hrtime.bigint() - t0) / 1e6;
  assert(ms < 50, `${long.slice(0, 12)}… took ${ms.toFixed(1)} ms`);
}
console.log(`notes-secrets: ${cases.length} cases ok`);

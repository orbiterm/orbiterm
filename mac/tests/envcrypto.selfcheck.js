// node mac/tests/envcrypto.selfcheck.js [--write]: shared env files' cryptography (docs/env-share.md) against the vectors
// in envcrypto-vectors.json, which the Swift side (envcrypto/main.swift, run.sh) checks too, byte for byte: a box or a file one
// platform makes, the other opens. --write makes the vectors again from the fixed inputs below.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ec = require('../../windows/src/envcrypto.js');

const FILE = path.join(__dirname, 'envcrypto-vectors.json');
const hex = (b) => Buffer.from(b).toString('hex');
const buf = (h) => Buffer.from(h, 'hex');
const fill = (n, v) => Buffer.alloc(n, v);

function make() {
  const alice = fill(32, 0x11), bob = fill(32, 0x22), team = fill(32, 0x33);
  const wrapCtx = { repo: '123456789', gen: 2, to: '00000000-0000-4000-8000-0000000000b0', from: '00000000-0000-4000-8000-0000000000a0' };
  const fileCtx = { repo: '123456789', gen: 2, path: 'apps/web/.env.local', version: 7 };
  const plain = 'API_URL=https://example.test\nSECRET="çok gizli ✓"\n';
  return {
    alicePriv: hex(alice), alicePub: hex(ec.publicOf(alice)), bobPriv: hex(bob), bobPub: hex(ec.publicOf(bob)),
    aliceFingerprint: ec.fingerprint(ec.publicOf(alice)),
    team: hex(team), teamCode: ec.teamCode(wrapCtx.repo, wrapCtx.gen, team),
    wrap: { ctx: wrapCtx, eph: hex(fill(32, 0x44)), nonce: hex(fill(12, 0x55)), box: hex(ec.wrap(team, alice, ec.publicOf(bob), wrapCtx, fill(32, 0x44), fill(12, 0x55))) },
    file: { ctx: fileCtx, nonce: hex(fill(12, 0x66)), plain, ct: hex(ec.encryptFile(team, plain, fileCtx, fill(12, 0x66))) },
  };
}

if (process.argv.includes('--write')) {
  fs.writeFileSync(FILE, JSON.stringify(make(), null, 2) + '\n');
  console.log('written', FILE);
}
const v = JSON.parse(fs.readFileSync(FILE, 'utf8'));
// The same inputs make the same bytes (what Swift checks too).
assert.deepEqual(make(), v);
// Opened, from the stored bytes.
const team = ec.unwrap(buf(v.wrap.box), buf(v.bobPriv), buf(v.alicePub), v.wrap.ctx);
assert.equal(hex(team), v.team);
assert.equal(ec.decryptFile(team, buf(v.file.ct), v.file.ctx).toString('utf8'), v.file.plain);
// Anything else refused: the wrong sender, receiver, context, a flipped bit, a low-order key.
const box = buf(v.wrap.box);
assert.throws(() => ec.unwrap(box, buf(v.alicePriv), buf(v.alicePub), v.wrap.ctx), 'not the receiver');
assert.throws(() => ec.unwrap(box, buf(v.bobPriv), buf(v.bobPub), v.wrap.ctx), 'not the sender');
for (const k of ['repo', 'gen', 'to', 'from']) assert.throws(() => ec.unwrap(box, buf(v.bobPriv), buf(v.alicePub), { ...v.wrap.ctx, [k]: v.wrap.ctx[k] + '9' }), k);
const flipped = Buffer.from(box); flipped[60] ^= 1;
assert.throws(() => ec.unwrap(flipped, buf(v.bobPriv), buf(v.alicePub), v.wrap.ctx), 'tampered');
for (const k of ['repo', 'gen', 'path', 'version']) assert.throws(() => ec.decryptFile(team, buf(v.file.ct), { ...v.file.ctx, [k]: v.file.ctx[k] + '1' }), k);
assert.throws(() => ec.wrap(team, buf(v.alicePriv), Buffer.alloc(32), v.wrap.ctx), 'low-order key');
// Random ones round-trip.
const a = ec.newDeviceKey(), b = ec.newDeviceKey();
const t2 = require('node:crypto').randomBytes(32);
assert.deepEqual(ec.unwrap(ec.wrap(t2, a.priv, b.pub, v.wrap.ctx), b.priv, a.pub, v.wrap.ctx), t2);
assert.match(ec.fingerprint(a.pub), /^([0-9A-F]{4}-){4}[0-9A-F]{4}$/);
console.log('envcrypto: ok');

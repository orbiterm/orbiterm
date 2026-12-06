'use strict';
// Shared env files' cryptography (docs/env-share.md), the Mac's EnvCrypto.swift: X25519 device keys, a team key wrapped to
// each approved computer, AES-256-GCM files under a key derived from it. node:crypto only, so it runs (and is checked)
// in plain node: mac/tests/envcrypto.selfcheck.js opens the vectors the Swift side made and the other way round.
const crypto = require('node:crypto');

const DER = {
  xPriv: Buffer.from('302e020100300506032b656e04220420', 'hex'),
  xPub: Buffer.from('302a300506032b656e032100', 'hex'),
};
const utf8 = (s) => Buffer.from(String(s), 'utf8');
const need = (b, n, what) => {
  const buf = Buffer.isBuffer(b) ? b : Buffer.from(b || []);
  if (buf.length !== n) throw new Error(`bad ${what}`);
  return buf;
};
const xPrivate = (raw) => crypto.createPrivateKey({ key: Buffer.concat([DER.xPriv, need(raw, 32, 'private key')]), format: 'der', type: 'pkcs8' });
const xPublic = (raw) => crypto.createPublicKey({ key: Buffer.concat([DER.xPub, need(raw, 32, 'public key')]), format: 'der', type: 'spki' });
const publicOf = (priv) => crypto.createPublicKey(xPrivate(priv)).export({ format: 'der', type: 'spki' }).subarray(-32);
// An all-zero result is a low-order public key: refused, as CryptoKit does.
function agree(priv, pub) {
  const s = crypto.diffieHellman({ privateKey: xPrivate(priv), publicKey: xPublic(pub) });
  if (s.every((b) => b === 0)) throw new Error('bad public key');
  return s;
}
const hkdf = (ikm, salt, info) => Buffer.from(crypto.hkdfSync('sha256', ikm, salt, utf8(info), 32));
const sha = (...parts) => {
  const h = crypto.createHash('sha256');
  for (const p of parts) h.update(p);
  return h.digest();
};
const groups = (buf, n) => buf.toString('hex').toUpperCase().match(new RegExp(`.{${n}}`, 'g')).join('-');

function seal(key, plain, aad, nonce = crypto.randomBytes(12)) {
  const c = crypto.createCipheriv('aes-256-gcm', key, need(nonce, 12, 'nonce'));
  c.setAAD(utf8(aad));
  return Buffer.concat([nonce, c.update(plain), c.final(), c.getAuthTag()]);
}
function open(key, box, aad) {
  if (!Buffer.isBuffer(box) || box.length < 28) throw new Error('bad box');
  const d = crypto.createDecipheriv('aes-256-gcm', key, box.subarray(0, 12));
  d.setAAD(utf8(aad));
  d.setAuthTag(box.subarray(box.length - 16));
  return Buffer.concat([d.update(box.subarray(12, box.length - 16)), d.final()]);
}

/** A new device key: { priv, pub }, 32 bytes each. */
function newDeviceKey() {
  const priv = crypto.randomBytes(32);
  return { priv, pub: publicOf(priv) };
}
const fingerprint = (pub) => groups(sha(utf8('orbiterm env fp v1\n'), need(pub, 32, 'public key')).subarray(0, 10), 4);
const teamCode = (repoId, gen, teamKey) => groups(sha(utf8(`orbiterm env team v1\n${repoId}\n${gen}\n`), need(teamKey, 32, 'team key')).subarray(0, 6), 4);
const wrapAad = (c) => `orbiterm env key v1\n${c.repo}\n${c.gen}\n${c.to}\n${c.from}`;

/** The team key in a box only `toPub` opens, made by `fromPriv`'s owner. `c`: { repo, gen, to, from } (device ids). */
function wrap(teamKey, fromPriv, toPub, c, eph = crypto.randomBytes(32), nonce) {
  need(teamKey, 32, 'team key');
  const ephPub = publicOf(eph);
  const fromPub = publicOf(fromPriv);
  const k = hkdf(Buffer.concat([agree(eph, toPub), agree(fromPriv, toPub)]), Buffer.concat([ephPub, fromPub, need(toPub, 32, 'public key')]), 'orbiterm env wrap v1');
  return Buffer.concat([ephPub, seal(k, teamKey, wrapAad(c), nonce)]);
}
/** The team key out of a box for `toPriv`, made by `fromPub`'s owner; throws if anything differs. */
function unwrap(box, toPriv, fromPub, c) {
  if (!Buffer.isBuffer(box) || box.length !== 92) throw new Error('bad box');
  const ephPub = box.subarray(0, 32);
  const k = hkdf(Buffer.concat([agree(toPriv, ephPub), agree(toPriv, fromPub)]), Buffer.concat([ephPub, need(fromPub, 32, 'public key'), publicOf(toPriv)]), 'orbiterm env wrap v1');
  return open(k, box.subarray(32), wrapAad(c));
}

const fileKey = (teamKey, repo, gen) => hkdf(need(teamKey, 32, 'team key'), Buffer.alloc(0), `orbiterm env file v1\n${repo}\n${gen}`);
const fileAad = (c) => `orbiterm env file v1\n${c.repo}\n${c.gen}\n${c.path}\n${c.version}`;
/** A file's bytes encrypted for the team. `c`: { repo, gen, path, version } (the version it will have once written). */
const encryptFile = (teamKey, plain, c, nonce) => seal(fileKey(teamKey, c.repo, c.gen), Buffer.isBuffer(plain) ? plain : utf8(plain), fileAad(c), nonce);
const decryptFile = (teamKey, ct, c) => open(fileKey(teamKey, c.repo, c.gen), ct, fileAad(c));

module.exports = { newDeviceKey, publicOf, fingerprint, teamCode, wrap, unwrap, encryptFile, decryptFile };

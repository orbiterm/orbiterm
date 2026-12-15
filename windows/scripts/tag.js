'use strict';
// The tag a release may carry beside its key (native/guard.c, scripts/guard.js): <key file>.tag, "keyid:hexsecret" for
// that very key, and the header name it goes out under, in tag-name beside the key file. Both stay on the release PC.
const fs = require('fs');
const path = require('path');

const tagFile = (keyFile) => `${keyFile}.tag`;
const nameFile = (keyFile) => path.join(path.dirname(keyFile), 'tag-name');

/** { secret, name } (Buffers) when both files are there and the tag is key `keyId`'s; null otherwise. Throws on a broken one. */
function tagOf(keyFile, keyId) {
  if (!fs.existsSync(tagFile(keyFile)) || !fs.existsSync(nameFile(keyFile))) return null;
  const [id, secret] = fs.readFileSync(tagFile(keyFile), 'utf8').trim().split(':');
  const name = fs.readFileSync(nameFile(keyFile), 'utf8').trim();
  if (!/^[0-9a-f]{64}$/.test(secret || '') || !/^[a-z0-9-]{1,64}$/.test(name)) throw new Error(`${tagFile(keyFile)} or ${nameFile(keyFile)} is malformed`);
  return id === keyId ? { secret: Buffer.from(secret, 'hex'), name: Buffer.from(name) } : null;
}

module.exports = { tagFile, nameFile, tagOf };

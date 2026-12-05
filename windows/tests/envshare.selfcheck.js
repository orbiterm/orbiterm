'use strict';
// envshare.js (the env view's Team page): two PCs share a repo's env files through a stand-in for the API's envshare.ts
// that keeps what the real one keeps (public keys, wrapped keys, ciphertext) and checks what it checks (members, approved
// computers, versions, a rotation covering exactly the computers still in). What a file holds never reaches the stand-in.
//   node tests/envshare.selfcheck.js
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createEnvShare } = require('../src/envshare');
const { parseRemote } = require('../src/gitship');
const envFiles = require('../src/envfiles');

const REPO = '424242';
const SECRET = 'API_KEY=sk-live-very-secret';

// ---------- the API, as far as the Team page needs it ----------
const api = { gen: 0, rotate: false, devices: new Map(), access: new Map(), keys: new Map(), files: new Map(), seen: [] };
function server(id) {
  const me = () => api.access.get(id);
  return async (method, p, body) => {
    api.seen.push(JSON.stringify(body || ''));
    const u = new URL(p, 'https://x/');
    const route = `${method} ${u.pathname.replace(/^\/v1\/env\/?/, '').replace(REPO, ':id').replace(/[0-9a-f-]{36}$/, ':device')}`;
    const approved = () => me() === 'approved';
    switch (route) {
      case 'PUT device':
        api.devices.set(id, Buffer.from(body.pub, 'base64'));
        return { ok: true };
      case 'GET state':
        assert.equal(u.searchParams.get('repo'), 'acme/rocket');
        return {
          linked: true, member: { login: id, expired: false, expiresAt: new Date(Date.now() + 864e5).toISOString() },
          repo: { id: REPO, name: 'acme/rocket', gen: api.gen, rotate: api.rotate }, device: { id, state: me() || null },
          devices: [...api.access].map(([d, state]) => ({ id: d, account: { name: d.slice(0, 4), login: d.slice(0, 4) }, pub: api.devices.get(d).toString('base64'), state, me: d === id })),
          files: [...api.files].map(([fp, f]) => ({ path: fp, version: f.version, gen: f.gen, by: 'x' })),
        };
      case 'POST :id/init':
        if (api.gen) return { error: 'exists' };
        api.gen = 1;
        api.access.set(id, 'approved');
        api.keys.set(`1:${id}`, { box: body.box, from: id });
        return { ok: true };
      case 'POST :id/join':
        if (!me()) api.access.set(id, 'pending');
        return { ok: true };
      case 'POST :id/approve':
        if (!approved()) return { error: 'not_approved' };
        if (body.gen !== api.gen) return { error: 'stale' };
        api.keys.set(`${api.gen}:${body.device}`, { box: body.box, from: id });
        api.access.set(body.device, 'approved');
        return { ok: true };
      case 'GET :id/key': {
        if (!approved()) return { error: 'not_approved' };
        const k = api.keys.get(`${api.gen}:${id}`);
        return { gen: api.gen, box: k.box, from: { device: k.from, pub: api.devices.get(k.from).toString('base64') } };
      }
      case 'GET :id/files':
        if (!approved()) return { error: 'not_approved' };
        return { gen: api.gen, files: [...api.files].map(([fp, f]) => ({ path: fp, version: f.version, gen: f.gen, ct: f.ct })) };
      case 'PUT :id/files': {
        if (!approved()) return { error: 'not_approved' };
        if (body.gen !== api.gen) return { error: 'stale_key' };
        const f = api.files.get(body.path);
        if ((f ? f.version : 0) !== body.base) return { error: 'conflict' };
        api.files.set(body.path, { version: body.base + 1, gen: body.gen, ct: body.ct });
        return { ok: true, version: body.base + 1 };
      }
      case 'DELETE :id/devices/:device': {
        const d = u.pathname.split('/').pop();
        if (d !== id && !approved()) return { error: 'not_approved' };
        if (api.access.get(d) === 'approved') api.rotate = true;
        api.access.delete(d);
        return { ok: true };
      }
      case 'POST :id/rotate': {
        if (!approved()) return { error: 'not_approved' };
        if (body.gen !== api.gen + 1) return { error: 'stale' };
        const want = [...api.access].filter(([, s]) => s === 'approved').map(([d]) => d).sort();
        if (JSON.stringify(body.boxes.map((b) => b.device).sort()) !== JSON.stringify(want)) return { error: 'devices' };
        if (body.files.length !== api.files.size) return { error: 'files' };
        for (const b of body.boxes) api.keys.set(`${body.gen}:${b.device}`, { box: b.box, from: id });
        for (const f of body.files) {
          const had = api.files.get(f.path);
          api.files.set(f.path, { version: had.version + 1, gen: body.gen, ct: f.ct });
        }
        api.gen = body.gen;
        api.rotate = false;
        return { ok: true, gen: body.gen };
      }
      default:
        throw new Error(`no route ${route}`);
    }
  };
}

// ---------- two PCs, each with its own folder ----------
const answers = [];
function pc(id) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'envshare-'));
  let stored = null;
  const share = createEnvShare({
    call: server(id),
    keys: { load: async () => stored, save: async (k) => (stored = Buffer.from(k)) },
    remoteOf: async () => 'git@github.com:acme/rocket.git\n',
    parseRemote,
    envFiles,
    openExternal: () => {},
    ask: async (page, q) => {
      answers.push(q);
      return true;
    },
    t: (k, p) => `${k}${p ? JSON.stringify(p) : ''}`,
  });
  return { id, root, act: (action, extra = {}) => share.handle(root, { action, ...extra }, null) };
}

(async () => {
  const a = pc('aaaaaaaa-0000-4000-8000-000000000001');
  const b = pc('bbbbbbbb-0000-4000-8000-000000000002');
  fs.writeFileSync(path.join(a.root, '.env'), `${SECRET}\n`);

  assert.equal((await a.act('state')).stage, 'noKey');
  let v = await a.act('start');
  assert.equal(v.stage, 'team');
  assert.match(v.teamCode, /^[0-9A-F]{4}(-[0-9A-F]{4}){2}$/);
  assert.deepEqual(v.free, ['.env']);
  // Nothing the page gets carries a key.
  assert.ok(!JSON.stringify(v).includes('"key"') && !JSON.stringify(v).includes('pub'), 'no key reaches the page');

  v = await a.act('push', { rel: '.env' });
  assert.ok(!v.error, v.words);
  assert.deepEqual(v.shared.map((s) => [s.path, s.version, s.here]), [['.env', 1, true]]);

  // B asks; A sees B's fingerprint in the question and lets it in.
  assert.equal((await b.act('state')).stage, 'join');
  const bFingerprint = (await b.act('join')).fingerprint;
  assert.equal((await b.act('state')).stage, 'pending');
  v = await a.act('state');
  const asking = v.devices.find((d) => !d.approved);
  assert.equal(asking.fingerprint, bFingerprint);
  answers.length = 0;
  v = await a.act('approve', { device: asking.id });
  assert.ok(answers[0].text.includes(bFingerprint), 'the question shows the fingerprint');

  // B pulls into its folder (made there), both see the same team code.
  const bv = await b.act('state');
  assert.equal(bv.stage, 'team');
  assert.equal(bv.teamCode, v.teamCode);
  v = await b.act('pull', { rel: '.env' });
  assert.ok(v.pulled, v.words);
  assert.equal(fs.readFileSync(path.join(b.root, '.env'), 'utf8'), `${SECRET}\n`);

  // B changes it and pushes; A's pull asks first (counts only), then takes it.
  fs.writeFileSync(path.join(b.root, '.env'), `${SECRET}\nNEW=1\n`);
  assert.equal((await b.act('push', { rel: '.env' })).shared[0].version, 2);
  answers.length = 0;
  await a.act('pull', { rel: '.env' });
  assert.deepEqual(JSON.parse(answers[0].text.slice(answers[0].text.indexOf('{'))), { added: 1, changed: 0, removed: 0 });
  assert.equal(fs.readFileSync(path.join(a.root, '.env'), 'utf8'), `${SECRET}\nNEW=1\n`);

  // A removes B: the next look makes a new key for A alone and encrypts the file again; B can't read any more.
  const genBefore = api.gen;
  await a.act('remove', { device: b.id });
  assert.equal(api.rotate, true);
  v = await a.act('state');
  assert.equal(api.gen, genBefore + 1);
  assert.equal(api.rotate, false);
  assert.equal(api.files.get('.env').gen, api.gen);
  assert.notEqual(v.teamCode, bv.teamCode);
  fs.rmSync(path.join(a.root, '.env'));
  assert.ok((await a.act('pull', { rel: '.env' })).pulled);
  assert.equal(fs.readFileSync(path.join(a.root, '.env'), 'utf8'), `${SECRET}\nNEW=1\n`);
  assert.equal((await b.act('state')).stage, 'join');

  // A tampered file is refused, not written.
  const f = api.files.get('.env');
  const ct = Buffer.from(f.ct, 'base64');
  ct[ct.length - 1] ^= 1;
  f.ct = ct.toString('base64');
  fs.writeFileSync(path.join(a.root, '.env'), 'OTHER=1\n');
  assert.equal((await a.act('pull', { rel: '.env' })).error, 'decrypt');
  assert.equal(fs.readFileSync(path.join(a.root, '.env'), 'utf8'), 'OTHER=1\n');

  // A path out of the project is never made.
  assert.throws(() => envFiles.create('../.env', a.root), /notAllowed/);
  assert.throws(() => envFiles.create('missing/.env', a.root), /notAllowed/);
  assert.throws(() => envFiles.create('.env', a.root), /conflict/);

  // The stand-in never saw the secret.
  assert.ok(!api.seen.join('\n').includes('sk-live'), 'only ciphertext leaves the PC');
  for (const p of [a, b]) fs.rmSync(p.root, { recursive: true, force: true });
  console.log('envshare: ok');
})().catch((e) => {
  console.error(e);
  process.exit(1);
});


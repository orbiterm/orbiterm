'use strict';
// Shared env files (docs/env-share.md; the API's envshare.ts): the env view's Team page, in the main process (the Mac's
// EnvShare.swift). People who can push to the same GitHub repo share its env files end to end encrypted (envcrypto.js).
// This PC's private key is kept sealed by Windows for this user (safeStorage); the team key is opened for each action
// and never kept, never sent to a page. What a file holds goes only to the folder's file or, encrypted, to the API: never
// to a page, a log or an error's text. A page names a computer or a file; everything else is looked up again here.
const crypto = require('node:crypto');
const ec = require('./envcrypto');

const KNOWN = ['offline', 'not_member', 'not_approved', 'github_link_required', 'github_unavailable', 'conflict', 'stale_key', 'too_big',
  'too_many', 'bad_path', 'no_device', 'exists', 'no_team_key', 'not_pending', 'stale'];
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const b64 = (s) => Buffer.from(String(s || ''), 'base64');

/** How many variables a pull adds, changes and removes (names and values aren't shown). */
function difference(a, b, parse) {
  const pairs = (t) => new Map(parse(t).filter((l) => l.kind === 'pair' && l.enabled).map((l) => [l.key, l.value]));
  const x = pairs(a), y = pairs(b);
  let added = 0, changed = 0, removed = 0;
  for (const [k, v] of y) if (!x.has(k)) added++; else if (x.get(k) !== v) changed++;
  for (const k of x.keys()) if (!y.has(k)) removed++;
  return { added, changed, removed };
}

/**
 * `call(method, path, body)`: cloud.appCall. `keys`: { load(): Buffer|null, save(Buffer) } (sealed by Windows).
 * `remoteOf(root)`: the folder's origin URL or ''. `parseRemote`: gitship.js's. `envFiles`: envfiles.js. `native`: the
 * env helper for saves. `openExternal(url)`, `ask(page, { title, text, ok })` → true when confirmed, `t` the strings.
 */
function createEnvShare({ call, keys, remoteOf, parseRemote, envFiles, native = null, openExternal, ask, t }) {
  let registered = false;
  let deviceKey = null;

  async function myKey() {
    if (deviceKey) return deviceKey;
    let k = await keys.load();
    if (!k || k.length !== 32) {
      k = ec.newDeviceKey().priv;
      await keys.save(k);
    }
    deviceKey = k;
    return k;
  }
  const failed = (r) => {
    const e = r && typeof r.error === 'string' ? r.error : null;
    if (!e) return null;
    return { error: e, words: KNOWN.includes(e) ? t(`env.team.err.${e}`) : t('env.team.err.failed', { code: e }) };
  };

  async function repoOf(root) {
    const r = parseRemote('origin', String((await remoteOf(root)) || '').trim());
    return r.kind === 'github' && r.owner && r.repo ? `${r.owner}/${r.repo}` : null;
  }

  /** The team as the API has it now, with the current team key opened when this PC is in it. */
  async function look(root) {
    const repo = await repoOf(root);
    if (!repo) return { stage: 'noRepo' };
    const priv = await myKey();
    if (!registered) {
      const r = await call('PUT', 'v1/env/device', { pub: ec.publicOf(priv).toString('base64') });
      if (r && r.error === 'offline') return { stage: 'offline', repo };
      const f = failed(r);
      if (f) return { ...f, stage: 'offline', repo };
      registered = true;
    }
    const s = await call('GET', `v1/env/state?repo=${encodeURIComponent(repo)}`);
    if (s && s.error === 'offline') return { stage: 'offline', repo };
    const f = failed(s);
    if (f) return { ...f, stage: 'offline', repo };
    const v = { repo, fingerprint: ec.fingerprint(ec.publicOf(priv)), expiresAt: s.member ? s.member.expiresAt : null };
    if (!s.linked) return { ...v, stage: 'unlinked' };
    if (!s.member || s.member.expired || !s.repo) return { ...v, stage: 'verify', expired: !!(s.member && s.member.expired) };
    const team = {
      ...v,
      id: s.repo.id, gen: s.repo.gen, rotate: s.repo.rotate, deviceId: s.device.id,
      devices: (s.devices || []).filter((d) => UUID.test(d.id) && b64(d.pub).length === 32).map((d) => ({
        id: d.id, name: d.account?.name || '?', login: d.account?.login || '', pub: b64(d.pub), approved: d.state === 'approved', me: !!d.me,
      })),
      shared: (s.files || []).map((x) => ({ path: x.path, version: x.version, by: x.by })),
    };
    if (!team.gen) return { ...team, stage: 'noKey' };
    if (s.device.state === 'pending') return { ...team, stage: 'pending' };
    if (s.device.state !== 'approved') return { ...team, stage: 'join' };
    const k = await call('GET', `v1/env/${team.id}/key`);
    const kf = failed(k);
    if (kf) return { ...team, ...kf, stage: 'join' };
    try {
      team.key = ec.unwrap(b64(k.box), priv, b64(k.from?.pub), { repo: team.id, gen: k.gen, to: team.deviceId, from: k.from?.device });
      team.keyGen = k.gen;
    } catch {
      return { ...team, stage: 'join', error: 'unwrap', words: t('env.team.err.unwrap') };
    }
    team.teamCode = ec.teamCode(team.id, team.keyGen, team.key);
    return { ...team, stage: 'team' };
  }

  /** Someone left: a new team key for the computers still in, every file encrypted again under it, all in one call. */
  async function rotate(root, team) {
    for (let i = 0; i < 2; i++) {
      const r = await call('GET', `v1/env/${team.id}/files`);
      const f = failed(r);
      if (f) return f;
      const next = team.gen + 1, k = crypto.randomBytes(32), priv = await myKey();
      const files = [];
      for (const x of r.files || []) {
        let plain;
        try {
          plain = ec.decryptFile(team.key, b64(x.ct), { repo: team.id, gen: x.gen, path: x.path, version: x.version });
        } catch {
          return { error: 'decrypt', words: t('env.team.err.decrypt') };
        }
        files.push({ path: x.path, ct: ec.encryptFile(k, plain, { repo: team.id, gen: next, path: x.path, version: x.version + 1 }).toString('base64') });
      }
      const boxes = team.devices.filter((d) => d.approved).map((d) => ({
        device: d.id, box: ec.wrap(k, priv, d.pub, { repo: team.id, gen: next, to: d.id, from: team.deviceId }).toString('base64'),
      }));
      const res = await call('POST', `v1/env/${team.id}/rotate`, { gen: next, boxes, files });
      if (!res || !res.error) return { notice: t('env.team.rotated') };
      // Someone else changed the team meanwhile: looked at again, once.
      if (!['devices', 'files', 'stale'].includes(res.error)) return failed(res);
      team = await look(root);
      if (team.stage !== 'team' || !team.rotate) return {};
    }
    return {};
  }

  /** What the page shows: no key, no public key, no value. `local`: the env files the folder has (envfiles.discover). */
  function view(team, local) {
    const here = new Set(local.map((f) => f.rel));
    const out = { stage: team.stage, repo: team.repo || null, fingerprint: team.fingerprint || '', expiresAt: team.expiresAt || null, expired: !!team.expired };
    if (team.error) Object.assign(out, { error: team.error, words: team.words });
    if (team.stage === 'team') {
      out.teamCode = team.teamCode;
      out.devices = team.devices.map((d) => ({ id: d.id, name: d.name, login: d.login, fingerprint: ec.fingerprint(d.pub), approved: d.approved, me: d.me }));
      out.shared = team.shared.map((s) => ({ ...s, here: here.has(s.path) }));
      out.free = local.filter((f) => f.kind !== 'envrc' && !team.shared.some((s) => s.path === f.rel)).map((f) => f.rel);
    }
    return out;
  }

  /** One page action; answers what the page shows next (with `notice` or `error`/`words` when there's something to say). */
  async function handle(root, q, page) {
    const local = (await envFiles.discover(root)).files;
    let team = await look(root);
    const done = async (extra = {}) => ({ ...view(await look(root), (await envFiles.discover(root)).files), ...extra });
    const act = String(q.action || 'state');
    if (act === 'state') {
      if (team.stage === 'team' && team.rotate) {
        const r = await rotate(root, team);
        return done(r);
      }
      return view(team, local);
    }
    if (act === 'verify') {
      if (!team.repo) return view(team, local);
      const r = await call('POST', 'v1/env/verify', { repo: team.repo });
      const f = failed(r);
      if (f) return { ...view(team, local), ...f };
      let u;
      try {
        u = new URL(r.url);
      } catch {}
      if (u && u.protocol === 'https:' && u.hostname === 'github.com') openExternal(u.href);
      return { ...view(team, local), waiting: true };
    }
    if (!team.id) return view(team, local);
    const priv = await myKey();
    const rid = team.id;
    let r;
    switch (act) {
      case 'start': {
        const box = ec.wrap(crypto.randomBytes(32), priv, ec.publicOf(priv), { repo: rid, gen: 1, to: team.deviceId, from: team.deviceId });
        r = await call('POST', `v1/env/${rid}/init`, { box: box.toString('base64') });
        break;
      }
      case 'join':
        r = await call('POST', `v1/env/${rid}/join`, {});
        break;
      case 'approve': {
        const d = team.stage === 'team' && team.devices.find((x) => x.id === q.device && !x.approved);
        if (!d) return done();
        const ok = await ask(page, { title: t('env.team.approve.title', { name: d.name, login: d.login }), text: t('env.team.approve.text', { fingerprint: ec.fingerprint(d.pub) }), ok: t('env.team.approve.ok') });
        if (!ok) return view(team, local);
        const box = ec.wrap(team.key, priv, d.pub, { repo: rid, gen: team.keyGen, to: d.id, from: team.deviceId });
        r = await call('POST', `v1/env/${rid}/approve`, { device: d.id, box: box.toString('base64'), gen: team.keyGen });
        break;
      }
      case 'remove': {
        const d = (team.devices || []).find((x) => x.id === q.device);
        if (!d) return done();
        const ok = d.me
          ? await ask(page, { title: t('env.team.leave.title'), text: t('env.team.leave.text'), ok: t('env.team.leave.ok') })
          : await ask(page, { title: t('env.team.remove.title', { name: d.name }), text: t('env.team.remove.text'), ok: t('env.team.remove.ok') });
        if (!ok) return view(team, local);
        r = await call('DELETE', `v1/env/${rid}/devices/${d.id}`, null);
        break;
      }
      case 'push': {
        if (team.stage !== 'team' || typeof q.rel !== 'string') return done();
        const base = team.shared.find((s) => s.path === q.rel)?.version || 0;
        if (base && !(await ask(page, { title: t('env.team.push.title', { path: q.rel }), text: t('env.team.push.text', { version: base }), ok: t('env.team.push.ok') }))) {
          return view(team, local);
        }
        let file;
        try {
          file = envFiles.readText(q.rel, root);
        } catch {
          return { ...view(team, local), error: 'unreadable', words: t('env.err.unreadable') };
        }
        const data = Buffer.concat([file.bom ? Buffer.from([0xef, 0xbb, 0xbf]) : Buffer.alloc(0), Buffer.from(file.text, 'utf8')]);
        const ct = ec.encryptFile(team.key, data, { repo: rid, gen: team.keyGen, path: q.rel, version: base + 1 });
        r = await call('PUT', `v1/env/${rid}/files`, { path: q.rel, base, gen: team.keyGen, ct: ct.toString('base64') });
        if (!failed(r)) return done({ notice: t('env.team.pushed', { path: q.rel }) });
        break;
      }
      case 'pull': {
        if (team.stage !== 'team' || typeof q.rel !== 'string') return done();
        const all = await call('GET', `v1/env/${rid}/files`);
        if (failed(all)) return { ...view(team, local), ...failed(all) };
        const x = (all.files || []).find((y) => y.path === q.rel);
        if (!x) return done();
        let plain;
        try {
          plain = ec.decryptFile(team.key, b64(x.ct), { repo: rid, gen: x.gen, path: x.path, version: x.version });
        } catch {
          return { ...view(team, local), error: 'decrypt', words: t('env.team.err.decrypt') };
        }
        const bom = plain[0] === 0xef && plain[1] === 0xbb && plain[2] === 0xbf;
        const text = plain.subarray(bom ? 3 : 0).toString('utf8');
        let here = null;
        try {
          here = envFiles.readText(q.rel, root);
        } catch {}
        if (here && here.text === text) return { ...view(team, local), notice: t('env.team.same', { path: q.rel }) };
        if (here) {
          const d = difference(here.text, text, envFiles.parse);
          if (!(await ask(page, { title: t('env.team.pull.title', { path: q.rel }), text: t('env.team.pull.text', d), ok: t('env.team.pull.ok') }))) return view(team, local);
        }
        try {
          if (!here) envFiles.create(q.rel, root);
          await envFiles.write(text, bom, q.rel, root, null, native);
        } catch (e) {
          return { ...view(team, local), error: 'write', words: t(e && e.code === 'notAllowed' ? 'env.team.err.noFolder' : 'env.err.failed') };
        }
        return done({ notice: t('env.team.pulled', { path: q.rel }), pulled: true });
      }
      case 'unshare': {
        const s = (team.shared || []).find((y) => y.path === q.rel);
        if (!s) return done();
        if (!(await ask(page, { title: t('env.team.unshare.title', { path: s.path }), text: t('env.team.unshare.text'), ok: t('env.team.unshare.ok') }))) return view(team, local);
        r = await call('DELETE', `v1/env/${rid}/files?path=${encodeURIComponent(s.path)}&base=${s.version}`, null);
        break;
      }
      default:
        return view(team, local);
    }
    return done(failed(r) || {});
  }

  return { handle };
}

module.exports = { createEnvShare, difference };

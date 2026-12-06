'use strict';
// Photos and videos sent with feedback (web/cloud.js, the feedback window), the Mac's FeedbackFiles.swift. The page asks for
// the app's file picker and gets back what each file is (name, size, type, kind) under an opaque ref: the path stays here.
// On send the API checks the list and signs one upload per file, the bytes go straight to the storage from here (as a shared
// note's files, attachments.js), and the API looks at what arrived. Nothing here logs a file's bytes or the feedback's text.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const i18n = require('./i18n');
const { cleanName } = require('./attachments');

const MB = 1024 * 1024;
// The API's limits (a photo, a video; files and videos per feedback), checked here first so a file that can't go is said
// at once, before anything is sent.
const LIMIT = { image: 10 * MB, video: 50 * MB };
const MAX_FILES = 4;
const MAX_VIDEOS = 1;
// The only types taken, by extension; the first bytes must agree.
const TYPES = {
  png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp', gif: 'image/gif',
  mp4: 'video/mp4', mov: 'video/quicktime', webm: 'video/webm',
};
const HEAD = 16;

const kindOf = (mime) => (mime.startsWith('video/') ? 'video' : 'image');
const ext = (name) => path.extname(String(name || '')).slice(1).toLowerCase();
const at = (b, off, s) => b.length >= off + s.length && b.toString('latin1', off, off + s.length) === s;

/** Whether the first bytes are the type `mime` says. */
function magicOk(mime, b) {
  switch (mime) {
    case 'image/png':
      return b.length >= 8 && b.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
    case 'image/jpeg':
      return b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff;
    case 'image/webp':
      return at(b, 0, 'RIFF') && at(b, 8, 'WEBP');
    case 'image/gif':
      return at(b, 0, 'GIF87a') || at(b, 0, 'GIF89a');
    case 'video/mp4':
      return at(b, 4, 'ftyp');
    case 'video/quicktime':
      // Old QuickTime files start with an atom other than ftyp.
      return ['ftyp', 'moov', 'mdat', 'wide', 'free'].some((a) => at(b, 4, a));
    case 'video/webm':
      return b.length >= 4 && b[0] === 0x1a && b[1] === 0x45 && b[2] === 0xdf && b[3] === 0xa3;
    default:
      return false;
  }
}

/** A file as the API will take it: { mime, kind }, or { error: 'bad_type' | 'empty' | 'too_big', kind?, limit? }. */
function check(name, size, head) {
  const mime = TYPES[ext(name)];
  if (!mime) return { error: 'bad_type' };
  const kind = kindOf(mime);
  if (!size) return { error: 'empty' };
  if (size > LIMIT[kind]) return { error: 'too_big', kind, limit: LIMIT[kind] };
  if (!magicOk(mime, head)) return { error: 'bad_type' };
  return { mime, kind };
}

/** Whether one more file of `kind` fits beside `have` (kinds already added): ≤ 4 files, ≤ 1 video. */
function fits(have, kind) {
  if (have.length >= MAX_FILES) return false;
  return kind !== 'video' || have.filter((k) => k === 'video').length < MAX_VIDEOS;
}

/** cloud: cloud.js ({ appCall }). fetch: Electron's net.fetch (the PUT to the storage). dialog: Electron's. parent(sender). */
function createFeedbackFiles({ cloud, fetch: fetcher, dialog, parent }) {
  // ref → { path, name, size, mime, kind }: the files picked for the feedback window, until it's sent or one is removed.
  const refs = new Map();
  const known = (list) => (Array.isArray(list) ? list.filter((r) => typeof r === 'string' && refs.has(r)) : []);

  async function readHead(p) {
    const fh = await fs.promises.open(p, 'r');
    try {
      const b = Buffer.alloc(HEAD);
      const { bytesRead } = await fh.read(b, 0, HEAD, 0);
      return b.subarray(0, bytesRead);
    } finally {
      await fh.close();
    }
  }

  // The picker, then each file's size and first bytes (nothing else is read until it's sent). `have`: the refs already in the
  // window, for the count. { files: [{ ref, name, size, mime, kind }], errors: [{ error, name, kind?, limit? }] }.
  async function pick(sender, have) {
    const win = parent ? parent(sender) : null;
    const options = {
      title: i18n.t('cloud.feedback.pick'),
      buttonLabel: i18n.t('attach.pick.add'),
      properties: ['openFile', 'multiSelections'],
      filters: [{ name: i18n.t('cloud.feedback.pickKinds'), extensions: Object.keys(TYPES) }],
    };
    const r = win && !win.isDestroyed() ? await dialog.showOpenDialog(win, options) : await dialog.showOpenDialog(options);
    if (r.canceled || !Array.isArray(r.filePaths)) return { files: [], errors: [] };
    const kinds = known(have).map((x) => refs.get(x).kind);
    const files = [];
    const errors = [];
    for (const p of r.filePaths.slice(0, 20)) {
      const name = cleanName(path.basename(p));
      let c;
      try {
        const st = await fs.promises.stat(p);
        c = check(name, st.size, st.size ? await readHead(p) : Buffer.alloc(0));
        if (!c.error) c.size = st.size;
      } catch {
        c = { error: 'read' };
      }
      if (!c.error && !fits(kinds, c.kind)) c = { error: 'too_many_files' };
      if (c.error) {
        errors.push({ ...c, name });
        continue;
      }
      const ref = crypto.randomUUID();
      refs.set(ref, { path: p, name, size: c.size, mime: c.mime, kind: c.kind });
      kinds.push(c.kind);
      files.push({ ref, name, size: c.size, mime: c.mime, kind: c.kind });
    }
    return { files, errors };
  }

  // The feedback with its files: POST v1/feedback with what each is, a PUT of each to the address it signed, then each one's
  // done. { ok, failed } (failed: files that didn't make it after the feedback itself was taken) or the API's { error, ... }.
  async function send(body, list) {
    if (typeof body !== 'string') return { error: 'bad_request' };
    const picked = known(list).map((r) => refs.get(r));
    if (!picked.length || picked.length !== (Array.isArray(list) ? list.length : 0)) return { error: 'read' };
    const kinds = [];
    const datas = [];
    for (const f of picked) {
      let d;
      try {
        d = await fs.promises.readFile(f.path);
      } catch {
        return { error: 'read', name: f.name };
      }
      // Changed since it was picked: checked again as it is now.
      const c = check(f.name, d.length, d.subarray(0, HEAD));
      if (c.error) return { ...c, name: f.name };
      if (!fits(kinds, c.kind)) return { error: 'too_many_files' };
      kinds.push(c.kind);
      datas.push({ data: d, name: f.name, mime: c.mime, sha: crypto.createHash('sha256').update(d).digest('hex') });
    }
    const m = await cloud.appCall('POST', 'v1/feedback', { body, files: datas.map((x) => ({ name: x.name, size: x.data.length, mime: x.mime, sha256: x.sha })) });
    if (!m || typeof m !== 'object') return { error: 'offline' };
    if (typeof m.error === 'string') return m;
    // The feedback is in: from here a failed file is counted, not sent again with the text.
    for (const r of list) refs.delete(r);
    const signed = Array.isArray(m.files) ? m.files : [];
    let failed = 0;
    for (let i = 0; i < datas.length; i++) {
      if (!(await upload(signed[i], datas[i].data))) failed++;
    }
    return { ok: true, failed };
  }

  // One file to the storage at the address the API signed (the files come back in the order they were sent), then done.
  async function upload(s, data) {
    if (!s || typeof s !== 'object' || typeof s.id !== 'string' || !/^[0-9a-f-]{36}$/i.test(s.id) || typeof s.url !== 'string' || !s.headers || typeof s.headers !== 'object') return false;
    let url;
    try {
      url = new URL(s.url);
    } catch {
      return false;
    }
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return false;
    const headers = {};
    for (const [k, v] of Object.entries(s.headers)) if (typeof v === 'string' && k.toLowerCase() !== 'content-length') headers[k] = v;
    try {
      const res = await fetcher(url.href, { method: 'PUT', headers, body: data, redirect: 'error', signal: AbortSignal.timeout(300_000) });
      if (res.status < 200 || res.status >= 300) return false;
    } catch {
      return false;
    }
    const done = await cloud.appCall('POST', `v1/feedback/files/${s.id.toLowerCase()}/done`, {});
    return !!done && typeof done === 'object' && typeof done.error !== 'string';
  }

  const handles = (type) => type === 'fbkPick' || type === 'fbkSend' || type === 'fbkDrop';

  /** The feedback window's file messages; every one answers. `sender` picks the picker's window. */
  async function handle(body, sender) {
    switch (body.type) {
      case 'fbkPick':
        return pick(sender, body.have);
      case 'fbkSend':
        return send(body.body, body.refs);
      case 'fbkDrop':
        for (const r of known(body.refs)) refs.delete(r);
        return { ok: true };
      default:
        return { error: 'unknown request' };
    }
  }

  return { handles, handle };
}

module.exports = { createFeedbackFiles, check, fits, magicOk, LIMIT, MAX_FILES, MAX_VIDEOS };

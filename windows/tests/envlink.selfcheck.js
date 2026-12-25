'use strict';
// "Use theirs" in the env link window writes over the names it showed and no other (envsync.js): not one that comes
// later in a file the window never listed, nor one added to a listed file since. The API is a stand-in.
//   node tests/envlink.selfcheck.js
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { createEnvSync } = require('../src/envsync');

let failed = 0;
const check = (ok, what) => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
};
const ME = '11111111-1111-4111-8111-111111111111', FRIEND = '22222222-2222-4222-8222-222222222222', ID = '33333333-3333-4333-8333-333333333333';
const K = (p, n) => `${p}\u0001${n}`;
const W = fs.mkdtempSync(path.join(fs.realpathSync.native(os.tmpdir()), 'orb-env-'));
const until = async (ok, ms = 8000) => {
  for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 50))) if (ok()) return true;
  return false;
};

(async () => {
  const root = path.join(W, 'proj');
  fs.mkdirSync(root);
  cp.execFileSync('git', ['-C', root, 'init', '-q'], { windowsHide: true });
  const file = (n) => fs.readFileSync(path.join(root, n), 'utf8');
  fs.writeFileSync(path.join(root, '.env'), 'PICKED=mine\nKEPT=mine\nSINCE=mine\n');
  fs.writeFileSync(path.join(root, '.env.production'), 'STRIPE=mine\n');
  let seq = 1, vars = [];
  const files = [];
  const put = (p, n, value) => {
    seq++;
    if (!files.includes(p)) files.push(p);
    vars.push({ path: p, name: n, value, enabled: true, version: 1, seq, deleted: false, by: FRIEND });
  };
  const call = async (method, p, body) => {
    if (method === 'POST' && p.endsWith('/changes')) return { results: body.changes.map((c) => ({ status: 'applied', version: c.base + 1 })) };
    if (p === 'v1/social') return { me: { id: ME }, friends: [] };
    if (p === 'v1/account') return { signedIn: true };
    if (p === 'v1/env/shares') return { shares: [{ id: ID, title: 'x', owner: { id: FRIEND, name: 'F' }, members: [{ id: ME, name: 'me' }], files: files.map((f) => ({ path: f, addedBy: FRIEND })), vars: vars.length, seq }] };
    if (p.includes('/changes?since=')) return { seq, files: files.map((f) => ({ path: f })), vars: vars.filter((v) => v.seq > Number(p.split('since=')[1])) };
    return {};
  };
  put('.env', 'PICKED', 'theirs');
  put('.env', 'KEPT', 'theirs');
  put('gone/.env', 'B', '1'); // its folder isn't here: the link goes on waiting for it
  const E = createEnvSync();
  try {
    E.init({ call, dataDir: path.join(W, 'data') });
    E.refreshAll();
    await until(() => E.share?.(ID) || E.shares?.length, 1500);
    put('.env', 'SINCE', 'theirs'); // between the window's list and the click
    E.link(ID, root, { auto: false, link: true, mine: new Set([K('.env', 'KEPT')]), theirs: new Set([K('.env', 'PICKED')]), danger: new Set() });
    check(await until(() => file('.env').includes('PICKED=theirs')), 'a name picked as theirs is written');
    check(file('.env').includes('KEPT=mine'), 'a name kept is kept');
    check(file('.env').includes('SINCE=mine') && !!E.localState(ID, root)['.env']?.SINCE?.conflict, 'a name added since the window is a conflict');
    put('.env.production', 'STRIPE', 'theirs');
    put('.env.production', 'NEW', '1');
    E.refreshAll();
    check(await until(() => file('.env.production').includes('NEW=1')), 'a file shared later is still synced');
    check(file('.env.production').includes('STRIPE=mine') && !!E.localState(ID, root)['.env.production']?.STRIPE?.conflict, 'and its different value is a conflict, not written over');
  } catch (e) {
    check(false, e.stack);
  } finally {
    E.stop();
    fs.rmSync(W, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  console.log(failed ? `${failed} FAILED` : 'all passed');
  process.exit(failed ? 1 : 0);
})();

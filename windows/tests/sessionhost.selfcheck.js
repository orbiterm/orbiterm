'use strict';
// The app talks to its own session host only (sessionhost.js greet, host.cs Identity). Windows only: it compiles the
// real host into a temp folder and uses pipe names of its own, never the app's.
//   node tests/sessionhost.selfcheck.js
if (process.platform !== 'win32') {
  console.log('skipped: Windows only');
  process.exit(0);
}
const cp = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const net = require('net');
const os = require('os');
const path = require('path');
const { openHost, hostKey } = require('../src/sessionhost');

let failed = 0;
const check = (ok, what) => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
};
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'orb-host-'));
const source = path.join(__dirname, '..', 'src', 'host.cs');
const name = (n) => `orb-check-${n}-${crypto.randomBytes(6).toString('hex')}`;
const pids = [];

// Someone else's program on the pipe, answering `hello` with `extra`.
function squat(pipe, extra) {
  const got = [];
  const srv = net.createServer((s) => {
    s.on('error', () => {});
    let b = '';
    s.on('data', (d) => {
      b += d;
      for (let i; (i = b.indexOf('\n')) >= 0; b = b.slice(i + 1)) {
        const m = JSON.parse(b.slice(0, i));
        got.push(m.t);
        if (m.t === 'hello') s.write(JSON.stringify({ t: 'hello', rid: m.rid, v: 1, end: 1, ...extra }) + '\n');
      }
    });
  });
  return new Promise((r) => srv.listen(`\\\\.\\pipe\\${pipe}`, () => r({ got, close: () => srv.close() })));
}
const refused = (n) => openHost({ name: n, dir, source }).then((l) => (l.close(), false), () => true);

(async () => {
  try {
    const own = name('own');
    const link = await openHost({ name: own, dir, source });
    pids.push((await link.request({ t: 'hello' })).pid);
    check(true, 'the real host is accepted');
    let out = '';
    link.on('data', (id, d) => (out += d));
    const cmd = `"${path.join(process.env.SystemRoot, 'System32', 'cmd.exe')}" /d /k echo MARK-%ORB_CHECK%`;
    const r = await link.request({ t: 'spawn', id: 'a', cmd, cwd: dir, env: { ...process.env, ORB_CHECK: 'yes' }, cols: 80, rows: 24 });
    for (let i = 0; i < 50 && !out.includes('MARK-yes'); i++) await new Promise((s) => setTimeout(s, 100));
    check(r.t === 'spawned' && out.includes('MARK-yes'), 'a terminal runs in it');
    link.close();
    const again = await openHost({ name: own, dir, source });
    const list = await again.request({ t: 'list' });
    check(list.sessions.length === 1, 'and is still there after the app comes back');
    // A host from before the signature is known by its process.
    const exe = fs.readdirSync(dir).map((f) => path.join(dir, f)).find((f) => f.endsWith('.exe'));
    const owner = (n) => new Promise((ok) => cp.execFile(exe, [n, '--owner'], { windowsHide: true }, (e) => ok(e ? e.code : 0)));
    check((await owner(own)) === 0, "an older host of this user's is known by its process");
    again.send({ t: 'end', id: 'a' });
    again.close();

    const plain = name('plain'), forged = name('forged'), mute = name('old');
    const a = await squat(plain, {}), b = await squat(forged, { mac: '0'.repeat(64) }), c = await squat(mute, { mac: 'zz' });
    const [ra, rb, rc] = await Promise.all([refused(plain), refused(forged), refused(mute)]);
    check(ra && rb && rc, "another program on the pipe is refused, with no signature, a wrong one or a broken one");
    check([a, b, c].every((s) => s.got.every((t) => t === 'hello')), 'and nothing but the hello reached it');
    for (const s of [a, b, c]) s.close();

    // The host leaves a name that's taken: next to the other pipe, the app could reach either.
    const taken = name('taken'), other = await squat(taken, {});
    const host = cp.spawn(exe, [taken, '--host'], { cwd: dir, stdio: 'ignore', windowsHide: true });
    const code = await new Promise((r) => (host.on('exit', r), setTimeout(r, 8000, 'still running')));
    if (code === 'still running') host.kill();
    check(code === 1, `the host doesn't start beside a pipe of the same name (${code})`);
    other.close();
    // And keeps its own: nobody gets the name while its clients come and go.
    const held = name('held');
    const keeper = await openHost({ name: held, dir, source });
    const pid = (await keeper.request({ t: 'hello' })).pid;
    pids.push(pid);
    keeper.close();
    const take = () => new Promise((r) => {
      const srv = net.createServer();
      srv.on('error', () => r(false));
      srv.listen(`\\\\.\\pipe\\${held}`, () => srv.close(() => r(true)));
    });
    const visit = () => new Promise((r) => {
      const s = net.connect(`\\\\.\\pipe\\${held}`, () => s.destroy());
      s.on('error', () => {});
      s.on('close', r);
    });
    let got = 0;
    for (let i = 0; i < 200; i++) {
      const v = visit();
      for (let j = 0; j < 5; j++) got += await take();
      await v;
    }
    check(got === 0, `its name is never free while it runs (${got} of 1000 tries)`);
    const back = await openHost({ name: held, dir, source });
    const now = (await back.request({ t: 'hello' })).pid;
    if (now !== pid) pids.push(now);
    check(now === pid, 'and clients that leave at once do not end it');
    back.close();
    const k = hostKey(dir);
    check(/^[0-9a-f]{64}$/.test(k) && hostKey(dir) === k, 'the key is kept');
  } catch (e) {
    check(false, e.stack);
  } finally {
    for (const pid of pids) try { process.kill(pid); } catch {}
    await new Promise((r) => setTimeout(r, 300));
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  console.log(failed ? `${failed} FAILED` : 'all passed');
  process.exit(failed ? 1 : 0);
})();

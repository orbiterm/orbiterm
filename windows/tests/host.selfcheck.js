'use strict';
// The session host itself (src/host.cs, compiled and started as the app does it, sessionhost.js), on Windows only:
//  - an app that asked for it (Settings' "end the background sessions when the app closes", "policy") and goes without
//    quitting takes its sessions with it;
//  - one that turned it off (a plain quit) leaves them running;
//  - a session no app is connected to, with nothing typed or printed, is ended after the orphan time (four hours; here
//    ATL_HOST_ORPHAN_MS, 3 s);
//  - output a client never reads past 16 MB lets that client go (the app's line), not the session.
//   node tests/host.selfcheck.js
const fs = require('fs');
const net = require('net');
const os = require('os');
const path = require('path');

if (process.platform !== 'win32') {
  console.log('skipped: the session host runs on Windows only');
  process.exit(0);
}

process.env.ATL_HOST_ORPHAN_MS = '3000';
const { openHost } = require('../src/sessionhost');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const NAME = `atl-host-selfcheck-${process.pid}`;
const DIR = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'atl-host-')));
const HOST = { name: NAME, dir: DIR, source: path.join(__dirname, '..', 'src', 'host.cs') };
const CMD = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'cmd.exe');
const env = { ...process.env };

const open = () => openHost(HOST);
const ids = async (l) => ((await l.request({ t: 'list' })).sessions || []).map((s) => s.id);
const spawn = async (l, id, cmd = `"${CMD}" /k`) => l.request({ t: 'spawn', id, cmd, cwd: DIR, env, cols: 80, rows: 24 });
// Whether `id` is gone within `ms`, looked at over a fresh line each time (that line keeps the host from being alone).
async function goneWithin(id, ms) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const l = await open();
    const there = (await ids(l)).includes(id);
    l.close();
    if (!there) return true;
    await sleep(500);
  }
  return false;
}

(async () => {
  // 1. A drop with the policy on: the session goes with the app's line.
  let l = await open();
  l.send({ t: 'policy', endOnDrop: true });
  let r = await spawn(l, 'drop');
  check(r.t === 'spawned', 'a session starts in the host');
  l.close();
  await sleep(300);
  check(await goneWithin('drop', 8000), 'an app that asked for it, gone without quitting, takes its session with it');

  // 2. The policy turned off (a plain quit): the session stays for the next launch.
  l = await open();
  l.send({ t: 'policy', endOnDrop: true });
  r = await spawn(l, 'keep');
  l.send({ t: 'policy', endOnDrop: false });
  l.close();
  await sleep(300);
  l = await open();
  check((await ids(l)).includes('keep'), 'after a plain quit the session is still running');

  // 3. Output nobody reads: past 16 MB waiting, the reader is let go; the session runs on. A second line stays connected
  // meanwhile (the host isn't alone, so nothing is an orphan); a paused socket can't see its end until it reads again.
  const watcher = await open();
  r = await spawn(l, 'flood', `"${CMD}" /c "for /l %i in (1,1,400000) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"`);
  check(r.t === 'spawned', 'a session that prints a lot starts');
  l.sock.pause();
  await sleep(25000);
  const closed = new Promise((res) => l.once('close', () => res(true)));
  l.sock.resume();
  const dropped = await Promise.race([closed, sleep(15000).then(() => false)]);
  check(dropped, 'a line that stops reading is let go once 16 MB wait for it');
  check((await ids(watcher)).includes('keep'), 'and the sessions are not ended with it');
  watcher.request({ t: 'kill', id: 'flood' });
  watcher.close();

  // 4. No app at all: the session with nothing going on is ended after the orphan time (3 s here), then the host goes.
  await sleep(500);
  const t0 = Date.now();
  // Looked at without a line of its own most of the time: one open makes the host not alone.
  await sleep(6500);
  l = await open();
  const left = await ids(l);
  l.close();
  check(!left.includes('keep'), `with no app connected, the idle session is ended after the orphan time (${Date.now() - t0} ms)`);
  // The host ends 20 s after it has nothing (Linger): its pipe is gone.
  await sleep(26000);
  const pipeGone = await new Promise((res) => {
    const s = net.connect(`\\\\.\\pipe\\${NAME}`);
    s.once('connect', () => {
      s.destroy();
      res(false);
    });
    s.once('error', () => res(true));
  });
  check(pipeGone, 'and the host, with nothing left, goes by itself');

  fs.rmSync(DIR, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL ${e.stack || e}`);
  process.exit(1);
});

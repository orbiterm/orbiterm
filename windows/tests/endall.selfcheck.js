'use strict';
// terminals.js's endAll (File › Quit and End All Sessions, and a quit with Settings' "end the background sessions when the
// app closes") and endOnDrop (that setting, told to the session host): the host's sessions are ended, not left behind,
// the quit waits for them and no longer than 5 s, the host is told to keep the sessions on a plain quit or an update's
// restart, and an older host that can only kill is asked to kill. The session host and node-pty are stand-ins.
//   node tests/endall.selfcheck.js
const Module = require('module');
const { EventEmitter } = require('events');

// The host's line, as sessionhost.js's Link: what the app sends is kept; an "end" or "kill" ends the session a moment
// later unless `stuck`.
let links = [];
let canEnd = true;
let stuck = false;
class FakeLink extends EventEmitter {
  constructor() {
    super();
    this.sent = [];
    this.closed = false;
    this.canEnd = canEnd;
    links.push(this);
  }
  send(m) {
    this.sent.push(m);
    if ((m.t === 'end' || m.t === 'kill') && !stuck) setTimeout(() => this.emit('exit', m.id, 0), 30);
  }
  request(m) {
    this.sent.push(m);
    return Promise.resolve(m.t === 'spawn' ? { t: 'spawned', id: m.id, pid: 1000 + this.sent.length } : { t: 'list', sessions: [] });
  }
  close() {
    this.closed = true;
  }
}
const fakeHost = { openHost: () => Promise.resolve(new FakeLink()) };

const killed = [];
const fakePty = {
  spawn() {
    let exit = () => {};
    return {
      pid: 4242,
      onData() {},
      onExit(f) {
        const prev = exit;
        exit = (e) => {
          prev(e);
          f(e);
        };
      },
      kill() {
        killed.push(Date.now());
        setTimeout(() => exit({ exitCode: 0 }), 30);
      },
    };
  },
};
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  if (request === 'node-pty') return fakePty;
  if (request === './sessionhost') return fakeHost;
  return realLoad.call(this, request, ...rest);
};
const { createTerminals } = require('../src/terminals');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};
const HOST = { name: 'stand-in', dir: '.', source: '.' };
const sent = (l, t) => l.sent.filter((m) => m.t === t);

(async () => {
  // The setting on before the host answers: told as soon as the line is open.
  let exits = [];
  let t = createTerminals({ onData() {}, onExit: (id) => exits.push(id), host: HOST });
  t.endOnDrop(true);
  await t.spawn({ id: 'a' });
  await t.spawn({ id: 'b' });
  let l = links[0];
  check(t.persistent && !t.local('a'), 'the sessions run in the host');
  check(l.sent[0] && l.sent[0].t === 'policy' && l.sent[0].endOnDrop === true, 'the setting, turned on before the host answered, is its first word');
  t.endOnDrop(false);
  check(sent(l, 'policy').pop().endOnDrop === false, 'turned off, the host hears it at once');
  t.endOnDrop(true);

  // Quit and End All Sessions: every session ended gently, waited for, then the line let go with the host told to keep
  // nothing more of this app's (policy off: the quit is not a drop).
  let at = Date.now();
  await t.endAll();
  const took = Date.now() - at;
  check(sent(l, 'end').map((m) => m.id).sort().join() === 'a,b', 'each host session gets an end (hung up, not killed)');
  check(sent(l, 'kill').length === 0, 'none is killed outright');
  check(took < 1000, `the quit goes on once they have ended (${took} ms)`);
  check(exits.sort().join() === 'a,b' && !t.has('a') && !t.has('b'), 'their ends are told and they are gone');
  check(l.closed && l.sent[l.sent.length - 1].t === 'policy' && l.sent[l.sent.length - 1].endOnDrop === false, 'then the line closes, the policy turned off first');

  // A host that never answers holds the quit 5 s at most.
  stuck = true;
  t = createTerminals({ onData() {}, onExit() {}, host: HOST });
  await t.spawn({ id: 'c' });
  l = links[1];
  at = Date.now();
  await t.endAll();
  const held = Date.now() - at;
  check(held >= 4900 && held < 6500, `a session that never ends holds the quit 5 s at most (${held} ms)`);
  check(l.closed, 'and the line is let go all the same');
  stuck = false;

  // A plain quit (and an update's restart): the host keeps the sessions, whatever the setting said.
  t = createTerminals({ onData() {}, onExit() {}, host: HOST });
  t.endOnDrop(true);
  await t.spawn({ id: 'd' });
  l = links[2];
  await t.detachAll();
  check(sent(l, 'end').length === 0 && sent(l, 'kill').length === 0, 'a plain quit ends no host session');
  check(l.closed && sent(l, 'policy').pop().endOnDrop === false, 'and turns the policy off before the line closes');

  // An older host (no gentle end): asked to kill.
  canEnd = false;
  t = createTerminals({ onData() {}, onExit() {}, host: HOST });
  await t.spawn({ id: 'e' });
  l = links[3];
  await t.endAll();
  check(sent(l, 'kill').map((m) => m.id).join() === 'e', 'an older host is asked to kill');
  canEnd = true;

  // Terminals running in the app itself (no host): ended and waited for, as a quit does.
  killed.length = 0;
  exits = [];
  t = createTerminals({ onData() {}, onExit: (id) => exits.push(id), host: null });
  await t.spawn({ id: 'f' });
  await t.spawn({ id: 'g' });
  at = Date.now();
  await t.endAll();
  check(killed.length === 2 && exits.length === 2 && Date.now() - at < 1000, 'terminals in the app end and are waited for');
  // Without a host the setting has nothing to tell: it must not throw.
  t.endOnDrop(true);

  // Nothing running: no wait.
  t = createTerminals({ onData() {}, onExit() {}, host: null });
  at = Date.now();
  await t.endAll();
  check(Date.now() - at < 100, 'with none running the quit does not wait');

  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

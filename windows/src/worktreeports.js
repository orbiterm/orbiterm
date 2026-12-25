'use strict';
// A port of its own for each worktree (New Worktree, worktreenew.js), so that two dev servers don't fight over one: the
// terminals opened in that worktree get it as PORT. A port is only offered: the user ticks it, and may write another.
// One is free when nothing listens on it (Windows' own list, netstat.exe), this PC lets a program listen there (Hyper-V
// keeps ranges for itself) and no other worktree of the app has it, running or not.

const net = require('node:net');
const path = require('node:path');
const { execFile } = require('node:child_process');

const MIN = 1024, MAX = 65535;
const valid = (n) => Number.isInteger(n) && n >= MIN && n <= MAX;

/** The ports in `netstat -an`'s text something listens on: its far side is port 0, whatever the language of the rest. */
function parseListening(text) {
  const out = new Set();
  for (const m of String(text || '').matchAll(/^\s*TCP\s+\S*:(\d+)\s+\S*:0\s/gim)) out.add(Number(m[1]));
  return out;
}

function listening() {
  if (process.platform !== 'win32') return Promise.resolve(new Set());
  const exe = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'NETSTAT.EXE');
  return new Promise((resolve) => {
    execFile(exe, ['-an'], { windowsHide: true, timeout: 5000, maxBuffer: 8 << 20 }, (_e, out) => resolve(parseListening(out)));
  });
}

// Whether a program could listen on `port`: tried on this PC's own addresses only (any other would bring up Windows
// Firewall's question). An address this PC doesn't have (no IPv6) says nothing.
function canListen(port) {
  const one = (host) => new Promise((resolve) => {
    const s = net.createServer();
    s.once('error', (e) => resolve(e.code === 'EADDRNOTAVAIL' || e.code === 'EAFNOSUPPORT'));
    s.listen({ port, host, exclusive: true }, () => s.close(() => resolve(true)));
  });
  return one('127.0.0.1').then((ok) => ok && one('::1'));
}

/**
 * The first free port for a new worktree: 3110, 3120, … (room beside each for what a dev server opens next to its own),
 * then every one from 3101 up. `taken`: the ports of the app's other worktrees. Null when there is none.
 */
async function pickPort(taken = new Set(), { used = listening, can = canListen } = {}) {
  const busy = await used();
  const order = [];
  for (let p = 3110; p < 4000; p += 10) order.push(p);
  for (let p = 3101; p < 4000; p++) if (p % 10) order.push(p);
  for (const p of order) if (!taken.has(p) && !busy.has(p) && (await can(p))) return p;
  return null;
}

/** Whether `port` is free now: nothing listens there and it isn't another worktree's. */
async function isFree(port, taken = new Set(), { used = listening, can = canListen } = {}) {
  return valid(port) && !taken.has(port) && !(await used()).has(port) && can(port);
}

module.exports = { pickPort, isFree, valid, parseListening };

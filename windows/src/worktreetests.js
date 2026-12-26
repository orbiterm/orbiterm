'use strict';
// The merge check's test runs (mergecheck.js): the command the user wrote, in one worktree after another, only when they
// press the button. It runs in the shell the app's terminals open (so it means what it means there, a node of fnm's or
// nvm's included), out of sight, with a time limit, and can be stopped with everything it started. Its output is kept in
// memory only, the end of it, to be looked at in the sheet.

const path = require('node:path');
const { spawn } = require('node:child_process');
const { StringDecoder } = require('node:string_decoder');
const { shellFor } = require('./terminals');

const LIMIT = 10 * 60_000;
const KEEP = 256 * 1024;
const WIN = process.platform === 'win32';

// The command in the terminals' own shell, its profile read as there; nothing in it can ask a question. PowerShell reads
// what a program prints in the console's old code page unless told otherwise: ✓ and ş would come out as other letters.
function argsFor(command) {
  if (!WIN) return ['-ilc', command];
  return ['-NoLogo', '-NonInteractive', '-Command', `try { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false } catch {}; ${command}`];
}

/** What a program printed as plain text: no colours or cursor moves, a line drawn over again as it ended up. */
function plain(text) {
  return String(text)
    // eslint-disable-next-line no-control-regex
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b\[[0-?]*[ -/]*[@-~]|\x1b[ -/]*[0-~]/g, '')
    .replace(/\r+\n/g, '\n')
    .replace(/[^\n]*\r/g, '')
    .replace(/[^\P{Cc}\n\t]|\p{Cf}/gu, '');
}

/** `env(top)`: the environment for a run there. Runs wait for each other: one at a time. */
function createTestRuns({ env = () => process.env, limit = LIMIT } = {}) {
  const runs = new Map(); // worktree's folder -> { state, code, out, at, ms, sig, command }
  const queue = [];
  let gone = null; // settles once the last run's program has ended
  let now = null; // the one that runs: { top, halt(state) }

  function killTree(child) {
    if (!child || child.pid == null) return;
    if (WIN) {
      const exe = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'taskkill.exe');
      try {
        spawn(exe, ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' }).on('error', () => child.kill());
      } catch {
        child.kill();
      }
    } else {
      try {
        process.kill(-child.pid, 'SIGKILL');
      } catch {
        child.kill('SIGKILL');
      }
    }
  }

  async function one({ top, command, before, after }) {
    const r = { state: 'running', code: null, out: '', at: Date.now(), ms: 0, sig: null, command };
    runs.set(top, r);
    now = { top, halt: (state) => (r.state = state) };
    const sig = await before(top);
    // Stopped before it began.
    if (r.state !== 'running') return void (now = null);
    await new Promise((resolve) => {
      let child, timer = null, over = false;
      const decoder = new StringDecoder('utf8');
      const take = (d) => {
        r.out += typeof d === 'string' ? d : decoder.write(d);
        if (r.out.length > KEEP * 2) {
          r.out = r.out.slice(-KEEP);
          r.cut = true;
        }
      };
      const end = (state, code = null) => {
        if (over) return;
        over = true;
        clearTimeout(timer);
        r.state = state;
        r.code = code;
        r.ms = Date.now() - r.at;
        resolve();
      };
      try {
        child = spawn(shellFor().file, argsFor(command), { cwd: top, env: env(top), windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], detached: !WIN });
      } catch (e) {
        r.out = e.message;
        return end('error');
      }
      const halt = (state) => {
        killTree(child);
        end(state);
      };
      now = { top, halt };
      gone = new Promise((done) => {
        child.once('exit', done);
        child.once('error', done);
      });
      timer = setTimeout(() => halt('timeout'), limit);
      child.stdout.on('data', take);
      child.stderr.on('data', take);
      child.on('error', (e) => {
        take(e.message);
        end('error');
      });
      child.on('exit', (code) => {
        // What it printed last may still be on its way; something it left running may hold the pipes open.
        const t = setTimeout(() => end(code === 0 ? 'passed' : 'failed', code), 1000);
        child.on('close', () => {
          clearTimeout(t);
          end(code === 0 ? 'passed' : 'failed', code);
        });
      });
    });
    now = null;
    // Stopped: nothing to keep a mark for, and its folder may be about to go.
    if (r.state !== 'stopped') r.sig = await after(top, sig);
  }

  let going = false;
  let current = null; // the run under way, its git before and after included: { top, done }
  async function pump() {
    if (going) return;
    going = true;
    try {
      while (queue.length) {
        const job = queue.shift();
        current = { top: job.top, done: one(job) };
        await current.done.finally(() => (current = null));
      }
    } finally {
      going = false;
    }
  }

  return {
    /** Runs `command` in each of `tops`. `before(top)` and `after(top, before)`: what the result is about (its mark). */
    start(tops, command, before, after) {
      for (const top of tops) {
        const r = runs.get(top);
        if (r && (r.state === 'running' || r.state === 'waiting')) continue;
        runs.set(top, { state: 'waiting', code: null, out: '', at: 0, ms: 0, sig: null, command });
        queue.push({ top, command, before, after });
      }
      return pump();
    },
    /** Stops the one that runs and drops those that wait (all of them, or only `tops`). */
    stop(tops = null) {
      const mine = (top) => !tops || tops.includes(top);
      for (let i = queue.length - 1; i >= 0; i--) if (mine(queue[i].top)) runs.delete(queue.splice(i, 1)[0].top);
      if (now && mine(now.top)) now.halt('stopped');
    },
    /** Stops what runs in the folder `is` says yes to and waits for its program to be gone (the folder is to be deleted). */
    async release(is) {
      const run = current && is(current.top) ? current : null;
      this.stop([...runs.keys()].filter(is));
      if (run) await Promise.race([run.done.catch(() => {}).then(() => gone), new Promise((r) => setTimeout(r, 5000))]);
    },
    get(top) {
      const r = runs.get(top);
      return r ? { state: r.state, code: r.code, ms: r.state === 'running' ? Date.now() - r.at : r.ms, sig: r.sig, command: r.command } : null;
    },
    output: (top) => {
      const r = runs.get(top);
      return r ? { text: plain(r.out).slice(-KEEP / 4).trim(), cut: !!r.cut || r.out.length > KEEP / 4 } : { text: '', cut: false };
    },
    running: () => going,
  };
}

module.exports = { createTestRuns, plain };

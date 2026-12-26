'use strict';
// The merge check ("Check Merges…"): before finished worktrees are merged, which of a repo's worktrees would conflict
// with their base and with each other, and in which files, which are behind or hold uncommitted work, how the user's test
// command did in them, and an order to merge them in with its reason. It only tells: a merge stays the Merge sheet's
// (worktreeship.js), opened from a row. Everything is worked out from commits with `git merge-tree --write-tree`, which
// touches no working tree, no index and no branch; a merge that would come out clean is kept as a commit nothing points
// at (git clears those away), so that the next one is tried on top of it, as it will be.
//
//   const check = createMergeCheck({ git, settings, streamer, env, hooks });
//   check.open(folder, windowId)   the sheet, for the repo that folder is in
//   await check.handle(body)       the sheet's requests (shipCheck…)

const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { t } = require('./i18n');
const { createWorktreePrefs, validCommand, suggest } = require('./worktreeprefs');
const { createTestRuns } = require('./worktreetests');

// The worktrees compared with each other: every pair is a merge of its own to try.
const MOST = 16;
const AT_ONCE = 4;
// The tried merges' author and time: the same merge gives the same object, so looking again leaves nothing more behind.
const WHO = {
  GIT_AUTHOR_NAME: 'merge check', GIT_AUTHOR_EMAIL: 'merge-check@localhost', GIT_AUTHOR_DATE: '2000-01-01T00:00:00Z',
  GIT_COMMITTER_NAME: 'merge check', GIT_COMMITTER_EMAIL: 'merge-check@localhost', GIT_COMMITTER_DATE: '2000-01-01T00:00:00Z',
};

/** Runs `fn` over `list`, a few at once; the answers in the list's order. */
async function pool(list, fn) {
  const out = new Array(list.length);
  let i = 0;
  await Promise.all(Array.from({ length: Math.min(AT_ONCE, list.length) }, async () => {
    while (i < list.length) {
      const n = i++;
      out[n] = await fn(list[n], n);
    }
  }));
  return out;
}

/**
 * The order to merge `rows` in (those of one base): what conflicts with the base last (it has to be fixed first anyway),
 * then what conflicts with the fewest others, then finished work before work with uncommitted files, then the smaller
 * change. The one that goes second of a pair is the one to bring up to date, so it is the bigger of the two.
 */
function suggestOrder(rows) {
  const size = (r) => (r.add || 0) + (r.del || 0);
  const key = (r) => [r.conflicts.length ? 1 : 0, r.with.length, r.dirty > 0 ? 1 : 0, size(r)];
  return [...rows].sort((a, b) => {
    const x = key(a), y = key(b);
    for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return x[i] - y[i];
    return a.branch < b.branch ? -1 : a.branch > b.branch ? 1 : 0;
  });
}

function createMergeCheck({ git, settings, streamer, env, limit, hooks }) {
  const prefs = createWorktreePrefs({ settings, norm: git.norm });
  const runs = createTestRuns({ env, limit });
  const last = new Map(); // main folder -> what the last check found: { rows, bases, at }
  const busy = new Map(); // main folder -> the check under way
  let session = null; // the repo the sheet is open for: { main, windowId }

  // ---------- trying merges ----------

  /** One merge tried: { clean, tree } or { files } (what conflicts) or { problem } (git couldn't tell). */
  async function tryMerge(main, a, b, guards) {
    const r = await git.mergeTree(main, ['--name-only', '--no-messages', a, b], guards);
    if (r && r.status === 0) return { clean: true, tree: git.text(r.out.toString('utf8').split('\n')[0]) };
    if (r && r.status === 1) return { files: git.conflictFiles(r) };
    return { problem: git.said(r) };
  }
  // The commit that merge would make, pointed at by nothing. Null when it couldn't be written.
  async function commitOf(main, tree, a, b) {
    const r = await git.exec(main, ['commit-tree', tree, '-p', a, '-p', b, '-m', 'merge check'], { env: WHO, locks: true });
    return r && r.status === 0 ? git.text(r.out.toString('utf8')) : null;
  }

  // ---------- the check ----------

  async function look(main) {
    const guards = await git.repoGuards(main, { net: false });
    const list = (await git.worktreeList(main)).filter((w) => !git.same(w.path, main));
    git.forget();
    const rows = (await pool(list, async (w) => {
      const row = { top: w.path, folder: git.leaf(w.path), branch: w.branch || '', base: '', state: 'gone', ahead: 0, behind: 0, dirty: 0, add: 0, del: 0, files: 0, conflicts: [], with: [], head: w.head };
      if (!git.exists(w.path)) return row;
      const known = hooks.known(w.path);
      let s = await git.worktreeStatus(w.path, null, true, { gh: false });
      if (!s) return { ...row, state: 'unread' };
      s.pr = known && known.branch === s.branch ? known.pr : null;
      s = await git.revalidate(s);
      Object.assign(row, { top: s.top, branch: s.branch, base: s.base, ahead: s.ahead, behind: s.behind, dirty: s.dirty, add: s.add, del: s.del, files: s.files, head: s.localSha });
      const ph = git.phase(s);
      if (ph === 'detached' || ph === 'nothing' || ph === 'merged') row.state = ph;
      else if (!s.baseRev) row.state = 'nobase';
      else row.state = s.ahead > 0 ? 'ready' : 'uncommitted';
      if (ph === 'pr') row.pr = s.pr.number;
      row.baseRev = s.baseRev;
      return row;
    })).filter(Boolean);

    // The bases as commits: names can move while this looks.
    const bases = new Map();
    for (const r of rows) {
      if (!r.baseRev || bases.has(r.baseRev)) continue;
      bases.set(r.baseRev, await shaOf(main, r.baseRev));
    }
    const ready = rows.filter((r) => r.state === 'ready');
    const cut = Math.max(0, ready.length - MOST);
    for (const r of ready.slice(MOST)) r.state = 'over';
    const mine = ready.slice(0, MOST);
    if (!guards) for (const r of mine) r.problem = git.said(null);
    else {
      // With the base.
      const with_ = new Map(); // row -> the commit its merge into the base would be
      await pool(mine, async (r) => {
        const b = bases.get(r.baseRev);
        const m = b ? await tryMerge(main, b, r.head, guards) : { problem: git.said(null) };
        if (m.files) r.conflicts = m.files;
        else if (m.problem) r.problem = m.problem;
        else with_.set(r, await commitOf(main, m.tree, b, r.head));
      });
      // With each other: the second on top of the first's merge, or the two branches as they are when the base is already
      // in the way of one.
      const pairs = [];
      for (let i = 0; i < mine.length; i++) for (let j = i + 1; j < mine.length; j++) {
        const a = mine[i], b = mine[j];
        if (a.baseRev === b.baseRev && !a.problem && !b.problem) pairs.push([a, b]);
      }
      await pool(pairs, async ([a, b]) => {
        const m = await tryMerge(main, (with_.get(b) && with_.get(a)) || a.head, b.head, guards);
        if (!m.files) return;
        a.with.push({ top: b.top, files: m.files });
        b.with.push({ top: a.top, files: m.files });
      });
    }

    // The order, one group per base, tried one after another as the user would merge them.
    const groups = [];
    for (const rev of [...new Set(mine.map((r) => r.baseRev))]) {
      const order = suggestOrder(mine.filter((r) => r.baseRev === rev));
      const g = { base: order[0].base, rev, order: [] };
      let at = bases.get(rev);
      const merged = [];
      for (const r of order) {
        const step = { top: r.top, after: [], files: [] };
        g.order.push(step);
        if (r.conflicts.length || r.problem || !at) continue;
        const m = await tryMerge(main, at, r.head, guards);
        if (m.clean) {
          const c = await commitOf(main, m.tree, at, r.head);
          if (c) {
            at = c;
            merged.push(r);
          }
        } else if (m.files) {
          step.files = m.files;
          step.after = merged.filter((x) => r.with.some((w) => w.top === x.top)).map((x) => x.top);
        }
      }
      groups.push(g);
    }
    // A base that is itself one of these worktrees' branches takes its own work in first.
    const depth = (g, seen = []) => {
      const up = rows.find((r) => r.branch === g.base && r.state === 'ready');
      const next = up && groups.find((x) => x.rev === up.baseRev);
      return next && next !== g && !seen.includes(next) ? 1 + depth(next, [...seen, g]) : 0;
    };
    groups.sort((a, b) => depth(b) - depth(a));
    const found = { rows, groups, bases, cut, at: Date.now() };
    last.set(main, found);
    return found;
  }

  // A base's name as resolveBase gives it (a branch here, else one of a remote) as its commit.
  async function shaOf(main, rev) {
    for (const ref of [`refs/heads/${rev}`, `refs/remotes/${rev}`]) {
      const sha = git.text(await git.read(main, ['rev-parse', '--verify', '-q', `${ref}^{commit}`]));
      if (sha) return sha;
    }
    return '';
  }

  /** What has changed since the last check: the worktrees and the bases that moved, came or went (their names). */
  async function moved(main) {
    const f = last.get(main);
    if (!f) return [];
    const out = [];
    const list = (await git.worktreeList(main)).filter((w) => !git.same(w.path, main));
    // A repo that can't be read now says nothing.
    if (!list.length && f.rows.length && !git.exists(main)) return [];
    for (const r of f.rows) {
      const w = list.find((x) => git.same(x.path, r.top));
      if (!w || (r.head && w.head !== r.head) || (w.branch && r.branch && w.branch !== r.branch)) out.push({ name: r.branch || r.folder, top: r.top });
    }
    for (const w of list) if (!f.rows.some((r) => git.same(r.top, w.path))) out.push({ name: w.branch || git.leaf(w.path), top: w.path });
    for (const [rev, sha] of f.bases) if ((await shaOf(main, rev)) !== sha && !out.some((x) => x.name === rev)) out.push({ name: rev });
    return out;
  }

  // ---------- the tests ----------

  // What a test result is about: the commit checked out, and the uncommitted files as they are (their names, times, sizes).
  async function markOf(top) {
    const head = git.text(await git.read(top, ['rev-parse', '--verify', '-q', 'HEAD']));
    const st = await git.read(top, ['status', '--porcelain=v1', '-z', '--untracked-files=all', '--no-renames'], 30_000);
    if (!head || st == null) return null;
    const hash = crypto.createHash('sha1').update(st);
    for (const e of st.split('\0').slice(0, 500)) {
      try {
        const f = fs.lstatSync(path.join(top, e.slice(3)));
        hash.update(`${f.mtimeMs}:${f.size};`);
      } catch {}
    }
    return `${head}:${hash.digest('hex')}`;
  }
  // A run may write files of its own (a report, a snapshot): the mark is taken after it, as long as no commit came between.
  const markAfter = async (top, before) => {
    const now = await markOf(top);
    return before && now && before.split(':')[0] === now.split(':')[0] ? now : before;
  };
  async function testsOf(f) {
    const out = {};
    for (const r of f.rows) {
      const x = runs.get(r.top);
      if (!x) continue;
      const over = x.state !== 'running' && x.state !== 'waiting';
      out[r.top] = { state: x.state, code: x.code, ms: x.ms, old: over && !!x.sig && (await markOf(r.top)) !== x.sig };
    }
    return out;
  }

  // ---------- the sheet ----------

  /** Everything the sheet shows; a look already under way is waited for rather than started twice. */
  async function page(main) {
    let p = busy.get(main);
    if (!p) {
      p = look(main).finally(() => busy.delete(main));
      busy.set(main, p);
    }
    const f = await p;
    const saved = prefs.get(main);
    const hint = suggest(main);
    const d = {
      kind: 'check', top: main, repo: git.repoName(main), cut: f.cut, at: f.at,
      rows: f.rows.map(({ baseRev, head, ...r }) => r), groups: f.groups.map(({ rev, ...g }) => g),
      tests: await testsOf(f), test: { command: saved.test, hint: hint.test, script: hint.script },
      streamer: streamer.on,
    };
    if (streamer.on) mask(d);
    return d;
  }

  // Streamer mode, as the other sheets have it (worktreeship.js mask): the page looks each real name up. No command and
  // no output: neither can be shown, so tests aren't offered.
  function mask(d) {
    const map = {};
    const add = (kind, v) => {
      if (typeof v === 'string' && v) map[v] = streamer.fake(kind, v);
    };
    add('project', d.repo);
    for (const r of d.rows) {
      add('project', r.folder);
      add('branch', r.branch);
      add('branch', r.base);
      for (const file of [...r.conflicts, ...r.with.flatMap((w) => w.files)]) add('file', file);
    }
    for (const g of d.groups) for (const o of g.order) for (const file of o.files) add('file', file);
    d.mask = map;
    d.test = { command: '', hint: null, script: null, off: true };
  }

  /** The sheet for the repo `folder` is in. False when it is in none. */
  function open(folder, windowId = null) {
    const wi = git.info(folder);
    if (!wi) return false;
    session = { main: wi.main, windowId };
    hooks.showSheet(wi.main, windowId);
    return true;
  }

  /** The sheet's requests. Each must name the repo the app opened it for, and a worktree the check found. */
  async function handle(body) {
    const main = session && body.top === session.main ? session.main : null;
    if (!main) return { error: t('dialog.notWorktree') };
    if (body.type === 'shipInfo') return page(main);
    const f = last.get(main);
    if (!f) return { error: t('dialog.notWorktree') };
    const row = f.rows.find((r) => r.top === body.wt);
    switch (body.type) {
      case 'shipCheckState': {
        const m = await moved(main);
        return { moved: m.map((x) => ({ name: streamer.on ? streamer.fake('branch', x.name) : x.name, top: x.top })), tests: await testsOf(f), running: runs.running() };
      }
      case 'shipCheckTest': {
        const command = validCommand(body.command);
        if (streamer.on || !command) return { error: t('worktree.setup.badCommand') };
        const tops = (Array.isArray(body.wts) ? body.wts : []).filter((x) => f.rows.some((r) => r.top === x && git.exists(x) && !['gone', 'unread'].includes(r.state)));
        if (!tops.length) return { error: t('dialog.notWorktree') };
        prefs.set(main, { test: command });
        runs.start(tops, command, markOf, markAfter).catch(() => {});
        return { ok: true, tests: await testsOf(f) };
      }
      case 'shipCheckStop':
        runs.stop(row ? [row.top] : null);
        return { ok: true };
      case 'shipCheckOutput':
        return row && !streamer.on ? runs.output(row.top) : { text: '', cut: false };
      // The Merge sheet of that worktree (its pull request's when it has one that is ready): the merge is decided there.
      case 'shipCheckMerge':
        return { ok: !!row && hooks.merge(row.top, session.windowId) };
      default:
        throw new Error('unknown request');
    }
  }

  return {
    open, handle,
    /** The app quits: a test run doesn't go on without it. */
    stop: () => runs.stop(),
    running: () => runs.running(),
    /** The worktree `top` is about to be deleted: its test run lets go of the folder. */
    release: (top) => runs.release((x) => git.same(x, top)),
  };
}

module.exports = { createMergeCheck, suggestOrder };

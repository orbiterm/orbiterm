'use strict';
// New Worktree: `git worktree add` into a folder next to the repo, a copy of what git doesn't keep (.env …) and, when
// the user asks for them, a port of its own and a setup command. The Mac's Worktrees.swift and Git.swift
// (describe, copyList, addWorktree); web/worktree.js is the sheet. The rules are the same: nothing that is there already
// is written over, a failed run takes away only what it made, no hook of the repo's runs. Here none of its own filter
// drivers runs either (gitship.js repoGuards): the sheet says so when that leaves files as git stores them.
//
//   const wt = createWorktreeNew({ git, settings, streamer });
//   await wt.describe(dir)          what the name sheet shows
//   await wt.create(dir, name, …)   makes it: { ok, path, open, branch, warnings, filters, port, setup } or { kind, error }
//   wt.envFor(cwd)                  what a terminal opened there gets in its environment ({ PORT } or null)

const fs = require('node:fs');
const fsp = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { t } = require('./i18n');
const { readGuards } = require('./git');
const ports = require('./worktreeports');
const { createWorktreePrefs, validCommand, suggest: hints } = require('./worktreeprefs');

const HOME = os.homedir();
const AIS = ['claude', 'codex', 'agy', 'cursor', 'terminal'];
const expand = (p) => (p === '~' ? HOME : /^~[\\/]/.test(p) ? path.join(HOME, p.slice(2)) : p);
const tildify = (p) => (p && p.toLowerCase().startsWith(HOME.toLowerCase()) ? '~' + p.slice(HOME.length) : p || '');

// ---------- names ----------

// Names from Orbiterm's space world, the first that isn't taken (as a branch or as a folder next to the repo).
const STARS = ['vega', 'rigel', 'lyra', 'deneb', 'altair', 'sirius', 'io', 'europa', 'titan', 'callisto', 'ganymede',
  'triton', 'oberon', 'ariel', 'miranda', 'phobos', 'deimos', 'carina', 'orion', 'kepler'];

function suggestName(branches, folders, leaf) {
  const b = new Set(branches.map((x) => x.toLowerCase())), f = new Set(folders.map((x) => x.toLowerCase()));
  const free = (n) => !b.has(n) && !f.has(`${leaf}-${n}`.toLowerCase());
  const star = STARS.find(free);
  if (star) return star;
  for (let n = 1; ; n++) if (free(`work-${n}`)) return `work-${n}`;
}

/**
 * What's wrong with a worktree's name, as a code ('empty', 'chars', 'shape'), or null: the rules the page checks as it's
 * typed, and git's own `check-ref-format --branch` after it. Letters, digits and `- _ . /` only, so the name is safe as a
 * folder's, as a git argument and in every shell. The Mac's Worktrees.validate, and the names Windows keeps for its
 * devices (con, nul …): git would make a branch file it can't open.
 */
function validateName(name) {
  if (typeof name !== 'string' || !name) return 'empty';
  if (/[^A-Za-z0-9._/-]/.test(name)) return 'chars';
  if (name.length > 60 || /^[-./]|[/.]$|\.\.|\/\/|\/\./.test(name)) return 'shape';
  for (const part of name.split('/')) if (/\.lock$|\.$/i.test(part) || /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(part)) return 'shape';
  return null;
}

// ---------- copying what git doesn't keep ----------

const lstat = (p) => {
  try {
    return fs.lstatSync(p);
  } catch {
    return null;
  }
};
const readableName = (e) => String(e).replace(/[\p{Cc}\p{Cf}]/gu, '?');

/**
 * Copies `rel` (paths of the folder `src`, a directory's with a "/" at its end) into `dst`: plain files, and directories
 * with the plain files in them. Never over something that is there already, nothing that isn't a plain file or a directory
 * (a link or a junction is left out), and nothing outside either folder: a path with `..`, or one that goes through a link
 * out of `src`, isn't copied. What wasn't is said by name; never what a file holds. The Mac's Worktrees.copy.
 */
async function copyInto(rel, src, dst, { real, under }) {
  const warnings = [];
  let copied = 0;
  const say = (key, entry) => warnings.push(t(`wtship.copy.${key}`, { entry: readableName(entry) }));
  if (!lstat(src) || !lstat(dst)) return { copied, warnings: [t('wtship.copy.unreadable')] };
  const srcReal = real(src), dstReal = real(dst);
  for (const entry of rel) {
    const dirEntry = String(entry).endsWith('/');
    const p = dirEntry ? entry.slice(0, -1) : String(entry);
    const parts = p.split('/');
    // ":" would name a stream of a file or a drive; "\" is a separator here, never part of a name git lists.
    if (!p || /[\\:\0]/.test(p) || parts.some((x) => x === '' || x === '.' || x === '..' || x.toLowerCase() === '.git')) {
      say('notPath', entry);
      continue;
    }
    const from = path.join(src, ...parts), to = path.join(dst, ...parts);
    const st = lstat(from);
    if (!st) continue;
    if (!st.isFile() && !st.isDirectory()) {
      say('notFile', entry);
      continue;
    }
    if (dirEntry && !st.isDirectory()) continue;
    // The way to it mustn't leave the repo through a link.
    if (!under(real(path.dirname(from)), srcReal)) {
      say('outsideRepo', entry);
      continue;
    }
    if (lstat(to)) {
      say('exists', entry);
      continue;
    }
    // Its folders in the worktree, one by one and never through a link (a tracked one could lead out).
    let level = dst, blocked = false;
    for (const part of parts.slice(0, -1)) {
      level = path.join(level, part);
      const ls = lstat(level);
      try {
        if (!ls) await fsp.mkdir(level);
        else if (!ls.isDirectory()) blocked = true;
      } catch {
        blocked = true;
      }
      if (blocked) break;
    }
    if (blocked || !under(real(path.dirname(to)), dstReal)) {
      say('outsideWorktree', entry);
      continue;
    }
    try {
      if (st.isDirectory()) await copyTree(from, to);
      else await fsp.copyFile(from, to, fs.constants.COPYFILE_EXCL);
      copied++;
    } catch (e) {
      say(e.code === 'EACCES' || e.code === 'EPERM' ? 'noPermission' : e.code === 'EEXIST' ? 'exists' : 'failed', entry);
    }
  }
  return { copied, warnings };
}

// A directory and the plain files in it, links and junctions left out; each one new (EXCL).
async function copyTree(from, to) {
  await fsp.mkdir(to);
  for (const e of await fsp.readdir(from, { withFileTypes: true })) {
    const a = path.join(from, e.name), b = path.join(to, e.name);
    if (e.isSymbolicLink()) continue;
    if (e.isDirectory()) await copyTree(a, b);
    else if (e.isFile()) await fsp.copyFile(a, b, fs.constants.COPYFILE_EXCL);
  }
}

// ---------- the module ----------

function createWorktreeNew({ git, settings, streamer, findPort = ports.pickPort, portFree = ports.isFree }) {
  const prefs = createWorktreePrefs({ settings, norm: git.norm });
  const made = new Set(); // folders made here since the app started: only those can be opened or shown for the sheet
  const setups = new Map(); // where the AI starts -> the setup command to run there once: { top, branch, command }
  let jobs = 0;

  const read = async (dir, args) => git.text(await git.read(dir, args));
  // The repo's folder name and the folder it is in. A bare repo kept as `proj/.bare` (its worktrees beside it) is `proj`.
  function home(main) {
    const root = git.leaf(main) === '.bare' ? path.dirname(main) : main;
    return { leaf: git.leaf(root), parent: path.dirname(root) };
  }
  // A folder of this PC, whatever the page sends: a network one isn't looked at (that alone hands its host the user's
  // sign-in), as elsewhere.
  function place(raw) {
    const dir = expand(String(raw || ''));
    if (!path.isAbsolute(dir) || /^[\\/]{2}/.test(dir)) return { error: 'gone' };
    const st = lstat(git.real(dir));
    if (!st || !st.isDirectory()) return { error: 'gone' };
    const info = git.info(dir);
    if (!info) return { error: 'not-a-repo' };
    return { dir, info, sub: path.relative(info.top, git.real(dir)) };
  }
  function writable(dir) {
    try {
      fs.accessSync(dir, fs.constants.W_OK);
      return true;
    } catch {
      return false;
    }
  }

  // ---------- the ports: a worktree's folder -> its port (settings' worktreePorts) ----------
  const portMap = () => {
    const m = settings.get('worktreePorts');
    return m && typeof m === 'object' && !Array.isArray(m) ? m : {};
  };
  // A worktree that is gone gives its port back: only when its parent folder is there (a drive that isn't keeps it).
  function takenPorts() {
    const m = portMap();
    const kept = Object.entries(m).filter(([top, p]) => ports.valid(p) && (lstat(top) || !lstat(path.dirname(top))));
    if (kept.length !== Object.keys(m).length) settings.set('worktreePorts', Object.fromEntries(kept));
    return new Set(kept.map(([, p]) => p));
  }
  function portOf(cwd) {
    const m = portMap();
    if (!Object.keys(m).length) return null;
    const info = git.info(cwd);
    if (!info || !info.linked) return null;
    const key = git.norm(info.top);
    const p = Object.prototype.hasOwnProperty.call(m, key) ? m[key] : null;
    return ports.valid(p) ? p : null;
  }
  /** What a terminal opened in `cwd` gets in its environment: its worktree's port as PORT; null outside such a worktree. */
  function envFor(cwd) {
    const p = portOf(cwd);
    return p ? { PORT: String(p) } : null;
  }

  // ---------- what the sheet shows ----------

  /**
   * What a new worktree would get from the folder `top` that git doesn't keep: the files that match `.worktreeinclude`
   * (`.env*` when there is none) and that git ignores, by git's own matching both times. A directory comes as one entry
   * with a "/" at its end. The Mac's copyList.
   */
  async function copyList(top) {
    const inc = lstat(path.join(top, '.worktreeinclude'));
    const includeFile = !!inc && inc.isFile();
    const none = { files: [], includeFile };
    const guards = await readGuards(top);
    const listed = await git.exec(top, [...guards, 'ls-files', '--others', '--ignored', '--directory', '-z', includeFile ? '--exclude-from=.worktreeinclude' : '--exclude=.env*'], { timeout: 20_000 });
    if (!listed || listed.status !== 0 || listed.out.length > 8 << 20) return none;
    // Packages bring .env files of their own: copied, they'd leave a node_modules with nothing else in it. Asked for by
    // name in .worktreeinclude they come.
    const found = listed.out.toString('utf8').split('\0').filter((f) => f && (includeFile || !/(^|\/)node_modules\//.test(f)));
    if (!found.length) return none;
    // Exit 1 is "none of them is ignored".
    const kept = await git.exec(top, [...guards, 'check-ignore', '--stdin', '-z'], { timeout: 20_000, input: found.join('\0') + '\0' });
    if (!kept || kept.status !== 0) return none;
    const ignored = new Set(kept.out.toString('utf8').split('\0').filter(Boolean));
    const dirs = found.filter((f) => f.endsWith('/') && ignored.has(f));
    const files = found.filter((f) => {
      // Inside a directory that is listed itself: it comes with the directory.
      if (!ignored.has(f) || dirs.some((d) => d !== f && f.startsWith(d))) return false;
      const st = lstat(path.join(top, f));
      return !!st && (st.isFile() || st.isDirectory());
    });
    return { files, includeFile };
  }

  /**
   * What the name sheet shows for the folder `dir`: the repo, the branch it's made from, the names already taken, what
   * would be copied, how many changes stay behind. `error` ('not-a-repo', 'gone') when there's no sheet to show; `problem`
   * ('no-commits', 'no-permission') when there is one, but nothing can be made yet. `setup` is what only this app has yet:
   * the port, the files to tick and the setup command. The Mac's Git.describe.
   */
  async function describe(rawDir) {
    const at = place(rawDir);
    if (at.error) return { error: at.error };
    const { info, sub } = at;
    const top = info.top;
    const { leaf, parent } = home(info.main);
    const base = await read(top, ['symbolic-ref', '--short', '-q', 'HEAD']);
    const short = await read(top, ['rev-parse', '--verify', '-q', '--short', 'HEAD']);
    const branches = (await read(top, ['for-each-ref', '--format=%(refname:short)', 'refs/heads'])).split('\n').map((l) => l.trim()).filter(Boolean);
    let folders = [];
    try {
      folders = fs.readdirSync(parent).filter((f) => f.toLowerCase().startsWith(`${leaf}-`.toLowerCase())).slice(0, 2000);
    } catch {}
    const saved = settings.get('worktreeAI');
    const out = {
      repo: leaf, main: info.main, parent: tildify(parent), sub, linked: info.linked, base, short, branches, folders,
      suggest: suggestName(branches, folders, leaf), lastAI: AIS.includes(saved) ? saved : 'claude', sep: streamer.on ? '/' : path.sep,
    };
    if (!short) out.problem = 'no-commits';
    else if (!writable(parent)) out.problem = 'no-permission';
    // Changes that stay in this folder: the worktree starts from the last commit.
    let dirty = 0;
    const entries = String((await git.read(top, ['status', '--porcelain=v1', '-z', '--untracked-files=normal'])) || '').split('\0');
    for (let i = 0; i < entries.length; i++) {
      if (entries[i].length < 3) continue;
      dirty++;
      if (/^[RC]/.test(entries[i])) i++;
    }
    out.dirty = dirty;
    const list = await copyList(top);
    out.copy = list.files;
    out.includeFile = list.includeFile;
    const p = prefs.get(info.main);
    const hint = hints(top);
    out.setup = { portOn: p.port, port: await findPort(takenPorts()), skip: list.files.filter((f) => p.skip.includes(f)), command: p.setup, hint: hint.setup };
    // Streamer mode: made-up names for what is shown (the page looks each real one up), and no command: a command that
    // can't be read isn't run either, so the sheet leaves it out.
    if (streamer.on) {
      out.streamer = true;
      out.mask = {};
      for (const [kind, v] of [['project', leaf], ['branch', base], ...list.files.map((f) => ['file', f])]) if (v) out.mask[v] = streamer.fake(kind, v);
      out.parent = '~/code';
      out.setup.command = '';
      out.setup.hint = null;
      out.setup.off = true;
    }
    return out;
  }

  // ---------- making it ----------

  const shape = () => ({ kind: 'name', error: t('gitNative.wt.err.shape') });

  /**
   * Makes the worktree `name` for the repo `rawDir` is in: a new branch from its HEAD, in the folder next to the repo;
   * then the ticked files (`copy`: only entries copyList finds itself; null: all of them), the port, and what is kept for
   * the next one. `step(name, n)` tells the sheet ('made', 'copied'). When git fails half way, what it made is taken away
   * again, and nothing else. The command isn't run here: takeSetup hands it over, to run in a terminal the user sees.
   */
  async function create(rawDir, name, { ai, copy = null, port = null, command } = {}, step = () => {}) {
    jobs++;
    try {
      return await make(rawDir, name, { ai, copy, port, command }, step);
    } finally {
      jobs--;
    }
  }

  async function make(rawDir, name, { ai, copy, port, command }, step) {
    const at = place(rawDir);
    if (at.error) return { kind: 'repo', error: t('gitNative.wt.err.noRepo') };
    const { info, sub } = at;
    const top = info.top;
    if (name === 'HEAD') return { kind: 'name', error: t('gitNative.wt.err.headName') };
    const bad = validateName(name);
    if (bad) return bad === 'shape' ? shape() : { kind: 'name', error: t(bad === 'empty' ? 'gitNative.wt.err.empty' : 'gitNative.wt.err.chars') };
    const cmd = command === undefined || command === '' ? '' : validCommand(command);
    if (cmd === null) return { kind: 'command', error: t('worktree.setup.badCommand') };
    if (port != null) {
      if (!ports.valid(port)) return { kind: 'port', error: t('worktree.setup.badPort') };
      if (!(await portFree(port, takenPorts()))) return { kind: 'port', error: t('worktree.setup.portTaken', { port }) };
    }
    const ref = await git.exec(top, ['check-ref-format', '--branch', name]);
    if (!ref || ref.status !== 0) return shape();
    const hasBranch = async () => {
      const r = await git.exec(top, [...(await readGuards(top)), 'show-ref', '--verify', '--quiet', `refs/heads/${name}`]);
      return !!r && r.status === 0;
    };
    // Names that differ in case only are one file here.
    const branches = (await read(top, ['for-each-ref', '--format=%(refname:short)', 'refs/heads'])).split('\n').map((l) => l.trim());
    if ((await hasBranch()) || branches.some((b) => b.toLowerCase() === name.toLowerCase())) return { kind: 'branch', error: t('gitNative.wt.err.branchExists', { name }) };
    const { leaf, parent } = home(info.main);
    const folder = path.join(parent, `${leaf}-${name.replace(/\//g, '-')}`);
    if (lstat(folder)) return { kind: 'folder', error: t('gitNative.wt.err.folderExists', { folder: git.leaf(folder) }) };
    if (!writable(parent)) return { kind: 'permission', error: t('gitNative.wt.err.noPermission', { leaf }) };
    const head = await read(top, ['rev-parse', '--verify', '-q', 'HEAD^{commit}']);
    if (!head) return { kind: 'commits', error: t('gitNative.wt.err.noCommits') };
    const from = await read(top, ['symbolic-ref', '--short', '-q', 'HEAD']);

    // None of the repo's own commands in any call below (hooks, filters): one that came in a zip can't run anything.
    const env = await git.repoGuards(top, { net: false });
    if (!env) return { kind: 'git', error: t('gitNative.git.didntStart') };
    // The folder and the branch are made first, each only if it isn't there at that very moment: what a failure takes away
    // again (undo) is then surely this run's own, whatever else makes a worktree meanwhile.
    try {
      await fsp.mkdir(folder);
    } catch (e) {
      if (e.code === 'EEXIST') return { kind: 'folder', error: t('gitNative.wt.err.folderExists', { folder: git.leaf(folder) }) };
      return { kind: 'permission', error: t('gitNative.wt.err.noPermission', { leaf }) };
    }
    const b = await git.exec(top, ['branch', '--no-track', '--', name, head], { locks: true, env });
    if (!b || b.status !== 0) {
      await fsp.rmdir(folder).catch(() => {});
      return { kind: 'git', error: git.said(b) };
    }
    const r = await git.exec(top, ['worktree', 'add', '--', folder, name], { timeout: 120_000, locks: true, env });
    if (!r || r.status !== 0) {
      // An old record of a worktree at this path (its folder deleted by hand): not overridden, it may be one that moved.
      const stale = !!r && r.err.toString('utf8').includes('already registered');
      await undo(top, folder, name, head, env, stale);
      return stale ? { kind: 'folder', error: t('gitNative.wt.err.staleRecord') } : { kind: 'git', error: git.said(r) };
    }
    // Where it was made from, kept as VS Code keeps it (git forgets it with the branch): the PR, merge and delete sheets
    // read it back as the branch this work goes into.
    if (from) await git.exec(top, ['config', `branch.${name}.vscode-merge-base`, from], { locks: true });
    git.forget();
    // Anything remembered about a worktree of this name (it was removed and made again) is old.
    git.forgetShip(folder);
    git.forgetShip(git.real(folder));
    step('made');

    const warnings = [];
    const filters = await skippedFilters(folder, env);
    const list = (await copyList(top)).files;
    const pick = Array.isArray(copy) ? list.filter((f) => copy.includes(f)) : list;
    const done = await copyInto(pick, top, folder, git);
    warnings.push(...done.warnings);
    step('copied', done.copied);

    if (port != null) settings.set('worktreePorts', { ...portMap(), [git.norm(git.real(folder))]: port });
    // What the next one starts with. Streamer mode shows no command, so none typed there changes the kept one.
    const patch = { port: port != null, skip: list.filter((f) => !pick.includes(f)) };
    if (command !== undefined) patch.setup = cmd;
    prefs.set(info.main, patch);
    if (AIS.includes(ai)) settings.set('worktreeAI', ai);

    // Where the AI starts: the same folder inside the worktree as the one it was made from.
    const inner = sub ? path.join(folder, sub) : folder;
    const st = sub ? lstat(inner) : null;
    const open = st && st.isDirectory() && git.under(git.real(inner), git.real(folder)) ? inner : folder;
    made.add(git.norm(folder));
    made.add(git.norm(open));
    if (cmd) setups.set(git.norm(open), { top: folder, branch: name, command: cmd });
    return { ok: true, path: folder, open, branch: name, warnings, filters: filters.map(readableName), copied: done.copied, port, setup: cmd || null };
  }

  /**
   * What a failed run made is taken away again; nothing else is touched. The folder and the branch are this run's own (make
   * made both, new); the branch goes only while it still points at the commit it was made from (`update-ref -d` with the
   * old value) and no worktree has it. `stale`: the record git has for this folder is an older worktree's, so it stays.
   */
  async function undo(top, folder, name, head, env, stale) {
    if (!stale && lstat(folder)) await git.exec(top, ['worktree', 'remove', '--force', '--force', '--', folder], { timeout: 60_000, locks: true, env });
    if (lstat(folder)) await fsp.rm(folder, { recursive: true, force: true, maxRetries: 3 }).catch(() => {});
    if (!(await git.worktreeList(top)).some((w) => w.branch === name && !git.same(w.path, folder))) {
      await git.exec(top, ['update-ref', '-d', `refs/heads/${name}`, head], { locks: true, env });
    }
    git.forget();
  }

  // The repo's own filter drivers that were left out (repoGuards) and that files of the worktree ask for: those files are
  // as git stores them (git-crypt's stay locked).
  async function skippedFilters(folder, env) {
    const out = [];
    for (const [k, v] of Object.entries(env)) {
      const m = /^GIT_CONFIG_KEY_/.test(k) && /^filter\.(.*)\.required$/s.exec(v);
      if (!m) continue;
      const r = await git.exec(folder, ['ls-files', '-z', '--', `:(attr:filter=${m[1]})`], { timeout: 20_000, env });
      // A name git's pathspec can't take (an "=" in it): said, rather than left out.
      if (!r || r.status !== 0 || r.out.length) out.push(m[1]);
    }
    return out;
  }

  return {
    describe, create, envFor,
    /** Whether the sheet may open or show `p`: a worktree made here, still a linked one. */
    knows: (p) => typeof p === 'string' && made.has(git.norm(p)) && !!(git.info(p) || {}).linked,
    /** The setup command the worktree opened at `p` still has to run, once: { top, branch, command }, or null. */
    takeSetup(p) {
      const key = git.norm(p), s = setups.get(key) || null;
      setups.delete(key);
      return s;
    },
    /** Whether one is being made (a quit waits, the sheet stays). */
    running: () => jobs > 0,
  };
}

module.exports = { createWorktreeNew, validateName, suggestName, copyInto, AIS };

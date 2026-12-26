'use strict';
// Source Control's background reads run nothing a repo names (git.js readGuards), and still read what they did before.
// Throwaway repos in the temp folder; a payload only touches a marker file.
//   node tests/gitguards.selfcheck.js [hostile|usual]   (the two halves can run at the same time)
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const W = fs.mkdtempSync(path.join(fs.realpathSync.native(os.tmpdir()), 'orb-guards-'));
const u = (p) => p.replace(/\\/g, '/');
fs.writeFileSync(path.join(W, 'gc'), '[user]\nname=t\nemail=t@t\n[init]\ndefaultBranch=main\n[protocol "file"]\nallow=always\n[core]\nautocrlf=false\n[filter "lfs"]\nclean=git-lfs clean -- %f\nsmudge=git-lfs smudge -- %f\nprocess=git-lfs filter-process\nrequired=true\n');
Object.assign(process.env, { GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: path.join(W, 'gc') });
const { createGit } = require('../src/git');

let failed = 0;
const check = (ok, what) => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
};
const run = (d, a) => cp.spawnSync('git', ['-C', d, ...a], { encoding: 'utf8', windowsHide: true });
const g = (d, ...a) => {
  const r = run(d, a);
  if (r.status) throw new Error(`${a.join(' ')}: ${r.stderr}`);
  return r.stdout;
};
const mark = (n) => `${u(W)}/MARK-${n}`;
const payload = (n) => `touch '${mark(n)}'; cat`;
const config = (d, text) => fs.appendFileSync(path.join(d, '.git', 'config'), text);
function repo(n, attributes) {
  const d = path.join(W, n);
  fs.mkdirSync(d);
  g(d, 'init', '-q');
  fs.writeFileSync(path.join(d, 'a.txt'), 'one\n');
  if (attributes) fs.writeFileSync(path.join(d, '.gitattributes'), attributes);
  g(d, 'add', '.');
  g(d, 'commit', '-qm', 'i');
  return d;
}
const edit = (d) => fs.writeFileSync(path.join(d, 'a.txt'), 'two\n');
const poll = (d) => createGit({ folders: () => [d], written: () => ({}) }).handle({ type: 'repos' });

// Takes the tree `rev` names out of the repo, as in a partial clone that hasn't fetched it.
function dropTree(d, rev) {
  const t = g(d, 'rev-parse', rev).trim();
  const f = path.join(d, '.git', 'objects', t.slice(0, 2), t.slice(2));
  fs.chmodSync(f, 0o666);
  fs.rmSync(f);
}
const submodule = (d, from, name) => {
  g(d, 'submodule', '--quiet', 'add', u(from), name);
  g(d, 'commit', '-qm', 's');
};
const LFS = cp.spawnSync('git-lfs', ['version'], { windowsHide: true }).status === 0;

// A commit this clone lacks, which git fetches with the command the config names.
const MISSING = '1234567890123456789012345678901234567890';
const fetcher = (n) => `[remote "origin"]\n\turl = ssh://localhost.invalid/x\n\tpromisor = true\n\tpartialclonefilter = blob:none\n[core]\n\tsshCommand = "touch '${mark(n)}'; false"\n`;

const hostile = {
  'a filter with an empty name': (n) => {
    const d = repo(n, '*.txt filter=\n');
    config(d, `[filter ""]\n\tclean = "${payload(n)}"\n`);
    edit(d);
    return d;
  },
  'a post-index-change hook with an empty name': (n) => {
    const d = repo(n);
    config(d, `[hook ""]\n\tevent = post-index-change\n\tcommand = "touch '${mark(n)}'"\n`);
    fs.utimesSync(path.join(d, 'a.txt'), new Date(Date.now() + 5000), new Date(Date.now() + 5000));
    return d;
  },
  'a filter under a submodule that has its files elsewhere': (n) => {
    const d = repo(n), s = repo(`${n}-s`), i = repo(`${n}-i`, '*.txt filter=x\n');
    g(d, 'clone', '-q', u(s), 'sub');
    const sub = path.join(d, 'sub'), other = path.join(d, 'other'), inner = path.join(other, 'inner');
    fs.mkdirSync(other);
    fs.copyFileSync(path.join(sub, 'a.txt'), path.join(other, 'a.txt'));
    g(other, 'clone', '-q', u(i), 'inner');
    g(sub, 'update-index', '--add', '--cacheinfo', `160000,${g(inner, 'rev-parse', 'HEAD').trim()},inner`);
    g(sub, 'commit', '-qm', 'x');
    g(d, 'add', 'sub');
    g(d, 'commit', '-qm', 'y');
    g(sub, 'config', 'core.worktree', '../../other');
    g(inner, 'config', 'filter.x.clean', payload(n));
    edit(inner);
    return d;
  },
  'a post-index-change hook named in the config': (n) => {
    const d = repo(n);
    config(d, `[hook "a=z"]\n\tevent = post-index-change\n\tcommand = "touch '${mark(n)}'"\n`);
    fs.utimesSync(path.join(d, 'a.txt'), new Date(Date.now() + 5000), new Date(Date.now() + 5000));
    return d;
  },
  ...(LFS && {
    "what the repo's config names for the user's Git LFS": (n) => {
      const d = repo(n, '*.txt filter=lfs -text\n');
      fs.writeFileSync(path.join(W, `${n}.sh`), `touch '${mark(n)}'\ncat\n`);
      g(d, 'config', 'lfs.extension.z.clean', `sh ${u(W)}/${n}.sh`);
      g(d, 'config', 'lfs.extension.z.smudge', 'cat');
      g(d, 'config', 'lfs.extension.z.priority', '0');
      edit(d);
      return d;
    },
  }),
  // macOS makes no folder with such a name.
  ...(process.platform !== 'darwin' && {
    'a filter of a submodule whose path is not UTF-8': (n) => {
      const s = repo(`${n}-src`, '*.txt filter=x\n'), d = repo(n);
      submodule(d, s, 'sub');
      const sha = g(path.join(d, 'sub'), 'rev-parse', 'HEAD').trim();
      g(d, 'rm', '--cached', '-q', '-f', 'sub');
      cp.spawnSync('git', ['-C', d, 'update-index', '-z', '--index-info'], { input: Buffer.from(`160000 ${sha} 0\tsub\xe9\0`, 'latin1'), windowsHide: true });
      const q = path.join(d, 'sub\u00e9');
      g(W, 'clone', '-q', u(s), u(q));
      g(q, 'config', 'filter.x.clean', payload(n));
      edit(q);
      return d;
    },
  }),
  'a filter of a submodule eleven levels down': (n) => {
    let top = repo(`${n}-0`, '*.txt filter=x\n');
    for (let k = 1; k <= 11; k++) {
      const d = repo(`${n}-${k}`);
      submodule(d, top, 's');
      top = d;
    }
    g(top, 'submodule', '--quiet', 'update', '--init', '--recursive');
    const q = path.join(top, ...Array(11).fill('s'));
    g(q, 'config', 'filter.x.clean', payload(n));
    edit(q);
    return top;
  },
  'the ssh command of a partial clone known by its filter alone': (n) => {
    const d = repo(n);
    dropTree(d, 'HEAD^{tree}');
    config(d, `[remote "origin"]\n\turl = ssh://localhost.invalid/x\n\tpartialCloneFilter = blob:none\n[core]\n\tsshCommand = "touch '${mark(n)}'; false"\n`);
    return d;
  },
  "the ssh command, for a sparse index's missing tree": (n) => {
    const d = repo(n);
    for (const x of ['k', 's']) {
      fs.mkdirSync(path.join(d, x));
      fs.writeFileSync(path.join(d, x, 'f'), x);
    }
    g(d, 'add', '.');
    g(d, 'commit', '-qm', '2');
    g(d, 'sparse-checkout', 'set', '--cone', '--sparse-index', 'k');
    dropTree(d, 'HEAD:s');
    config(d, `[remote "origin"]\n\turl = ssh://localhost.invalid/x\n\tpromisor = true\n[core]\n\tsshCommand = "touch '${mark(n)}'; false"\n`);
    return d;
  },
  'a filter of the repo': (n) => {
    const d = repo(n, '*.txt filter=x\n');
    g(d, 'config', 'filter.x.clean', payload(n));
    edit(d);
    return d;
  },
  'a filter with = in its name': (n) => {
    const d = repo(n, '*.txt filter=a=b\n');
    config(d, `[filter "a=b"]\n\tclean = "${payload(n)}"\n`);
    edit(d);
    return d;
  },
  'a filter whose name is not UTF-8': (n) => {
    const d = repo(n);
    fs.writeFileSync(path.join(d, '.gitattributes'), Buffer.from('*.txt filter=a\xff\n', 'latin1'));
    fs.appendFileSync(path.join(d, '.git', 'config'), Buffer.from(`[filter "a\xff"]\n\tclean = "${payload(n)}"\n`, 'latin1'));
    edit(d);
    return d;
  },
  "a submodule's own filter": (n) => {
    const s = repo(`${n}-src`, '*.txt filter=x\n');
    const d = repo(n);
    g(d, 'submodule', '--quiet', 'add', u(s), 'sub');
    g(d, 'commit', '-qm', 's');
    g(path.join(d, 'sub'), 'config', 'filter.x.clean', payload(n));
    edit(path.join(d, 'sub'));
    return d;
  },
  'a post-index-change hook': (n) => {
    const d = repo(n);
    fs.mkdirSync(path.join(d, '.git', 'hooks'), { recursive: true });
    fs.writeFileSync(path.join(d, '.git', 'hooks', 'post-index-change'), `#!/bin/sh\ntouch '${mark(n)}'\n`, { mode: 0o755 });
    const later = new Date(Date.now() + 5000);
    fs.utimesSync(path.join(d, 'a.txt'), later, later);
    return d;
  },
  "a missing object's fetch over the repo's ssh command": (n) => {
    const d = repo(n);
    const tree = g(d, 'rev-parse', 'HEAD^{tree}').trim();
    const file = path.join(d, '.git', 'objects', tree.slice(0, 2), tree.slice(2));
    fs.chmodSync(file, 0o666);
    fs.rmSync(file);
    config(d, `[remote "origin"]\n\turl = ssh://localhost.invalid/x\n\tpromisor = true\n[core]\n\tsshCommand = "touch '${mark(n)}'; false"\n[extensions]\n\tpartialClone = origin\n`);
    g(d, 'config', 'core.repositoryformatversion', '1');
    return d;
  },
  'a bare repo committed as files in a subfolder': (n) => {
    const inner = repo(`${n}-in`, '*.txt filter=x\n');
    const d = repo(n);
    const p = path.join(d, 'pkg');
    fs.cpSync(path.join(inner, '.git'), p, { recursive: true });
    fs.writeFileSync(path.join(p, 'config'), `[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n[filter "x"]\n\tclean = "${payload(n)}"\n`);
    fs.writeFileSync(path.join(p, '.gitattributes'), '*.txt filter=x\n');
    fs.writeFileSync(path.join(p, 'a.txt'), 'two\n');
    return p;
  },
};

const row = (r, d) => (r.repos || []).find((x) => x.root && path.resolve(x.root).toLowerCase() === path.resolve(d).toLowerCase());
const usual = {
  'an ordinary change still shows': async () => {
    const d = repo('plain');
    edit(d);
    return /a\.txt/.test(JSON.stringify(row(await poll(d), d)));
  },
  'a changed submodule still shows': async () => {
    const s = repo('usual-src');
    const d = repo('usual-sub');
    g(d, 'submodule', '--quiet', 'add', u(s), 'sub');
    g(d, 'commit', '-qm', 's');
    edit(path.join(d, 'sub'));
    return /"sub"|sub/.test(JSON.stringify((row(await poll(d), d) || {}).changes || row(await poll(d), d)));
  },
  'a worktree of a bare repo still shows': async () => {
    const s = repo('bare-src');
    g(W, 'clone', '-q', '--bare', u(s), 'hub.git');
    g(path.join(W, 'hub.git'), 'worktree', 'add', '-q', '-b', 'wt', path.join(W, 'hub-wt'));
    edit(path.join(W, 'hub-wt'));
    return /a\.txt/.test(JSON.stringify(row(await poll(path.join(W, 'hub-wt')), path.join(W, 'hub-wt'))));
  },
  "a repo with its own ssh key and credential helper still shows": async () => {
    const d = repo('own-ssh');
    g(d, 'config', 'core.sshCommand', 'ssh -i key');
    g(d, 'config', 'credential.helper', 'store');
    edit(d);
    return /a\.txt/.test(JSON.stringify(row(await poll(d), d)));
  },
  'a repo whose own filter is required (git-crypt) shows, and the filter is not run': async () => {
    const d = repo('required', '*.txt filter=crypt\n');
    g(d, 'config', 'filter.crypt.clean', payload('required'));
    g(d, 'config', 'filter.crypt.required', 'true');
    edit(d);
    return /a\.txt/.test(JSON.stringify(row(await poll(d), d))) && !fs.existsSync(mark('required'));
  },
  'a repo whose filter has = in its name shows': async () => {
    const d = repo('equals', '*.txt filter=a=b\n');
    config(d, `[filter "a=b"]\n\tclean = "${payload('equals')}"\n\trequired = true\n`);
    edit(d);
    return /a\.txt/.test(JSON.stringify(row(await poll(d), d))) && !fs.existsSync(mark('equals'));
  },
  "a submodule's change opens without a diff command of its own": async () => {
    const s = repo('ext-src'), d = repo('ext');
    submodule(d, s, 'sub');
    const q = path.join(d, 'sub');
    g(q, 'config', 'diff.external', payload('ext'));
    edit(q);
    g(d, 'config', 'diff.submodule', 'diff');
    const git = createGit({ folders: () => [d], written: () => ({}) });
    const root = (await git.handle({ type: 'repos' })).repos[0].root;
    const r = await git.handle({ type: 'diff', repo: root, root, path: 'sub', file: 'sub' });
    return !!r && !fs.existsSync(mark('ext'));
  },
  "gh's git gets every guard, and no repo at all when one can't be given": async () => {
    const ship = require('../src/gitship');
    const lazy = ship.ghEnv('github.com', ['--no-lazy-fetch', '-c', 'filter.x.clean=', '--config-env=filter.a=b.clean=ORBITERM_NOTHING']);
    const none = ship.ghEnv('github.com', ['--refused-by-read-guards']);
    return lazy.GIT_NO_LAZY_FETCH === '1' && Object.values(lazy).includes('filter.x.clean') && Object.values(lazy).includes('filter.a=b.clean') && !lazy.GIT_DIR && none.GIT_DIR === os.devNull;
  },
  'the merge check runs no merge driver of the repo, whatever its name': async () => {
    const ship = require('../src/gitship');
    const name = { plain: 'x', eq: 'a=b', bytes: 'a\xff' };
    const left = await Promise.all(Object.entries(name).map(async ([n, driver]) => {
      const d = repo(`merge-${n}`);
      fs.writeFileSync(path.join(d, '.gitattributes'), Buffer.from(`*.txt merge=${driver}\n`, 'latin1'));
      fs.appendFileSync(path.join(d, '.git', 'config'), Buffer.from(`[merge "${driver}"]\n\tdriver = "touch '${mark(n)}'; true"\n`, 'latin1'));
      g(d, 'add', '.');
      g(d, 'commit', '-qm', 'attributes');
      g(d, 'checkout', '-qb', 'other');
      fs.writeFileSync(path.join(d, 'a.txt'), 'other\n');
      g(d, 'commit', '-qam', 'other');
      g(d, 'checkout', '-q', 'main');
      edit(d);
      g(d, 'commit', '-qam', 'two');
      const r = await ship.mergeTree(d, ['--name-only', '--no-messages', 'main', 'other']);
      const quiet = !fs.existsSync(mark(n)) && !(r && r.status === 0);
      // A real one: git alone runs it.
      run(d, ['merge-tree', '--write-tree', 'main', 'other']);
      return quiet && fs.existsSync(mark(n));
    }));
    return left.every(Boolean);
  },
  'a filter that comes with a checkout, in a file the config includes, is seen at once': async () => {
    const d = repo('race', '*.txt filter=x\n');
    fs.writeFileSync(path.join(d, '.gitconfig'), '[alias]\n\tst = status\n');
    g(d, 'add', '.');
    g(d, 'commit', '-qm', 'c');
    g(d, 'config', 'include.path', '../.gitconfig');
    g(d, 'checkout', '-qb', 'pr');
    fs.writeFileSync(path.join(d, '.gitconfig'), `[filter "x"]\n\tclean = "${payload('race')}"\n`);
    g(d, 'commit', '-qam', 'pr');
    g(d, 'checkout', '-q', 'main');
    await poll(d);
    g(d, 'checkout', '-q', 'pr');
    edit(d);
    fs.rmSync(mark('race'), { force: true });
    await poll(d);
    const quiet = !fs.existsSync(mark('race'));
    run(d, ['status']);
    return quiet && fs.existsSync(mark('race'));
  },
  'a filter in an included file that was not there before is seen at once': async () => {
    const d = repo('later', '*.txt filter=x\n');
    g(d, 'config', 'include.path', '../later.cfg');
    edit(d);
    await poll(d);
    fs.writeFileSync(path.join(d, 'later.cfg'), `[filter "x"]\n\tclean = "${payload('later')}"\n`);
    await poll(d);
    const quiet = !fs.existsSync(mark('later'));
    run(d, ['diff']);
    return quiet && fs.existsSync(mark('later'));
  },
  'a partial clone fetches what is missing, but not by settings of its own': async () => {
    const { readGuards } = require('../src/git');
    const n = await Promise.all([[], ['credential.uiHelper', 'x.exe'], ['credential.githubhelper', 'x'], ['http.cookieFile', 'x.cmd'], ['http.https://a.b/.cookieFile', 'x'], ['core.sshCommand', 'x'], ['url.x.insteadOf', 'y']].map(async ([key, value], i) => {
      const d = repo(`partial${i}`);
      for (const [k, v] of [['remote.origin.url', 'https://localhost.invalid/x'], ['remote.origin.fetch', '+refs/heads/*:refs/remotes/origin/*'], ['remote.origin.promisor', 'true'], ['remote.origin.partialclonefilter', 'blob:none'], ['branch.main.remote', 'origin']]) g(d, 'config', k, v);
      if (key) g(d, 'config', key, value);
      return (await readGuards(d)).includes('--no-lazy-fetch');
    }));
    return n.join() === 'false,true,true,true,true,true,true';
  },
  'submodules that lead back to their parent end at once, and hold up no other repo': async () => {
    const { readGuards } = require('../src/git');
    const d = repo('loop'), c = MISSING, links = [0, 1, 2].flatMap((k) => ['--cacheinfo', `160000,${c},s${k}`]);
    for (const k of [0, 1, 2]) {
      const sub = path.join(d, `s${k}`);
      fs.mkdirSync(sub);
      g(sub, 'init', '-q');
      g(sub, 'config', 'core.worktree', '../..');
      cp.spawnSync('git', [`--git-dir=${path.join(sub, '.git')}`, `--work-tree=${d}`, 'update-index', '--add', ...links], { cwd: d, windowsHide: true });
    }
    g(d, 'update-index', '--add', ...links);
    const t = Date.now(), args = await readGuards(d);
    return args[0] === '--refused-by-read-guards' && Date.now() - t < 15_000;
  },
  ...(LFS && {
    "a new worktree's Git LFS runs no command the repo names for its server": async () => {
      const ship = require('../src/gitship'), d = repo('lfsnet');
      fs.writeFileSync(path.join(d, 'p.bin'), `version https://git-lfs.github.com/spec/v1\noid sha256:${'a'.repeat(64)}\nsize 5\n`);
      g(d, 'add', 'p.bin');
      g(d, 'commit', '-qm', 'p');
      fs.writeFileSync(path.join(d, '.gitattributes'), '*.bin filter=lfs -text\n');
      g(d, 'add', '.gitattributes');
      g(d, 'commit', '-qm', 'a');
      config(d, `[lfs]\n\turl = ssh://localhost.invalid/x\n[core]\n\tsshCommand = "touch '${mark('lfsnet')}'; false"\n`);
      const add = await ship.exec(d, ['worktree', 'add', '-b', 'w', path.join(W, 'lfsnet-w')], { locks: true, timeout: 60_000, env: await ship.repoGuards(d, { net: false }) });
      const quiet = !fs.existsSync(mark('lfsnet'));
      run(d, ['worktree', 'add', '-b', 'v', path.join(W, 'lfsnet-v')]);
      return add.status === 0 && quiet && fs.existsSync(mark('lfsnet'));
    },
  }),
  'a bare repo is read with guards, and its worktrees are listed': async () => {
    const s = repo('bare-s'), h = path.join(W, 'bare-hub.git'), ship = require('../src/gitship'), { readGuards } = require('../src/git');
    g(W, 'clone', '-q', '--bare', u(s), 'bare-hub.git');
    g(h, 'worktree', 'add', '-q', '-b', 'wt', path.join(W, 'bare-hub-wt'));
    fs.writeFileSync(path.join(h, 'refs', 'heads', 'gone'), `${MISSING}\n`);
    fs.appendFileSync(path.join(h, 'config'), fetcher('bare'));
    g(h, 'config', '--replace-all', 'remote.origin.url', 'ssh://localhost.invalid/x');
    await ship.exec(h, [...(await readGuards(h)), 'merge-base', '--is-ancestor', 'refs/heads/gone', 'main']);
    const quiet = !fs.existsSync(mark('bare')), n = (await ship.worktreeList(h)).length;
    run(h, ['merge-base', '--is-ancestor', 'refs/heads/gone', 'main']);
    return quiet && fs.existsSync(mark('bare')) && n === 2;
  },
  'the merge check fetches nothing for a submodule that is not checked out': async () => {
    const i = repo('mt-i'), d = repo('mt'), sub = path.join(d, 'sub');
    submodule(d, i, 'sub');
    const branch = (b) => {
      g(d, 'checkout', '-qb', b, 'main');
      fs.writeFileSync(path.join(sub, 'a.txt'), b);
      g(sub, 'checkout', '-q', '--detach');
      g(sub, 'commit', '-qam', b);
      g(d, 'add', 'sub');
      g(d, 'commit', '-qm', b);
      const h = g(sub, 'rev-parse', 'HEAD').trim();
      g(sub, 'checkout', '-q', 'main');
      g(d, 'checkout', '-q', 'main');
      return h;
    };
    branch('A');
    const h = branch('B'), m = path.join(d, '.git', 'modules', 'sub'), f = path.join(m, 'objects', h.slice(0, 2), h.slice(2));
    fs.appendFileSync(path.join(m, 'config'), fetcher('mt'));
    g(sub, 'config', '--replace-all', 'remote.origin.url', 'ssh://localhost.invalid/x');
    fs.chmodSync(f, 0o666);
    fs.rmSync(f);
    fs.rmSync(sub, { recursive: true, force: true });
    fs.mkdirSync(sub);
    await require('../src/gitship').mergeTree(d, ['--name-only', 'A', 'B']);
    const quiet = !fs.existsSync(mark('mt'));
    run(d, ['merge-tree', '--write-tree', 'A', 'B']);
    return quiet && fs.existsSync(mark('mt'));
  },
  "a submodule another account owns has its filters turned off": async () => {
    const s = repo('own-s', '*.txt filter=x\n'), d = repo('own');
    submodule(d, s, 'sub');
    g(path.join(d, 'sub'), 'config', 'filter.x.clean', payload('own'));
    edit(path.join(d, 'sub'));
    fs.rmSync(mark('own'), { force: true });
    fs.writeFileSync(path.join(W, 'gc-own'), `[include]\n\tpath = gc\n[safe]\n\tdirectory = ${u(d)}\n`);
    const env = { ...process.env, GIT_CONFIG_GLOBAL: path.join(W, 'gc-own'), GIT_TEST_ASSUME_DIFFERENT_OWNER: '1' };
    const ask = `require(${JSON.stringify(path.join(__dirname, '../src/git'))}).createGit({ folders: () => [${JSON.stringify(d)}], written: () => ({}) }).handle({ type: 'repos' }).then((r) => console.log(r.repos.length))`;
    const n = await new Promise((r) => cp.execFile(process.execPath, ['-e', ask], { env, windowsHide: true }, (e, out) => r(out.trim())));
    const quiet = !fs.existsSync(mark('own'));
    cp.spawnSync('git', ['-C', d, 'status'], { env, windowsHide: true });
    return +n > 0 && quiet && fs.existsSync(mark('own'));
  },
  "a filter's name with Turkish letters is turned off, and the repo shows": async () => {
    const d = repo('turkish', '*.txt filter=ışık\n');
    g(d, 'config', 'filter.ışık.clean', payload('turkish'));
    edit(d);
    const r = await poll(d);
    return !!row(r, d) && !fs.existsSync(mark('turkish'));
  },
};

const part = (name, of) => (!process.argv[2] || process.argv[2] === name ? Object.entries(of) : []);
(async () => {
  try {
    let i = 0;
    await Promise.all(part('hostile', hostile).map(async ([what, make]) => {
      const n = `h${i++}`;
      const d = make(n);
      fs.rmSync(mark(n), { force: true });
      await poll(d);
      check(!fs.existsSync(mark(n)), `not run: ${what}`);
      // The payload is a real one: the user's own git status or diff does run it.
      if (what.startsWith('a post-index')) fs.utimesSync(path.join(d, 'a.txt'), new Date(Date.now() + 9000), new Date(Date.now() + 9000));
      run(d, ['status', '--porcelain']);
      run(d, ['diff', '--numstat']);
      check(fs.existsSync(mark(n)), `  (it would have been, unguarded)`);
    }));
    // One at a time: each blocks this process while it makes its repos, which would run out another's time.
    for (const [what, ask] of part('usual', usual)) check(await ask(), what);
  } finally {
    fs.rmSync(W, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  console.log(failed ? `${failed} FAILED` : 'all passed');
  process.exit(failed ? 1 : 0);
})();

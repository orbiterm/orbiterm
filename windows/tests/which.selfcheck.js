'use strict';
// terminals.js's scanPath, which() on Windows: a program on PATH found in Node, so a folder named with Ö, ı, ş or ’ comes
// back as it is (where.exe's code page changed it). Windows is simulated with a stand-in for the disk (any case, as
// NTFS); on Windows the real disk and which() are checked too. node-pty is a stand-in.
//   node tests/which.selfcheck.js
const Module = require('module');
const fs = require('fs');
const os = require('os');
const path = require('path');

const realLoad = Module._load;
Module._load = function (request, ...rest) {
  if (request === 'node-pty') return { spawn() {} };
  return realLoad.call(this, request, ...rest);
};
const { scanPath, which } = require('../src/terminals');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

// A disk of the given files and folders (each one's own folders too), any case; `stats` counts the lookups, and a
// path under `down` fails as an offline drive would.
function disk(files, dirs = [], down = []) {
  const key = (p) => p.toLowerCase().replace(/\\+$/, '');
  const f = new Set(files.map(key));
  const d = new Set();
  for (let p of [...files, ...dirs]) {
    if (dirs.includes(p)) d.add(key(p));
    while (path.win32.dirname(p) !== p) d.add(key((p = path.win32.dirname(p))));
  }
  const stats = [];
  const statSync = (p) => {
    stats.push(p);
    if (down.some((x) => p.startsWith(x))) throw Object.assign(new Error('offline'), { code: 'EHOSTUNREACH' });
    const k = key(p);
    if (f.has(k)) return { isFile: () => true, isDirectory: () => false };
    if (d.has(k)) return { isFile: () => false, isDirectory: () => true };
    throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
  };
  return { statSync, stats };
}
const scan = (name, env, files, dirs) => scanPath(name, { env, statSync: disk(files, dirs).statSync });

const TR1 = 'C:\\Users\\Örnek Kullanıcı\\.local\\bin';
const TR2 = 'D:\\Şükrü Ğıöç Test\\bin';
const OB = "E:\\O'Brien’s dir\\bin with space";

check(scan('claude.exe', { Path: `C:\\Windows\\System32;${TR1}` }, [`${TR1}\\claude.exe`]) === `${TR1}\\claude.exe`, 'a Turkish folder comes back unchanged');
check(scan('rtk', { PATH: TR2 }, [`${TR2}\\rtk.exe`]) === `${TR2}\\rtk.exe`, 'another one, and PATHEXT applied');
check(scan('prog.cmd', { PATH: `"${OB}"` }, [`${OB}\\prog.cmd`]) === `${OB}\\prog.cmd`, 'an apostrophe, a ’ and spaces, quoted');
check(scan('x.exe', { PATH: '"C:\\a;b\\bin";C:\\c' }, ['C:\\a;b\\bin\\x.exe']) === 'C:\\a;b\\bin\\x.exe', 'a ; inside quotes stays in the folder');
check(scan('pwsh.exe', { PATH: '"C:\\Program Files"\\PowerShell\\7' }, ['C:\\Program Files\\PowerShell\\7\\pwsh.exe']) === 'C:\\Program Files\\PowerShell\\7\\pwsh.exe', 'quotes around part of a folder');
check(scan('x.exe', { path: 'C:\\bin', PATH: '' }, ['C:\\bin\\x.exe']) === 'C:\\bin\\x.exe', 'the variable in any case, the one with a value');
check(scan('x.exe', { PATH: '%LocalAppData%\\Programs\\x', LOCALAPPDATA: TR1 }, [`${TR1}\\Programs\\x\\x.exe`]) === `${TR1}\\Programs\\x\\x.exe`, '%VAR% expanded, any case');
check(scan('x.exe', { PATH: '%NOPE%\\bin;C:\\%NOPE%' }, ['%NOPE%\\bin\\x.exe', 'C:\\%NOPE%\\x.exe']) === 'C:\\%NOPE%\\x.exe', 'an unknown %VAR% stays as written');
check(scan('x.exe', { PATH: '%TOOLS%', TOOLS: 'C:\\a;C:\\b' }, ['C:\\b\\x.exe']) === 'C:\\b\\x.exe', 'a %VAR% holding two folders: both searched');
check(scan('x.exe', { PATH: '%MYDIR%', MYDIR: '"C:\\Program Files\\Tool"' }, ['C:\\Program Files\\Tool\\x.exe']) === 'C:\\Program Files\\Tool\\x.exe', 'a %VAR% holding a quoted folder');
check(scan('x.exe', { '': 'C:\\bad' }, ['C:\\bad\\x.exe']) === null, 'a variable with no name is never PATH');
let threw = false;
try {
  check(scanPath('x.exe', { env: null }) === null, 'no environment: null');
} catch {
  threw = true;
}
check(!threw, 'no environment: no throw');
check(scan('codex.exe', { PATH: 'C:\\a;C:\\b' }, ['C:\\b\\codex.exe'], ['C:\\a\\codex.exe']) === 'C:\\b\\codex.exe', 'a folder named like the program is passed over');

const exts = (pathext, files) => scan('rtk', { PATH: 'C:\\bin', PATHEXT: pathext }, files);
check(exts('.CMD;.EXE', ['C:\\bin\\rtk.exe', 'C:\\bin\\rtk.cmd']) === 'C:\\bin\\rtk.cmd', "PATHEXT's order");
check(exts('.COM;.EXE', ['C:\\bin\\rtk.exe']) === 'C:\\bin\\rtk.exe', 'an added extension in small letters (rtk.exe, not rtk.EXE)');
check(exts(' .exe ; ;exe;.;.EXE', ['C:\\bin\\rtk.exe']) === 'C:\\bin\\rtk.exe', 'PATHEXT trimmed, bad entries dropped');
check(exts('..;.\\sub;.EXE', ['C:\\bin\\rtk..', 'C:\\bin\\rtk.\\sub', 'C:\\bin\\rtk.exe']) === 'C:\\bin\\rtk.exe', 'PATHEXT: only a dot and a name');
check(exts(';;x', ['C:\\bin\\rtk.bat']) === 'C:\\bin\\rtk.bat', 'PATHEXT with none valid falls back');
check(exts(undefined, ['C:\\bin\\rtk']) === null, 'an extensionless file is not a program');
check(scan('rtk.', { PATH: 'C:\\bin' }, ['C:\\bin\\rtk.']) === null, 'a name ending in a lone dot is not looked for as it is');
check(scan('rtk.EXE', { PATH: 'C:\\bin' }, ['C:\\bin\\rtk.EXE', 'C:\\bin\\rtk.EXE.exe']) === 'C:\\bin\\rtk.EXE', 'a name with its extension looked for as it is');
check(scan('tool.v2', { PATH: 'C:\\bin' }, ['C:\\bin\\tool.v2']) === 'C:\\bin\\tool.v2', 'another dot: looked for as it is first');
check(scan('tool.v2', { PATH: 'C:\\bin' }, ['C:\\bin\\tool.v2.exe']) === 'C:\\bin\\tool.v2.exe', 'another dot: PATHEXT added as well');
check(scan('a', { PATH: 'C:\\x;C:\\y', PATHEXT: '.EXE' }, ['C:\\x\\a.exe', 'C:\\y\\a.exe']) === 'C:\\x\\a.exe', 'the first folder on PATH wins');

let d = disk([], ['C:\\Bin', 'C:\\Other']);
scanPath('x.exe', { env: { PATH: 'C:\\Bin;c:\\bin\;C:\\BIN/;C:/bin;C:\\Other', PATHEXT: '.EXE' }, statSync: d.statSync });
check(d.stats.length === 4, `a folder written twice is searched once (${d.stats.length} lookups)`);
d = disk([], [], ['Z:\\']);
check(scanPath('x', { env: { PATH: 'Z:\\tools' }, statSync: d.statSync }) === null && d.stats.length === 1, `an offline drive costs one lookup, not one per extension (${d.stats.length})`);

d = disk([]);
const bad = ['bin', '.', '..', 'C:', '.\\bin', '\\bin', '/usr/bin', 'C:bin', '\\\\', '\\\\host', '\\\\host\\', '\\\\?\\UNC\\host', '\\\\?\\bin', '\\\\.\\C:\\bin'];
scanPath('x.exe', { env: { PATH: bad.join(';') }, statSync: d.statSync });
check(d.stats.length === 0, `relative, rooted and malformed folders aren't searched (${d.stats.join(', ')})`);
d = disk(['\\\\srv\\share\\bin\\x.exe', '\\\\?\\UNC\\srv\\share\\x.exe']);
scanPath('x.exe', { env: { PATH: '\\\\srv\\share\\bin;//srv/share/bin;\\\\?\\UNC\\srv\\share' }, statSync: d.statSync });
check(d.stats.length === 0, `network folders aren't searched (${d.stats.join(', ')})`);
check(scan('x.exe', { PATH: '\\\\?\\C:\\long\\bin\\\\' }, ['\\\\?\\C:\\long\\bin\\x.exe']) === '\\\\?\\C:\\long\\bin\\x.exe', 'a \\\\?\\ folder, one backslash before the name');
check(scan('x.exe', { PATH: '\\\\?\\C:\\' }, ['\\\\?\\C:\\x.exe']) === '\\\\?\\C:\\x.exe', 'a \\\\?\\ drive root');
check(scan('x.exe', { PATH: 'C:\\' }, ['C:\\x.exe']) === 'C:\\x.exe', 'a drive root');
check(scan('x.exe', { PATH: 'C:/tools' }, ['C:\\tools\\x.exe']) === 'C:\\tools\\x.exe', 'forward slashes become backslashes');

check(scan('none.exe', { PATH: TR1 }, []) === null, 'not found: null');
check(scan('x.exe', {}, []) === null, 'no PATH: null');
const names = [null, undefined, 42, '', 'a\\x.exe', 'a/x.exe', 'foo.exe:stream', 'C:x.exe', 'x\0.exe', {}];
check(names.every((n) => scanPath(n, { env: { PATH: 'C:\\bin' }, statSync: () => ({ isFile: () => true, isDirectory: () => true }) }) === null), 'a bad name: null');
const throwing = (p) => {
  if (p === 'C:\\flaky\\x.exe') throw Object.assign(new Error('denied'), { code: 'EPERM' });
  return { isFile: () => p === 'C:\\ok\\x.exe', isDirectory: () => p.endsWith('\\') };
};
check(scanPath('x.exe', { env: { PATH: 'C:\\flaky;C:\\ok' }, statSync: throwing }) === 'C:\\ok\\x.exe', 'a lookup that fails is passed over');

// The real disk: folders named as above, a program in each.
if (process.platform === 'win32') {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'which-'));
  const saved = process.env.PATH;
  const cwd = process.cwd();
  try {
    const dirs = ['Örnek Kullanıcı\\bin', 'Şükrü Ğıöç Test\\bin', "O'Brien’s dir\\bin with space"].map((s) => path.join(root, s));
    for (const [i, dir] of dirs.entries()) {
      fs.mkdirSync(dir, { recursive: true });
      fs.writeFileSync(path.join(dir, `prog${i}.exe`), '');
      const env = { PATH: `C:\\nowhere;"${dir}"`, PATHEXT: '.EXE' };
      const found = scanPath(`prog${i}`, { env });
      check(found !== null && Buffer.from(found).equals(Buffer.from(path.join(dir, `prog${i}.exe`))) && fs.existsSync(found), `the real disk: ${found}`);
    }
    const cmd = which('cmd.exe');
    check(!!cmd && /\\System32\\cmd\.exe$/i.test(cmd), `which('cmd.exe'): ${cmd}`);
    process.env.PATH = `${dirs[0]};${saved || ''}`;
    check(which('prog0.exe') === path.join(dirs[0], 'prog0.exe'), 'which() finds a program in a Turkish folder on PATH');
    // One in the current folder, not on PATH, isn't taken.
    const here = path.join(root, 'here');
    fs.mkdirSync(here);
    fs.writeFileSync(path.join(here, 'onlyhere.exe'), '');
    process.chdir(here);
    check(which('onlyhere.exe') === null, "which() doesn't look in the current folder");
  } finally {
    process.chdir(cwd);
    if (saved === undefined) delete process.env.PATH;
    else process.env.PATH = saved;
    fs.rmSync(root, { recursive: true, force: true });
  }
} else {
  check(typeof which('sh') === 'string', `which('sh') off Windows: ${which('sh')}`);
  console.log('skip the real disk: Windows only');
}

console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

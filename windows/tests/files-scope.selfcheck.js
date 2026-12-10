'use strict';
// files.js, the file side of Source Control's editor: a program (Python's other kinds too, and what installs software or
// connects to another PC) opened from the page is only shown in its folder; a Markdown link or Source Control's Open
// File reaches only a file in its scope, text or not; a picture is read only when it was opened here or sits beside the
// Markdown file showing it; a network path is never looked at. Real files in a temp folder; Electron's shell is a
// stand-in.
//   node tests/files-scope.selfcheck.js
const fs = require('fs');
const os = require('os');
const path = require('path');
const { createFiles } = require('../src/files');
require('../src/i18n').init({ settings: { get: () => 'en' }, web: path.join(__dirname, '..', '..', 'mac', 'Resources', 'web') });

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

// Every file system call that names the network path is noted.
const NET = '\\\\fileserver\\share';
const NET_FWD = '//fileserver/share';
const touched = [];
for (const name of ['existsSync', 'statSync', 'lstatSync', 'realpathSync', 'readFileSync', 'openSync']) {
  const orig = fs[name];
  fs[name] = function (p, ...rest) {
    if (typeof p === 'string' && p.includes('fileserver')) touched.push(`${name} ${p}`);
    return orig.call(this, p, ...rest);
  };
}

const tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'files-scope-')));
const repo = path.join(tmp, 'repo');
const outside = path.join(tmp, 'outside');
const home = path.join(tmp, 'home');
for (const d of [path.join(repo, '.git'), path.join(repo, 'docs'), outside, home]) fs.mkdirSync(d, { recursive: true });
const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0]);
const put = (p, data) => (fs.writeFileSync(p, data), p);
const readme = put(path.join(repo, 'README.md'), '# notes\n');
const guide = put(path.join(repo, 'docs', 'guide.md'), '# guide\n');
const unread = put(path.join(repo, 'docs', 'unread.md'), '# never opened\n');
const text = put(path.join(repo, 'notes.txt'), 'text\n');
const pic = put(path.join(repo, 'pic.png'), PNG);
const blob = put(path.join(repo, 'data.bin'), Buffer.from([1, 0, 2, 0]));
const farText = put(path.join(outside, 'far.txt'), 'far\n');
const farBlob = put(path.join(outside, 'far.bin'), Buffer.from([1, 0, 2, 0]));
const farPic = put(path.join(outside, 'far.png'), PNG);
const ownPic = put(path.join(outside, 'own.png'), PNG);

let shown = [], ran = [], opened = [];
const shell = {
  showItemInFolder: (p) => shown.push(p),
  openPath: (p) => (ran.push(p), Promise.resolve('')),
  openExternal: () => Promise.resolve(),
};
const reset = () => ((shown = []), (ran = []), (opened = []));
const files = createFiles({
  shell, saveDialog: async () => ({ canceled: true }), onOpen: (p) => opened.push(p), userActed: () => true,
  repositories: () => [repo], home,
});

(async () => {
  // ---- what runs is shown in its folder, never started ----
  for (const ext of ['py', 'pyw', 'pyz', 'pyzw', 'pyc', 'pyo', 'msixbundle', 'appinstaller', 'msu', 'diagcab', 'vsto', 'xll', 'rbw', 'rdp',
    'searchconnector-ms', 'theme', 'themepack', 'deskthemepack']) {
    reset();
    files.openOutside(put(path.join(outside, `tool.${ext}`), Buffer.from([0, 1])));
    check(shown.length === 1 && ran.length === 0, `.${ext}: shown in its folder, not run`);
  }
  reset();
  files.openOutside(put(path.join(outside, 'paper.pdf'), Buffer.from([0, 1])));
  check(ran.length === 1 && shown.length === 0, '.pdf: opened in its app');

  // ---- a Markdown link (`from`): only inside the repository of a Markdown file the page reads ----
  files.allow(readme);
  const link = (p, from = readme) => files.handle({ type: 'openPath', path: p, from });
  reset();
  check((await link(text)) === null && opened[0] === text, 'link: a text file in the repository opens in the editor');
  reset();
  check((await link(blob)) === null && ran[0] === blob && !opened.length, 'link: another file in the repository opens in its app');
  reset();
  let r = await link(farText);
  check(r && r.error && !opened.length && !ran.length, 'link: a text file outside the repository is refused');
  reset();
  r = await link(farBlob);
  check(r && r.error && !ran.length && !shown.length, 'link: another file outside the repository is refused, not opened');
  reset();
  r = await link(blob, unread);
  check(r && r.error && !ran.length, 'link: from a Markdown file the page never opened, refused');
  files.allow(text);
  reset();
  r = await link(blob, text);
  check(r && r.error && !ran.length, 'link: from a file that is not Markdown, refused');
  // One saved on a share (a Save As can put it there) is the page's, yet nothing beside it is looked up.
  files.allow(`${NET_FWD}/README.md`);
  reset();
  r = await link(blob, `${NET_FWD}/README.md`);
  check(r && r.error && !ran.length, 'link: from a Markdown file on a network path, refused');

  // ---- Source Control's Open File (no `from`): only inside a repository it lists ----
  const openFile = (p) => files.handle({ type: 'openPath', path: p, cwd: repo });
  reset();
  check((await openFile(path.join(repo, 'docs', 'guide.md'))) === null && opened[0] === guide, 'Open File: a text file in a listed repository opens');
  reset();
  check((await openFile(pic)) === null && ran[0] === pic, 'Open File: another file in a listed repository opens in its app');
  reset();
  r = await openFile(farText);
  check(r && r.error && !opened.length, 'Open File: a text file outside the listed repositories is refused');
  reset();
  r = await openFile(farBlob);
  check(r && r.error && !ran.length && !shown.length, 'Open File: another file outside them is refused, not opened');

  // ---- pictures ----
  const image = (p, from) => files.handle({ type: 'image', path: p, ...(from ? { from } : {}) });
  r = await image(pic, readme);
  check(r && typeof r.url === 'string' && r.url.startsWith('data:image/png;base64,'), 'a picture beside the Markdown file showing it is read');
  r = await image(farPic, readme);
  check(r && r.error && !r.url, 'a picture outside that Markdown file\'s repository is refused');
  r = await image(pic);
  check(r && r.error, 'a picture with no Markdown file showing it, never opened here, is refused');
  r = await image(pic, unread);
  check(r && r.error, 'a picture from a Markdown file the page never opened is refused');
  r = await image(pic, text);
  check(r && r.error, 'a picture from a file that is not Markdown is refused');
  files.allow(ownPic);
  r = await image(ownPic);
  check(r && typeof r.url === 'string', 'a picture opened here is read');
  r = await image(`${NET}\\pic.png`, readme);
  check(r && r.error, 'a picture on a network path is refused');
  r = await image(pic, `${NET_FWD}/README.md`);
  check(r && r.error, 'a picture from a Markdown file on a network path is refused');
  r = await files.handle({ type: 'openPath', path: `${NET}\\notes.txt`, from: readme });
  check(r && r.error, 'a link to a network path is refused');
  check(touched.length === 0, `no file system call named a network path${touched.length ? `: ${touched.join(', ')}` : ''}`);

  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

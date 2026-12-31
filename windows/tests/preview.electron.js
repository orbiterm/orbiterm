'use strict';
// The Markdown preview's HTML (web/file-editor.js safeBody): nothing in a file makes this PC contact a network share or
// restyles the app, and a README's usual HTML stays. In a hidden window; every request is cancelled before it leaves.
//   npx electron tests/preview.electron.js
const { app, BrowserWindow } = require('electron');
const fs = require('fs');
const path = require('path');

const web = path.join(__dirname, '..', '..', 'mac', 'Resources', 'web');
const src = fs.readFileSync(path.join(web, 'file-editor.js'), 'utf8');
const from = src.indexOf('  const PREVIEW ='), to = src.indexOf('\n', src.indexOf('  const elsewhere ='));
const UNC = ['//localhost/s/x.png?', '\\\\localhost\\s\\x.png?', 'file://localhost/s/x.png?'];
const HOSTILE = UNC.flatMap((u) => [
  `<img src="${u}img">`, `<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" srcset="${u}srcset 1x">`, `<img srcset="https://a.invalid/x 1x,${u}comma 2x">`,
  `<picture><source srcset="${u}picture"><img alt="x"></picture>`, `<video src="${u}video" poster="${u}poster" autoplay></video>`, `<video autoplay><source src="${u}vsource"></video>`,
  `<audio src="${u}audio" autoplay></audio>`, `<div style="background:url('${u}style')">x</div>`, `<div style="background-image:\\75rl('${u}escaped')">x</div>`, `<table background="${u}background"><tr><td>x</td></tr></table>`,
  `<style>body{background:url('${u}styletag')} body{--leak:1}</style>`, `<p>x</p><style>@import '${u}import';</style>`, `<svg><image href="${u}svg"/><image xlink:href="${u}xlink"/></svg>`,
  `<input type="image" src="${u}input">`, `<link rel="stylesheet" href="${u}link">`, `<object data="${u}object"></object>`, `<iframe src="${u}iframe"></iframe>`, `<div style="border-image:image-set('${u}imageset' 1x) 1">x</div>`,
]).join('\n');
const USUAL = `<p align="center"><img src="https://img.invalid/badge.svg" width="120" style="width: 120px; position: fixed"></p>
<picture><source media="(prefers-color-scheme: dark)" srcset="https://img.invalid/dark.png"><img src="docs/logo.png" alt="logo"></picture>
<details><summary>More</summary><b>x</b></details><table><tr><td align="right" style="text-align: right; color: rgb(1, 2, 3)">1</td></tr></table>`;

app.commandLine.appendSwitch('disable-gpu');
app.whenReady().then(async () => {
  let failed = 0;
  const check = (ok, what) => {
    if (!ok) failed++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  };
  const w = new BrowserWindow({ show: false, webPreferences: { contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  const asked = new Set();
  w.webContents.session.webRequest.onBeforeRequest((d, cb) => {
    const away = /^file:\/\/[^/]/.test(d.url) || /^https?:/.test(d.url);
    if (away) asked.add(d.url);
    cb({ cancel: away });
  });
  const page = path.join(app.getPath('temp'), `orb-preview-${process.pid}.html`);
  const url = (f) => require('url').pathToFileURL(path.join(web, 'editor', f)).href;
  fs.writeFileSync(page, `<!doctype html><meta charset="utf-8"><body><div id="p"></div><script src="${url('monaco.js')}"></script>`);
  try {
    await w.loadFile(page);
    const put = (html) => w.webContents.executeJavaScript(`(() => { ${src.slice(from, to)}
      const p = document.getElementById('p'); p.textContent = ''; p.append(safeBody(${JSON.stringify(html)})); return p.innerHTML; })()`);
    const wait = (ms) => new Promise((r) => setTimeout(r, ms));
    // The page does ask when it isn't cleaned: the check sees such a request.
    await w.webContents.executeJavaScript(`document.getElementById('p').innerHTML = ${JSON.stringify(`<img srcset="${UNC[0]}control 1x">`)}; 0`);
    await wait(1000);
    check([...asked].some((a) => a.includes('control')), '(an uncleaned one is asked for)');
    asked.clear();
    await put(HOSTILE);
    await wait(3000);
    const shares = [...asked].filter((a) => a.startsWith('file:'));
    check(!shares.length, `no network share is asked for${shares.length ? `: ${shares.join(' ')}` : ''}`);
    check((await w.webContents.executeJavaScript("getComputedStyle(document.body).getPropertyValue('--leak')")) === '', "the file's CSS doesn't reach the app");
    const kept = await put(USUAL);
    check(kept.includes('src="https://img.invalid/badge.svg"') && kept.includes('srcset="https://img.invalid/dark.png"'), 'pictures from the web stay');
    check(kept.includes('data-beside="docs/logo.png"'), 'a picture beside the file is left to the app');
    check(/width: 120px/.test(kept) && !/position/.test(kept) && /text-align: right/.test(kept) && /rgb\(1, 2, 3\)/.test(kept), 'plain styles stay, a position goes');
    const dressed = await put('<div class="askbox wr-root" id="boot">x</div><form action="//localhost/s"><b>y</b></form><pre><code class="language-js askbox">z</code></pre>');
    const reach = await put('<button popovertarget="md-x" data-act="discard" commandfor="md-x" command="show-popover">b</button><div id="x" popover="manual">p</div><label for="boot">l</label>');
    check(!/popover|data-|command|for=/.test(reach) && reach.includes('>b</button>') && reach.includes('id="md-x"'), 'nothing in the file reaches a control or the space outside the preview');
    check(!/askbox|wr-root|id="boot"|<form/.test(dressed) && dressed.includes('class="language-js"') && dressed.includes('<b>y</b>'), "the app's own classes and ids aren't the file's to use");
    check(kept.includes('<details>') && kept.includes('align="center"'), "a README's usual HTML stays");
  } catch (e) {
    check(false, e.stack);
  }
  fs.rmSync(page, { force: true });
  console.log(failed ? `${failed} FAILED` : 'all passed');
  app.exit(failed ? 1 : 0);
});

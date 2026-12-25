'use strict';
// Listing a folder in the picker never starts a program lying in it (overlay.js hiddenNames). Windows only: the planted
// cmd.exe is a harmless program, compiled here, that leaves a marker.
//   node tests/picker-planted.selfcheck.js
if (process.platform !== 'win32') {
  console.log('skipped: Windows only');
  process.exit(0);
}
// Some shells set this, which hides the fault being checked.
delete process.env.NoDefaultCurrentDirectoryInExePath;
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

let failed = 0;
const check = (ok, what) => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
};
const W = fs.mkdtempSync(path.join(os.tmpdir(), 'orb-picker-'));
const marker = path.join(W, 'ran');
const here = path.join(W, 'repo');
(async () => {
  try {
    fs.mkdirSync(path.join(here, 'shown'), { recursive: true });
    fs.mkdirSync(path.join(here, 'secret'));
    const sys = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32');
    cp.execFileSync(path.join(sys, 'attrib.exe'), ['+h', path.join(here, 'secret')], { windowsHide: true });
    fs.writeFileSync(path.join(W, 'm.cs'), `static class P { static void Main() { System.IO.File.WriteAllText(@"${marker}", "x"); } }`);
    const csc = path.join(process.env.SystemRoot || 'C:\\Windows', 'Microsoft.NET', 'Framework64', 'v4.0.30319', 'csc.exe');
    cp.execFileSync(csc, ['/nologo', '/target:winexe', `/out:${path.join(here, 'cmd.exe')}`, path.join(W, 'm.cs')], { windowsHide: true });
    // The way it was: the marker shows the planted program does run when only its name is given.
    await new Promise((r) => cp.execFile('cmd.exe', ['/d', '/c', 'exit'], { cwd: here, windowsHide: true }, r));
    check(fs.existsSync(marker), '(a bare name would run it)');
    fs.rmSync(marker, { force: true });
    const { hiddenNames } = require('../src/overlay');
    const hidden = await hiddenNames(here);
    check(!fs.existsSync(marker), 'a cmd.exe in the folder is not run');
    check(hidden.has('secret') && !hidden.has('shown'), 'hidden folders are still found');
  } catch (e) {
    check(false, e.stack);
  } finally {
    fs.rmSync(W, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  console.log(failed ? `${failed} FAILED` : 'all passed');
  process.exit(failed ? 1 : 0);
})();

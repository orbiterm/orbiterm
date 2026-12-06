'use strict';
// The env view's text view (pages/env.js fillDraft / applyDraft over envbridge.js 'text' and 'parse'): a file's text
// survives lines -> text -> lines unchanged (comments, quotes, export, LF/CRLF, final newline), pasted KEY=value lines
// all become variables, and a text over 1 MB (the BOM counted) is refused either way.
//   node tests/envtext.selfcheck.js
const assert = require('assert');
const { createEnvBridge } = require('../src/envbridge');
const { MAX_SIZE } = require('../src/envfiles');

let handler = null;
createEnvBridge({
  ipcMain: { handle: (_name, f) => (handler = f) },
  chatOf: () => [1, {}],
  clipboard: { writeText() {} },
  streamer: { on: false, fake: (_k, s) => s, folder: (s) => s },
  tildify: (s) => s,
  home: '/',
});
const ask = (q) => handler({ sender: {} }, q);
const linesOf = async (text) => {
  const r = await ask({ type: 'parse', text });
  assert.ok(!r.error, r.error);
  return { lines: JSON.parse(r.linesJSON), finalNewline: r.finalNewline };
};
const textOf = async (lines, crlf, finalNewline) => (await ask({ type: 'text', lines, crlf, finalNewline })).text;
const pairs = (lines) => lines.filter((l) => l.kind === 'pair').length;

const base = '# comment\nexport A=1\nB="q # x" # tail\nC=\'single\'\n\n# D=off\nE="two\nlines"\nnot a pair';
const samples = [base, base + '\n', base.replace(/\n/g, '\r\n'), base.replace(/\n/g, '\r\n') + '\r\n', ''];

(async () => {
  for (const file of samples) {
    const crlf = file.includes('\r\n');
    // Opened as the file is: the text view shows exactly what would be saved.
    const read = await linesOf(file);
    assert.strictEqual(await textOf(read.lines, crlf, read.finalNewline), file);
    // As the page does it: the textarea's \n-only text, the file's line end put back, many lines pasted at the end.
    const draft = file.replace(/\r\n/g, '\n') + (file && !file.endsWith('\n') ? '\n' : '') + 'X=1\nexport Y="a b"\n# Z=3\n';
    const typed = crlf ? draft.replace(/\n/g, '\r\n') : draft;
    const got = await linesOf(typed);
    assert.strictEqual(pairs(got.lines), pairs(read.lines) + 3);
    assert.strictEqual(await textOf(got.lines, crlf, got.finalNewline), typed);
  }
  const big = await ask({ type: 'parse', text: 'A=' + 'x'.repeat(MAX_SIZE) });
  assert.strictEqual(big.error, 'tooBig');
  // The BOM counts toward the 1 MB, as the Mac counts it.
  assert.ok(!(await ask({ type: 'parse', text: 'x'.repeat(MAX_SIZE - 2) })).error);
  assert.strictEqual((await ask({ type: 'parse', text: 'x'.repeat(MAX_SIZE - 2), bom: true })).error, 'tooBig');
  // Lines that would make more than a file may hold aren't made into a text.
  const half = { kind: 'other', raw: 'x'.repeat(MAX_SIZE / 2 + 1) };
  assert.strictEqual((await ask({ type: 'text', lines: [half, half] })).error, 'tooBig');
  console.log('envtext selfcheck ok');
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});

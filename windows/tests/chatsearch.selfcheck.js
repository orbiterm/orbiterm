'use strict';
// chatsearch.js: what was said in made-up Claude Code, Codex and Antigravity records is found (the prompts and the replies, not
// the tools' output), in any case, Turkish i's included, with its secrets masked; a new search ends the one before; and huge,
// locked, broken or missing files, long lines and slow disks hold nothing up. And chatlist.js's `searchable`: not the archived
// or deleted chats.
//   node tests/chatsearch.selfcheck.js
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'chatsearch-selfcheck-'));
process.env.LOCALAPPDATA = tmp; // engine.js reads nothing of this PC's
const { createChatSearch, matcher, snippet, around, searchAll } = require('../src/chatsearch');
const { redactMore } = require('../src/mcpshared');

const lines = (list) => list.map((r) => (typeof r === 'string' ? r : JSON.stringify(r))).join('\n') + '\n';
const user = (content, more) => ({ type: 'user', message: { role: 'user', content }, ...more });
const says = (text, more) => ({ type: 'assistant', message: { role: 'assistant', content: [{ type: 'text', text }] }, ...more });
const event = (payload) => ({ timestamp: '2026-01-01T00:00:00Z', type: 'event_msg', payload });
let made = 0;
const chats = [];
function chat(id, tool, content) {
  const file = path.join(tmp, `${++made}-${id}.jsonl`);
  fs.writeFileSync(file, content);
  chats.push({ id, tool, path: file });
  return file;
}

chat('claude', 'claude', lines([
  user('Please move the İSTANBUL warehouse export to the nightly job'),
  { type: 'assistant', message: { content: [{ type: 'thinking', thinking: 'thoughtword' }, { type: 'text', text: 'Done.\nThe "nightly"\n  job runs it now 🙂' }, { type: 'tool_use', input: { command: 'commandword' } }] } },
  user([{ type: 'tool_result', content: 'outputword in a file' }]),
  user([{ type: 'text', text: 'pictureword' }, { type: 'image', source: { type: 'base64', data: 'A'.repeat(200_000) } }]),
  user('metaword', { isMeta: true }),
  says('sideword', { isSidechain: true }),
  user('<command-name>/tagword</command-name>'),
  user('Şu ISIL IŞIK ayarı <system-reminder>reminderword</system-reminder> kalsın'),
  { type: 'summary', summary: 'summaryword' },
]));
chat('codex', 'codex', lines([
  { type: 'session_meta', payload: { cwd: 'C:\\metaword' } },
  event({ type: 'user_message', message: 'codexoldprompt' }),
  event({ type: 'agent_message', message: 'codexoldreply' }),
  event({ type: 'item_completed', item: { type: 'UserMessage', content: [{ text: 'codexnewprompt' }] } }),
  event({ type: 'item_completed', item: { type: 'AgentMessage', content: [{ text: 'codexnewreply' }] } }),
  { type: 'response_item', payload: { type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'codexitem' }] } },
  { type: 'response_item', payload: { type: 'message', role: 'user', content: [{ type: 'input_text', text: '<environment_context>envword</environment_context>' }] } },
  { type: 'response_item', payload: { type: 'message', role: 'developer', content: [{ type: 'input_text', text: 'devword' }] } },
  { type: 'response_item', payload: { type: 'function_call_output', output: 'outputword' } },
]));
chat('agy', 'antigravity', lines([
  { type: 'USER_INPUT', content: '<USER_REQUEST>\nagyprompt a < b\n</USER_REQUEST><ADDITIONAL_METADATA>agymeta</ADDITIONAL_METADATA>' }, // Go writes < as \u003c
  { type: 'PLANNER_RESPONSE', content: 'agyreply', tool_calls: [{ args: 'agycall' }] },
  { type: 'SYSTEM_MESSAGE', content: 'agysystem' },
]).replace(/</g, '\\u003c'));
chats.push({ id: 'cursor', tool: 'cursor', path: path.join(tmp, 'meta.json') });
fs.writeFileSync(path.join(tmp, 'meta.json'), lines([user('codexoldprompt')]));

const events = [];
let fake = null, resolveDone = null;
const list = { items: chats };
const S = createChatSearch({
  items: () => list.items, mask: redactMore, madeUp: (s) => (fake ? fake(s) : null),
  send(r) {
    events.push(r);
    if (r.done && resolveDone) resolveDone();
  },
});
let n = 0;
async function find(q) {
  const mine = ++n;
  events.length = 0;
  const done = new Promise((r) => (resolveDone = r));
  if (!S.start(q, mine)) return null;
  await done;
  assert(events.every((e) => e.n === mine), 'every answer names its search');
  return { hits: events.flatMap((e) => e.hits), last: events[events.length - 1] };
}
const ids = async (q) => (await find(q)).hits.map((h) => h.id).join();

async function main() {
  // ---------- what is looked in ----------
  assert.strictEqual(await find('ab'), null, 'too short');
  assert.strictEqual(await find('   '), null);
  for (const q of ['codexoldprompt', 'codexoldreply', 'codexnewprompt', 'CodexNewReply', 'codexitem']) assert.strictEqual(await ids(q), 'codex', q);
  for (const q of ['agyprompt', 'agyreply', 'a < b']) assert.strictEqual(await ids(q), 'agy', q);
  for (const q of ['pictureword', 'nightly job', '"nightly" job runs', 'EXPORT TO THE']) assert.strictEqual(await ids(q), 'claude', q);
  for (const q of ['outputword', 'thoughtword', 'commandword', 'metaword', 'sideword', 'tagword', 'reminderword', 'summaryword', 'envword', 'devword', 'agymeta', 'agycall', 'agysystem', 'type":"', 'nightlyjob']) {
    assert.strictEqual(await ids(q), '', `${q} is nobody's words`);
  }
  const one = (await find('warehouse  export')).hits[0];
  assert.deepStrictEqual(one, { id: 'claude', before: 'Please move the İSTANBUL ', match: 'warehouse export', after: ' to the nightly job' });

  // ---------- Turkish ----------
  for (const q of ['istanbul', 'İstanbul', 'ISTANBUL', 'ıstanbul', 'i\u0307stanbul', 'ısıl ışık', 'ISIL IŞIK', 'isil işik', 'ışık AYARI', 'şu ısıl']) assert.strictEqual(await ids(q), 'claude', q);
  assert.strictEqual(await ids('isil isik'), '', 's is not ş');
  assert(matcher('istanbul').text.test('i\u0307stanbul'), 'İ in lower case, as JavaScript writes it');
  for (const q of ['(', '[a-z]+', '.*+?^${}()|[]\\/', '$&', '\\u0041', 'a|b', '-----', '🙂🙂🙂']) assert.strictEqual(await ids(q.padEnd(3, '(')), '', `${q} is only text`);
  assert.strictEqual(await ids('now 🙂'), 'claude');

  // ---------- secrets ----------
  const key = 'sk-ant-' + 'aB3dE5gH7jK9mN1pQ2rS4tU6';
  const jwt = `eyJ${'hbGciOiJIUzI1'.repeat(30)}.${'eyJzdWIiOiIx'.repeat(40)}.${'c2lnbmF0dXJl'.repeat(10)}`;
  const pem = `-----BEGIN RSA PRIVATE KEY-----\n${Array.from({ length: 40 }, (_, i) => `MIIE/ab${i}+Qx/9/zk/`.repeat(4)).join('\n')}\nneedleinkey\n${'Zz9/'.repeat(300)}\n-----END RSA PRIVATE KEY-----`;
  chat('secrets', 'claude', lines([
    user(`deploykey is ${key} and keep it`),
    says(`the tokenword ${jwt} afterjwt ends`),
    user(`DB_PASSWORD=hunter2hunter2 nextword postgres://admin:s3cretpw@db.example/x urlword`),
    says(`before ${pem} afterpem`),
  ]));
  const shown = async (q) => {
    const h = (await find(q)).hits.find((x) => x.id === 'secrets');
    assert(h, q);
    return `${h.before}[${h.match}]${h.after}`;
  };
  assert.strictEqual(await shown('deploykey'), '[deploykey] is ‹•••› and keep it');
  assert.strictEqual(await shown('keep it'), 'deploykey is ‹•••› and [keep it]');
  // Looking for the secret itself finds the chat; its words stay masked.
  const itself = await shown(key.slice(9, 24));
  assert(itself.includes('[]'), 'nothing marked');
  assert.strictEqual(itself.replace('[]', ''), 'deploykey is ‹•••› and keep it');
  assert((await shown('afterjwt')).includes('‹•••› [afterjwt] ends'));
  for (const q of ['tokenword', 'nextword', 'urlword', 'needleinkey', 'afterpem', 'before']) {
    const s = await shown(q);
    assert(!/hbGci|c2lnbm|hunter2|s3cretpw|MIIE|Zz9/.test(s), `${q}: ${s}`);
  }
  // A page without a space to cut at: found, without its words.
  assert.strictEqual(around('x'.repeat(20_000), 10_000, 5), null);
  assert.strictEqual(snippet(null, 'abc', redactMore), null);
  // Cut in the middle of an emoji: no half of one.
  const smile = '🙂'.repeat(200);
  const cutAt = snippet({ text: `${smile} word ${smile}`, at: smile.length + 1, len: 4 }, 'word', (s) => s);
  assert(!/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/.test(cutAt.before + cutAt.after));
  chats.pop();

  // ---------- streamer mode ----------
  fake = () => 'made up';
  assert.deepStrictEqual((await find('warehouse')).hits, [{ id: 'claude', before: '', match: '', after: 'made up', made: true }]);
  fake = null;
  events.length = 0;
  let first = null;
  const again = new Promise((r) => (resolveDone = r));
  assert.strictEqual(S.again(), true);
  first = events[0];
  await again;
  assert.deepStrictEqual(first, { n, hits: [], fresh: true }, 'the words on screen go at once');
  assert.strictEqual(events[1].hits[0].match, 'warehouse');

  // ---------- broken, gone, locked, odd ----------
  const good = chats.splice(0);
  chat('broken', 'claude', `{"type":"user","message":{"content":"needle half a rec\n\u0000\u0000needle\n[1,2,"needle"]\nnull\n"needle"\n{"type":"user","message":null,"x":"needle"}\n{"type":"user","message":{"content":[null,7,{"type":"text","text":9}]},"x":"needle"}\n` + lines([user('the needle is here')]));
  chat('bytes', 'claude', Buffer.concat([Buffer.from([0xff, 0xfe, 0xc3, 0x28, 10]), Buffer.from(lines([user('needle')]))]));
  chat('crlf', 'claude', lines([user('needle')]).replace(/\n/g, '\r\n'));
  chat('nolineend', 'claude', JSON.stringify(user('needle at the end')));
  chat('empty', 'claude', '');
  chat('nested', 'claude', `${'['.repeat(100_000)}needle\n`);
  chats.push({ id: 'gone', tool: 'claude', path: path.join(tmp, 'gone.jsonl') }, { id: 'folder', tool: 'claude', path: tmp },
    { id: 'share', tool: 'claude', path: '\\\\server\\share\\x.jsonl' }, { id: 'relative', tool: 'claude', path: 'x.jsonl' }, { id: 'nopath', tool: 'claude' }, { id: 'odd', tool: '__proto__', path: path.join(tmp, 'x') }, null);
  assert.strictEqual(await ids('needle'), 'broken,bytes,crlf,nolineend');
  if (process.platform === 'win32') {
    // Another program has it to itself.
    const file = chat('locked', 'claude', lines([user('needle')]));
    const cp = require('node:child_process');
    const ps = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    const holder = cp.spawn(ps, ['-NoProfile', '-NonInteractive', '-Command', '$f = [IO.File]::Open($env:LOCK_FILE, "Open", "ReadWrite", "None"); "held"; [Console]::In.ReadLine() | Out-Null; $f.Close()'], { env: { ...process.env, LOCK_FILE: file }, windowsHide: true });
    await new Promise((r) => holder.stdout.once('data', r));
    assert.throws(() => fs.openSync(file, 'r'));
    assert.strictEqual(await ids('needle'), 'broken,bytes,crlf,nolineend', 'a locked file is passed over');
    holder.stdin.end('\n');
    await new Promise((r) => holder.once('exit', r));
    assert.strictEqual(await ids('needle'), 'broken,bytes,crlf,nolineend,locked');
  }

  // ---------- limits ----------
  const pad = lines(Array.from({ length: 40 }, (_, i) => says(`filler ${i} ${'x'.repeat(200)}`)));
  const long = [chat('long', 'claude', lines([user('early needle')]) + pad + lines([says('z'.repeat(9000) + ' needle')]) + pad + lines([user('late needle')]))].map((p) => ['claude', p]);
  const run = (query, files, limits, stop = () => false) => {
    const found = [];
    return { ...searchAll({ query, files, limits }, stop, (i, ctx) => found.push([i, ctx && ctx.text])), found };
  };
  // Pieces of every size cut the lines (and the letters) anywhere.
  for (const chunk of [7, 64, 1000, 4096, 1 << 20]) {
    for (const [q, want] of [['early needle', 'early needle'], ['late needle', 'late needle'], ['filler 39', `filler 39 ${'x'.repeat(200)}`]]) {
      assert.strictEqual(run(q, long, { chunk }).found[0][1], want, `${q} in pieces of ${chunk}`);
    }
  }
  const letters = [['claude', chat('letters', 'claude', lines([user('ığüşöç İĞÜŞÖÇ 🙂 needle')]))]];
  for (const chunk of [1, 2, 3, 5]) assert.strictEqual(run('öç 🙂', letters, { chunk }).found.length, 1);
  assert.deepStrictEqual(run('z needle', long, { line: 5000, chunk: 512 }), { part: false, more: false, found: [] }, 'a line too long is passed over');
  assert.strictEqual(run('late needle', long, { line: 5000, chunk: 512 }).found.length, 1, 'and the ones after it are read');
  assert.deepStrictEqual(run('early needle', long, { file: 2000 }), { part: true, more: false, found: [] }, "only a huge file's end, and it says so");
  assert.strictEqual(run('late needle', long, { file: 2000 }).found.length, 1);
  const many = Array.from({ length: 5 }, () => long[0]);
  assert.deepStrictEqual([run('needle', many, { hits: 2 }).found.length, run('needle', many, { hits: 2 }).more], [2, true]);
  assert.deepStrictEqual(run('nowhere', many, { ms: -1 }), { part: true, more: false, found: [] }, 'out of time');
  let turns = 0;
  assert.strictEqual(run('filler', many, { chunk: 64 }, () => ++turns > 3).found.length, 0);
  assert.strictEqual(turns, 4, 'told to stop, it stops at the next piece');

  // ---------- a new search ends the one before, and the app's own turn is never taken ----------
  const big = path.join(tmp, 'big.jsonl');
  const block = Buffer.from(lines(Array.from({ length: 2000 }, (_, i) => says(`line ${i} ${'lorem ipsum dolor '.repeat(50)}`))));
  const fd = fs.openSync(big, 'w');
  for (let i = 0; i < 60; i++) fs.writeSync(fd, block);
  fs.closeSync(fd);
  chats.length = 0;
  for (let i = 0; i < 8; i++) chats.push({ id: `big${i}`, tool: 'claude', path: big });
  chats.push(...good);
  let worst = 0, before = performance.now();
  const beat = setInterval(() => {
    worst = Math.max(worst, performance.now() - before - 5);
    before = performance.now();
  }, 5);
  events.length = 0;
  const olds = [++n, ++n, ++n];
  for (const k of olds) {
    // "lorem" is on every line, "loremx" on none: all of it is read.
    S.start(`lorem ipsum nowhere${k}`, k);
    await new Promise((r) => setTimeout(r, 60));
  }
  const t0 = performance.now();
  const last = await find('warehouse');
  const took = performance.now() - t0;
  clearInterval(beat);
  assert.deepStrictEqual(last.hits.map((h) => h.id), ['claude']);
  events.length = 0;
  S.start('warehouse', ++n);
  S.stop();
  await new Promise((r) => setTimeout(r, 400));
  assert.deepStrictEqual(events, [], 'stopped: nothing more is said');
  console.log(`after three cancelled searches the fourth took ${Math.round(took)} ms over ${Math.round((8 * fs.statSync(big).size) >> 20)} MB; the app's longest wait was ${Math.round(worst)} ms`);
  assert(worst < 250, `the main thread waited ${worst} ms`);

  // ---------- the list's own part ----------
  const { createChatList } = require('../src/chatlist');
  const kept = {};
  const L = createChatList({ settings: { get: (k) => kept[k], set: (k, v) => (kept[k] = v) }, trashOps: { deletable: () => true }, onErased() {} });
  const item = (id, cwd, tool) => ({ id, cwd, tool, path: `C:\\r\\${id}.jsonl`, mtime: 100 - id.charCodeAt(0), size: 1, title: id, lastPrompt: '' });
  L.setItems([item('a', 'C:\\one'), item('b', 'C:\\one', 'codex'), item('c', 'C:\\two'), item('d', 'C:\\one'), { ...item('e', 'C:\\one'), path: '' }]);
  L.setLive([{ sessionId: 'live', cwd: 'C:\\one', status: 'busy', name: 'Claude' }]);
  L.toggleArchived('a');
  L.setFolder('C:\\two', true);
  L.delete([item('d', 'C:\\one')]);
  assert.deepStrictEqual(L.searchable(), [{ id: 'b', tool: 'codex', path: 'C:\\r\\b.jsonl' }], 'not the archived, the deleted, or one with no record');
  L.toggleArchived('a');
  assert.deepStrictEqual(L.searchable().map((x) => x.id), ['a', 'b'], 'newest first');
  console.log('chatsearch selfcheck: ok');
}

main().then(() => 0, (e) => (console.error(e), 1)).then((code) => {
  S.close();
  setTimeout(() => {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    process.exit(code);
  }, 200);
});

'use strict';
// "While you were away" (src/recap.js) end to end on synthetic records: what each session did since then, and when the
// dashboard offers it.
//   node tests/recap.selfcheck.js
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createRecap, isTest, testedOf, AWAY_MS, HIDDEN_MS } = require('../src/recap');
const E = require('../src/engine');

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'orbiterm-recap-'));
const CWD = path.resolve('/code/shop'); // never made: a temp folder's files don't count
const NOW = Date.now(), MIN = 60_000;
const tools = { costOf: E.costOf, seekTime: E.seekTime, trim: E.withoutImages, redact: E.redact, codexCall: E.codexCall, codexCommand: E.codexCommand, codexExit: E.codexExit, codexOk: E.codexOk, codexChanges: E.codexChanges };

let n = 0;
const at = (min) => new Date(NOW - min * MIN).toISOString();
const say = (min, text, over = {}) => ({ type: 'user', timestamp: at(min), message: { content: text }, ...over });
const reply = (min, content, over = {}) => ({ type: 'assistant', timestamp: at(min), cwd: CWD, message: { id: `m${++n}`, model: 'claude-sonnet-4-5', content: typeof content === 'string' ? [{ type: 'text', text: content }] : content, usage: { input_tokens: 100, output_tokens: 10 } }, ...over });
const call = (min, name, input, result = 'ok', error = false) => {
  const id = `t${++n}`;
  const rec = [reply(min, [{ type: 'tool_use', id, name, input }])];
  if (result !== null) rec.push({ type: 'user', timestamp: at(min - 0.1), message: { content: [{ type: 'tool_result', tool_use_id: id, content: result, ...(error ? { is_error: true } : {}) }] } });
  return rec;
};
const files = new Map();
function session(id, records, s = {}) {
  const f = path.join(dir, `${id}.jsonl`);
  fs.writeFileSync(f, `${records.flat().map((r) => JSON.stringify(r)).join('\n')}\n{"half a li`);
  files.set(id, f);
  return { sessionId: id, pid: 1, cwd: CWD, status: 'idle', name: 'shop', title: id, prompt: '', statusSince: NOW - 20 * MIN, waitingFor: null, ...s };
}

(async () => {
  for (const c of ['npm test', 'cd web && npm run test:unit', 'CI=1 npx vitest run', 'node tests/a.selfcheck.js', 'pytest -q', 'go test ./...', 'cargo test', '.\\gradlew.bat test', 'python -m pytest']) assert(isTest(c), c);
  for (const c of ['npm run build', 'grep -r test .', 'git commit -m "npm test"', 'cat tests/a.js', 'echo test', 'node server.js']) assert(!isTest(c), c);

  for (const c of ['git commit -m "x\nnpm test passes now"', "cat > a.md <<'EOF'\nnpm test\nEOF", 'grep -rE "vitest|jest" package.json', "rg 'mocha|pytest|jest'", 'npx jest --version', 'npm test --help', 'pytest --collect-only', 'echo hi # npm test']) assert(!isTest(c), c);
  for (const c of ['cat <<< "hello"\nnpm test', 'x=$((1<<3))\nnpm test', "# don't skip\nnpm test", '(npm test)', 'timeout 60 npm test', 'npm.cmd test', 'npx vitest run "src/a.test.js"', 'npm test 2>&1']) assert(isTest(c), c);
  for (const [c, end, want] of [
    ['npm test', 'ok', 'ok'], ['npm test && echo hi', 'ok', 'ok'], ['npm test || true', 'ok', 'unknown'], ['npm test > o.log; echo $?', 'ok', 'unknown'],
    ['npm test | tail -5', 'ok', 'unknown'], ['npm test > t.log 2>&1 &', 'ok', 'unknown'], ['npm run dev & npm test', 'ok', 'ok'], ['npm test 2>&1', 'ok', 'ok'], ['npm test', 'failed', 'failed'], ['cd web && npm test', 'failed', 'failed'], ['npm run lint && npm test', 'failed', 'unknown'],
  ]) assert.strictEqual(testedOf(c, end), want, `${c}: ${end}`);

  const live = [
    session('edits', [
      say(300, 'an old prompt'), call(299, 'Edit', { file_path: path.join(CWD, 'old.js'), old_string: 'a', new_string: 'b' }),
      say(50, 'add a cart'), say(49, 'Caveat: not typed', { isMeta: true }), say(49, '<task-notification>x</task-notification>'),
      call(45, 'Edit', { file_path: path.join(CWD, 'src', 'cart.js'), old_string: 'one', new_string: 'one\ntwo\n' }),
      call(44, 'Edit', { file_path: path.join(CWD, 'src', 'cart.js'), old_string: 'x\ny', new_string: 'z' }),
      call(43, 'Edit', { file_path: path.join(CWD, 'src', 'no.js'), old_string: 'x', new_string: 'z' }, 'String to replace not found', true),
      call(42, 'Bash', { command: 'npm test' }, 'Exit code 1\n1 failing', true),
      call(41, 'Bash', { command: 'rm notes.txt' }),
      call(40, 'Bash', { command: 'npm test' }, 'all pass'),
      call(39, 'Bash', { command: 'git push --force' }, "The user doesn't want to proceed with this tool use.", true),
      reply(38, 'The cart is in.\nToken sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'),
    ]),
    session('failing', [say(30, 'fix the build'), call(29, 'Bash', { command: 'npm test' }, 'Exit code 2', true), reply(28, 'Still red.')]),
    session('asks', [say(30, 'install it'), call(29, 'Bash', { command: 'npm i x' }, null)], { status: 'waiting', waitingFor: 'approval: npm i x' }),
    session('error', [say(30, 'go'), reply(28, 'API Error: 500', { isApiErrorMessage: true })]),
    session('stopped', [say(30, 'go'), say(28, '[Request interrupted by user]')]),
    session('untested', [say(30, 'tweak'), call(29, 'Write', { file_path: path.join(CWD, 'a.txt'), content: 'a\nb\n' }), call(28, 'Bash', { command: 'npm test | tail -5' })]),
    session('answered', [say(30, 'why?'), reply(28, 'Because.')]),
    session('busy', [say(30, 'long one'), reply(28, 'On it.')], { status: 'busy' }),
    session('compacted', [say(30, 'the real request'), say(20, 'This session is being continued from a previous conversation', { isCompactSummary: true, isVisibleInTranscriptOnly: true }), reply(19, 'Going on.')]),
    // More than one read's worth: nothing of it is left out.
    session('long', [say(30, 'a long one'), ...Array.from({ length: 30 }, (_, k) => call(29, 'Bash', { command: `cmd ${k}` }, 'x'.repeat(1 << 20))), reply(5, 'Done.')]),
    session('quiet', [say(300, 'long ago'), reply(299, 'Done.')]),
  ];
  // A subagent's work counts, its words do not.
  const sub = path.join(dir, 'answered', 'subagents');
  fs.mkdirSync(sub, { recursive: true });
  fs.writeFileSync(path.join(sub, 'agent-1.jsonl'), [say(29, 'look around'), call(29, 'Bash', { command: 'ls' }), reply(29, 'sub words')].flat().map((r) => JSON.stringify(r)).join('\n'));
  // One message in two records with the same usage: counted once.
  const twice = reply(20, 'a'), again = { ...twice, message: { ...twice.message, content: [{ type: 'text', text: 'b' }] } };
  live.push(session('tokens', [say(21, 'count'), twice, again]));
  // Codex's log.
  const codexLog = path.join(dir, 'codex.jsonl');
  const ev = (min, payload, type = 'event_msg') => JSON.stringify({ timestamp: at(min), type, payload });
  fs.writeFileSync(codexLog, [
    ev(31, { cwd: CWD }, 'turn_context'), ev(30, { type: 'task_started' }), ev(30, { type: 'user_message', message: 'port it' }),
    ev(29, { type: 'function_call', name: 'shell_command', call_id: 'k1', arguments: JSON.stringify({ command: 'npm test' }) }, 'response_item'),
    ev(28, { type: 'function_call_output', call_id: 'k1', output: 'Exit code: 1\nfailed' }, 'response_item'),
    ev(27, { type: 'custom_tool_call', name: 'apply_patch', call_id: 'k2', input: '*** Begin Patch\n*** Update File: b.js\n+x\n*** End Patch' }, 'response_item'),
    ev(27, { type: 'custom_tool_call_output', call_id: 'k2', output: 'Done!' }, 'response_item'),
    ev(26, { type: 'token_count', info: { last_token_usage: { input_tokens: 500, output_tokens: 50 }, total_token_usage: { total: 550 } } }),
    ev(26, { type: 'token_count', info: { last_token_usage: { input_tokens: 500, output_tokens: 50 }, total_token_usage: { total: 550 } } }),
    ev(25, { type: 'agent_message', message: 'Ported.' }), ev(25, { type: 'task_complete' }),
  ].join('\n'));
  // A test still running, one whose end is another command's, and one whose pipe comes after a long line: no result.
  const long = `npx vitest run ${'src/a-long-folder/name.test.js '.repeat(8)}| tail -20`;
  const shell = (min, id, command, output) => [
    ev(min, { type: 'function_call', name: 'shell_command', call_id: id, arguments: JSON.stringify({ command }) }, 'response_item'), ev(min, { type: 'function_call_output', call_id: id, output }, 'response_item'),
  ];
  const vague = path.join(dir, 'vague.jsonl');
  fs.writeFileSync(vague, [ev(31, { cwd: CWD }, 'turn_context'), ...shell(30, 'a', 'npm test', 'Process running with session ID 42'), ...shell(29, 'b', 'npm test\ngit status', 'Exit code: 0\n'), ...shell(28, 'c', long, 'Exit code: 0\n')].join('\n'));
  live.push({ sessionId: 'vague', convId: 'v', pid: 3, cwd: CWD, status: 'idle', name: 'Codex', ai: true, title: 'x', statusSince: NOW - 25 * MIN });
  live.push({ sessionId: 'cx', convId: 'c', pid: 2, cwd: CWD, status: 'idle', name: 'Codex', ai: true, title: 'port', statusSince: NOW - 25 * MIN });

  const engine = { live: () => live, transcriptPath: (id) => files.get(id) || null, otherLog: (id) => ({ cx: codexLog, vague })[id] || null };
  const streamer = { on: false, name: () => 'made-up', project: () => 'made-up', fake: () => 'made-up' };
  let r = await createRecap({ engine, tools, streamer, push() {} }).get('1h');
  const by = Object.fromEntries(r.items.map((i) => [i.id, i]));
  assert.strictEqual(r.quiet, 1, 'the one that did nothing is only counted');
  assert(!by.quiet);
  assert.strictEqual(r.items[0].id, 'asks', 'what needs the user is first');
  assert.strictEqual(r.items.at(-1).id, 'busy');
  const next = { edits: 'review', failing: 'tests', asks: 'answer', error: 'retry', stopped: 'interrupted', untested: 'reviewUntested', answered: 'reply', busy: 'working', cx: 'tests' };
  for (const [id, want] of Object.entries(next)) assert.strictEqual(by[id].next, want, id);
  let i = by.edits;
  assert.deepStrictEqual([i.asked, i.prompts, i.before], ['add a cart', 1, false]);
  assert(i.reply.startsWith('The cart is in.') && !i.reply.includes('sk-ant'), 'a key in a reply is masked');
  assert.deepStrictEqual(i.files.map((f) => [f.path, f.add, f.del, f.shell]), [[path.join('src', 'cart.js'), 3, 3, false], ['notes.txt', 0, 0, true]], 'only what was changed, since then');
  assert.deepStrictEqual([i.commands, i.failedN, i.failed[0].text, i.failed[0].code, i.denied], [4, 1, 'npm test', 1, 1]);
  assert.deepStrictEqual(i.tests, { n: 2, failed: 1, unknown: 0 });
  assert.strictEqual(by.asks.waits, 'npm i x');
  assert.deepStrictEqual([by.compacted.asked, by.compacted.prompts], ['the real request', 1], "a summary isn't the user's");
  assert.deepStrictEqual([by.long.commands, by.long.asked, by.long.cut], [30, 'a long one', false]);
  assert.deepStrictEqual(by.vague.tests, { n: 3, failed: 0, unknown: 3 });
  // Ended while the app ran, then deleted by the user: not told about.
  let list = [live.find((x) => x.sessionId === 'answered')];
  for (const hidden of [false, true]) {
    const ran = createRecap({ engine: { ...engine, live: () => [] }, tools, streamer, push() {}, hides: (id) => hidden && id === 'answered' });
    ran.sessions(list);
    ran.sessions([]);
    assert.strictEqual((await ran.get('1h')).items.length, hidden ? 0 : 1);
  }
  // Ended before the app started: told about from the chats list, once.
  const saved = () => [{ id: 'answered', tool: 'claude', title: 'x', cwd: CWD, path: files.get('answered'), mtime: NOW }, { id: 'old', tool: 'claude', title: 'x', cwd: CWD, path: files.get('quiet'), mtime: NOW }];
  const alone = await createRecap({ engine: { ...engine, live: () => [] }, tools, streamer, push() {}, saved }).get('1h');
  assert.deepStrictEqual(alone.items.map((x) => [x.id, x.status, x.asked]), [['answered', 'ended', 'why?']]);
  assert.strictEqual(by.untested.tests.unknown, 1, 'a piped test run says nothing about the tests');
  assert.deepStrictEqual([by.answered.reply, by.answered.commands, by.answered.asked], ['Because.', 1, 'why?']);
  assert.deepStrictEqual([by.tokens.tokensIn, by.tokens.tokensOut], [100, 10]);
  assert(Math.abs(by.tokens.cost - E.costOf('claude-sonnet-4-5', { input_tokens: 100, output_tokens: 10 })) < 1e-12 && by.tokens.cost > 0);
  assert.deepStrictEqual([by.cx.asked, by.cx.reply, by.cx.prompts, by.cx.tokensIn, by.cx.cost, by.cx.files.map((f) => f.path)], ['port it', 'Ported.', 1, 500, null, ['b.js']]);
  streamer.on = true;
  r = await createRecap({ engine, tools, streamer, push() {} }).get('1h');
  const text = JSON.stringify(r.items.map(({ id, ...x }) => x));
  for (const word of ['cart', 'npm', 'shop', 'Because', 'port it', dir.slice(-12)]) assert(!text.includes(word), `streamer mode shows ${word}`);
  streamer.on = false;

  // ---------- when it is offered ----------
  let t = NOW;
  const pushed = [];
  const one = { sessionId: 'w', cwd: CWD, status: 'busy', statusSince: 1, name: 'shop' };
  const small = { live: () => [one], transcriptPath: () => null, otherLog: () => null };
  const c = createRecap({ engine: small, tools, streamer, push: (j) => pushed.push(JSON.parse(j)), now: () => t });
  const go = (ms, idle, visible = true) => {
    t += ms;
    c.tick(idle, visible);
  };
  c.sessions([one]);
  go(2000, 1);
  go(AWAY_MS - 2000, 290);
  go(1000, 0);
  assert.strictEqual(pushed.length, 0, 'not away long enough');
  go(AWAY_MS, AWAY_MS / 1000);
  c.sessions([{ ...one, status: 'idle', statusSince: 2 }]);
  go(MIN, AWAY_MS / 1000 + 60);
  assert.strictEqual(pushed.length, 0, 'nothing while away');
  go(1000, 0);
  assert.strictEqual(pushed.at(-1).n, 1, 'back: offered');
  assert.strictEqual(pushed.at(-1).until - pushed.at(-1).since, AWAY_MS + MIN + 1000);
  c.seenOffer();
  assert.strictEqual(pushed.at(-1), null);
  go(AWAY_MS, AWAY_MS / 1000);
  go(1000, 0);
  assert.strictEqual(pushed.at(-1), null, 'nothing happened: nothing offered');
  // Locked for a moment, then for long; a session that ended meanwhile is told about.
  c.setLocked('lock', true);
  t += MIN;
  c.setLocked('lock', false);
  go(1000, 0);
  assert.strictEqual(pushed.at(-1), null);
  c.setLocked('lock', true);
  t += 10 * MIN;
  c.setLocked('sleep', true);
  c.sessions([]);
  c.setLocked('sleep', false);
  go(1000, 0);
  assert.strictEqual(pushed.at(-1), null, 'awake but still locked');
  c.setLocked('lock', false);
  go(1000, 0);
  assert.strictEqual(pushed.at(-1).n, 1);
  small.live = () => [];
  assert.deepStrictEqual((await c.get('away')).items.map((x) => [x.status, x.next]), [['ended', 'ended']]);
  // The app out of sight while the user worked elsewhere.
  c.sessions([{ ...one, status: 'busy' }]);
  go(1000, 0, false);
  c.sessions([{ ...one, status: 'waiting', statusSince: 9 }]);
  go(HIDDEN_MS, 0, false);
  const before = pushed.length;
  go(1000, 0, true);
  assert.strictEqual(pushed.length, before + 1);

  fs.rmSync(dir, { recursive: true, force: true });
  console.log('recap.selfcheck ok');
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});

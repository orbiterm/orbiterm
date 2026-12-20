'use strict';
// A chat's name, typed in its tab or pane, in the chats list, or given by Claude's own /rename, is the same everywhere
// (ORBTM-36): an AI's pane names its chat (chatlist.js), not the pane, and a name typed for the pane before gives way when
// the chat gets a new one, so its chip doesn't keep the old name. A plain terminal's name stays its pane's.
// main.js's own functions (renamePane, paneChatId, dropTabNames, chatRenamed, endTerminal, the list's Rename, the engine's
// onCustomTitle and onHistory, chatlist's onNames) run here with the real chatlist.js; Electron, the engine, the terminals
// and the windows are stand-ins.
//   node tests/rename.selfcheck.js
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const { createChatList } = require('../src/chatlist');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};
const settle = async () => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r));
};

const src = fs.readFileSync(path.join(__dirname, '../src/main.js'), 'utf8');
const found = (re, what) => {
  const m = re.exec(src);
  if (!m) throw new Error(`main.js: ${what} not found`);
  return m;
};
// A top-level function or one-line const of main.js, as written there.
const fn = (name) => found(new RegExp(`\\nfunction ${name}\\([^]*?\\n}\\n`), `function ${name}`)[0];
const one = (name) => found(new RegExp(`\\nconst ${name} = [^\\n]*\\n`), `const ${name}`)[0];
// The bodies of the list's Rename (handleChats), the engine's onCustomTitle and onHistory, and chatlist's onNames.
const listCase = found(/\n {4}case 'rename':\n( {6}chatlist\.rename[^]*?)\n {6}break;/, "the list's rename")[1];
const onCustom = found(/\n {2}onCustomTitle\(\{ id, title \}\) \{\n([^]*?)\n {2}\},/, 'onCustomTitle')[1];
const onHist = found(/\n {2}onHistory\(items\) \{\n([^]*?)\n {2}\},/, 'onHistory')[1];
const onNames = found(/\n {2}onNames: \(id\) => \{\n([^]*?)\n {2}\},/, 'onNames')[1];

// ---------- stand-ins ----------
const store = {};
const settings = { get: (k) => store[k], set: (k, v) => void (store[k] = v) };
// When a /rename was written, for chatlist's weighing against a name typed in the list (engine.js's renamedAt).
let renamedAtTime = null;
const chatlist = createChatList({
  settings, trashOps: {}, onErased() {}, renamedAt: async () => renamedAtTime, onNames: (id) => ctx.onNames(id),
});
let live = [];
const sent = { info: [], names: 0, chats: [], infos: 0 };
const engine = { live: () => live, namesChanged: () => void sent.names++, dismiss() {} };
const chats = new Map();
const ctx = {
  settings, chatlist, engine, chats, historyFolders: [],
  // The title chatInfo gives (main.js): a name typed for the pane first, then the chat's (the list's, else the AI's own).
  chatInfo(id, c) {
    const chat = ctx.paneChatId(id, c);
    const s = live.find((x) => x.sessionId === chat || x.convId === chat);
    return { title: ctx.tabName(id) || (chat && chatlist.title(chat)) || (s && s.title) || c.title };
  },
  sendInfo(id, c) {
    sent.info.push(id);
    return ctx.chatInfo(id, c);
  },
  pushChats: (force) => void sent.chats.push(force === true),
  pushChatInfos: () => void sent.infos++,
  // endTerminal's surroundings.
  terminals: { list: () => [], end: () => true },
  runaways: { tree: () => [] },
  ending: new Map(),
  acctWin: { forget() {} },
  toDash() {}, dropPane() {}, pushWinOpen() {}, quitIfIdle() {},
};
vm.createContext(ctx);
vm.runInContext(
  [fn('tabName'), fn('paneChatId'), fn('dropTabNames'), one('panesOf'), fn('chatRenamed'), one('paneNameOf'),
    fn('renamePane'), fn('endTerminal')].join('\n') +
    `\nfunction listRename(msg) {\n${listCase}\n}\nfunction onCustomTitle({ id, title }) {\n${onCustom}\n}` +
    `\nfunction onHistory(items) {\n${onHist}\n}\nfunction onNames(id) {\n${onNames}\n}`,
  ctx,
  { filename: 'main.js (parts)' },
);
const run = (code) => vm.runInContext(code, ctx);
const shown = (id) => ctx.chatInfo(id, chats.get(id)).title;
const reset = () => {
  sent.info = [];
  sent.names = 0;
  sent.chats = [];
  sent.infos = 0;
};
const typed = (names) => settings.set('tabNames', { ...(store.tabNames || {}), ...names });

// Panes: a Claude chat, a Codex chat whose conversation is known, and a plain terminal.
chats.set('p-claude', { sessionId: 's1', title: 'repo' });
chats.set('p-codex', { title: 'repo' });
chats.set('p-shell', { title: 'repo' });
live = [
  { sessionId: 's1', tab: 'p-claude', title: 'Fix login' },
  { ai: true, name: 'Codex', tab: 'p-codex', sessionId: 'x1', convId: 'conv-9', title: 'Port to Rust' },
];

// ---------- tab → list ----------
reset();
run("renamePane('p-claude', '  Auth   bug ')");
check(chatlist.title('s1') === 'Auth bug', 'a Claude tab renamed: its chat in the list takes the name');
check(!(store.tabNames && 'p-claude' in store.tabNames), "and nothing is kept as the pane's own name");
check(sent.names === 1 && sent.chats.length === 1 && sent.chats[0] === true, 'the engine is told and the list is pushed at once (pushChats(true))');
check(sent.info.includes('p-claude') && shown('p-claude') === 'Auth bug', 'the tab shows it');

reset();
run("renamePane('p-codex', 'Rust port')");
check(chatlist.title('conv-9') === 'Rust port', "another AI's tab: its conversation in the list takes the name");

reset();
run("renamePane('p-claude', 'Auth bug')");
check(sent.names === 0 && sent.chats.length === 0, 'Enter on the name as shown changes nothing');
run("renamePane('p-codex', 'Port to Rust')");
check(chatlist.title('conv-9') === 'Port to Rust', "a name different from the one shown is taken, even the AI's own");

run("renamePane('p-claude', '')");
check(!chatlist.title('s1') && shown('p-claude') === 'Fix login', "an empty name gives the chat back its AI's title");

// M5: the AI's own title, too long for a chip or with doubled spaces, given back as shown (Enter, nothing changed).
const long = `Refactor  the   session host ${'x'.repeat(130)}`;
live[0].title = long;
reset();
run(`renamePane('p-claude', ${JSON.stringify(shown('p-claude'))})`);
check(!chatlist.title('s1') && sent.names === 0, 'Enter on a long, doubly spaced AI title changes nothing (it is compared as a chip keeps it)');
live[0].title = 'Fix login';

reset();
run("renamePane('p-shell', 'build')");
check(store.tabNames['p-shell'] === 'build' && sent.names === 0 && sent.chats.length === 0, "a plain terminal's name stays its pane's, as before");
check(shown('p-shell') === 'build', 'and its tab shows it');
run("renamePane('p-shell', '')");
check(!('p-shell' in store.tabNames), 'emptied, it goes');

// M1: a chat no pane holds as its tab (x.tab unknown), shown in two panes: both show the new name at once.
chats.set('p-a', { sessionId: 's2', title: 'repo' });
chats.set('p-b', { sessionId: 's2', title: 'repo' });
live.push({ sessionId: 's2', title: 'Docs' });
reset();
run("renamePane('p-a', 'Docs pass')");
check(chatlist.title('s2') === 'Docs pass' && sent.info.includes('p-a') && sent.info.includes('p-b'), 'the other pane showing the same chat is told too');
check(shown('p-b') === 'Docs pass', 'and shows it');
live.pop();
chats.delete('p-a');
chats.delete('p-b');

// M3: a pane whose Claude ended keeps its session id; the chat goes on in another pane (its tab): a name typed for the
// first pane is that pane's, not the other pane's chat.
chats.set('p-old', { sessionId: 's1', title: 'repo' });
reset();
run("renamePane('p-old', 'scratch')");
check(store.tabNames['p-old'] === 'scratch' && !chatlist.title('s1'), "a stale session id in a pane doesn't name another pane's live chat");
check(shown('p-claude') === 'Fix login', 'which keeps its name');
run("renamePane('p-old', '')");
chats.delete('p-old');

// ---------- list → tab ----------
// A name typed for the Claude pane before this fix: the list's Rename must not leave it on the chip.
typed({ 'p-claude': 'old tab name', 'p-shell': 'build' });
reset();
run("listRename({ id: 's1', name: 'From the list' })");
check(chatlist.title('s1') === 'From the list', 'renamed in the list');
check(!('p-claude' in store.tabNames) && store.tabNames['p-shell'] === 'build', "the Claude pane's typed name goes, the terminal's stays");
check(sent.names === 1 && sent.info.includes('p-claude') && shown('p-claude') === 'From the list', 'the tab shows the list\'s name at once');
reset();
run("listRename({ id: 's1', name: 'Again' })");
check(sent.info.includes('p-claude') && shown('p-claude') === 'Again', 'with no name typed for the pane, the tab is told all the same');

// ---------- /rename → tab (live) ----------
// Nothing typed in the list: only the pane's typed name stands in the way.
run("listRename({ id: 's1', name: '' })");
typed({ 'p-claude': 'old tab name' });
live[0].title = 'Claude named it';
reset();
run("onCustomTitle({ id: 's1', title: 'Claude named it' })");
check(!('p-claude' in store.tabNames), "Claude's own /rename: the name typed for its pane goes, with none typed in the list");
check(shown('p-claude') === 'Claude named it' && sent.names === 1 && sent.infos === 1, 'the tab shows the /rename');

// A name typed in the list, then a /rename: that one gives way too.
chatlist.rename('s1', 'Typed in the list');
live[0].title = 'Claude named it again';
reset();
run("onCustomTitle({ id: 's1', title: 'Claude named it again' })");
check(!chatlist.title('s1') && shown('p-claude') === 'Claude named it again', 'a name typed in the list gives way to a newer /rename');

reset();
run("onCustomTitle({ id: 's1', title: 'Claude named it again' })");
check(sent.names === 0 && sent.info.length === 0 && sent.infos === 0, 'a /rename already seen changes nothing');

// ---------- /rename → tab (found in the transcripts, M2) ----------
// At once: no name typed in the list to weigh it against.
typed({ 'p-claude': 'old tab name' });
live[0].title = 'From the transcript';
reset();
run("onHistory([{ id: 's1', custom: true, title: 'From the transcript', path: '/t/s1.jsonl', cwd: '/r' }])");
check(!('p-claude' in store.tabNames), "a /rename read from the transcripts: the pane's typed name goes");
check(sent.names === 1 && shown('p-claude') === 'From the transcript', 'and the tab shows it');

// Weighed first (a name typed in the list, with its time): onNames tells when it was taken.
chatlist.rename('s1', 'Typed before');
typed({ 'p-claude': 'old tab name' });
renamedAtTime = Date.now() + 60_000;
live[0].title = 'Weighed rename';
reset();
(async () => {
  run("onHistory([{ id: 's1', custom: true, title: 'Weighed rename', path: '/t/s1.jsonl', cwd: '/r' }])");
  check('p-claude' in store.tabNames, 'while the /rename is weighed, nothing moves yet');
  await settle();
  check(!chatlist.title('s1') && !('p-claude' in store.tabNames), "weighed and newer: the list's name and the pane's both give way (onNames)");
  check(sent.infos === 1 && shown('p-claude') === 'Weighed rename', 'the tab shows it');

  // ---------- a closed terminal ----------
  chatlist.rename('s1', 'Kept');
  typed({ 'p-claude': 'typed for the pane' });
  run("endTerminal('p-claude')");
  check(chatlist.title('s1') === 'Kept', "a closed terminal leaves its chat's name in the list");
  check(!('p-claude' in store.tabNames) && !chats.has('p-claude'), "and forgets only its pane's typed name");

  console.log(failed ? `${failed} failed` : 'all ok');
  process.exit(failed ? 1 : 0);
})();

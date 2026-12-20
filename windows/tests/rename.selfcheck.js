'use strict';
// A chat's name, typed in its tab or pane, in the chats list, or given by Claude's own /rename, is the same everywhere
// (ORBTM-36): an AI's pane names its chat (chatlist.js), not the pane, and a name typed for the pane before gives way when
// the chat gets a new one, so its chip doesn't keep the old name. A plain terminal's name stays its pane's.
// main.js's own functions (renamePane, paneChatId, dropTabNames, chatRenamed, the list's Rename, onCustomTitle) run here
// with the real chatlist.js; Electron, the engine and the windows are stand-ins.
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

const src = fs.readFileSync(path.join(__dirname, '../src/main.js'), 'utf8');
// A top-level function of main.js, as written there.
const fn = (name) => {
  const m = new RegExp(`\\nfunction ${name}\\([^]*?\\n}\\n`).exec(src);
  if (!m) throw new Error(`main.js: no function ${name}`);
  return m[0];
};
// The chats list's Rename (handleChats) and the engine's onCustomTitle, as main.js has them.
const listCase = /\n {4}case 'rename':\n( {6}chatlist\.rename[^]*?)\n {6}break;/.exec(src);
const onCustom = /\n {2}onCustomTitle\(\{ id, title \}\) \{\n([^]*?)\n {2}\},/.exec(src);
if (!listCase || !onCustom) throw new Error('main.js: the list\'s rename or onCustomTitle not found');

// ---------- stand-ins ----------
const store = {};
const settings = { get: (k) => store[k], set: (k, v) => void (store[k] = v) };
const chatlist = createChatList({ settings, trashOps: {}, onErased() {}, renamedAt: async () => null, onNames() {} });
let live = [];
const engine = { live: () => live, namesChanged: () => void sent.names++ };
const chats = new Map();
const sent = { info: [], names: 0, chats: 0 };
const ctx = {
  settings, chatlist, engine, chats,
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
  pushChats: () => void sent.chats++,
  pushChatInfos() {},
};
vm.createContext(ctx);
vm.runInContext(
  ['tabName', 'paneChatId', 'dropTabNames', 'chatRenamed', 'renamePane'].map(fn).join('\n') +
    `\nfunction listRename(msg) {\n${listCase[1]}\n}\nfunction onCustomTitle({ id, title }) {\n${onCustom[1]}\n}`,
  ctx,
  { filename: 'main.js (parts)' },
);
const shown = (id) => ctx.chatInfo(id, chats.get(id)).title;
const reset = () => {
  sent.info = [];
  sent.names = 0;
  sent.chats = 0;
};

// Two windows' panes: a Claude chat, a Codex chat whose conversation is known, and a plain terminal.
chats.set('p-claude', { sessionId: 's1', title: 'repo' });
chats.set('p-codex', { title: 'repo' });
chats.set('p-shell', { title: 'repo' });
live = [
  { sessionId: 's1', tab: 'p-claude', title: 'Fix login' },
  { ai: true, name: 'Codex', tab: 'p-codex', sessionId: 'x1', convId: 'conv-9', title: 'Port to Rust' },
];

// ---------- tab → list ----------
reset();
vm.runInContext("renamePane('p-claude', '  Auth   bug ')", ctx);
check(chatlist.title('s1') === 'Auth bug', 'a Claude tab renamed: its chat in the list takes the name');
check(!(store.tabNames && 'p-claude' in store.tabNames), 'and nothing is kept as the pane\'s own name');
check(sent.names === 1 && sent.chats === 1 && sent.info.includes('p-claude'), 'the engine, the list and the tab are told');
check(shown('p-claude') === 'Auth bug', 'the tab shows it');

reset();
vm.runInContext("renamePane('p-codex', 'Rust port')", ctx);
check(chatlist.title('conv-9') === 'Rust port', 'another AI\'s tab: its conversation in the list takes the name');

reset();
vm.runInContext("renamePane('p-claude', 'Auth bug')", ctx);
check(sent.names === 0 && sent.chats === 0, 'Enter on the name as shown changes nothing');
vm.runInContext("renamePane('p-codex', 'Port to Rust')", ctx);
check(chatlist.title('conv-9') === 'Port to Rust', 'a name different from the one shown is taken, even the AI\'s own');

vm.runInContext("renamePane('p-claude', '')", ctx);
check(!chatlist.title('s1') && shown('p-claude') === 'Fix login', 'an empty name gives the chat back its AI\'s title');

reset();
vm.runInContext("renamePane('p-shell', 'build')", ctx);
check(store.tabNames['p-shell'] === 'build' && sent.names === 0 && sent.chats === 0, 'a plain terminal\'s name stays its pane\'s, as before');
check(shown('p-shell') === 'build', 'and its tab shows it');
vm.runInContext("renamePane('p-shell', '')", ctx);
check(!('p-shell' in store.tabNames), 'emptied, it goes');

// ---------- list → tab ----------
// A name typed for the Claude pane before this fix: the list's Rename must not leave it on the chip.
settings.set('tabNames', { 'p-claude': 'old tab name', 'p-shell': 'build' });
reset();
vm.runInContext("listRename({ id: 's1', name: 'From the list' })", ctx);
check(chatlist.title('s1') === 'From the list', 'renamed in the list');
check(!('p-claude' in store.tabNames) && store.tabNames['p-shell'] === 'build', 'the Claude pane\'s typed name goes, the terminal\'s stays');
check(sent.info.includes('p-claude') && shown('p-claude') === 'From the list', 'the tab shows the list\'s name at once');

// ---------- /rename → tab ----------
settings.set('tabNames', { ...store.tabNames, 'p-claude': 'old tab name' });
live[0].title = 'Claude named it';
reset();
vm.runInContext("onCustomTitle({ id: 's1', title: 'Claude named it' })", ctx);
check(!chatlist.title('s1'), 'Claude\'s own /rename: the name typed in the list gives way');
check(!('p-claude' in store.tabNames), 'and so does the one typed for its pane');
check(shown('p-claude') === 'Claude named it' && sent.names === 1, 'the tab shows the /rename');

// The same /rename seen again, nothing typed: nothing to do.
reset();
vm.runInContext("onCustomTitle({ id: 's1', title: 'Claude named it' })", ctx);
check(sent.names === 0 && sent.info.length === 0, 'a /rename already seen changes nothing');

// ---------- a closed terminal ----------
check(/dropPane\(id\);\n.*\n\s+dropTabNames\(\[id\]\);/.test(src) && !/renamePane\(id, ''\)/.test(src),
  'a closed terminal forgets only its pane\'s name (not renamePane, which would rename its chat)');

console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

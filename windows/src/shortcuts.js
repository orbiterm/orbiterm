'use strict';
// The keyboard shortcuts the user can change (the dashboard's Settings › Shortcuts), the Mac's Shortcuts.swift and its
// KeysBridge: the menu's actions with the keys they come with or the ones the user set, kept in settings.json
// ("shortcuts": action id → combo). A combo is "ctrl+shift+n" (ctrl, alt, shift, then the key, as Windows Terminal
// writes them); "" takes the keys off. Only the actions this app has on Windows. The system's and the app's fixed keys
// (Copy, Paste, Quit, Minimize…, Ctrl+1–Ctrl+9 for a window's tabs) stay as they are.
//
// The Mac's keys with ⌘ as Ctrl and ⌥ as Alt, as far as a terminal lets them be: one whose Ctrl key the shell or the AI
// needs takes Shift as well (⌘D would be Ctrl+D, the end of input: Split Vertically is Ctrl+Shift+D), and its Shift
// variant then Alt too (⇧⌘D, Split Horizontally: Ctrl+Alt+Shift+D). No Ctrl+Alt with a letter alone: that is AltGr on many
// keyboards (AltGr+T types ₺ on a Turkish one). ⌘T, New Tab, is Windows Terminal's Ctrl+Shift+T rather than Ctrl+T,
// which Claude Code (its task list) and Codex (its transcript) use: Undo Close (⇧⌘T) is then Ctrl+Alt+Shift+T, and
// ⌥⌘T, New Tab Next to Current Tab, Ctrl+Alt+Shift+N. The tab keys act
// only in a window with two tabs or more, the pane keys only in a split tab (TAB_ACTIONS, PANE_ACTIONS): elsewhere they
// stay the shell's. ⌘] and ⌘[ (the next and previous pane) have no keys as they come: Ctrl+[ is Esc in a terminal (vim,
// Claude Code, less) and Ctrl+] telnet's escape, even in a split; Ctrl+Alt and an arrow move between panes.
//
// The Ring opens two ways, as on the Mac: the mouse (the Mac's trackpad click; here the middle button, with Ctrl or
// without, or not at all: "ringMouse") and keys set for it (Ctrl+K as it came). Esc and the close keys can swap places
// ("escClosesTerminal", the Mac's EscClose.swift): Esc hides the terminal, the close keys send Esc to it.

const { t } = require('./i18n');

// `group` is a short key (`shortcuts.group.<group>`); the title is `shortcuts.<id>` (see `titleOf`, `groupOf`).
const ACTIONS = [
  // VS Code's: Ctrl+N a new file in Source Control's editor, Ctrl+Shift+N a new window (here a terminal).
  { id: 'newTerminal', group: 'chats', combo: 'ctrl+shift+n' },
  { id: 'newFile', group: 'editor', combo: 'ctrl+n' },
  // File > New Worktree…: the Mac's ⌥⇧⌘N would be newTabNext's here, so it has none until the user sets one.
  { id: 'newWorktree', group: 'chats', combo: '' },
  // Its keys (its mouse button is the card's other row). Antigravity approves its subagents' steps with Ctrl+K: in a
  // terminal it runs in, the Ring's keys stay its own (pages/terminal.js).
  { id: 'shortcutsWheel', group: 'chats', combo: 'ctrl+k' },
  // A tab in the terminal window in front (the Mac's ⌘T): Windows Terminal's Ctrl+Shift+T, so Ctrl+T stays Claude Code's
  // (its task list) and Codex's (its transcript). ⌥⌘T, beside the current tab: Ctrl+Alt+Shift+N (Ctrl+Alt+N alone would
  // be AltGr+N on many keyboards).
  { id: 'newTab', group: 'chats', combo: 'ctrl+shift+t' },
  { id: 'newTabNext', group: 'chats', combo: 'ctrl+alt+shift+n' },
  // ⌘D's Ctrl+D is the shell's end of input (and Claude's exit): Shift is added, and ⇧⌘D takes Alt as well.
  { id: 'splitVertically', group: 'chats', combo: 'ctrl+shift+d' },
  { id: 'splitHorizontally', group: 'chats', combo: 'ctrl+alt+shift+d' },
  // The strip's env button: the env files in the terminal's folder (pages/env.js), the Mac's ⇧⌘E.
  { id: 'envFiles', group: 'chats', combo: 'ctrl+shift+e' },
  // The tab or pane with the keys closes, or with only one the window in front; a terminal's only hides (what runs in it
  // goes on). Ctrl+Shift+W closes the whole window, as ⇧⌘W on the Mac.
  { id: 'closePane', group: 'chats', combo: 'ctrl+w' },
  { id: 'closeWindow', group: 'chats', combo: 'ctrl+shift+w' },
  // iTerm2's Undo Close (the Mac's ⇧⌘T): the terminal hidden last, still running, comes back. Ctrl+Alt+Shift+T: it was
  // Ctrl+Shift+T until that became New Tab, as in Windows Terminal.
  { id: 'undoClose', group: 'chats', combo: 'ctrl+alt+shift+t' },
  // The Mac's tab and pane keys (iTerm2's), ⌘ as Ctrl and ⌥ as Alt. ⌃⌘ and an arrow (a divider) can't be told from ⌘ and
  // an arrow here: Ctrl+Alt+Shift and the arrow. Move to a new window and merge have no keys, as on the Mac.
  { id: 'nextTab', group: 'tabs', combo: 'ctrl+shift+]' },
  { id: 'previousTab', group: 'tabs', combo: 'ctrl+shift+[' },
  { id: 'moveTabLeft', group: 'tabs', combo: 'ctrl+alt+shift+[' },
  { id: 'moveTabRight', group: 'tabs', combo: 'ctrl+alt+shift+]' },
  { id: 'moveTabToNewWindow', group: 'tabs', combo: '' },
  { id: 'mergeAllWindows', group: 'tabs', combo: '' },
  // No keys as they come (Ctrl+] and Ctrl+[ are the terminal's, Ctrl+[ its Esc): Ctrl+Alt and an arrow do it.
  { id: 'nextPane', group: 'tabs', combo: '' },
  { id: 'previousPane', group: 'tabs', combo: '' },
  { id: 'paneAbove', group: 'tabs', combo: 'ctrl+alt+up' },
  { id: 'paneBelow', group: 'tabs', combo: 'ctrl+alt+down' },
  { id: 'paneLeft', group: 'tabs', combo: 'ctrl+alt+left' },
  { id: 'paneRight', group: 'tabs', combo: 'ctrl+alt+right' },
  { id: 'dividerUp', group: 'tabs', combo: 'ctrl+alt+shift+up' },
  { id: 'dividerDown', group: 'tabs', combo: 'ctrl+alt+shift+down' },
  { id: 'dividerLeft', group: 'tabs', combo: 'ctrl+alt+shift+left' },
  { id: 'dividerRight', group: 'tabs', combo: 'ctrl+alt+shift+right' },
  { id: 'maximizePane', group: 'tabs', combo: 'ctrl+shift+return' },
  // No keys as it comes: the Mac's ⇧⌘C would be Ctrl+Shift+C here, which is Copy in a terminal.
  { id: 'copyReply', group: 'chats', combo: '' },
  // Speed reading (RSVP) of the last reply over the pane (pages/reader.js), the Mac's ⇧⌘R (Safari's Reader key): Ctrl+Shift+R
  // is free here (Ctrl+R is the dashboard's reload only; the menu has no reload item that takes Ctrl+Shift+R).
  { id: 'speedRead', group: 'chats', combo: 'ctrl+shift+r' },
  // File › Create Pull Request… for the terminal window in front when it's in a worktree (worktreeship.js), the Mac's
  // ⇧⌘P (Conductor's key too). Merge and Delete have none: rare, and Delete shouldn't be a slip of the finger.
  { id: 'createPR', group: 'chats', combo: 'ctrl+shift+p' },
  // The terminal in front, as the Mac's Terminal group: Windows Terminal's keys (its find, its scrolling).
  { id: 'find', group: 'terminal', combo: 'ctrl+shift+f' },
  { id: 'findNext', group: 'terminal', combo: 'f3' },
  { id: 'findPrevious', group: 'terminal', combo: 'shift+f3' },
  { id: 'findSelection', group: 'terminal', combo: '' },
  { id: 'clearBuffer', group: 'terminal', combo: '' },
  { id: 'scrollLineUp', group: 'terminal', combo: 'ctrl+shift+up' },
  { id: 'scrollLineDown', group: 'terminal', combo: 'ctrl+shift+down' },
  { id: 'scrollPageUp', group: 'terminal', combo: 'ctrl+shift+pageup' },
  { id: 'scrollPageDown', group: 'terminal', combo: 'ctrl+shift+pagedown' },
  { id: 'scrollTop', group: 'terminal', combo: 'ctrl+shift+home' },
  { id: 'scrollBottom', group: 'terminal', combo: 'ctrl+shift+end' },
  { id: 'reloadDashboard', group: 'view', combo: 'ctrl+r' },
  // The dashboard's only: in a terminal Ctrl+B stays the shell's.
  { id: 'chatsList', group: 'view', combo: 'ctrl+b' },
  { id: 'biggerText', group: 'view', combo: 'ctrl+=' },
  { id: 'smallerText', group: 'view', combo: 'ctrl+-' },
  { id: 'defaultText', group: 'view', combo: 'ctrl+0' },
  { id: 'fullScreen', group: 'view', combo: 'f11' },
  // Every shortcut at a glance (Help › Keyboard Shortcuts, web/cheatsheet.js): no keys of its own, as on the Mac.
  { id: 'keyboardShortcuts', group: 'view', combo: '' },
  // Clean Up (File, below Settings…; the Mac's app menu): no keys of its own, as on the Mac; it is clicked.
  { id: 'cleanUp', group: 'view', combo: '' },
  // The chats waiting for you and "while you were away" (web/waits.js), also in the your.call panel: no keys of their own.
  { id: 'waitingChats', group: 'view', combo: '' },
  { id: 'whileAway', group: 'view', combo: '' },
];

// The actions whose keys are the dashboard's only: in a terminal they stay the shell's (Ctrl+B, Ctrl+R).
const titleOf = (a) => t(`shortcuts.${a.id}`);
const groupOf = (a) => t(`shortcuts.group.${a.group}`);

const DASHBOARD_ONLY = new Set(['chatsList', 'reloadDashboard']);
// The keys a terminal window takes before its page only while it has two tabs or more (TAB_ACTIONS) or the tab in front
// is split (PANE_ACTIONS): main.js's paneKeys. Elsewhere they go on to the shell.
const TAB_ACTIONS = new Set(['nextTab', 'previousTab', 'moveTabLeft', 'moveTabRight']);
const PANE_ACTIONS = new Set(['nextPane', 'previousPane', 'paneAbove', 'paneBelow', 'paneLeft', 'paneRight', 'dividerUp', 'dividerDown', 'dividerLeft', 'dividerRight', 'maximizePane']);
// Fixed, as the Mac's ⌘1–⌘9: Ctrl+1–Ctrl+9 a window's tab, and Windows' own Ctrl+Tab and Ctrl+Shift+Tab the next and the
// previous one, with the tab keys' rule.
const TAB_KEYS = { 'ctrl+tab': 'nextTab', 'ctrl+shift+tab': 'previousTab' };
for (let n = 1; n <= 9; n++) TAB_KEYS[`ctrl+${n}`] = `tab${n}`;

/** Keys Windows or the app keeps for itself, with what they do (translated when asked: the language can change). */
const RESERVED_IDS = {
  'ctrl+c': 'copy', 'ctrl+v': 'paste', 'ctrl+x': 'cut', 'ctrl+a': 'selectAll', 'ctrl+z': 'undo', 'ctrl+y': 'redo',
  'ctrl+shift+c': 'copyTerm', 'ctrl+shift+v': 'pasteTerm', 'ctrl+q': 'quit', 'ctrl+m': 'minimize',
  'ctrl+shift+i': 'devtools', 'alt+f4': 'altF4', 'alt+space': 'altSpace', 'alt+tab': 'altTab',
  'ctrl+esc': 'start', 'ctrl+shift+esc': 'taskManager', 'ctrl+alt+delete': 'windows',
  'ctrl+tab': 'nextTab', 'ctrl+shift+tab': 'prevTab',
};
const reservedWhat = (c) => {
  if (RESERVED_IDS[c]) return t(`shortcuts.reserved.${RESERVED_IDS[c]}`);
  const m = /^ctrl\+([1-9])$/.exec(c);
  return m ? t('shortcuts.reserved.tab', { n: Number(m[1]) }) : null;
};

const RING_MOUSE = ['ctrl', 'plain', 'off'];

// KeyboardEvent.code → the key's name in a combo: the key where it is, whatever the layout makes of it (Ctrl+Shift+]
// stays "]"), as the menu's accelerators read keys.
const NAMED = {
  ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', PageUp: 'pageup', PageDown: 'pagedown',
  Home: 'home', End: 'end', Enter: 'return', NumpadEnter: 'return', Tab: 'tab', Space: 'space', Insert: 'insert', Delete: 'delete',
  Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',',
  Period: '.', Slash: '/', Backquote: '`', NumpadAdd: 'plus', NumpadSubtract: 'numsub', Escape: 'esc',
};
/** The key a KeyboardEvent / before-input-event `code` names, or null for one that can't be part of a shortcut. */
function keyOfCode(code) {
  if (typeof code !== 'string') return null;
  let m = /^Key([A-Z])$/.exec(code);
  if (m) return m[1].toLowerCase();
  m = /^(?:Digit|Numpad)([0-9])$/.exec(code);
  if (m) return m[1];
  m = /^F([1-9]|1[0-9]|2[0-4])$/.exec(code);
  if (m) return `f${m[1]}`;
  return NAMED[code] || null;
}

// The key by what it types, for a press without a `code`: keys sent by a program (SendKeys, AutoHotkey), Remote Desktop,
// the on-screen keyboard come with no scan code, so Chromium can't say where the key is. A shifted symbol is read as
// its key on a US keyboard (Ctrl+Shift+] types "}").
const SHIFTED = { '+': '=', _: '-', '{': '[', '}': ']', '|': '\\', ':': ';', '"': "'", '<': ',', '>': '.', '?': '/', '~': '`',
  '!': '1', '@': '2', '#': '3', $: '4', '%': '5', '^': '6', '&': '7', '*': '8', '(': '9', ')': '0' };
const NAMED_KEYS = { ' ': 'space', Spacebar: 'space', Esc: 'esc' };
/** The key a KeyboardEvent / before-input-event `key` names, or null. */
function keyOfKey(key) {
  if (typeof key !== 'string' || !key) return null;
  if (key.length === 1) {
    const c = SHIFTED[key] || key.toLowerCase();
    return /^[a-z0-9]$/.test(c) || Object.values(NAMED).includes(c) ? c : null;
  }
  const m = /^F([1-9]|1[0-9]|2[0-4])$/.exec(key);
  if (m) return `f${m[1]}`;
  return NAMED_KEYS[key] || NAMED[key] || null;
}

/**
 * The combo a key press makes ({ code, key, control, alt, shift, meta } as before-input-event gives them), or null when
 * it can't be a shortcut: none with the Windows key, and none without Ctrl or Alt except the F keys. The key where it
 * is (`code`), else what it types (`key`).
 */
function comboOf({ code, key: typed, control, alt, shift, meta }) {
  if (meta) return null;
  const key = keyOfCode(code) || keyOfKey(typed);
  if (!key) return null;
  if (!control && !alt && !/^f\d+$/.test(key)) return null;
  return [control && 'ctrl', alt && 'alt', shift && 'shift', key].filter(Boolean).join('+');
}

/** Whether a combo is one comboOf could have made (the page sends back what record answered). */
const KEYS = new Set([...'abcdefghijklmnopqrstuvwxyz0123456789'].concat(Array.from({ length: 24 }, (_, i) => `f${i + 1}`), Object.values(NAMED)));
function valid(c) {
  const parts = c.split('+');
  // "ctrl++" can't happen: the plus key is "=" (or the keypad's "plus").
  const key = parts.pop();
  const order = ['ctrl', 'alt', 'shift'];
  let last = -1;
  for (const m of parts) {
    const i = order.indexOf(m);
    if (i <= last) return false;
    last = i;
  }
  return KEYS.has(key) && (parts.includes('ctrl') || parts.includes('alt') || /^f\d+$/.test(key));
}

const split = (combo) => {
  const parts = String(combo || '').split('+');
  return { mods: parts.slice(0, -1), key: parts[parts.length - 1] };
};
const KEY_LABELS = {
  up: 'Up', down: 'Down', left: 'Left', right: 'Right', pageup: 'PgUp', pagedown: 'PgDn', home: 'Home', end: 'End',
  return: 'Enter', tab: 'Tab', space: 'Space', insert: 'Insert', delete: 'Delete', plus: 'Num +', numsub: 'Num -', esc: 'Esc',
};
// Key names as printed on the keycaps of the user's keyboard follow its language; only Space is spelled out here.
const keyLabel = (key) => (key === 'space' ? t('shortcuts.key.space') : KEY_LABELS[key] || key.toUpperCase());
/** How a combo reads, as Windows writes it: Ctrl+Shift+N, Alt+F4. */
function label(combo) {
  if (!combo) return '';
  const { mods, key } = split(combo);
  const names = { ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift' };
  return [...['ctrl', 'alt', 'shift'].filter((m) => mods.includes(m)).map((m) => names[m]), keyLabel(key)].join('+');
}
const ACCEL_KEYS = {
  up: 'Up', down: 'Down', left: 'Left', right: 'Right', pageup: 'PageUp', pagedown: 'PageDown', home: 'Home', end: 'End',
  return: 'Return', tab: 'Tab', space: 'Space', insert: 'Insert', delete: 'Delete', plus: 'numadd', numsub: 'numsub', esc: 'Escape',
};
/** The menu's accelerator for a combo ("Ctrl+Shift+N"), or undefined for none. */
function accelerator(combo) {
  if (!combo) return undefined;
  const { mods, key } = split(combo);
  const names = { ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift' };
  return [...['ctrl', 'alt', 'shift'].filter((m) => mods.includes(m)).map((m) => names[m]), ACCEL_KEYS[key] || key.toUpperCase()].join('+');
}

function createShortcuts({ settings, onChange }) {
  const saved = () => {
    const s = settings.get('shortcuts');
    return s && typeof s === 'object' && !Array.isArray(s) ? s : {};
  };
  const action = (id) => ACTIONS.find((a) => a.id === id);
  const combo = (id) => {
    const s = saved();
    return typeof s[id] === 'string' ? s[id] : action(id)?.combo || '';
  };
  const ringMouse = () => (RING_MOUSE.includes(settings.get('ringMouse')) ? settings.get('ringMouse') : 'ctrl');
  const escCloses = () => settings.get('escClosesTerminal') === true;

  function list() {
    return ACTIONS.map((a) => {
      const c = combo(a.id);
      return { id: a.id, group: groupOf(a), title: titleOf(a), combo: c, label: label(c), changed: c !== a.combo };
    });
  }
  const state = () => ({ shortcuts: list(), ringMouse: ringMouse(), escClose: escCloses() });

  /** Sets an action's keys ("" for none): null, or why not (another action has them, or Windows or the app does). */
  function set(id, c) {
    const a = action(id);
    if (!a) return t('shortcuts.err.unknown');
    c = typeof c === 'string' ? c : '';
    if (c && /mouse/.test(c)) return t('shortcuts.err.mouseRow');
    if (c && !valid(c)) return t('shortcuts.err.notShortcut');
    if (c) {
      const what = reservedWhat(c);
      if (what) return t('shortcuts.err.reserved', { key: label(c), what });
      const other = ACTIONS.find((x) => x.id !== id && combo(x.id) === c);
      if (other) return t('shortcuts.err.taken', { key: label(c), what: titleOf(other).toLocaleLowerCase(require('./i18n').locale()) });
    }
    const all = { ...saved() };
    if (c === a.combo) delete all[id];
    else all[id] = c;
    settings.set('shortcuts', all);
    onChange();
    return null;
  }

  function reset(id) {
    if (id) {
      const all = { ...saved() };
      delete all[id];
      settings.set('shortcuts', all);
    } else {
      // "reset all": the keys, the Ring's mouse button and the Esc swap, as on the Mac.
      settings.set('shortcuts', {});
      settings.set('ringMouse', undefined);
      settings.set('escClosesTerminal', false);
    }
    onChange();
  }

  // ---------- recording a new one ----------
  // The next keys pressed in the dashboard (main.js hands its before-input-event over while one is asked for): nothing
  // else gets them, the menu neither. Esc cancels, Delete or Backspace takes the keys off; keys that can't be a
  // shortcut are passed over. Ten seconds at most.
  let recorder = null;
  function stopRecording(answer) {
    const r = recorder;
    recorder = null;
    if (!r) return;
    clearTimeout(r.timer);
    r.resolve(answer);
  }
  function record() {
    stopRecording({ cancel: true });
    return new Promise((resolve) => {
      recorder = { resolve, timer: setTimeout(() => stopRecording({ cancel: true }), 10_000) };
    });
  }
  /** A key press in the dashboard: true when it went to the recorder (main.js then keeps it from the page and the menu). */
  function recordInput(input) {
    if (!recorder) return false;
    if (input.type !== 'keyDown' && input.type !== 'rawKeyDown') return true;
    const plain = !input.control && !input.alt && !input.shift && !input.meta;
    if (plain && input.key === 'Escape') stopRecording({ cancel: true });
    else if (plain && (input.key === 'Delete' || input.key === 'Backspace')) stopRecording({ combo: '' });
    else {
      const c = comboOf(input);
      if (c) stopRecording({ combo: c, label: label(c) });
    }
    return true;
  }

  return {
    actions: ACTIONS,
    combo,
    label,
    /** The menu's accelerator for an action, or undefined. */
    accel: (id) => accelerator(combo(id)),
    ringMouse,
    /**
     * How the Ring opens, for the line under it (web/shortcuts.js), as the Mac's Shortcuts.ringHint: its mouse button,
     * then its keys ("Ctrl + middle click or Ctrl+K"), or the menu when neither is set.
     */
    ringHint() {
      const mouse = { ctrl: t('shortcuts.key.ctrlMiddle'), plain: t('shortcuts.key.middle') }[ringMouse()];
      const parts = [mouse, label(combo('shortcutsWheel'))].filter(Boolean);
      return parts.length ? parts.join(t('shortcuts.ring.or')) : `${t('menu.title.file')} › ${t('menu.shortcutsWheel')}`;
    },
    escCloses,
    comboOf,
    recording: () => !!recorder,
    recordInput,
    state,
    /**
     * A tab or pane key, for a terminal window (main.js's paneKeys): { id, tabs } (`tabs`: it needs two tabs, else a
     * split tab; `id` "tab3" for Ctrl+3), or null.
     */
    windowKey(c) {
      if (!c) return null;
      if (TAB_KEYS[c]) return { id: TAB_KEYS[c], tabs: true };
      const a = ACTIONS.find((x) => (TAB_ACTIONS.has(x.id) || PANE_ACTIONS.has(x.id)) && combo(x.id) === c);
      return a ? { id: a.id, tabs: TAB_ACTIONS.has(a.id) } : null;
    },
    /**
     * What a terminal page needs (pages/terminal.js): the combos the app takes there, and the Esc swap. Not the tab and
     * pane keys: the app takes those before the page when the window has something for them (windowKey).
     */
    forTerminal: () => ({
      app: ACTIONS.filter((a) => !DASHBOARD_ONLY.has(a.id) && !TAB_ACTIONS.has(a.id) && !PANE_ACTIONS.has(a.id)).map((a) => combo(a.id)).filter(Boolean),
      ring: combo('shortcutsWheel'),
      closePane: combo('closePane'),
      escClose: escCloses(),
      // The speed reader's key as the user reads it, for its button's tooltip.
      readLabel: label(combo('speedRead')),
    }),
    /** Settings › Shortcuts' requests (web/cloud.js) and the list of them all (web/cheatsheet.js). */
    async handle(body) {
      switch (body.type) {
        case 'list':
          return state();
        case 'record':
          return await record();
        case 'set': {
          const why = set(String(body.id || ''), body.combo);
          return why ? { error: why } : state();
        }
        case 'ringMouse':
          if (RING_MOUSE.includes(body.mode)) {
            settings.set('ringMouse', body.mode === 'ctrl' ? undefined : body.mode);
            onChange();
          }
          return state();
        case 'reset':
          reset(typeof body.id === 'string' && body.id ? body.id : null);
          return state();
        case 'escClose':
          settings.set('escClosesTerminal', body.on === true);
          onChange();
          return state();
        default:
          throw new Error('unknown request');
      }
    },
  };
}

module.exports = { createShortcuts, comboOf, keyOfCode, keyOfKey, label, accelerator };

'use strict';
// The env view's side in the app (the Mac's MainWindowController.openEnv(folder:) and EnvSync.openShare): opening a
// project's env screen in the terminal that is in its folder (a new terminal when none is), and the Share button's window.
// main.js hands over what it owns (init); the shared env's engine (envsync.js) and its windows (envwindows.js) are
// required when first needed, as they load nothing for someone who never shares.
const path = require('path');

let deps = null;

/**
 * `chats`: main.js's Map of terminals; `termCwd(id, chat)`: the folder a terminal's env view looks at; `showChat(id)`:
 * brings its window to the front; `openChatWindow(opts)`: a new terminal, its id; `send(page, channel, data)`; `dialog`
 * and `tr` for the one question this asks.
 */
function init(d) {
  deps = d;
}

const lazy = (name) => {
  try {
    return require(name);
  } catch {
    return null;
  }
};

/** Whether two folders are the same one (Windows paths ignore case and take either slash). */
const same = (a, b) => {
  const norm = (p) => path.resolve(String(p || '')).replace(/[\\/]+$/, '').toLowerCase();
  return !!a && !!b && norm(a) === norm(b);
};

/** The share root of a folder (the git top level) when the engine knows it, else the folder itself. */
function rootOf(folder) {
  const sync = lazy('./envsync');
  try {
    const r = sync && typeof sync.cachedRootOf === 'function' ? sync.cachedRootOf(folder) : null;
    if (typeof r === 'string' && r) return r;
  } catch {}
  return folder;
}

/**
 * The env screen of the project at `folder`: the terminal whose folder belongs to it comes to the front with its env view
 * open; none, a new terminal in the folder opens it.
 */
function openEnv(folder) {
  if (!deps || typeof folder !== 'string' || !folder) return false;
  const { chats, termCwd, showChat, openChatWindow, send } = deps;
  const target = rootOf(folder);
  const hit = [...chats.entries()].find(([id, c]) => c.win && !c.win.isDestroyed() && same(rootOf(termCwd(id, c)), target));
  if (hit) {
    const [id, c] = hit;
    showChat(id);
    if (!c.envOpen) send(c.page, 'term:env');
    return true;
  }
  const id = openChatWindow({ cwd: folder, title: path.basename(folder) });
  const c = chats.get(id);
  if (!c) return false;
  const wc = c.page && c.page.webContents;
  const toggle = () => !c.envOpen && send(c.page, 'term:env');
  // The page's scripts have run when it has loaded: its env view is listening then.
  if (wc && !wc.isDestroyed() && wc.isLoading()) wc.once('did-finish-load', () => setTimeout(toggle, 0));
  else setTimeout(toggle, 0);
  return true;
}

/**
 * The Share button (the Mac's EnvSync.openShare): the share sheet, or the manage view of a share this folder is in; "sign
 * in" first when the account isn't. Never for a folder the page didn't list.
 */
async function openShare(folder) {
  if (!deps || typeof folder !== 'string' || !folder) return;
  const sync = lazy('./envsync');
  if (sync) {
    if ((sync.signedIn == null || !sync.accountId) && typeof sync.identify === 'function') await sync.identify().catch(() => {});
    if (sync.signedIn !== true) {
      deps.dialog.showMessageBox({ type: 'info', message: deps.tr('env.share.signIn'), buttons: [deps.tr('common.ok')] }).catch(() => {});
      return;
    }
    if (typeof sync.prepare === 'function') sync.prepare(folder);
  }
  const windows = lazy('./envwindows');
  if (windows && typeof windows.showShare === 'function') windows.showShare({ root: folder, title: path.basename(rootOf(folder)) });
}

module.exports = { init, openEnv, openShare };

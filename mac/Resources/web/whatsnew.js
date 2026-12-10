'use strict';

// What's new, and tips.
//  · What's new, on the Mac and on Windows: every release's notes, from the API (GET v1/releases, newest first; Windows
//    ships the same versions with the same notes). They show after an update (the corner's "updated" note, messages.js),
//    in the notifications, in Settings and under Help → What's New (cloud.js): only this platform's lines, the changes you
//    voted for on the Roadmap first and marked, the first few as the highlights and the rest behind "all changes".
//    Windows has no build numbers: there a release is found and counted as yours by its version.
//  · Tips (the Mac only: they name its keys and trackpad): Help → Tips lists the features few people find (cloud.js). The
//    dashboard also shows one of them, at most one a day, beside its control, and only to someone who never used that
//    feature; × puts it away for good. No tour.
window.WhatsNew = (() => {
  const MAC = window.__platform !== 'win32';
  const api = (path) =>
    window.webkit.messageHandlers.cloud.postMessage({ type: 'social', method: 'GET', path }).catch(() => ({ error: 'offline' }));
  const TOP = 3; // the highlights: the corner's note and the window show these first

  // ---------- a release's lines ----------
  // A line for the other platform goes: "Windows: …", or one marked "(Windows only)" or "(Windows)" (on Windows: "Mac: …",
  // "(Mac only)", "(macOS)"). A line marked for this one loses the mark ("(Mac)" says nothing on a Mac). On Windows the
  // Mac's keys read as its own: "Cmd+R (Ctrl+R on Windows)" is "Ctrl+R", any other "Cmd+" is "Ctrl+".
  const mark = (os) => new RegExp(`\\(\\s*(yalnızca\\s+|sadece\\s+)?${os}(\\s+only)?\\s*\\)`, 'i');
  const OTHER_OS = MAC ? 'windows' : 'mac(?:os)?';
  const OTHER = new RegExp(`^\\s*${OTHER_OS}\\s*:|${mark(OTHER_OS).source}`, 'i');
  const OWN = new RegExp(`\\s*${mark(MAC ? 'mac(?:os)?' : 'windows').source}`, 'gi');
  const keysOf = (l) => (MAC ? l : l.replace(/\bCmd\+\S+\s*\(\s*(Ctrl\+\S+)\s+on\s+Windows\s*\)/gi, '$1').replace(/\bCmd\+/g, 'Ctrl+'));
  const lines = (notes) =>
    String(notes || '')
      .split(/\n+/)
      .map((l) => l.replace(/^\s*[-•*]\s*/, '').trim())
      .filter((l) => l && !OTHER.test(l))
      .map((l) => keysOf(l.replace(OWN, '').trim()));
  // One short line, for the corner and the notifications: no credits, up to its first full stop or semicolon (the
  // corner cuts what's still too long).
  const short = (l) => String(l).replace(/\.?\s*\b(Thanks to|Teşekkürler)\b.*$/i, '').split(/[.;]\s/)[0].trim();

  // "0.21.0", "0.21", "v0.21.0-staging" are one version.
  const norm = (v) => String(v || '').trim().replace(/^v/i, '').replace(/-.*$/, '').replace(/(\.0)+$/, '');
  // Versions compared by their numbers: below 0 when `a` is older.
  const cmp = (a, b) => {
    const x = norm(a).split('.').map(Number), y = norm(b).split('.').map(Number);
    for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) - (y[i] || 0);
    return 0;
  };
  // A release you have: by its build on the Mac, by its version on Windows (no builds there); anything without either.
  const have = (r, version, build) => (build ? r.build <= build : !version || cmp(r.version, version) <= 0);
  // Words to match a Roadmap feature with a line's topic ("Codex: …" for "Codex optimization").
  const words = (s) => String(s || '').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((w) => w.length > 3).map((w) => w.replace(/s$/, ''));
  const topic = (l) => (/^([^:]{1,40}):\s/.exec(l) || [])[1] || '';

  // A release as it shows: what you voted for first, each marked (`voted`), on the line about it or, when no line is,
  // on a line of its own (the feature's name); then the others as written (the notes lead with what matters most).
  // `top` are the highlights, `more` the rest.
  function arrange(release, items) {
    const rest = lines(release.notes).map((text) => ({ text, voted: false }));
    const first = [];
    for (const it of items || []) {
      const w = words(it.title);
      const at = rest.findIndex((l) => words(topic(l.text)).some((x) => w.includes(x)));
      first.push(at >= 0 ? { ...rest.splice(at, 1)[0], voted: true } : { text: it.title, voted: true });
    }
    const all = [...first, ...rest], n = Math.max(TOP, first.length);
    return { top: all.slice(0, n), more: all.slice(n) };
  }

  // ---------- releases ----------
  let list = null;
  let loading = null;
  const releases = (again) => {
    if (list && !again) return Promise.resolve(list);
    loading =
      loading ||
      api('v1/releases?limit=8').then((r) => {
        loading = null;
        if (r && Array.isArray(r.releases)) list = r.releases;
        return list;
      });
    return loading;
  };
  // A version's release: by its build, else by its number, else (a staging build, or a Windows-only fix: its own version
  // isn't out) the newest one before it.
  const exact = (rs, version, build) => {
    const v = norm(version);
    return (rs || []).find((r) => build && r.build === build) || (rs || []).find((r) => norm(r.version) === v) || null;
  };
  function find(rs, version, build) {
    if (!rs || !rs.length) return null;
    return exact(rs, version, build) || (build ? rs.find((r) => r.build < build) : version ? rs.find((r) => cmp(r.version, version) < 0) : null) || null;
  }
  // The same, for a build older than the newest few: asked for by itself (GET v1/releases?build=), then kept in the list,
  // so the notifications show it too. Only a reply for that very build counts (an API without ?build= sends the newest).
  async function release(version, build) {
    const rs = await releases();
    if (!rs) return null;
    if (!exact(rs, version, build) && build) {
      const got = await api(`v1/releases?build=${encodeURIComponent(build)}`);
      const r = got && Array.isArray(got.releases) ? got.releases.find((x) => x.build === build) : null;
      if (r && !rs.some((x) => x.build === r.build)) {
        rs.push(r);
        rs.sort((a, b) => b.build - a.build);
      }
    }
    return find(rs, version, build);
  }
  // The Roadmap features you voted for that shipped in a version (GET v1/roadmap: `mine`, and the version it shipped in).
  async function voted(version) {
    const r = await api('v1/roadmap');
    const v = norm(version);
    return r && Array.isArray(r.moved) ? r.moved.filter((i) => i.status === 'shipped' && i.mine && norm(i.version) === v) : [];
  }

  // ---------- tips ----------
  // `at`: the control a tip shows beside on the dashboard (none: Help → Tips only). `key`: the shortcut it names, as the
  // user set it (Settings › Shortcuts); a tip whose keys were taken off is left out of the list.
  const TIPS = [
    { id: 'wheel', at: '#newchat', key: 'shortcutsWheel',
      text: (k, f = 4) => f
        ? t(k ? 'whatsnew.tip.wheel.fingersKeys' : 'whatsnew.tip.wheel.fingers', { fingers: t(f === 3 ? 'whatsnew.tip.three' : 'whatsnew.tip.four'), keys: k })
        : t('whatsnew.tip.wheel.keys', { keys: k }) },
    { id: 'notes', at: '#p-notes > header', text: () => t('whatsnew.tip.notes.text') },
    { id: 'streamer', at: '#strm', text: () => t('whatsnew.tip.streamer.text') },
    { id: 'copyReply', key: 'copyReply', need: true, text: (k) => t('whatsnew.tip.copyReply.text', { keys: k }) },
    { id: 'undoClose', key: 'undoClose', need: true, text: (k) => t('whatsnew.tip.undoClose.text', { keys: k }) },
    { id: 'tile', text: () => t('whatsnew.tip.tile.text') },
    { id: 'themes', at: '#activity [data-view=themes]', text: () => t('whatsnew.tip.themes.text') },
    { id: 'keys', key: 'keyboardShortcuts', text: (k) => (k ? t('whatsnew.tip.keys.text', { keys: k }) : t('whatsnew.tip.keys.textNoKey', { path: `${t('menu.title.help')} › ${t('menu.keyboardShortcuts')}` })) },
  ];
  const tipTitle = (tp) => t(`whatsnew.tip.${tp.id}.title`);
  // `keyOf(id)`: a shortcut's keys as the user set them now (Shortcuts.swift, through the "keys" handler); "" for keys
  // taken off, undefined for one it doesn't know (the default below is named then). Help → Tips and the dashboard's tip
  // both read them so.
  const DEFAULT_KEYS = { copyReply: '⇧⌘C', undoClose: '⇧⌘T', keyboardShortcuts: '' };
  const defaultKey = (id) => (id === 'shortcutsWheel' ? t('whatsnew.key.ring') : DEFAULT_KEYS[id]);
  async function keys() {
    const h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.keys;
    const st = h ? await h.postMessage({ type: 'list' }).catch(() => null) : null;
    const all = st && Array.isArray(st.shortcuts) ? st.shortcuts : [];
    const keyOf = (id) => all.find((k) => k.id === id)?.label;
    keyOf.fingers = st && st.ringFingers !== undefined ? st.ringFingers : 4; // the Ring's trackpad click: 4, 3 or 0
    return keyOf;
  }
  // A tip as it reads with those keys; null when the keys it names were taken off.
  const tipText = (t, keyOf) => {
    const k = t.key ? (keyOf && keyOf(t.key) !== undefined ? keyOf(t.key) : defaultKey(t.key)) : '';
    const f = keyOf && keyOf.fingers !== undefined ? keyOf.fingers : 4;
    if (t.id === 'wheel' && !f && !k) return null; // the Ring has no way to open: no tip
    return t.need && !k ? null : t.text(k, f);
  };
  const tips = (keyOf) => TIPS.map((x) => ({ id: x.id, title: tipTitle(x), text: tipText(x, keyOf) })).filter((x) => x.text !== null);

  // The dashboard's tip of the day. What it keeps, on this computer: the features used, the tips put away, and today's.
  const DASH = MAC && !!document.getElementById('app');
  const KEY = 'whatsnew.tips';
  let T = { used: [], gone: [], day: '', id: '' };
  try {
    T = Object.assign(T, JSON.parse(localStorage.getItem(KEY) || '{}'));
  } catch {}
  const keep = () => {
    try {
      localStorage.setItem(KEY, JSON.stringify(T));
    } catch {}
  };
  let tipEl = null;
  let tipFor = null;
  let follow = 0;
  const visible = (el) => {
    if (!el) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
  };
  const today = () => new Date().toLocaleDateString('en-CA');
  const open = (t) => !T.used.includes(t.id) && !T.gone.includes(t.id);

  // A feature was used: its tip never shows (and goes, if it's up).
  function used(id) {
    if (T.used.includes(id)) return;
    T.used.push(id);
    keep();
    if (tipFor && tipFor.id === id) hideTip();
  }

  function hideTip() {
    clearInterval(follow);
    if (tipEl) tipEl.remove();
    tipEl = tipFor = null;
  }

  // Beside its control: to the right of the activity bar's icons, under (or above) the others, inside the window.
  function place() {
    const at = tipFor && document.querySelector(tipFor.at);
    if (!tipEl || !visible(at)) return tipEl && (tipEl.hidden = true);
    tipEl.hidden = false;
    const r = at.getBoundingClientRect(), w = tipEl.offsetWidth, h = tipEl.offsetHeight;
    let x, y;
    if (r.left < 60) {
      x = r.right + 10;
      y = r.top + r.height / 2 - h / 2;
    } else {
      x = r.left + r.width / 2 - w / 2;
      y = r.bottom + h + 18 > innerHeight ? r.top - h - 8 : r.bottom + 8;
    }
    tipEl.style.left = `${Math.round(Math.min(Math.max(8, x), innerWidth - w - 8))}px`;
    tipEl.style.top = `${Math.round(Math.min(Math.max(8, y), innerHeight - h - 8))}px`;
  }

  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  function showTip(tp, text) {
    hideTip();
    tipFor = tp;
    tipEl = document.createElement('div');
    tipEl.className = 'wn-tip';
    tipEl.setAttribute('role', 'note');
    tipEl.innerHTML =
      `<div class="h">${esc(t('whatsnew.tip.head', { title: tipTitle(tp).toLocaleLowerCase(I18N.locale) }))}</div><div class="r">${esc(text)}</div>` +
      `<button type="button" class="mb-x" title="${esc(t('whatsnew.tip.gotIt'))}" aria-label="${esc(t('whatsnew.tip.dismiss'))}">×</button>`;
    tipEl.querySelector('.mb-x').onclick = () => {
      T.gone.push(tp.id);
      keep();
      hideTip();
    };
    document.body.appendChild(tipEl);
    place();
    // The dashboard changes under it (a view of the activity bar, a panel folded): it follows, or hides with its control.
    follow = setInterval(place, 1000);
  }

  // Once the dashboard is up, in front and with nothing open over it: today's tip, or a new one if none showed today.
  // The next day the next one comes (one put away or used never does).
  let asking = false; // the keys are on their way
  function maybeTip() {
    if (!DASH || tipEl || asking) return;
    const boot = document.getElementById('boot'), ui = document.getElementById('cloudui');
    if (document.documentElement.classList.contains('paused') || visible(boot) || (ui && ui.classList.contains('on'))) return;
    if (typeof Streamer !== 'undefined' && Streamer.on) used('streamer');
    const can = TIPS.filter((t) => t.at && open(t) && visible(document.querySelector(t.at)));
    let t = null;
    if (T.day === today()) t = can.find((x) => x.id === T.id) || null;
    else if (can.length) {
      const from = TIPS.findIndex((x) => x.id === T.id);
      t = can.find((x) => TIPS.indexOf(x) > from) || can[0];
      T.day = today();
      T.id = t.id;
      keep();
    }
    if (!t) return;
    // With the keys as they're set now; a tip whose keys were taken off waits for the next day's.
    asking = true;
    keys().then((keyOf) => {
      asking = false;
      const text = tipText(t, keyOf);
      if (text !== null && !tipEl && open(t)) showTip(t, text);
    });
  }

  if (DASH) {
    // How each feature is found: the streamer switch, the themes, ⇧⌘J; the wheel the app reports (state below).
    document.addEventListener('click', (e) => {
      if (e.target.closest('#strm')) used('streamer');
      if (e.target.closest('#activity [data-view=themes]')) used('themes');
    }, true);
    addEventListener('keydown', (e) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.code === 'KeyJ') used('notes');
    }, true);
    addEventListener('resize', place);
    // A minute after the page starts, then every half minute until today's has shown.
    setTimeout(() => {
      maybeTip();
      setInterval(maybeTip, 30_000);
    }, 60_000);
  }

  // From the app (MainWindowController): whether the shortcut wheel was ever opened.
  const state = (s) => {
    if (s && s.wheel) used('wheel');
  };

  // `on`: what's new is there (the pages ask before using it); on both platforms now.
  return { on: true, TOP, lines, short, arrange, releases, find, have, release, voted, keys, tips, state };
})();

'use strict';

// Accounts, optional (the API: src/account.ts; the plan: atalay-terminal-hesaplar-plani.md). Settings → ACCOUNT signs in
// with GitHub (in the browser) or a 6-digit code sent by e-mail. A computer whose sign-in another computer already uses
// joins that account once its user picks which name to keep: XP and hours add up, friends and messages come together,
// the other name is freed. From then on the settings follow the account from computer to computer, the way VS Code's
// Settings Sync does it: on the first sync a setting changed on one side only goes to the other, one never changed
// here takes the account's, and one that differs is asked once. The Mac and Windows apps alike.
window.Account = (() => {
  const h = window.webkit && window.webkit.messageHandlers;
  if (!h || !h.cloud) return null;
  const cloud = (msg) => h.cloud.postMessage(msg).catch(() => null);
  const api = (method, path, body) => h.cloud.postMessage({ type: 'social', method, path, body }).catch(() => ({ error: 'offline' }));
  const themeCall = (msg) => (h.theme ? h.theme.postMessage(msg).catch(() => null) : Promise.resolve(null));
  const saversCall = (msg) => (h.savers ? h.savers.postMessage(msg).catch(() => null) : Promise.resolve(null));
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const tagText = (t) => `#${String(t ?? 0).padStart(4, '0')}`;
  const say = (m) => (typeof window.toast === 'function' ? window.toast(m) : console.warn(m));
  const stored = (k) => {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  };
  const store = (k, v) => {
    try {
      v == null ? localStorage.removeItem(k) : localStorage.setItem(k, v);
    } catch {}
  };
  // Every string below comes from the catalogs (i18n/<lang>/account.json, sync.json); `te` is escaped for innerHTML,
  // `th` takes the few inline tags the catalogs allow (b, em, code ...) with its params escaped.
  const te = (k, p) => esc(t(k, p));
  const th = (k, p) => I18N.html(k, p);
  // The API's error codes: errors.<code> (the shared catalog), else this file's own line for it, else a plain "something
  // went wrong".
  const errText = (e) => {
    const code = String(e || '');
    if (code && I18N.has(`errors.${code}`)) return t(`errors.${code}`);
    if (code && I18N.has(`account.err.${code}`)) return t(`account.err.${code}`);
    return t('account.err.generic');
  };

  let A = null; // GET v1/account
  let host = null; // Settings' ACCOUNT section while the menu is open
  const form = { mode: '', email: '', msg: '', bad: false, busy: false };
  let waiting = 0;

  const refreshCloud = () => cloud({ type: 'refresh' }).then((s) => s && window.Cloud?.render(s));

  async function load() {
    const r = await api('GET', 'v1/account');
    if (!r || r.error) return A;
    const was = A;
    A = r;
    render();
    paintIcon();
    // profile.js's Settings row and the profile's edit panel follow the account (its picture, its links, whether the server takes them).
    window.dispatchEvent(new CustomEvent('account'));
    if (A.pending && (!was || !was.pending || was.pending.id !== A.pending.id)) mergeDialog();
    if (A.signedIn) Sync.start(A);
    else {
      Sync.stop();
      guestLanguage();
    }
    termsAsk();
    return A;
  }

  // Where the message keys' block was (that encryption was retired on 2026-11-15): one honest line about where messages
  // are kept. They're encrypted on the way and at rest on the server (api/src/msgcrypt.ts), which can read them, so the
  // history shows on every computer.
  const msgsLine = () => `<p class="acct-why acct-msgs">${te('account.msgs')}</p>`;

  // ---------- Settings → ACCOUNT ----------
  const ago = (at) => I18N.fmtRelative(new Date(at));
  const isWin = (os) => /windows/i.test(os || '');
  const GH = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>';

  function render() {
    paintDanger();
    if (!host || !host.isConnected) return;
    if (!A) return setHTML(host, `<p class="acct-why">${te('account.loading')}</p>`);
    const status = form.msg ? `<p class="hk-status acct-status ${form.bad ? 'bad' : 'ok'}">${esc(form.msg)}</p>` : '';
    const mail =
        form.mode === 'email'
          ? '<div class="acct-form"><label class="hk-field"><span class="hk-prompt">@</span><input class="acct-email" type="email" maxlength="254" spellcheck="false" autocomplete="email" placeholder="you@example.com"></label>' +
            `<button type="button" class="mn-btn go" data-acct="send"${form.busy ? ' disabled' : ''}>${te('account.sendCode')}</button></div>`
          : form.mode === 'code'
            ? `<div class="acct-form"><label class="hk-field"><span class="hk-prompt">#</span><input class="acct-code" inputmode="numeric" maxlength="6" spellcheck="false" autocomplete="one-time-code" placeholder="${te('account.code.placeholder', { email: form.email })}"></label>` +
              `<button type="button" class="mn-btn go" data-acct="verify"${form.busy ? ' disabled' : ''}>${te('account.signIn')}</button></div>`
            : '';
    if (!A.signedIn) {
      setHTML(
        host,
        `<p class="acct-why">${te('account.why')}</p>` +
          '<div class="acct-btns">' +
          (A.methods.github ? `<button type="button" class="acct-btn" data-acct="github">${GH}${te('account.signInGithub')}</button>` : '') +
          (A.methods.email ? `<button type="button" class="acct-btn" data-acct="email">✉ ${te('account.signInEmail')}</button>` : '') +
          '</div>' +
          mail +
          status +
          msgsLine(),
      );
      const input = host.querySelector('.acct-email, .acct-code');
      if (input && document.activeElement !== input) {
        if (form.mode === 'email') input.value = form.email;
        input.focus();
      }
      return;
    }
    const who = [A.github ? `${GH}<b>${esc(A.github)}</b>` : '', A.email ? `✉ <b>${esc(A.email)}</b>` : ''].filter(Boolean).join('<i>·</i>');
    // This computer first, then the others, the most recently seen first.
    const devices = [...A.devices.filter((d) => d.current), ...A.devices.filter((d) => !d.current)]
      .map(
        (d) =>
          `<div class="acct-dev${d.current ? ' me' : ''}"><span class="acct-os">${isWin(d.os) ? '⊞' : ''}</span>` +
          `<span class="acct-dev-main"><b>${te(d.current ? 'account.dev.this' : isWin(d.os) ? 'account.dev.win' : 'account.dev.mac')}</b><small>${esc(d.os || t('account.dev.unknown'))}${d.app ? ` · ${te('account.dev.app', { version: d.app })}` : ''}</small></span>` +
          `<small class="acct-seen">${d.current ? te('account.dev.inUse') : esc(ago(d.lastSeen))}</small>` +
          (d.current ? '' : `<button type="button" class="mn-btn mn-del" data-acct="remove" data-id="${esc(d.id)}" title="${te('account.dev.removeTitle')}">${te('common.remove')}</button>`) +
          '</div>',
      )
      .join('');
    const on = Sync.enabled();
    // GitHub says an address of theirs, verified, is another account's: join it once a code to that address proves it
    // (never on the address alone).
    const hint = A.emailHint && !form.mode
      ? `<div class="acct-hint"><span>${th('account.hint', { email: A.emailHint })}</span>` +
        `<button type="button" class="mn-btn go" data-acct="hintsend">${te('account.sendCode')}</button><button type="button" class="mn-btn" data-acct="hintno">${te('account.hint.no')}</button></div>`
      : '';
    // The other way in, added to this account.
    const add = (!A.email && !A.emailHint ? `<button type="button" class="mn-btn" data-acct="email">✉ ${te('account.addEmail')}</button>` : '') +
      (!A.github && A.methods.github ? `<button type="button" class="mn-btn acct-addgh" data-acct="github">${GH}${te('account.addGithub')}</button>` : '');
    setHTML(
      host,
      `<div class="acct-who"><span class="acct-ok">✓ ${te('account.signedIn')}</span>${who}</div>` +
        hint +
        (add || mail ? `<div class="acct-add">${add}</div>${mail}` : '') +
        `<div class="acct-devs">${devices}</div>` +
        `<div class="hk-row"><span>${te('account.sync.title')}<small>${te('account.sync.hint')}</small></span>` +
        `<button type="button" class="hk-sw acct-sync${on ? ' on' : ''}" role="switch" aria-checked="${on}" title="${te('account.sync.switchTitle')}"><i></i></button></div>` +
        status +
        msgsLine() +
        `<div class="acct-end"><button type="button" class="mn-btn" data-acct="signout">${te('account.signOutHere')}</button></div>`,
    );
  }

  // GitHub's picture can change on github.com. Its server says how long a copy is good for (cache-control: max-age=300,
  // with an ETag), so it's asked for again at most every 5 minutes: on ⌘R, when the dashboard comes back into sight
  // and when the menu opens, never while hidden. The same address each time: the web view keeps the copy meanwhile and,
  // once it's older, checks it with GitHub (an unchanged picture costs a 304), and GitHub's cache stays whole.
  let picAt = 0;
  function refreshPic(force) {
    if (!A || !A.avatar || document.hidden || (!force && Date.now() - picAt < 300_000)) return;
    picAt = Date.now();
    const url = A.avatar;
    const fresh = new Image();
    fresh.onload = () => document.querySelectorAll('img.acct-avatar, #top img.id-pic').forEach((i) => {
      if (i.getAttribute('src') !== url) return;
      i.src = '';
      i.src = url;
    });
    fresh.src = url;
  }
  document.addEventListener('visibilitychange', () => refreshPic(false));
  window.addEventListener('focus', () => refreshPic(false));

  // The corner's card (cloud.js renderId) is where your picture and status show now: it follows the account (who's signed
  // in, the picture) and your status.
  function paintIcon() {
    if (A) window.Cloud?.paintMe?.();
  }

  function say2(msg, bad = false) {
    form.msg = msg;
    form.bad = bad;
    render();
  }

  async function github() {
    say2(t('account.github.opening'));
    const r = await api('POST', 'v1/auth/github', {});
    if (!r || r.error) return say2(errText(r?.error), true);
    await cloud({ type: 'openSignIn', url: r.url });
    say2(t('account.github.finish'));
    clearInterval(waiting);
    const until = Date.now() + 10 * 60_000;
    // Done once this computer is signed in, or once GitHub joined the account it's already signed in to (add GitHub).
    const was = A && A.signedIn;
    const had = A && A.github;
    waiting = setInterval(async () => {
      if (Date.now() > until) {
        clearInterval(waiting);
        return say2('');
      }
      await load();
      // GitHub came back without signing in: why, and no more waiting.
      if (A && A.githubFailed) {
        clearInterval(waiting);
        return say2(errText(A.githubFailed), true);
      }
      if ((A && (A.signedIn !== was || A.github !== had)) || (A && A.pending)) {
        clearInterval(waiting);
        signedIn();
      }
    }, 2000);
  }

  function signedIn() {
    if (!A) return;
    // The top bar's card too (an e-mail code's sign-in brings no live event that would load it again).
    paintIcon();
    form.mode = '';
    if (A.pending) return say2('');
    say2('');
    say(A.github || A.email ? t('account.toast.signedInAs', { who: A.github || A.email }) : t('account.toast.signedIn'));
    refreshCloud();
  }

  async function sendCode() {
    const input = host && host.querySelector('.acct-email');
    form.email = (input ? input.value : form.email).trim();
    if (!form.email) return;
    form.busy = true;
    say2(t('account.code.sending'));
    const r = await api('POST', 'v1/auth/email', { email: form.email });
    form.busy = false;
    if (!r || r.error) return say2(errText(r?.error), true);
    form.mode = 'code';
    say2(t('account.code.sent', { email: form.email }));
  }

  async function verify() {
    const input = host && host.querySelector('.acct-code');
    const code = (input ? input.value : '').replace(/\D/g, '');
    if (code.length !== 6) return;
    form.busy = true;
    say2(t('account.code.checking'));
    const r = await api('POST', 'v1/auth/email/verify', { email: form.email, code });
    form.busy = false;
    if (!r || r.error) return say2(errText(r?.error), true);
    A = r.account;
    render();
    // No live event comes for an e-mail sign in, so tell the profile's edit panel and the others here, as load() does.
    window.dispatchEvent(new CustomEvent('account'));
    if (r.result === 'merge') {
      form.mode = '';
      say2('');
      return mergeDialog();
    }
    signedIn();
    Sync.start(A);
  }

  async function remove(id) {
    const d = A && A.devices.find((x) => x.id === id);
    if (!d) return;
    const r = await api('DELETE', `v1/account/devices/${id}`);
    if (!r || r.error) return say(errText(r?.error));
    A = r.account;
    render();
    say(t('account.dev.removed', { device: t(isWin(d.os) ? 'account.dev.win' : 'account.dev.mac') }));
  }

  function onClick(e) {
    const b = e.target.closest('[data-acct]');
    if (b) {
      const act = b.dataset.acct;
      if (act === 'github') return github();
      if (act === 'email') {
        form.mode = form.mode === 'email' ? '' : 'email';
        return say2('');
      }
      if (act === 'send') return sendCode();
      if (act === 'verify') return verify();
      if (act === 'remove') return remove(b.dataset.id);
      if (act === 'hintsend') {
        form.email = A.emailHint;
        form.mode = 'email';
        return sendCode();
      }
      if (act === 'hintno') {
        return api('DELETE', 'v1/account/hint').then((r) => {
          if (r && r.account) A = r.account;
          render();
        });
      }
      if (act === 'signout') return signOut();
    }
    if (e.target.closest('.acct-sync')) {
      Sync.enable(!Sync.enabled());
      render();
    }
  }

  function onKey(e) {
    if (e.key !== 'Enter') return;
    if (e.target.closest('.acct-email')) sendCode();
    if (e.target.closest('.acct-code')) verify();
  }

  // cloud.js's Settings page gives the section to fill while the menu is open.
  function mount(el) {
    host = el;
    if (!host) return;
    host.addEventListener('click', onClick);
    host.addEventListener('keydown', onKey);
    render();
    load();
  }

  // ---------- Settings → DANGER ZONE ----------
  // Deleting has its own section at the very end of Settings, apart from what's used every day (GitHub's Danger Zone,
  // Discord's Account Removal, Apple: a destructive action never sits where it's clicked by habit): "delete account…"
  // once signed in, "delete my data…" as a guest. deleteData() asks before anything goes.
  let dangerHost = null;
  function paintDanger() {
    if (!dangerHost || !dangerHost.isConnected) return;
    if (!A) return setHTML(dangerHost, '');
    const all = A.signedIn;
    setHTML(
      dangerHost,
      `<div class="hk-h danger-h">${te('account.danger.title')}</div><div class="danger-zone"><div class="hk-row">` +
        `<span>${te(all ? 'account.danger.deleteAccount' : 'account.danger.deleteData')}<small>${te(all ? 'account.danger.whatAccount' : 'account.danger.whatData')} · ${te('account.danger.chatsStay')}</small></span>` +
        `<button type="button" class="mn-btn acct-del" data-danger="delete">${te(all ? 'account.danger.deleteAccountBtn' : 'account.danger.deleteDataBtn')}</button></div></div>` +
        `<p class="st-note"><a class="st-ln" href="https://orbiterm.dev/privacy/" target="_blank" rel="noopener noreferrer">${te('account.privacy')}</a> \u00b7 ` +
        `<a class="st-ln" href="https://orbiterm.dev/terms/" target="_blank" rel="noopener noreferrer">${te('account.terms')}</a></p>`,
    );
  }
  function mountDanger(el) {
    dangerHost = el;
    if (!el) return;
    el.onclick = (e) => e.target.closest('[data-danger=delete]') && deleteData();
    paintDanger();
  }

  // ---------- the account menu, under the identity card ----------
  const icon = (cp) => `<i class="vs-ci">${String.fromCodePoint(cp)}</i>`;
  let menuEl = null;
  // `back` (Esc): the focus goes back to the card that opened the menu, when it was in the menu (or lost with it).
  function closeMenu(back) {
    const me = document.querySelector('#top .id-me');
    const refocus = back && menuEl && (menuEl.contains(document.activeElement) || document.activeElement === document.body);
    menuEl?.remove();
    menuEl = null;
    me?.setAttribute('aria-expanded', 'false');
    if (refocus) me?.focus();
    document.removeEventListener('mousedown', outside, true);
    document.removeEventListener('keydown', escape, true);
  }
  const outside = (e) => {
    if (menuEl && !menuEl.contains(e.target) && !e.target.closest('#top .id-me')) closeMenu();
  };
  // ↑ ↓ move between the rows (the status's small menu's while it's open), as in a Mac's menus. Esc closes the status's
  // small menu first, then this one.
  const escape = (e) => {
    if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && menuEl) {
      const sub = menuEl.querySelector('.mn-pick');
      const rows = [...(sub || menuEl).querySelectorAll('button')].filter((b) => sub || !b.closest('.mn-pick'));
      if (!rows.length) return;
      e.preventDefault();
      e.stopPropagation();
      const i = rows.indexOf(document.activeElement), down = e.key === 'ArrowDown';
      return rows[i < 0 ? (down ? 0 : rows.length - 1) : (i + (down ? 1 : -1) + rows.length) % rows.length].focus();
    }
    if (e.key !== 'Escape') return;
    const pick = menuEl && menuEl.querySelector('.mn-pick');
    if (!pick) {
      // Only the menu takes this Esc: the page behind it (cloud.js's view handler) must not also step back.
      e.preventDefault();
      e.stopPropagation();
      return closeMenu(true);
    }
    e.stopPropagation();
    statusPick(false);
    menuEl.querySelector('[data-m=status]')?.focus();
  };
  // The status row's small menu (cloud.js statusMenu: online, away, do not disturb, invisible), beside the row, as a
  // submenu: it opens on the row's hover or click, and closes on another row's hover; a status picked closes it all.
  function statusPick(open) {
    const row = menuEl && menuEl.querySelector('.acct-st');
    const b = row && row.querySelector('[data-m=status]');
    if (!b || !window.Cloud?.statusMenu) return;
    const shown = !!row.querySelector('.mn-pick');
    if (open === shown) return;
    window.Cloud.statusMenu(row, () => closeMenu());
    b.setAttribute('aria-expanded', String(open));
  }

  // Who you are, your status and your account, Slack's and Discord's way: at the top your picture and name#tag (a click
  // opens your profile; ⧉ copies the name#tag for a friend), your status under it, then your profile, Settings and the
  // account's own items. `keys`: opened from the keyboard, so its first row takes the focus (Esc gives it back).
  async function menu(anchor, keys) {
    if (menuEl) return closeMenu();
    if (!A) await load();
    refreshPic(false);
    if (!A) return say(errText('offline'));
    const ab = anchor || document.querySelector('#top .id-me');
    const line = A.signedIn
      ? `<span class="acct-ok-t">✓ ${te('account.signedIn')}</span> · ${esc(A.github ? `GitHub · ${A.github}` : A.email)}${A.devices.length > 1 ? ` · ${te('account.menu.computers', { count: A.devices.length })}` : ''}`
      : te('account.menu.guest');
    // A picture, square as on Steam: the GitHub one once signed in with it, the name's first letter otherwise.
    const pic = A.signedIn && A.avatar
      ? `<img class="acct-avatar" alt="" src="${esc(A.avatar)}">`
      : `<b class="acct-me-letter" aria-hidden="true">${esc((A.name || '?').trim().charAt(0).toUpperCase())}</b>`;
    const me = window.Social?.state()?.me;
    const st = (me && me.status) || 'offline';
    const status = window.Social
      ? `<div class="acct-st"><button type="button" data-m="status" aria-haspopup="menu" aria-expanded="false" title="${te('account.menu.statusTitle')}">${window.Social.dot(st)}<span>${esc(window.Social.PRESENCE[st]?.label || st)}</span><em aria-hidden="true">▸</em></button></div><hr>`
      : '<hr>';
    const items =
      `<button type="button" data-m="profile">${icon(0xea67)}${te('account.menu.profile')}</button>` +
      `<button type="button" data-m="settings">${icon(0xeb99)}${te('account.menu.settings')}</button>` +
      (A.signedIn
        ? `<button type="button" data-m="sync">${icon(0xea77)}${te('account.menu.sync')}<em>${te(Sync.enabled() ? 'common.on' : 'common.off')}</em></button>` +
          `<button type="button" data-m="signout">${icon(0xea6e)}${te('account.signOutHere')}</button>`
        : (A.methods.github || A.methods.email ? '<hr>' : '') +
          (A.methods.github ? `<button type="button" data-m="github">${GH}${te('account.signInGithub')}</button>` : '') +
          (A.methods.email ? `<button type="button" data-m="email">${icon(0xeb1c)}${te('account.menu.email')}</button>` : ''));
    menuEl = document.createElement('div');
    menuEl.className = 'acct-menu';
    menuEl.innerHTML =
      '<div class="acct-me">' +
      `<button type="button" class="acct-me-open" data-m="profile" title="${te('account.menu.yourProfile')}"><span class="acct-me-pic">${pic}</span>` +
      `<span class="acct-me-txt"><b>${esc(A.name)}<i>${tagText(A.tag)}</i></b><small>${line}</small></span></button>` +
      `<button type="button" class="acct-copy" data-m="copy" title="${te('account.menu.copyTitle')}" aria-label="${te('account.menu.copyLabel')}">⧉</button>` +
      '</div>' +
      status +
      items;
    document.body.appendChild(menuEl);
    // Under the card, its left edge on the card's (Steam's and Discord's account menus open the same way).
    ab?.setAttribute('aria-expanded', 'true');
    const r = ab ? ab.getBoundingClientRect() : { left: 12, bottom: 48 };
    menuEl.style.left = `${Math.round(Math.max(8, Math.min(innerWidth - menuEl.offsetWidth - 8, r.left)))}px`;
    menuEl.style.top = `${Math.round(r.bottom + 6)}px`;
    if (keys) menuEl.querySelector('button')?.focus();
    menuEl.onmouseover = (e) => {
      const b = e.target.closest('button');
      if (b && !b.closest('.mn-pick')) statusPick(b.dataset.m === 'status');
    };
    menuEl.onclick = (e) => {
      const b = e.target.closest('[data-m]');
      if (!b) return;
      const m = b.dataset.m;
      // Hovering opened it already; a click keeps it open (as a Mac's submenu), from the keys it takes them in.
      if (m === 'status') {
        statusPick(true);
        return e.detail === 0 && menuEl.querySelector('.mn-pick button')?.focus();
      }
      closeMenu();
      if (m === 'copy') return window.Cloud?.copyHandle();
      if (m === 'github') return github();
      if (m === 'profile') return window.Cloud?.openProfile();
      if (m === 'email' || m === 'settings') {
        if (m === 'email') form.mode = 'email';
        return window.Cloud?.openSettings();
      }
      if (m === 'sync') return Sync.enable(!Sync.enabled());
      if (m === 'signout') return signOut();
    };
    setTimeout(() => {
      document.addEventListener('mousedown', outside, true);
      document.addEventListener('keydown', escape, true);
    });
  }

  // A question over everything, with the way out first.
  function confirmBox(cls, html, yes) {
    return new Promise((resolve) => {
      document.querySelector('.acct-confirm')?.remove();
      const el = document.createElement('div');
      el.className = `mn-confirm acct-merge acct-confirm`;
      el.innerHTML = `<div class="mn-ask acct-ask ${cls}">${html}<div class="mn-ask-btns"><button type="button" class="mn-btn" data-ans="no">${te('common.cancel')}</button><button type="button" class="mn-btn ${cls === 'danger' ? 'mn-del' : 'go'}" data-ans="yes">${yes}</button></div></div>`;
      const done = (v) => {
        el.remove();
        document.removeEventListener('keydown', key, true);
        resolve(v);
      };
      const key = (e) => e.key === 'Escape' && done(false);
      el.onclick = (e) => {
        if (e.target === el) return done(false);
        const b = e.target.closest('[data-ans]');
        if (b) done(b.dataset.ans === 'yes');
      };
      document.addEventListener('keydown', key, true);
      document.body.appendChild(el);
      el.querySelector('[data-ans=no]').focus();
    });
  }

  async function signOut() {
    if (!A || !A.signedIn) return;
    const ok = await confirmBox(
      '',
      `<b>${te('account.signOut.title')}</b>` +
        `<p>${te(A.devices.length > 1 ? 'account.signOut.bodyMany' : 'account.signOut.body')} ` +
        `${te('account.signOut.guest', { name: A.name })}</p>`,
      te('account.signOut.btn'),
    );
    if (!ok) return;
    const r = await cloud({ type: 'signOut' });
    if (!r || r.error) return say(errText(r?.error || 'offline'));
    if (r.state) window.Cloud?.render(r.state);
    Sync.stop();
    await load();
    say(t('account.toast.signedOut', { name: A ? A.name + tagText(A.tag) : t('account.guest') }));
  }

  async function deleteData() {
    if (!A) return;
    const all = A.signedIn;
    // The API (leaving.ts) hides the account at once and signs out every computer, keeps it `days` days for its owner to
    // sign in again and get it back, then erases it. "Why are you leaving?" goes with it: optional, one answer, never in
    // the way. Its reasons are the admin panel's: the box opens at once with this copy of them and takes the server's when
    // they come (unless one was picked already), as it takes the server's number of days.
    const DEFAULT_REASONS = [
      { id: 'not_using', label: t('account.reason.not_using') },
      { id: 'broken', label: t('account.reason.broken') },
      { id: 'missing', label: t('account.reason.missing') },
      { id: 'privacy', label: t('account.reason.privacy') },
      { id: 'other_account', label: t('account.reason.other_account') },
    ];
    const fetching = api('GET', 'v1/account/leave-reasons');
    let days = 30;
    const D = () => `<span class="leave-days">${days}</span>`;
    const n = A.devices.length;
    const back = [A.github && t('account.leave.viaGithub', { name: A.github }), A.email && t('account.leave.viaEmail', { email: A.email })].filter(Boolean).join(t('account.leave.or'));
    // The days come in a span the server's number replaces later: the line is made with a marker, then escaped.
    const withDays = (key, p = {}) => esc(t(key, { ...p, days: '\u0001' })).replace(/\u0001/g, D());
    const facts = all
      ? `<li><em>${te('account.leave.now')}</em>${te('account.leave.nowAll', { where: t(n > 2 ? 'account.leave.where.many' : n === 2 ? 'account.leave.where.two' : 'account.leave.where.one', { n }) })}</li>` +
        `<li><em>${te('account.leave.changed')}</em>${withDays('account.leave.changedBody', { back })}</li>` +
        `<li class="leave-end"><em>${withDays('account.leave.afterHead')}</em>${te('account.leave.afterAll')}</li>`
      : `<li><em>${te('account.leave.now')}</em>${te('account.leave.nowGuest')}</li>` +
        `<li class="leave-end"><em>${withDays('account.leave.afterHead')}</em>${te('account.leave.afterGuest')}</li>`;
    const options = (reasons) => [...reasons, { id: 'other', label: t('account.reason.other') }]
      .map((x) => `<label class="leave-opt"><input type="radio" name="leave" value="${esc(x.id)}"><span>${esc(x.label)}</span></label>`)
      .join('');
    const asking = confirmBox(
      'danger',
      `<b>${te(all ? 'account.leave.titleAccount' : 'account.leave.titleData')}</b>` +
        `<ul class="leave-facts">${facts}</ul>` +
        `<fieldset class="leave-why"><legend>${te('account.leave.why')} <small>${te('account.leave.optional')}</small></legend><div class="leave-opts">${options(DEFAULT_REASONS)}</div>` +
        `<div class="leave-more" hidden><label for="leave-text">${te('account.leave.words')}</label><textarea id="leave-text" rows="3" maxlength="1000"></textarea></div>` +
        `<p class="leave-note">${te(all ? 'account.leave.noteAccount' : 'account.leave.noteData')}</p></fieldset>` +
        `<p class="leave-keep">${te('account.leave.keep')}</p>`,
      te(all ? 'account.leave.btnAccount' : 'account.leave.btnData'),
    );
    const box = document.querySelector('.acct-confirm');
    box.querySelector('.acct-ask').classList.add('acct-leave');
    const more = box.querySelector('.leave-more');
    const words = box.querySelector('#leave-text');
    fetching.then((got) => {
      if (!box.isConnected || !got || got.error) return;
      if (Number.isInteger(got.days) && got.days > 0) {
        days = got.days;
        box.querySelectorAll('.leave-days').forEach((x) => (x.textContent = days));
      }
      if (Array.isArray(got.reasons) && got.reasons.length && !box.querySelector('input[name=leave]:checked')) {
        setHTML(box.querySelector('.leave-opts'), options(got.reasons));
      }
    });
    // A second click on the picked reason takes it back (the question is optional); "Something else" opens the field.
    let was = null;
    box.querySelector('.leave-why').addEventListener('pointerdown', (e) => {
      const o = e.target.closest('.leave-opt');
      was = o && o.querySelector('input').checked ? o.querySelector('input') : null;
    });
    box.querySelector('.leave-why').addEventListener('click', (e) => {
      const input = e.target.closest('.leave-opt input');
      if (!input) return;
      if (input === was) input.checked = false;
      was = null;
      const other = input.checked && input.value === 'other';
      more.hidden = !other;
      if (other) words.focus();
    });
    // Selecting text in the field and letting go over the dark around the box doesn't close it (and lose the words).
    let downInside = false;
    box.addEventListener('mousedown', (e) => (downInside = !!e.target.closest('.acct-ask')));
    const closeOnBackdrop = box.onclick;
    box.onclick = (e) => (e.target === box && downInside ? undefined : closeOnBackdrop(e));
    const ok = await asking;
    if (!ok) return;
    const picked = box.querySelector('input[name=leave]:checked')?.value || '';
    const text = picked === 'other' ? words.value.trim().slice(0, 1000) : '';
    const r = await cloud({ type: 'deleteAccount', reason: picked, text });
    if (r?.error === 'last_admin') return say(t('account.err.last_admin'));
    if (!r || r.error) return say(errText(r?.error || 'offline'));
    Sync.stop();
    A = null;
    say(all ? t('account.toast.accountDeleted', { days }) : t('account.toast.dataDeleted'));
    window.Cloud?.close?.();
    if (r.state) window.Cloud?.render(r.state);
  }

  // ---------- merging: which name stays ----------
  // Esc does nothing while the merge or the settings question is up: its "not now" drops the merge (only signing in
  // again brings it back), so a stray key mustn't decide, and the page behind (a profile, Settings) mustn't close under
  // it either (Atalay, 2026-11-15). On the window in the capture phase, ahead of every other Esc handler.
  addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !document.querySelector('.acct-merge:not(.acct-confirm), .acct-conflict')) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);
  function mergeDialog() {
    const p = A && A.pending;
    if (!p || !p.mine || !p.theirs) return;
    document.querySelector('.acct-merge')?.remove();
    const side = (who, keep, label) =>
      `<button type="button" class="acct-side" data-keep="${keep}"><small>${esc(label)}</small><b>${esc(who.name)}<i>${tagText(who.tag)}</i></b>` +
      `<span>${te('account.merge.level', { level: who.level })} · ${esc(who.rank)}</span><em>${te('account.merge.hours', { hours: I18N.fmtNumber(who.hours) })} · ${te('account.merge.friends', { count: who.friends })} · ${te('account.merge.computers', { count: who.devices })}</em></button>`;
    const el = document.createElement('div');
    el.className = 'mn-confirm acct-merge';
    const viaKey = p.kind === 'github' ? 'github' : 'email';
    // The other one is an account its owner deleted (the API's leaving.ts), kept for them: this brings it back, under its
    // own name unless they pick this computer's.
    const back = !!p.theirs.deleted;
    const until = back && p.theirs.keptUntil ? I18N.fmtDate(new Date(p.theirs.keptUntil), { day: 'numeric', month: 'long' }) : '';
    el.innerHTML = back
      ? `<div class="mn-ask acct-ask"><b>${te('account.merge.back.title')}</b>` +
        `<p>${te(until ? `account.merge.back.body.${viaKey}.until` : `account.merge.back.body.${viaKey}`, { until })}</p>` +
        `<div class="acct-sides">${side(p.theirs, 'theirs', t('account.merge.deleted'))}${side(p.mine, 'mine', t('account.dev.this'))}</div>` +
        `<ul class="acct-fine"><li>${te('account.merge.back.f1')}</li><li>${te('account.merge.f.hours')}</li><li>${te('account.merge.f.freed')}</li></ul>` +
        `<div class="mn-ask-btns"><button type="button" class="mn-btn" data-ans="cancel">${te('account.notNow')}</button><button type="button" class="mn-btn go" data-ans="merge">${te('account.merge.back.btn')}</button></div></div>`
      : `<div class="mn-ask acct-ask"><b>${te('account.merge.join.title')}</b>` +
        `<p>${te(`account.merge.join.body.${viaKey}`)}</p>` +
        `<div class="acct-sides">${side(p.mine, 'mine', t('account.dev.this'))}${side(p.theirs, 'theirs', t('account.merge.other'))}</div>` +
        `<ul class="acct-fine"><li>${te('account.merge.f.hours')}</li><li>${te('account.merge.join.f1')}</li><li>${te('account.merge.f.freed')}</li></ul>` +
        `<div class="mn-ask-btns"><button type="button" class="mn-btn" data-ans="cancel">${te('account.notNow')}</button><button type="button" class="mn-btn go" data-ans="merge" disabled>${te('account.merge.btn')}</button></div></div>`;
    let keep = back ? 'theirs' : '';
    if (back) el.querySelector('.acct-side[data-keep=theirs]').classList.add('on');
    el.onclick = async (e) => {
      const s = e.target.closest('.acct-side');
      if (s) {
        keep = s.dataset.keep;
        el.querySelectorAll('.acct-side').forEach((x) => x.classList.toggle('on', x === s));
        el.querySelector('[data-ans=merge]').disabled = false;
        return;
      }
      const b = e.target.closest('[data-ans]');
      if (!b) return;
      if (b.dataset.ans === 'cancel') {
        el.remove();
        A = (await api('DELETE', `v1/account/merge/${encodeURIComponent(p.id)}`))?.account || A;
        return render();
      }
      b.disabled = true;
      b.textContent = t('account.merge.merging');
      const r = await api('POST', 'v1/account/merge', { id: p.id, keep });
      el.remove();
      if (!r || r.error) return say(errText(r?.error));
      A = r.account;
      render();
      paintIcon();
      say(t(back ? 'account.toast.back' : 'account.toast.merged', { name: `${A.name}${tagText(A.tag)}` }));
      refreshCloud();
      window.Social?.load();
      Sync.restart(A);
    };
    document.body.appendChild(el);
  }

  // ---------- the Terms of Use ----------
  // The API keeps which version of the Terms an account agreed to (account.ts `terms: { current, accepted }`). New
  // accounts agree by getting through the welcome (its line under the buttons; agreeTerms below). An account signed in
  // from before the Terms asks once per launch, the first time it's loaded: "Agree to the Terms", or "not now" (Esc, or a
  // click outside), which closes it and nothing else: every feature stays on, and it comes back at the next launch.
  // Guests are asked too (they're on the leaderboard, in friends' lists and messages); an account with no name yet isn't
  // (nothing shows of it), and a computer with no account at all is never held up by any of it.
  let termsShown = false;
  let termsAgreed = false;
  // POST the version the server says is current (never one this file guesses). Without the account loaded yet, load it first.
  async function postTerms() {
    if (!A || !A.terms) await load();
    const v = A && A.terms && A.terms.current;
    if (!v) return { error: 'offline' };
    const r = await api('POST', 'v1/account/terms', { version: v });
    if (r && !r.error) A = r;
    return r;
  }
  // The welcome's way: no question. A failure leaves nothing marked, so the window below asks at the next launch.
  async function agreeTerms() {
    if (termsAgreed) return;
    termsAgreed = true;
    const r = await postTerms();
    if (!r || r.error) termsAgreed = false;
    return r;
  }
  function termsAsk() {
    if (termsShown || termsAgreed || !A || !A.name || !A.terms || A.terms.accepted >= A.terms.current) return;
    // Not over the welcome (it agrees when it ends), nor over another question (the merge, the settings question, a confirm).
    if (document.querySelector('.pk.wel, .acct-confirm, .acct-merge, .acct-conflict, .acct-terms-box')) return;
    termsShown = true;
    const el = document.createElement('div');
    el.className = 'mn-confirm acct-terms-box';
    const link = (path, label) => `<a href="https://orbiterm.dev/${path}/" target="_blank" rel="noopener noreferrer">${esc(label)}</a>`;
    el.innerHTML =
      `<div class="mn-ask acct-ask acct-terms" role="dialog" aria-modal="true" aria-labelledby="acct-terms-h"><b id="acct-terms-h">${te('account.terms.title')}</b>` +
      `<p>${te('account.terms.p1')} ${te('account.terms.p2')}</p>` +
      `<p class="acct-terms-links">${link('privacy', t('account.privacy'))} \u00b7 ${link('terms', t('account.terms'))}</p>` +
      `<div class="mn-ask-btns"><button type="button" class="acct-terms-del" data-ans="delete">${te('account.terms.delete')}</button>` +
      `<button type="button" class="mn-btn" data-ans="later">${te('account.notNow')}</button><button type="button" class="mn-btn go" data-ans="agree">${te('account.terms.agree')}</button></div></div>`;
    const done = () => {
      el.remove();
      document.removeEventListener('keydown', key, true);
    };
    // Esc is "not now", and only that: the page behind (Settings, a profile) stays open.
    const key = (e) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopImmediatePropagation();
      done();
    };
    el.onclick = async (e) => {
      if (e.target === el) return done();
      const b = e.target.closest('[data-ans]');
      if (!b) return;
      if (b.dataset.ans === 'later') return done();
      if (b.dataset.ans === 'delete') {
        done();
        return deleteData();
      }
      b.disabled = true;
      const r = await postTerms();
      if (!r || r.error) {
        b.disabled = false;
        return say(errText(r?.error));
      }
      termsAgreed = true;
      done();
    };
    document.addEventListener('keydown', key, true);
    document.body.appendChild(el);
    // "Not now" has the focus: the window opens by itself a moment after launch, and a stray Enter mustn't agree.
    el.querySelector('[data-ans=later]').focus();
  }

  // ---------- settings sync ----------
  // The settings follow the account from computer to computer. Each synced setting: how to read it here (undefined: not
  // set here, the account's comes in), how to set one from another computer, which group it is asked about, and its
  // default (a value never changed here counts as not set). The layout of the dashboard is one of them
  // (`layout.dashboard`, layout.js). Mac and Windows share the web side; what is platform's own (the shortcuts, the Ring,
  // Esc) has a key per platform and a computer only reads and writes its own. Never synced, because they belong to the
  // computer: window places and sizes, terminal tabs and panes, the chats list's favourites and archive, power save, clean
  // up, "use my chats in Claude" (it installs things), sharing token counts, folded cards, one-off notices.
  //
  // How it keeps in step:
  //   - a change here goes out at once (a setting's own event, a click in Settings, a layout or view saved), with the 5 s
  //     poll as the net under it;
  //   - every PUT says which revision of each key it saw (`base`); the server skips a key someone else changed since and
  //     answers it in `conflicts`, which then apply here as the account's value;
  //   - on start and whenever the connection comes back the account is read FIRST and what is newer there applies, before
  //     anything of this computer goes out: a computer that was offline never overwrites a newer value.
  const PLAT = window.__platform === 'win32' ? 'win' : 'mac';
  const radarPost = (msg) => {
    try {
      h.radar && h.radar.postMessage(msg);
    } catch {}
  };
  const handlerCall = (name, msg) => (h[name] ? h[name].postMessage(msg).catch(() => null) : Promise.resolve(null));
  const keysCall = (msg) => handlerCall('keys', msg);
  const notesCall = (msg) => handlerCall('notesai', msg);
  const helpersCall = (msg) => handlerCall('helpers', msg);
  const chatsCall = (msg) => handlerCall('chats', msg);
  const canon = (v) => JSON.stringify(v, (_k, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, x[k]])) : x));
  const same = (a, b) => canon(a) === canon(b);
  const isObj = (v) => v && typeof v === 'object' && !Array.isArray(v);
  const rank = { off: 0, read: 1, write: 2 };

  // The views' own little settings, kept in this page's storage by git.js, cloud.js (the leaderboard) and app.js (spend).
  const VIEWS = {
    'view.git': {
      def: { collapse: '0', graphHeight: '0', ignoreTrim: '1', inline: '0', sideWidth: '300', smartCommit: '' },
      keys: { collapse: 'git.collapse', graphHeight: 'git.graphHeight', ignoreTrim: 'git.ignoreTrim', inline: 'git.inline', sideWidth: 'git.sideWidth', smartCommit: 'git.smartCommit' },
    },
    'view.leaderboard': { def: { by: 'week', metric: 'xp', who: 'everyone' }, keys: { by: 'lb-by', metric: 'lb-metric', who: 'lb-who' } },
    'view.spend': { def: { range: 'today' }, keys: { range: 'spend.range' } },
  };
  const WATCHED = new Set(Object.values(VIEWS).flatMap((v) => Object.values(v.keys)));
  const viewGet = (name) => {
    const v = VIEWS[name];
    return Object.fromEntries(Object.entries(v.keys).map(([f, k]) => [f, String(stored(k) ?? v.def[f])]));
  };
  const viewSet = (name, val) => {
    const v = VIEWS[name];
    if (!isObj(val)) return;
    for (const [f, k] of Object.entries(v.keys)) if (f in val && typeof val[f] === 'string') store(k, val[f] === v.def[f] ? null : val[f]);
    window.dispatchEvent(new CustomEvent('viewsync', { detail: name }));
  };

  let themeNames = {};
  const langName = (v) => (v === 'system' ? t('sync.lang.system') : (I18N.languages().find((l) => l.code === v) || {}).name || v);
  // `cat`: the group the first-sign-in question asks about. `late`: setting it reloads the pages, so it goes last, with the
  // state saved first. A set() that answers false did not take the value (a computer keeps what is safer for it).
  const ITEMS = [
    { key: 'theme', cat: 'appearance', def: 'atalay', show: (v) => themeNames[v] || v, set: (v) => themeCall({ type: 'choose', id: v }) },
    { key: 'uiFont', cat: 'appearance', def: 'mono', set: (v) => themeCall({ type: 'setUI', font: v }) },
    { key: 'uiScale', cat: 'appearance', def: 1, show: (v) => I18N.fmtNumber((Math.round(v * 100)) / 100, { style: 'percent' }), set: (v) => themeCall({ type: 'setUI', scale: v }) },
    { key: 'aiColors', cat: 'appearance', def: true, set: (v) => themeCall({ type: 'setUI', aiColors: v }) },
    { key: 'terminalFontSize', cat: 'appearance', def: undefined, show: (v) => `${v} pt`, set: (v) => cloud({ type: 'terminalFont', size: v }) },
    // Only a picked one, as the size: a computer without that font refuses it (TerminalFont.swift) and keeps its own,
    // without sending it back.
    { key: 'terminalFont', cat: 'appearance', def: undefined, set: (v) => cloud({ type: 'terminalFont', family: v }) },
    // Only once picked in the reader (the app answers nothing before): the default isn't a change.
    { key: 'reader.wpm', cat: 'other', def: 275, show: (v) => `${v} WPM`, set: (v) => (Number.isInteger(v) && v >= 25 && v <= 2000 ? cloud({ type: 'readerWpm', wpm: v }) : false) },
    { key: 'sound', cat: 'appearance', def: false, set: (v) => window.__sound?.set(v) },
    { key: 'language', cat: 'appearance', def: 'system', late: true, show: langName, set: (v) => (['system', ...I18N.languages().map((l) => l.code)].includes(v) && v !== I18N.setting ? I18N.setLanguage(v) : undefined) },
    {
      key: 'mascot.enabled', cat: 'appearance', def: false,
      set: (v) => {
        window.__mascotEnabled = v === true;
        window.dispatchEvent(new Event('mascotchange'));
        radarPost({ type: 'mascotEnabled', on: v === true });
      },
    },
    {
      key: 'mascot.mischief', cat: 'appearance', def: 3,
      set: (v) => {
        const level = Math.min(3, Math.max(0, Math.round(Number(v))));
        if (!Number.isFinite(level)) return false;
        window.__mascotMischief = level;
        window.dispatchEvent(new Event('mascotchange'));
        radarPost({ type: 'mascotMischief', level });
      },
    },
    { key: `keys.${PLAT}`, id: 'keys', cat: 'keys', def: {}, show: (v) => t('sync.keysChanged', { count: isObj(v) ? Object.keys(v).length : 0 }), set: (v) => setKeys(v) },
    PLAT === 'mac'
      ? { key: 'ring.mac', id: 'ring', cat: 'keys', def: 4, show: (v) => (v ? t('sync.ring.fingers', { count: v }) : t('common.off')), set: (v) => ([0, 3, 4].includes(Number(v)) ? keysCall({ type: 'fingers', fingers: Number(v) }) : false) }
      : { key: 'ring.win', id: 'ring', cat: 'keys', def: 'ctrl', show: (v) => t(`sync.ring.${v}`), set: (v) => (['ctrl', 'plain', 'off'].includes(v) ? keysCall({ type: 'ringMouse', mode: v }) : false) },
    { key: `escClose.${PLAT}`, id: 'escClose', cat: 'keys', def: false, set: (v) => keysCall({ type: 'escClose', on: v === true }) },
    { key: 'layout.dashboard', cat: 'layout', def: null, accountWins: true, show: (v) => t(v ? 'sync.layout.custom' : 'sync.layout.default'), set: (v) => window.PanelLayout?.import?.(isObj(v) ? v : null) },
    {
      key: 'ui.sidebarHidden', cat: 'layout', def: false,
      set: (v) => {
        window.__chats?.fold?.(v === true);
        // The app keeps it too (a fold from the page is told to it, as the list's own tag does).
        chatsCall({ type: 'closed', on: v === true });
      },
    },
    { key: 'view.git', cat: 'layout', def: VIEWS['view.git'].def, show: () => t('sync.custom'), set: (v) => viewSet('view.git', v) },
    { key: 'view.leaderboard', cat: 'layout', def: VIEWS['view.leaderboard'].def, show: () => t('sync.custom'), set: (v) => viewSet('view.leaderboard', v) },
    { key: 'view.spend', cat: 'layout', def: VIEWS['view.spend'].def, show: (v) => (isObj(v) ? String(v.range) : t('sync.custom')), set: (v) => viewSet('view.spend', v) },
    { key: 'rtk', cat: 'other', def: true, set: (v) => saversCall({ type: 'set', which: 'rtk', on: v }) },
    { key: 'caveman', cat: 'other', def: true, set: (v) => saversCall({ type: 'set', which: 'caveman', on: v }) },
    { key: 'updateRightAway', cat: 'other', def: false, set: (v) => cloud({ type: 'updateRightAway', on: v }).then((s) => s && window.Cloud?.render(s)) },
    {
      key: 'chats.worktreeNudge', cat: 'other', def: true,
      set: (v) => {
        window.__worktreeNudge = v !== false;
        radarPost({ type: 'worktreeNudge', on: v !== false });
      },
    },
    // Who may read the notes is the user's call on each computer: another computer can switch it off or down, never up
    // (raising goes through the app's own question, in Settings or the notes).
    {
      key: 'notes.ai', cat: 'other', def: 'off', show: (v) => t(`sync.notesAi.${v}`),
      set: async (v) => {
        if (!(v in rank)) return false;
        const cur = await notesCall({ type: 'state' });
        if (!cur || !(cur.mode in rank) || rank[v] >= rank[cur.mode]) return rank[v] === rank[cur?.mode];
        await notesCall({ type: 'mode', mode: v });
      },
    },
    {
      key: 'helpers.on', cat: 'other', def: true,
      set: async (v) => {
        const cur = await helpersCall({ type: 'state' });
        if (!cur || typeof cur.on !== 'boolean') return false;
        if (cur.on === (v === true)) return true;
        await helpersCall({ type: 'on', on: v === true });
      },
    },
    { key: 'discord.presence', cat: 'other', def: true, set: (v) => radarPost({ type: 'discordPresence', on: v === true }) },
    { key: 'discord.active', cat: 'other', def: true, set: (v) => radarPost({ type: 'discordActive', on: v === true }) },
    { key: 'discord.project', cat: 'other', def: false, set: (v) => radarPost({ type: 'discordProject', on: v === true }) },
  ];
  const CATS = ['appearance', 'keys', 'layout', 'other'];
  const labelOf = (it) => t(`sync.label.${it.id || it.key}`);
  const show = (it, v) => (typeof v === 'boolean' ? t(v ? 'common.on' : 'common.off') : it.show ? it.show(v) : String(v));

  // Shortcuts (this platform's own): the ones changed from how they came, as { action id: keys }. The account's set comes
  // in as the app's own requests: the ones not in it go back to how they came, then the others are set (twice over, for
  // keys two actions swap).
  async function setKeys(want) {
    want = isObj(want) ? want : {};
    let st = await keysCall({ type: 'list' });
    if (!st || !Array.isArray(st.shortcuts)) return false;
    for (const a of st.shortcuts) if (a.changed && !(a.id in want)) await keysCall({ type: 'reset', id: a.id });
    for (let pass = 0; pass < 2; pass++) {
      st = await keysCall({ type: 'list' });
      const have = Object.fromEntries((st?.shortcuts || []).map((a) => [a.id, a.combo]));
      let left = 0;
      for (const [id, combo] of Object.entries(want)) {
        if (!(id in have) || have[id] === combo) continue;
        const r = await keysCall({ type: 'set', id, combo: String(combo) });
        if (r && r.error) left++;
      }
      if (!left) break;
    }
  }

  async function collect() {
    const [ui, list, sav, font, st, keys, nai, rd, hel] = await Promise.all([
      themeCall({ type: 'ui' }),
      themeCall({ type: 'list' }),
      saversCall({ type: 'state' }),
      cloud({ type: 'terminalFont' }),
      cloud({ type: 'state' }),
      keysCall({ type: 'list' }),
      notesCall({ type: 'state' }),
      cloud({ type: 'readerWpm' }),
      helpersCall({ type: 'state' }),
    ]);
    if (list && list.themes) themeNames = Object.fromEntries(list.themes.map((t) => [t.id, t.name]));
    const shortcuts = keys && Array.isArray(keys.shortcuts) ? Object.fromEntries(keys.shortcuts.filter((a) => a.changed).map((a) => [a.id, a.combo])) : undefined;
    const dc = window.__discord;
    const mis = Number(window.__mascotMischief);
    const out = {
      theme: list ? list.chosen : undefined,
      uiFont: ui ? ui.font : undefined,
      uiScale: ui ? ui.scale : undefined,
      aiColors: ui ? ui.aiColors !== false : undefined,
      rtk: sav && sav.rtk && sav.rtk.available ? !!sav.rtk.on : undefined,
      caveman: sav && sav.caveman && sav.caveman.available ? !!sav.caveman.on : undefined,
      updateRightAway: st ? !!st.updateRightAway : undefined,
      terminalFontSize: font && font.chosen ? font.size : undefined,
      terminalFont: font && font.family ? font.family : undefined,
      'reader.wpm': rd && Number.isInteger(rd.wpm) ? rd.wpm : undefined,
      sound: window.__sound ? window.__sound.on() : undefined,
      language: I18N.setting,
      'mascot.enabled': typeof window.__mascotEnabled === 'boolean' ? window.__mascotEnabled : undefined,
      'mascot.mischief': Number.isFinite(mis) && window.__mascotMischief !== undefined ? mis : undefined,
      'chats.worktreeNudge': typeof window.__worktreeNudge === 'boolean' ? window.__worktreeNudge : undefined,
      'notes.ai': nai && nai.mode in rank ? nai.mode : undefined,
      'helpers.on': hel && typeof hel.on === 'boolean' ? hel.on : undefined,
      'discord.presence': dc && typeof dc.on === 'boolean' ? dc.on : undefined,
      'discord.active': dc && typeof dc.active === 'boolean' ? dc.active : undefined,
      'discord.project': dc && typeof dc.project === 'boolean' ? dc.project : undefined,
      [`keys.${PLAT}`]: shortcuts,
      'ring.mac': keys && typeof keys.ringFingers === 'number' ? keys.ringFingers : undefined,
      'ring.win': keys && typeof keys.ringMouse === 'string' ? keys.ringMouse : undefined,
      [`escClose.${PLAT}`]: keys && typeof keys.escClose === 'boolean' ? keys.escClose : undefined,
      'layout.dashboard': window.PanelLayout && window.PanelLayout.export ? window.PanelLayout.export() : undefined,
      'ui.sidebarHidden': window.__chats ? document.documentElement.classList.contains('chats-closed') : undefined,
      'view.git': viewGet('view.git'),
      'view.leaderboard': viewGet('view.leaderboard'),
      'view.spend': viewGet('view.spend'),
    };
    return out;
  }

  const Sync = {
    acct: null,
    base: null, // what was last in step with the account, per key
    revs: {}, // the server's revision of each key as last seen here
    timer: 0,
    kt: 0,
    q: Promise.resolve(),
    quiet: {}, // key -> until when a value just set from the account isn't read back as a change of this computer
    resyncAt: 0,
    enabled: () => stored('sync.on') !== '0',
    enable(on) {
      store('sync.on', on ? null : '0');
      if (on && A && A.signedIn) this.start(A);
      else this.stop();
      say(t(on ? 'sync.toast.on' : 'sync.toast.off'));
    },
    me: () => (A && A.devices.find((d) => d.current)?.id) || null,
    // One thing at a time: a poll, a change, a pull and a live value never overlap.
    run(fn) {
      this.q = this.q.then(fn).catch(() => {});
      return this.q;
    },
    // A tick, unless one is already waiting its turn (the poll and the kicks keep coming while the queue is held, e.g. by
    // the first-sign-in question): never a pile of them.
    soon() {
      if (this.tq) return this.q;
      this.tq = true;
      return this.run(() => {
        this.tq = false;
        return this.tick();
      });
    },
    async start(a) {
      if (!this.enabled() || !a || !a.signedIn) return this.stop();
      if (this.acct === a.id && this.timer) return;
      this.stop();
      this.acct = a.id;
      // In step under a build before revisions (no sync.revs yet): the settings this build adds were never compared, so
      // the first sync's merge runs once more (what is already the same asks nothing) instead of taking the account's.
      const older = stored(`sync.revs.${a.id}`) == null;
      try {
        this.base = JSON.parse(stored(`sync.base.${a.id}`) || 'null');
        this.revs = JSON.parse(stored(`sync.revs.${a.id}`) || 'null') || {};
      } catch {
        this.base = null;
        this.revs = {};
      }
      this.timer = setInterval(() => this.soon(), 5000);
      // The account first, then this computer's changes.
      await this.run(async () => {
        if (this.acct !== a.id) return;
        if (!this.base || older) await this.first();
        else await this.pull();
        await this.tick();
      });
    },
    restart(a) {
      this.stop();
      this.start(a);
    },
    stop() {
      clearInterval(this.timer);
      clearTimeout(this.kt);
      this.timer = 0;
      this.acct = null;
    },
    save() {
      if (!this.acct) return;
      store(`sync.base.${this.acct}`, JSON.stringify(this.base));
      store(`sync.revs.${this.acct}`, JSON.stringify(this.revs));
    },
    // A change here: it goes out in a moment. A guest only has its language to send (the server writes its notices and
    // e-mails in it).
    kick() {
      clearTimeout(this.kt);
      this.kt = setTimeout(() => {
        if (this.acct && this.base) this.soon();
        else if (!this.acct) guestLanguage();
      }, 450);
    },
    // The connection came back (the socket's `hello`, the network, the window in sight again): the account is read first.
    resync() {
      if (!this.acct || !this.base || Date.now() - this.resyncAt < 8000) return;
      this.resyncAt = Date.now();
      this.run(async () => {
        await this.pull();
        await this.tick();
      });
    },
    // One value from the account, set here. `late` ones (the language reloads the pages) go after the state is saved.
    async take(it, value, rev) {
      this.quiet[it.key] = Date.now() + 4000;
      if (rev !== undefined) this.revs[it.key] = rev;
      this.base[it.key] = value;
      if (it.late) {
        this.save();
        return it.set(value);
      }
      const r = await it.set(value);
      // This computer kept its own (set answered false): that is what is in step now, not the account's.
      if (r === false) this.base[it.key] = (await collect())[it.key];
    },
    // Whatever the account has that is newer than what this computer last saw, applied here before any of this
    // computer's own changes go out.
    async pull() {
      const remote = await api('GET', 'v1/settings');
      if (!remote || remote.error) return;
      const r = remote.settings || {};
      const revs = remote.revs || {};
      const cur = await collect();
      const later = [];
      for (const it of ITEMS) {
        const rv = r[it.key];
        if (rv === undefined) continue;
        const rrev = revs[it.key];
        const known = this.revs[it.key];
        // Newer on the server: its revision is past the one seen here, or (an API without revisions) its value differs.
        const newer = rrev !== undefined ? known === undefined || rrev > known : !same(rv, this.base[it.key]);
        if (!newer) continue;
        if (cur[it.key] !== undefined && same(cur[it.key], rv)) {
          this.base[it.key] = rv;
          if (rrev !== undefined) this.revs[it.key] = rrev;
          continue;
        }
        // Without revisions a value changed here as well is not settled by guessing: this computer's goes out as before.
        if (rrev === undefined && cur[it.key] !== undefined && !same(cur[it.key], this.base[it.key])) continue;
        if (it.late) later.push(it);
        else await this.take(it, rv, rrev);
      }
      this.save();
      for (const it of later) await this.take(it, r[it.key], revs[it.key]);
      this.save();
    },
    // The first time on this computer, as VS Code: a setting on one side only goes to the other; one never changed here
    // takes the account's; one that differs is asked once, by group. The dashboard's layout is the account's whenever it
    // has one.
    async first() {
      const remote = await api('GET', 'v1/settings');
      if (!remote || remote.error) return;
      const r = remote.settings || {};
      const local = await collect();
      const up = {}, conflicts = [], apply = [];
      // An older build's sync (start: `older`): a setting it kept in step and not changed here since is the account's now.
      const prev = isObj(this.base) ? this.base : null;
      this.base = { ...r };
      this.revs = { ...(remote.revs || {}) };
      for (const it of ITEMS) {
        const lv = local[it.key], rv = r[it.key];
        const unset = lv === undefined || same(lv, it.def) || (prev && it.key in prev && same(lv, prev[it.key]));
        if (rv === undefined) {
          if (!unset && lv !== undefined) up[it.key] = this.base[it.key] = lv;
        } else if (lv !== undefined && same(lv, rv)) {
          // in step already
        } else if (unset || it.accountWins) {
          apply.push(it);
        } else {
          conflicts.push({ it, lv, rv });
        }
      }
      if (conflicts.length) {
        const pick = await ask(conflicts);
        for (const c of conflicts) {
          if (pick[c.it.cat] === 'account') apply.push(c.it);
          else up[c.it.key] = this.base[c.it.key] = c.lv;
        }
      }
      // A value kept here is told to the server as the account's own newer one.
      const early = apply.filter((it) => !it.late), late = apply.filter((it) => it.late);
      for (const it of early) await this.take(it, r[it.key], (remote.revs || {})[it.key]);
      this.save();
      if (Object.keys(up).length) await this.put(up);
      this.save();
      for (const it of late) await this.take(it, r[it.key], (remote.revs || {})[it.key]);
      this.save();
    },
    // What changed here goes to the account; a key the server holds newer comes back in `conflicts` and applies here.
    async put(set) {
      const base = {};
      for (const k of Object.keys(set)) if (this.revs[k] !== undefined) base[k] = this.revs[k];
      const r = await api('PUT', 'v1/settings', Object.keys(base).length ? { set, base } : { set });
      if (!r || r.error) return false;
      const revs = r.revs && typeof r.revs === 'object' ? r.revs : {};
      const lost = r.conflicts && typeof r.conflicts === 'object' ? r.conflicts : {};
      for (const k of Object.keys(set)) {
        const it = ITEMS.find((x) => x.key === k);
        if (!it) continue;
        if (lost[k]) await this.take(it, lost[k].value, lost[k].rev);
        else {
          this.base[k] = set[k];
          // Only the keys written here: `revs` has every key's, and a newer one this computer hasn't applied yet would
          // hide that change from pull().
          if (typeof revs[k] === 'number') this.revs[k] = revs[k];
        }
      }
      this.save();
      return true;
    },
    // Every few seconds, and at once on a change: what changed here since goes to the account.
    async tick() {
      if (!this.acct || !this.base) return;
      const cur = await collect();
      const set = {};
      const now = Date.now();
      for (const it of ITEMS) {
        // Null (the dashboard's own layout) never goes out: the API can't keep a null and refuses the whole call with
        // it, so the other keys never got written and the same call went out again every 5 s.
        if (cur[it.key] == null || same(cur[it.key], this.base[it.key]) || this.quiet[it.key] > now) continue;
        set[it.key] = cur[it.key];
      }
      if (Object.keys(set).length) await this.put(set);
    },
    // Another computer changed some (the live event, with the revisions it carries): they apply here.
    apply(set, from, revs) {
      if (!this.acct || !this.base || from === this.me()) return;
      return this.run(async () => {
        const later = [];
        for (const it of ITEMS) {
          if (!(it.key in set)) continue;
          if (it.late) later.push(it);
          else await this.take(it, set[it.key], revs && revs[it.key]);
        }
        this.save();
        for (const it of later) await this.take(it, set[it.key], revs && revs[it.key]);
        this.save();
      });
    },
  };

  // A guest has no account to follow, but the server still writes its notices and e-mails in its language.
  async function guestLanguage() {
    if (!A || A.signedIn) return;
    const v = I18N.setting;
    if (stored('sync.guestLang') === v) return;
    const r = await api('PUT', 'v1/settings', { set: { language: v } });
    if (r && !r.error) store('sync.guestLang', v);
  }

  // A change here goes out at once: the settings' own events, a click or a key in Settings, the dashboard's layout or the
  // views' storage changing, the chats list folding.
  for (const ev of ['settingschange', 'mascotchange', 'notesaichange', 'helperschange', 'layoutchange', 'viewsync']) window.addEventListener(ev, () => Sync.kick());
  for (const ev of ['click', 'change']) document.addEventListener(ev, () => Sync.kick(), true);
  // Keys: only in a page of the dashboard's menus (Settings' shortcuts are set by the keyboard), not every key typed.
  document.addEventListener('keyup', (e) => e.target.closest?.('.mn-page') && Sync.kick(), true);
  const nativeSet = Storage.prototype.setItem, nativeRemove = Storage.prototype.removeItem;
  try {
    Storage.prototype.setItem = function (k, v) {
      nativeSet.call(this, k, v);
      if (this === window.localStorage && WATCHED.has(k)) Sync.kick();
    };
    Storage.prototype.removeItem = function (k) {
      nativeRemove.call(this, k);
      if (this === window.localStorage && WATCHED.has(k)) Sync.kick();
    };
  } catch {}
  // The chats list folding (⌘B or Ctrl+B, its tag, its bar) is the html element's `chats-closed` class.
  let folded = document.documentElement.classList.contains('chats-closed');
  new MutationObserver(() => {
    const now = document.documentElement.classList.contains('chats-closed');
    if (now !== folded) {
      folded = now;
      Sync.kick();
    }
  }).observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
  window.addEventListener('online', () => Sync.resync());
  document.addEventListener('visibilitychange', () => !document.hidden && Sync.resync());

  // The settings that differ, once, by group: for each one the account's or this computer's.
  function ask(conflicts) {
    return new Promise((resolve) => {
      document.querySelector('.acct-conflict')?.remove();
      const el = document.createElement('div');
      el.className = 'mn-confirm acct-conflict';
      const groups = CATS.map((cat) => ({ cat, list: conflicts.filter((c) => c.it.cat === cat) })).filter((g) => g.list.length);
      const picks = Object.fromEntries(groups.map((g) => [g.cat, 'account']));
      const row = (g) =>
        `<div class="acct-cat" data-cat="${g.cat}"><div class="hk-row"><span>${te(`sync.cat.${g.cat}`)}<small>${esc(g.list.map((c) => labelOf(c.it)).join(' · '))}</small></span>` +
        `<span class="lb-seg ui-seg"><button type="button" class="on" data-pick="account">${te('sync.ask.account')}</button><button type="button" data-pick="device">${te('sync.ask.device')}</button></span></div>` +
        `<details><summary>${te('sync.ask.details')}</summary><div class="acct-diff"><span></span><small>${te('sync.ask.account')}</small><small>${te('sync.ask.device')}</small>` +
        g.list.map((c) => `<span>${esc(labelOf(c.it))}</span><b>${esc(show(c.it, c.rv))}</b><b>${esc(show(c.it, c.lv))}</b>`).join('') +
        '</div></details></div>';
      el.innerHTML =
        `<div class="mn-ask acct-ask"><b>${te('sync.ask.title')}</b><p>${te('sync.ask.body')}</p>` +
        groups.map(row).join('') +
        `<div class="mn-ask-btns"><button type="button" class="mn-btn go" data-ans="ok">${te('sync.ask.ok')}</button></div></div>`;
      el.onclick = (e) => {
        const p = e.target.closest('[data-pick]');
        if (p) {
          const cat = p.closest('[data-cat]').dataset.cat;
          picks[cat] = p.dataset.pick;
          p.parentElement.querySelectorAll('button').forEach((b) => b.classList.toggle('on', b === p));
          return;
        }
        if (!e.target.closest('[data-ans]')) return;
        el.remove();
        resolve(picks);
      };
      document.body.appendChild(el);
    });
  }

  // Live: a sign-in finished in the browser, a merge, a computer removed; settings from another computer. The socket's
  // `hello` also comes again after the connection was lost: the account is read first.
  window.Social?.on((ev) => {
    if (ev.type === 'account' || ev.type === 'hello') load();
    if (ev.type === 'hello') Sync.resync();
    if (ev.type === 'status' || ev.type === 'snapshot' || ev.type === 'hello') paintIcon();
    if (ev.type === 'settings' && ev.set) Sync.apply(ev.set, ev.from, ev.revs);
  });
  setTimeout(load, 2500);

  // errText and GH: the welcome's sign-in says the same (cloud.js openFirst).
  // github: the sign-in with GitHub, for the Roadmap's Build board (a task is asked for with a GitHub account).
  return { mount, mountDanger, deleteData: () => deleteData(), agreeTerms: () => agreeTerms(), load, menu, state: () => A, errText, GH, github };
})();

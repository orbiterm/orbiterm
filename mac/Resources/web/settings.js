'use strict';

// Settings (the window cloud.js openMenu opens: the gear, the app menu and the account menu): a few categories on the left, the picked one on the right,
// as macOS System Settings, Discord, Linear, Slack and VS Code lay theirs out. Each category's settings sit in small
// groups, the most used first; a setting rarely changed waits under "advanced" (NN/g, progressive disclosure: two levels
// at most, the way in named for what's behind it). The window opens on the category used last (Apple HIG, Settings).
//
// Only the page's layout and words are here. Every setting keeps the classes cloud.js, account.js, profile.js and
// fonts.js look for, and they keep reading, setting and drawing them as before: cloud.js builds the page with html(),
// then mount() makes the categories work. The sound (app.js's window.__sound, the top bar's button) and the theme (the
// themes view) show here too, so everything set for the app can be found in Settings.
window.Settings = (() => {
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const stored = (k) => {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  };
  const store = (k, v) => {
    try {
      localStorage.setItem(k, v);
    } catch {}
  };
  // The computer as this platform names it (the Windows app sets __platform, preload.js).
  const WIN = window.__platform === 'win32';
  const MACHINE = WIN ? 'PC' : 'Mac';

  // Line icons, drawn like the top bar's gear (16×16, stroked in the text's colour).
  const svg = (d) => `<svg class="st-ico" viewBox="0 0 16 16" aria-hidden="true">${d}</svg>`;
  // Her on/off switch: native keeps it and sets window.__mascotEnabled (then fires 'mascotchange').
  const mascotOn = () => window.__mascotEnabled === true && (window.MascotUI ? window.MascotUI.ready() : true);
  const MISCHIEF_NAMES = [0, 1, 2, 3].map((i) => t(`settings.mischief.${i}`));
  const mischiefLevel = () => {
    const n = Number(window.__mascotMischief);
    return Number.isInteger(n) && n >= 0 && n <= 3 ? n : 3;
  };
  const PANES = [
    { id: 'account', name: t('settings.pane.account'), icon: svg('<circle cx="8" cy="5.4" r="2.7"/><path d="M2.6 14c.6-2.8 2.8-4.3 5.4-4.3s4.8 1.5 5.4 4.3"/>') },
    { id: 'appearance', name: t('settings.pane.appearance'), icon: svg('<path d="M8 1.8a6.2 6.2 0 1 0 0 12.4c.9 0 1.3-.6 1.3-1.2 0-.9-.8-1.2-.8-2 0-.7.6-1.2 1.3-1.2h1.6c1.7 0 2.8-1.1 2.8-2.7C14.2 4.1 11.4 1.8 8 1.8z"/><circle cx="4.9" cy="7.4" r=".9"/><circle cx="6.9" cy="4.6" r=".9"/><circle cx="10.2" cy="4.8" r=".9"/>') },
    { id: 'chats', name: t('settings.pane.chats'), icon: svg('<path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/><path d="M4.6 6.2 6.2 7.4 4.6 8.6M7.6 8.6h3"/>') },
    { id: 'claude', name: t('settings.pane.claude'), icon: svg('<circle cx="4.2" cy="8" r="2.1"/><circle cx="11.8" cy="8" r="2.1"/><path d="M6.3 8h3.4"/>') },
    // Right after Chats: both are about working in the terminals (Arc's word: the wheel opens with the mouse too).
    { id: 'shortcuts', name: t('settings.pane.shortcuts'), icon: svg('<rect x="1.5" y="4" width="13" height="8.5" rx="1.5"/><path d="M4.2 6.7h.01M6.4 6.7h.01M8.6 6.7h.01M10.8 6.7h.01M4.8 9.8h6.4"/>') },
    { id: 'privacy', name: t('settings.pane.privacy'), icon: svg('<rect x="3" y="7" width="10" height="7.2" rx="1.4"/><path d="M5.2 7V5a2.8 2.8 0 0 1 5.6 0v2"/><path d="M8 10v1.6"/>') },
    { id: 'general', name: t('settings.pane.general'), icon: svg('<circle cx="8" cy="8" r="2.2"/><circle cx="8" cy="8" r="4.6"/><path d="M8 1.4v2M8 12.6v2M1.4 8h2M12.6 8h2M3.3 3.3l1.4 1.4M11.3 11.3l1.4 1.4M3.3 12.7l1.4-1.4M11.3 4.7l1.4-1.4"/>') },
  ];
  // The categories this page has: Shortcuts only where the app keeps the keys (the Mac app's keys handler, html()).
  let panes = PANES;
  const last = () => (panes.some((p) => p.id === stored('settings.pane')) ? stored('settings.pane') : 'account');
  let current = last();
  let page = null;
  let mmeOff = null; // the "let friends send me memes" switch's Social listener (the same)
  let ndgOff = null; // the "let friends nudge me" switch's Social listener (the same)
  let hitOff = null; // the "show who fired at me" switch's Social listener, one at a time (mount() runs at every opening)

  // ---------- the pieces: a group, a row, a switch, the advanced fold ----------
  const group = (title, body, cls = '') => `<section class="st-group${cls ? ` ${cls}` : ''}">${title ? `<h3 class="st-h">${title}</h3>` : ''}<div class="st-box">${body}</div></section>`;
  const row = (label, hint, control, cls = '') =>
    `<div class="hk-row st-row${cls ? ` ${cls}` : ''}"><span class="st-l"><b>${label}</b>${hint == null ? '' : `<small${typeof hint === 'object' ? ` class="${hint.cls}"${hint.attr || ''}` : ''}>${typeof hint === 'object' ? hint.text : hint}</small>`}</span>${control}</div>`;
  // The sentence with {name} marks turned into the given HTML (links, spans, buttons): the text is escaped first.
  const withLinks = (key, links, params) => {
    const marks = {};
    Object.keys(links).forEach((k) => (marks[k] = `\u0001${k}\u0001`));
    let s = esc(t(key, Object.assign({}, params, marks)));
    for (const k of Object.keys(links)) s = s.split(marks[k]).join(links[k]);
    return s;
  };
  const sw = (cls, title, on, attr = '') => `<button type="button" class="hk-sw ${cls}" role="switch" aria-checked="${on}" title="${esc(title)}"${attr}><i></i></button>`;
  const more = (what, body) => `<details class="st-more"><summary><span>${esc(t('settings.advanced'))}</span><small>${what}</small></summary><div class="st-box">${body}</div></details>`;
  const pane = (id, title, lead, body) =>
    `<div class="st-pane" id="st-pane-${id}" data-pane="${id}" role="tabpanel" aria-labelledby="st-tab-${id}" tabindex="0"${id === current ? '' : ' hidden'}><h2 class="st-title">${title}</h2>${lead ? `<p class="st-lead">${lead}</p>` : ''}${body}</div>`;

  // The page cloud.js puts in the Settings window. c: { max, tag, ui, savers, archive, trash, keys }, what only cloud.js knows.
  function html(c) {
    panes = PANES.filter((p) => p.id !== 'shortcuts' || c.keys);
    current = last(); // the gear opens the one used last; openSettings picks its own after (show(pane, false))
    const pw = window.__powerSave, dc = window.__discord;
    const T = (k, p) => esc(t(k, p));
    const nav =
      `<nav class="st-nav" role="tablist" aria-label="${T('settings.title')}" aria-orientation="vertical">` +
      panes.map((p) =>
        `<button type="button" role="tab" id="st-tab-${p.id}" aria-controls="st-pane-${p.id}" data-pane="${p.id}" aria-label="${esc(p.name)}" title="${esc(p.name)}" aria-selected="${p.id === current}" tabindex="${p.id === current ? 0 : -1}" class="${p.id === current ? 'on' : ''}">${p.icon}<span>${esc(p.name)}</span></button>`).join('') +
      '</nav>';

    const account =
      // Your name, picture and links are changed on your profile page, where they show: a row that opens it with "Edit
      // profile" open (profile.js).
      (window.Profile
        ? group(T('settings.g.profile'), `<div class="prof-host">${row(T('settings.profile.name'), T('settings.profile.hint'), `<button type="button" class="st-btn prof-edit">${T('settings.profile.edit')}</button>`)}</div>`, 'st-pf')
        : '') +
      (window.Account ? group(T('settings.g.account'), '<div class="acct-host"></div>', 'st-acct') : '') +
      (window.Account ? '<div class="danger-host"></div>' : '');

    const appearance =
      group(T('settings.g.colours'), row(T('settings.theme'), T('settings.theme.hint'), `<span class="st-val"><b class="st-theme-name">…</b><button type="button" class="st-btn st-theme">${T('settings.theme.change')}</button></span>`)) +
      // Viktoria has her own switch (any theme; the app keeps it, Mascot.swift). Mischief (mascot.js MISCHIEF table; the app
      // keeps the level) and the credits show only while she is on.
      group(T('settings.g.mascot'),
        row('Viktoria', T('settings.mascot.hint'),
          (window.MascotUI?.slot() ?? '') + sw('st-mascot mas-when-ready' + (mascotOn() ? ' on' : ''), t('settings.mascot.show'), mascotOn(), window.MascotUI?.ready() === false ? ' hidden' : '')) +
        `<div class="st-mascot-more"${mascotOn() ? '' : ' hidden'}>` +
        row(T('settings.mascot.mischief'), T('settings.mascot.mischiefHint'),
          `<span class="lb-seg ui-seg st-mischief">${MISCHIEF_NAMES.map((n, i) => `<button type="button" data-level="${i}" class="${i === mischiefLevel() ? 'on' : ''}">${esc(n)}</button>`).join('')}</span>`) +
        '</div>' +
        // The downloaded files can go again (a quiet button, only while she is downloaded: cloud.js MascotUI).
        `<div class="mas-rm-wrap" hidden><button type="button" class="mas-remove">${withLinks('settings.mascot.remove', { size: '<span class="mas-mb">34</span> MB' })}</button></div>`) +
      // Credits the licences ask for (VRoid: that exact phrase; WalkLoop: its readme's credit format), and the model's.
      `<p class="st-note st-mascot-more"${mascotOn() ? '' : ' hidden'}>Model: Mei Sakuraniwa © ProjectCorelinjp<br>Character animation credits to pixiv Inc.'s VRoid Project<br>モーション：WalkLoop_v1_MotionDa／AirisuAsbel（だらてん） https://daraten.booth.pm/<br>Motions: Sachi (sachi2222, CC0), rerofumi (CC0), Maron Yatsuhashi, miracorabo</p>` +
      (c.ui
        ? group(T('settings.g.dashText'),
            row(T('settings.size'), T('settings.dashSize.hint'), '<span class="lb-seg ui-seg ui-scale"></span>') +
            row(T('settings.font'), T('settings.dashFont.hint'), '<span class="lb-seg ui-seg ui-font"></span>'))
        : '') +
      (c.ui && window.Fonts
        ? group(T('settings.g.termText'),
            row(T('settings.font'), { cls: 'tf-note', text: T('settings.termFont.hint') }, `<select class="tf-font" title="${T('settings.termFont.tip')}" disabled></select>`) +
            row(T('settings.size'), { cls: 'tf-keys', text: '' }, '<span class="tf-size"></span>') +
            '<div class="tf-demo" aria-hidden="true"><b>❯</b> claude <i>"make the login page faster"</i><em>0O 1lI {}</em></div>')
        : '') +
      (c.ui
        ? more(T('settings.g.aiColours'),
            row(T('settings.aiColours'), T('settings.aiColours.hint'), sw('ui-ai', t('settings.aiColours.tip'), true)))
        : '');

    const chats =
      (window.__sound
        ? group(T('settings.g.sound'), row(T('settings.sound'), T('settings.sound.hint'), sw('st-sound', t('settings.sound.tip'), !!window.__sound.on())))
        : '') +
      // Only where the app answers the switch (the Mac app sets window.__worktreeNudge): Windows has no worktrees yet.
      (typeof window.__worktreeNudge === 'boolean'
        ? group(T('settings.g.worktrees'), row(T('settings.worktree'),
            T('settings.worktree.hint'),
            sw('st-wtnudge' + (window.__worktreeNudge !== false ? ' on' : ''), t('settings.worktree.tip'), window.__worktreeNudge !== false)))
        : '') +
      (c.savers
        ? group(T('settings.g.savers'),
            row(`${T('settings.saver.rtk')} <em class="st-tag">rtk</em>`, { cls: 'ts-note', attr: ' data-which="rtk"', text: '…' }, sw('ts', t('cloud.saver.turn', { which: 'rtk' }), false, ' data-which="rtk"'), 'ts-row') +
            row(`${T('settings.saver.caveman')} <em class="st-tag">caveman</em>`, { cls: 'ts-note', attr: ' data-which="caveman"', text: '…' }, sw('ts', t('cloud.saver.turn', { which: 'caveman' }), false, ' data-which="caveman"'), 'ts-row'))
        : '') +
      (c.archive || c.trash
        ? group(T('settings.g.archived'),
            (c.archive ? row(T('settings.archived'), T('settings.archived.hint'), `<button type="button" class="st-btn arc-open">${T('settings.show')}</button>`) : '') +
            (c.trash ? row(T('settings.deleted'), T('settings.deleted.hint'), `<button type="button" class="st-btn trash-open">${T('settings.show')}</button>`) : ''))
        : '');

    // The keys of the app's actions, to change: a search on top for the 40-odd rows (VS Code's and Warp's keyboard
    // settings have one), then the list cloud.js draws (renderKeys) in .mn-keys. Looking them up is Help › Keyboard Shortcuts' list
    // (cheatsheet.js), apart from Settings.
    const shortcuts =
      '<label class="st-find"><svg class="st-ico" viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.5"/><path d="m10.3 10.3 3.6 3.6"/></svg>' +
      `<input type="search" class="ks-find" placeholder="${T('settings.keys.search')}" aria-label="${T('settings.keys.searchAria')}" spellcheck="false" autocomplete="off" autocapitalize="off"></label>` +
      '<div class="mn-keys"></div>';

    // Claude Desktop and Claude Code on this computer reaching the chats (Mcp.swift, the Windows app's mcp.js, the "mcp" handler):
    // off until turned on, and the app asks in its own window when it is, so this page can only ask. The sign that it's on is
    // in the Mac's menu bar, in Windows' system tray.
    const MCP_MODES = [['off', t('settings.mcp.off')], ['watch', t('settings.mcp.watch')], ['write', t('settings.mcp.write')]];
    const naiOpen = `<button type="button" class="st-ln st-nai-open">${T('settings.notesAi')}</button>`;
    const claude =
      // The accounts group (claude-accounts.js fills it, in the Mac app: the accounts bridge).
      (window.ClaudeAcct && window.webkit?.messageHandlers?.claudeAccounts ? '<div class="ca-mount"></div>' : '') +
      group(T('settings.g.mcp'),
        row(T('settings.mcp.use'), { cls: 'mcp-note', text: '…' },
          `<span class="lb-seg ui-seg st-mcp-mode">${MCP_MODES.map(([m, n]) => `<button type="button" data-mode="${m}">${esc(n)}</button>`).join('')}</span>`)) +
      `<div class="st-mcp-more" hidden>` +
      group(T('settings.g.connect'),
        row('Claude Desktop', { cls: 'mcp-desktop-note', text: '…' }, '<button type="button" class="st-btn mcp-desktop"></button>') +
        row('Claude Code', { cls: 'mcp-code-note', text: '…' }, '<button type="button" class="st-btn mcp-code"></button>') +
        row(T('settings.mcp.ext'), T('settings.mcp.ext.hint'), `<button type="button" class="st-btn mcp-ext">${T('settings.mcp.ext.btn')}</button>`)) +
      '</div>' +
      '<p class="st-note mcp-error" hidden></p>' +
      // Only where the notes' AI switch is (Settings > Privacy, the "notesai" handler).
      (c.notesai ? `<p class="st-note">${withLinks('settings.mcp.notesNote', { link: naiOpen })}</p>` : '') +
      `<p class="st-note">${T('settings.mcp.note1')}</p>` +
      `<p class="st-note">${T('settings.mcp.note2', { sign: t(WIN ? 'settings.mcp.signTray' : 'settings.mcp.signMenu') })}</p>`;

    const privacy =
      group(T('settings.g.yourProfile'),
        row(T('settings.pub'), { cls: 'wp-pub-hint', text: T('settings.pub.hint') }, sw('pub', t('settings.pub.tip'), true)) +
        row(T('settings.page'), { cls: 'st-url wp-url', text: '…' }, `<span class="st-two"><button type="button" class="st-btn wp-copy">${T('settings.page.copy')}</button><a class="st-btn wp-open" href="https://orbiterm.dev" target="_blank" rel="noopener noreferrer">${T('settings.page.open')}</a></span>`) +
        row(T('settings.act'), T('settings.act.hint'), sw('act', t('settings.act.tip'), true), 'st-sub') +
        row(T('settings.whn'), T('settings.whn.hint'), sw('whn', t('settings.whn.tip'), true), 'st-sub') +
        row(T('settings.tkd'), T('settings.tkd.hint'), sw('tkd', t('settings.tkd.tip'), true), 'st-sub') +
        row(T('settings.bdg'), T('settings.bdg.hint'), sw('bdg', t('settings.bdg.tip'), true), 'st-sub')) +
      '<p class="st-note wp-note"></p>' +
      group(T('settings.g.friendsBoard'),
        row(T('settings.brd'), T('settings.brd.hint'), sw('brd', t('settings.brd.tip'), true)) +
        // Kept by the app on this computer, not by the API (Cloud.swift, the Windows app's cloud.js): off, no token counts
        // leave it at all. The two under it are about how the counts it sent show on the board.
        row(T('settings.tks'), T('settings.tks.hint', { machine: MACHINE }), sw('tks', t('settings.tks.tip'), true)) +
        row(T('settings.tkn'), T('settings.tkn.hint'), sw('tkn', t('settings.tkn.tip'), true)) +
        // A friend's spaceship attack (attack.js): the switch's clicks and its state are attack.js's; its words too.
        (window.Attack?.on
          ? row(window.Attack.text.setting.title, window.Attack.text.setting.hint, sw(`atk-on${window.Attack.on() ? ' on' : ''}`, window.Attack.text.setting.aria, window.Attack.on()))
          : '') +
        // A friend's nudge (messages.js, nudge.ts): `social.nudges`, kept with the account like the others; mutual, so off stops you sending too.
        row(T('settings.ndg'), T('settings.ndg.hint'), sw('ndg-on on', t('settings.ndg.tip'), true)) +
        // A friend's meme GIF (memes.js, meme.ts): `social.memes`, mutual as the nudge.
        (window.Memes ? row(T('settings.mme'), T('settings.mme.hint'), sw('mme-on on', t('settings.mme.tip'), true)) : '')) +
      `<p class="st-note">${T('settings.ndg.note')}</p>` +
      (c.notesai
        ? group(T('settings.g.notesAi'),
            row(T('settings.na'), { cls: 'na-note', text: '…' },
              `<span class="lb-seg ui-seg st-notesai"><button type="button" data-mode="off">${T('settings.na.off')}</button><button type="button" data-mode="read">${T('settings.na.read')}</button><button type="button" data-mode="write">${T('settings.na.write')}</button></span>`)) +
          `<p class="st-note">${T('settings.na.note1')}</p>` +
          `<p class="st-note">${withLinks('settings.na.note2', { link: naiOpen })}</p>`
        : '') +
      // Remote control from the web (RemoteControl.swift): off until turned on here; its link, browsers and hidden
      // sessions are painted by paintRemote from window.__remote.
      (remoteHandler()
        ? group(T('settings.g.remote'),
            row(T('settings.rc'), { cls: 'rc-note', text: '…' }, sw('rc-on', t('settings.rc.tip'), false)) +
            '<div class="rc-more" hidden>' +
              row(T('settings.rc.pair'), { cls: 'rc-how', text: T('settings.rc.howQr') }, `<span class="st-two"><button type="button" class="st-btn rc-copy">${T('settings.page.copy')}</button><button type="button" class="st-btn rc-new">${T('settings.rc.new')}</button></span>`, 'st-sub') +
              `<div class="hk-row st-row st-sub rc-qr"><img alt="${T('settings.rc.qrAlt', { machine: MACHINE })}" width="160" height="160"></div>` +
              '<div class="rc-browsers"></div>' +
              '<div class="rc-sessions"></div>' +
            '</div>') +
          `<p class="st-note">${T('settings.rc.note', { machine: MACHINE })}</p>`
        : '') +
      (dc
        ? group(T('settings.g.discord'),
            row(T('settings.dc'), { cls: 'dc-note', text: '…' }, sw('dc-on', t('settings.dc.tip'), false)) +
            row(T('settings.dc.proj'), T('settings.dc.proj.hint'), sw('dc-proj', t('settings.dc.proj.tip'), false), 'st-sub') +
            row(T('settings.dc.act'), T('settings.dc.act.hint'), sw('dc-act', t('settings.dc.act.tip'), true), 'st-sub'))
        : '') +
      // What Orbiterm stores and the rules, in writing (orbiterm.dev; the Privacy Notice and the Terms), and where to ask.
      `<p class="st-note">${withLinks('settings.legal', {
        privacy: `<a class="st-ln" href="https://orbiterm.dev/privacy/" target="_blank" rel="noopener noreferrer">${T('settings.legal.privacy')}</a>`,
        terms: `<a class="st-ln" href="https://orbiterm.dev/terms/" target="_blank" rel="noopener noreferrer">${T('settings.legal.terms')}</a>`,
        mail: '<a class="st-ln" href="mailto:privacy@orbiterm.dev">privacy@orbiterm.dev</a>',
      })}</p>`;

    // The language, first in General: System follows the computer, then every language in its own name (I18N.languages()).
    const langs = window.I18N && I18N.languages ? I18N.languages() : [];
    const langNow = window.I18N ? I18N.setting : 'system';
    const langPick =
      `<select class="st-lang" aria-label="${T('settings.language')}" style="flex:none;height:2rem;max-width:15rem;padding:0 10px;border:1px solid rgba(var(--accent-rgb),0.45);border-radius:7px;background:transparent;color:var(--txt);font:500 0.8125rem/1 var(--font-sans);cursor:pointer">` +
      [{ code: 'system', name: t('settings.language.system') }, ...langs].map((l) =>
        `<option value="${esc(l.code)}"${l.code === langNow ? ' selected' : ''} style="background:rgb(var(--panel-rgb));color:var(--txt)">${esc(l.name)}</option>`).join('') +
      '</select>';

    const general =
      group(T('settings.g.language'), row(T('settings.language'), T('settings.language.hint'), langPick)) +
      // The fun layer's announcements (community.js): one switch for what you hear of others, where people look to turn
      // notices off (Atalay, 2026-11-15; it used to sit in Privacy as "community feed").
      (window.Community
        ? group(T('settings.g.notifications'),
            row(T('settings.announce'), T('settings.announce.hint'), sw('cf-feed', t('settings.announce.tip'), true)) +
            // Who fired at me (messages.js, attack.js): the card in the corner that waits until it's seen.
            row(T('settings.hit'), T('settings.hit.hint'), sw('cf-hit', t('settings.hit'), true)) +
            `<p class="st-note">${withLinks('settings.hit.note', { link: `<button type="button" class="st-ln st-atk-priv">${T('settings.hit.noteLink')}</button>` })}</p>`)
        : '') +
      group(T('settings.g.updates'), '<div class="hk-info"></div>') +
      (pw
        ? group(T('settings.g.battery'), row(T('settings.power'), T('settings.power.hint', { threshold: pw.threshold, saver: pw.saver || 'Low Power Mode' }), sw('pwr-auto', t('settings.power.tip'), true)))
        : '') +
      // Clean Up (cleanup.js, Cleanup.swift): what the line on the map does when the Mac runs low on memory, and when a chat counts as idle.
      // Only where the app answers (it sends its settings first). The Windows app lists no worktrees (yet).
      (!window.__cleanupPrefs ? '' : group(T('settings.g.memory'),
        row(T('settings.cu'), T('settings.cu.hint', { machine: MACHINE }), sw('cu-sug', t('settings.cu.tip'), true)) +
        row(T('settings.cu.swap'), T('settings.cu.swap.hint', { machine: MACHINE }), '<span class="lb-seg ui-seg cu-swap">' + [2, 4, 8].map((g) => `<button type="button" data-v="${g}">${g} GB</button>`).join('') + '</span>', 'st-sub cu-swaprow') +
        row(T('settings.cu.idle'), T('settings.cu.idle.hint'), '<span class="lb-seg ui-seg cu-idle">' + [[1, t('settings.cu.h1')], [12, t('settings.cu.h12')], [24, t('settings.cu.d1')], [72, t('settings.cu.d3')]].map(([h, n]) => `<button type="button" data-v="${h}">${esc(n)}</button>`).join('') + '</span>') +
        row(T('settings.cu.now'), T(WIN ? 'settings.cu.now.hintWin' : 'settings.cu.now.hint'), `<button type="button" class="st-btn cu-now">${T('settings.cu.open')}</button>`)));


    return (
      nav +
      '<div class="st-main">' +
      pane('account', T('settings.pane.account'), '', account) +
      pane('appearance', T('settings.pane.appearance'), '', appearance) +
      pane('chats', T('settings.pane.chats'), '', chats) +
      pane('claude', T('settings.pane.claude'), window.ClaudeAcct && window.webkit?.messageHandlers?.claudeAccounts ? T('settings.claude.leadAccts') : T('settings.claude.lead', { machine: MACHINE }), claude) +
      (c.keys ? pane('shortcuts', T('settings.pane.shortcuts'), T('settings.keys.lead'), shortcuts) : '') +
      pane('privacy', T('settings.pane.privacy'), T('settings.privacy.lead'), privacy) +
      pane('general', T('settings.pane.general'), '', general) +
      '</div>'
    );
  }

  // ---------- the categories ----------
  // keep: remembered for the next time Settings opens (the gear, the app menu). Opened for a purpose (the account menu's
  // "Settings…" and "Sign in with e-mail…", a badge's sign in, the shortcut list's "Change shortcuts…") it shows its
  // category without forgetting the last one.
  function show(id, keep = true) {
    if (!page || !page.isConnected || !panes.some((p) => p.id === id)) return;
    current = id;
    if (keep) store('settings.pane', id);
    page.querySelectorAll('.st-nav button').forEach((b) => {
      const on = b.dataset.pane === id;
      b.classList.toggle('on', on);
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
    });
    page.querySelectorAll('.st-pane').forEach((p) => (p.hidden = p.dataset.pane !== id));
    const main = page.querySelector('.st-main');
    if (main) main.scrollTop = 0;
  }

  // Her switch, and the blocks that only make sense while she is on (Mischief, credits).
  function paintMascot() {
    if (!page) return;
    const on = mascotOn();
    const b = page.querySelector('.st-mascot');
    if (b) {
      b.classList.toggle('on', on);
      b.setAttribute('aria-checked', String(on));
    }
    page.querySelectorAll('.st-mascot-more').forEach((el) => (el.hidden = !on));
    page.querySelectorAll('.st-mischief button').forEach((x) => x.classList.toggle('on', Number(x.dataset.level) === mischiefLevel()));
    window.MascotUI?.paint();
  }
  window.addEventListener('mascotchange', paintMascot);
  window.addEventListener('mascotasset', paintMascot);

  // Claude access: what the app says (window.__mcp), and the buttons that ask it to change.
  const mcpHandler = () => window.webkit?.messageHandlers?.mcp;
  function paintMcp() {
    if (!page) return;
    const s = window.__mcp;
    const mode = s ? s.mode : 'off';
    page.querySelectorAll('.st-mcp-mode button').forEach((b) => {
      b.classList.toggle('on', b.dataset.mode === mode);
      b.disabled = !s;
    });
    const note = page.querySelector('.mcp-note');
    if (note) note.textContent = t(`settings.mcp.note.${mode}`);
    const more = page.querySelector('.st-mcp-more');
    if (more) more.hidden = mode === 'off';
    if (!s) return;
    const d = page.querySelector('.mcp-desktop'), c = page.querySelector('.mcp-code');
    d.textContent = s.desktop ? t('settings.mcp.remove') : t('settings.mcp.connect');
    d.disabled = !s.desktopFound && !s.desktop;
    d.dataset.on = s.desktop ? '1' : '';
    c.textContent = s.code ? t('settings.mcp.connected') : t('settings.mcp.connect');
    c.disabled = !!s.code;
    // Windows' Claude Desktop goes on in the tray when its window closes: it reads its settings again only once quit from there.
    page.querySelector('.mcp-desktop-note').textContent = !s.desktopFound && !s.desktop ? t('settings.mcp.noDesktop', { machine: MACHINE })
      : s.desktop ? t(WIN ? 'settings.mcp.desktopOnWin' : 'settings.mcp.desktopOn')
      : t(WIN ? 'settings.mcp.desktopAddWin' : 'settings.mcp.desktopAdd');
    page.querySelector('.mcp-code-note').textContent = s.code ? t('settings.mcp.codeOn') : t('settings.mcp.codeAdd');
  }
  async function mcpAsk(msg) {
    const err = page && page.querySelector('.mcp-error');
    if (err) err.hidden = true;
    const r = await mcpHandler()?.postMessage(msg).catch(() => null);
    if (!r) return;
    const state = r.state || r;
    if (state.mode) window.__mcp = state;
    if (r.error && err) {
      err.textContent = r.error;
      err.hidden = false;
    }
    paintMcp();
    return r;
  }
  window.addEventListener('mcpchange', paintMcp);

  // Remote control from the web: what the app says (window.__remote, pushed on every change) and the buttons that ask it.
  const remoteHandler = () => window.webkit?.messageHandlers?.remote;
  const ago = (ms) => I18N.fmtRelative(new Date(ms));
  function paintRemote() {
    const box = page && page.querySelector('.rc-more');
    if (!box) return;
    const s = window.__remote;
    const on = !!s?.on;
    const b = page.querySelector('.hk-sw.rc-on');
    b.classList.toggle('on', on);
    b.setAttribute('aria-checked', String(on));
    b.disabled = !s;
    page.querySelector('.rc-note').textContent = !on ? t('settings.rc.off')
      : !s.signedIn ? t('settings.rc.pickName') : s.hosting ? t('settings.rc.hosting', { machine: MACHINE }) : t('settings.rc.connecting');
    box.hidden = !on;
    if (!on) return;
    const img = page.querySelector('.rc-qr img');
    img.hidden = !s.qr;
    // No QR code (the Windows app makes none): the link alone, opened in the browser to pair.
    page.querySelector('.rc-qr').hidden = !s.qr;
    page.querySelector('.rc-how').textContent = s.qr ? t('settings.rc.howQr') : t('settings.rc.howNoQr');
    if (s.qr && img.getAttribute('src') !== s.qr) img.src = s.qr;
    page.querySelector('.rc-copy').disabled = page.querySelector('.rc-new').disabled = !s.link;
    page.querySelector('.rc-browsers').innerHTML = (s.browsers || []).map((x) =>
      row(esc(x.name), esc(`${x.live ? t('settings.rc.liveNow') : t('settings.rc.lastSeen', { when: ago(x.seen) })} \u00b7 ${t('settings.rc.paired', { when: ago(x.added) })}`),
        `<button type="button" class="st-btn rc-forget" data-id="${esc(x.id)}">${esc(t('settings.rc.forget'))}</button>`, 'st-sub')).join('');
    page.querySelector('.rc-sessions').innerHTML = (s.sessions || []).map((x) =>
      row(esc(x.title || x.name), `${esc(x.name)} \u00b7 ${esc(t('settings.rc.hide'))}`,
        sw(`rc-hide${x.hidden ? ' on' : ''}`, t('settings.rc.hideTip'), !!x.hidden, ` data-sid="${esc(x.id)}"`), 'st-sub')).join('');
  }
  async function remoteAsk(msg) {
    const r = await remoteHandler()?.postMessage(msg).catch(() => null);
    if (r) window.__remote = r;
    paintRemote();
  }
  window.addEventListener('remotechange', paintRemote);

  function paintSound() {
    const b = page && page.querySelector('.st-sound');
    if (!b || !window.__sound) return;
    const on = !!window.__sound.on();
    b.classList.toggle('on', on);
    b.setAttribute('aria-checked', String(on));
  }

  async function paintTheme() {
    const name = page && page.querySelector('.st-theme-name');
    const h = window.webkit && window.webkit.messageHandlers;
    if (!name || !h || !h.theme) return name && (name.closest('.st-group').hidden = true);
    const list = await h.theme.postMessage({ type: 'list' }).catch(() => null);
    const t = list && list.themes && list.themes.find((x) => x.id === list.chosen);
    name.textContent = t ? t.name : '—';
  }

  // cloud.js calls it once the page is in the menu, before the other parts fill it.
  function mount(el) {
    page = el;
    if (!page) return;
    const nav = page.querySelector('.st-nav');
    nav.onclick = (e) => {
      const b = e.target.closest('button[data-pane]');
      if (b) show(b.dataset.pane);
    };
    // ↑ ↓ move between the categories, as in a list; Home and End to the first and the last.
    nav.onkeydown = (e) => {
      const i = panes.findIndex((p) => p.id === current);
      const to = { ArrowDown: i + 1, ArrowUp: i - 1 + panes.length, Home: 0, End: panes.length - 1 }[e.key];
      if (to == null) return;
      e.preventDefault();
      const next = panes[to % panes.length].id;
      show(next);
      nav.querySelector(`button[data-pane="${next}"]`)?.focus();
    };
    const wtn = page.querySelector('.st-wtnudge');
    if (wtn) wtn.onclick = () => {
      const on = wtn.getAttribute('aria-checked') !== 'true';
      window.__worktreeNudge = on;
      wtn.classList.toggle('on', on);
      wtn.setAttribute('aria-checked', String(on));
      window.webkit?.messageHandlers?.radar?.postMessage({ type: 'worktreeNudge', on });
    };
    const snd = page.querySelector('.st-sound');
    if (snd) snd.onclick = () => {
      window.__sound.set(!window.__sound.on());
      paintSound();
    };
    const th = page.querySelector('.st-theme');
    if (th) th.onclick = () => {
      window.Cloud?.close();
      window.GitView?.view('themes');
    };
    const mas = page.querySelector('.st-mascot');
    if (mas) mas.onclick = () => {
      const on = !mascotOn();
      window.__mascotEnabled = on;
      window.dispatchEvent(new Event('mascotchange')); // repaints this page and the Themes view's copy
      window.webkit?.messageHandlers?.radar?.postMessage({ type: 'mascotEnabled', on });
    };
    const mis = page.querySelector('.st-mischief');
    if (mis) mis.onclick = (e) => {
      const b = e.target.closest('button[data-level]');
      if (!b) return;
      const level = Number(b.dataset.level);
      window.__mascotMischief = level;
      window.dispatchEvent(new Event('mascotchange'));
      window.webkit?.messageHandlers?.radar?.postMessage({ type: 'mascotMischief', level });
    };
    // Who fired at me: its switch, kept with the account (`social.hitCard`) and synced like the others.
    const hit = page.querySelector('.hk-sw.cf-hit');
    const paintHit = () => {
      if (!hit || !hit.isConnected) return;
      const v = Social.prefs().hitCard !== false;
      hit.classList.toggle('on', v);
      hit.setAttribute('aria-checked', String(v));
      hit.disabled = !Social.state();
    };
    if (hit) {
      hit.onclick = async () => {
        const v = Social.prefs().hitCard === false;
        hit.disabled = true;
        const r = await Social.setPref('hitCard', v);
        hit.disabled = false;
        if (r.error) return typeof window.toast === 'function' && window.toast(r.error === 'offline' ? t('settings.toast.offline') : t('settings.toast.failed'));
        paintHit();
        if (typeof window.toast === 'function') window.toast(v ? t('settings.toast.hitOn') : t('settings.toast.hitOff'));
      };
      if (hitOff) hitOff();
      hitOff = Social.on((ev) => ['prefs', 'settings', 'snapshot'].includes(ev.type) && paintHit());
      paintHit();
    }
    // Let friends nudge me: its switch, kept with the account (`social.nudges`) and synced like the others.
    const ndg = page.querySelector('.hk-sw.ndg-on');
    const paintNdg = () => {
      if (!ndg || !ndg.isConnected) return;
      const v = Social.nudgeOn();
      ndg.classList.toggle('on', v);
      ndg.setAttribute('aria-checked', String(v));
      ndg.disabled = !Social.state();
    };
    if (ndg) {
      ndg.onclick = async () => {
        const v = !Social.nudgeOn();
        ndg.disabled = true;
        const r = await Social.setNudges(v);
        ndg.disabled = false;
        if (r.error) return typeof window.toast === 'function' && window.toast(r.error === 'offline' ? t('settings.toast.offline') : t('settings.toast.failed'));
        paintNdg();
        if (typeof window.toast === 'function') window.toast(v ? t('settings.toast.ndgOn') : t('settings.toast.ndgOff'));
      };
      if (ndgOff) ndgOff();
      ndgOff = Social.on((ev) => ['prefs', 'settings', 'snapshot'].includes(ev.type) && paintNdg());
      paintNdg();
    }
    // Let friends send me memes: its switch, kept with the account (`social.memes`, one of the prefs).
    const mme = page.querySelector('.hk-sw.mme-on');
    const paintMme = () => {
      if (!mme || !mme.isConnected) return;
      const v = Social.prefs().memes !== false;
      mme.classList.toggle('on', v);
      mme.setAttribute('aria-checked', String(v));
      mme.disabled = !Social.state();
    };
    if (mme) {
      mme.onclick = async () => {
        const v = Social.prefs().memes === false;
        mme.disabled = true;
        const r = await Social.setPref('memes', v);
        mme.disabled = false;
        if (r.error) return typeof window.toast === 'function' && window.toast(r.error === 'offline' ? t('settings.toast.offline') : t('settings.toast.failed'));
        paintMme();
        if (typeof window.toast === 'function') window.toast(v ? t('settings.toast.mmeOn') : t('settings.toast.mmeOff'));
      };
      if (mmeOff) mmeOff();
      mmeOff = Social.on((ev) => ['prefs', 'settings', 'snapshot'].includes(ev.type) && paintMme());
      paintMme();
    }
    // The language: System or one of I18N.languages(); the app applies it at once (menus rebuilt, pages reloaded).
    const lang = page.querySelector('.st-lang');
    if (lang) lang.onchange = () => window.I18N && I18N.setLanguage(lang.value);
    const toPriv = page.querySelector('.st-atk-priv');
    if (toPriv) toPriv.onclick = () => show('privacy');
    const mcpMode = page.querySelector('.st-mcp-mode');
    if (mcpMode) mcpMode.onclick = (e) => {
      const b = e.target.closest('button[data-mode]');
      if (b && !b.classList.contains('on')) mcpAsk({ type: 'mode', mode: b.dataset.mode });
    };
    const mcpD = page.querySelector('.mcp-desktop');
    if (mcpD) mcpD.onclick = () => mcpAsk(mcpD.dataset.on ? { type: 'disconnect' } : { type: 'connect', target: 'desktop' });
    const mcpC = page.querySelector('.mcp-code');
    if (mcpC) mcpC.onclick = () => mcpAsk({ type: 'connect', target: 'code' });
    const mcpE = page.querySelector('.mcp-ext');
    if (mcpE) mcpE.onclick = () => mcpAsk({ type: 'connect', target: 'extension' });
    mcpAsk({ type: 'state' });
    const rc = page.querySelector('.rc-more')?.closest('.st-group');
    if (rc) rc.onclick = (e) => {
      const b = e.target.closest('button');
      if (!b || b.disabled) return;
      if (b.classList.contains('rc-on')) remoteAsk({ type: 'enable', on: b.getAttribute('aria-checked') !== 'true' });
      else if (b.classList.contains('rc-copy')) remoteAsk({ type: 'copy' }).then(() => { b.textContent = t('common.copied'); setTimeout(() => (b.textContent = t('settings.page.copy')), 1500); });
      else if (b.classList.contains('rc-new')) remoteAsk({ type: 'newLink' });
      else if (b.classList.contains('rc-forget')) remoteAsk({ type: 'forget', id: b.dataset.id });
      else if (b.classList.contains('rc-hide')) remoteAsk({ type: 'hide', sid: b.dataset.sid, on: b.getAttribute('aria-checked') !== 'true' });
    };
    if (rc) remoteAsk({ type: 'state' });
    show(current);
    paintSound();
    paintTheme();
    paintMascot();
    window.WebPriv?.mountSettings(page);
  }

  // What takes the keys when Settings shows (cloud.js showTab): in Account the e-mail sign-in's field if it's open,
  // the hacker name otherwise; in Shortcuts its search, to type what you look for; elsewhere the picked category, never
  // a field out of sight.
  function focusTarget() {
    if (!page || !page.isConnected) return null;
    if (current === 'account') return page.querySelector('.acct-email, .acct-code') || page.querySelector('.st-nav button.on');
    if (current === 'shortcuts') return page.querySelector('.ks-find');
    return page.querySelector('.st-nav button.on');
  }

  return { html, mount, show, focusTarget, mcpAsk, current: () => current };
})();

'use strict';

// Moderasyon (moderation mode): an admin's powers on someone's profile, behind one switch at the top right. Off by default,
// off at every app start, off again after 15 idle minutes. On, a terminal-black console shows what only an admin knows
// about the person (status, rockets in 7 days, what runs on them now, the record in words) and three actions. Every action
// goes to the API as soon as it is confirmed; the heavy one (a 7 day rocket ban) needs a 1 second press-and-hold
// (the keyboard asks once instead). Spec and mock: araştırma/admin-yetkileri/moderasyon/.
// The API is unchanged: Social.adminCurb / adminLift / setAdminShield (v1/social/admin/...). profile.js draws the switch and
// the console's place; this file owns the mode, its templates and the hold.
window.Mod = (() => {
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const $ = (s, r = document) => r.querySelector(s);
  const Social = () => window.Social;
  const say = (m) => window.Profile?.say?.(m);

  const MOD_IDLE_MS = 15 * 60_000;
  const HOLD_MS = 1100;
  const KINDS = ['ban', 'slow', 'shield'];
  const DEF = { shield: '24h', slow: '1h', ban: '1h' };
  const MINUTES = { '1h': 60, '24h': 1440, '7d': 10080 };
  const COOLS = ['10', '30', '60'];
  const REASONS = [['spam', 'admin.reason.spam'], ['harass', 'admin.reason.harass'], ['cheat', 'admin.reason.cheat']];
  const heavy = (kind, dur) => kind === 'ban' && dur === '7d';

  // 16-unit stroke pictures (like profile.js PV_ICONS), drawn in currentColor.
  const I = {
    shield: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.5 13.5 3.5v4c0 3.2-2.3 5.6-5.5 7-3.2-1.4-5.5-3.8-5.5-7v-4z"/></svg>',
    slow: '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8.5" r="5.5"/><path d="M8 5.5v3l2 1.25M6.25 1.5h3.5"/></svg>',
    ban: '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6"/><path d="M3.9 3.9l8.2 8.2"/></svg>',
    eye: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.75 8s2.25-4.25 6.25-4.25S14.25 8 14.25 8 12 12.25 8 12.25 1.75 8 1.75 8z"/><circle cx="8" cy="8" r="1.75"/><path d="M2.5 13.5l11-11"/></svg>',
    bell: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 7a4 4 0 0 1 8 0c0 3 1.25 4 1.25 4H2.75S4 10 4 7z"/><path d="M6.75 13.25a1.4 1.4 0 0 0 2.5 0"/></svg>',
    warn: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.25 14.25 13H1.75z"/><path d="M8 6.5v3M8 11.4v.1"/></svg>',
  };

  // ---------- the mode (in memory only: never saved, so it is off whenever the app starts) ----------
  let isOn = false;
  let timedOut = false;
  let entering = false;
  let idleTimer = 0;
  let fresh = null; // a row or the record just changed: it tints once
  let cur = null; // { prof, id, ctx } the console was last drawn for
  // What lives only while a profile is open: the open tile's form, the reason being typed.
  const blank = () => ({ act: null, dur: '1h', cool: '60', reason: '', kb: false });
  let ui = blank();
  // True while a request is on its way: one at a time (any person's), and the console greys its buttons meanwhile.
  let sending = false;
  let focusNext = null;
  let press = null;
  let justHeld = false;
  // The form drops in once, when it opens, not again on every repaint.
  let formShown = null;

  const emit = () => window.dispatchEvent(new CustomEvent('modmode', { detail: { on: isOn } }));
  // Idle is measured on the wall clock: a timer stands still while the Mac sleeps, so waking also checks.
  let lastTouch = 0;
  const touch = () => {
    lastTouch = Date.now();
    clearTimeout(idleTimer);
    if (!isOn) return;
    idleTimer = setTimeout(idleCheck, MOD_IDLE_MS);
  };
  function idleCheck() {
    if (!isOn) return;
    if (sending) return touch(); // a request is still on its way: not idle
    const left = lastTouch + MOD_IDLE_MS - Date.now();
    if (left > 1000) {
      clearTimeout(idleTimer);
      idleTimer = setTimeout(idleCheck, left);
      return;
    }
    turnOff(true);
  }
  window.addEventListener('focus', idleCheck);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) idleCheck(); });
  // Only an admin's app has the mode (the switch is drawn only for one; the API decides every action anyway).
  const isAdminNow = () => Social()?.state?.()?.me?.admin === true;

  function turnOn() {
    isOn = true;
    timedOut = false;
    entering = true;
    ui = blank();
    touch();
    emit();
  }
  function turnOff(byIdle) {
    isOn = false;
    timedOut = !!byIdle;
    ui = blank();
    clearTimeout(idleTimer);
    emit();
  }
  // Leaving a profile (closing, stepping to another person, another view) drops the open form. The mode itself stays.
  function leave() {
    ui = blank();
    timedOut = false;
  }

  // ---------- words ----------
  const plural = (key, count) => t(key, { count });
  const lc = (s) => String(s).toLocaleLowerCase(I18N.locale);
  const kindName = (k) => t(`profile.admin.curb.${k}`);
  const tp = (key, p) => t(`profile.${key}`, p);
  // The record: 60 → "1 saat", 1440 → "24 saat", 10080 → "7 gün" (spec §7).
  const durLong = (min) => (min % 1440 === 0 && min >= 2880 ? plural('profile.admin.dur.days', min / 1440) : min % 60 === 0 ? plural('profile.admin.dur.hours', min / 60) : tp('admin.t.m', { m: min }));
  // The notification's preview, worded as the API words it (locale.ts durationText): minutes under an hour, hours under
  // two days ("24 sa"), else days.
  const durShort = (min) => (min < 60 ? tp('admin.t.m', { m: min }) : min < 2880 ? t('profile.admin.dur.short.h', { count: Math.round(min / 60) }) : t('profile.admin.dur.short.d', { count: Math.round(min / 1440) }));
  const leftText = (ms) => {
    const m = Math.max(1, Math.ceil(ms / 60000));
    const d = Math.floor(m / 1440), h = Math.floor((m % 1440) / 60), mm = m % 60;
    if (d) return h ? tp('admin.t.dh', { d, h }) : tp('admin.t.d', { d });
    if (h) return mm ? tp('admin.t.hm', { h, m: mm }) : tp('admin.t.h', { h });
    return tp('admin.t.m', { m: mm });
  };
  const hhmm = (d) => I18N.fmtDate(d, { hour: '2-digit', minute: '2-digit', hour12: false });
  const whenText = (v) => {
    const d = new Date(v);
    if (Number.isNaN(d.getTime())) return '';
    const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const diff = Math.round((day(new Date()) - day(d)) / 86400000);
    if (diff <= 0) return tp('admin.when.today', { time: hhmm(d) });
    if (diff === 1) return tp('admin.when.yesterday', { time: hhmm(d) });
    return I18N.fmtDate(d, { day: 'numeric', month: 'short' });
  };
  // The record's time column: today just the clock, yesterday "dün 16:40", older the day.
  const logTime = (v) => {
    const d = new Date(v);
    if (Number.isNaN(d.getTime())) return '';
    const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const diff = Math.round((day(new Date()) - day(d)) / 86400000);
    return diff <= 0 ? hhmm(d) : whenText(v);
  };

  function logLine(l) {
    const by = l.by?.name || tp('admin.log.system');
    const dm = l.detail?.minutes;
    let text;
    switch (l.action) {
      case 'attack_ban': text = tp('admin.log.ban', { by: '\u0001', dur: dm ? durLong(dm) : '' }); break;
      case 'attack_slow': text = tp('admin.log.slow', { by: '\u0001', dur: dm ? durLong(dm) : '', n: l.detail?.cooldownMin || '' }); break;
      case 'attack_shield': text = tp('admin.log.shield', { by: '\u0001', dur: dm ? durLong(dm) : '' }); break;
      case 'attack_lift': text = tp(`admin.log.lift.${KINDS.includes(l.detail?.kind) ? l.detail.kind : 'ban'}`, { by: '\u0001' }); break;
      case 'admin_shield': text = tp(l.detail?.on ? 'admin.log.adminShieldOn' : 'admin.log.adminShieldOff', { by: '\u0001' }); break;
      default: text = tp('admin.log.other', { by: '\u0001' });
    }
    const d = new Date(l.at);
    const iso = Number.isNaN(d.getTime()) ? '' : d.toISOString();
    // A function, not a string: a name with "$&" or "$'" in it stays as it is.
    return `<li${fresh === 'log' && l.fresh ? ' class="md-new"' : ''}><time${iso ? ` datetime="${iso}" title="${esc(I18N.fmtDate(d, { dateStyle: 'medium', timeStyle: 'short' }))}"` : ''}>${esc(logTime(l.at))}</time>` +
      `<p>${esc(text).replace('\u0001', () => `<b>${esc(by)}</b>`)}${l.note ? `<q>${esc(l.note)}</q>` : ''}</p></li>`;
  }

  // ---------- small pieces ----------
  const plate = (size) => Social()?.adminMark?.({ admin: true }, size) || '';
  const skel = (w, h) => `<i class="bd-skel" style="display:block;width:${w};height:${h}"></i>`;
  const online = () => navigator.onLine !== false;
  function seg(name, opts, val, label, cls = '') {
    return `<div class="bd-seg ${cls}" role="radiogroup" aria-label="${esc(label)}" style="--n:${opts.length};--i:${Math.max(0, opts.findIndex((o) => o[0] === val))}"><i class="bd-seg-thumb" aria-hidden="true"></i>` +
      opts.map((o) => `<button type="button" role="radio" aria-checked="${o[0] === val}" tabindex="${o[0] === val ? 0 : -1}" data-md="set" data-k="${name}" data-v="${o[0]}" data-fk="${name}-${o[0]}">${esc(o[1])}</button>`).join('') + '</div>';
  }

  // ---------- the switch, and your own shield ----------
  function switchHTML() {
    const out = timedOut && !isOn ? `<span class="md-out" role="status">${esc(tp('admin.mode.timedOut'))}</span>` : '';
    return out + `<button type="button" class="bd-glassbtn md-sw" role="switch" aria-checked="${isOn}" data-md="mode" data-fk="mode" title="${esc(tp(isOn ? 'admin.mode.off.tip' : 'admin.mode.tip'))}">` +
      `${plate('only')}<span class="md-sw-l">${esc(tp(isOn ? 'admin.mode.on' : 'admin.mode'))}</span><span class="md-t" aria-hidden="true"><i></i></span></button>`;
  }
  // The admin's own shield: a real switch in its own row of their card (it only touches you, and the switch is its own way back).
  function ownShieldHTML() {
    const on = !!Social()?.state()?.me?.adminShield;
    return `<div class="md-own${on ? ' on' : ''}"><span class="md-ic">${I.shield}</span><b id="md-own-l">${esc(tp('admin.shield'))}</b>` +
      `<span class="md-own-s" id="md-own-s">${esc(tp(on ? 'admin.shield.isOn' : 'admin.shield.isOff'))}</span>` +
      `<button type="button" class="md-own-sw" role="switch" aria-checked="${on}" aria-labelledby="md-own-l" aria-describedby="md-own-s" data-md="own" data-fk="own" title="${esc(tp('admin.shield.tip'))}"><span class="md-t" aria-hidden="true"><i></i></span></button></div>`;
  }

  // ---------- the console ----------
  const curbsOf = (prof) => prof?.adminView?.curbs || {};
  const giverOf = (prof, k) => (prof?.adminView?.log || []).find((l) => l.action === `attack_${k}` && l.by?.name)?.by?.name || '';

  function curbRow(prof, k, locked) {
    const c = curbsOf(prof)[k];
    const now = Date.now();
    const total = Math.max(1, c.endsAt - (c.createdAt || now));
    const pct = Math.max(0, Math.min(100, ((c.endsAt - now) / total) * 100));
    const by = giverOf(prof, k);
    const sub = [c.reason ? `<q>${esc(c.reason)}</q>` : '', by ? esc(tp('admin.gaveBy', { name: by })) : '', c.createdAt ? esc(whenText(c.createdAt)) : ''].filter(Boolean).join(' · ');
    const end = `<button type="button" class="md-btn" data-md="lift" data-kind="${k}" data-fk="lift-${k}" aria-label="${esc(tp('admin.lift.aria', { what: kindName(k) }))}"${locked ? ' disabled' : ''}>${esc(tp('admin.lift'))}</button>`;
    const endDate = I18N.fmtDate(new Date(c.endsAt), { dateStyle: 'medium', timeStyle: 'short' });
    return `<li class="md-curb${fresh === k ? ' md-new' : ''}" data-kind="${k}" style="--left:${pct.toFixed(1)}%"><span class="md-ic">${I[k]}</span>` +
      `<h4>${esc(kindName(k))}${c.cooldownMin ? `<span>${esc(tp('admin.every', { n: c.cooldownMin }))}</span>` : ''}<time datetime="${new Date(c.endsAt).toISOString()}" title="${esc(tp('admin.until', { when: endDate }))}">${esc(tp('admin.left', { time: leftText(c.endsAt - now) }))}</time></h4>` +
      `<p>${sub}</p>${end}<u aria-hidden="true"></u></li>`;
  }

  function noticeFor(kind, dur, cool, reason) {
    const min = MINUTES[dur];
    const why = reason ? `<mark>${esc(reason)}</mark>` : `<mark class="md-gap">${esc(tp('admin.notice.noReason'))}</mark>`;
    const body = esc(tp(`admin.notice.${kind}`, { dur: durShort(min), n: cool, reason: '\u0001' })).replace('\u0001', () => why);
    return [tp(`admin.notice.title.${kind}`, { dur: durShort(min) }), body];
  }

  function formHTML(prof, ctx) {
    const kind = ui.act;
    const dur = ui.dur, cool = ui.cool;
    const needs = kind !== 'shield';
    const reason = needs ? ui.reason : '';
    const ok = !needs || reason.trim().length > 0;
    const hv = heavy(kind, dur);
    const label = tp(`admin.go.${kind}`, { dur: tp(`admin.dur.${dur}`) });
    const [nt, nb] = noticeFor(kind, dur, cool, reason.trim());
    const holdLabel = tp('admin.hold', { what: label });
    const goBtn = !ok
      ? `<button type="submit" class="md-go${hv ? ' md-hold' : ''}" aria-disabled="true" data-fk="go"><span>${esc(hv ? holdLabel : label)}</span></button>`
      : hv
        ? (ui.kb
          ? `<div class="md-sure" role="group" aria-label="${esc(tp('admin.sure.aria'))}"><span>${esc(tp('admin.sure'))}</span><button type="button" class="md-btn" data-md="kb-no" data-fk="kb-no">${esc(tp('admin.cancel'))}</button><button type="button" class="md-go md-bad" data-md="commit" data-fk="kb-yes"><span>${esc(tp('admin.sure.yes'))}</span></button></div>`
          : `<button type="button" class="md-go md-bad md-hold" style="--p:0" data-md="hold" data-fk="go" aria-describedby="md-hold-tip"><span>${esc(holdLabel)}</span></button>`)
        : `<button type="submit" class="md-go ${kind === 'shield' ? 'md-ok' : 'md-bad'}" data-md="commit" data-fk="go"><span>${esc(label)}</span></button>`;
    const asking = ok && hv && ui.kb;
    const tip = !ok || asking ? '' : hv ? `<p class="md-hint" id="md-hold-tip">${esc(tp('admin.hold.hint'))}</p>` : '';
    const running = !!curbsOf(prof)[kind];
    const enter = formShown !== kind;
    formShown = kind;
    return `<form class="md-form${enter ? ' md-in' : ''}" data-kind="${kind}" aria-label="${esc(tp(`admin.menu.${kind}`))}" novalidate>` +
      `<p class="md-what"><b>${esc(tp(`admin.menu.${kind}`))}</b>${esc(tp(`admin.what.${kind}`, { name: ctx.name }))}${running ? ` ${esc(tp('admin.replaces'))}` : ''}</p>` +
      '<div class="md-fields">' +
      `<div class="md-row"><span class="md-lab">${esc(tp('admin.duration'))}</span>${seg('dur', [['1h', tp('admin.dur.1h')], ['24h', tp('admin.dur.24h')], ['7d', tp('admin.dur.7d')]], dur, tp('admin.duration'), hv ? 'md-heavy' : '')}</div>` +
      (kind === 'slow' ? `<div class="md-row"><span class="md-lab">${esc(tp('admin.cooldown'))}</span>${seg('cool', COOLS.map((n) => [n, tp('admin.cool.n', { n })]), cool, tp('admin.cooldown'))}</div>` : '') +
      (needs
        ? `<div class="md-row md-rt"><label class="md-lab" for="md-reason">${esc(tp('admin.reason'))}</label><div class="md-reason">` +
          `<div class="md-chips" role="group" aria-label="${esc(tp('admin.reason.chips'))}">${REASONS.map(([, key]) => `<button type="button" class="md-chip" data-md="chip">${esc(tp(key))}</button>`).join('')}</div>` +
          `<div class="md-inw"><input id="md-reason" class="md-inp" type="text" maxlength="300" autocomplete="off" value="${esc(reason)}" aria-describedby="md-reason-h" data-fk="reason"><span class="md-cnt" aria-hidden="true">${reason.length}/300</span></div>` +
          `<p class="md-hint${ok ? '' : ' md-need'}" id="md-reason-h">${esc(tp(ok ? 'admin.reason.hint' : 'admin.reason.need', { name: ctx.name }))}</p></div></div>`
        : '') +
      '</div><div class="md-side">' +
      `<div><p class="md-pl">${esc(tp('admin.preview', { name: ctx.name }))}</p><div class="md-prev"><span class="md-bell">${I.bell}</span><div><b>${esc(nt)}</b><p>${nb}</p></div></div></div>` +
      `<div class="md-end">${tip}${asking ? '' : `<button type="button" class="md-btn" data-md="cancel" data-fk="cancel">${esc(tp('admin.cancel'))}</button>`}${goBtn}</div>` +
      '</div></form>';
  }

  const whatOf = (j) => `${tp(`admin.dur.${j.dur}`)} ${lc(kindName(j.kind))}`;

  function consoleHTML(prof, id, ctx) {
    cur = { prof, id, ctx };
    const enter = entering;
    entering = false;
    const name = ctx.name;
    const head = `<header class="md-head">${plate('lg')}<h2>${esc(tp('admin.mode'))} <span>· ${esc(name)}</span><i>${esc(ctx.tag || '')}</i></h2><p class="md-only">${I.eye}<span>${esc(tp('admin.only'))}</span></p></header>`;
    const region = esc(tp('admin.region', { name }));
    const av = prof?.adminView;
    if (!prof) {
      return `<section class="md${enter ? ' md-in' : ''}" aria-label="${region}" aria-busy="true">${head}<div class="md-top"><div class="md-l"><div class="md-now">${[0, 1, 2].map(() => `<div>${skel('3.5rem', '.625rem')}${skel('5.5rem', '1.125rem')}</div>`).join('')}</div>` +
        `<div><h3 class="md-h">${esc(tp('admin.now'))}</h3>${skel('62%', '.875rem')}</div></div><aside class="md-r"><h3 class="md-h">${esc(tp('admin.log'))}</h3>${skel('88%', '.875rem')}${skel('70%', '.875rem')}</aside></div>` +
        `<div class="md-do"><h3 class="md-h">${esc(tp('admin.act'))}</h3><div class="md-acts"><div class="md-grp"><span class="md-gl">${esc(tp('admin.group.protect'))}</span><div class="md-tiles">${skel('14.5rem', '3.25rem')}</div></div><div class="md-grp"><span class="md-gl">${esc(tp('admin.group.curb'))}</span><div class="md-tiles">${skel('14.5rem', '3.25rem')}${skel('14.5rem', '3.25rem')}</div></div></div></div></section>`;
    }
    if (!av) return `<section class="md${enter ? ' md-in' : ''}" aria-label="${region}">${head}<p class="md-locked" style="padding:0 1.25rem 1.125rem">${esc(tp('admin.noView'))}</p></section>`;
    const other = prof.admin === true || av.admin === true;
    const off = !online();
    // One request at a time (any person's: one sent just before leaving can still be on its way).
    const busy = sending || other || off;
    const cur_ = curbsOf(prof);
    const active = KINDS.filter((k) => cur_[k]);
    const r = av.rockets7d || {};
    const pres = av.presence || prof.presence || 'offline';
    const presLabel = Social()?.PRESENCE?.[pres]?.label || pres;
    const tile = (k) => `<button type="button" class="md-tile" data-kind="${k}" data-md="act" data-fk="tile-${k}" aria-expanded="${ui.act === k}"${busy ? ' disabled' : ''}><span class="md-ic">${I[k]}</span><b>${esc(tp(`admin.menu.${k}`))}</b><span>${esc(tp(cur_[k] ? 'admin.has' : `admin.menu.${k}.sub`))}</span></button>`;
    // Their own admin shield (adminView.adminShield) shows as running, with no way to lift it from here.
    const theirShield = other && av.adminShield
      ? (() => {
        const l = (av.log || []).find((x) => x.action === 'admin_shield' && x.detail?.on);
        return `<ul class="md-curbs"><li class="md-curb" data-kind="shield"><span class="md-ic">${I.shield}</span><h4>${esc(tp('admin.shield.theirs'))}</h4><p>${esc(tp('admin.shield.self'))}${l ? ` · ${esc(whenText(l.at))}` : ''}</p></li></ul>`;
      })()
      : '';
    const now = other ? theirShield || `<p class="md-none">${esc(tp('admin.noCurbs'))}</p>`
      : active.length ? `<ul class="md-curbs">${active.map((k) => curbRow(prof, k, sending || off)).join('')}</ul>` : `<p class="md-none">${esc(tp('admin.noCurbs'))}</p>`;
    const logs = (av.log || []).slice(0, 5);
    const logHTML = logs.length ? `<ol class="md-log">${logs.map(logLine).join('')}</ol>` : `<p class="md-none">${esc(tp('admin.log.none'))}</p>`;
    let below = '';
    if (other) below = `<p class="md-locked">${esc(tp('admin.isAdmin', { name }))}</p>`;
    else if (ui.act) below = formHTML(prof, ctx);
    if (!below.startsWith('<form')) formShown = null;
    const html = `<section class="md${enter ? ' md-in' : ''}" aria-label="${region}">${head}` +
      '<div class="md-top"><div class="md-l"><div class="md-now">' +
      `<div><label>${esc(tp('admin.status'))}</label><b>${Social()?.dot?.(pres) || ''}${esc(presLabel)}</b>${pres === 'invisible' ? `<em>${esc(tp('admin.invisible.note'))}</em>` : ''}</div>` +
      `<div><label>${esc(tp('admin.last7'))}</label><b>${Number(r.fired) || 0}<small>${esc(tp('admin.fired'))}</small></b></div>` +
      `<div><label>${esc(tp('admin.last7'))}</label><b>${Number(r.taken) || 0}<small>${esc(tp('admin.taken'))}</small></b></div></div>` +
      `<div><h3 class="md-h">${esc(tp('admin.now'))}</h3>${now}</div></div>` +
      `<aside class="md-r"><h3 class="md-h">${esc(tp('admin.log'))}</h3>${logHTML}</aside></div>` +
      `<div class="md-do"><h3 class="md-h">${esc(tp('admin.act'))}</h3><div class="md-acts">` +
      `<div class="md-grp"><span class="md-gl">${esc(tp('admin.group.protect'))}</span><div class="md-tiles">${tile('shield')}</div></div>` +
      `<div class="md-grp"><span class="md-gl">${esc(tp('admin.group.curb'))}</span><div class="md-tiles">${tile('slow')}${tile('ban')}</div></div></div>${below}</div>` +
      `<p class="md-foot">${off ? `${I.warn}${esc(tp('admin.foot.offline'))}` : esc(tp('admin.foot'))}</p><span id="md-live" class="md-sr" aria-live="polite"></span></section>`;
    return html;
  }

  // Draws the console again in place (the mode's own changes), keeping focus and what is being typed.
  // Unchanged, it is left alone: the profile repaints on every friend's presence change, and a console replaced under
  // the pointer would drop a hold in progress, a hover or a text selection.
  function swap(el, html) {
    const a = document.activeElement;
    const fk = a?.dataset?.fk;
    const caret = a?.id === 'md-reason' ? [a.selectionStart, a.selectionEnd] : null;
    let next = el;
    if (!el || el.__h !== html) {
      const tmp = document.createElement('template');
      tmp.innerHTML = html;
      next = tmp.content.firstElementChild;
      if (!next) return el;
      next.__h = html;
      if (el) el.replaceWith(next);
      if (fresh) setTimeout(() => { fresh = null; }, 1500);
    }
    const to = focusNext || (next !== el ? fk : null);
    focusNext = null;
    if (to) {
      const n = $(`#profile-view [data-fk="${to}"]`);
      if (n && n !== document.activeElement) {
        n.focus({ preventScroll: true });
        if (caret && n.id === 'md-reason') n.setSelectionRange(caret[0], caret[1]);
      }
    }
    return next;
  }
  function repaint() {
    const el = $('#profile-view .md');
    if (!el || !cur) return;
    swap(el, consoleHTML(cur.prof, cur.id, cur.ctx));
  }
  // profile.js draws a new answer: replace the console in place, keeping an open form and its typed reason.
  function paint(grid, prof, id, ctx) {
    const el = grid.querySelector(':scope > .md');
    const next = consoleHTML(prof, id, ctx);
    if (!el) {
      grid.insertAdjacentHTML('afterbegin', next);
      if (grid.firstElementChild) grid.firstElementChild.__h = next;
      return;
    }
    swap(el, next);
  }
  const live = (m) => { const r = $('#md-live'); if (r) r.textContent = m; };

  // ---------- sending ----------
  // The request goes at once, once. While it is on its way nothing else can be sent (leaving the profile does not stop it:
  // the answer is then told in a toast).
  async function send(j) {
    if (sending) return;
    sending = true;
    repaint();
    const social = Social();
    let r;
    try {
      r = j.lift ? await social.adminLift(j.id, j.kind) : await social.adminCurb(j.id, j.body);
    } catch {
      r = { error: 'offline' };
    }
    sending = false;
    // Their console is still the one on screen (else it was left, and the answer is told in a toast).
    const here = isOn && cur?.id === j.id && window.Profile?.currentId?.() === j.id && !!$('#profile-view.on');
    if (r?.error) {
      const why = window.Profile.errText(r.error);
      say(j.lift ? why : tp('admin.failed', { what: whatOf(j), why }));
      return repaint();
    }
    const prof = cur?.prof;
    if (j.lift) {
      if (here && prof?.adminView?.curbs) delete prof.adminView.curbs[j.kind];
      fresh = 'log';
      say(tp('admin.lifted', { what: kindName(j.kind) }));
    } else {
      if (here && prof?.adminView) {
        const now = Date.now(), b = j.body;
        prof.adminView.curbs = { ...(prof.adminView.curbs || {}), [b.kind]: { kind: b.kind, endsAt: now + b.minutes * 60000, createdAt: now, reason: b.reason || null, cooldownMin: b.cooldownMin || null, adminId: null } };
      }
      // Given: the form closes (it would offer the same thing again).
      if (here) ui = blank();
      fresh = j.kind;
      say(tp('admin.done', { what: tp(`admin.done.${j.kind}`), dur: tp(`admin.dur.${j.dur}`) }));
    }
    if (here && prof?.adminView) {
      const b = j.body || {};
      prof.adminView.log = [{ at: new Date().toISOString(), fresh: true, action: j.lift ? 'attack_lift' : `attack_${j.kind}`, note: b.reason || null, detail: j.lift ? { kind: j.kind } : { minutes: b.minutes, cooldownMin: b.cooldownMin }, by: { name: Social()?.state()?.me?.name || '' } }, ...(prof.adminView.log || [])];
    }
    // The form's button is gone now: the focus goes back to its tile.
    focusNext = here && !j.lift ? `tile-${j.kind}` : null;
    if (!here) fresh = null;
    // Whatever console is on screen: the tiles greyed out for this request are free again.
    repaint();
    window.Profile?.refresh?.(j.id);
    if (here) setTimeout(() => live(j.lift ? tp('admin.lifted', { what: kindName(j.kind) }) : tp('admin.done', { what: tp(`admin.done.${j.kind}`), dur: tp(`admin.dur.${j.dur}`) })), 50);
  }

  function commit() {
    const kind = ui.act;
    if (!kind || sending) return;
    if (kind !== 'shield' && !ui.reason.trim()) return $('#md-reason')?.focus();
    const body = { kind, minutes: MINUTES[ui.dur] };
    if (kind === 'slow') body.cooldownMin = Number(ui.cool);
    if (kind !== 'shield') body.reason = ui.reason.trim();
    touch();
    ui.kb = false;
    send({ id: cur.id, kind, dur: ui.dur, body });
  }

  // ---------- pressing and holding (the heavy tier) ----------
  function holdStart(btn) {
    if (press) return;
    const t0 = performance.now();
    btn.classList.add('md-press');
    const step = (now) => {
      if (!press) return;
      const f = Math.min(1, (now - t0) / HOLD_MS);
      btn.style.setProperty('--p', f.toFixed(3));
      if (f >= 1) return holdEnd(true);
      press.raf = requestAnimationFrame(step);
    };
    press = { btn, raf: requestAnimationFrame(step) };
  }
  function holdEnd(done) {
    if (!press) return;
    cancelAnimationFrame(press.raf);
    const { btn } = press;
    press = null;
    if (done) {
      justHeld = true;
      setTimeout(() => { justHeld = false; }, 400);
      return commit();
    }
    btn.classList.remove('md-press');
    btn.style.setProperty('--p', 0);
  }

  // ---------- events ----------
  const inConsole = (el) => !!el?.closest?.('#profile-view');
  document.addEventListener('click', (e) => {
    const b = e.target.closest?.('[data-md]');
    if (!b || !inConsole(b) || b.disabled) return;
    const a = b.dataset.md;
    if (a === 'mode') { e.preventDefault(); if (isOn) turnOff(false); else turnOn(); return; }
    if (a === 'own') {
      e.preventDefault();
      b.disabled = true;
      return Promise.resolve(Social().setAdminShield(!Social().state()?.me?.adminShield)).then((r) => {
        if (r?.error) say(window.Profile.errText(r.error));
        window.Profile.repaint();
        $('#profile-view [data-fk="own"]')?.focus({ preventScroll: true });
      });
    }
    if (!isOn || !cur) return;
    touch();
    if (a === 'act') {
      const k = b.dataset.kind;
      if (ui.act === k) ui = blank();
      else ui = { ...blank(), act: k, dur: DEF[k] };
      focusNext = `tile-${k}`;
      return repaint();
    }
    // The focus goes with the pick (the arrow keys click the next option: it must not stay on the old one).
    if (a === 'set') { ui[b.dataset.k] = b.dataset.v; ui.kb = false; focusNext = b.dataset.fk; return repaint(); }
    if (a === 'cancel') { focusNext = `tile-${ui.act}`; ui = blank(); return repaint(); }
    if (a === 'chip') { ui.reason = b.textContent.trim(); repaint(); return $('#md-reason')?.focus(); }
    if (a === 'commit') { e.preventDefault(); return commit(); }
    if (a === 'kb-no') { ui.kb = false; focusNext = 'go'; return repaint(); }
    if (a === 'hold') {
      // Pressed without a pointer (VoiceOver, a switch control): ask once, like the keyboard. A mouse click never gives.
      if (!e.detail) { ui.kb = true; focusNext = 'kb-no'; return repaint(); }
      if (!justHeld) say(tp('admin.hold.short'));
      return;
    }
    if (a === 'lift') {
      ui = blank();
      return send({ id: cur.id, kind: b.dataset.kind, lift: true });
    }
  });
  document.addEventListener('submit', (e) => {
    if (!e.target.closest?.('.md-form')) return;
    e.preventDefault();
    if (!ui.act) return;
    touch();
    if (ui.act !== 'shield' && !ui.reason.trim()) return $('#md-reason')?.focus();
    // Enter in the field: the heavy tier asks once (no holding on a keyboard); the others give.
    if (heavy(ui.act, ui.dur)) { ui.kb = true; focusNext = 'kb-no'; return repaint(); }
    commit();
  });
  document.addEventListener('input', (e) => {
    if (e.target.id !== 'md-reason' || !ui.act) return;
    const was = !!ui.reason.trim();
    ui.reason = e.target.value;
    touch();
    // The button and the hint change only when the reason starts or stops being there; else just the count and the preview.
    if (was !== !!ui.reason.trim()) return repaint();
    const c = $('#profile-view .md-cnt');
    if (c) c.textContent = `${ui.reason.length}/300`;
    const m = $('#profile-view .md-prev mark');
    if (m) { m.textContent = ui.reason.trim(); m.classList.remove('md-gap'); }
  });
  document.addEventListener('pointerdown', (e) => {
    const h = e.target.closest?.('[data-md="hold"]');
    if (h && e.button === 0) { h.setPointerCapture?.(e.pointerId); touch(); holdStart(h); }
  });
  for (const ev of ['pointerup', 'pointercancel']) document.addEventListener(ev, () => holdEnd(false), true);
  // Sliding off the button lets go too.
  document.addEventListener('pointermove', (e) => {
    if (!press) return;
    const r = press.btn.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) holdEnd(false);
  }, true);
  document.addEventListener('keydown', (e) => {
    // The keyboard never has to hold: Enter or Space on the button asks once, with the cancel focused.
    const h = e.target.closest?.('[data-md="hold"]');
    if (h && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      ui.kb = true;
      focusNext = 'kb-no';
      return repaint();
    }
    const r = e.target.closest?.('.md [role="radio"]');
    if (r && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
      const all = [...r.parentNode.querySelectorAll('[role="radio"]')];
      const n = all[(all.indexOf(r) + (e.key === 'ArrowRight' ? 1 : all.length - 1)) % all.length];
      e.preventDefault();
      n.click();
    }
  });
  window.addEventListener('online', () => { if (isOn) repaint(); });
  window.addEventListener('offline', () => { if (isOn) repaint(); });

  return {
    on: () => isOn && isAdminNow(),
    switchHTML, ownShieldHTML, consoleHTML, paint, leave,
    // Esc closes an open form first, then the profile: true when it did.
    escape() {
      if (!isOn || !ui.act) return false;
      focusNext = `tile-${ui.act}`;
      ui = blank();
      repaint();
      return true;
    },
    // Whether the person's invisible status shows as it is (the console, the friends list while the mode is on) or as offline.
    seen: (p) => (p === 'invisible' && !isOn ? 'offline' : p),
  };
})();

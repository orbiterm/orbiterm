'use strict';

// Comments on a profile ("profil imzalama", araştırma/profil-imza/sozlesme.md): Steam's profile comments. The newest six under
// the profile in real pages of six (< 1 2 3 … last >), "View all" for a list of fifty a page, a box to write in (x/1000, emoji), "Delete" on yours and on any on your own
// profile (no question, as Steam), "Hide and report" on the others. Written to the API's contract:
//   GET    v1/social/profile/<id>/comments?page=<1..>&limit=<1..50> → { comments, more, total, setting, canPost, why?, hidden,
//          visible? (yours), needHours?, activeSeconds? }   (hidden: the owner shows the comments to nobody)
//   POST   v1/social/profile/<id>/comments { body, uuid } → 201 { comment }   (errors: empty, too_long, comments_off, friends_only,
//          blocked, links_need_account, comments_banned {until}, min_hours {needHours, activeSeconds}, too_frequent {retryAfter},
//          duplicate, not_found)
//   DELETE v1/social/profile/<id>/comments/<cid>        POST …/<cid>/report { reason }
//   GET v1/social/blocks, POST/DELETE v1/social/blocks/<id>     (Block: they can't comment on you, message you or ask you to be friends)
// and four synced settings (`GET/PUT v1/settings`): profile.comments (who can write: everyone | friends | off),
// profile.commentsVisible (who can see them: everyone | nobody), notify.profileComments, content.filterProfanity. The text is stored raw. It is drawn here: BBCode with strict escaping (only the tags in render()),
// http(s) links made clickable and a warning before one leaves the app, and the bad-word mask (profanity.js).
// Same on Mac and Windows: only the shared Social bridge (`Social.call`); the app's navigation policy opens a link in the browser.
window.Comments = (() => {
  const MAX = 1000;
  const HEAD = 6;
  const PAGE = 50;
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const say = (m) => (typeof window.toast === 'function' ? window.toast(m) : null);
  const call = (method, path, body) => (window.Social?.call ? window.Social.call(method, path, body) : Promise.resolve({ error: 'offline' }));
  const reduced = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  const tagText = (n) => (n ? `#${String(n).padStart(4, '0')}` : '');
  const selfId = () => window.Social?.state?.()?.me?.id || null;

  const ICON = {
    smile: '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.2"/><path d="M5.3 9.6c.7 1 1.6 1.5 2.7 1.5s2-.5 2.7-1.5"/><path d="M5.9 6.1h.01M10.1 6.1h.01"/></svg>',
    trash: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.8 4.2h10.4M6.2 4.2V2.8h3.6v1.4M4 4.2l.6 8.4c0 .5.4.9.9.9h5c.5 0 .9-.4.9-.9l.6-8.4M6.6 6.8v4M9.4 6.8v4"/></svg>',
    flag: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.6 14V2.4M3.6 3h8.1l-1.7 2.9 1.7 2.9H3.6"/></svg>',
    bubble: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/></svg>',
  };

  // ---------- the text: BBCode, strictly ----------
  // Only these tags, nothing else is ever made into markup: [b] [u] [i] [strike] [spoiler] [noparse] [hr] [url] [url=…] [h1] [h2] [h3].
  // Everything else is escaped text. No pictures. A link is http or https only, without user:password@.
  const TAG_RE = /\[(\/?)(b|u|i|strike|spoiler|noparse|hr|url|h1|h2|h3)(?:=("[^"\]\r\n]*"|[^\]\r\n]*))?\]/gi;
  const URL_RE = /https?:\/\/[^\s<>[\]"]+/gi;

  /** The address made safe (a full http/https one, as the browser reads it), or null. */
  function safeUrl(s) {
    s = String(s ?? '').trim().replace(/^"(.*)"$/, '$1').trim();
    // No whitespace or control character inside: the URL parser drops tabs and line breaks, so "[url]https://\nother.site[/url]"
    // would become a link to a site the API's link check (comments.ts linksIn) never saw.
    if (!/^https?:\/\//i.test(s) || /[\s\u0000-\u001f\u007f-\u009f]/.test(s) || s.length > 2000) return null;
    try {
      const u = new URL(s);
      if ((u.protocol !== 'http:' && u.protocol !== 'https:') || u.username || u.password || !u.hostname) return null;
      return u.href;
    } catch {
      return null;
    }
  }
  const anchor = (href, inner) =>
    `<a class="cm-link" href="${esc(href)}" data-cm-url="${esc(href)}" target="_blank" rel="noopener noreferrer nofollow ugc">${inner}</a>`;

  // Plain text: bad words masked, escaped, line breaks kept; and (`link`) addresses typed in the text made clickable.
  function text(raw, link, filter) {
    const plain = (s) => esc(filter && window.Profanity ? window.Profanity.mask(s) : s).replace(/\r?\n/g, '<br>');
    if (!link) return plain(raw);
    let out = '';
    let last = 0;
    let m;
    URL_RE.lastIndex = 0;
    while ((m = URL_RE.exec(raw))) {
      let url = m[0];
      // The sentence's own punctuation after an address isn't part of it ("see https://x.com/a.", "(https://x.com)").
      while (/[.,;:!?)']$/.test(url)) {
        if (url.endsWith(')') && (url.match(/\(/g) || []).length >= (url.match(/\)/g) || []).length) break;
        url = url.slice(0, -1);
      }
      const href = safeUrl(url);
      if (!href) continue;
      out += plain(raw.slice(last, m.index)) + anchor(href, esc(url));
      last = m.index + url.length;
      URL_RE.lastIndex = last;
    }
    return out + plain(raw.slice(last));
  }

  /** The comment as safe HTML (every character of `raw` is escaped; only the tags above become markup). */
  function render(raw, filter) {
    raw = String(raw ?? '');
    const frames = [{ tag: 'root', html: '' }];
    const cur = () => frames[frames.length - 1];
    const inUrl = () => frames.some((f) => f.tag === 'url');
    const put = (s) => {
      if (s) cur().html += text(s, !inUrl(), filter);
    };
    const close = () => {
      const f = frames.pop();
      let h = f.html;
      switch (f.tag) {
        case 'b': h = `<b>${h}</b>`; break;
        case 'u': h = `<u>${h}</u>`; break;
        case 'i': h = `<i>${h}</i>`; break;
        case 'strike': h = `<s>${h}</s>`; break;
        case 'h1': case 'h2': case 'h3': h = `<span class="cm-h cm-${f.tag}">${h}</span>`; break;
        case 'spoiler': h = `<span class="cm-spoiler" role="button" tabindex="0" aria-pressed="false" title="${esc(t('comments.spoiler'))}"><span class="cm-sp-in">${h}</span></span>`; break;
        case 'url': h = anchor(f.href, h); break;
      }
      cur().html += h;
    };
    // Only A-Z: toLowerCase() makes some letters longer (İ), and every index after one would be off.
    const low = raw.replace(/[A-Z]/g, (c) => c.toLowerCase());
    let pos = 0;
    let m;
    TAG_RE.lastIndex = 0;
    while ((m = TAG_RE.exec(raw))) {
      put(raw.slice(pos, m.index));
      pos = TAG_RE.lastIndex;
      const closing = !!m[1];
      const tag = m[2].toLowerCase();
      const attr = m[3];
      if (closing) {
        let i = frames.length - 1;
        while (i > 0 && frames[i].tag !== tag) i--;
        if (i === 0) {
          put(m[0]); // nothing open to close: the text as typed
          continue;
        }
        while (frames.length > i + 1) close(); // [b]a[i]b[/b]: the inner one ends first
        close();
        continue;
      }
      if (tag === 'hr') {
        if (attr == null) cur().html += '<hr class="cm-hr">';
        else put(m[0]);
        continue;
      }
      if (tag === 'noparse') {
        const end = low.indexOf('[/noparse]', pos);
        const stop = end < 0 ? raw.length : end;
        cur().html += `<span class="cm-np">${text(raw.slice(pos, stop), !inUrl(), filter)}</span>`;
        pos = end < 0 ? raw.length : end + 10;
        TAG_RE.lastIndex = pos;
        continue;
      }
      if (tag === 'url') {
        if (inUrl()) {
          put(m[0]);
          continue;
        }
        if (attr != null) {
          const href = safeUrl(attr);
          if (!href) put(m[0]);
          else frames.push({ tag: 'url', href, html: '' });
          continue;
        }
        const end = low.indexOf('[/url]', pos);
        const href = end < 0 ? null : safeUrl(raw.slice(pos, end));
        if (!href) {
          put(m[0]);
          continue;
        }
        cur().html += anchor(href, esc(raw.slice(pos, end).trim()));
        pos = end + 6;
        TAG_RE.lastIndex = pos;
        continue;
      }
      if (attr != null) put(m[0]); // [b=…] isn't a thing
      else frames.push({ tag, html: '' });
    }
    put(raw.slice(pos));
    while (frames.length > 1) close();
    return frames[0].html;
  }

  // ---------- leaving the app: Steam's link filter ----------
  let leaveOff = null;
  function closeLeave() {
    document.querySelector('.cm-scrim')?.remove();
    if (leaveOff) leaveOff();
    leaveOff = null;
  }
  function leave(url) {
    closeLeave();
    const wrap = document.createElement('div');
    wrap.className = 'cm-scrim';
    wrap.innerHTML =
      '<div class="mn-ask cm-leave" role="alertdialog" aria-modal="true" aria-labelledby="cm-lv-t" aria-describedby="cm-lv-p">' +
      `<b id="cm-lv-t">${esc(t('comments.leave.title'))}</b>` +
      `<p id="cm-lv-p">${esc(t('comments.leave.body'))}</p>` +
      `<code class="cm-lv-url">${esc(url)}</code>` +
      `<div class="mn-ask-btns"><button type="button" class="mn-btn" data-cm-x>${esc(t('comments.leave.cancel'))}</button>` +
      `<a class="mn-btn go" data-cm-go href="${esc(url)}" target="_blank" rel="noopener noreferrer nofollow ugc">${esc(t('comments.leave.go'))}</a></div></div>`;
    wrap.addEventListener('click', (e) => {
      if (e.target === wrap || e.target.closest('[data-cm-x]')) closeLeave();
      else if (e.target.closest('[data-cm-go]')) setTimeout(closeLeave, 0); // the browser takes the click, then the box goes
    });
    const onKey = (e) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      closeLeave();
    };
    document.addEventListener('keydown', onKey, true);
    leaveOff = () => document.removeEventListener('keydown', onKey, true);
    document.body.appendChild(wrap);
    wrap.querySelector('[data-cm-x]').focus();
  }

  // ---------- deleting: ask first (the same scrim as the link filter; Esc and Cancel close it, Cancel has the focus) ----------
  let askOff = null;
  function closeAsk() {
    document.querySelector('.cm-scrim.cm-del')?.remove();
    if (askOff) askOff();
    askOff = null;
  }
  /** Resolves true when "Delete" is pressed, false for Cancel, Esc or a click outside. */
  function confirmDelete() {
    closeAsk();
    return new Promise((resolve) => {
      const wrap = document.createElement('div');
      wrap.className = 'cm-scrim cm-del';
      wrap.style.zIndex = '96';
      wrap.innerHTML =
        '<div class="mn-ask cm-ask" role="alertdialog" aria-modal="true" aria-labelledby="cm-del-t">' +
        `<b id="cm-del-t">${esc(t('comments.delete.ask'))}</b>` +
        `<div class="mn-ask-btns"><button type="button" class="mn-btn" data-cm-no>${esc(t('comments.delete.cancel'))}</button>` +
        `<button type="button" class="mn-btn danger" data-cm-yes>${esc(t('comments.delete.yes'))}</button></div></div>`;
      const done = (v) => {
        closeAsk();
        resolve(v);
      };
      wrap.addEventListener('click', (e) => {
        if (e.target === wrap || e.target.closest('[data-cm-no]')) done(false);
        else if (e.target.closest('[data-cm-yes]')) done(true);
      });
      const onKey = (e) => {
        if (e.key !== 'Escape') return;
        e.preventDefault();
        e.stopPropagation();
        done(false);
      };
      document.addEventListener('keydown', onKey, true);
      askOff = () => document.removeEventListener('keydown', onKey, true);
      document.body.appendChild(wrap);
      wrap.querySelector('[data-cm-no]').focus();
    });
  }

  // Every link and spoiler in a comment, wherever it's drawn.
  document.addEventListener('click', (e) => {
    if (e.target.closest?.('[data-cm-setting]')) {
      e.preventDefault();
      window.Cloud?.openSettings?.('privacy');
      setTimeout(() => (document.querySelector('.hk-sw.cm-visible') || document.querySelector('.st-cmt-who'))?.closest('.hk-row')?.scrollIntoView?.({ block: 'center' }), 60);
      return;
    }
    const sp = e.target.closest?.('.cm-spoiler');
    if (sp && !sp.classList.contains('on')) {
      e.preventDefault();
      sp.classList.add('on');
      sp.setAttribute('aria-pressed', 'true');
      return;
    }
    const a = e.target.closest?.('a[data-cm-url]');
    if (a) {
      e.preventDefault();
      leave(a.dataset.cmUrl);
    }
  });
  document.addEventListener('keydown', (e) => {
    if ((e.key === 'Enter' || e.key === ' ') && e.target.classList?.contains('cm-spoiler') && !e.target.classList.contains('on')) {
      e.preventDefault();
      e.target.classList.add('on');
      e.target.setAttribute('aria-pressed', 'true');
    }
  });

  // ---------- the four settings ----------
  // who: who can write · visible: whether anyone but you sees the comments (off: nobody else writes either).
  const prefs = { who: 'everyone', visible: true, notify: true, filter: true, loaded: false };
  let prefsP = null;
  const WHO = ['everyone', 'friends', 'off'];
  function applySet(set) {
    if (!set || typeof set !== 'object') return;
    if (WHO.includes(set['profile.comments'])) prefs.who = set['profile.comments'];
    if ('profile.commentsVisible' in set) prefs.visible = set['profile.commentsVisible'] !== 'nobody';
    if ('notify.profileComments' in set) prefs.notify = set['notify.profileComments'] !== false;
    if ('content.filterProfanity' in set) prefs.filter = set['content.filterProfanity'] !== false;
  }
  function loadPrefs(force) {
    if (prefsP && !force) return prefsP;
    prefsP = call('GET', 'v1/settings').then((r) => {
      if (r && !r.error && r.settings) {
        applySet(r.settings);
        prefs.loaded = true;
        paintAll();
        paintSettings();
      } else prefsP = null;
      return prefs;
    });
    return prefsP;
  }
  const KEYS = { who: 'profile.comments', visible: 'profile.commentsVisible', notify: 'notify.profileComments', filter: 'content.filterProfanity' };
  async function setPref(name, value) {
    const prev = prefs[name];
    if (prev === value) return;
    prefs[name] = value;
    paintSettings();
    paintAll();
    const r = await call('PUT', 'v1/settings', { set: { [KEYS[name]]: name === 'visible' ? (value ? 'everyone' : 'nobody') : value } });
    if (!r || r.error) {
      if (prefs[name] === value) prefs[name] = prev;
      paintSettings();
      paintAll();
      say(t('settings.toast.cmtFailed'));
    } else if (name === 'who' || name === 'visible') {
      // The profile's own answer (canPost, why) follows the new setting.
      const id = selfId();
      if (id && S.has(id)) fetchHead(id);
    } else if (name === 'filter') {
      // The notifications' words come masked, or not, by this switch (the API): asked again.
      window.Social?.loadNotes?.();
    }
  }

  // ---------- blocking ----------
  let blocks = null; // [{ id, name, tag, avatar, at }]
  let blocksP = null;
  function loadBlocks(force) {
    if (blocksP && !force) return blocksP;
    blocksP = call('GET', 'v1/social/blocks').then((r) => {
      if (r && !r.error && Array.isArray(r.blocks)) {
        blocks = r.blocks;
        paintSettings();
      } else blocksP = null;
      return blocks;
    });
    return blocksP;
  }
  const isBlocked = (id) => !!(blocks && blocks.some((b) => b.id === id));
  /** Blocks (`on`) or unblocks `person` ({ id, name, tag, avatar }). Resolves true when it went through. */
  async function setBlocked(person, on) {
    if (!person || !person.id) return false;
    const r = await call(on ? 'POST' : 'DELETE', `v1/social/blocks/${encodeURIComponent(person.id)}`, on ? {} : undefined);
    if (!r || r.error) {
      say(t('comments.toast.blockFailed'));
      return false;
    }
    const rest = (blocks || []).filter((b) => b.id !== person.id);
    blocks = on ? [{ id: person.id, name: person.name, tag: person.tag, avatar: person.avatar || null, at: new Date().toISOString() }, ...rest] : rest;
    paintSettings();
    say(t(on ? 'comments.toast.blocked' : 'comments.toast.unblocked', { name: person.name || '' }));
    return true;
  }

  // ---------- a profile's comments ----------
  const S = new Map(); // profile id -> its state
  const mounts = new Set();
  let reveal = false;
  const state = (id) => {
    let st = S.get(id);
    if (!st) {
      st = { id, list: [], total: 0, more: false, setting: null, canPost: false, why: null, status: 'none', at: 0, page: 1, all: { open: false, page: 1, list: [], total: 0, fetching: false, err: false }, draft: '', uuid: null, busy: false, fetching: false, err: '', hidden: null, needHours: 0, activeSeconds: 0 };
      S.set(id, st);
    }
    return st;
  };
  const num = (n) => (window.I18N ? I18N.fmtNumber(Number(n || 0)) : String(n));
  // Steam's time: under a day it is relative and floored ("1 hour ago" until 2 hours are full), then "5 Dec @ 7:07am", and with
  // the year ("2 Jun, 2013 @ 12:21am") once it is from an earlier year. English keeps a 12-hour clock, the other languages 24.
  const two = (n) => String(n).padStart(2, '0');
  const lang = () => window.I18N?.lang || 'en';
  const loc = () => window.I18N?.locale || 'en';
  const month = (d, style) => { try { return new Intl.DateTimeFormat(loc(), { month: style }).format(d); } catch { return String(d.getMonth() + 1); } };
  const clock = (d, secs) => {
    const tail = `:${two(d.getMinutes())}${secs ? `:${two(d.getSeconds())}` : ''}`;
    if (lang() !== 'en') return `${two(d.getHours())}${tail}`;
    return `${d.getHours() % 12 || 12}${tail}${secs ? ' ' : ''}${d.getHours() < 12 ? 'am' : 'pm'}`;
  };
  const valid = (iso) => { const d = new Date(iso); return Number.isFinite(d.getTime()) ? d : null; };
  const ago = (iso) => {
    const d = valid(iso);
    if (!d) return '';
    const ms = Date.now() - d.getTime();
    if (ms < 60_000) return t('comments.ago.now');
    if (ms < 3_600_000) return t('comments.ago.min', { count: Math.floor(ms / 60_000) });
    if (ms < 86_400_000) return t('comments.ago.hour', { count: Math.floor(ms / 3_600_000) });
    const same = d.getFullYear() === new Date().getFullYear();
    const comma = lang() === 'en' ? ',' : '';
    return `${d.getDate()} ${month(d, 'short')}${same ? '' : `${comma} ${d.getFullYear()}`} @ ${clock(d, false)}`;
  };
  const fullDate = (iso) => {
    const d = valid(iso);
    if (!d) return '';
    let zone = '';
    try { zone = new Intl.DateTimeFormat(loc(), { timeZoneName: 'short' }).formatToParts(d).find((x) => x.type === 'timeZoneName')?.value || ''; } catch { /* no zone name */ }
    const comma = lang() === 'en' ? ',' : '';
    return `${d.getDate()} ${month(d, 'long')}${comma} ${d.getFullYear()} @ ${clock(d, true)}${zone ? ` ${zone}` : ''}`;
  };
  const pagesOf = (total, size) => Math.max(1, Math.ceil((total || 0) / size));
  // Steam's page controls: "<" 1 2 3 … last ">" (the current one, its neighbours, the first and the last).
  function pagerHTML(page, total, size, scope) {
    const n = pagesOf(total, size);
    if (n < 2) return '';
    const set = new Set([1, n, page - 1, page, page + 1]);
    if (page <= 3) { set.add(2); set.add(3); }
    if (page >= n - 2) { set.add(n - 1); set.add(n - 2); }
    const nums = [...set].filter((x) => x >= 1 && x <= n).sort((a, b) => a - b);
    const btn = (p, label, cls, aria, dis) => `<button type="button" class="cm-pg${cls}" data-cm="pg" data-scope="${scope}" data-p="${p}"${dis ? ' disabled' : ''}${aria ? ` aria-label="${esc(aria)}"` : ''}>${label}</button>`;
    let out = btn(page - 1, '&lt;', ' arrow', t('comments.page.prev'), page <= 1);
    let last = 0;
    for (const p of nums) {
      if (last && p - last > 1) out += '<span class="cm-pg-gap" aria-hidden="true">…</span>';
      out += p === page
        ? `<span class="cm-pg cur" aria-current="page">${esc(num(p))}</span>`
        : btn(p, esc(num(p)), '', t('comments.page.to', { n: num(p) }));
      last = p;
    }
    return `<nav class="cm-pager" aria-label="${esc(t('comments.page.nav'))}">${out}${btn(page + 1, '&gt;', ' arrow', t('comments.page.next'), page >= n)}</nav>`;
  }
  const hasId = (st, id) => st.list.some((c) => String(c.id) === String(id));

  function take(st, r) {
    st.list = Array.isArray(r.comments) ? r.comments : [];
    st.total = typeof r.total === 'number' ? r.total : st.list.length;
    st.setting = r.setting ?? st.setting;
    st.canPost = !!r.canPost;
    st.why = r.why || null;
    // The owner shows the comments to nobody (an API from before the setting says nothing: "off" hid them then).
    st.hidden = typeof r.hidden === 'boolean' ? r.hidden : null;
    st.needHours = Number(r.needHours) || 0;
    st.activeSeconds = Number(r.activeSeconds) || 0;
    st.status = 'ok';
  }

  const listUrl = (id, page, limit) => `v1/social/profile/${encodeURIComponent(id)}/comments?limit=${limit}&page=${page}`;
  // The page under the profile: six a page, newest first. A page that is gone (the last comment of it was deleted) steps back.
  async function fetchHead(id, page) {
    const st = state(id);
    if (st.fetching) return;
    if (page) st.page = page;
    st.fetching = true;
    let r = await call('GET', listUrl(id, st.page, HEAD));
    if (r && !r.error && st.page > 1 && !(r.comments || []).length) {
      st.page = Math.min(st.page - 1, pagesOf(r.total, HEAD));
      r = await call('GET', listUrl(id, st.page, HEAD));
    }
    st.fetching = false;
    st.at = Date.now();
    if (!r || r.error) {
      if (r && (r.error === 'not_found' || r.error === 'gone')) {
        st.status = 'gone';
        st.list = [];
      } else if (st.status !== 'ok') st.status = 'error';
    } else take(st, r);
    paintAll(id);
  }
  // "View all": a list of fifty a page in a sheet over the app.
  async function fetchAll(id, page) {
    const st = state(id);
    const a = st.all;
    if (page) a.page = page;
    a.fetching = true;
    a.err = false;
    paintAll(id);
    let r = await call('GET', listUrl(id, a.page, PAGE));
    if (r && !r.error && a.page > 1 && !(r.comments || []).length) {
      a.page = Math.min(a.page - 1, pagesOf(r.total, PAGE));
      r = await call('GET', listUrl(id, a.page, PAGE));
    }
    a.fetching = false;
    if (r && !r.error) {
      a.list = Array.isArray(r.comments) ? r.comments : [];
      a.total = typeof r.total === 'number' ? r.total : a.list.length;
    } else {
      a.err = true;
      say(t('comments.err.offline'));
    }
    paintAll(id);
  }
  const ensure = (id) => {
    const st = state(id);
    if (!st.fetching && Date.now() - st.at > 30_000) fetchHead(id);
  };

  function mount(host, targetKey, ctx) {
    if (!host || !window.Social) return;
    // Your own page before the friends snapshot has your id: nothing yet (the API takes ids only); the next draw mounts it.
    const id = targetKey === 'me' ? selfId() : targetKey;
    if (!id) return;
    for (const m of mounts) if (!m.host.isConnected) mounts.delete(m);
    let m = host.__cm;
    if (!m || m.id !== id) {
      if (m) mounts.delete(m);
      m = { host, id, ctx, key: '', listHTML: '', head: '' };
      host.__cm = m;
      mounts.add(m);
      host.innerHTML =
        `<section class="pv-cm" hidden aria-label="${esc(t('comments.title'))}"><h2></h2><button type="button" class="cm-viewall" data-cm="all" hidden></button><div class="cm-compose"></div><div class="cm-list" role="list"></div><div class="cm-foot"></div></section>`;
    }
    m.ctx = ctx;
    if (!prefs.loaded) loadPrefs();
    if (reveal && ctx.isSelf) state(id).at = 0;
    ensure(id);
    paint(m);
  }

  const paintAll = (id) => {
    for (const m of mounts) if (m.host.isConnected && (!id || m.id === id)) paint(m);
  };

  // Not enough active hours yet to write on other people's profiles (the API's rule, its number set on the server): how
  // many it takes, and how much you have.
  const minHoursText = (need, have) =>
    t('comments.why.minHours', { count: Number(need) || 0, n: num(need), have: window.Xp ? Xp.dur(Math.max(0, Number(have) || 0)) : `${Math.floor((Number(have) || 0) / 60)}m` });
  const whyText = (st, ctx) => {
    const name = ctx.name || '';
    switch (st.why) {
      case 'self_off': return t('comments.why.selfOff');
      case 'off': return t('comments.why.off', { name });
      case 'friends_only': return t('comments.why.friends', { name });
      case 'comments_banned': return t('comments.why.banned');
      case 'min_hours': return minHoursText(st.needHours, st.activeSeconds);
      default: return t('comments.why.blocked');
    }
  };

  function composeHTML() {
    return '<div class="cm-box">' +
      `<textarea class="cm-text" rows="2" spellcheck="true" placeholder="${esc(t('comments.placeholder'))}" aria-label="${esc(t('comments.placeholder'))}"></textarea>` +
      '<div class="cm-bar"><span class="cm-err" role="alert"></span><span class="cm-count" aria-hidden="true"></span>' +
      `<button type="button" class="cm-emoji-btn" aria-label="${esc(t('comments.emoji'))}" title="${esc(t('comments.emoji'))}" aria-expanded="false">${ICON.smile}</button>` +
      `<button type="button" class="cm-post bd-primary" disabled>${esc(t('comments.post'))}</button></div>` +
      '<div class="mb-emoji" hidden></div></div>';
  }

  function itemHTML(c, st) {
    const by = c.by || {};
    const name = by.name || '';
    const avatar = by.avatar
      ? `<img alt="" src="${esc(by.avatar)}" loading="lazy">`
      : `<span class="cm-mono" aria-hidden="true">${esc(name.trim().charAt(0).toUpperCase() || '?')}</span>`;
    const adm = by.admin === true && window.Social?.adminMark ? window.Social.adminMark({ admin: true }, 'row') : '';
    const acts =
      (c.canDelete ? `<button type="button" class="cm-act" data-cm="del" title="${esc(t('comments.deleteTip'))}" aria-label="${esc(t('comments.deleteTip'))}">${ICON.trash}<span>${esc(t('comments.delete'))}</span></button>` : '') +
      (c.canReport ? `<button type="button" class="cm-act" data-cm="flag" title="${esc(t('comments.flagTip'))}" aria-label="${esc(t('comments.flagTip'))}" aria-haspopup="menu">${ICON.flag}<span>${esc(t('comments.flag'))}</span></button>` : '');
    return `<article class="cm-c${c.pending ? ' pending' : ''}" role="listitem" data-id="${esc(c.id)}" aria-label="${esc(t('comments.by', { name }))}">` +
      `<button type="button" class="cm-av" data-cm="open" data-who="${esc(by.id || '')}" tabindex="-1" aria-hidden="true">${avatar}</button>` +
      '<div class="cm-main"><header>' +
      `<button type="button" class="cm-who" data-cm="open" data-who="${esc(by.id || '')}" aria-label="${esc(t('comments.open', { name }))}"><b>${esc(name)}</b><i>${esc(tagText(by.tag))}</i></button>${adm}` +
      `<time datetime="${esc(c.at)}" title="${esc(fullDate(c.at))}">${esc(ago(c.at))}</time>` +
      (c.pending ? `<span class="cm-pend" title="${esc(t('comments.pendingTip'))}">${esc(t('comments.pending'))}</span>` : '') +
      `<span class="cm-acts">${acts}</span></header>` +
      `<div class="cm-body">${render(c.body, prefs.filter)}</div></div></article>`;
  }

  function paint(m) {
    const st = state(m.id);
    const sec = m.host.querySelector('.pv-cm');
    if (!sec) return;
    const ctx = m.ctx || {};
    // Nothing to show: not drawn yet, a profile you can't see, or its owner shows the comments to nobody. (Closed to new
    // comments is not hidden: the old ones stay, with a line saying nobody can write.)
    const off = !ctx.isSelf && (st.hidden === null ? st.setting === 'off' || st.why === 'off' : st.hidden);
    const show = (st.status === 'ok' && !off) || st.status === 'error';
    sec.hidden = !show;
    if (!show) return;

    const h2 = sec.querySelector('h2');
    const head = `${esc(t('comments.title'))}${st.status === 'ok' && st.total ? `<span>${esc(num(st.total))}</span>` : ''}`;
    if (m.head !== head) h2.innerHTML = m.head = head;

    // The box, or why there is none. It is built again only when that changes, so what you are typing stays.
    const comp = sec.querySelector('.cm-compose');
    const selfOff = ctx.isSelf && st.status === 'ok' && (st.why === 'self_off' || (prefs.loaded && prefs.who === 'off'));
    // Yours, shown to nobody: said so, with the way to the setting (nobody would read what you write here).
    const selfHidden = ctx.isSelf && st.status === 'ok' && prefs.loaded && !prefs.visible;
    const key = st.status !== 'ok' ? 'none' : selfHidden ? 'selfhidden' : selfOff ? 'selfoff' : st.canPost ? 'form' : `why:${st.why || ''}:${st.why === 'min_hours' ? `${st.needHours}:${Math.floor(st.activeSeconds / 60)}` : ''}`;
    if (m.key !== key) {
      closeEmoji(m);
      m.key = key;
      if (key === 'form') {
        comp.innerHTML = composeHTML();
        const ta = comp.querySelector('.cm-text');
        ta.value = st.draft;
        wire(m, comp);
        sync(m);
      } else if (key === 'selfhidden') {
        comp.innerHTML = `<p class="cm-why" role="note">${esc(t('comments.why.selfHiddenNote'))} <button type="button" class="cm-why-link" data-cm-setting>${esc(t('comments.why.selfHiddenLink'))}</button></p>`;
      } else if (key === 'selfoff') {
        comp.innerHTML = `<p class="cm-why" role="note">${esc(t('comments.why.selfOffNote'))} <button type="button" class="cm-why-link" data-cm-setting>${esc(t('comments.why.selfOffLink'))}</button></p>`;
      } else if (key.startsWith('why:')) comp.innerHTML = `<p class="cm-why" role="note">${esc(whyText(st, ctx))}</p>`;
      else comp.innerHTML = '';
    } else if (key.startsWith('why:')) {
      const p = comp.querySelector('.cm-why');
      const txt = whyText(st, ctx);
      if (p && p.textContent !== txt) p.textContent = txt;
    }

    const list = sec.querySelector('.cm-list');
    const foot = sec.querySelector('.cm-foot');
    if (st.status === 'error') {
      list.innerHTML = m.listHTML = '';
      sec.querySelector('.cm-viewall').hidden = true;
      foot.innerHTML = foot.__h = `<p class="cm-empty">${esc(t('comments.loadFailed'))}</p><button type="button" class="cm-more" data-cm="retry">${esc(t('common.retry'))}</button>`;
      return;
    }
    const shown = st.list;
    const html = shown.map((c) => itemHTML(c, st)).join('');
    if (m.listHTML !== html) {
      list.innerHTML = m.listHTML = html;
      list.setAttribute('aria-busy', 'false');
    }
    const empty = !shown.length ? `<p class="cm-empty">${esc(t('comments.empty'))}${st.canPost ? ` ${esc(t('comments.emptyCanPost'))}` : ''}</p>` : '';
    const more = pagerHTML(st.page, st.total, HEAD, 'head');
    const va = sec.querySelector('.cm-viewall');
    if (va) {
      va.hidden = !st.total;
      const label = t('comments.viewAll', { count: num(st.total) });
      if (va.textContent !== label) va.textContent = label;
    }
    const f = empty + more;
    if (foot.__h !== f) foot.innerHTML = foot.__h = f;
    paintAllSheet(m.id);

    if (reveal && ctx.isSelf) {
      reveal = false;
      sec.scrollIntoView({ block: 'start', behavior: reduced() ? 'auto' : 'smooth' });
    }
  }

  // ---------- writing ----------
  const length = (s) => [...s].length;
  function sync(m) {
    const st = state(m.id);
    const ta = m.host.querySelector('.cm-text');
    if (!ta) return;
    const n = length(ta.value);
    const count = m.host.querySelector('.cm-count');
    count.textContent = t('comments.counter', { n: num(n), max: num(MAX) });
    count.classList.toggle('over', n > MAX);
    const post = m.host.querySelector('.cm-post');
    post.disabled = st.busy || !ta.value.trim() || n > MAX;
    post.textContent = t(st.busy ? 'comments.posting' : 'comments.post');
    ta.style.height = 'auto';
    ta.style.height = `${Math.min(ta.scrollHeight + 2, 168)}px`;
  }
  function showErr(m, msg) {
    const el = m.host.querySelector('.cm-err');
    if (el) el.textContent = msg || '';
    state(m.id).err = msg || '';
  }
  function errMsg(r) {
    switch (r.error) {
      case 'empty': return t('comments.err.empty');
      case 'too_long': return t('comments.err.tooLong', { max: num(MAX) });
      case 'too_frequent': {
        const s = Number(r.retryAfter);
        if (!Number.isFinite(s) || s <= 0) return t('comments.err.tooFrequentSoon');
        const [n, unit] = s >= 90 ? [Math.ceil(s / 60), 'minute'] : [Math.ceil(s), 'second'];
        const time = new Intl.NumberFormat(window.I18N?.locale, { style: 'unit', unit, unitDisplay: 'long' }).format(n);
        return t('comments.err.tooFrequent', { time });
      }
      case 'duplicate': return t('comments.err.duplicate');
      case 'links_need_account': return t('comments.err.links');
      case 'comments_banned': {
        const until = r.until && Date.parse(r.until);
        return until && until - Date.now() < 5 * 365 * 864e5 ? t('comments.err.banned', { date: I18N.fmtDate(new Date(until), { dateStyle: 'medium' }) }) : t('comments.err.bannedForever');
      }
      case 'min_hours': return minHoursText(r.needHours, r.activeSeconds);
      case 'comments_off': return t('comments.err.off');
      case 'friends_only': return t('comments.err.friends');
      case 'blocked': return t('comments.err.blocked');
      case 'not_found': return t('comments.err.gone');
      case 'offline': return t('comments.err.offline');
      default: return t('comments.err.generic');
    }
  }
  async function submit(m) {
    const st = state(m.id);
    const ta = m.host.querySelector('.cm-text');
    if (!ta || st.busy) return;
    const body = ta.value.trim();
    if (!body) return showErr(m, t('comments.err.empty'));
    if (length(body) > MAX) return showErr(m, t('comments.err.tooLong', { max: num(MAX) }));
    st.busy = true;
    showErr(m, '');
    sync(m);
    st.uuid = st.uuid || window.Social?.uuid?.() || crypto.randomUUID();
    const r = await call('POST', `v1/social/profile/${encodeURIComponent(m.id)}/comments`, { body: ta.value, uuid: st.uuid });
    st.busy = false;
    if (!r || r.error || !r.comment) {
      // Refused for what it says: the next try is a new one. Not reached at all: the same uuid, so a resend gives back the first.
      if (r && r.error && r.error !== 'offline') st.uuid = null;
      if (r && (r.error === 'comments_off' || r.error === 'friends_only' || r.error === 'blocked' || r.error === 'comments_banned' || r.error === 'min_hours' || r.error === 'not_found')) {
        st.at = 0;
        fetchHead(m.id);
      }
      showErr(m, errMsg(r || { error: 'offline' }));
      return sync(m);
    }
    st.uuid = null;
    st.draft = '';
    if (st.page === 1 && !hasId(st, r.comment.id)) st.list = [r.comment, ...st.list].slice(0, HEAD);
    st.total += 1;
    st.at = 0;
    fetchHead(m.id, 1);
    if (st.all.open) fetchAll(m.id, 1);
    ta.value = '';
    closeEmoji(m);
    paintAll(m.id);
    sync(m);
    ta.focus({ preventScroll: true });
  }

  // ---------- emoji: the picker of the messages (emoji-data.js), small ----------
  const RECENT_KEY = 'msgEmojiRecent';
  const recent = () => {
    try {
      return JSON.parse(localStorage.getItem(RECENT_KEY) || '[]');
    } catch {
      return [];
    }
  };
  const remember = (e) => {
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify([e, ...recent().filter((x) => x !== e)].slice(0, 24)));
    } catch {}
  };
  const cells = (list) => list.map((x) => `<button type="button" class="mb-e" data-cm-e="${esc(x[1])}" title="${esc(x[2])}">${x[1]}</button>`).join('');
  // emoji-data.js (144 kB) is the messages' list; it is fetched the first time a box is opened here.
  let emojiLoading = null;
  function emojiReady() {
    if (window.EMOJI) return Promise.resolve(true);
    if (!emojiLoading) {
      emojiLoading = new Promise((resolve) => {
        const s = document.createElement('script');
        s.src = 'emoji-data.js';
        s.onload = () => resolve(!!window.EMOJI);
        s.onerror = () => resolve(false);
        document.head.appendChild(s);
      }).then((ok) => {
        if (!ok) emojiLoading = null;
        return ok;
      });
    }
    return emojiLoading;
  }
  // Steam's CEmoticonPopup/PositionEmoticonHover: the box sits right beside the emoji button, on its left when there is room (else
  // its right), its top level with the button's; if that runs past the window's bottom it is lifted. Fixed to the window, always
  // fully inside it, and inside what the profile's scroller shows of it (shownArea). Measured again on scroll and resize while it is open.
  function placeEmoji(m) {
    const box = m.host.querySelector('.mb-emoji');
    const anchor = m.host.querySelector('.cm-emoji-btn');
    if (!box || box.hidden || !anchor) return;
    const pad = 8;
    const gap = 6;
    const r = anchor.getBoundingClientRect();
    const a = shownArea(box);
    const vw = a.right - a.left;
    const vh = a.bottom - a.top;
    const w = Math.min(360, vw - 2 * pad);
    const h = Math.max(120, Math.min(300, vh - 2 * pad));
    const room = (side) => (side === 'left' ? r.left - gap - pad - a.left : a.right - r.right - gap - pad);
    const side = room('left') >= w || room('left') >= room('right') ? 'left' : 'right';
    let left = side === 'left' ? r.left - gap - w : r.right + gap;
    left = Math.max(a.left + pad, Math.min(left, a.right - pad - w));
    let top = Math.min(r.top, a.bottom - pad - h);
    top = Math.max(a.top + pad, top);
    box.style.cssText = `position:fixed;right:auto;bottom:auto;left:${left}px;top:${top}px;width:${w}px;height:${h}px;`;
    // a transformed ancestor would make "fixed" relative to itself: correct by what was measured
    const b = box.getBoundingClientRect();
    if (Math.abs(b.left - left) > 1 || Math.abs(b.top - top) > 1) box.style.cssText += `margin:${top - b.top}px 0 0 ${left - b.left}px;`;
  }
  // The part of the window the box can be seen in. A transformed ancestor (the profile's entrance animation, .pv-in, keeps its
  // transform) makes "fixed" relative to itself, and then the profile's scroller around it cuts the box off at its own edges
  // (the bottom bar's height on Windows): every ancestor that clips, from that one up, narrows the window's rectangle.
  function shownArea(box) {
    const a = { left: 0, top: 0, right: document.documentElement.clientWidth, bottom: document.documentElement.clientHeight };
    let held = false;
    for (let e = box.parentElement; e && e !== document.documentElement; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (!held) held = s.transform !== 'none' || s.filter !== 'none' || s.perspective !== 'none' || /paint|layout|strict|content/.test(s.contain) || /transform|filter/.test(s.willChange);
      if (!held || (s.overflowX === 'visible' && s.overflowY === 'visible')) continue;
      const c = e.getBoundingClientRect();
      a.left = Math.max(a.left, c.left);
      a.top = Math.max(a.top, c.top);
      a.right = Math.min(a.right, c.right);
      a.bottom = Math.min(a.bottom, c.bottom);
    }
    return a;
  }
  const replaceEmoji = () => {
    for (const x of mounts) if (x.host.isConnected) placeEmoji(x);
  };
  window.addEventListener('resize', replaceEmoji);
  window.addEventListener('scroll', replaceEmoji, true);
  async function openEmoji(m) {
    const box = m.host.querySelector('.mb-emoji');
    if (!box || !(await emojiReady())) return;
    const groups = window.EMOJI.groups;
    const all = window.EMOJI.list;
    const rec = recent();
    box.innerHTML =
      `<div class="mb-e-top"><input class="mb-e-find" type="text" spellcheck="false" placeholder="${esc(t('comments.emoji.find'))}" aria-label="${esc(t('comments.emoji.find'))}">` +
      `<button type="button" class="mb-x" data-cm-ex title="${esc(t('common.close'))}" aria-label="${esc(t('common.close'))}">×</button></div>` +
      '<div class="mb-e-grid">' +
      (rec.length ? `<div class="mb-e-h">${esc(t('comments.emoji.recent'))}</div><div class="mb-e-cells">${rec.map((e) => `<button type="button" class="mb-e" data-cm-e="${esc(e)}">${e}</button>`).join('')}</div>` : '') +
      groups.map((g, i) => `<div class="mb-e-h">${esc(g)}</div><div class="mb-e-cells">${cells(all.filter((x) => x[0] === i))}</div>`).join('') + '</div>';
    box.hidden = false;
    placeEmoji(m);
    m.host.querySelector('.cm-emoji-btn')?.setAttribute('aria-expanded', 'true');
    const find = box.querySelector('.mb-e-find');
    find.focus();
    find.oninput = () => {
      const words = find.value.toLowerCase().split(/\s+/).filter(Boolean);
      const grid = box.querySelector('.mb-e-grid');
      if (!words.length) return openEmoji(m);
      const hits = all.filter((x) => words.every((w) => `${x[2]} ${x[3]} ${x[4]}`.toLowerCase().includes(w))).slice(0, 160);
      grid.innerHTML = hits.length ? `<div class="mb-e-cells">${cells(hits)}</div>` : `<div class="mb-e-none">${esc(t('comments.emoji.none'))}</div>`;
    };
  }
  function closeEmoji(m) {
    const box = m.host.querySelector('.mb-emoji');
    if (!box || box.hidden) return false;
    box.hidden = true;
    box.innerHTML = '';
    box.style.cssText = '';
    m.host.querySelector('.cm-emoji-btn')?.setAttribute('aria-expanded', 'false');
    return true;
  }
  function insert(m, e) {
    const ta = m.host.querySelector('.cm-text');
    if (!ta) return;
    remember(e);
    ta.setRangeText(e, ta.selectionStart, ta.selectionEnd, 'end');
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    ta.focus();
  }

  function wire(m, comp) {
    const ta = comp.querySelector('.cm-text');
    ta.addEventListener('input', () => {
      state(m.id).draft = ta.value;
      showErr(m, '');
      sync(m);
    });
    ta.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        submit(m);
      } else if (e.key === 'Escape') {
        // Typing here: Esc closes the emoji box, then leaves the field; the profile itself waits for the next one.
        e.preventDefault();
        e.stopPropagation();
        if (!closeEmoji(m)) ta.blur();
      }
    });
    comp.addEventListener('click', (e) => {
      if (e.target.closest('.cm-post')) return submit(m);
      if (e.target.closest('.cm-emoji-btn')) return m.host.querySelector('.mb-emoji')?.hidden === false ? closeEmoji(m) : openEmoji(m);
      if (e.target.closest('[data-cm-ex]')) {
        closeEmoji(m);
        return ta.focus();
      }
      const em = e.target.closest('[data-cm-e]');
      if (em) insert(m, em.dataset.cmE);
    });
    comp.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && e.target !== ta && closeEmoji(m)) {
        e.preventDefault();
        e.stopPropagation();
        ta.focus();
      }
    });
  }

  // ---------- doing: open a person, delete, hide and report, view all ----------
  let menuOff = null;
  function closeMenu() {
    document.querySelector('.cm-menu')?.remove();
    if (menuOff) menuOff();
    menuOff = null;
  }
  function reportMenu(btn, m, c) {
    closeMenu();
    const menu = document.createElement('div');
    menu.className = 'mn-ctx cm-menu';
    menu.setAttribute('role', 'menu');
    menu.style.position = 'fixed';
    const r = btn.getBoundingClientRect();
    menu.style.left = `${Math.max(8, Math.min(r.right - 200, innerWidth - 224))}px`;
    menu.style.top = `${Math.max(8, Math.min(r.bottom + 6, innerHeight - 190))}px`;
    menu.innerHTML = `<span class="cm-menu-h">${esc(t('comments.report.title'))}</span>` +
      ['spam', 'harass', 'hate', 'other'].map((k) => `<button type="button" role="menuitem" data-reason="${k}">${esc(t(`comments.report.${k}`))}</button>`).join('');
    menu.onclick = (e) => {
      const b = e.target.closest('[data-reason]');
      if (!b) return;
      closeMenu();
      report(m, c, b.dataset.reason);
    };
    document.body.appendChild(menu);
    menu.querySelector('button')?.focus();
    const off = (e) => {
      if (!menu.contains(e.target) && e.target !== btn) closeMenu();
    };
    const key = (e) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      btn.focus();
    };
    setTimeout(() => document.addEventListener('mousedown', off, true));
    document.addEventListener('keydown', key, true);
    menuOff = () => {
      document.removeEventListener('mousedown', off, true);
      document.removeEventListener('keydown', key, true);
    };
  }
  function drop(st, id) {
    st.list = st.list.filter((c) => String(c.id) !== String(id));
    st.all.list = st.all.list.filter((c) => String(c.id) !== String(id));
    st.total = Math.max(0, st.total - 1);
    // The page is cut short: the next one's first comes up, and the pages are counted again.
    st.at = 0;
    fetchHead(st.id);
    if (st.all.open) fetchAll(st.id);
    paintAll(st.id);
  }
  async function remove(m, c) {
    const st = state(m.id);
    if (!(await confirmDelete())) return;
    const r = await call('DELETE', `v1/social/profile/${encodeURIComponent(m.id)}/comments/${encodeURIComponent(c.id)}`);
    if (r && r.error && r.error !== 'not_found') return say(errMsg(r));
    drop(st, c.id);
    say(t('comments.toast.deleted'));
  }
  async function report(m, c, reason) {
    const st = state(m.id);
    const r = await call('POST', `v1/social/profile/${encodeURIComponent(m.id)}/comments/${encodeURIComponent(c.id)}/report`, { reason });
    if (r && r.error && r.error !== 'not_found') return say(errMsg(r));
    drop(st, c.id);
    say(t('comments.toast.reported'));
  }

  // ---------- "View all": the sheet with fifty a page ----------
  let sheetOff = null;
  let sheetBack = null;
  const sheetEl = () => document.querySelector('.cm-allwrap');
  function closeAll(id) {
    const st = id && S.get(id);
    if (st) st.all.open = false;
    for (const x of S.values()) x.all.open = false;
    sheetEl()?.remove();
    if (sheetOff) sheetOff();
    sheetOff = null;
    sheetBack?.focus?.({ preventScroll: true });
    sheetBack = null;
  }
  function paintAllSheet(id) {
    const wrap = sheetEl();
    const st = S.get(id);
    if (!wrap || !st || !st.all.open || wrap.dataset.id !== String(id)) return;
    const a = st.all;
    wrap.querySelector('.cm-all-h').textContent = t('comments.allTitle', { count: num(a.total) });
    const list = wrap.querySelector('.cm-list');
    const html = a.list.map((c) => itemHTML(c, st)).join('');
    if (list.__h !== html) list.innerHTML = list.__h = html;
    list.setAttribute('aria-busy', String(a.fetching));
    const note = a.err && !a.list.length ? `<p class="cm-empty">${esc(t('comments.loadFailed'))}</p>` : !a.list.length && !a.fetching ? `<p class="cm-empty">${esc(t('comments.empty'))}</p>` : '';
    const foot = wrap.querySelector('.cm-foot');
    const f = note + pagerHTML(a.page, a.total, PAGE, 'all');
    if (foot.__h !== f) foot.innerHTML = foot.__h = f;
    wrap.classList.toggle('busy', a.fetching);
  }
  function openAll(id, from) {
    closeAll();
    const st = state(id);
    st.all.open = true;
    st.all.page = 1;
    st.all.list = [];
    sheetBack = from || null;
    const wrap = document.createElement('div');
    wrap.className = 'cm-allwrap';
    wrap.dataset.id = id;
    wrap.innerHTML =
      '<div class="mn-ask cm-all" role="dialog" aria-modal="true" aria-labelledby="cm-all-t">' +
      `<header class="cm-all-top"><b id="cm-all-t" class="cm-all-h"></b><button type="button" class="cm-more quiet" data-cm="close">${esc(t('comments.close'))}</button></header>` +
      '<div class="cm-all-body"><div class="cm-list" role="list"></div><div class="cm-foot"></div></div></div>';
    wrap.addEventListener('click', (e) => {
      if (e.target === wrap) return closeAll(id);
      const b = e.target.closest('[data-cm]');
      if (!b) return;
      const m = { id };
      const c = b.closest('.cm-c') && st.all.list.find((x) => String(x.id) === b.closest('.cm-c').dataset.id);
      switch (b.dataset.cm) {
        case 'close': closeAll(id); break;
        case 'open':
          if (b.dataset.who && window.Profile?.openPerson) {
            closeAll(id);
            window.Profile.openPerson(b.dataset.who);
          }
          break;
        case 'del': if (c) remove(m, c); break;
        case 'flag': if (c) reportMenu(b, m, c); break;
        case 'pg':
          if (+b.dataset.p >= 1) {
            fetchAll(id, +b.dataset.p);
            wrap.querySelector('.cm-all-body').scrollTop = 0;
          }
          break;
      }
    });
    const onKey = (e) => {
      if (e.key !== 'Escape' || document.querySelector('.cm-menu, .cm-scrim')) return;
      e.preventDefault();
      e.stopPropagation();
      closeAll(id);
    };
    document.addEventListener('keydown', onKey, true);
    sheetOff = () => document.removeEventListener('keydown', onKey, true);
    document.body.appendChild(wrap);
    paintAllSheet(id);
    wrap.querySelector('[data-cm="close"]').focus({ preventScroll: true });
    fetchAll(id, 1);
  }

  document.addEventListener('click', (e) => {
    const b = e.target.closest?.('.pv-cm [data-cm]');
    if (!b) return;
    const host = b.closest('.pv-cm-host');
    const m = host && host.__cm;
    if (!m) return;
    const st = state(m.id);
    const c = b.closest('.cm-c') && st.list.find((x) => String(x.id) === b.closest('.cm-c').dataset.id);
    switch (b.dataset.cm) {
      case 'open':
        if (b.dataset.who && window.Profile?.openPerson) window.Profile.openPerson(b.dataset.who);
        break;
      case 'del':
        if (c) remove(m, c);
        break;
      case 'flag':
        if (c) reportMenu(b, m, c);
        break;
      case 'all':
        openAll(m.id, b);
        break;
      case 'pg':
        if (b.dataset.scope === 'head' && +b.dataset.p >= 1) {
          fetchHead(m.id, +b.dataset.p);
          host.scrollIntoView({ block: 'nearest' });
        }
        break;
      case 'retry':
        st.at = 0;
        st.status = 'none';
        fetchHead(m.id);
        break;
    }
  });

  // ---------- Settings > Privacy: who sees them, who can write, the two switches, the people you blocked ----------
  const sw = (el, on) => {
    if (!el) return;
    el.classList.toggle('on', on);
    el.setAttribute('aria-checked', String(on));
  };
  function paintSettings() {
    const root = document.querySelector('.st-pane[data-pane="privacy"]') || document;
    const seg = root.querySelector('.st-cmt-who');
    if (seg) {
      for (const b of seg.querySelectorAll('button[data-v]')) {
        const on = b.dataset.v === prefs.who;
        b.classList.toggle('on', on);
        b.setAttribute('aria-pressed', String(on));
      }
    }
    // Off: only you see the comments, and "who can comment" under it goes (settings.css): nobody else can write then.
    sw(root.querySelector('.hk-sw.cm-visible'), prefs.visible);
    sw(root.querySelector('.hk-sw.cm-notify'), prefs.notify);
    sw(root.querySelector('.hk-sw.cm-filter'), prefs.filter);
    const box = root.querySelector('.cm-blocks');
    if (!box) return;
    const html = blocks === null
      ? `<p class="st-note">${esc(t(blocksP ? 'comments.blocks.loading' : 'comments.blocks.failed'))}</p>`
      : !blocks.length
        ? `<p class="st-note">${esc(t('comments.blocks.empty'))}</p>`
        : blocks.map((b) => {
          const pic = b.avatar ? `<img alt="" src="${esc(b.avatar)}">` : `<span class="cm-mono" aria-hidden="true">${esc((b.name || '?').trim().charAt(0).toUpperCase())}</span>`;
          return `<div class="cm-brow"><span class="cm-av sm">${pic}</span><span class="cm-bname"><b>${esc(b.name)}</b><i>${esc(tagText(b.tag))}</i></span>` +
            `<button type="button" class="st-btn" data-unblock="${esc(b.id)}">${esc(t('comments.blocks.unblock'))}</button></div>`;
        }).join('');
    if (box.__h !== html) box.innerHTML = box.__h = html;
  }
  function mountSettings(page) {
    if (!page) return;
    const seg = page.querySelector('.st-cmt-who');
    if (seg) seg.onclick = (e) => {
      const b = e.target.closest('button[data-v]');
      if (b && WHO.includes(b.dataset.v)) setPref('who', b.dataset.v);
    };
    const v = page.querySelector('.hk-sw.cm-visible');
    if (v) v.onclick = () => setPref('visible', !prefs.visible);
    const n = page.querySelector('.hk-sw.cm-notify');
    if (n) n.onclick = () => setPref('notify', !prefs.notify);
    const f = page.querySelector('.hk-sw.cm-filter');
    if (f) f.onclick = () => setPref('filter', !prefs.filter);
    const box = page.querySelector('.cm-blocks');
    if (box) box.onclick = async (e) => {
      const b = e.target.closest('[data-unblock]');
      if (!b) return;
      const p = (blocks || []).find((x) => x.id === b.dataset.unblock);
      b.disabled = true;
      if (p && !(await setBlocked(p, false))) b.disabled = false;
    };
    blocksP = null;
    paintSettings();
    loadPrefs(true);
    loadBlocks(true);
  }

  // ---------- from the bell: your own profile, at its comments ----------
  /** Opens your profile and scrolls to its comments (the notification of a new one). */
  function showMine() {
    reveal = true;
    setTimeout(() => (reveal = false), 6000);
    const id = selfId();
    if (id) state(id).at = 0;
    window.Profile?.openPerson?.('me');
    if (id) paintAll(id);
    // Opened from their notification: the comments' notifications are read (as Steam's is once it opens the comments).
    const N = window.Social?.notes?.();
    const unread = N ? N.list.filter((n) => n.kind === 'profile_comment' && !n.read).map((n) => n.id) : [];
    if (unread.length) window.Social.readNotes(unread.slice(0, 200));
  }

  // ---------- live: a comment on your profile, or one gone ----------
  let liveTimer = 0;
  window.Social?.on?.((ev) => {
    if (ev.type === 'settings' && ev.set) {
      applySet(ev.set);
      paintSettings();
      paintAll();
    } else if (ev.type === 'snapshot' && prefs.loaded) {
      loadPrefs(true);
    } else if (ev.type === 'profile_comment' || ev.type === 'profile_comment_gone') {
      const id = ev.profileId || selfId();
      if (!id || !S.has(id)) return;
      if (ev.type === 'profile_comment_gone' && ev.id != null) {
        const st = state(id);
        if (hasId(st, ev.id)) {
          st.list = st.list.filter((c) => String(c.id) !== String(ev.id));
          st.total = Math.max(0, st.total - 1);
          paintAll(id);
        }
      }
      clearTimeout(liveTimer);
      liveTimer = setTimeout(() => {
        fetchHead(id);
        if (state(id).all.open) fetchAll(id);
      }, 250);
    }
  });

  return { mount, mountSettings, render, safeUrl, leave, showMine, loadBlocks, isBlocked, setBlocked, prefs: () => ({ ...prefs }), ICON };
})();

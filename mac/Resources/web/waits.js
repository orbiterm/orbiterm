'use strict';
// Two lists over the dashboard, one window: the chats waiting for you, oldest first, with all of what each asks and an
// answer where the app can give it; and "while you were away", what each chat did since then. Opened from the your.call
// panel's header (or a shortcut set in Settings); nothing opens by itself: after a time away the panel gets one quiet line.
// The app has both (Windows: src/waits.js, src/recap.js); where it doesn't (window.__waits), nothing of this shows.
//
// An answer is a single key press or click for the one prompt that is selected: a prompt that changes loses the
// selection, the next one never gets it by itself, a key held down answers nothing, and a command longer than the window
// is scrolled to its end before Allow does anything. The app checks the terminal's screen again before it types.
window.Waits = (() => {
  const h = window.webkit && window.webkit.messageHandlers;
  const ON = !!(h && h.radar && window.__waits);
  const R = () => window.RADAR;
  const ask = (msg) => Promise.resolve(h.radar.postMessage(msg)).catch(() => null);
  const make = (tag, cls, text) => {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text !== undefined) el.textContent = text;
    return el;
  };

  // ---------- text, all of it ----------
  // What a screen doesn't show, or shows in another order than it runs: control characters, right-to-left and zero-width
  // ones, blanks that aren't a space. Each is drawn as its number. Only a line's end and a tab are what they look like.
  const HIDDEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Co}\p{Cs}\p{Cn}\u115f\u1160\u3164\uffa0\u034f\u2800\ufe00-\ufe0f\u{e0100}-\u{e01ef}]|(?! )\p{Zs}/gu;
  function put(el, text) {
    let at = 0;
    const s = String(text);
    for (const m of s.matchAll(HIDDEN)) {
      if (m[0] === '\n' || m[0] === '\t') continue;
      if (m.index > at) el.append(s.slice(at, m.index));
      const mark = make('i', 'wq-ch', `U+${m[0].codePointAt(0).toString(16).toUpperCase().padStart(4, '0')}`);
      mark.title = t('waits.hiddenChar');
      el.append(mark);
      at = m.index + m[0].length;
    }
    if (at < s.length) el.append(s.slice(at));
    return el;
  }
  const code = (text, cls = '') => put(make('div', `wq-code ${cls}`), text);

  const DIFF_ROWS = 400;
  function diff(ask_) {
    const box = make('div', 'wq-diff');
    const rows = (from, to) => {
      for (const l of ask_.lines.slice(from, to)) {
        const cls = l.k === '+' ? 'add' : l.k === '-' ? 'del' : l.k === '@' ? 'at' : '';
        const row = make('div', `wq-l ${cls}`);
        row.append(make('span', 'wq-s', l.k === '@' ? '·' : l.k));
        row.append(put(make('span', 'wq-t'), l.t));
        box.append(row);
      }
    };
    rows(0, DIFF_ROWS);
    if (ask_.lines.length > DIFF_ROWS) {
      const more = make('button', 'wq-more', t('waits.diff.rest', { count: ask_.lines.length - DIFF_ROWS }));
      more.type = 'button';
      more.onclick = () => {
        more.remove();
        rows(DIFF_ROWS);
      };
      box.append(more);
    }
    return box;
  }

  /** One request, whole. */
  function request(a) {
    const box = make('div', 'wq-ask');
    if (a.type === 'command') {
      if (a.about) box.append(put(make('p', 'wq-about'), a.about));
      box.append(code(a.text));
    } else if (a.type === 'diff') {
      const add = a.lines.filter((l) => l.k === '+').length, del = a.lines.filter((l) => l.k === '-').length;
      const head = make('p', 'wq-file');
      if (a.file) head.append(put(make('b'), a.file));
      head.append(make('span', 'add', `+${add}`), del ? make('span', 'del', `-${del}`) : '');
      if (a.whole) head.append(make('span', 'dim', t('waits.diff.whole')));
      if (a.all) head.append(make('span', 'dim', t('waits.diff.all')));
      box.append(head, diff(a));
    } else if (a.type === 'question') {
      for (const q of a.questions) {
        box.append(put(make('p', 'wq-q'), q.q));
        const ul = make('ul', 'wq-opts');
        for (const o of q.options) {
          const li = make('li');
          li.append(put(make('b'), o.label));
          if (o.about) li.append(put(make('span'), o.about));
          ul.append(li);
        }
        box.append(ul);
      }
    } else if (a.type === 'plan') box.append(put(make('div', 'wq-plan'), a.text));
    else {
      if (a.name) box.append(put(make('p', 'wq-about'), a.name));
      if (a.text) box.append(code(a.text));
    }
    return box;
  }

  // ---------- the window ----------
  let el = null, back = null, told = false, tab = 'waits';
  let items = null; // the waiting chats; null until the app has said
  let sel = null; // { id, sig }: the selected card and what it asked when it was selected
  const cards = new Map(); // id -> { el, sig, item }
  const sent = new Map(); // id -> { state: 'sending' | 'unsure' | a reason, at }
  let recap = null, span = 'away', loading = 0;
  let clock = null;

  const list = () => el && el.querySelector('.wq-list');
  // What a card is about: the answer it can take counts too, so a new prompt for the same command is another card.
  const sigOf = (it) => JSON.stringify([it.asks, it.notes, it.answers]);

  function open(which) {
    if (!ON) return;
    if (el) return show(which || tab);
    back = document.activeElement;
    el = make('div');
    el.id = 'waits';
    el.innerHTML =
      '<div class="pk hk wq-pk crt-on" role="dialog" aria-modal="true" aria-labelledby="wq-title" tabindex="-1">' +
      '<div class="pk-border"></div>' +
      '<div class="pk-title"><span class="lights"><i class="l-close"></i><i class="l-min off" aria-hidden="true"></i><i class="l-max off" aria-hidden="true"></i></span>' +
      '<img class="hk-logo" src="logo.png" alt=""><b id="wq-title"></b></div>' +
      '<div class="wq-tabs" role="tablist"><button type="button" class="topbtn" role="tab" data-tab="waits"></button><button type="button" class="topbtn" role="tab" data-tab="recap"></button><span class="wq-spans"></span></div>' +
      '<div class="wq-list"></div>' +
      '<div class="pk-foot"><span class="pk-sel note"></span></div></div>';
    el.querySelector('.l-close').title = t('waits.close');
    el.querySelector('.l-close').onclick = close;
    for (const b of el.querySelectorAll('[data-tab]')) b.onclick = () => show(b.dataset.tab);
    el.onmousedown = (e) => e.target === el && close();
    document.body.append(el);
    told = !document.getElementById('cloudui')?.classList.contains('on');
    if (told) ask({ type: 'modal', open: true });
    addEventListener('keydown', key, true);
    clock = setInterval(tick, 1000);
    show(which || 'waits');
    el.querySelector('.pk').focus();
  }

  function close() {
    if (!el) return;
    const gone = el;
    el = null;
    clearInterval(clock);
    removeEventListener('keydown', key, true);
    ask({ type: 'waitsShow', on: false });
    if (told && !document.getElementById('cloudui')?.classList.contains('on')) ask({ type: 'modal', open: false });
    told = false;
    items = sel = recap = null;
    cards.clear();
    sent.clear();
    gone.querySelector('.pk').classList.replace('crt-on', 'crt-off');
    setTimeout(() => gone.remove(), 300);
    if (back && back.isConnected && back !== document.body) back.focus?.({ preventScroll: true });
    back = null;
  }

  function show(which) {
    tab = which === 'recap' ? 'recap' : 'waits';
    for (const b of el.querySelectorAll('[data-tab]')) {
      b.classList.toggle('on', b.dataset.tab === tab);
      b.setAttribute('aria-selected', String(b.dataset.tab === tab));
      b.textContent = t(`waits.tab.${b.dataset.tab}`);
    }
    el.querySelector('#wq-title').textContent = t(`waits.title.${tab}`);
    el.querySelector('.pk-sel').textContent = t(`waits.keys.${tab}`);
    el.querySelector('.wq-spans').replaceChildren();
    list().replaceChildren();
    cards.clear();
    sel = null;
    ask({ type: 'waitsShow', on: tab === 'waits' });
    if (tab === 'waits') {
      items = null;
      note(t('waits.loading'));
    } else load();
  }
  const note = (text, sub) => {
    const p = make('p', 'wq-none', text);
    if (sub) p.append(make('small', '', sub));
    list().replaceChildren(p);
  };

  // ---------- the chats waiting ----------
  function update(m) {
    if (!el || tab !== 'waits' || !m || !Array.isArray(m.items)) return;
    const first = items === null;
    items = m.items;
    if (!items.length) {
      cards.clear();
      sel = null;
      return note(t('waits.none'), t('waits.none.sub'));
    }
    list().querySelector('.wq-none')?.remove();
    const here = new Set(items.map((i) => i.id));
    for (const [id, c] of cards) {
      if (here.has(id)) continue;
      c.el.remove();
      cards.delete(id);
      sent.delete(id);
      if (sel && sel.id === id) sel = null;
    }
    let after = null;
    for (const it of items) {
      const sig = sigOf(it);
      let c = cards.get(it.id);
      if (!c || c.sig !== sig || c.why !== it.why) {
        const fresh = { el: card(it), sig, why: it.why };
        if (c) {
          // It asks something else now: what was selected isn't there any more.
          if (c.sig !== sig) {
            if (sel && sel.id === it.id) sel = null;
            // Why nothing was sent stays readable on the card that took its place.
            const was = sent.get(it.id);
            if (was && was.state !== 'sending' && Date.now() - was.at > 4000) sent.delete(it.id);
          }
          c.el.replaceWith(fresh.el);
        }
        cards.set(it.id, (c = fresh));
      }
      c.item = it;
      const at = after ? after.nextSibling : list().firstChild;
      if (at !== c.el) list().insertBefore(c.el, at);
      after = c.el;
    }
    // The user just opened the list: its oldest is where they start. Later nothing is selected for them.
    if (first) select(items[0].id);
    mark();
  }

  function heading(it) {
    const top = make('div', 'wq-top');
    top.append(put(make('b', 'nm'), it.name || it.tool), put(make('span', 'pj'), [it.project, it.tool].filter((x) => x && x !== it.name).join(' · ')));
    return top;
  }
  function card(it) {
    const c = make('section', 'wq-card');
    c.dataset.id = it.id;
    c.onmousedown = () => select(it.id, true);
    const top = heading(it);
    const time = make('span', 'tm');
    time.title = t('waits.waited');
    top.append(time);
    c.append(top);
    if (it.title) c.append(put(make('p', 'wq-title'), it.title));
    if (it.several && it.asks.length > 1) c.append(make('p', 'wq-note', t('waits.several', { count: it.asks.length })));
    for (const a of it.asks) c.append(request(a));
    if (it.partial && it.why !== 'streamer') c.append(make('p', 'wq-note', t('waits.partial')));
    if (it.notes) c.append(put(make('p', 'wq-warn'), it.notes));
    if (it.others) c.append(make('p', 'wq-note', t('waits.others', { count: it.others })));
    const acts = make('div', 'wq-acts');
    const say = make('span', 'wq-say');
    say.setAttribute('role', 'status');
    acts.append(say);
    const btn = (cls, label, k, fn) => {
      const b = make('button', cls, label);
      b.type = 'button';
      b.append(make('kbd', '', k));
      b.onclick = (e) => e.isTrusted && fn();
      acts.append(b);
      return b;
    };
    btn('wq-open', t('waits.open'), 'O', () => go(it.id));
    if (it.token) {
      btn('wq-deny', t('waits.deny'), 'D', () => answer(it.id, 'deny')).title = it.answers.deny;
      btn('wq-allow', t('waits.allow'), 'A', () => answer(it.id, 'allow')).title = it.answers.allow;
    }
    c.append(acts);
    return c;
  }

  function mark() {
    for (const [id, c] of cards) {
      c.el.classList.toggle('sel', !!sel && sel.id === id);
      const s = sent.get(id);
      const text = !s ? (c.why ? t(`waits.why.${c.why}`) : '') : s.state === 'sending' ? t('waits.sending') : t(`waits.not.${s.state}`);
      const say = c.el.querySelector('.wq-say');
      if (say && say.textContent !== text) say.textContent = text;
      say?.classList.toggle('bad', !!s && s.state !== 'sending');
      for (const b of c.el.querySelectorAll('.wq-allow, .wq-deny')) b.disabled = !!s && s.state === 'sending';
    }
    tick();
  }
  function tick() {
    for (const c of cards.values()) {
      const tm = c.el.querySelector('.tm');
      if (tm && c.item && c.item.since) tm.textContent = R().clock(Date.now() - c.item.since);
    }
  }

  function select(id, still) {
    const c = cards.get(id);
    if (!c) return;
    sel = { id, sig: c.sig };
    // Looked at again: what came of the last try has been read.
    if (sent.has(id) && sent.get(id).state !== 'sending') sent.delete(id);
    mark();
    if (still) return;
    // Its start is what is read first.
    const box = list().getBoundingClientRect(), r = c.el.getBoundingClientRect();
    if (r.top < box.top || r.height > box.height) list().scrollTop += r.top - box.top - 8;
    else if (r.bottom > box.bottom) list().scrollTop += r.bottom - box.bottom + 8;
  }
  function move(by) {
    const ids = [...list().querySelectorAll('.wq-card')].map((x) => x.dataset.id);
    if (!ids.length) return;
    const at = sel ? ids.indexOf(sel.id) : -1;
    select(ids[at < 0 ? (by > 0 ? 0 : ids.length - 1) : Math.max(0, Math.min(ids.length - 1, at + by))]);
  }

  // The end of what it asks is on screen, or the list goes on to it: nobody allows a command they haven't seen the end of.
  function readOn(c) {
    const box = list().getBoundingClientRect(), end = c.el.querySelector('.wq-acts').getBoundingClientRect();
    if (end.top <= box.bottom - 12) return false;
    list().scrollTop += Math.min(box.height * 0.8, end.bottom - box.bottom + 8);
    return true;
  }

  async function answer(id, choice) {
    const c = cards.get(id);
    if (!c || !c.item || !c.item.token || sent.get(id)?.state === 'sending') return;
    if (!sel || sel.id !== id || sel.sig !== c.sig) return;
    if (choice === 'allow' && readOn(c)) return;
    sent.set(id, { state: 'sending' });
    mark();
    const r = await ask({ type: 'waitsAnswer', sid: id, token: c.item.token, choice });
    if (!el || !cards.has(id) || !sent.has(id)) return;
    if (r && r.ok && !r.unsure) sent.delete(id);
    else {
      const why = r && r.unsure ? 'unsure' : r && ['press', 'fresh', 'streamer'].includes(r.why) ? r.why : 'changed';
      sent.set(id, { state: why, at: Date.now() });
    }
    // Whatever it asks next is another decision.
    if (sel && sel.id === id && r && r.ok) sel = null;
    mark();
  }

  function go(id) {
    close();
    R().focusSession(id);
  }

  // ---------- while you were away ----------
  async function load() {
    const n = ++loading;
    note(t('waits.loading'));
    const r = await ask({ type: 'recapGet', span });
    if (!el || tab !== 'recap' || n !== loading) return;
    recap = r && Array.isArray(r.items) ? r : { items: [], quiet: 0, away: false, span };
    ask({ type: 'recapSeen' });
    drawRecap();
  }
  const when = (ms) => I18N.fmtDate(ms, Date.now() - ms > 20 * 3_600_000 ? { weekday: 'short', hour: '2-digit', minute: '2-digit' } : { hour: '2-digit', minute: '2-digit' });

  function drawRecap() {
    const spans = el.querySelector('.wq-spans');
    spans.replaceChildren(...['away', '1h', '4h', 'day'].filter((s) => s !== 'away' || recap.away).map((s) => {
      const b = make('button', `topbtn${s === recap.span ? ' on' : ''}`, t(`waits.span.${s}`));
      b.type = 'button';
      b.onclick = () => {
        span = s;
        load();
      };
      return b;
    }));
    cards.clear();
    sel = null;
    if (!recap.items.length) return note(t('waits.recap.none'), recap.since ? t('waits.recap.since', { time: when(recap.since) }) : '');
    const head = make('p', 'wq-sum', [t('waits.recap.since', { time: when(recap.since) }), t('waits.recap.chats', { count: recap.items.length }), recap.quiet ? t('waits.recap.quiet', { count: recap.quiet }) : ''].filter(Boolean).join(' · '));
    list().replaceChildren(head, ...recap.items.map((it) => {
      const c = { el: recapCard(it), item: null };
      cards.set(it.id, c);
      return c.el;
    }));
  }

  function recapCard(it) {
    const c = make('section', `wq-card rc ${it.next}`);
    c.dataset.id = it.id;
    c.onmousedown = () => select(it.id, true);
    const top = heading(it);
    const st = R().STATUS[it.status];
    top.append(make('span', `st ${it.status}`, st ? st.label : it.status));
    c.append(top);
    if (it.title && it.title !== it.asked) c.append(put(make('p', 'wq-title'), it.title));
    const dl = make('dl', 'wq-dl');
    const row = (k, v) => {
      const dd = make('dd');
      if (v instanceof Node) dd.append(v);
      else put(dd, v);
      dl.append(make('dt', '', t(`waits.row.${k}`)), dd);
      return dd;
    };
    if (it.asked) row(it.before ? 'askedBefore' : 'asked', it.asked).className = 'clamp';
    if (it.status === 'waiting') row('waits', it.waits || t('app.call.waitingDefault'));
    else if (it.end === 'interrupted') row('ended', t('waits.end.interrupted'));
    if (it.reply) row(it.end === 'error' ? 'error' : 'said', it.reply).className = 'clamp';
    if (it.files.length) {
      const box = make('div', 'wq-files');
      const line = (f) => {
        const d = make('div');
        d.append(put(make('span', 'p'), f.path));
        if (f.shell) d.append(make('span', 'dim', t('waits.files.shell')));
        else d.append(make('span', 'add', `+${f.add}`), f.del ? make('span', 'del', `-${f.del}`) : '');
        return d;
      };
      box.append(...it.files.slice(0, 6).map(line));
      if (it.files.length > 6) {
        const more = make('button', 'wq-more', t('waits.more', { count: it.files.length - 6 }));
        more.type = 'button';
        more.onclick = () => more.replaceWith(...it.files.slice(6).map(line));
        box.append(more);
      }
      row('files', box);
    }
    if (it.commands) {
      const box = make('div');
      const parts = [t('waits.cmd.run', { count: it.commands }), it.failedN ? t('waits.cmd.failed', { count: it.failedN }) : '', it.denied ? t('waits.cmd.denied', { count: it.denied }) : ''];
      box.append(parts.filter(Boolean).join(' · '));
      for (const f of it.failed) box.append(put(make('div', 'wq-bad'), `${f.text}${f.code ? `  (${t('waits.cmd.code', { code: f.code })})` : ''}`));
      if (it.failedN > it.failed.length) box.append(make('div', 'dim', t('waits.cmd.older', { count: it.failedN - it.failed.length })));
      row('commands', box);
    }
    if (it.tests.n) row('tests', [t('waits.test.run', { count: it.tests.n }), it.tests.failed ? t('waits.cmd.failed', { count: it.tests.failed }) : '', it.tests.unknown ? t('waits.test.unknown', { count: it.tests.unknown }) : ''].filter(Boolean).join(' · '));
    if (it.tokensIn || it.tokensOut) row('tokens', [t('waits.tokens', { in: R().fmtTok(it.tokensIn), out: R().fmtTok(it.tokensOut) }), it.cost ? t('waits.cost', { usd: R().fmtUsd(it.cost) }) : ''].filter(Boolean).join(' · '));
    if (it.cut) c.append(make('p', 'wq-note', t('waits.recap.cut')));
    if (!it.known) row('files', t('waits.unknown', { tool: it.tool }));
    if (dl.childNodes.length) c.append(dl);
    const acts = make('div', 'wq-acts');
    acts.append(make('span', 'wq-next', t(`waits.next.${it.next}`)));
    if (it.here) {
      const b = make('button', 'wq-open', t('waits.open'));
      b.type = 'button';
      b.append(make('kbd', '', 'O'));
      b.onclick = () => go(it.id);
      acts.append(b);
    }
    c.append(acts);
    return c;
  }

  // ---------- keys ----------
  function key(e) {
    if (!el || e.metaKey || e.ctrlKey || e.altKey) return;
    const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    const button = e.target instanceof Element && e.target.closest('#waits button');
    let done = true;
    if (k === 'Escape') close();
    else if (k === 'ArrowDown' || k === 'j') move(1);
    else if (k === 'ArrowUp' || k === 'k') move(-1);
    else if ((k === 'PageDown' || k === 'PageUp') && list()) list().scrollTop += (k === 'PageDown' ? 0.8 : -0.8) * list().clientHeight;
    else if (k === 'o' || (k === 'Enter' && !button)) {
      const it = sel && (tab === 'waits' || recap?.items.find((i) => i.id === sel.id)?.here);
      if (it && !e.repeat) go(sel.id);
    } else if ((k === 'a' || k === 'd') && tab === 'waits') {
      if (sel && !e.repeat && e.isTrusted) answer(sel.id, k === 'a' ? 'allow' : 'deny');
    } else if (k === 'Enter' && e.repeat) done = true;
    else done = false;
    if (done) e.preventDefault();
    // Nothing typed here is the dashboard's.
    if (done || k.length === 1) e.stopPropagation();
  }

  // ---------- the your.call panel: a button in its header, and the line after a time away ----------
  const ICON = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 4.5 3.2 5.7 5.4 3.3M2 11.2l1.2 1.2 2.2-2.4M8 4.5h6M8 11.2h6"/></svg>';
  function panel() {
    const meta = ON && document.querySelector('#p-call > header .meta');
    if (!meta) return;
    const b = make('button', 'wq-btn');
    b.type = 'button';
    b.innerHTML = ICON;
    b.title = `${t('waits.title.waits')} · ${t('waits.title.recap')}`;
    b.setAttribute('aria-label', b.title);
    b.onclick = (e) => {
      e.stopPropagation();
      open('waits');
    };
    meta.after(b);
  }
  function offer(o) {
    document.getElementById('wq-offer')?.remove();
    if (!ON || !o || !document.querySelector('#p-call > header')) return;
    const line = make('div');
    line.id = 'wq-offer';
    const b = make('button', 'go');
    b.type = 'button';
    b.append(make('b', '', t('waits.offer')), make('span', '', t('waits.offer.what', { time: R().fmtDur(Math.floor((o.until - o.since) / 60_000) * 60_000).replace(/(\D)00$/, '$1'), count: o.n })));
    b.onclick = () => {
      span = 'away';
      open('recap');
    };
    const x = make('button', 'x', '×');
    x.type = 'button';
    x.title = t('waits.offer.hide');
    x.setAttribute('aria-label', x.title);
    x.onclick = () => ask({ type: 'recapSeen' });
    line.append(b, x);
    document.querySelector('#p-call > header').after(line);
  }

  panel();
  if (ON && window.__radar) Object.assign(window.__radar, { waits: update, recap: offer, openWaits: open });
  return { open, close, isOpen: () => !!el };
})();

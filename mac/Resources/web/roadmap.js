'use strict';

// The Roadmap (the activity bar's rocket): what to build next, as the poll everyone already knows from their messaging
// apps (WhatsApp's, iMessage's): a circle beside each feature, a tap votes, a tap again takes the vote back. 3 votes, no
// down votes. With your 3 in, the results come in where the features are, a bar and a percentage in each row, and
// nothing moves (Apple: "keep content and controls in consistent, predictable positions"); they stay while you move your
// votes, until the round closes. Before that the counts are hidden (a count seen first draws votes to whatever is
// ahead), and everyone gets the features in an order of their own (the first place draws votes too). Under the poll,
// what the votes made: coming next, and shipped (its voters hear when it ships). The rocket's badge counts the votes you
// haven't cast. Votes are the device's, as everything in the app: no account. The API: src/roadmap.ts.
// One page, no tabs: the poll is the first column of the board of tasks anyone can ask to build (a pull request, an ask
// Atalay answers), so it reads left to right as the life of a task: Vote, Open, Building, In review, Shipped, with the
// person on each card, one sheet for a task in full, and a reward when yours is merged. A server without the Build API
// shows the poll alone. The API: src/build.ts.
window.Roadmap = (() => {
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const api = (method, path, body) =>
    window.webkit.messageHandlers.cloud.postMessage({ type: 'social', method, path, body }).catch(() => ({ error: 'offline' }));
  const say = (msg) => (typeof window.toast === 'function' ? window.toast(msg) : console.warn(msg));
  const handle = (p) => `${p.name}#${String(p.tag).padStart(4, '0')}`;
  const T = (k, p) => window.t(k, p);
  const H = (k, p) => window.I18N.html(k, p);
  const nf = (n) => window.I18N.fmtNumber(n);
  // An API error: this file's own words for the code, then the shared errors.<code>, then the fallback of the action.
  const errMsg = (r, fallback) => {
    const c = r?.error;
    if (c && window.I18N.has(`build.err.${c}`)) return T(`build.err.${c}`);
    if (c && window.I18N.has(`errors.${c}`)) return T(`errors.${c}`);
    return fallback ? T(fallback) : T('common.error.generic');
  };
  const stored = (k, d) => {
    try {
      return localStorage.getItem(k) ?? d;
    } catch {
      return d;
    }
  };
  const store = (k, v) => {
    try {
      localStorage.setItem(k, v);
    } catch {}
  };
  const CHECK = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.2 8.5 6.5 11.6 12.8 4.8"/></svg>';

  let R = null; // the API's answer: { round: { n, endsAt, top }, votes, left, revealed, voters, ballot, moved }
  let failed = false;
  let missing = false; // a server without the Roadmap yet (an app out before its API): no rocket at all
  let el = null;
  let shown = false;
  let timer = 0;
  let celebrate = false; // the results come in for the first time: their bars grow
  let nudge = false; // a 4th tap: the line on top says what to do
  const busy = new Set();
  let B = null; // the Build API's answer: { me, open, building, review, shipped, shippedTotal }
  let lastB = ''; // B as text, so an answer that changed nothing doesn't redraw the board
  let buildFailed = false;
  let buildGone = false; // a server without Build yet: only the poll, no board
  let sel = 0; // the task whose sheet is open
  let reward = 0; // the merged task whose reward is on screen
  let layerHTML = '';
  let sureBack = false; // "Give it back" was tapped once
  let working = false; // a request of the sheet is on its way
  let ghTimer = 0;
  let stopFire = () => {};
  // Updates on a task (the person building it posts how it goes; the sheet shows them, newest first).
  let UP = { id: 0, list: null, state: 'loading' }; // the open sheet's updates
  let upSeq = 0; // the newest request for them: an older answer that comes in after it is dropped
  // task id -> { text, status }: a half-typed update outlives a redraw, a closed sheet, a poll and a reload (⌘R), as
  // the "Done when" ticks do.
  const drafts = {};
  let posting = false;
  let sureDel = 0; // the update whose "Delete" was tapped once
  let deleting = 0; // the update on its way out
  let focusCompose = false; // the next sheet that opens puts the cursor in the composer
  let paintedSel = 0;
  let agoSeen = ''; // the "2h ago"s on screen, so a poll that brings nothing new still moves them on

  const need = () => (R ? Math.min(R.votes, R.ballot.length) : 0);
  const used = () => (R ? R.ballot.filter((i) => i.mine).length : 0);
  const left = () => Math.max(0, need() - used());

  async function load() {
    const r = await api('GET', 'v1/roadmap');
    const was = failed;
    failed = !r || !!r.error;
    missing = r?.error === 'Not Found';
    // An answer that changed nothing doesn't draw the page again (the board is on it too).
    const same = !failed && !was && !!R && JSON.stringify(r) === JSON.stringify(R);
    if (!failed) R = r;
    badge();
    if (shown && !same) render();
  }

  // The rocket: a badge with the votes you haven't cast, and a beacon until you've looked at a new round.
  function badge() {
    const ab = document.querySelector('#activity [data-view=roadmap]');
    const b = ab?.querySelector('.vs-badge');
    if (!b) return;
    ab.hidden = missing;
    const n = R ? left() : 0;
    b.hidden = !n;
    b.textContent = String(n);
    ab.classList.toggle('rm-fresh', !!n && String(R.round.n) !== stored('roadmap.seen', ''));
  }

  const day = (iso) => {
    const d = new Date(iso);
    return Number.isNaN(+d) ? '' : I18N.fmtDate(d, { weekday: 'short', day: 'numeric', month: 'short' });
  };

  // ---------- the poll ----------
  // In parts, so the full page (its status and round line sit under the rows of the Vote column) and the poll alone
  // (a server without Build) can put them where they want.
  function pollParts(short) {
    const n = need();
    const k = used();
    const dots = Array.from({ length: n }, (_, i) => `<i class="${i < k ? 'on' : ''}"></i>`).join('');
    const status = nudge
      ? `<p class="rm-status warn"><span class="rm-dots">${dots}</span>${esc(T('roadmap.status.free'))}</p>`
      : R.revealed && k === n
        ? `<p class="rm-status done">${CHECK}<b>${esc(T('roadmap.status.thanks'))}</b>${short ? '' : `<span>${esc(T('roadmap.status.change'))}</span>`}</p>`
        : `<p class="rm-status"><span class="rm-dots">${dots}</span><b>${esc(k ? T('roadmap.status.more', { count: n - k }) : T('roadmap.status.choose', { count: n }))}</b><span>${esc(T(R.revealed ? 'roadmap.status.toUse' : 'roadmap.status.toSee'))}</span></p>`;
    const caption = [
      short && R.revealed && k === n ? T('roadmap.caption.change') : '',
      T('roadmap.caption.top', { count: R.round.top }),
      R.round.endsAt ? T('roadmap.caption.closes', { date: day(R.round.endsAt) }) : '',
      R.voters ? T('roadmap.caption.voters', { count: R.voters }) : '',
    ]
      .filter(Boolean)
      .join(' · ')
      .replace('. · ', '. ');
    const total = R.ballot.reduce((a, i) => a + (i.votes || 0), 0);
    // Equal votes, equal place (1, 2, 2, 4): a tie on the line is on it for both.
    const rank = (it) => 1 + R.ballot.filter((o) => o.votes > it.votes).length;
    const rows = R.ballot
      .map((it) => {
        const r = R.revealed ? rank(it) : 0;
        const top = r && r <= R.round.top && it.votes > 0;
        const pct = total ? Math.round((100 * it.votes) / total) : 0;
        return (
          `<button type="button" class="rm-opt${it.mine ? ' on' : ''}${top ? ' top' : ''}" data-id="${it.id}" aria-pressed="${it.mine}" title="${esc(T(it.mine ? 'roadmap.opt.mine' : 'roadmap.opt.vote'))}">` +
          `<span class="rm-check">${it.mine ? CHECK : ''}</span>` +
          `<span class="rm-opt-main"><span class="rm-opt-title">${esc(it.title)}</span>` +
          `${it.why || it.by ? `<span class="rm-opt-why">${esc(it.why)}${it.by ? ` <i class="rm-by">· ${esc(T('roadmap.opt.by', { name: handle(it.by) }))}</i>` : ''}</span>` : ''}` +
          `${R.revealed ? `<span class="rm-meter"><i style="--w:${pct}%"></i></span>` : ''}</span>` +
          `${R.revealed ? `<span class="rm-opt-num"><b>${I18N.fmtNumber((pct) / 100, { style: 'percent' })}</b>${top ? `<em class="rm-rank">#${r}</em>` : `<small>${esc(T('roadmap.votes', { count: it.votes }))}</small>`}</span>` : ''}` +
          '</button>'
        );
      })
      .join('');
    return { status, caption, poll: `<div class="rm-poll${R.revealed ? ' revealed' : ''}${celebrate ? ' grow' : ''}" role="group" aria-label="${esc(T('roadmap.question'))}">${rows}</div>` };
  }

  // The poll alone, as a page: a server without the Build API, or while the board has not come yet.
  function pollHTML() {
    const p = pollParts();
    return `<div class="rm-head"><h2>${esc(T('roadmap.question'))}</h2>${p.status}<p class="rm-caption">${esc(p.caption)}</p></div>${p.poll}`;
  }

  // The first column of the board.
  function voteColHTML() {
    let inner;
    let foot = '';
    if (!R) inner = `<div class="bld-empty">${failed ? `${esc(T('roadmap.offline.title'))}<small>${esc(T('roadmap.offline.sub'))}</small>` : esc(T('common.loading'))}</div>`;
    else if (!R.ballot.length) inner = `<div class="bld-empty">${esc(T('roadmap.empty.title'))}<small>${esc(T('roadmap.empty.sub'))}</small></div>`;
    else {
      const p = pollParts(true);
      inner = p.poll;
      foot = `${p.status}<p class="rm-caption">${esc(p.caption)}</p>`;
    }
    return (
      `<section class="bld-col vb-votecol" data-s="vote" aria-label="${esc(T('roadmap.vote'))}"><div class="bld-col-h"><h3>${ST.vote}${esc(T('roadmap.vote'))}${R ? `<span>${R.ballot.length}</span>` : ''}</h3><p>${esc(T('roadmap.question'))}</p></div>` +
      `${inner}<div class="vb-votefoot">${foot}<button type="button" class="rm-ghost" data-act="idea" title="${esc(T('roadmap.idea.title'))}">${esc(T('roadmap.idea.btn'))}</button></div></section>`
    );
  }

  // ---------- what the votes made ----------
  function madeHTML() {
    const line = (it, pill, cls) =>
      `<div class="rm-line"><span class="rm-state ${cls}">${esc(pill)}</span><b>${esc(it.title)}</b>` +
      `<small>${esc(T('roadmap.votes', { count: it.votes }))}${it.mine ? ` · <span class="rm-also">${esc(T('roadmap.made.yours'))}</span>` : ''}</small></div>`;
    const next = R.moved.filter((i) => i.status === 'progress' || i.status === 'planned');
    const shipped = R.moved.filter((i) => i.status === 'shipped');
    if (!next.length && !shipped.length) return '';
    return (
      '<div class="rm-made">' +
      (next.length ? `<h3>${esc(T('roadmap.made.next'))}</h3>${next.map((it) => line(it, T(it.status === 'progress' ? 'roadmap.made.progress' : 'roadmap.made.planned'), it.status)).join('')}` : '') +
      (shipped.length ? `<h3>${esc(T('build.st.shipped'))}</h3>${shipped.map((it) => line(it, it.version || T('build.st.shipped'), 'shipped')).join('')}` : '') +
      '</div>'
    );
  }

  // The head of the page: what this place is, and the people on it right now. A press goes to the Building column.
  // With fewer than two people on a task the number would read as "nobody cares", so the people who already shipped
  // speak instead (and the press goes to Shipped); with nothing to show at all, the box is left out.
  // Each person once (by account where the API sent it, else by name#tag), with their picture. Keys carry a kind
  // so a builder named "you" or "team" stays apart from the viewer and the team.
  function people(items, you) {
    const seen = new Map();
    for (const it of items) {
      const me = !!(you && it.mine);
      const n = whoName(it);
      const k = me ? 'me:' : it.team ? 'team:' : it.by?.id ? `id:${it.by.id}` : `name:${n}#${it.by?.tag ?? ''}`;
      if (!seen.has(k)) seen.set(k, { n, me, pic: picOf(it) });
    }
    return [...seen.values()];
  }
  const builders = () => people([...B.building, ...B.review].sort((a, b) => !!b.mine - !!a.mine), true);
  function listNames(a) {
    const n = a.map(({ n: x, me }) => (me ? T('build.you') : x));
    if (n.length > 4) return T('build.people.more', { names: n.slice(0, 3).join(', '), count: n.length - 3 });
    return new Intl.ListFormat(I18N.locale, { style: 'long', type: 'conjunction' }).format(n);
  }
  function peopleHTML() {
    const a = builders();
    const few = a.length < 2;
    const done = people(B.shipped, false);
    const total = B.shippedTotal ?? B.shipped.length;
    const who = few ? done : a;
    if (!who.length) return '';
    const line = esc(few ? T('build.people.few', { count: total }) : T('build.people.many', { count: a.length }));
    const sub = few ? esc(T('build.people.latest', { names: listNames(done) })) : esc(listNames(a));
    const stack = `<span class="vb-stack" aria-hidden="true">${who.slice(0, 5).map((p) => av(p.n, 0, p.pic, p.me)).join('')}${who.length > 5 ? `<span class="vb-more">+${who.length - 5}</span>` : ''}</span>`;
    return (
      `<button type="button" class="vb-people" data-jump="${few ? 'shipped' : 'build'}" title="${esc(T(few ? 'build.people.seeBuilt' : 'build.people.seeBuilding'))}">${stack}<span><b>${line}</b><small>${sub}</small></span>` +
      '<svg class="vb-go" viewBox="0 0 7 12" aria-hidden="true"><path d="M1 1l5 5-5 5"/></svg></button>'
    );
  }

  function render() {
    if (!el) return;
    const body = el.querySelector('.rm-body');
    el.querySelector('.cv-rm > header .meta').textContent = T(buildGone ? 'roadmap.meta.vote' : 'roadmap.meta.board');
    let html;
    if (buildGone || !B) {
      // The poll alone: a server without Build, or the board is still on its way.
      if (!R) html = `<div class="mn-empty">${esc(failed ? T('roadmap.page.offline') : T('roadmap.page.loading'))}</div>`;
      else if (!R.ballot.length) html = `<div class="rm-head"><h2>${esc(T('roadmap.empty.head'))}</h2><p class="rm-caption">${esc(T('roadmap.empty.sub'))}</p></div>` + madeHTML();
      else html = pollHTML() + madeHTML();
      html += `<div class="rm-idea"><span>${H('roadmap.idea.box')}</span><button type="button" class="rm-ghost" data-act="idea">${esc(T('roadmap.idea.btn'))}</button></div>`;
      if (!buildGone && buildFailed) html += `<div class="mn-empty">${esc(T('roadmap.page.boardOffline'))}</div>`;
    } else html = boardHTML();
    // The page is drawn anew: the scroll and the focus stay where they were (a vote, a card, a poll's answer).
    const a = document.activeElement;
    const k = a && a !== body && body.contains(a) ? ['id', 'sel', 'jump', 'act'].find((x) => a.dataset[x] != null) : null;
    const q = k && `[data-${k}="${CSS.escape(a.dataset[k])}"]`;
    const at = q ? [...body.querySelectorAll(q)].indexOf(a) : -1;
    const top = body.scrollTop;
    body.innerHTML = html;
    body.scrollTop = top;
    if (at >= 0) body.querySelectorAll(q)[at]?.focus({ preventScroll: true });
    celebrate = false;
    paintLayer();
  }

  async function vote(id) {
    const it = R?.ballot.find((i) => i.id === id);
    if (!it || busy.has(id)) return;
    if (!it.mine && left() <= 0) {
      // A 4th: the line on top says what to do, and shakes a little.
      nudge = true;
      render();
      const s = el.querySelector('.rm-status');
      s?.classList.add('shake');
      // On the board the line is under the rows: a long ballot can have it below the window.
      s?.scrollIntoView({ block: 'nearest', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
      clearTimeout(vote.t);
      vote.t = setTimeout(() => {
        nudge = false;
        if (shown) render();
      }, 2600);
      return;
    }
    nudge = false;
    busy.add(id);
    const add = !it.mine;
    // At once on screen; the answer brings the counts (and puts it right if it failed).
    it.mine = add;
    render();
    badge();
    if (add) window.Sfx?.play('accept', true);
    const was = R.revealed;
    const r = await api(add ? 'POST' : 'DELETE', `v1/roadmap/${id}/vote`, add ? {} : undefined);
    busy.delete(id);
    if (!r || r.error) {
      say(r?.error === 'closed' ? T('roadmap.toast.closed') : errMsg(r, 'roadmap.toast.voteFail'));
      it.mine = !add; // as it was, even if the Roadmap can't be reached either
      render();
      badge();
      return load();
    }
    R = r;
    celebrate = !was && R.revealed;
    render();
    badge();
  }

  // ---------- Build: the board ----------
  // Where a task's code lives: "Open the code" and the pull request links.
  const REPO = 'https://github.com/orbiterm/orbiterm';
  const ICON = {
    check: '<svg class="bld-i" viewBox="0 0 16 16"><path d="M3.2 8.5 6.5 11.6 12.8 4.8"/></svg>',
    x: '<svg class="bld-i" viewBox="0 0 16 16"><path d="M4 4l8 8M12 4l-8 8"/></svg>',
    copy: '<svg class="bld-i" viewBox="0 0 24 24"><rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/></svg>',
    bell: '<svg class="bld-i" viewBox="0 0 24 24"><path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 21h4"/></svg>',
    lock: '<svg class="bld-i" viewBox="0 0 24 24"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/></svg>',
    info: '<svg class="bld-i" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.5v.01"/></svg>',
    gh: '<svg class="bld-i" viewBox="0 0 24 24" style="fill:currentColor;stroke:none"><path d="M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.57.11.78-.25.78-.55v-2.1c-3.2.7-3.88-1.36-3.88-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.71.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.29 1.19-3.09-.12-.29-.52-1.47.11-3.06 0 0 .97-.31 3.18 1.18a11 11 0 0 1 5.78 0c2.21-1.49 3.18-1.18 3.18-1.18.63 1.59.23 2.77.11 3.06.74.8 1.19 1.83 1.19 3.09 0 4.42-2.69 5.39-5.26 5.68.42.36.79 1.07.79 2.16v3.2c0 .31.21.67.79.55A11.5 11.5 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z"/></svg>',
  };
  // A status icon fills up as a task moves right, so the shape says where it is and not only the colour does.
  const ST = {
    vote: '<svg class="bld-st" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M5.2 9.2 8 6.4l2.8 2.8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    open: '<svg class="bld-st" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="2.6 2"/></svg>',
    build: '<svg class="bld-st" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 3.5a4.5 4.5 0 0 1 0 9z" fill="currentColor"/></svg>',
    review: '<svg class="bld-st" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 3.5a4.5 4.5 0 1 1-4.5 4.5H8z" fill="currentColor"/></svg>',
    shipped: '<svg class="bld-st" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="7" fill="currentColor"/><path d="M5 8.3 7.1 10.4 11 5.9" fill="none" style="stroke: rgb(var(--panel-rgb))" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>',
  };
  // Health of a task, as Linear's project updates: a shape and a word each, so the colour never carries it alone.
  const HP = {
    on_track: { icon: '<svg class="bld-hi" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M5.2 8.4 7.2 10.4 10.9 6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>' },
    at_risk: { icon: '<svg class="bld-hi" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.2 14.2 13H1.8z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M8 6.3v3.2M8 11.2v.01" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>' },
    off_track: { icon: '<svg class="bld-hi" viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="2" width="12" height="12" rx="3" fill="currentColor"/><path d="M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8" fill="none" style="stroke: rgb(var(--panel-rgb))" stroke-width="1.6" stroke-linecap="round"/></svg>' },
  };
  // Only the three known statuses ever reach the page (as a word, an icon, an attribute).
  const hk = (k) => (Object.keys(HP).includes(k) ? k : 'on_track');
  const hp = (k) => HP[hk(k)];
  const hpw = (k) => T(`build.hp.${hk(k)}`);
  const ago = (iso) => {
    const t = new Date(iso);
    const m = Math.round((Date.now() - +t) / 60000);
    if (Number.isNaN(m)) return '';
    if (m < 1) return T('common.time.now');
    if (m < 60) return T('common.time.min', { count: m });
    if (m < 1440) return T('common.time.hour', { count: Math.floor(m / 60) });
    if (m < 14400) return T('common.time.day', { count: Math.floor(m / 1440) });
    return day(iso);
  };
  const full = (iso) => {
    const d = new Date(iso);
    return Number.isNaN(+d) ? '' : I18N.fmtDate(d, { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
  };
  const stw = (k) => T(`build.st.${k}`);
  const size = (n) => (n >= 1 && n <= 3 ? T(`build.size.${n}`) : '');
  const takes = (n) => (n >= 1 && n <= 3 ? T(`build.takes.${n}`) : '');
  const onName = (p) => T(`build.on.${['mac', 'windows'].includes(p) ? p : 'both'}`);
  const days = (size) => (size === 3 ? 14 : 7);
  // The letter stays under the picture: one that can't load is taken away (mount) and the letter shows.
  // `me` draws the viewer's own "you" letter, whatever the name.
  const av = (n, s, pic, me) => `<span class="bld-av${me ? ' you' : ''}"${s ? ` style="--s:${s}px"` : ''} aria-hidden="true">${me ? esc(T('build.you').slice(0, 1).toUpperCase()) : esc(String(n || '?')[0].toLocaleUpperCase(I18N.locale))}${pic ? `<img alt="" src="${esc(pic)}">` : ''}</span>`;
  const nobody = (s) => `<span class="bld-nobody"${s ? ` style="--s:${s}px"` : ''} aria-hidden="true"></span>`;
  const whoName = (it) => (it.team ? 'Atalay' : it.by?.name || T('build.someone'));
  // The builder's picture as the API built it (build.ts byOf), only a web address.
  const picOf = (it) => (!it.team && /^https?:\/\//.test(it.by?.avatar || '') ? it.by.avatar : '');
  const ppTip = (it) => esc(T('build.person.profile', { name: handle(it.by) }));
  // On a card (itself a button) the builder is a plain span a click on opens their profile; the sheet has a real button.
  const ppCard = (it, inner) => (!it.team && it.by?.id ? `<span class="bld-pp" data-pp="${esc(it.by.id)}" title="${ppTip(it)}">${inner}</span>` : inner);
  const personHTML = (it, name, sub) => {
    // Inside a button only phrasing content: a span, a flex item here, so it lays out as the div did.
    const inner = `${av(whoName(it), 36, picOf(it))}<span><b>${esc(name)}</b><small>${esc(sub)}</small></span>`;
    return !it.team && it.by?.id ? `<button type="button" class="bld-person bld-pp" data-pp="${esc(it.by.id)}" title="${ppTip(it)}" aria-label="${ppTip(it)}">${inner}</button>` : `<div class="bld-person">${inner}</div>`;
  };
  const hasPr = (it) => !!(it.pr || it.prUrl);
  const prLink = (it) => it.prUrl || (it.pr ? `${REPO}/pull/${it.pr}` : REPO);

  const all = () => (B ? [...B.open, ...B.building, ...B.review, ...B.shipped] : []);
  const find = (id) => all().find((i) => i.id === id);
  const kindOf = (it) => (B.open.includes(it) ? 'open' : B.building.includes(it) ? 'build' : B.review.includes(it) ? 'review' : 'shipped');
  const limited = () => !!B && !B.me?.merges && (!!B.me?.task || B.me?.request != null);
  const doneKey = (id) => `build.done.${id}`;
  const ticked = (id) => {
    try {
      return JSON.parse(stored(doneKey(id), '[]'));
    } catch {
      return [];
    }
  };

  async function loadBuild(force) {
    const r = await api('GET', 'v1/build');
    buildGone = r?.error === 'Not Found';
    const was = buildFailed;
    buildFailed = !r || !!r.error;
    if (!buildFailed) {
      const j = JSON.stringify(r);
      if (j !== lastB || force) {
        lastB = j;
        B = r;
        track();
        if (shown) render();
        agoSeen = agoNow();
        // A new update on the task whose sheet is open (someone else's, or from another window), or the task just
        // moved into Building under an open sheet.
        const open = shown && sel && find(sel);
        if (open && (B.building.includes(open) || B.review.includes(open))) loadUpdates(sel, true);
        return;
      }
      // Nothing new, but "2m ago" has become "3m ago": the times are drawn again.
      if (shown && agoNow() !== agoSeen) {
        agoSeen = agoNow();
        render();
        paintUpdates();
        return;
      }
    }
    if (shown && (was !== buildFailed || buildGone)) render();
  }
  const agoNow = () => [...(B ? [...B.building, ...B.review] : []).map((i) => i.lastUpdate?.at), ...(UP.list || []).map((u) => u.at)].map((a) => (a ? ago(a) : '')).join('|');

  // Your task is remembered while you have one; when it turns up merged, its reward shows once.
  function track() {
    const mine = B.me?.task?.id;
    if (mine) store('build.task', String(mine));
    const id = Number(stored('build.task', '0'));
    const done = stored('build.rewarded', '').split(',');
    const hit = B.shipped.find((s) => s.mine || (id && s.id === id));
    if (hit && !done.includes(String(hit.id))) reward = hit.id;
  }

  function closeReward() {
    const id = reward;
    reward = 0;
    store('build.rewarded', [...stored('build.rewarded', '').split(',').filter(Boolean), String(id)].slice(-50).join(','));
    if (Number(stored('build.task', '0')) === id) store('build.task', '0');
    paintLayer();
  }

  // One quiet line on a card: when it was last updated, or the word if it's slower than planned or stuck.
  function upLine(it) {
    const u = it.lastUpdate;
    if (!u) return '';
    const k = hk(u.status);
    const warn = k !== 'on_track';
    return `<span class="bld-up${warn ? ' warn' : ''}" data-h="${k}">${warn ? `${HP[k].icon}${esc(hpw(k))} · ` : `${esc(T('build.card.updated'))} `}${esc(ago(u.at))}</span>`;
  }

  // One card: the title, a line of facts, and the person slot every card has.
  function cardHTML(it, kind) {
    const you = !!it.mine;
    let m;
    let who;
    if (kind === 'open') {
      m = esc(T('build.card.open', { size: size(it.size), count: it.votes }));
      const others = Math.max(0, (it.asks || 0) - 1);
      who = it.locked
        ? `${ICON.lock}${esc(T('build.card.locked'))}`
        : it.asked
          ? `${av('', 0, '', true)}<b>${esc(T('build.card.asked'))}</b>· ${others ? `${esc(T('build.card.others', { count: others }))} · ` : ''}${esc(T('build.card.waiting'))}`
          : `${nobody()}${esc(T('build.card.nobody'))}${it.asks ? ` · ${esc(T('build.card.askedN', { count: it.asks }))}` : ''}${it.first ? `<span class="bld-tag">${esc(T('build.card.firstTask'))}</span>` : ''}`;
    } else if (kind === 'build') {
      m = esc(it.team ? T('build.card.team') : it.day > 0 ? T('build.card.day', { day: it.day, days: it.days }) : T('build.card.pickedToday'));
      who = ppCard(it, you ? `${av('', 0, picOf(it), true)}<b>${esc(T('build.you'))}</b>` : `${av(whoName(it), 0, picOf(it))}<b>${esc(whoName(it))}</b>`);
    } else if (kind === 'review') {
      m = esc(it.pr ? T('build.card.pr', { pr: it.pr }) : T('build.card.reviewNoPr'));
      who = ppCard(it, you ? `${av('', 0, picOf(it), true)}<b>${esc(T('build.you'))}</b>` : `${av(whoName(it), 0, picOf(it))}<b>${esc(whoName(it))}</b>`);
    } else {
      m = esc(it.version ? T('build.card.shippedIn', { version: it.version }) : T('build.card.merged'));
      who = ppCard(it, `${av(whoName(it), 0, picOf(it))}<b>${esc(whoName(it))}</b>`);
    }
    return (
      `<button type="button" class="bld-card${you ? ' you' : ''}${kind === 'open' && it.locked ? ' locked' : ''}" data-sel="${it.id}">` +
      `<span class="bld-t">${esc(it.title)}</span><span class="bld-m">${m}</span>${kind === 'build' || kind === 'review' ? upLine(it) : ''}<span class="bld-who">${who}</span></button>`
    );
  }

  function columnHTML(key, line, items, count, empty = '', after = '') {
    return (
      `<section class="bld-col" data-s="${key}" aria-label="${esc(stw(key))}"><div class="bld-col-h"><h3>${ST[key]}${esc(stw(key))}<span>${count}</span></h3><p>${line}</p></div>` +
      `<div class="bld-stack">${items.length ? items.map((i) => cardHTML(i, key)).join('') : empty}</div>${after}</section>`
    );
  }

  // Your task, above the board: the code to paste in your pull request's title, and where the code is.
  function mineHTML(it) {
    const t = B.me.task;
    const left = Math.max(0, t.days - t.day);
    const late = left <= 2;
    return (
      `<div class="bld-mine" aria-label="${esc(T('build.mine.aria'))}">` +
      (t.day <= 1 ? `<p class="bld-yours">${ICON.check}${esc(T('build.mine.yes'))}</p>` : '') +
      `<div><p class="bld-lbl">${esc(T('build.mine.label', { id: it.id }))}</p><h2><button type="button" data-sel="${it.id}">${esc(it.title)}</button></h2>` +
      (late ? '' : `<p class="bld-when">${H('build.mine.when', { date: day(t.dueAt), count: left })}</p>`) +
      '</div>' +
      `<div class="bld-acts"><button class="bld-btn" type="button" data-act="compose">${esc(T('build.mine.post'))}</button><button class="bld-btn" type="button" data-act="copy" data-text="TASK-${it.id}" title="${esc(T('build.mine.copyTitle'))}">${ICON.copy}${esc(T('common.copy'))} <span class="bld-code">TASK-${it.id}</span></button>` +
      `<a class="bld-btn${late ? '' : ' primary'}" href="${REPO}" target="_blank" rel="noopener noreferrer">${ICON.gh}${esc(T('build.openCode'))}</a></div>` +
      (late
        ? `<div class="bld-nudge"><span>${H('build.nudge.left', { count: left })}${t.extended ? '' : ` ${esc(T('build.nudge.more'))}`}</span><div>` +
          (t.extended ? '' : `<button class="bld-btn primary" type="button" data-act="extend">${esc(T('build.nudge.extend'))}</button>`) +
          `<button class="bld-btn plain" type="button" data-act="back">${esc(T('build.giveBack'))}</button></div></div>`
        : '') +
      '</div>'
    );
  }

  function boardHTML() {
    const t = B.me?.task;
    const mineItem = t && B.building.find((i) => i.id === t.id);
    const openLine = t && !B.me.merges
      ? `<span class="bld-limit">${esc(T('build.limit.after', { id: t.id }))}</span>`
      : B.me?.request != null
        ? `<span class="bld-limit">${esc(T('build.limit.request', { id: B.me.request }))}</span>`
        : esc(T('build.open.line'));
    const building = [...B.building].sort((a, b) => !!b.mine - !!a.mine || !!a.team - !!b.team);
    const total = B.shippedTotal ?? B.shipped.length;
    const made = R ? madeHTML() : '';
    return (
      '<div class="bld-wrap">' +
      `<div class="vb-head"><div><h1>${esc(T('build.head.title'))}</h1><p>${esc(T('build.head.sub'))}</p></div>` +
      `<div class="vb-side">${peopleHTML()}<a class="vb-code" href="${REPO}" target="_blank" rel="noopener noreferrer">${ICON.gh}${esc(T('build.codeOnGithub'))}</a></div></div>` +
      (mineItem ? mineHTML(mineItem) : '') +
      '<div class="bld-board">' +
      voteColHTML() +
      columnHTML('open', openLine, B.open, B.open.length, `<div class="bld-empty">${esc(T('build.open.empty.title'))}<small>${esc(T('build.open.empty.sub'))}</small><button class="bld-btn" type="button" data-jump="vote">${esc(T('build.open.empty.btn'))}</button></div>`) +
      columnHTML('build', esc(T('build.col.build')), building, B.building.length, `<div class="bld-empty">${esc(T('build.build.empty'))}</div>`) +
      columnHTML('review', esc(T('build.col.review')), B.review, B.review.length) +
      columnHTML('shipped', esc(T('build.col.shipped')), B.shipped, total, '', total > B.shipped.length ? `<a class="bld-btn plain more" href="${REPO}/pulls?q=is%3Apr+is%3Amerged" target="_blank" rel="noopener noreferrer">${esc(T('build.showAll', { count: total }))}</a>` : '') +
      `</div>${made ? `<div class="vb-made">${made}</div>` : ''}</div>`
    );
  }

  // ---------- the sheet: one task in full, as grouped rows ----------
  const doneList = (it) => {
    const d = it.done;
    return Array.isArray(d) ? d : [];
  };
  const doneBlock = (it, tick) => {
    const d = doneList(it);
    if (!d.length) return '';
    const on = tick ? ticked(it.id) : [];
    const rows = tick
      ? d.map((x, k) => `<li><label><input type="checkbox" data-tick="${k}"${on.includes(k) ? ' checked' : ''}><i class="box"></i><span>${esc(x)}</span></label></li>`).join('')
      : d.map((x) => `<li class="bul">${esc(x)}</li>`).join('');
    return `<h4>${esc(T('build.sheet.doneWhen'))}</h4><ul class="bld-group">${rows}</ul>`;
  };
  const startBlock = (it) => (it.start ? `<h4>${esc(T('build.sheet.start'))}</h4><pre class="bld-paths">${esc(it.start)}</pre>` : '');

  function openSheet(it) {
    const me = B.me || {};
    const asks = it.asks || 0;
    const busy2 = limited();
    let small;
    if (it.asked) small = T('build.sheet.asked');
    else if (busy2 && me.task) small = T('build.sheet.busy', { id: me.task.id });
    else if (it.locked) small = T('build.sheet.locked');
    else small = asks ? T('build.sheet.asks', { count: asks }) : T('build.sheet.free');
    let inner =
      `<div class="bld-person">${nobody()}<div><b>${esc(T('build.sheet.nobody'))}</b><small>${esc(small)}</small></div></div>` +
      `<h4>${esc(T('build.sheet.details'))}</h4><dl class="bld-group"><div><dt>${esc(T('build.sheet.size'))}</dt><dd>${esc(T('build.sheet.sizeLine', { size: size(it.size), takes: takes(it.size) }))}</dd></div><div><dt>${esc(T('build.sheet.works'))}</dt><dd>${esc(onName(it.platform))}</dd></div>` +
      `<div><dt>${esc(T('build.sheet.time'))}</dt><dd>${esc(T('build.sheet.days', { count: days(it.size) }))}</dd></div><div><dt>${esc(T('build.sheet.merged'))}</dt><dd>${esc(T('build.sheet.badge'))}</dd></div>` +
      `<div><dt>${esc(T('build.sheet.wanted'))}</dt><dd>${esc(T('build.sheet.people', { count: it.votes }))}</dd></div>` +
      `${it.idea ? `<div><dt>${esc(T('build.sheet.idea'))}</dt><dd>${av(it.idea.name)}${esc(handle(it.idea))}</dd></div>` : ''}</dl>` +
      doneBlock(it, false) +
      startBlock(it);
    let foot;
    if (it.asked) {
      foot =
        `<p class="bld-note">${ICON.info}<span>${H('build.foot.waiting')}</span></p>` +
        `<div class="bld-split"><button class="bld-btn plain" type="button" data-act="unask"${working ? ' disabled' : ''}>${esc(T('build.foot.cancel'))}</button><button class="bld-btn" type="button" data-close>${esc(T('common.ok'))}</button></div>`;
    } else if (busy2 && me.request != null) {
      foot = `<button class="bld-btn big" type="button" data-sel="${me.request}">${esc(T('build.foot.seeRequest'))}</button><p class="bld-hint">${esc(T('build.foot.oneRequest'))}</p>`;
    } else if (busy2 && me.task) {
      foot = `<button class="bld-btn big" type="button" data-sel="${me.task.id}">${esc(T('build.foot.goTask'))}</button><p class="bld-hint">${esc(T('build.foot.oneTask'))}</p>`;
    } else if (it.locked) {
      foot = `<p class="bld-note">${ICON.lock}<span>${H('build.foot.lockedNote')}</span></p><button class="bld-btn big" type="button" data-close>${esc(T('build.foot.seeOthers'))}</button>`;
    } else if (it.barred) {
      foot = `<p class="bld-note">${ICON.info}<span>${H('build.foot.barred')}</span></p><button class="bld-btn big" type="button" data-close>${esc(T('build.foot.seeOthers'))}</button>`;
    } else if (!me.github) {
      foot = `<button class="bld-btn primary big" type="button" data-act="connect">${ICON.gh}${esc(T('build.foot.connect'))}</button><p class="bld-hint">${esc(T('build.foot.connectHint'))}</p>`;
    } else {
      foot = `<button class="bld-btn primary big" type="button" data-act="ask"${working ? ' disabled' : ''}>${esc(T('build.foot.ask'))}</button><p class="bld-hint">${H('build.foot.askHint', { count: days(it.size) })}</p>`;
    }
    return { inner, foot };
  }

  function mineSheet(it, ups) {
    const t = B.me.task || {};
    const on = ticked(it.id);
    const inner =
      ups +
      doneBlock(it, true) +
      startBlock(it) +
      `<h4>${esc(T('build.how.title'))}</h4><ol class="bld-how"><li>${H('build.how.1', { branch: `task-${it.id}` })}</li><li>${esc(T('build.how.2'))}</li><li>${esc(T('build.how.3'))}</li></ol>` +
      `<div class="bld-copyrow"><span>TASK-${it.id}: ${esc(it.title)}</span><button class="bld-btn" type="button" data-act="copy" data-text="${esc(`TASK-${it.id}: ${it.title}`)}">${ICON.copy}${esc(T('common.copy'))}</button></div>`;
    const foot = `<div class="bld-split"><button class="bld-btn plain" type="button" data-act="back"${working ? ' disabled' : ''}>${esc(T(sureBack ? 'build.sureBack' : 'build.giveBack'))}</button><a class="bld-btn primary" href="${REPO}" target="_blank" rel="noopener noreferrer">${ICON.gh}${esc(T('build.openCode'))}</a></div>`;
    void t;
    return { inner, foot };
  }

  function otherSheet(it, kind, ups = '') {
    const nm = whoName(it);
    if (it.team) {
      return {
        inner: `<div class="bld-person">${av('Atalay', 36)}<div><b>Atalay</b><small>${esc(T('build.team.sub'))}</small></div></div>`,
        foot: `<button class="bld-btn big" type="button" data-act="follow"${working ? ' disabled' : ''}>${ICON.bell}${esc(T(it.following ? 'build.following' : 'build.follow'))}</button><p class="bld-hint">${esc(T('build.hint.ships'))}</p>`,
      };
    }
    if (kind === 'shipped') {
      const by = it.by ? handle(it.by) : T('build.someone');
      return {
        inner:
          personHTML(it, by, it.version ? T('build.shippedSheet.in', { version: it.version }) : T('build.shippedSheet.next')) +
          `<h4>${esc(T('build.sheet.details'))}</h4><dl class="bld-group"><div><dt>${esc(T(it.version ? 'build.sheet.shippedIn' : 'build.sheet.shipsIn'))}</dt><dd>${esc(it.version || T('build.sheet.nextUpdate'))}</dd></div>${it.pr ? `<div><dt>${esc(T('build.sheet.pr'))}</dt><dd>#${it.pr}</dd></div>` : ''}</dl>`,
        foot: hasPr(it) ? `<a class="bld-btn big" href="${prLink(it)}" target="_blank" rel="noopener noreferrer">${ICON.gh}${esc(T('build.seePr'))}</a>` : '',
      };
    }
    const at = kind === 'build' ? 1 : 2;
    const note = [day(it.grantedAt), kind === 'build' ? T('build.note.prBy', { date: day(it.dueAt) }) : day(it.prAt || it.reviewAt), it.pr ? T('build.note.pr', { pr: it.pr }) : '', ''];
    const merged = it.by?.merges;
    const inner =
      personHTML(it, it.by ? handle(it.by) : T('build.someone'), merged ? T('build.person.merged', { count: merged }) : T('build.person.first')) +
      ups +
      `<h4>${esc(T('build.progress'))}</h4><ol class="bld-group">${[T('build.step.picked'), stw('build'), stw('review'), stw('shipped')]
        .map((w, k) => `<li class="step ${k < at ? 'done' : k === at ? 'now' : ''}"><i>${k < at ? ICON.check : ''}</i>${w}<small>${k <= at ? esc(note[k]) : ''}</small></li>`)
        .join('')}</ol>` +
      `<h4>${esc(T('build.sheet.details'))}</h4><dl class="bld-group"><div><dt>${esc(T('build.sheet.size'))}</dt><dd>${esc(size(it.size))}</dd></div><div><dt>${esc(T('build.sheet.wanted'))}</dt><dd>${esc(T('build.sheet.people', { count: it.votes }))}</dd></div></dl>`;
    const hint = kind === 'build' ? H('build.hint.gives', { name: nm }) : esc(T('build.hint.ships'));
    return {
      inner,
      foot: `<button class="bld-btn big" type="button" data-act="follow"${working ? ' disabled' : ''}>${ICON.bell}${esc(T(it.following ? 'build.following' : 'build.follow'))}</button><p class="bld-hint">${hint}</p>`,
    };
  }

  // ---------- updates: the person building posts how it goes (the API's build.ts, build_updates) ----------
  // The sheet's HTML holds only the frame of this (the composer, an empty list): the list and the draft are put in after
  // it's drawn, so a redraw of the sheet never costs a half-typed update.
  const MAX = 1000;
  const SEG = ['on_track', 'at_risk', 'off_track'];
  const draftKey = (id) => `build.draft.${id}`;
  function draftOf(id) {
    if (!drafts[id]) {
      let d = null;
      try {
        d = JSON.parse(stored(draftKey(id), 'null'));
      } catch {}
      drafts[id] = { text: typeof d?.text === 'string' ? d.text.slice(0, MAX) : '', status: hk(d?.status) };
    }
    return drafts[id];
  }
  function saveDraft(id) {
    const d = drafts[id];
    if (d && (d.text || d.status !== 'on_track')) return store(draftKey(id), JSON.stringify(d));
    try {
      localStorage.removeItem(draftKey(id));
    } catch {}
  }

  function updatesHTML(it) {
    const mine = !!it.mine;
    const seg = SEG.map((k) => `<button type="button" class="bld-segb" role="radio" aria-checked="false" data-ust="${k}" data-h="${k}">${hp(k).icon}${esc(hpw(k))}</button>`).join('');
    return (
      `<h4 id="bld-ups-h">${esc(T('build.ups.title'))}</h4>` +
      (mine
        ? `<div class="bld-compose"><textarea class="bld-ta" maxlength="${MAX}" rows="3" placeholder="${esc(T('build.ups.placeholder'))}" aria-label="${esc(T('build.ups.aria'))}" aria-describedby="bld-count"></textarea>` +
          `<div class="bld-seg" role="radiogroup" aria-label="${esc(T('build.ups.how'))}">${seg}</div>` +
          `<div class="bld-comp-row"><span class="bld-count" id="bld-count"></span><button class="bld-btn primary" type="button" data-act="post-update">${esc(T('build.ups.post'))}</button></div></div>`
        : '') +
      // The list isn't live (a poll draws it again, and it would be read out in full each time): what happens is said
      // once, in the line under it, inside the dialog (VoiceOver reads nothing outside an aria-modal one, the toast included).
      '<div class="bld-ups-list" role="region" aria-labelledby="bld-ups-h"></div><p class="bld-sr" role="status" aria-live="polite"></p>'
    );
  }

  // For a screen reader: a word on what just happened (posted, deleted, couldn't), said once.
  function announce(msg) {
    const s = el?.querySelector('.bld-sheet .bld-sr');
    if (!s) return;
    s.textContent = '';
    setTimeout(() => s.isConnected && (s.textContent = msg), 60);
  }

  function upItem(u) {
    const id = Number(u.id);
    const k = hk(u.status);
    const del = u.mine
      ? `<button type="button" class="bld-udel${sureDel === id ? ' sure' : ''}" data-act="del-update" data-uid="${id}"${deleting === id ? ' aria-disabled="true"' : ''}>${esc(deleting === id ? T('build.ups.deleting') : sureDel === id ? T('build.ups.sureDelete') : T('common.delete'))}</button>`
      : '';
    return (
      `<li class="bld-upd" data-uid="${id}"><div class="bld-upd-h"><span class="bld-hp" data-h="${k}">${HP[k].icon}${esc(hpw(k))}</span>` +
      `<b>${esc(u.by ? handle(u.by) : T('build.someone'))}</b><time title="${esc(full(u.at))}" datetime="${esc(u.at)}">${esc(ago(u.at))}</time>${del}</div>` +
      `<p>${esc(u.body)}</p></li>`
    );
  }

  // The list alone: its own redraw, with the delete button's focus kept (and, if that button is gone, the focus stays
  // in the sheet rather than falling out of the dialog).
  function paintUpdates() {
    const box = el?.querySelector('.bld-ups-list');
    if (!box) return;
    const f = document.activeElement;
    const had = !!f && box.contains(f);
    const keep = had ? f.dataset?.uid : null;
    if (UP.id !== sel || UP.state === 'loading') box.innerHTML = `<p class="bld-ups-empty">${esc(T('build.ups.loading'))}</p>`;
    else if (UP.state === 'failed') box.innerHTML = `<p class="bld-ups-empty">${esc(T('build.ups.failed'))} <button type="button" class="bld-udel" data-act="ups-retry">${esc(T('common.retry'))}</button></p>`;
    else if (!UP.list.length) box.innerHTML = `<p class="bld-ups-empty">${esc(T('build.ups.empty'))}</p>`;
    else box.innerHTML = `<ol class="bld-ups">${UP.list.map(upItem).join('')}</ol>`;
    if (keep) box.querySelector(`[data-uid="${CSS.escape(keep)}"][data-act]`)?.focus({ preventScroll: true });
    if (had && !box.contains(document.activeElement)) el.querySelector('.bld-sheet')?.focus({ preventScroll: true });
  }

  // `quiet`: the list on screen stays while the new one comes (a poll, a sheet opened again); without one yet, it loads.
  async function loadUpdates(id, quiet) {
    if (!quiet || UP.id !== id || !UP.list) UP = { id, list: null, state: 'loading' };
    paintUpdates();
    const n = ++upSeq;
    const r = await api('GET', `v1/build/${id}/updates`);
    // Another sheet, a closed one, or a newer request (a sheet closed and opened again, a post): this answer is old.
    if (n !== upSeq || sel !== id) return;
    if (!r || r.error || !Array.isArray(r.updates)) {
      if (!UP.list) UP = { id, list: null, state: 'failed' };
    } else UP = { id, list: r.updates, state: 'ok' };
    paintUpdates();
  }

  // The composer's draft goes back in after a draw: the text, the status, the counter and, if it had the cursor, the cursor.
  function paintComposer(focus, caret) {
    const c = el?.querySelector('.bld-compose');
    if (!c) return;
    const d = draftOf(sel);
    const ta = c.querySelector('.bld-ta');
    if (ta.value !== d.text) ta.value = d.text;
    // While it posts the text can't change: what was sent is what gets cleared.
    ta.readOnly = posting;
    c.querySelectorAll('[data-ust]').forEach((b) => {
      const on = b.dataset.ust === d.status;
      b.setAttribute('aria-checked', String(on));
      b.tabIndex = on ? 0 : -1;
    });
    const n = d.text.length;
    c.querySelector('.bld-count').textContent = n >= MAX - 100 ? `${n}/${MAX}` : '';
    c.querySelector('.bld-count').classList.toggle('full', n >= MAX);
    const b = c.querySelector('[data-act=post-update]');
    b.disabled = posting || !d.text.trim();
    b.textContent = T(posting ? 'build.ups.posting' : 'build.ups.post');
    if (focus) {
      ta.focus({ preventScroll: !focusCompose });
      if (caret) ta.setSelectionRange(caret[0], caret[1], caret[2]);
      else ta.setSelectionRange(ta.value.length, ta.value.length);
    }
  }

  const upErr = (r, fail) => {
    if (r?.error !== 'feedback_banned') return errMsg(r, fail);
    const until = r.until && day(r.until);
    return until ? T('build.err.bannedUntil', { date: until }) : T('build.err.banned');
  };

  async function postUpdate() {
    const id = sel;
    if (!id || posting) return;
    const d = draftOf(id);
    const text = d.text.trim();
    if (!text) return;
    posting = true;
    paintComposer(false);
    const r = await api('POST', `v1/build/${id}/updates`, { status: d.status, body: text });
    posting = false;
    if (!r || r.error || !r.update) {
      const msg = upErr(r, 'build.toast.postFail');
      say(msg);
      if (sel === id) announce(msg);
      return paintComposer(false);
    }
    drafts[id] = { text: '', status: 'on_track' };
    saveDraft(id);
    const it = find(id);
    if (it) {
      it.lastUpdate = { status: r.update.status, body: r.update.body, at: r.update.at };
      it.updates = (it.updates || 0) + 1;
    }
    if (UP.id === id && UP.list) UP = { id, list: [r.update, ...UP.list.filter((x) => x.id !== r.update.id)], state: 'ok' };
    say(T('build.toast.posted'));
    if (sel === id) {
      // From the button (now off, as the field is empty): the cursor goes back to the field, for the next one.
      const f = document.activeElement;
      paintUpdates();
      paintComposer(!f || f === document.body || f.dataset?.act === 'post-update');
      announce(T('build.toast.posted'));
      // A list asked for before the post may come back without it: the server's list again.
      loadUpdates(id, true);
    }
    if (shown) render();
  }

  async function deleteUpdate(uid) {
    if (!uid || deleting) return;
    if (sureDel !== uid) {
      sureDel = uid;
      paintUpdates();
      clearTimeout(deleteUpdate.t);
      deleteUpdate.t = setTimeout(() => {
        sureDel = 0;
        paintUpdates();
      }, 3500);
      return;
    }
    clearTimeout(deleteUpdate.t);
    sureDel = 0;
    deleting = uid;
    paintUpdates();
    const id = sel;
    const r = await api('DELETE', `v1/build/${id}/updates/${uid}`);
    deleting = 0;
    // not_found: it was gone already (deleted from another window), which is what was asked.
    if (!r || (r.error && r.error !== 'not_found')) {
      const msg = upErr(r, 'build.toast.deleteFail');
      say(msg);
      if (sel === id) announce(msg);
      return paintUpdates();
    }
    if (UP.id === id && UP.list) UP = { id, list: UP.list.filter((x) => Number(x.id) !== uid), state: 'ok' };
    paintUpdates();
    say(T('build.toast.deleted'));
    if (sel === id) announce(T('build.toast.deleted'));
    loadBuild(true);
  }

  function sheetHTML() {
    const it = find(sel);
    if (!it) return '';
    const kind = kindOf(it);
    const stwEl = `<span class="bld-stw" data-s="${kind}">${ST[kind]}${esc(stw(kind))}</span>`;
    const code = kind === 'shipped' ? '' : `<span class="bld-code">TASK-${it.id}</span><span>·</span>`;
    const top = `${code}${stwEl}${it.mine ? `<span>· ${esc(T('build.sheet.yours'))}</span>` : ''}`;
    const ups = kind === 'build' || kind === 'review' ? updatesHTML(it) : '';
    const { inner, foot } = it.mine && kind !== 'shipped' ? (kind === 'build' ? mineSheet(it, ups) : otherSheet(it, kind, ups)) : kind === 'open' ? openSheet(it) : otherSheet(it, kind, ups);
    const head = `<h2>${esc(it.title)}</h2>${it.why ? `<p class="bld-why">${esc(it.why)}</p>` : ''}`;
    return (
      `<div class="bld-scrim" data-close><div class="bld-sheet" role="dialog" aria-modal="true" aria-label="${esc(it.title)}" tabindex="-1"><div class="bld-sh-top">${top}<button class="bld-x" type="button" data-close aria-label="${esc(T('common.close'))}">${ICON.x}</button></div>` +
      `<div class="bld-sh-in">${head}${inner}</div>${foot ? `<div class="bld-foot">${foot}</div>` : ''}</div></div>`
    );
  }

  // The one loud moment: your task is merged. A task Atalay marked shipped by hand has no pull request, so no merge counted
  // and no Merge Shark came with it: the same moment, without the badge.
  function rewardHTML() {
    const it = find(reward);
    if (!it) return '';
    const pr = hasPr(it);
    const merges = B.me?.merges || 1;
    const tier = merges >= 25 ? 4 : merges >= 10 ? 3 : merges >= 3 ? 2 : 1;
    const metal = ['', 'bronze', 'silver', 'gold', 'diamond'][tier];
    return (
      `<div class="bld-scrim"><div class="bld-reward" role="dialog" aria-label="${esc(T(pr ? 'build.reward.aria' : 'build.reward.shippedAria'))}"><canvas class="bld-fire" aria-hidden="true"></canvas>` +
      `<p class="bld-lbl">${esc(T(pr ? 'build.reward.label' : 'build.reward.shippedLabel', { id: it.id }))}</p><h2>${esc(it.title)}</h2>` +
      (pr
        ? `<span class="bld-shark">${window.BadgeArt ? BadgeArt.svg('shark', tier, 96) : ''}</span>` +
          `<div class="bld-badge-name">${esc(T('build.reward.badge', { metal: T(`build.metal.${metal}`) }))}</div>`
        : '') +
      `<p>${esc(T(pr ? 'build.reward.body' : 'build.reward.shippedBody'))}</p>` +
      `<div class="bld-acts">${hasPr(it) ? `<a class="bld-btn" href="${prLink(it)}" target="_blank" rel="noopener noreferrer">${esc(T('build.reward.github'))}</a>` : ''}<button class="bld-btn primary" type="button" data-close>${esc(T('build.reward.nice'))}</button></div></div></div>`
    );
  }

  // The sheet and the reward sit over the panel, outside the page that scrolls.
  function paintLayer() {
    const layer = el?.querySelector('.bld-layer');
    if (!layer) return;
    const html = B && !buildGone ? (reward ? rewardHTML() : sel ? sheetHTML() : '') : '';
    if (html === layerHTML) return;
    layerHTML = html;
    // A sheet drawn again over itself keeps its scroll, what's being typed (and the field's size) and where the focus was.
    const was = layer.querySelector('.bld-sh-in');
    const same = !!was && paintedSel === sel && !reward;
    const keepTop = same ? was.scrollTop : 0;
    const f = same && layer.contains(document.activeElement) ? document.activeElement : null;
    const ta = f?.classList.contains('bld-ta') ? f : null;
    const caret = ta ? [ta.selectionStart, ta.selectionEnd, ta.selectionDirection] : null;
    const oldTa = same ? layer.querySelector('.bld-ta') : null;
    const taBox = oldTa && { h: oldTa.style.height, top: oldTa.scrollTop };
    const focusQ = f && !ta ? focusSel(f) : null;
    stopFire();
    stopFire = () => {};
    // Over a sheet that is already open, a new one doesn't animate in again.
    layer.innerHTML = layer.firstChild && html ? html.replace('class="bld-scrim"', 'class="bld-scrim still"') : html;
    if (!html) return;
    const c = layer.querySelector('canvas.bld-fire');
    if (c && window.Fire && !matchMedia('(prefers-reduced-motion: reduce)').matches) stopFire = Fire.burn(c, { reach: [80, 0, 0], scale: 10, life: 2000, look: 'orange' });
    paintedSel = reward ? 0 : sel;
    const sheet = layer.querySelector('.bld-sheet');
    if (sheet && !reward) {
      paintUpdates();
      const nta = layer.querySelector('.bld-ta');
      if (nta && taBox) nta.style.height = taBox.h;
      paintComposer(!!ta || focusCompose, caret);
      if (nta && taBox) nta.scrollTop = taBox.top;
      layer.querySelector('.bld-sh-in').scrollTop = keepTop;
      if (focusCompose && nta) nta.scrollIntoView({ block: 'nearest' });
      if (!layer.querySelector('.bld-ta:focus')) {
        const back = focusQ && layer.querySelector(focusQ);
        if (back && !back.disabled) back.focus({ preventScroll: true });
        else sheet.focus({ preventScroll: true });
      }
    } else sheet?.focus({ preventScroll: true });
    focusCompose = false;
  }
  // The same control in the sheet drawn again: by what it does (its data-*), the close button by its class.
  function focusSel(n) {
    if (n.classList.contains('bld-x')) return '.bld-x';
    const q = ['act', 'ust', 'tick', 'uid', 'sel', 'pp', 'text']
      .filter((k) => n.dataset?.[k] != null)
      .map((k) => `[data-${k}="${CSS.escape(n.dataset[k])}"]`)
      .join('');
    return q ? n.tagName.toLowerCase() + q : null;
  }

  function pick(id) {
    const was = sel;
    sel = id;
    sureBack = false;
    sureDel = 0;
    paintLayer();
    // Every time a sheet opens (the same one too): what it shows stays while the newest comes, and one that failed or
    // was closed before its answer came loads again.
    const it = id && B ? find(id) : null;
    if (it && (B.building.includes(it) || B.review.includes(it))) loadUpdates(id, true);
    // A sheet closed: the focus goes back to its card (the board may have been drawn again since it opened).
    if (!id && was) el.querySelector(`.rm-body [data-sel="${was}"]`)?.focus({ preventScroll: true });
  }

  // A press on the people box (or "Vote on what's next"): the column comes into view and says it's the one.
  function jump(key) {
    const col = el?.querySelector(`.bld-col[data-s=${key}]`);
    if (!col) return;
    col.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'nearest', inline: 'nearest' });
    (col.querySelector('.bld-card, .rm-opt') || col).focus?.({ preventScroll: true });
    col.classList.remove('flash');
    void col.offsetWidth;
    col.classList.add('flash');
    setTimeout(() => col.classList.remove('flash'), 1400);
  }


  // A button of the sheet: one request, then the board as the server has it now.
  async function call(method, path, fail, ok) {
    if (working) return;
    working = true;
    layerHTML = null;
    paintLayer();
    const r = await api(method, path, method === 'POST' ? {} : undefined);
    working = false;
    if (!r || r.error) say(errMsg(r, fail));
    else if (ok) say(ok);
    await loadBuild(true);
    layerHTML = null;
    paintLayer();
  }

  function connectGithub() {
    if (!window.Account?.github) return say(T('build.gh.unavailable'));
    window.Account.github();
    // The sign-in finishes in the browser: the board looks again until the account has GitHub.
    clearInterval(ghTimer);
    const until = Date.now() + 10 * 60_000;
    ghTimer = setInterval(async () => {
      if (Date.now() > until || !shown) return clearInterval(ghTimer);
      await loadBuild();
      if (B?.me?.github) {
        clearInterval(ghTimer);
        say(T('build.gh.connected'));
      }
    }, 3000);
  }

  async function copy(text) {
    try {
      await navigator.clipboard.writeText(text);
      say(text.length > 40 ? T('build.copiedClip') : T('build.copied', { text }));
    } catch {
      say(T('build.copyFail'));
    }
  }

  function onClick(e) {
    const opt = e.target.closest('.rm-opt');
    if (opt) return vote(Number(opt.dataset.id));
    const pp = e.target.closest('[data-pp]');
    if (pp) return window.Cloud?.openProfile({ id: pp.dataset.pp, from: 'roadmap', picEl: pp.querySelector('.bld-av') });
    const a = e.target.closest('[data-act]')?.dataset;
    if (a?.act === 'idea') return window.Cloud?.openFeedback();
    const j = e.target.closest('[data-jump]');
    if (j) return jump(j.dataset.jump);
    if (a?.act === 'ask') return call('POST', `v1/build/${sel}/ask`, 'build.toast.askFail', T('build.toast.asked'));
    if (a?.act === 'unask') return call('DELETE', `v1/build/${sel}/ask`, 'build.toast.unaskFail');
    if (a?.act === 'extend') return call('POST', `v1/build/${B.me.task.id}/extend`, 'build.toast.extendFail', T('build.toast.extended'));
    if (a?.act === 'follow') {
      const it = find(sel);
      return call(it?.following ? 'DELETE' : 'POST', `v1/build/${sel}/follow`, 'build.toast.followFail');
    }
    if (a?.act === 'back') {
      const id = B.me.task?.id;
      if (!id) return;
      // A first tap asks again, a second one gives it back: it can't be undone.
      if (!sureBack) {
        sureBack = true;
        layerHTML = null;
        paintLayer();
        clearTimeout(onClick.t);
        onClick.t = setTimeout(() => {
          sureBack = false;
          layerHTML = null;
          paintLayer();
        }, 3500);
        return;
      }
      sureBack = false;
      sel = 0;
      return call('POST', `v1/build/${id}/give-back`, 'build.toast.backFail', T('build.toast.back'));
    }
    if (a?.act === 'compose' && B?.me?.task) {
      focusCompose = true;
      layerHTML = null;
      return pick(B.me.task.id);
    }
    if (a?.act === 'post-update') return postUpdate();
    if (a?.act === 'del-update') return deleteUpdate(Number(e.target.closest('[data-uid]').dataset.uid));
    if (a?.act === 'ups-retry') return loadUpdates(sel);
    const st = e.target.closest('[data-ust]');
    if (st) {
      draftOf(sel).status = hk(st.dataset.ust);
      saveDraft(sel);
      return paintComposer(false);
    }
    if (a?.act === 'connect') return connectGithub();
    if (a?.act === 'copy') return copy(e.target.closest('[data-text]').dataset.text);
    const c = e.target.closest('[data-close]');
    if (c && (c === e.target || e.target.closest('button[data-close]'))) return reward ? closeReward() : pick(0);
    const card = e.target.closest('[data-sel]');
    if (card) return pick(Number(card.dataset.sel));
  }

  // "Done when" ticks are the person's own notes to themselves, kept here.
  // The composer: the draft is kept as it's typed; Cmd/Ctrl+Enter posts; the arrows move through the three statuses.
  function onInput(e) {
    if (!e.target.classList?.contains('bld-ta') || !sel) return;
    const d = draftOf(sel);
    const was = d.text.length;
    d.text = e.target.value;
    saveDraft(sel);
    paintComposer(false);
    // The field stops taking text at the limit: said once, as the counter can't be heard.
    if (d.text.length >= MAX && was < MAX) announce(T('build.ups.max', { count: MAX }));
  }
  function onKey(e) {
    if (e.target.classList?.contains('bld-ta') && e.key === 'Enter' && (e.metaKey || e.ctrlKey) && !e.isComposing) {
      // Taken here, so it isn't the app's own ⌘Return (Full Screen) or anything after it.
      e.preventDefault();
      e.stopPropagation();
      return postUpdate();
    }
    const b = e.target.closest?.('[data-ust]');
    if (b && ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      const i = SEG.indexOf(b.dataset.ust) + (e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : SEG.length - 1);
      draftOf(sel).status = SEG[i % SEG.length];
      saveDraft(sel);
      paintComposer(false);
      el.querySelector(`[data-ust="${draftOf(sel).status}"]`)?.focus();
    }
  }

  function onChange(e) {
    const k = e.target.dataset?.tick;
    if (k == null || !sel) return;
    const on = new Set(ticked(sel));
    if (e.target.checked) on.add(Number(k));
    else on.delete(Number(k));
    store(doneKey(sel), JSON.stringify([...on]));
  }

  // cloud.js makes the view (with the others of the activity bar) and opens it.
  function mount(view) {
    el = view;
    el.innerHTML =
      `<section class="panel cv-rm"><header><span class="tag">${esc(T('roadmap.tag'))}</span><span class="meta">${esc(T('roadmap.meta.vote'))}</span></header>` +
      '<div class="body rm-body"></div><div class="bld-layer"></div></section>';
    el.addEventListener('click', onClick);
    el.addEventListener('error', (e) => e.target.matches?.('.bld-av img') && e.target.remove(), true);
    el.addEventListener('change', onChange);
    el.addEventListener('input', onInput);
    el.addEventListener('keydown', onKey);
    // Esc closes the reward or the sheet, and only that: cloud.js's Esc (on window, after this one) would also leave
    // the page for the dashboard.
    document.addEventListener('keydown', (e) => {
      if (e.key !== 'Escape' || !shown || !(reward || sel)) return;
      e.stopPropagation();
      // An Esc that ends a Japanese/Chinese input's composition is the keyboard's own, not ours.
      if (e.isComposing) return;
      // In the composer with something typed, a first Esc only leaves the field (the text stays, as a draft does), to the
      // sheet itself so the focus stays in the dialog; a second closes.
      const f = document.activeElement;
      if (!reward && f?.classList?.contains('bld-ta') && f.value.trim()) return el.querySelector('.bld-sheet')?.focus({ preventScroll: true });
      if (reward) closeReward();
      else pick(0);
    });
  }

  function show() {
    shown = true;
    if (R) store('roadmap.seen', String(R.round.n));
    render();
    badge();
    load().then(() => {
      if (R) store('roadmap.seen', String(R.round.n));
      badge();
    });
    loadBuild();
    clearInterval(timer);
    timer = setInterval(() => {
      load();
      loadBuild();
    }, 30_000);
  }

  function hide() {
    if (!shown) return;
    shown = false;
    clearInterval(timer);
    timer = setInterval(load, 600_000);
  }

  // A new round, an item moved on (the admin page), or the line back after it was down: the Roadmap again. A task
  // asked for, given, built or merged (the Build board) comes as its own event.
  window.Social?.on((ev) => {
    if (ev.type === 'roadmap' || ev.type === 'hello') load();
    if (ev.type === 'build' || ev.type === 'hello') loadBuild();
  });
  setTimeout(load, 1500);
  setTimeout(loadBuild, 1800);
  timer = setInterval(load, 600_000);

  return { mount, show, hide, load };
})();

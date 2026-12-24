'use strict';

// The dashboard's small panels, laid out as you like: the right column's (research.feed, notes.pad, files.heat,
// tool.mix) and the bottom row's (session.log, workers, spend.ledger, your.call).
//   move     drag a panel by its strip: to another place in its column or row, or over to the other one
//   hide     the "–" on its strip; the top bar's panels menu brings it back (and resets the whole layout)
//   size     drag the lines between panels, and between the map and the right column, the bottom row and the sessions
//            list; a double-click on a line gives it its own size back
// The layout is kept in this page's storage (radar.layout) and set again on every load. A hidden panel isn't drawn
// (app.js asks `visible`), so hiding one also saves its work. Narrow windows (one column) keep the page's own layout.
// Settings sync (account.js) carries it to the account's other computers as one value (`layout.dashboard`): the sizes
// are kept as shares of the window (0 to 1), not pixels, so a laptop's layout fits a big screen; export() gives it,
// import() sets one from another computer live, and a change here says so with the `layoutchange` event.
window.PanelLayout = (() => {
  const KEY = 'radar.layout';
  const AREAS = {
    right: { el: () => document.getElementById('right'), axis: 'y', ids: ['p-research', 'p-notes', 'p-files', 'p-mix'] },
    bottom: { el: () => document.getElementById('bottom'), axis: 'x', ids: ['p-log', 'p-workers', 'p-spend', 'p-call'] },
  };
  // Each panel's share of its column or row as the page has it (style.css); tool.mix takes what it needs.
  const DEFAULT_GROW = { 'p-research': 1.35, 'p-notes': 1.2, 'p-files': 1, 'p-mix': 0, 'p-log': 1.6, 'p-workers': 1, 'p-spend': 0.95, 'p-call': 1 };
  const ALL = [...AREAS.right.ids, ...AREAS.bottom.ids];
  const MIN_PANEL = 60;
  const app = document.getElementById('app');
  const panel = (id) => document.getElementById(id);
  const nameOf = (id) => panel(id)?.querySelector(':scope > header .tag')?.textContent.trim() || id;
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);

  // ---------- the layout kept ----------
  // v2: the three sizes are shares of the page (#app): the right column's and the chats list's of its width, the bottom
  // row's of its height. v1 kept pixels: they are turned into shares once, against the page as it is now.
  const fresh = () => ({ v: 2, right: [...AREAS.right.ids], bottom: [...AREAS.bottom.ids], hidden: [], grow: {}, rightW: null, bottomH: null, sessW: null, dock: 'home' });
  const pageSize = () => {
    const r = app.getBoundingClientRect();
    return { w: r.width > 0 ? r.width : innerWidth || 1, h: r.height > 0 ? r.height : innerHeight || 1 };
  };
  const share = (n, whole) => {
    n = Number(n);
    return n > 0 && whole > 0 ? Math.min(0.9, Math.max(0.05, n / whole)) : null;
  };
  // Whatever was kept or came from another computer, as a layout this build can draw.
  function sanitize(s) {
    const L = fresh();
    if (!s || typeof s !== 'object' || (s.v !== 1 && s.v !== 2)) return L;
    // Every known panel once, where it was put; a panel this build doesn't know is dropped. A new one goes home, to its
    // place there: right after the panel the page has before it (notes.pad under research.feed), or first.
    const seen = new Set();
    for (const a of ['right', 'bottom']) {
      L[a] = (Array.isArray(s[a]) ? s[a] : []).filter((id) => ALL.includes(id) && !seen.has(id) && seen.add(id));
    }
    for (const a of ['right', 'bottom']) {
      AREAS[a].ids.forEach((id, i) => {
        if (seen.has(id)) return;
        const before = AREAS[a].ids.slice(0, i).reverse().find((p) => L[a].includes(p));
        L[a].splice(before ? L[a].indexOf(before) + 1 : 0, 0, id);
        seen.add(id);
      });
    }
    L.hidden = (Array.isArray(s.hidden) ? s.hidden : []).filter((id) => ALL.includes(id));
    if (s.grow && typeof s.grow === 'object') for (const [id, g] of Object.entries(s.grow)) if (ALL.includes(id) && g > 0) L.grow[id] = g;
    if (s.v === 2) {
      for (const k of ['rightW', 'bottomH', 'sessW']) L[k] = Number(s[k]) > 0 && Number(s[k]) <= 1 ? Number(s[k]) : null;
    } else {
      const { w, h } = pageSize();
      L.rightW = share(s.rightW, w);
      L.sessW = share(s.sessW, w);
      L.bottomH = share(s.bottomH, h);
    }
    // Where the chats list docks: its place beside the activity bar, or the window's left edge (only this computer's;
    // account.js syncs it as its own setting, layout.chatsDock).
    L.dock = s.dock === 'edge' ? 'edge' : 'home';
    return L;
  }
  function load() {
    let s = null;
    try {
      s = JSON.parse(localStorage.getItem(KEY) || 'null');
    } catch {}
    return sanitize(s);
  }
  let L = load();
  let saveTimer = 0;
  let quiet = false; // a layout set from another computer isn't announced back
  function persist() {
    try {
      localStorage.setItem(KEY, JSON.stringify(L));
    } catch {}
  }
  function save() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      persist();
      if (!quiet) window.dispatchEvent(new CustomEvent('layoutchange'));
    }, 150);
  }
  persist(); // an old layout is kept as v2 from now on
  // The panels' shares of their column or row, as shares of it (their sum is 1), for another computer.
  function shares() {
    const g = {};
    for (const a of ['right', 'bottom']) {
      const have = L[a].filter((id) => L.grow[id] > 0);
      let sum = have.reduce((t, id) => t + L.grow[id], 0);
      // Shares that came from another computer (summing to 1 already) go back out as they came: dividing them again
      // could move a rounded digit, and the two computers would keep sending each other a "new" layout.
      if (Math.abs(sum - 1) < 0.001) sum = 1;
      if (sum > 0) for (const id of have) g[id] = Math.round((L.grow[id] / sum) * 10000) / 10000;
    }
    return g;
  }
  const sameLayout = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  function exported() {
    const out = { v: 2, right: [...L.right], bottom: [...L.bottom], hidden: [...L.hidden], grow: shares(), rightW: L.rightW, bottomH: L.bottomH, sessW: L.sessW };
    // The page's own layout (nothing moved, hidden or sized) is no layout: another computer keeps its own then.
    // The dock isn't in it: an older build would drop it and send the layout back without it.
    const { dock, ...plain } = fresh();
    return sameLayout(out, { ...plain, grow: {} }) ? null : out;
  }
  let waiting = null; // a layout that came while a line or a panel was being dragged
  const areaOf = (id) => (L.right.includes(id) ? 'right' : 'bottom');
  const isHidden = (id) => L.hidden.includes(id);

  // ---------- applying it ----------
  function flexOf(id, area) {
    const g = L.grow[id];
    if (g > 0) return `${g} 1 0px`;
    const d = DEFAULT_GROW[id];
    // tool.mix's own height only makes sense in the column; in the row it takes a share like the rest.
    if (!d) return area === 'right' ? '0 0 auto' : '1 1 0px';
    return `${d} 1 0px`;
  }

  function apply() {
    for (const a of ['right', 'bottom']) {
      const box = AREAS[a].el();
      if (!box) continue;
      box.querySelectorAll(':scope > .pl-sash').forEach((s) => s.remove());
      // Only a panel out of its place moves: moving one loses where its list was scrolled to.
      // A child that isn't a panel (the Orbited card, wrapped.js) is stepped over: no panel moves because of it.
      const panelFrom = (el) => { while (el && !el.classList.contains('panel')) el = el.nextElementSibling; return el; };
      let cursor = panelFrom(box.firstElementChild);
      for (const id of L[a]) {
        const p = panel(id);
        if (!p) continue;
        if (p === cursor) cursor = panelFrom(cursor.nextElementSibling);
        else box.insertBefore(p, cursor);
      }
      let prev = null;
      for (const id of L[a]) {
        const p = panel(id);
        if (!p) continue;
        p.classList.add('pl-panel');
        const hide = isHidden(id);
        p.classList.toggle('pl-hidden', hide);
        p.style.flex = flexOf(id, a);
        if (hide) continue;
        if (prev) {
          const s = document.createElement('div');
          s.className = `pl-sash ${AREAS[a].axis}`;
          s.dataset.a = prev;
          s.dataset.b = id;
          s.title = t('layout.sash.title');
          box.insertBefore(s, p);
        }
        prev = id;
      }
      app.classList.toggle(`no-${a}`, !prev);
    }
    applyGrid();
    menuPaint();
    window.Wrapped?.place?.();          // the card goes back under research.feed, whatever was moved or hidden
  }

  // The page's parts' sizes only (while a line between them is dragged).
  function applyGrid() {
    const { w, h } = pageSize();
    app.classList.toggle('lay-w', !!(L.rightW || L.sessW));
    app.classList.toggle('lay-h', !!L.bottomH);
    app.classList.toggle('chats-edge', L.dock === 'edge');
    app.style.setProperty('--lay-right', L.rightW ? `${Math.round(L.rightW * w)}px` : '');
    app.style.setProperty('--lay-sess', L.sessW ? `${Math.round(L.sessW * w)}px` : '');
    app.style.setProperty('--lay-bottom', L.bottomH ? `${Math.round(L.bottomH * h)}px` : '');
    if (!L.rightW) app.style.removeProperty('--lay-right');
    if (!L.sessW) app.style.removeProperty('--lay-sess');
    if (!L.bottomH) app.style.removeProperty('--lay-bottom');
    placeGridSashes();
  }

  // ---------- the strip's hide button ----------
  for (const id of ALL) {
    const h = panel(id)?.querySelector(':scope > header');
    if (!h || h.querySelector('.pl-btn')) continue;
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'pl-btn';
    b.title = t('layout.hide.title');
    b.textContent = '–';
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      setHidden(id, true);
    });
    h.appendChild(b);
    h.title = t('layout.move.title');
  }

  function setDock(where, fromAccount) {
    where = where === 'edge' ? 'edge' : 'home';
    if (where === L.dock) return true;
    L.dock = where;
    apply();
    if (fromAccount) persist();
    else save();
    return true;
  }

  function setHidden(id, hide) {
    L.hidden = L.hidden.filter((x) => x !== id);
    if (hide) L.hidden.push(id);
    apply();
    save();
    // What it missed while hidden.
    if (!hide && typeof renderAll === 'function') renderAll();
  }

  // ---------- sizing: the lines between panels ----------
  const narrow = () => matchMedia('(max-width: 920px)').matches;
  let drag = null;

  function onSashDown(e) {
    const s = e.target.closest('.pl-sash');
    if (!s || e.button !== 0) return;
    e.preventDefault();
    const box = s.parentElement;
    const a = box.id === 'right' ? 'right' : 'bottom';
    const axis = AREAS[a].axis;
    const size = (el) => (axis === 'y' ? el.getBoundingClientRect().height : el.getBoundingClientRect().width);
    // Every panel there takes its share as it is now, so moving this line moves nothing else.
    const shown = L[a].filter((id) => !isHidden(id) && panel(id));
    for (const id of shown) L.grow[id] = Math.max(1, size(panel(id)));
    for (const id of shown) panel(id).style.flex = flexOf(id, a);
    drag = { kind: 'sash', axis, A: s.dataset.a, B: s.dataset.b, start: axis === 'y' ? e.clientY : e.clientX, a0: L.grow[s.dataset.a], b0: L.grow[s.dataset.b], a };
    s.setPointerCapture(e.pointerId);
    s.classList.add('on');
    app.classList.add('pl-sizing', axis === 'y' ? 'pl-rows' : 'pl-cols');
  }

  function onSashMove(e) {
    if (!drag || drag.kind !== 'sash') return;
    const now = drag.axis === 'y' ? e.clientY : e.clientX;
    const total = drag.a0 + drag.b0;
    const a = Math.max(MIN_PANEL, Math.min(total - MIN_PANEL, drag.a0 + (now - drag.start)));
    L.grow[drag.A] = a;
    L.grow[drag.B] = total - a;
    panel(drag.A).style.flex = flexOf(drag.A, drag.a);
    panel(drag.B).style.flex = flexOf(drag.B, drag.a);
  }

  function endDrag() {
    if (!drag) return;
    document.querySelectorAll('.pl-sash.on, .pl-gsash.on').forEach((s) => s.classList.remove('on'));
    app.classList.remove('pl-sizing', 'pl-rows', 'pl-cols');
    drag = null;
    placeGridSashes();
    save();
    if (waiting) setTimeout(() => importLayout(waiting.v), 0);
  }

  app.addEventListener('pointerdown', onSashDown);
  addEventListener('pointermove', (e) => {
    if (!drag) return;
    if (drag.kind === 'sash') onSashMove(e);
    else if (drag.kind === 'grid') onGridMove(e);
    else if (drag.kind === 'move') onMoveMove(e);
    else if (drag.kind === 'dock') onDockMove(e);
  });
  addEventListener('pointerup', (e) => {
    if (drag && drag.kind === 'move') return onMoveEnd(e, false);
    if (drag && drag.kind === 'dock') return onDockEnd(false);
    endDrag();
  });
  addEventListener('pointercancel', () => {
    if (drag && drag.kind === 'move') return onMoveEnd(null, true);
    if (drag && drag.kind === 'dock') return onDockEnd(true);
    endDrag();
  });
  app.addEventListener('dblclick', (e) => {
    const s = e.target.closest('.pl-sash');
    if (!s) return;
    const a = s.parentElement.id === 'right' ? 'right' : 'bottom';
    // Back to their own shares: every panel there, as the page has them.
    for (const id of L[a]) delete L.grow[id];
    apply();
    save();
  });

  // ---------- sizing: the right column's width, the bottom row's height, the sessions list's width ----------
  // Lines over the gaps between the page's parts, placed from where those parts are.
  const grid = {};
  for (const [k, title] of [['right', t('layout.grid.right')], ['bottom', t('layout.grid.bottom')], ['sess', t('layout.grid.sess')]]) {
    const g = document.createElement('div');
    g.className = `pl-gsash ${k === 'bottom' ? 'y' : 'x'}`;
    g.dataset.k = k;
    g.title = `${title} · ${t('layout.grid.reset')}`;
    document.body.appendChild(g);
    grid[k] = g;
    g.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      g.setPointerCapture(e.pointerId);
      g.classList.add('on');
      drag = { kind: 'grid', k };
      app.classList.add('pl-sizing', k === 'bottom' ? 'pl-rows' : 'pl-cols');
    });
    g.addEventListener('dblclick', () => {
      L[k === 'right' ? 'rightW' : k === 'bottom' ? 'bottomH' : 'sessW'] = null;
      apply();
      save();
    });
  }

  function onGridMove(e) {
    const r = app.getBoundingClientRect();
    const pad = 8; // #app's padding
    // Worked out in pixels as before, kept as shares of the page.
    if (drag.k === 'right') {
      // What sits left of the map: the chats list, or the activity bar when the list is docked at the edge.
      const left = document.getElementById(L.dock === 'edge' ? 'activity' : 'chats').getBoundingClientRect();
      L.rightW = share(Math.max(200, Math.min(r.right - pad - e.clientX - 4, r.right - left.right - 320)), r.width);
    } else if (drag.k === 'bottom') {
      const top = document.getElementById('mapwrap').getBoundingClientRect();
      L.bottomH = share(Math.max(90, Math.min(r.bottom - pad - 22 - 8 - e.clientY - 4, r.bottom - top.top - 22 - 8 - 160)), r.height);
    } else {
      const s = document.getElementById('chats').getBoundingClientRect();
      // At the edge the list reaches over #app's padding: its column starts that much further in.
      const start = s.left + (L.dock === 'edge' ? pad : 0);
      L.sessW = share(Math.max(180, Math.min(e.clientX - start - 4, r.width * 0.45)), r.width);
    }
    applyGrid();
  }

  function placeGridSashes() {
    const off = narrow() || app.classList.contains('cloud-mode') || app.classList.contains('git-mode');
    const rect = (id) => {
      const el = document.getElementById(id);
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return r.width > 0 && r.height > 0 ? r : null;
    };
    const ses = rect('chats'), map = rect('mapwrap'), right = rect('right'), bottom = rect('bottom');
    // The chats list's line: before the map, or before the activity bar when the list is docked at the edge.
    const after = L.dock === 'edge' ? rect('activity') : map;
    const put = (g, box) => {
      g.hidden = off || !box;
      if (g.hidden) return;
      Object.assign(g.style, { left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px` });
    };
    put(grid.right, map && right ? { x: map.right, y: right.top, w: right.left - map.right, h: right.height } : null);
    put(grid.bottom, map && bottom ? { x: bottom.left, y: map.bottom, w: bottom.width, h: bottom.top - map.bottom } : null);
    put(grid.sess, ses && after ? { x: ses.right, y: ses.top, w: after.left - ses.right, h: ses.height } : null);
  }
  const ro = new ResizeObserver(() => placeGridSashes());
  for (const id of ['chats', 'mapwrap', 'right', 'bottom']) {
    const el = document.getElementById(id);
    if (el) ro.observe(el);
  }
  // The sizes are shares of the page: a resized window draws them again.
  addEventListener('resize', () => {
    if (L.rightW || L.sessW || L.bottomH) applyGrid();
    else placeGridSashes();
  });
  // The activity bar's views hide the dashboard's parts: the lines go with them.
  new MutationObserver(placeGridSashes).observe(app, { attributes: true, attributeFilter: ['class'] });

  // ---------- moving: a panel by its strip ----------
  let pending = null;
  app.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || narrow()) return;
    const h = e.target.closest('.pl-panel > header');
    if (!h || e.target.closest('button, a, input, select, .pl-btn')) return;
    pending = { id: h.parentElement.id, x: e.clientX, y: e.clientY, pointer: e.pointerId };
  });
  addEventListener('pointermove', (e) => {
    if (!pending || drag) return;
    if (Math.hypot(e.clientX - pending.x, e.clientY - pending.y) < 6) return;
    startMove(pending.id, e);
    pending = null;
  });
  addEventListener('pointerup', () => (pending = null));

  function startMove(id, e) {
    const p = panel(id);
    const r = p.getBoundingClientRect();
    const ghost = document.createElement('div');
    ghost.className = 'pl-ghost';
    ghost.innerHTML = `<span class="tag"></span>`;
    ghost.querySelector('.tag').textContent = nameOf(id);
    Object.assign(ghost.style, { width: `${Math.min(r.width, 320)}px`, height: `${Math.min(r.height, 160)}px` });
    document.body.appendChild(ghost);
    const ph = document.createElement('div');
    ph.className = 'pl-ph';
    ph.style.flex = p.style.flex;
    p.parentElement.insertBefore(ph, p);
    p.classList.add('pl-dragging');
    drag = { kind: 'move', id, ghost, ph, dx: Math.min(e.clientX - r.left, 300), dy: Math.min(e.clientY - r.top, 12) };
    app.classList.add('pl-moving');
    // An empty column or row takes a panel again while one moves.
    app.classList.remove('no-right', 'no-bottom');
    onMoveMove(e);
  }

  function onMoveMove(e) {
    const { ghost, ph } = drag;
    ghost.style.transform = `translate(${e.clientX - drag.dx}px, ${e.clientY - drag.dy}px)`;
    // The column or row under the pointer, else the nearer one.
    let best = null, dist = Infinity;
    for (const a of ['right', 'bottom']) {
      const box = AREAS[a].el();
      const r = box.getBoundingClientRect();
      const dx = Math.max(r.left - e.clientX, 0, e.clientX - r.right);
      const dy = Math.max(r.top - e.clientY, 0, e.clientY - r.bottom);
      const d = Math.hypot(dx, dy);
      if (d < dist) (dist = d), (best = a);
    }
    const box = AREAS[best].el();
    const axis = AREAS[best].axis;
    const others = [...box.children].filter((c) => c.classList.contains('pl-panel') && !c.classList.contains('pl-hidden') && !c.classList.contains('pl-dragging'));
    let before = null;
    for (const c of others) {
      const r = c.getBoundingClientRect();
      if ((axis === 'y' ? e.clientY < r.top + r.height / 2 : e.clientX < r.left + r.width / 2)) {
        before = c;
        break;
      }
    }
    if (before) {
      if (ph.nextSibling !== before || ph.parentElement !== box) box.insertBefore(ph, before);
    } else if (ph.parentElement !== box || ph !== box.lastElementChild) box.appendChild(ph);
    ph.style.flex = '1 1 0px';
    document.querySelectorAll('.pl-drop').forEach((x) => x.classList.toggle('pl-drop', x === box));
    box.classList.add('pl-drop');
  }

  function onMoveEnd(_e, cancel) {
    const { id, ghost, ph } = drag;
    const p = panel(id);
    ghost.remove();
    if (!cancel) {
      const box = ph.parentElement;
      const to = box.id === 'right' ? 'right' : 'bottom';
      const from = areaOf(id);
      box.insertBefore(p, ph);
      // The new order, from where the panels are now (hidden ones keep their places).
      for (const a of ['right', 'bottom']) {
        L[a] = [...AREAS[a].el().children].filter((c) => c.classList.contains('pl-panel')).map((c) => c.id);
      }
      // Over to the other one: it takes an even share there (the others' average, when they were sized).
      if (from !== to) {
        delete L.grow[id];
        const gs = L[to].filter((x) => x !== id && L.grow[x] > 0).map((x) => L.grow[x]);
        if (gs.length) L.grow[id] = gs.reduce((t, g) => t + g, 0) / gs.length;
      }
    }
    ph.remove();
    p.classList.remove('pl-dragging');
    document.querySelectorAll('.pl-drop').forEach((x) => x.classList.remove('pl-drop'));
    app.classList.remove('pl-moving');
    drag = null;
    apply();
    if (!cancel) save();
    if (waiting) setTimeout(() => importLayout(waiting.v), 0);
  }
  addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (drag && drag.kind === 'move') {
      e.stopImmediatePropagation();
      onMoveEnd(null, true);
    } else if (drag && drag.kind === 'dock') {
      e.stopImmediatePropagation();
      dockCancel();
    } else if (menu) {
      e.stopImmediatePropagation();
      closeMenu();
    }
  }, true);

  // ---------- docking: the chats list, by its strip ----------
  // Pressed on the list's tag and moved: a ghost follows the pointer and
  // a box shows where the list will dock: near the window's left edge, at the edge (as in the first versions); anywhere
  // else, its own place beside the activity bar. Dropping docks it there; Escape leaves it where it was.
  const EDGE_ZONE = 72;
  let dockPending = null;
  app.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || narrow() || drag) return;
    if (!e.target.closest('#chats-tag')) return;
    dockPending = { x: e.clientX, y: e.clientY };
  });
  // No text is selected while the list is pressed or dragged (WebKit starts a selection from the press).
  document.addEventListener('selectstart', (e) => {
    if (dockPending || (drag && drag.kind === 'dock')) e.preventDefault();
  });
  addEventListener('pointermove', (e) => {
    if (!dockPending || drag) return;
    // The button isn't held (its release went elsewhere: another window, a dialog): no drag.
    if (!(e.buttons & 1)) return void (dockPending = null);
    if (Math.hypot(e.clientX - dockPending.x, e.clientY - dockPending.y) < 6) return;
    dockPending = null;
    startDock(e);
  });
  addEventListener('pointerup', () => (dockPending = null));

  function startDock(e) {
    getSelection()?.removeAllRanges();
    const r = document.getElementById('chats').getBoundingClientRect();
    const ghost = document.createElement('div');
    ghost.className = 'pl-ghost';
    ghost.innerHTML = `<span class="tag"></span>`;
    ghost.querySelector('.tag').textContent = document.getElementById('chats-tag')?.textContent.trim() || 'chats';
    Object.assign(ghost.style, { width: `${Math.min(r.width, 320)}px`, height: `${Math.min(r.height, 160)}px` });
    document.body.appendChild(ghost);
    const preview = document.createElement('div');
    preview.className = 'pl-dock';
    document.body.appendChild(preview);
    drag = { kind: 'dock', ghost, preview, to: L.dock, dx: Math.min(e.clientX - r.left, 300), dy: Math.min(e.clientY - r.top, 12) };
    app.classList.add('pl-docking');
    onDockMove(e);
  }

  // Where the list would be: where it is, or the other place (its column is the same width in both).
  function dockBox(to) {
    const c = document.getElementById('chats').getBoundingClientRect();
    const pad = 8, bar = 48; // #app's padding and gap, the activity bar
    if (to === L.dock) return { x: c.left, w: c.width, y: c.top, h: c.height };
    const a = app.getBoundingClientRect();
    return to === 'edge'
      ? { x: 0, w: c.width + pad, y: c.top, h: c.height }
      : { x: a.left + pad + bar + pad, w: c.width - pad, y: c.top, h: c.height };
  }

  function onDockMove(e) {
    if (drag.cancelled) return;
    drag.ghost.style.transform = `translate(${e.clientX - drag.dx}px, ${e.clientY - drag.dy}px)`;
    drag.to = e.clientX < EDGE_ZONE ? 'edge' : 'home';
    const b = dockBox(drag.to);
    Object.assign(drag.preview.style, { left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });
  }

  // Escape: the ghost and the box go; the drag ends when the button is let go (its click is swallowed then too).
  function dockCancel() {
    drag.cancelled = true;
    drag.ghost.remove();
    drag.preview.remove();
    app.classList.remove('pl-docking');
  }

  function onDockEnd(cancel) {
    const { to, cancelled } = drag;
    if (!cancelled) dockCancel();
    drag = null;
    // The press began on the strip: its click (the tag folds the saved chats) isn't one.
    const swallow = (ev) => { ev.stopPropagation(); ev.preventDefault(); };
    addEventListener('click', swallow, { capture: true, once: true });
    setTimeout(() => removeEventListener('click', swallow, true), 0);
    if (!cancel && !cancelled) setDock(to);
    if (waiting) setTimeout(() => importLayout(waiting.v), 0);
  }

  // ---------- the panels menu, in the top bar ----------
  let menu = null;
  const btn = document.createElement('button');
  btn.id = 'panels';
  btn.type = 'button';
  btn.className = 'topbtn icon';
  btn.title = t('layout.menu.title');
  btn.innerHTML = '<svg viewBox="0 0 16 16"><rect x="1.8" y="2.2" width="12.4" height="11.6" rx="1.2"/><path d="M1.8 10h12.4M10 2.2V10M6 10v3.8"/></svg>';
  const settingsBtn = document.getElementById('settings');
  settingsBtn?.parentElement.insertBefore(btn, settingsBtn);
  btn.addEventListener('click', () => (menu ? closeMenu() : openMenu()));

  function menuPaint() {
    if (!menu) return;
    const row = (id) =>
      `<button type="button" class="pl-row${isHidden(id) ? '' : ' on'}" data-id="${id}"><i class="pl-sw"><i></i></i><span>${esc(nameOf(id))}</span></button>`;
    const edge = L.dock === 'edge';
    menu.innerHTML =
      `<div class="pl-h">${esc(t('layout.menu.chats'))}</div>` +
      `<button type="button" class="pl-row pl-dockrow${edge ? ' on' : ''}" aria-pressed="${edge}"><i class="pl-sw"><i></i></i><span>${esc(t('layout.dock.edge'))}</span></button>` +
      `<div class="pl-h">${esc(t('layout.menu.right'))}</div>` + L.right.map(row).join('') +
      `<div class="pl-h">${esc(t('layout.menu.bottom'))}</div>` + L.bottom.map(row).join('') +
      `<div class="pl-foot"><button type="button" class="pl-reset">${esc(t('layout.menu.reset'))}</button></div>` +
      `<div class="pl-tip">${esc(t('layout.menu.tip'))}</div>`;
  }
  function openMenu() {
    menu = document.createElement('div');
    menu.className = 'pl-menu panel';
    document.body.appendChild(menu);
    menuPaint();
    const r = btn.getBoundingClientRect();
    menu.style.top = `${Math.round(r.bottom + 6)}px`;
    menu.style.right = `${Math.round(innerWidth - r.right)}px`;
    btn.classList.add('on');
    menu.addEventListener('click', (e) => {
      if (e.target.closest('.pl-dockrow')) return setDock(L.dock === 'edge' ? 'home' : 'edge');
      const row = e.target.closest('.pl-row');
      if (row) return setHidden(row.dataset.id, !isHidden(row.dataset.id));
      if (e.target.closest('.pl-reset')) {
        L = fresh();
        apply();
        save();
        if (typeof renderAll === 'function') renderAll();
      }
    });
    addEventListener('mousedown', outside, true);
    // The terminals' panel (Windows) would cover it.
    window.TermPanel?.modal(true);
  }
  function outside(e) {
    if (menu && !menu.contains(e.target) && !btn.contains(e.target)) closeMenu();
  }
  function closeMenu() {
    if (!menu) return;
    menu.remove();
    menu = null;
    btn.classList.remove('on');
    removeEventListener('mousedown', outside, true);
    window.TermPanel?.modal(false);
  }

  // A layout from another computer (account.js): drawn live, no reload. Not while a line or a panel is being dragged
  // (it comes right after); not announced back. null = the page's own layout.
  function importLayout(v) {
    if (drag) {
      waiting = { v };
      return false;
    }
    waiting = null;
    const next = sanitize(v);
    next.dock = L.dock; // synced on its own (layout.chatsDock)
    if (sameLayout(next, L)) return true;
    L = next;
    quiet = true;
    persist();
    apply();
    quiet = false;
    // What a panel missed while it was hidden.
    if (typeof renderAll === 'function') renderAll();
    return true;
  }

  apply();
  requestAnimationFrame(placeGridSashes);

  return {
    export: exported,
    import: importLayout,
    // app.js: whether a panel is drawn at all.
    visible: (id) => !isHidden(id),
    // app.js: a panel's right-click menu hides it, as its strip's "–" does.
    hide: (id) => ALL.includes(id) && setHidden(id, true),
    reset() {
      L = fresh();
      apply();
      save();
    },
    // Where the chats list docks ('home' or 'edge'); account.js syncs it (fromAccount: not announced back).
    dock: () => L.dock,
    setDock,
  };
})();

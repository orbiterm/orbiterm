'use strict';

// Create PR, Merge and Delete worktree: the sheets of a worktree's next step (araştırma/worktree-pr/SPEC.md). They drop from the
// asking window's header (anchored: the overlay panel sits on that window) or stand alone in the middle (from the chats list or
// the Chat menu). The native side reads git and does the work (Overlay.swift ship* messages, WorktreeShip.swift); this file is the
// pages only: what they say, the keys, the steps and the moment it worked. Nothing is done until a sheet's own button is pressed.
// The merge check (kind 'check', worktree-check.js) is drawn in the same box; its `top` is the repo's main folder.
//   Worktree.ship({ kind: 'create' | 'merge' | 'prmerge' | 'delete' | 'check', top, anchored })   Worktree.shipStep(name)
(() => {
  const h = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const note = (msg) => typeof toast === 'function' && toast(msg);
  const MOD = window.__platform === 'win32' ? 'Ctrl' : '⌘';
  // The computer and its bin as Windows names them (the Windows app sets __platform), as cleanup.js does.
  const HERE = t(window.__platform === 'win32' ? 'ship.here.pc' : 'ship.here.mac');
  const TRASH = t(window.__platform === 'win32' ? 'ship.trash.win' : 'ship.trash.mac');
  // Translated text with <b>/<code> in it; its params are escaped, so pass raw values (not nm()).
  const H = (key, params) => I18N.html(key, params);
  const andList = (a) => {
    try {
      return new Intl.ListFormat(I18N.locale, { style: 'long', type: 'conjunction' }).format(a);
    } catch (e) {
      return a.join(', ');
    }
  };
  const S = (path) => `<svg class="i-br" viewBox="0 0 16 16">${path}</svg>`;
  const I = {
    br: S('<circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/>'),
    pull: S('<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="12.6" r="1.6"/><path d="M4 5v6M12 11V6.4a2 2 0 0 0-2-2H7.2M8.8 2.8 7.2 4.4 8.8 6"/>'),
    merge: S('<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="9" r="1.6"/><path d="M4 5v6M4.6 4.9C5.6 8 7.8 9 10.4 9"/>'),
    trash: S('<path d="M2.8 4.4h10.4M6.3 4.4V2.9h3.4v1.5M4.4 4.4l.7 8.6a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.7-8.6M6.9 7v4.4M9.1 7v4.4"/>'),
    chev: '<svg class="i-br" viewBox="0 0 16 16" style="stroke-width:2"><path d="M3.5 6l4.5 4.5L12.5 6"/></svg>',
    check: S('<path d="M3.5 8.5l3 3 6-7"/>'),
    x: S('<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>'),
    info: S('<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.6M8 5v.1"/>'),
    warn: S('<path d="M8 2.2l6.2 11H1.8z"/><path d="M8 6.6v3M8 11.4v.1"/>'),
    push: S('<path d="M8 11.5V3M4.6 6.4 8 3l3.4 3.4M3 13.5h10"/>'),
    commit: S('<circle cx="8" cy="8" r="2.4"/><path d="M1.5 8h4.1M10.4 8h4.1"/>'),
    chat: S('<path d="M2.5 4A1.5 1.5 0 0 1 4 2.5h8A1.5 1.5 0 0 1 13.5 4v5.5A1.5 1.5 0 0 1 12 11H7.2L4.4 13.4V11H4A1.5 1.5 0 0 1 2.5 9.5z"/>'),
    ext: S('<path d="M9 2.5h4.5V7M13.5 2.5 7.6 8.4M11.5 9.6v2.9a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.9"/>'),
  };
  const mark = (k) => k === 'ok' ? `<span class="mark ok">${I.check}</span>` : k === 'bad' ? `<span class="mark bad">${I.x}</span>` : k === 'run' ? '<span class="mark run"></span>' : '<span class="mark none"></span>';
  // A counted noun ("3 files"): w is a key under ship.n (commit, file, changedFile, newCommit, terminal, chat).
  const pl = (n, w) => t(`ship.n.${w}`, { count: n });
  const code = (s) => `<code>${h(s)}</code>`;
  const base = (s) => `<span class="base">⎇ ${nm(s)}</span>`;
  const list = (a, max = 6) => (a.length > max ? t('ship.andMore', { list: a.slice(0, max).join(', '), count: a.length - max }) : a.join(', '));
  // A path's last part. The Windows app's paths have backslashes; a Mac name may hold one, so only there they split.
  const leaf = (p) => {
    const s = String(p || '');
    return (window.__platform === 'win32' ? s.replace(/[\\/]+$/, '').split(/[\\/]/) : s.replace(/\/+$/, '').split('/')).pop();
  };
  // Streamer mode: the page shows the made-up name the native side listed for each real one; the real ones stay in the data (they
  // are what the work is done with). `nm` for a name, `fl` for a file's short name, `T` for free text (git's sentences, a prompt).
  const mask = () => (sh && sh.d && sh.d.streamer ? sh.d.mask || {} : null);
  const disp = (s) => { const m = mask(); return m ? (m[s] ?? '…') : s; };
  const nm = (s) => h(disp(s));
  const fl = (f) => (mask() ? disp(f) : leaf(f));
  const T = (s) => {
    const m = mask();
    if (!m) return String(s ?? '');
    let o = String(s ?? '');
    Object.keys(m).sort((a, b) => b.length - a.length).forEach((k) => { if (k) o = o.split(k).join(m[k]); });
    return o;
  };

  // { kind, top, anchored, host, box, d, phase: 'load' | 'form' | 'busy' | 'done', k, steps, fail, ask, into, menu, delbr, view, result, opener, ... }
  let sh = null;

  // ---------- small facts, all from what the native side read ----------
  const remote = () => sh.d.remote || null;
  const hostName = () => (remote() && remote().label) || t('ship.theHost');
  const hostNm = () => (remote() && remote().kind === 'other' ? nm(remote().host) : h(hostName()));
  const viaGh = () => !!(sh.d.ghSignedIn && remote() && (remote().kind === 'github' || remote().kind === 'ghe'));
  const browserHost = () => !!(remote() && ['github', 'ghe', 'gitlab', 'bitbucket', 'azure', 'gitea'].includes(remote().kind)) && !viaGh();
  const aiName = () => (sh.d.ai ? sh.d.ai.name : null);
  const files = () => sh.d.dirty || 0;
  const stat = () => {
    const d = sh.d;
    return `<span class="wt-stat">${h(pl(d.ahead, 'commit'))} · ${h(pl(d.files, 'file'))} · <span class="add">+${d.add}</span> <span class="del">−${d.del}</span> · <button class="wt-link" data-act="changes">${h(t('ship.showChanges'))}</button></span>`;
  };
  // The chat's own title is the PR's; else the one commit's subject; else the branch in words (fix-login → Fix login).
  function suggestTitle() {
    const d = sh.d;
    // Streamer mode: no made-up title goes out as a real one; it is typed.
    if (d.streamer) return { text: '', hint: t('ship.hint.type') };
    if (d.title) return { text: d.title, hint: t('ship.hint.chat') };
    const one = d.create && d.create.singleCommit;
    if (one) return { text: one, hint: t('ship.hint.commit') };
    const words = String(d.branch).replace(/^[^/]*\//, '').replace(/[-_]+/g, ' ').trim();
    return { text: words ? words[0].toUpperCase() + words.slice(1) : d.branch, hint: t('ship.hint.branch') };
  }

  // ---------- pieces ----------
  function head(icon, title, sub) {
    return `<div class="wt-head"><span class="wt-ico">${icon}</span><div style="min-width:0"><h2 class="wt-t" id="wt-t">${title}</h2><p class="wt-sub" id="wt-sub">${sub}</p></div></div>`;
  }
  function steps() {
    const list = sh.steps || [];
    const bad = sh.fail && sh.fail.at != null ? sh.fail.at : null;
    return `<ol class="wt-steps" aria-live="polite">${list.map((t, i) => `<li class="${bad != null && i === bad ? 'bad' : i < sh.k ? 'done' : i === sh.k && bad == null ? 'now' : ''}"><span class="dot"></span><span>${h(T(t))}${i === sh.k && bad == null ? '…' : ''}</span></li>`).join('')}</ol>`;
  }
  const fail = () => sh.fail
    ? `<div class="wt-call bad" role="alert">${I.info}<span><b>${h(T(sh.fail.title))}</b> ${h(T(sh.fail.text || ''))}${sh.fail.git && !mask() ? `<span class="git">${h(sh.fail.git)}</span>` : ''}</span></div>` : '';
  const done = (title, lines) => `<div class="wt-done" role="status"><span class="ring">${I.check}</span><div><h3>${title}</h3>${lines.map((l) => `<p>${l}</p>`).join('')}</div></div>`;
  const busy = () => sh.phase === 'busy';
  const act = (left, cancel, primary) => `<div class="wt-act">${left || ''}${cancel}${primary}</div>`;
  const cancelBtn = (label = t('ship.cancel')) => `<button class="wt-btn glass" data-act="close" ${busy() ? 'disabled' : ''}>${h(label)}</button>`;
  const goBtn = (label, { off, cls = 'go', key = true, spin } = {}) => `<button class="wt-btn ${cls}" data-act="go" ${off || busy() ? 'disabled' : ''}>${busy() ? `<span class="spin"></span>${spin || ''}` : `${label}${key ? ' <span class="k">↩</span>' : ''}`}</button>`;

  // ---------- Create a pull request ----------
  function createSheet() {
    const d = sh.d, c = d.create || {}, r = remote();
    const b = busy();
    let out = head(I.pull, h(t('ship.create.title')), `<b style="color:var(--txt2);font-weight:600">${nm(d.repo)}</b> · ${h(t('ship.from'))} ${base(d.branch)}`);
    if (sh.phase === 'done' && sh.result) {
      const x = sh.result;
      return out + done(h(t('ship.create.open', { number: x.number })), [x.url && !d.streamer ? `<code>${h(x.url.replace(/^https:\/\//, ''))}</code>` : '',
        c.hasWorkflows ? h(t('ship.create.checksRunning')) : ''].filter(Boolean))
        + act('', `<button class="wt-btn glass" data-act="close">${h(t('ship.done'))}</button>`, `<button class="wt-btn go" data-act="openpr">${I.ext}${h(t('ship.openOnGitHub'))} <span class="k">↩</span></button>`);
    }
    const ttl = sh.title ?? suggestTitle().text;
    const body = sh.body ?? c.body ?? '';
    const into = sh.into ?? (c.into && c.into[0]) ?? d.base;
    out += `<label class="wt-lab" for="wt-title">${h(t('ship.field.title'))}</label><div class="wt-field"><input class="wt-in" id="wt-title" value="${h(ttl)}" ${b ? 'disabled' : ''} spellcheck="true" autocomplete="off"></div>
      <p class="wt-hint">${h(suggestTitle().hint)}</p>
      <div class="wt-group"><label class="wt-lab" for="wt-body">${h(t('ship.field.description'))}</label><textarea class="wt-area" id="wt-body" ${b ? 'disabled' : ''}>${h(body)}</textarea></div>
      <div class="wt-line"><span class="wt-lab">${h(t('ship.field.into'))}</span><span class="wt-popwrap"><button class="wt-pop" id="wt-into" aria-haspopup="listbox" aria-expanded="${!!sh.menu}" ${b ? 'disabled' : ''} title="${h(t('ship.field.intoTip'))}">${I.br.replace('class="i-br"', 'class="i-br br" style="width:.8rem;height:.8rem;color:var(--accent-soft)"')}<span>${nm(into)}</span>${I.chev}</button>${sh.menu ? intoMenu(into) : ''}</span>${stat()}</div>`;
    if (c.intoNote && into === (c.into || [])[0] && !(c.into || []).includes(d.base)) out += `<p class="wt-hint">${h(T(c.intoNote))}</p>`;
    if (b) {
      out += steps();
    } else if (sh.fail) {
      out += steps() + fail();
    } else {
      const notes = [];
      // Everything not committed goes in with `add -A`: the page says which files, and warns about the ones that look like secrets.
      const left = (c.leftovers || []);
      const names = (arr, max = 6) => arr.slice(0, max).map((x) => `<code>${nm(x.path)}</code>`).join(' ') + (arr.length > max ? ` <span class="sm">${h(t('ship.andMoreBare', { count: arr.length - max }))}</span>` : '');
      if (files()) notes.push(`<p class="wt-note">${I.commit}<span>${H('ship.create.uncommitted', { count: files() })}${left.length ? `<span class="wt-lfiles">${names(left)}</span>` : ''}</span></p>`);
      const secret = left.filter((x) => x.secret);
      if (secret.length) notes.push(`<p class="wt-note warn">${I.warn}<span>${H('ship.create.secret', { count: secret.length, host: hostName() })}<span class="wt-lfiles">${names(secret, 4)}</span> ${h(t('ship.create.secretTail', { count: secret.length }))}</span></p>`);
      const rn = r ? r.name : 'origin';
      const pushed = d.upstream && d.unpushed === 0 && !files();
      const pk = pushed ? 'pushed' : 'push';
      const pp = { branch: disp(d.branch), remote: disp(rn) };
      let tail = null;
      if (viaGh()) tail = d.streamer || !d.ghUser ? H(`ship.create.${pk}.gh`, pp) : H(`ship.create.${pk}.ghUser`, { ...pp, user: d.ghUser });
      else if (r && r.kind === 'github' || r && r.kind === 'ghe') tail = `${H(`ship.create.${pk}.github`, pp)} <span class="sm">${h(t(d.ghInstalled ? 'ship.create.ghNotSignedIn' : 'ship.create.ghInstall'))}</span>`;
      else if (r && r.kind === 'gitlab') tail = H(`ship.create.${pk}.gitlab`, pp);
      else if (browserHost()) tail = H(`ship.create.${pk}.other`, { ...pp, host: remote() && remote().kind === 'other' ? disp(remote().host) : hostName() });
      if (tail) notes.push(`<p class="wt-note">${I.push}<span>${tail}</span></p>`);
      else notes.push(`<p class="wt-note">${I.push}<span>${H(`ship.create.${pk}.none`, { ...pp, where: !r ? ` (${t('ship.theRemote')})` : r.host ? ` (${disp(r.host)})` : '' })}</span></p>`);
      out += `<div class="wt-notes">${notes.join('')}</div>`;
    }
    const big = (c.leftovers || []).filter((x) => x.big);
    if (big.length && !b) out += `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.create.big', { name: disp(big[0].path), mb: Math.round(big[0].size / 1048576) })}</span></div>`;
    const label = sh.fail ? t('ship.tryAgain') : viaGh() ? t('ship.create.btnPr') : browserHost() ? t('ship.create.btnPushOpen', { host: hostName() }) : t('ship.create.btnPush');
    return out + `<div class="wt-act">${b ? '' : `<span class="keys"><kbd>${MOD}↩</kbd> ${h(t('ship.create.fromDescription'))}</span>`}${cancelBtn()}${goBtn(h(label), { off: big.length > 0, spin: h(t(viaGh() ? 'ship.create.creating' : 'ship.create.pushing')) })}</div>`;
  }
  function intoMenu(cur) {
    const items = (sh.d.create && sh.d.create.into) || [sh.d.base];
    return `<div class="wt-menu" role="listbox" aria-label="${h(t('ship.field.into'))}">${items.map((n, i) => `<button type="button" role="option" aria-selected="${n === cur}" data-into="${i}" class="${n === cur ? 'on' : ''}">${I.br.replace('class="i-br"', 'class="i-br br"')}<span>${nm(n)}</span></button>`).join('')}</div>`;
  }
  function createSteps() {
    const s = [];
    if (files()) s.push(t('ship.step.committing', { files: pl(files(), 'file') }));
    s.push(t('ship.step.pushing', { branch: sh.d.branch, remote: remote() ? remote().name : 'origin' }));
    if (viaGh()) s.push(t('ship.step.creatingPr'));
    else if (browserHost()) s.push(t('ship.step.opening', { host: hostName() }));
    return s;
  }

  // ---------- Merge into develop (here, no PR) ----------
  function mergeSheet() {
    const d = sh.d, m = d.merge || {};
    const b = busy();
    const there = d.baseFolder ? leaf(d.baseFolder) : d.repo;
    let out = head(I.merge, h(t('ship.merge.title', { base: disp(d.base) })), `<b style="color:var(--txt2);font-weight:600">${nm(d.repo)}</b> · ${base(d.branch)} → ${base(d.base)}`);
    if (sh.phase === 'done' && sh.result) {
      const n = sh.result.commits;
      const pushNote = d.remote ? (sh.pushed ? h(t('ship.merge.isPushed', { base: disp(d.base) })) : `${h(t('ship.merge.notPushed'))} <button class="wt-link" data-act="pushdev">${h(t('ship.merge.pushBase', { base: disp(d.base) }))}</button>`) : h(t('ship.merge.stays', { here: HERE }));
      return out + done(h(t('ship.merge.isIn', { branch: disp(d.branch), base: disp(d.base) })), [`${h(t('ship.merge.has', { base: disp(d.base), count: n }))} ${pushNote}`])
        + act('', `<button class="wt-btn glass" data-act="close">${h(t('ship.done'))}</button>`, `<button class="wt-btn go" data-act="todelete">${h(t('ship.deleteWorktree'))} <span class="k">↩</span></button>`);
    }
    const commits = (m.commits || []).slice(0, 5);
    const more = Math.max(0, (m.commits || []).length - 5);
    out += `<div class="wt-line" style="margin-top:0"><span class="wt-lab">${h(t('ship.merge.whatGoesIn'))}</span>${stat()}</div>
      <ul class="wt-commits">${commits.map((c) => `<li><span>${nm(c.subject)}</span><code>${h(c.hash)}</code></li>`).join('')}${more ? `<li class="more"><span>${h(t('ship.andMoreBare', { count: more }))}</span></li>` : ''}${files() ? `<li class="new"><span>${h(t('ship.merge.notCommitted', { count: files() }))}</span><code>${h(t('ship.merge.new'))}</code></li>` : ''}</ul>`;
    if (files()) {
      const msg = sh.message ?? (sh.d.title || suggestTitle().text);
      out += `<div class="wt-group"><label class="wt-lab" for="wt-msg">${h(t('ship.merge.msgLabel', { count: files() }))}</label><div class="wt-field"><input class="wt-in" id="wt-msg" value="${h(msg)}" ${b ? 'disabled' : ''} autocomplete="off"></div></div>`;
    }
    if (b) {
      return out + steps() + act('', cancelBtn(), goBtn(h(t('ship.merge.btn')), { spin: h(t('ship.merge.merging')) }));
    }
    const conflicts = sh.conflicts || m.conflicts || [];
    if (conflicts.length) return out + conflictBox(conflicts, d.base, t('ship.conflict.wordsMerge', { base: disp(d.base), files: list(conflicts.map(fl), 6) }), 'merge');
    let block = '';
    let off = false;
    if (m.problem && m.problem !== 'nobase') { block = `<div class="wt-call bad" role="alert">${I.info}<span><b>${h(t('ship.merge.cantCheck'))}</b> ${h(t('ship.nothingChanged'))}<span class="git">${h(T(m.problem))}</span></span></div>`; off = true; }
    else if (m.problem === 'nobase') { block = `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.merge.noBase', { base: disp(d.base), here: HERE })}</span></div>`; off = true; }
    else if (m.inMiddle) { block = `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.merge.inMiddle', { there: disp(there) })}</span></div>`; off = true; }
    else if ((m.blocked || []).length) {
      block = `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.merge.blocked', { there: disp(there), files: list(m.blocked.map(fl), 3) })}</span></div>`;
      off = true;
    }
    if (sh.fail) block = fail() + block;
    out += block;
    if (!off) {
      const warn = (d.baseLive || []).length ? `<p class="wt-note warn">${I.warn}<span>${H('ship.merge.baseLive', { count: d.baseLive.length, names: list(d.baseLive, 3), there: disp(there), files: pl(m.changed || 0, 'file') })}</span></p>` : '';
      out += `<div class="wt-notes"><p class="wt-note">${mark('ok')}<span>${H('ship.merge.noConflicts', { base: disp(d.base), branch: disp(d.branch), commits: pl(m.newCommits || d.ahead, 'commit') })}</span></p>${warn}
        <p class="wt-note">${I.info}<span>${h(t('ship.merge.nothingPushed', { base: disp(d.base), here: HERE }))}</span></p></div>`;
    }
    const left = off && (m.blocked || []).length ? `<button class="wt-btn glass left" data-act="scm">${h(t('ship.merge.openScm'))}</button>` : '';
    return out + act(left, cancelBtn(), goBtn(h(sh.fail ? t('ship.tryAgain') : t('ship.merge.btn')), { off, spin: h(t('ship.merge.merging')) }));
  }
  function mergeSteps() {
    const s = [];
    if (files()) s.push(t('ship.step.committing', { files: pl(files(), 'file') }));
    s.push(t('ship.step.merging', { branch: sh.d.branch, base: sh.d.base }));
    return s;
  }

  // The red box for a conflict, and what happens next (Ask the AI, or copy the words).
  // `words` is what the sheet shows the user (in their language); `sh.prompt` is what goes to the AI (English).
  function conflictBox(files, into, words, scope) {
    const ai = aiName();
    const what = files.length ? t('ship.conflict.whatFiles', { into: disp(into), count: files.length }) : t('ship.conflict.what', { into: disp(into) });
    const rn = remote() ? remote().name : 'origin';
    // The AI's instructions stay English (never translated), so the file list is joined by hand here.
    const fl6 = files.slice(0, 6).join(', ') + (files.length > 6 ? ` and ${files.length - 6} more` : '');
    const where = files.length ? ` and fix the conflicts in ${fl6}` : ' and fix the conflicts';
    sh.prompt = scope === 'prmerge'
      ? `Bring this branch up to date with ${into} on ${rn} (git fetch ${rn} ${into}, then git merge ${rn}/${into})${where}. Keep what both sides meant, commit the merge and push.`
      : `Merge ${into} into this branch (git merge ${into})${where}. Keep what both sides meant, then commit the merge.`;
    if (scope === 'prmerge') words = t('ship.conflict.wordsPr', { into: disp(into) });
    const err = sh.ask ? `<div class="wt-call bad" role="alert">${I.info}<span><b>${h(sh.ask)}</b> ${h(t('ship.conflict.nothingTyped'))}</span></div>` : '';
    return `<div class="wt-call bad" role="alert">${I.info}<span><b>${h(what)}</b> ${scope === 'prmerge' ? '' : h(t('ship.conflict.cant'))}<span class="wt-files">${files.slice(0, 6).map((f) => `<code>${nm(f)}</code>`).join('')}${files.length > 6 ? `<span class="sm">${h(t('ship.andMoreBare', { count: files.length - 6 }))}</span>` : ''}</span></span></div>
      <div class="wt-notes">${ai
        ? `<p class="wt-note">${I.chat}<span>${H('ship.conflict.ai', { ai, branch: disp(sh.d.branch), words: T(words) })} ${h(t(scope === 'prmerge' ? 'ship.conflict.prUpdates' : 'ship.conflict.mergeAgain'))}</span></p>`
        : `<p class="wt-note">${I.chat}<span>${H('ship.conflict.noAi', { branch: disp(sh.d.branch), prompt: T(sh.prompt) })}</span></p>`}</div>${err}
      <div class="wt-act">${scope === 'prmerge' ? `<button class="wt-btn glass left" data-act="openpr">${I.ext}${h(t('ship.openOnGitHub'))}</button>` : `<button class="wt-btn glass left" data-act="copy">${h(t('ship.conflict.copy'))}</button>`}${cancelBtn()}${ai
        ? `<button class="wt-btn go" data-act="ask">${h(t('ship.conflict.askFix', { ai }))} <span class="k">↩</span></button>`
        : `<button class="wt-btn go" data-act="copy">${h(t('ship.conflict.copy'))} <span class="k">↩</span></button>`}</div>`;
  }

  // ---------- Merge PR (on GitHub) ----------
  function prMergeSheet() {
    const d = sh.d, pr = d.pr;
    const b = busy();
    if (!pr) return head(I.merge, h(t('ship.pr.title')), '') + `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.pr.none')}</span></div>${act('', cancelBtn(t('ship.close')), '')}`;
    let out = head(I.merge, h(t('ship.pr.titleN', { number: pr.number })), `${nm(pr.title || d.title)} · ${h(t('ship.intoLower'))} ${base(pr.base || d.base)}`);
    if (sh.phase === 'done' && sh.result) {
      return out + done(h(t(sh.result.queued ? 'ship.pr.queued' : 'ship.pr.merged', { number: pr.number })), [h(sh.result.queued ? t('ship.pr.queuedNote') : t('ship.pr.mergedNote', { base: disp(pr.base || d.base), branch: disp(d.branch) }))])
        + act('', `<button class="wt-btn glass" data-act="close">${h(t('ship.done'))}</button>`, `<button class="wt-btn go" data-act="todelete">${h(t('ship.deleteWorktree'))} <span class="k">↩</span></button>`);
    }
    const ck = pr.checks || { kind: 'none', passed: [], failed: [], running: [] };
    const pm = d.prmerge || {};
    const ai = aiName();
    let checks;
    if (ck.kind === 'fail') checks = `${mark('bad')}<span>${h(t('ship.pr.checksFailed', { count: ck.failed.length }))} <b style="color:var(--hi);font-weight:600">${h(list(ck.failed, 2))}</b></span>${ck.passed.length ? `<span class="sm">· ${h(t('ship.pr.checksPassed', { count: ck.passed.length }))} ·</span>` : ''}${ai ? `<button class="wt-link" data-act="askcheck">${h(t('ship.pr.askFixIt', { ai }))}</button>` : ''}`;
    else if (ck.kind === 'run') checks = `${mark('run')}<span>${h(t('ship.pr.checksRunning', { count: ck.running.length }))}</span>${ck.passed.length ? `<span class="sm">· ${h(t('ship.pr.checksPassed', { count: ck.passed.length }))}</span>` : ''}`;
    else if (ck.kind === 'pass') checks = `${mark('ok')}<span>${h(t('ship.pr.checksPassed', { count: ck.passed.length }))}</span><span class="sm">${h(list(ck.passed, 3))}</span>`;
    else checks = `${mark('none')}<span>${h(t('ship.pr.noChecks'))}</span>`;
    const rv = pr.review;
    const byWho = pr.reviewBy && !d.streamer ? ` ${h(t('ship.pr.reviewBy', { name: pr.reviewBy }))}` : '';
    const review = rv === 'APPROVED' ? `${mark('ok')}<span>${h(t('ship.pr.approved'))}${byWho}</span>`
      : rv === 'CHANGES_REQUESTED' ? `${mark('bad')}<span>${h(t('ship.pr.changesRequested'))}${byWho}</span>`
      : rv === 'REVIEW_REQUIRED' ? `${mark('none')}<span>${h(t('ship.pr.noReview'))}</span><span class="sm">· ${h(t('ship.pr.reviewNeeded'))}</span>`
      : `${mark('none')}<span>${h(t('ship.pr.noReview'))}</span><span class="sm">· ${h(t('ship.pr.reviewNotRequired'))}</span>`;
    const conflict = pr.mergeable === 'CONFLICTING';
    const conflicts = pr.mergeable === 'CONFLICTING' ? `${mark('bad')}<span>${h(t('ship.conflict.what', { into: disp(pr.base || d.base) }))}</span>`
      : pr.mergeable === 'MERGEABLE' ? `${mark('ok')}<span>${h(t('ship.pr.none2'))}</span>` : `${mark('run')}<span>${h(t('ship.pr.stillChecking'))}</span>`;
    out += `<dl class="wt-rows"><dt>${h(t('ship.pr.rowChecks'))}</dt><dd>${checks}</dd><dt>${h(t('ship.pr.rowReview'))}</dt><dd>${review}</dd><dt>${h(t('ship.pr.rowConflicts'))}</dt><dd>${conflicts}</dd></dl>`;
    if (b) return out + steps() + act('', cancelBtn(), goBtn(h(t('ship.pr.btn')), { spin: h(t('ship.merge.merging')) }));
    if (sh.fail) out += fail();
    if (conflict) {
      return out + conflictBox(pm.conflicts || [], pr.base || d.base, '', 'prmerge');
    }
    const how = t(pm.method === 'squash' ? 'ship.pr.howSquash' : pm.method === 'rebase' ? 'ship.pr.howRebase' : 'ship.pr.howMerge', { base: disp(pr.base || d.base) });
    out += `<div class="wt-notes">${ck.kind === 'fail' ? `<p class="wt-note warn">${I.warn}<span>${H('ship.pr.checkFailedWarn')}</span></p>` : ''}
      <p class="wt-note">${I.info}<span>${h(how)}</span></p></div>`;
    return out + `<div class="wt-act"><button class="wt-btn glass left" data-act="openpr">${I.ext}${h(t('ship.openOnGitHub'))}</button>${cancelBtn()}${goBtn(h(sh.fail ? t('ship.tryAgain') : t('ship.pr.btn')), { spin: h(t('ship.merge.merging')) })}</div>`;
  }

  // ---------- Delete worktree ----------
  function deleteState() {
    const d = sh.d, del = d.delete || {};
    const live = d.live || [];
    const working = live.find((x) => x.inApp && x.working);
    const outside = live.find((x) => !x.inApp);
    const chats = live.filter((x) => x.kind === 'chat' && x.inApp);
    const terms = live.filter((x) => x.kind === 'terminal').length;
    const loses = !del.safe && sh.delbr;
    const only = del.onlyHere || 0;
    return { del, live, working, outside, chats, terms, loses, only, locked: d.locked };
  }
  function deleteSheet() {
    const d = sh.d;
    const st = deleteState();
    const b = busy();
    const why = d.pr && d.pr.state === 'MERGED' ? t('ship.del.whyPr', { number: d.pr.number }) : st.del.safeReason === 'base' ? t('ship.del.whyBase', { base: disp(d.base) }) : st.del.safe ? t('ship.del.whyOrigin') : t('ship.del.whyNot');
    let out = head(I.trash, h(t('ship.del.title', { branch: disp(d.branch) })), `<b style="color:var(--txt2);font-weight:600">${nm(d.folder)}</b> · ${h(why)}`);
    const notes = [];
    notes.push(`<p class="wt-note">${I.trash}<span>${d.gone ? h(t('ship.del.folderGone')) : H('ship.del.folderGoes', { trash: TRASH })}</span></p>`);
    if (!d.gone && d.dirty) notes.push(`<p class="wt-note warn">${I.warn}<span>${H('ship.del.dirty', { count: d.dirty, trash: TRASH })}</span></p>`);
    if (st.del.safe && !d.detached) {
      const k = st.del.safeReason === 'pr' ? 'ship.del.branchPr' : st.del.safeReason === 'base' ? 'ship.del.branchBase' : 'ship.del.branchOrigin';
      notes.push(`<p class="wt-note">${I.br}<span>${H(k, { branch: disp(d.branch), number: d.pr ? d.pr.number : '', base: disp(d.base) })}</span></p>`);
    }
    if (st.live.length && !st.working && !st.outside) {
      const parts = [];
      st.chats.forEach((c) => parts.push(c.name));
      if (st.terms) parts.push(pl(st.terms, 'terminal'));
      notes.push(`<p class="wt-note">${I.chat}<span>${H('ship.del.live', { count: parts.length > 1 || st.terms > 1 ? 2 : 1, who: andList(parts), branch: disp(d.branch) })}</span></p>`);
    }
    out += `<div class="wt-notes" style="margin-top:0;padding-top:0;border-top:0">${notes.join('')}</div>`;
    if (!st.del.safe && !d.detached) {
      out += `<div class="wt-group"><label class="wt-box"><input type="checkbox" id="wt-delbr" ${sh.delbr ? 'checked' : ''} ${b ? 'disabled' : ''}><span><b>${h(t('ship.del.alsoBranch', { branch: disp(d.branch) }))}</b><span class="sm">${sh.delbr ? '' : h(t('ship.del.offHint', { count: st.only }))}</span></span></label></div>`;
      if (st.loses) out += `<div class="wt-call bad" role="alert">${I.warn}<span>${H('ship.del.loses', { count: st.only, branch: disp(d.branch), base: disp(d.base) })}</span></div>`;
    }
    let blocked = false;
    if (st.working) { out += `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.del.working', { name: st.working.name, branch: disp(d.branch) })}</span></div>`; blocked = true; }
    else if (st.outside) { out += `<div class="wt-call bad" role="alert">${I.info}<span>${H(st.outside.working ? 'ship.del.outsideWorking' : 'ship.del.outsideOpen', { name: st.outside.name, branch: disp(d.branch) })}</span></div>`; blocked = true; }
    if (st.del.orphans > 0) { out += `<div class="wt-call bad" role="alert">${I.warn}<span>${H('ship.del.orphans', { count: st.del.orphans })} <code>git branch &lt;name&gt; ${h(st.del.orphanSha || 'HEAD')}</code></span></div>`; blocked = true; }
    if ((st.del.nested || []).length) { out += `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.del.nested', { path: disp(st.del.nested[0]), trash: TRASH })}</span></div>`; blocked = true; }
    if (st.locked) { out += `<div class="wt-call bad" role="alert">${I.info}<span>${H('ship.del.locked', { branch: disp(d.branch) })} <code>git worktree unlock ${nm(d.top)}</code></span></div>`; blocked = true; }
    if (sh.fail) out += steps() + fail();
    else if (b) out += steps();
    if (b) return out + act('', cancelBtn(), goBtn(h(t('ship.del.btn')), { spin: h(t('ship.del.deleting')) }));
    const label = st.live.length ? t('ship.del.btnEnd') : t('ship.del.btn');
    const left = st.working ? `<button class="wt-btn glass left" data-act="showchat">${h(t('ship.del.show', { name: st.working.name }))}</button>` : '';
    return out + act(left, cancelBtn(), `<button class="wt-btn ${st.loses ? 'danger' : 'go'}" data-act="go" ${blocked ? 'disabled' : ''}>${h(sh.fail ? t('ship.tryAgain') : label)}${st.loses || blocked ? '' : ' <span class="k">↩</span>'}</button>`);
  }
  function deleteSteps() {
    const st = deleteState(), d = sh.d, s = [];
    if (st.live.length) {
      const parts = [];
      if (st.chats.length) parts.push(st.chats.length === 1 ? st.chats[0].name : pl(st.chats.length, 'chat'));
      if (st.terms) parts.push(pl(st.terms, 'terminal'));
      s.push(t('ship.step.ending', { what: andList(parts) }));
    }
    if (!d.gone) s.push(t('ship.step.trashing', { trash: TRASH }));
    if (sh.delbr || (st.del.safe && !d.detached)) s.push(t('ship.step.deletingBranch', { branch: d.branch }));
    return s;
  }

  // What worktree-check.js draws its page with.
  const kit = { I, mark, nm, disp, fl, T, andList, head, cancelBtn, render: (f) => render(f), live: () => sh, reload: () => switchTo('check').then(() => !!sh && sh.kind === 'check' && sh.phase === 'form') };

  // ---------- the sheet ----------
  function sheet() {
    if (sh.kind === 'check') return WorktreeCheck.html(sh, kit);
    if (sh.phase === 'load') return head(I.pull, h(t('ship.oneMoment')), '') + '<div class="wt-act"></div>';
    return { create: createSheet, merge: mergeSheet, prmerge: prMergeSheet, delete: deleteSheet }[sh.view || sh.kind]();
  }

  // focus: 'first' (the title, the message or the main button), 'keep' (what had it), 'go' (the main button)
  function render(focus = 'keep') {
    if (!sh) return;
    const box = sh.box;
    const had = document.activeElement && box.contains(document.activeElement) ? document.activeElement : null;
    const key = had ? (had.id || had.dataset.act || '') : '';
    const caret = had && had.selectionStart != null ? [had.selectionStart, had.selectionEnd] : null;
    // What was typed stays when the page is drawn again.
    const t = box.querySelector('#wt-title'), bd = box.querySelector('#wt-body'), mg = box.querySelector('#wt-msg');
    if (t) sh.title = t.value;
    if (bd) sh.body = bd.value;
    if (mg) sh.message = mg.value;
    box.querySelector('.wt-card')?.remove();
    const wrap = document.createElement('div');
    wrap.innerHTML = `<div class="wt-card"><div class="wt-bar"></div>${sh.anchored ? '' : '<div class="pk-border"></div>'}${sheet()}</div>`;
    box.appendChild(wrap.firstChild);
    box.classList.toggle('busy', busy());
    wire();
    let el = null;
    if (focus === 'first') el = box.querySelector('#wt-title') || box.querySelector('#wt-msg') || box.querySelector('.wt-btn.go:not(:disabled)') || box.querySelector('[data-act="close"]');
    else if (focus === 'go') el = box.querySelector('.wt-btn.go:not(:disabled)') || box.querySelector('[data-act="close"]');
    else if (key) el = box.querySelector(`[id="${key}"]`) || box.querySelector(`[data-act="${key}"]`);
    if (el && !el.disabled) {
      el.focus();
      if (focus === 'first' && el.id === 'wt-title') el.select();
      else if (caret && el.setSelectionRange) try { el.setSelectionRange(caret[0], caret[1]); } catch (e) {}
    }
    const sc = box.querySelector('.wt-card');
    if (sc && sh.scroll) sc.scrollTop = sh.scroll;
  }

  function wire() {
    const box = sh.box;
    box.querySelectorAll('[data-act]').forEach((b) => (b.onclick = (e) => { e.stopPropagation(); act2(b.dataset.act); }));
    const into = box.querySelector('#wt-into');
    if (into) into.onclick = (e) => { e.stopPropagation(); sh.menu = !sh.menu; render(); const on = box.querySelector('.wt-menu .on') || box.querySelector('.wt-menu button'); on && on.focus(); };
    box.querySelectorAll('[data-into]').forEach((b) => (b.onclick = (e) => {
      e.stopPropagation();
      sh.into = sh.d.create.into[Number(b.dataset.into)];
      sh.menu = false;
      render();
      box.querySelector('#wt-into')?.focus();
    }));
    const delbr = box.querySelector('#wt-delbr');
    if (delbr) delbr.onchange = () => { sh.delbr = delbr.checked; render(); };
    if (sh.kind === 'check') WorktreeCheck.wire(sh, kit);
    const card = box.querySelector('.wt-card');
    if (card) card.onscroll = () => { sh.scroll = card.scrollTop; };
    box.onclick = () => { if (sh.menu) { sh.menu = false; render(); } };
  }

  // ---------- doing ----------
  async function call(p) {
    try { return await p; } catch (e) { return { kind: 'git', title: t('ship.err.noAnswer'), text: '' }; }
  }

  function begin(stepList) {
    sh.phase = 'busy';
    sh.steps = stepList;
    sh.k = 0;
    sh.fail = null;
    sh.ask = null;
    render('go');
  }

  // The native side names each step as it starts; the page's list is in the same order, with the steps that don't apply left out.
  function shipStep(name) {
    if (!sh || sh.phase !== 'busy') return;
    const names = sh.stepNames || [];
    const i = names.indexOf(name);
    if (i < 0) return;
    sh.k = i;
    const old = sh.box.querySelector('.wt-steps');
    if (!old) return render();
    const fresh = document.createElement('div');
    fresh.innerHTML = steps();
    old.innerHTML = fresh.firstChild.innerHTML;
  }

  function failed(r, defaults) {
    sh.phase = 'form';
    const at = sh.stepNames ? Math.min(sh.k, sh.stepNames.length - 1) : null;
    sh.fail = { title: r.title || defaults.title, text: r.text ?? defaults.text ?? '', git: r.git || '', at };
    render('go');
  }

  async function doCreate() {
    const d = sh.d;
    const title = (sh.box.querySelector('#wt-title')?.value ?? sh.title ?? '').trim();
    if (!title) { sh.box.querySelector('#wt-title')?.focus(); return; }
    sh.title = title;
    sh.body = sh.box.querySelector('#wt-body')?.value ?? sh.body;
    sh.stepNames = [files() ? 'commit' : null, 'push', viaGh() ? 'pr' : browserHost() ? 'pr' : null].filter(Boolean);
    begin(createSteps());
    const s = sh;
    const r = await call(API.shipCreatePR(d.top, title, sh.body ?? '', sh.into ?? (d.create.into || [d.base])[0]));
    if (sh !== s) return;
    if (r && r.ok) {
      if (r.url) { sh.phase = 'done'; sh.result = r; render('go'); return; }
      close();
      note(r.browser ? t('ship.note.pushedBrowser', { branch: disp(d.branch), host: hostName() }) : t('ship.note.onRemote', { branch: disp(d.branch), remote: remote() ? disp(remote().name) : t('ship.theRemote') }));
      return;
    }
    failed(r || {}, { title: t('ship.err.generic'), text: '' });
  }

  async function doMerge() {
    const d = sh.d;
    const msg = (sh.box.querySelector('#wt-msg')?.value ?? sh.message ?? '').trim();
    if (files() && !msg) { sh.box.querySelector('#wt-msg')?.focus(); return; }
    sh.message = msg;
    sh.stepNames = [files() ? 'commit' : null, 'merge'].filter(Boolean);
    begin(mergeSteps());
    const s = sh;
    const r = await call(API.shipMerge(d.top, msg));
    if (sh !== s) return;
    if (r && r.ok) { sh.phase = 'done'; sh.result = r; render('go'); return; }
    if (r && r.kind === 'conflict') { sh.phase = 'form'; sh.conflicts = r.conflicts; render('go'); return; }
    if (r && (r.kind === 'blocked' || r.kind === 'middle')) {
      sh.phase = 'form';
      sh.d.merge = Object.assign({}, sh.d.merge, r.kind === 'blocked' ? { blocked: r.blocked } : { inMiddle: true });
      render('go');
      return;
    }
    failed(r || {}, { title: t('ship.err.mergeFailed'), text: t('ship.nothingChanged') });
  }

  async function doPrMerge() {
    const d = sh.d, pr = d.pr;
    sh.stepNames = ['merge'];
    begin([t('ship.step.mergingPr', { number: pr.number })]);
    sh.stepNames = ['merge'];
    const s = sh;
    const r = await call(API.shipMergePR(d.top, pr.number, pr.headSha || '', (d.prmerge || {}).method || 'merge'));
    if (sh !== s) return;
    if (r && r.ok) { sh.phase = 'done'; sh.result = r; render('go'); return; }
    failed(r || {}, { title: t('ship.err.prFailed'), text: '' });
  }

  async function doDelete() {
    const d = sh.d;
    const st = deleteState();
    sh.stepNames = [st.live.length ? 'end' : null, d.gone ? null : 'trash', sh.delbr || (st.del.safe && !d.detached) ? 'branch' : null].filter(Boolean);
    begin(deleteSteps());
    const s = sh;
    const r = await call(API.shipDelete(d.top, !!(sh.delbr || (st.del.safe && !d.detached)), !!st.loses, (d.live || []).map((x) => x.id), d.localSha || ''));
    if (sh !== s) return;
    if (r && r.ok) {
      close();
      if (r.branchKept && r.branchError) note(t('ship.note.branchKept', { branch: disp(d.branch), error: T(r.branchError) }));
      return;
    }
    // What the sheet showed is old (a chat came up, a commit was made): look again, then decide.
    if (r && r.kind === 'changed') {
      await switchTo('delete');
      if (sh === s) { sh.fail = { title: r.title, text: r.text, git: '' }; render('keep'); }
      return;
    }
    failed(r || {}, { title: t('ship.err.deleteFailed'), text: '' });
  }

  async function ask(prompt) {
    sh.ask = null;
    const r = await call(API.shipAsk(prompt, sh.d.ai ? sh.d.ai.sid : ''));
    if (!sh) return;
    if (r && r.ok) { close(); return; }
    sh.ask = (r && (r.error || r.title)) || t('ship.err.sendFailed');
    render('keep');
  }

  async function switchTo(kind) {
    const keep = sh;
    keep.phase = 'load';
    render();
    const d = await call(API.shipInfo(keep.top, kind));
    if (sh !== keep) return;
    if (!d || d.error) { close(); return note((d && d.error) || t('ship.err.readFailed')); }
    Object.assign(keep, { kind, view: null, d, phase: 'form', fail: null, result: null, conflicts: null, ask: null, chk: null, delbr: false, menu: false, title: null, body: null, message: null, into: null, k: 0 });
    render('first');
  }

  function act2(a) {
    if (!sh || busy()) return;
    if (sh.kind === 'check' && a !== 'close') return void (sh.phase === 'form' && WorktreeCheck.act(a, sh, kit));
    const d = sh.d;
    if (a === 'close') close();
    else if (a === 'go') {
      const k = sh.kind;
      if (sh.fail && sh.phase === 'form') sh.fail = null;
      if (k === 'create') doCreate();
      else if (k === 'merge') doMerge();
      else if (k === 'prmerge') doPrMerge();
      else if (k === 'delete') doDelete();
    } else if (a === 'changes') API.shipShowChanges(d.top);
    else if (a === 'scm') API.shipShowChanges(d.baseFolder || d.top);
    else if (a === 'openpr') {
      const u = (sh.result && sh.result.url) || (d.pr && d.pr.url);
      if (u) API.shipOpenURL(d.top, u);
      else note(t('ship.note.openPrOnHost'));
    } else if (a === 'todelete') switchTo('delete');
    else if (a === 'pushdev') {
      API.shipPushBase(d.top).then((r) => {
        if (!sh) return;
        if (r && r.ok) { sh.pushed = true; render('keep'); } else note((r && (r.title || r.error)) || t('ship.err.pushFailed'));
      }, () => note(t('ship.err.noAnswer')));
    } else if (a === 'copy') {
      API.shipCopy(sh.prompt || '');
      note(t('ship.note.copied'));
    } else if (a === 'ask') ask(sh.prompt);
    else if (a === 'askcheck') {
      const ck = (d.pr && d.pr.checks) || { failed: [] };
      const name = ck.failed[0] || 'failing';
      ask(`The ${name} check failed on PR #${d.pr.number}. Read its log (gh pr checks ${d.pr.number}, then gh run view <id> --log-failed), fix the cause, commit and push.`);
    } else if (a === 'showchat') {
      const w = deleteState().working;
      if (w) API.shipShowChat(w.id);
    }
  }

  // ---------- opening and closing ----------
  async function open(opts) {
    if (sh) { const old = sh; sh = null; old.host.remove(); }
    const { kind, top, anchored } = opts;
    sh = { kind, top, anchored: !!anchored, phase: 'load', d: { top }, k: 0, opener: document.activeElement };
    document.querySelectorAll('.wt-host').forEach((n) => n.remove());
    if (anchored) {
      const host = document.createElement('div');
      host.className = 'wt-host';
      host.innerHTML = '<div class="wt-veil2"></div><div class="wt wt-anchor ship" role="dialog" aria-modal="true" aria-labelledby="wt-t" aria-describedby="wt-sub"></div>';
      host.onmousedown = (e) => { if (!e.target.closest('.wt') && !busy()) close(); };
      document.body.appendChild(host);
      sh.host = host;
      sh.box = host.querySelector('.wt');
    } else {
      const wrap = document.createElement('div');
      wrap.className = 'wt-alone on';
      wrap.innerHTML = '<div class="wt ship" role="dialog" aria-modal="true" aria-labelledby="wt-t" aria-describedby="wt-sub"></div>';
      wrap.onmousedown = (e) => { if (e.target === wrap && !busy()) close(); };
      document.body.appendChild(wrap);
      sh.host = wrap;
      sh.box = wrap.firstChild;
    }
    render();
    const mine = sh;
    const d = await call(API.shipInfo(top, kind));
    if (sh !== mine) return;
    if (!d || d.error) { close(); return note((d && d.error) || t('ship.err.readFailed')); }
    sh.d = d;
    sh.phase = 'form';
    render('first');
  }

  function close() {
    if (!sh) return;
    const s = sh;
    sh = null;
    s.host.remove();
    API.done();
  }

  // ---------- keys ----------
  addEventListener('keydown', (e) => {
    if (!sh || e.isComposing) return;
    const k = e.key;
    if (k === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (sh.menu) { sh.menu = false; render(); sh.box.querySelector('#wt-into')?.focus(); return; }
      if (!busy()) close();
      return;
    }
    if (sh.menu && (k === 'ArrowDown' || k === 'ArrowUp')) {
      e.preventDefault();
      const items = [...sh.box.querySelectorAll('.wt-menu button')];
      const i = items.indexOf(document.activeElement);
      items[(i + (k === 'ArrowDown' ? 1 : items.length - 1)) % items.length]?.focus();
      return;
    }
    if (k === 'Enter') {
      const a = document.activeElement;
      if (sh.phase === 'load' || busy()) { e.preventDefault(); return; }
      // A button of the sheet presses itself; ↩ elsewhere does the sheet's main thing.
      if (a && a.tagName === 'BUTTON' && !a.classList.contains('go')) return;
      // The test command is one line: ↩ runs it.
      if (a && a.id === 'wt-tcmd') { e.preventDefault(); return act2('crun'); }
      if (a && a.tagName === 'TEXTAREA' && !(e.metaKey || e.ctrlKey)) return;
      if (a && a.type === 'checkbox') { e.preventDefault(); return; }
      e.preventDefault();
      e.stopPropagation();
      if (sh.phase === 'done') return act2(sh.kind === 'create' ? 'openpr' : 'todelete');
      const go = sh.box.querySelector('.wt-btn.go');
      // A red main button (the branch would be lost) is never pressed by ↩: nobody reads before they press it.
      if (go && !go.disabled && !go.classList.contains('danger')) go.click();
      return;
    }
    if (k === 'Tab') {
      const items = [...sh.box.querySelectorAll('input:not(:disabled), textarea:not(:disabled), button:not(:disabled):not([tabindex="-1"])')].filter((n) => !n.closest('.wt-menu'));
      if (!items.length) { e.preventDefault(); return; }
      const i = items.indexOf(document.activeElement);
      const next = e.shiftKey ? (i <= 0 ? items.length - 1 : i - 1) : (i === items.length - 1 ? 0 : i + 1);
      e.preventDefault();
      items[next].focus();
    }
  }, true);

  // The name sheet's own "busy" (Overlay.fresh) also covers a sheet at work: a second request can't replace it.
  const W = window.Worktree || {};
  const wasBusy = W.isBusy;
  window.Worktree = Object.assign(W, {
    ship: open,
    shipStep,
    shipClose: close,
    isBusy: () => !!((wasBusy && wasBusy()) || (sh && busy())),
    isShipOpen: () => !!sh,
  });
})();

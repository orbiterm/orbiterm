'use strict';

// "New worktree": the sheet that asks one thing (a name) and then has the app run `git worktree add` into a folder next to
// the repo, copy what git doesn't keep (.env …) and start Claude, Codex, Antigravity or a plain terminal there.
// Opened over the folder picker (host: the picker's window; the sheet drops from its title bar) or on its own (alone).
// The native side answers worktreeInfo / worktreeCreate (Overlay.swift, windows/src/worktreenew.js); where it doesn't, the
// callers don't offer it (picker.js asks gitInfo first). An answer with `setup` (Windows only so far) adds the choice of the
// copied files, a port and a setup command; without it the sheet is the Mac's.
//   Worktree.open({ dir, host, alone, onDone({ path, open, ai }), onCancel }) -> Promise<boolean> (false: no sheet)
//   Worktree.step('made' | 'copied', n)   the native side's progress, while it works
(() => {
  const BR = '<svg class="i-br" viewBox="0 0 16 16"><circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/></svg>';
  const AIS = [{ id: 'claude', label: 'Claude' }, { id: 'codex', label: 'Codex' }, { id: 'agy', label: 'Antigravity' }, { id: 'cursor', label: 'Cursor' }, { id: 'terminal', label: t('worktree.ai.terminal') }];
  const h = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const esc = h;
  const note = (msg) => typeof toast === 'function' && toast(msg);
  const WIN = window.__platform === 'win32';
  const MOD = WIN ? 'Ctrl' : '⌘';
  // Streamer mode, where the native side sends made-up names (`mask`, as the other sheets have it): `nm` for one name, `T`
  // for a text that may hold some. The real ones stay in the data, what is made is made with them.
  const mask = () => (st && st.info.streamer ? st.info.mask || {} : null);
  const nm = (s) => { const m = mask(); return m ? (m[s] ?? s) : s; };
  const T = (s) => {
    const m = mask();
    let o = String(s ?? '');
    if (m) for (const k of Object.keys(m).sort((a, b) => b.length - a.length)) o = o.split(k).join(m[k]);
    return o;
  };

  // { dir, info, host, alone, box, name, touched, ai, busy, k, fail, fieldErr, partial, result, setup, onDone, onCancel, opener }
  // setup (null without the native side's): { open, skip: files not ticked, portOn, port, command, err: { kind, value, text } }
  let st = null;
  let asked = 0; // counts the sheets asked for: one closed before its answer came doesn't open any more

  // ---------- the rules (the native side checks again with git before it makes anything) ----------
  function check(name) {
    const info = st.info;
    if (!name) return { err: 'empty' };
    if (/[^A-Za-z0-9._/-]/.test(name)) return { err: 'chars' };
    if (name === 'HEAD') return { err: 'head' };
    if (/^[-./]|\/$|\.\.|\/\/|\/\.|\.lock(\/|$)|^@$|@\{|\.$/.test(name) || name.length > 60) return { err: 'shape' };
    if (info.branches.includes(name)) return { err: 'branch' };
    const folder = info.repo + '-' + name.replace(/\//g, '-');
    if (info.folders.some((f) => f.toLowerCase() === folder.toLowerCase())) return { err: 'folder', folder };
    return { ok: true, folder };
  }
  const MSG = {
    empty: () => esc(t('worktree.err.empty')),
    chars: () => I18N.html('worktree.err.chars'),
    shape: () => I18N.html('worktree.err.shape'),
    head: () => I18N.html('worktree.err.head'),
    branch: (n) => I18N.html('worktree.err.branch', { name: n }),
    folder: (n, r) => I18N.html('worktree.err.folder', { folder: shown(r.folder) }),
  };

  // A worktree's folder as the sheet names it.
  const shown = (folder) => nm(st.info.repo) + folder.slice(st.info.repo.length);
  const baseName = () => (st.info.base ? nm(st.info.base) : t('worktree.commitShort', { short: st.info.short }));

  // The files the sheet says it copies: the first three, then "and N more"; a directory ends with "/".
  function copyNames(list) {
    if (list.length <= 3) {
      try {
        return new Intl.ListFormat(I18N.locale, { style: 'long', type: 'conjunction' }).format(list);
      } catch (e) {
        return list.join(', ');
      }
    }
    return t('worktree.copy.andMore', { names: list.slice(0, 3).join(', '), count: list.length - 3 });
  }

  // ---------- the sheet ----------
  const COPY_ICO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4"><rect x="5" y="5" width="8.5" height="8.5" rx="1.6"/><path d="M3 10.5V3.6A1.1 1.1 0 0 1 4.1 2.5H11"/></svg>';
  const INFO_ICO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4"><circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.6M8 5v.1"/></svg>';
  const WARN_ICO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M8 2.2l6.2 11H1.8z"/><path d="M8 6.6v3M8 11.4v.1"/></svg>';
  const BAD_ICO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="8" cy="8" r="6"/><path d="M8 4.8v3.8M8 11v.1"/></svg>';

  function stepsHTML(name, ai) {
    const folder = st.info.repo + '-' + name.replace(/\//g, '-');
    const copying = copied().length;
    const s = [
      [t(st.k === 0 && !st.partial ? 'worktree.step.making' : 'worktree.step.made'), `<code>${h(shown(folder))}</code>`],
      [copying ? t('worktree.step.copying', { count: copying }) : t('worktree.step.nothingToCopy'), ''],
      [ai.id === 'terminal' ? t('worktree.step.openTerminal') : t('worktree.step.openAi', { ai: ai.label }), ''],
    ];
    return `<ol class="wt-steps" aria-live="polite">${s.map(([label, d], i) => {
      const cls = st.partial ? (i === 0 ? 'done' : i === 1 ? 'warn' : '') : i < st.k ? 'done' : i === st.k ? 'now' : '';
      return `<li class="${cls}"><span class="dot"></span><span>${h(label)}${i === st.k && !st.partial ? '…' : ''} ${d}</span></li>`;
    }).join('')}</ol>`;
  }

  // ---------- the setup: which files come along, a port, a command (only where the native side has them) ----------
  const copied = () => (st.info.copy || []).filter((f) => !(st.setup && st.setup.skip.has(f)));
  // What's wrong with it, as { port, command } texts; the native side checks again.
  function setupErr() {
    const s = st.setup, out = {};
    if (!s) return out;
    if (s.portOn && (!/^\d{4,5}$/.test(s.port) || s.port < 1024 || s.port > 65535)) out.port = t('worktree.setup.badPort');
    const c = s.command.trim();
    if (c.length > 1000 || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Cs}]/u.test(c)) out.command = t('worktree.setup.badCommand');
    const e = s.err;
    if (e && !out[e.kind] && e.value === (e.kind === 'port' ? s.port : c)) out[e.kind] = e.text;
    return out;
  }
  const errHTML = (text) => (text ? `<p class="wt-err">${WARN_ICO}<span>${h(text)}</span></p>` : '');
  function setupHTML() {
    const s = st.setup, info = st.info.setup;
    const files = st.info.copy || [];
    const bad = setupErr();
    const list = files.length
      ? `<div class="wt-group"><span class="wt-lab" id="wt-files-l">${h(t('worktree.setup.files'))}</span><div class="wt-ticks" role="group" aria-labelledby="wt-files-l">${files.map((f, i) =>
        `<label class="wt-box"><input type="checkbox" data-file="${i}" ${s.skip.has(f) ? '' : 'checked'}><span><code>${h(nm(f))}</code></span></label>`).join('')}</div></div>` : '';
    const port = `<div class="wt-group"><div class="wt-portrow"><label class="wt-box"><input type="checkbox" id="wt-port-on" ${s.portOn ? 'checked' : ''} ${info.port || s.portOn ? '' : 'disabled'}><span><b>${h(t('worktree.setup.port'))}</b><span class="sm">${info.port ? I18N.html('worktree.setup.portHint') : h(t('worktree.setup.noPort'))}</span></span></label>
      <input class="wt-in wt-port" id="wt-port" inputmode="numeric" maxlength="5" value="${h(s.port)}" aria-label="${h(t('worktree.setup.portLabel'))}" autocomplete="off" aria-invalid="${bad.port ? 'true' : 'false'}" ${s.portOn ? '' : 'disabled'}></div><div id="wt-port-msg" aria-live="polite">${errHTML(bad.port)}</div></div>`;
    const cmd = info.off ? '' : `<div class="wt-group"><label class="wt-lab" for="wt-cmd">${h(t('worktree.setup.command'))}</label>
      <textarea class="wt-area wt-cmd" id="wt-cmd" rows="1" maxlength="1000" spellcheck="false" autocomplete="off" autocapitalize="off" aria-describedby="wt-cmd-msg" aria-invalid="${bad.command ? 'true' : 'false'}">${h(s.command)}</textarea>
      <div id="wt-cmd-msg" aria-live="polite">${bad.command ? errHTML(bad.command) : `<p class="wt-hint">${h(t('worktree.setup.commandHint'))}${info.hint && !s.command ? ` ${I18N.html('worktree.setup.suggest', { command: info.hint })} <button type="button" class="wt-link" id="wt-cmd-use">${h(t('worktree.setup.use'))}</button>` : ''}</p>`}</div></div>`;
    return `<div class="wt-setup">${list}${port}${cmd}</div>`;
  }
  // A command's field is as tall as the command: all of it is read before it runs.
  const grow = (a) => {
    a.style.height = 'auto';
    a.style.height = a.scrollHeight + 2 + 'px';
  };
  function wireSetup() {
    const box = st.box, s = st.setup;
    const more = box.querySelector('#wt-more');
    if (more) more.onclick = () => {
      s.open = true;
      render();
      box.querySelector('.wt-setup input:not(:disabled), .wt-setup textarea')?.focus();
    };
    if (!box.querySelector('.wt-setup')) return;
    box.querySelectorAll('[data-file]').forEach((c) => (c.onchange = () => {
      const f = st.info.copy[Number(c.dataset.file)];
      if (c.checked) s.skip.delete(f);
      else s.skip.add(f);
      refreshSetup();
    }));
    const on = box.querySelector('#wt-port-on'), port = box.querySelector('#wt-port'), cmd = box.querySelector('#wt-cmd');
    on.onchange = () => {
      s.portOn = on.checked;
      port.disabled = !on.checked;
      refreshSetup();
    };
    port.oninput = () => {
      s.port = port.value = port.value.replace(/\D/g, '');
      refreshSetup();
    };
    if (!cmd) return;
    grow(cmd);
    cmd.oninput = () => {
      s.command = cmd.value;
      grow(cmd);
      refreshSetup();
    };
    const use = () => {
      const b = box.querySelector('#wt-cmd-use');
      if (b) b.onclick = () => {
        s.command = cmd.value = st.info.setup.hint;
        grow(cmd);
        refreshSetup();
        cmd.focus();
      };
    };
    use();
    s.use = use;
  }
  // The parts that depend on what was just ticked or typed; the fields themselves stay as they are.
  function refreshSetup() {
    st.fail = null;
    const box = st.box, fresh = document.createElement('div');
    fresh.innerHTML = sheetHTML();
    for (const sel of ['#wt-port-msg', '#wt-cmd-msg', '.wt-notes']) {
      const a = box.querySelector(sel), b = fresh.querySelector(sel);
      if (a && b && a.innerHTML !== b.innerHTML) a.innerHTML = b.innerHTML;
    }
    for (const sel of ['#wt-port', '#wt-cmd']) {
      const a = box.querySelector(sel), b = fresh.querySelector(sel);
      if (a && b) a.setAttribute('aria-invalid', b.getAttribute('aria-invalid'));
    }
    box.querySelector('#wt-go').disabled = fresh.querySelector('#wt-go').disabled;
    box.querySelector('.wt-call')?.remove();
    if (st.setup.use) st.setup.use();
  }

  // Opened from a chat's note: the chat itself is not touched.
  const moveText = (mv, ai) => I18N.html(ai.id === 'terminal' ? 'worktree.move.terminal' : 'worktree.move.ai', { ai: ai.label, tool: mv.tool, folder: mv.folder });

  function sheetHTML() {
    const info = st.info;
    const name = st.name;
    const res = check(name);
    const fieldErr = st.fieldErr && st.fieldErr.name === name ? st.fieldErr.text : null;
    const showErr = !!fieldErr || (res.err && (res.err !== 'empty' || st.touched));
    const ai = AIS[st.ai];
    const copy = copied();
    const busy = st.busy || !!st.partial;
    const problem = info.problem === 'no-commits' ? { title: t('worktree.problem.noCommits'), text: t('worktree.problem.noCommitsHint') }
      : info.problem === 'no-permission' ? { title: t('worktree.problem.noPermission', { repo: nm(info.repo) }), text: '' }
      : null;

    let notes = '';
    if (!busy) {
      const copyLine = copy.length
        ? `<p class="wt-note">${COPY_ICO}<span>${I18N.html('worktree.copy.line', { files: copyNames(copy.map(nm)), count: copy.length })} <span class="sm">${h(t(info.includeFile ? 'worktree.copy.listed' : 'worktree.copy.byDefault'))}</span></span></p>`
        : (info.copy || []).length ? ''
        : `<p class="wt-note">${COPY_ICO}<span>${h(t('worktree.copy.none'))} <span class="sm">${h(t('worktree.copy.noneHint'))}</span></span></p>`;
      const dirtyLine = info.dirty
        ? `<p class="wt-note">${INFO_ICO}<span>${I18N.html('worktree.dirty', { count: info.dirty, base: baseName() })}</span></p>`
        : '';
      const MOVE_ICO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2.5 8h10M9 4.5 12.5 8 9 11.5"/></svg>';
      const mv = st.moving;
      const moveLine = mv
        ? `<p class="wt-note move">${MOVE_ICO}<span>${moveText(mv, ai)}</span></p>`
        : '';
      notes = `<div class="wt-notes">${moveLine}${copyLine}${dirtyLine}</div>`;
    }

    let call = '';
    if (st.partial) {
      const w = st.partial.warnings || [], f = st.partial.filters || [];
      const first = h(T(w[0])).replace(/^([^:]+): /, '<code>$1</code>: ');
      call = stepsHTML(name, ai);
      if (f.length) call += `<div class="wt-call warn" role="alert">${WARN_ICO}<span><b>${h(t('worktree.setup.filterTitle', { names: f.join(', ') }))}</b> ${h(t('worktree.setup.filterText'))}</span></div>`;
      if (w.length) call += `<div class="wt-call warn" role="alert">${WARN_ICO}<span><b>${h(t('worktree.partial.title', { count: w.length }))}</b> ${first}.${w.length > 1 ? ` ${h(t('worktree.partial.more', { count: w.length - 1 }))}` : ''} ${h(t('worktree.partial.hand', { count: w.length, ai: ai.label }))}</span></div>`;
    } else if (st.busy) {
      call = stepsHTML(name, ai);
    } else if (st.fail) {
      call = `<div class="wt-call bad" role="alert">${BAD_ICO}<span><b>${h(st.fail.title)}</b> ${h(st.fail.text || '')}${st.fail.git ? `<span class="git">${h(T(st.fail.git))}</span>` : ''}</span></div>`;
    } else if (problem) {
      call = `<div class="wt-call bad" role="alert">${BAD_ICO}<span><b>${h(problem.title)}</b> ${h(problem.text)}</span></div>`;
    }

    const base = info.base ? `⎇ ${h(nm(info.base))}` : h(t('worktree.commitShort', { short: info.short }));
    const folderShown = res.ok ? shown(res.folder) : `${nm(info.repo)}-…`;
    const canGo = res.ok && !st.busy && !problem && !fieldErr && !Object.keys(setupErr()).length;
    return `<div class="wt-card">
    <div class="wt-bar"></div>
    ${st.alone ? '<div class="pk-border"></div>' : ''}
    <div class="wt-head"><span class="wt-ico">${BR}</span><div style="min-width:0">
      <h2 class="wt-t" id="wt-t">${h(t('worktree.title'))}</h2>
      <p class="wt-sub" id="wt-sub"><b style="color:var(--txt2);font-weight:600">${h(nm(info.repo))}</b> · ${h(t('worktree.from'))} <span class="base">${base}</span></p></div></div>
    <label class="wt-lab" for="wt-in">${h(t('worktree.name'))}</label>
    <div class="wt-field">
      <input class="wt-in" id="wt-in" value="${h(name)}" maxlength="60" spellcheck="false" autocomplete="off" autocapitalize="off"
        aria-invalid="${showErr ? 'true' : 'false'}" aria-describedby="wt-msg" ${busy ? 'disabled' : ''}>
      ${res.ok && !fieldErr ? '<svg class="wt-mark ok" viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7"/></svg>' : showErr ? '<svg class="wt-mark bad" viewBox="0 0 16 16"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/></svg>' : ''}
    </div>
    <div id="wt-msg" aria-live="polite">${showErr
      ? `<p class="wt-err">${WARN_ICO}<span>${fieldErr ? h(T(fieldErr)) : MSG[res.err](name, res)}</span></p>`
      : `<p class="wt-hint">${I18N.html('worktree.hint', { name: res.ok ? name : '…', base: baseName() })}<span class="path"><code>${h(info.parent + (info.sep || '/') + folderShown)}</code></span></p>`}</div>
    <div class="wt-group">
      <span class="wt-lab" id="wt-ai-l">${h(t('worktree.openWith'))}</span>
      <div class="wt-seg" role="radiogroup" aria-labelledby="wt-ai-l" style="--i:${st.ai}" ${busy ? 'aria-disabled="true"' : ''}>
        <span class="wt-thumb"></span>
        ${AIS.map((a, i) => `<button type="button" role="radio" aria-checked="${i === st.ai}" tabindex="${i === st.ai ? 0 : -1}" data-i="${i}" title="${h(a.id === 'terminal' ? t('worktree.ai.terminalTip') : t('worktree.ai.tip', { ai: a.label }))} (${MOD}${i + 1})">${a.label}</button>`).join('')}
      </div>
    </div>
    ${st.accts ? `<div class="wt-acct" role="radiogroup" aria-label="${h(t('worktree.account'))}"${ai.id === 'claude' ? '' : ' hidden'}><span class="wt-lab" id="wt-acct-l">${h(t('worktree.account'))}</span><span class="pk-seg">${st.accts.accounts.map((a) => `<button type="button" role="radio" class="${a.id === st.account ? 'on' : ''}" aria-checked="${a.id === st.account}" data-id="${h(a.id)}" style="--ah:${h(a.hue)}"${busy ? ' disabled' : ''}><i class="ac" style="--ah:${h(a.hue)}">${h(a.initial)}</i>${h(a.label)}</button>`).join('')}</span></div>` : ''}
    ${st.setup && st.setup.open && !busy ? setupHTML() : ''}
    ${notes}
    ${st.setup && !st.setup.open && !busy && !problem ? `<p class="wt-hint"><button type="button" class="wt-link" id="wt-more">${h(t('worktree.setup.open'))}</button></p>` : ''}
    ${call}
    <div class="wt-act">
      ${busy || st.fail ? '' : `<span class="keys"><kbd>${MOD}1</kbd>–<kbd>${MOD}${AIS.length}</kbd> ${h(t('worktree.pickAi'))}</span>`}
      ${st.partial
        ? `<button class="wt-btn glass" id="wt-finder">${h(t(WIN ? 'worktree.showInExplorer' : 'worktree.showInFinder'))}</button><button class="wt-btn go" id="wt-go">${h(t('worktree.openAnyway', { ai: ai.label }))} <span class="k">↩</span></button>`
        : `<button class="wt-btn glass" id="wt-back" ${st.busy ? 'disabled' : ''}>${h(t(st.alone ? 'worktree.cancel' : 'worktree.back'))}</button>
           <button class="wt-btn go" id="wt-go" ${canGo ? '' : 'disabled'}>${st.busy ? `<span class="spin"></span>${h(t('worktree.creating'))}` : `${h(t(st.fail ? 'worktree.tryAgain' : 'worktree.create'))} <span class="k">↩</span>`}</button>`}
    </div>
  </div>`;
  }

  // focus: 'select' (the name, all of it), 'keep' (the name, caret where it was), 'seg' (the chosen AI), 'go' (the main button)
  function render(focus) {
    if (!st) return;
    const box = st.box;
    const had = box.querySelector('#wt-in');
    const caret = had ? [had.selectionStart, had.selectionEnd] : null;
    box.innerHTML = sheetHTML();
    box.classList.toggle('busy', st.busy);
    const inp = box.querySelector('#wt-in');
    if (focus === 'select') {
      inp.focus();
      inp.select();
    } else if (focus === 'keep' && caret && !inp.disabled) {
      inp.focus();
      inp.setSelectionRange(caret[0], caret[1]);
    } else if (focus === 'seg') box.querySelector('.wt-seg [aria-checked="true"]').focus();
    else if (focus === 'go') box.querySelector('#wt-go')?.focus();
    inp.oninput = () => {
      // A space becomes "-" as it's typed, so "fix login" is fine.
      const p = inp.selectionStart;
      inp.value = inp.value.replace(/\s/g, '-');
      st.name = inp.value;
      st.touched = true;
      st.fail = null;
      st.fieldErr = null;
      refreshField(p);
    };
    box.querySelectorAll('.wt-seg button').forEach((b) => {
      b.onclick = () => {
        if (st.busy || st.partial) return;
        st.ai = Number(b.dataset.i);
        refreshSeg(true);
      };
    });
    box.querySelectorAll('.wt-acct button').forEach((b) => {
      b.onclick = () => {
        if (st.busy || st.partial) return;
        st.account = b.dataset.id;
        box.querySelectorAll('.wt-acct button').forEach((x) => {
          x.classList.toggle('on', x === b);
          x.setAttribute('aria-checked', String(x === b));
        });
      };
    });
    const back = box.querySelector('#wt-back');
    if (back) back.onclick = cancel;
    const go = box.querySelector('#wt-go');
    if (go) go.onclick = create;
    if (st.setup) wireSetup();
    const fin = box.querySelector('#wt-finder');
    if (fin) fin.onclick = () => {
      // The app hides the overlay so Finder shows: the picker and the sheet go with it.
      const path = st.result.path;
      st.busy = false;
      close();
      window.Picker?.dismiss();
      API.revealFolder(path).catch(() => {});
    };
  }

  // Updated in place, not re-rendered: the live region keeps announcing, the thumb slides, the busy bar keeps running.
  function refreshField(caret) {
    const box = st.box;
    const fresh = document.createElement('div');
    fresh.innerHTML = sheetHTML();
    for (const sel of ['.wt-field', '#wt-msg', '.wt-notes', '.wt-act', '.wt-hint']) {
      const a = box.querySelector(sel), b = fresh.querySelector(sel);
      if (a && b && sel !== '.wt-hint') {
        if (sel === '.wt-field') {
          const inp = a.querySelector('input'), bi = b.querySelector('input');
          inp.setAttribute('aria-invalid', bi.getAttribute('aria-invalid'));
          a.querySelector('.wt-mark')?.remove();
          const mark = b.querySelector('.wt-mark');
          if (mark) a.appendChild(mark);
        } else if (sel === '#wt-msg') {
          if (a.innerHTML !== b.innerHTML) a.innerHTML = b.innerHTML;
        } else if (sel === '.wt-act') {
          const go = a.querySelector('#wt-go'), bg = b.querySelector('#wt-go');
          if (go && bg) go.disabled = bg.disabled;
        }
      }
    }
    const call = box.querySelector('.wt-call'), fcall = fresh.querySelector('.wt-call');
    if (!!call !== !!fcall) return render('keep');
    if (caret != null) box.querySelector('#wt-in').setSelectionRange(caret, caret);
  }
  function refreshSeg(focus) {
    const seg = st.box.querySelector('.wt-seg');
    seg.style.setProperty('--i', st.ai);
    seg.querySelectorAll('button').forEach((b, i) => {
      b.setAttribute('aria-checked', String(i === st.ai));
      b.tabIndex = i === st.ai ? 0 : -1;
    });
    if (focus) seg.querySelector('[aria-checked="true"]').focus();
    const ai = AIS[st.ai];
    const wa = st.box.querySelector('.wt-acct');
    if (wa) wa.hidden = ai.id !== 'claude';
    const mv = st.box.querySelector('.wt-note.move span');
    if (mv && st.moving) mv.innerHTML = moveText(st.moving, ai);
    const msg = st.box.querySelector('#wt-go');
    if (st.partial && msg) msg.firstChild.textContent = `${t('worktree.openAnyway', { ai: ai.label })} `;
  }

  // ---------- making it ----------
  async function create() {
    if (!st) return;
    if (st.partial) return finish();
    const info = st.info;
    if (st.busy || info.problem) return;
    const res = check(st.name);
    if (!res.ok) {
      st.touched = true;
      return render('keep');
    }
    const s = st;
    const name = st.name, ai = AIS[st.ai];
    st.fail = null;
    st.fieldErr = null;
    st.busy = true;
    st.k = 0;
    render();
    let r;
    try {
      const u = st.setup;
      r = await API.worktreeCreate(st.dir, name, ai.id, u ? { copy: copied(), port: u.portOn ? Number(u.port) : null, command: info.setup.off ? undefined : u.command.trim() } : undefined);
    } catch (e) {
      r = { kind: 'git', error: t('worktree.err.noAnswer') };
    }
    // The sheet is gone or another one stands now: this reply isn't for it.
    if (st !== s) return;
    st.busy = false;
    if (r && r.ok) {
      st.result = r;
      if ((r.warnings && r.warnings.length) || (r.filters && r.filters.length)) {
        st.partial = r;
        render('go');
        return;
      }
      return finish();
    }
    const kind = r && r.kind, text = (r && r.error) || t('worktree.err.generic');
    if (kind === 'name' || kind === 'branch' || kind === 'folder') {
      st.fieldErr = { name, text };
      render('select');
    } else if (st.setup && (kind === 'port' || kind === 'command')) {
      st.setup.open = true;
      st.setup.err = { kind, value: kind === 'port' ? st.setup.port : st.setup.command.trim(), text };
      render();
      st.box.querySelector(kind === 'port' ? '#wt-port' : '#wt-cmd')?.focus();
    } else if (kind === 'git') {
      st.fail = { title: t('worktree.err.gitFailed'), text: t('worktree.err.nothingChanged'), git: text };
      render('go');
    } else {
      st.fail = { title: text, text: '' };
      render('go');
    }
  }

  // The native side's progress: git is done ("made"), the files are copied ("copied").
  function step(name) {
    if (!st || !st.busy) return;
    st.k = name === 'made' ? 1 : name === 'copied' ? 2 : st.k;
    const old = st.box.querySelector('.wt-steps');
    if (!old) return render();
    const fresh = document.createElement('div');
    fresh.innerHTML = stepsHTML(st.name, AIS[st.ai]);
    old.innerHTML = fresh.firstChild.innerHTML;
  }

  // The worktree is there and its files are: hand over to whoever opened the sheet, which opens the AI in it.
  function finish() {
    if (!st) return;
    const r = st.result, ai = AIS[st.ai].id, cb = st.onDone, st0 = st;
    teardown(!st.alone);
    cb && cb({ path: r.path, open: r.open || r.path, ai, account: ai === 'claude' ? st0.account : undefined });
  }

  // ---------- opening and closing ----------
  async function open({ dir, host, alone = false, ai, moving, account, onDone, onCancel } = {}) {
    if (st) return false;
    const opener = document.activeElement;
    const mine = ++asked;
    let info = null;
    try {
      info = await API.worktreeInfo(dir);
    } catch (e) {
      info = null;
    }
    // Closed meanwhile: whoever closed it has the page now, so nothing more is said or hidden for it.
    if (mine !== asked) return true;
    if (!info) {
      note(t('worktree.unavailable'));
      return false;
    }
    if (info.error) {
      note(t(info.error === 'gone' ? 'worktree.folderGone' : 'worktree.notRepo'));
      return false;
    }
    // Two or more Claude accounts: the "Open with" row gets an account choice (shown while Claude is picked). It starts on
    // the account it was opened with (the picker's chip, a moved chat's own), else on `last` (the repo's own pick, else
    // the one picked last anywhere).
    let accts = null;
    try {
      accts = API.claudeAccounts ? await API.claudeAccounts(dir) : null;
    } catch (e) {
      accts = null;
    }
    if (!accts || !accts.multiple) accts = null;
    if (mine !== asked) return true;
    if (st || (host && !host.isConnected)) return false;
    // What's left of a sheet that was closing.
    document.querySelectorAll('.wt-veil, .pk .wt, .wt-alone').forEach((n) => n.remove());
    const lastAI = AIS.findIndex((a) => a.id === (ai || info.lastAI));
    st = { dir, info, host, alone, name: info.suggest, touched: false, ai: Math.max(0, lastAI), busy: false, k: 0, fail: null, fieldErr: null,
      partial: null, result: null, moving: moving || null, onDone, onCancel, opener,
      accts, account: accts ? (accts.accounts.some((a) => a.id === account) ? account : accts.last || accts.accounts[0].id) : null };
    const u = info.setup;
    // Open from the start when something of it is set: a kept command is seen before it runs.
    if (u) st.setup = { open: !!(u.command || u.portOn || (u.skip || []).length), skip: new Set(u.skip || []), portOn: !!(u.portOn && u.port), port: u.port ? String(u.port) : '', command: u.command || '', err: null };
    if (alone) {
      const wrap = document.createElement('div');
      wrap.className = 'wt-alone on';
      wrap.innerHTML = '<div class="wt" role="dialog" aria-modal="true" aria-labelledby="wt-t" aria-describedby="wt-sub"></div>';
      wrap.onmousedown = (e) => {
        if (e.target === wrap) cancel();
      };
      document.body.appendChild(wrap);
      st.wrap = wrap;
      st.box = wrap.firstChild;
    } else {
      host.insertAdjacentHTML('beforeend', '<div class="wt-veil"></div><div class="wt" role="dialog" aria-modal="true" aria-labelledby="wt-t" aria-describedby="wt-sub"></div>');
      st.box = host.querySelector('.wt');
      requestAnimationFrame(() => requestAnimationFrame(() => st && st.host === host && host.classList.add('sheeted')));
    }
    render('select');
    return true;
  }

  // keep: the picker removes the sheet with itself (its own closing).
  function teardown(keep) {
    const s = st;
    st = null;
    if (!s || keep) return;
    if (s.alone) s.wrap.remove();
    else {
      s.host.classList.remove('sheeted');
      const box = s.box;
      setTimeout(() => {
        if (box.isConnected && !box.parentNode.classList.contains('sheeted')) {
          box.parentNode.querySelector('.wt-veil')?.remove();
          box.remove();
        }
      }, 300);
    }
  }

  function cancel() {
    if (!st || st.busy) return;
    const cb = st.onCancel;
    teardown(false);
    cb && cb();
  }

  // ---------- keys ----------
  addEventListener('keydown', (e) => {
    if (!st || e.isComposing) return;
    const k = e.key;
    if (k === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      cancel();
      return;
    }
    if (k === 'Enter') {
      const a = document.activeElement;
      // Back, Show in Finder and the setup's links are buttons: Enter presses them. Anywhere else Enter makes the worktree.
      if (a && (a.id === 'wt-back' || a.id === 'wt-finder' || a.classList.contains('wt-link'))) return;
      e.preventDefault();
      e.stopPropagation();
      if (!st.busy) create();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && /^[1-5]$/.test(k)) {
      e.preventDefault();
      e.stopPropagation();
      if (!st.busy && !st.partial) {
        st.ai = Number(k) - 1;
        refreshSeg(false);
      }
      return;
    }
    const seg = document.activeElement?.closest?.('.wt-seg');
    if (seg && (k === 'ArrowRight' || k === 'ArrowLeft')) {
      e.preventDefault();
      if (!st.busy && !st.partial) {
        st.ai = (st.ai + (k === 'ArrowRight' ? 1 : AIS.length - 1)) % AIS.length;
        refreshSeg(true);
      }
      return;
    }
    if (k === 'Tab') {
      // The sheet is modal: Tab goes round inside it.
      const items = [...st.box.querySelectorAll('input:not(:disabled), textarea, button:not(:disabled):not([tabindex="-1"])')];
      if (!items.length) {
        e.preventDefault();
        return;
      }
      const i = items.indexOf(document.activeElement);
      const next = e.shiftKey ? (i <= 0 ? items.length - 1 : i - 1) : (i === items.length - 1 ? 0 : i + 1);
      e.preventDefault();
      items[next].focus();
    }
  }, true);

  // Gone without a word: the picker closed or another one opened (nothing may be left of it: a later ↩ must not make a worktree).
  function close() {
    asked++;
    if (!st || st.busy) return;
    const s = st;
    st = null;
    if (s.alone) s.wrap.remove();
    else {
      s.host.classList.remove('sheeted');
      s.box.parentNode?.querySelector('.wt-veil')?.remove();
      s.box.remove();
    }
  }

  window.Worktree = { open, close, step, isOpen: () => !!st, isBusy: () => !!(st && st.busy) };
})();

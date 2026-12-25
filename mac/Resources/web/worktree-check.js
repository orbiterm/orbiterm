'use strict';

// Check Merges: the sheet that says, before any of a repo's worktrees is merged, which would conflict with their base or
// with each other and in which files, which are behind or hold uncommitted work, how the user's test command did in them,
// and an order to merge them in. A page of worktree-ship.js's sheets (kind 'check': its box, keys and pieces, `kit`); the
// native side works it out (windows/src/mergecheck.js; the Mac app has none yet and never opens it). It only tells: a
// row's Merge… opens that worktree's own merge sheet, and tests run only when Run is pressed.
//   WorktreeCheck.html(sh, kit)   WorktreeCheck.wire(sh, kit)   WorktreeCheck.act(name, sh, kit)
(() => {
  const h = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const ON = new Set(['running', 'waiting']);

  // What the sheet remembers beside the native side's data: { moved, tests, testsOpen, cmd, err, out: worktree -> output }
  const mem = (sh) => (sh.chk ??= { moved: [], tests: sh.d.tests || {}, testsOpen: Object.keys(sh.d.tests || {}).length > 0, cmd: (sh.d.test || {}).command || '', err: '', out: new Map() });
  const rowOf = (sh, top) => sh.d.rows.find((r) => r.top === top);
  // The worktrees tests make sense in: those with a folder.
  const testable = (sh) => sh.d.rows.filter((r) => ['ready', 'uncommitted', 'over'].includes(r.state));

  const files = (list, kit) => {
    const names = list.map(kit.fl);
    return names.length > 3 ? t('worktree.check.files', { files: names.slice(0, 3).join(', '), count: names.length - 3 }) : kit.andList(names);
  };
  const line = (icon, text, cls = '') => `<p class="wt-note${cls}">${icon}<span>${text}</span></p>`;

  // Why a worktree is where it is in the order, in plain words.
  function reasons(sh, kit, g, o, i) {
    const r = rowOf(sh, o.top), base = kit.disp(g.base);
    const names = (tops) => kit.andList(tops.map((x) => kit.disp(rowOf(sh, x).branch)));
    const both = (list) => files([...new Set(list.flatMap((w) => w.files))], kit);
    const size = (x) => x.add + x.del;
    const out = [];
    if (r.problem) out.push(line(kit.mark('bad'), h(t('worktree.check.problem', { why: kit.T(r.problem) }))));
    else if (r.conflicts.length) {
      out.push(line(kit.mark('bad'), h(t('worktree.check.base', { base, files: files(r.conflicts, kit) }))));
      if (r.with.length) out.push(line(kit.mark('none'), h(t('worktree.check.also', { others: names(r.with.map((w) => w.top)), files: both(r.with) }))));
    } else if (o.files.length) {
      out.push(line(kit.mark('bad'), h(o.after.length ? t('worktree.check.after', { others: names(o.after), files: files(o.files, kit) }) : t('worktree.check.afterAll', { files: files(o.files, kit) }))));
    } else {
      const later = r.with.filter((w) => g.order.findIndex((x) => x.top === w.top) > i);
      if (later.length) {
        // Why this one first: the other isn't finished, or is the bigger change (mergecheck.js suggestOrder).
        const all = (fn) => later.every((w) => fn(rowOf(sh, w.top)));
        const why = !r.dirty && all((x) => x.dirty > 0) ? 'beforeDirty' : all((x) => size(x) > size(r)) ? 'before' : 'beforeAny';
        out.push(line(kit.mark('ok'), h(t(`worktree.check.${why}`, { base, others: names(later.map((w) => w.top)), files: both(later) }))));
      } else out.push(line(kit.mark('ok'), h(t(g.order.length > 1 ? 'worktree.check.clean' : 'worktree.check.cleanAlone', { base }))));
    }
    if (r.dirty) out.push(line(kit.I.warn, h(t('worktree.check.dirty', { count: r.dirty })), ' warn'));
    if (r.behind) out.push(line(kit.I.info, h(t('worktree.check.behind', { count: r.behind, base }))));
    return out.join('');
  }

  function testLine(sh, kit, r) {
    const m = mem(sh), x = m.tests[r.top];
    if (!x) return '';
    const n = sh.d.rows.indexOf(r);
    const kind = x.state === 'passed' ? 'ok' : x.state === 'running' ? 'run' : ['waiting', 'stopped'].includes(x.state) ? 'none' : 'bad';
    const out = m.out.get(r.top);
    const link = ON.has(x.state) || sh.d.streamer ? '' : ` <button class="wt-link" data-act="cout:${n}" aria-expanded="${!!out}">${h(t(out ? 'worktree.check.outputHide' : 'worktree.check.output'))}</button>`;
    return line(kit.mark(kind), `${h(t(`worktree.check.test.${x.state}`))}${x.old ? ` (${h(t('worktree.check.test.old'))})` : ''}${link}`, kind === 'ok' && !x.old ? '' : ' txt')
      + (out ? `${out.cut ? `<p class="wt-hint">${h(t('worktree.check.outputCut'))}</p>` : ''}<pre class="wt-out" tabindex="0">${h(out.text || t('worktree.check.outputNone'))}</pre>` : '');
  }

  const stat = (r) => `<span class="wt-stat"><span class="add">+${r.add}</span> <span class="del">−${r.del}</span></span>`;

  function rest(sh, kit, r) {
    const base = kit.disp(r.base);
    const say = { uncommitted: () => t('worktree.check.uncommitted', { count: r.dirty }), merged: () => t('worktree.check.merged', { base }) }[r.state];
    return `<li><div class="wt-orow"><b>${kit.nm(r.branch || r.folder)}</b></div>${line(kit.I.info, h(say ? say() : t(`worktree.check.${r.state}`)))}${testLine(sh, kit, r)}</li>`;
  }

  function tests(sh, kit) {
    const d = sh.d, m = mem(sh);
    if (!testable(sh).length || d.test.off) return '';
    if (!m.testsOpen) return `<p class="wt-hint"><button class="wt-link" data-act="ctests">${h(t('worktree.check.tests'))}</button></p>`;
    const on = Object.values(m.tests).some((x) => ON.has(x.state));
    const hint = d.test.hint && !m.cmd ? ` ${I18N.html('worktree.check.suggest', { command: d.test.hint, script: d.test.script })} <button class="wt-link" data-act="cuse">${h(t('worktree.setup.use'))}</button>` : '';
    return `<div class="wt-group"><label class="wt-lab" for="wt-tcmd">${h(t('worktree.check.command'))}</label>
      <div class="wt-cmdrow"><textarea class="wt-area wt-cmd" id="wt-tcmd" rows="1" maxlength="1000" spellcheck="false" autocomplete="off" autocapitalize="off" ${on ? 'disabled' : ''}>${h(m.cmd)}</textarea>
      ${on ? `<button class="wt-btn glass" data-act="cstop">${h(t('worktree.check.stop'))}</button>` : `<button class="wt-btn glass" data-act="crun" title="${h(t('worktree.check.runTip'))}" ${m.cmd.trim() ? '' : 'disabled'}>${h(t('worktree.check.run'))}</button>`}</div>
      <div aria-live="polite">${m.err ? `<p class="wt-err">${kit.I.warn}<span>${h(m.err)}</span></p>` : `<p class="wt-hint">${h(t('worktree.check.commandHint'))}${hint}</p>`}</div></div>`;
  }

  function html(sh, kit) {
    const d = sh.d;
    const head = (sub) => kit.head(kit.I.merge, h(t('worktree.check.title')), sub);
    if (sh.phase === 'load') return `${head('')}<p class="wt-note" role="status">${kit.mark('run')}<span>${h(t('worktree.check.loading'))}…</span></p><div class="wt-act">${kit.cancelBtn(t('ship.close'))}</div>`;
    const m = mem(sh);
    let out = head(`<b style="color:var(--txt2);font-weight:600">${kit.nm(d.repo)}</b> · ${h(t('worktree.check.sub', { count: d.rows.length }))}`);
    const names = [...new Set(m.moved.map((x) => x.name))];
    if (names.length) out += `<div class="wt-call warn" role="status">${kit.I.warn}<span>${I18N.html('worktree.check.moved', { count: names.length, names: kit.andList(names) })}</span></div>`;
    d.groups.forEach((g) => {
      out += `<div class="wt-group"><span class="wt-lab">${I18N.html('worktree.check.into', { base: kit.disp(g.base) })}</span><ol class="wt-commits wt-order">${g.order.map((o, i) => {
        const r = rowOf(sh, o.top), n = d.rows.indexOf(r);
        return `<li><div class="wt-orow"><span class="n">${i + 1}</span><b>${kit.nm(r.branch)}</b>${stat(r)}<button class="wt-link" data-act="cmerge:${n}" title="${h(t('worktree.check.mergeTip', { branch: kit.disp(r.branch) }))}">${h(t('worktree.check.merge'))}</button></div>${reasons(sh, kit, g, o, i)}${testLine(sh, kit, r)}</li>`;
      }).join('')}</ol></div>`;
    });
    const others = d.rows.filter((r) => r.state !== 'ready');
    if (others.length) out += `<div class="wt-group"><span class="wt-lab">${h(t('worktree.check.rest'))}</span><ul class="wt-commits wt-order">${others.map((r) => rest(sh, kit, r)).join('')}</ul></div>`;
    if (!d.rows.length) out += `<p class="wt-note">${kit.I.info}<span>${h(t('worktree.check.empty'))} <span class="sm">${h(t('worktree.check.emptyHint'))}</span></span></p>`;
    out += tests(sh, kit);
    if (d.groups.length) out += `<div class="wt-notes">${line(kit.I.info, h(t('worktree.check.info')))}</div>`;
    return `${out}<div class="wt-act">${kit.cancelBtn(t('ship.close'))}<button class="wt-btn ${names.length ? 'go' : 'glass'}" data-act="cagain">${h(t('worktree.check.again'))}</button></div>`;
  }

  // The native side is asked every few seconds what moved and how the tests do, as long as this very sheet is open.
  async function poll(sh, kit) {
    if (sh.chkTimer || sh.phase !== 'form') return;
    sh.chkTimer = setTimeout(async () => {
      const s = kit.live() === sh && sh.kind === 'check' && sh.phase === 'form' ? await API.shipCheck('State', sh.top).catch(() => null) : null;
      sh.chkTimer = 0;
      if (kit.live() !== sh || sh.kind !== 'check' || sh.phase !== 'form') return;
      if (s && !s.error) take(sh, kit, s);
      poll(sh, kit);
    }, Object.values(mem(sh).tests).some((x) => ON.has(x.state)) ? 1000 : 4000);
  }
  // Drawn again only when something differs: a text being read or typed stays as it is.
  function take(sh, kit, s) {
    const m = mem(sh);
    const key = () => JSON.stringify([m.moved, Object.entries(m.tests).map(([k, x]) => [k, x.state, x.old])]);
    const was = key();
    if (s.moved) m.moved = s.moved;
    if (s.tests) {
      for (const [top, x] of Object.entries(s.tests)) if (ON.has(x.state)) m.out.delete(top);
      m.tests = s.tests;
    }
    if (key() !== was) kit.render('keep');
  }

  function wire(sh, kit) {
    if (sh.phase !== 'form') return;
    const cmd = sh.box.querySelector('#wt-tcmd');
    if (cmd) {
      const m = mem(sh);
      const grow = () => {
        cmd.style.height = 'auto';
        cmd.style.height = cmd.scrollHeight + 2 + 'px';
      };
      grow();
      cmd.oninput = () => {
        const had = !!m.cmd;
        m.cmd = cmd.value;
        grow();
        if (m.err || had !== !!m.cmd) {
          m.err = '';
          kit.render('keep');
        } else sh.box.querySelector('[data-act="crun"]').disabled = !m.cmd.trim();
      };
    }
    sh.box.querySelectorAll('.wt-out').forEach((p) => (p.scrollTop = p.scrollHeight));
    poll(sh, kit);
  }

  /** A button of this page; false when it isn't one of them (Close). */
  function act(name, sh, kit) {
    const [a, n] = name.split(':');
    const m = mem(sh), r = n == null ? null : sh.d.rows[Number(n)];
    if (a === 'cagain' || a === 'go') {
      const { cmd, testsOpen } = m;
      kit.reload().then((ok) => {
        if (!ok) return;
        Object.assign(mem(sh), { cmd: cmd || mem(sh).cmd, testsOpen: testsOpen || mem(sh).testsOpen });
        kit.render('keep');
      });
    } else if (a === 'cmerge' && r) API.shipCheck('Merge', sh.top, { wt: r.top }).catch(() => {});
    else if (a === 'ctests') {
      m.testsOpen = true;
      kit.render('keep');
      sh.box.querySelector('#wt-tcmd')?.focus();
    } else if (a === 'cuse') {
      m.cmd = sh.d.test.hint;
      kit.render('keep');
      sh.box.querySelector('#wt-tcmd')?.focus();
    } else if (a === 'crun') {
      if (!m.cmd.trim()) return true;
      API.shipCheck('Test', sh.top, { wts: testable(sh).map((x) => x.top), command: m.cmd.trim() }).catch(() => ({ error: t('ship.err.noAnswer') })).then((x) => {
        if (kit.live() !== sh || sh.phase !== 'form') return;
        clearTimeout(sh.chkTimer);
        sh.chkTimer = 0;
        m.err = (x && x.error) || '';
        if (x && x.tests) {
          m.out.clear();
          m.tests = x.tests;
        }
        kit.render('keep');
      });
    } else if (a === 'cstop') API.shipCheck('Stop', sh.top).catch(() => {});
    else if (a === 'cout' && r) {
      if (m.out.delete(r.top)) kit.render('keep');
      else API.shipCheck('Output', sh.top, { wt: r.top }).then((x) => {
        if (kit.live() !== sh || !x) return;
        m.out.set(r.top, x);
        kit.render('keep');
      }, () => {});
    } else return false;
    return true;
  }

  window.WorktreeCheck = { html, wire, act };
})();

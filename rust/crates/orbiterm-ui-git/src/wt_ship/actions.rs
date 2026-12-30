//! What the sheet does: load, step, create, merge, delete and their results.
use super::*;

impl ShipSheet {
    /// Reads what the sheet shows, again or for another kind; `fail` is said on the fresh page.
    pub(super) fn load(&mut self, kind: ShipKind, fail: Option<Fail>, window: &mut Window, cx: &mut Context<Self>) {
        self.seq += 1;
        let (seq, top) = (self.seq, self.top.clone());
        (self.kind, self.phase) = (kind, Phase::Load);
        window.focus(&self.focus, cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx.background_executor().spawn(async move { read(kind, &top) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.seq != seq {
                    return;
                }
                let Some(r) = r else {
                    layer::toast(t("wtship.err.notWorktree"), cx);
                    return close(window, cx);
                };
                this.show(Data::new(r, &this.top, this.from.as_ref().and_then(|f| f.chat.as_deref()), cx), fail, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn show(&mut self, d: Data, fail: Option<Fail>, window: &mut Window, cx: &mut Context<Self>) {
        let title = ship_sheet::suggest_title(&d.title, d.create.as_ref(), &d.s.branch, d.mask.is_some()).text;
        let body = d.create.as_ref().map(|c| c.body.clone()).unwrap_or_default();
        self.into = d.create.as_ref().and_then(|c| c.into.first().cloned()).unwrap_or_else(|| d.s.base.clone());
        (self.menu, self.also_branch, self.pushed, self.unsent, self.k) = (false, false, false, None, 0);
        (self.steps, self.names, self.fail) = (vec![], vec![], fail);
        self.conflicts = d.merge.as_ref().map(|m| m.conflicts.clone()).or(d.prmerge.as_ref().map(|m| m.conflicts.clone())).unwrap_or_default();
        self.line.update(cx, |i, cx| i.set_value(title, window, cx));
        self.text.update(cx, |b, cx| b.set_value(body, window, cx));
        let types = self.kind == ShipKind::Create || (self.kind == ShipKind::Merge && d.s.dirty > 0);
        self.data = Some(Rc::new(d));
        self.set_phase(Phase::Form, cx);
        if types {
            // WebKit selects all of a field that is focused and shows its end; Chromium only the title, which its page selects.
            let webkit = cfg!(target_os = "macos");
            let whole = self.kind == ShipKind::Create;
            self.line.update(cx, |i, cx| {
                i.focus(window, cx);
                if webkit {
                    i.set_selected_range(0..i.value().len(), cx);
                } else if whole {
                    i.select_all(window, cx);
                }
            });
        } else {
            self.focus_main(window, cx);
        }
    }

    pub(super) fn set_phase(&mut self, phase: Phase, cx: &mut Context<Self>) {
        self.phase = phase;
        // The page says it in a status region: it worked.
        if let Some(d) = &self.data {
            let (base, branch) = (d.nm(&d.s.base), d.nm(&d.s.branch));
            let said = match &self.phase {
                Phase::PrOpen { number, .. } => Some(tp("ship.create.open", &[("number", &number.to_string())])),
                Phase::Merged { .. } => Some(tp("ship.merge.isIn", &[("branch", &branch), ("base", &base)])),
                Phase::PrMerged { queued } => d.s.pr.as_ref().map(|p| tp(if *queued { "ship.pr.queued" } else { "ship.pr.merged" }, &[("number", &p.number.to_string())])),
                _ => None,
            };
            if let Some(said) = said {
                announce(said, Weight::Soon, cx);
            }
        }
        let off = !matches!(self.phase, Phase::Form);
        self.line.update(cx, |i, cx| i.set_disabled(off, cx));
        self.text.update(cx, |i, cx| i.set_disabled(off, cx));
        cx.notify();
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.phase, Phase::Busy)
    }

    /// The keyboard on the main button; on the other one where it is off or red.
    pub(super) fn focus_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let red = self.kind == ShipKind::Delete && self.data.as_ref().and_then(|d| d.delete_state(self.also_branch)).is_some_and(|(s, _)| s.loses);
        let form = matches!(self.phase, Phase::Form);
        let h = self.stops.find(if form && (red || self.off()) { "close" } else { "go" }, cx);
        window.focus(&h, cx);
    }

    pub(super) fn step(&mut self, top: &str, name: &str, cx: &mut Context<Self>) {
        if top == self.top
            && self.busy()
            && let Some(i) = self.names.iter().position(|n| *n == name)
        {
            self.k = i;
            if let Some(text) = self.steps.get(i) {
                announce(text.clone(), Weight::Soon, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu {
            self.leave_into(window, cx);
        } else if !self.busy() {
            close(window, cx);
        }
    }

    pub(super) fn begin(&mut self, steps: Vec<String>, names: Vec<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        (self.steps, self.names, self.k, self.fail, self.unsent, self.menu) = (steps, names, 0, None, None, false);
        window.focus(&self.focus, cx);
        self.set_phase(Phase::Busy, cx);
    }

    /// `said`: the head line when git or GitHub gave no reason.
    pub(super) fn failed(&mut self, f: Failure, said: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = (!self.names.is_empty()).then(|| self.k.min(self.names.len() - 1));
        let title = if f.title.is_empty() { t(said) } else { f.title };
        // The page's alert: said at once.
        announce(format!("{title} {}", f.text), Weight::Next, cx);
        self.fail = Some(Fail { title, text: f.text, git: f.git, at });
        self.set_phase(Phase::Form, cx);
        self.focus_main(window, cx);
    }

    /// Enter: the sheet's main thing. A red main button is never pressed by it: nobody reads before they press it.
    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::PrOpen { .. } => self.open_pr(cx),
            Phase::Merged { .. } | Phase::PrMerged { .. } => self.load(ShipKind::Delete, None, window, cx),
            Phase::Form => {
                let red = self.data.as_ref().and_then(|d| d.delete_state(self.also_branch)).is_some_and(|(s, _)| s.loses);
                if !red {
                    self.main(window, cx);
                }
            }
            _ => {}
        }
    }

    /// The main button of the form, as it stands.
    pub(super) fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Form) || self.off() {
            return;
        }
        match self.conflict() {
            Some(prompt) if self.data.as_ref().is_some_and(|d| d.ai.is_some()) => self.ask(prompt, window, cx),
            Some(prompt) => self.copy(prompt, cx),
            None => match self.kind {
                ShipKind::Create => self.create(window, cx),
                ShipKind::Merge => self.merge(window, cx),
                ShipKind::PrMerge => self.merge_pr(window, cx),
                ShipKind::Delete => self.delete(window, cx),
            },
        }
    }

    /// Something on the page stops its main button.
    pub(super) fn off(&self) -> bool {
        let Some(d) = &self.data else { return true };
        match self.kind {
            ShipKind::Create => d.create.iter().flat_map(|c| c.leftovers.iter().flatten()).any(|f| f.big),
            ShipKind::Merge => self.conflicts.is_empty() && d.merge.as_ref().is_none_or(|m| m.problem.is_some() || m.in_middle || !m.blocked.is_empty()),
            ShipKind::PrMerge => d.s.pr.is_none(),
            ShipKind::Delete => d.delete_state(self.also_branch).is_none_or(|(s, _)| s.blocked),
        }
    }

    /// The words an AI gets when both sides changed the same lines (always English); None: there is no conflict.
    pub(super) fn conflict(&self) -> Option<String> {
        let d = self.data.as_ref()?;
        match self.kind {
            ShipKind::Merge if !self.conflicts.is_empty() => Some(ship_sheet::conflict_prompt(&self.conflicts, &d.s.base, &d.remote_name(), "merge")),
            ShipKind::PrMerge if d.s.pr.as_ref()?.mergeable == "CONFLICTING" => Some(ship_sheet::conflict_prompt(&self.conflicts, &d.pr_base(), &d.remote_name(), "prmerge")),
            _ => None,
        }
    }

    pub(super) fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let title = self.line.read(cx).value().trim().to_string();
        if title.is_empty() {
            return self.line.update(cx, |i, cx| i.focus(window, cx));
        }
        let text = self.text.read(cx).value().to_string();
        let (steps, names) = (ship_sheet::create_steps(&d.s), ship_sheet::create_step_names(&d.s));
        let rx = model_source::ship().create_pr(&self.top, &title, &text, &self.into, CancelToken::new());
        self.begin(steps, names, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.created(out, window, cx));
        })
        .detach();
    }

    pub(super) fn created(&mut self, out: PrOutcome, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let branch = d.nm(&d.s.branch);
        match out {
            PrOutcome::Failed(f) => return self.failed(f, "ship.err.generic", window, cx),
            PrOutcome::Done { url, number } => {
                self.set_phase(Phase::PrOpen { number, url }, cx);
                return self.focus_main(window, cx);
            }
            PrOutcome::Browser { url } => {
                if let Some(url) = d.s.remote.as_ref().and_then(|r| Ship::open_url(&url, &r.host)) {
                    cx.open_url(&url);
                }
                layer::toast(tp("ship.note.pushedBrowser", &[("branch", &branch), ("host", &d.host_name())]), cx);
            }
            PrOutcome::PushedOnly => layer::toast(tp("ship.note.onRemote", &[("branch", &branch), ("remote", &d.nm(&d.remote_name()))]), cx),
        }
        close(window, cx);
    }

    pub(super) fn merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let message = self.line.read(cx).value().trim().to_string();
        if d.s.dirty > 0 && message.is_empty() {
            return self.line.update(cx, |i, cx| i.focus(window, cx));
        }
        let (steps, names) = (ship_sheet::merge_steps(&d.s), ship_sheet::merge_step_names(&d.s));
        let rx = model_source::ship().merge_local(&self.top, &message, CancelToken::new());
        self.begin(steps, names, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                match out {
                    MergeOutcome::Failed(f) => return this.failed(f, "ship.err.mergeFailed", window, cx),
                    MergeOutcome::Done { commits, .. } => this.set_phase(Phase::Merged { commits }, cx),
                    MergeOutcome::Conflict { conflicts, .. } => {
                        this.conflicts = conflicts;
                        this.set_phase(Phase::Form, cx);
                    }
                    MergeOutcome::Blocked { blocked, .. } => {
                        if let Some(m) = this.data.as_mut().and_then(Rc::get_mut).and_then(|d| d.merge.as_mut()) {
                            m.blocked = blocked;
                        }
                        this.set_phase(Phase::Form, cx);
                    }
                    MergeOutcome::Middle { .. } => {
                        if let Some(m) = this.data.as_mut().and_then(Rc::get_mut).and_then(|d| d.merge.as_mut()) {
                            m.in_middle = true;
                        }
                        this.set_phase(Phase::Form, cx);
                    }
                }
                this.focus_main(window, cx);
            });
        })
        .detach();
    }

    pub(super) fn merge_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pr, d)) = self.data.as_ref().and_then(|d| Some((d.s.pr.clone()?, d))) else { return };
        let method = d.prmerge.as_ref().map_or("merge", |m| m.method.as_str());
        let rx = model_source::ship().merge_pr(&self.top, pr.number, &pr.head_sha, method, CancelToken::new());
        self.begin(vec![tp("ship.step.mergingPr", &[("number", &pr.number.to_string())])], vec!["merge"], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, window, cx| match out {
                Err(f) => this.failed(f, "ship.err.prFailed", window, cx),
                Ok(queued) => {
                    this.set_phase(Phase::PrMerged { queued }, cx);
                    this.focus_main(window, cx);
                }
            });
        })
        .detach();
    }

    /// First what stands in the way, looked at again; then the chats and terminals that are open here end, only the ones the
    /// sheet named; then the folder goes to the Trash, and the branch when it is safe or the user ticked it.
    pub(super) fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let Some((st, page)) = d.delete_state(self.also_branch) else { return };
        let (force, sha) = (st.loses, d.s.local_sha.clone());
        let branch_too = self.also_branch || (page.safe && !d.s.detached);
        let (steps, names) = (ship_sheet::delete_steps(&d.s, &st, page, self.also_branch), ship_sheet::delete_step_names(&d.s, &st, page, self.also_branch));
        let shown: HashSet<String> = d.live.iter().map(|l| l.id.clone()).collect();
        let host = app::host(cx);
        let live = live_in(&self.top, cx);
        let fail = |title: String, text: &str, kind| ship_ops::failure(title, t(text), kind);
        self.begin(steps, names, window, cx);
        if live.iter().map(|l| l.id.clone()).collect::<HashSet<_>>() != shown {
            return self.not_deleted(fail(t("wtship.err.changed.title"), "wtship.err.changed.text", FailKind::Changed), window, cx);
        }
        if let Some(l) = live.iter().find(|l| l.working) {
            return self.not_deleted(fail(tp("wtship.err.working.title", &[("name", &l.name)]), "wtship.err.working.text", FailKind::Working), window, cx);
        }
        if let Some(l) = live.iter().find(|l| !l.in_app) {
            return self.not_deleted(fail(tp("wtship.err.outside.title", &[("name", &l.name)]), "wtship.err.outside.text", FailKind::Outside), window, cx);
        }
        let first = live.first().map(|l| l.name.clone());
        let top = self.top.clone();
        let win = window.window_handle();
        let ship = model_source::ship();
        // Once the chats ended the delete goes on, even if this window closes meanwhile.
        cx.spawn(async move |this, cx| {
            let mut out: Result<ship_ops::Deleted, Failure> = match ship.delete_check(&top, branch_too, force, &sha).recv().await {
                Ok(Some(stop)) => Err(stop),
                Ok(None) => Ok(ship_ops::Deleted { branch: String::new(), sha: String::new(), branch_kept: true, branch_error: None }),
                Err(_) => Err(ship_ops::failure(t("ship.err.deleteFailed"), "", FailKind::Git)),
            };
            if let (Ok(_), Some(name), Some(h)) = (&out, first, host.clone()) {
                let _ = this.update(cx, |this, cx| this.step(&top, "end", cx));
                let ended = cx.update(|cx| h.end_sessions(&top, cx));
                if !ended.await {
                    out = Err(ship_ops::failure(tp("wtship.err.end.title", &[("name", &name)]), t("wtship.err.end.text"), FailKind::End));
                }
            }
            if out.is_ok() {
                out = match ship.delete(&top, branch_too, force, &sha, CancelToken::new()).recv().await {
                    Ok(r) => r,
                    Err(_) => Err(ship_ops::failure(t("ship.err.deleteFailed"), "", FailKind::Git)),
                };
            }
            if let (Ok(gone), Some(h)) = (&out, &host) {
                cx.update(|cx| h.deleted(&top, &gone.branch, &gone.sha, gone.branch_kept, cx));
            }
            let _ = win.update(cx, |_, window, cx| this.update(cx, |this, cx| this.deleted(out, window, cx)));
        })
        .detach();
    }

    pub(super) fn deleted(&mut self, out: Result<ship_ops::Deleted, Failure>, window: &mut Window, cx: &mut Context<Self>) {
        match out {
            Err(f) => self.not_deleted(f, window, cx),
            Ok(gone) => {
                if let (true, Some(error), Some(d)) = (gone.branch_kept, &gone.branch_error, &self.data) {
                    layer::toast(tp("ship.note.branchKept", &[("branch", &d.nm(&d.s.branch)), ("error", &d.words(error))]), cx);
                }
                close(window, cx);
            }
        }
    }

    /// When what the sheet showed is old (a chat came up, a commit was made) it is read again, and then decided on.
    pub(super) fn not_deleted(&mut self, f: Failure, window: &mut Window, cx: &mut Context<Self>) {
        if f.kind == FailKind::Changed {
            return self.load(ShipKind::Delete, Some(Fail { title: f.title, text: f.text, git: String::new(), at: None }), window, cx);
        }
        self.failed(f, "ship.err.deleteFailed", window, cx);
    }

    pub(super) fn ask(&mut self, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        self.unsent = None;
        let (Some(h), Some(sid)) = (app::host(cx), self.data.as_ref().and_then(|d| d.ai.as_ref()).map(|a| a.sid.clone())) else { return };
        let sent = h.ask_ai(&sid, &prompt, cx);
        let view = cx.entity_id();
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| match sent {
                Ok(()) => window.defer(cx, move |window, cx| {
                    layer::close_view(view, window, cx);
                    h.show_chat(&sid, window, cx);
                }),
                Err(why) => {
                    this.unsent = Some(if why.is_empty() { t("ship.err.sendFailed") } else { why });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn copy(&mut self, prompt: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(prompt));
        layer::toast(t("ship.note.copied"), cx);
    }

    pub(super) fn open_pr(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let url = if let Phase::PrOpen { url, .. } = &self.phase { url.clone() } else { d.s.pr.as_ref().map(|p| p.url.clone()).unwrap_or_default() };
        match d.s.remote.as_ref().and_then(|r| Ship::open_url(&url, &r.host)) {
            Some(url) => cx.open_url(&url),
            None => layer::toast(t("ship.note.openPrOnHost"), cx),
        }
    }

    pub(super) fn push_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = model_source::ship().push_base(&self.top);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, _, cx| match out {
                Ok(()) => {
                    this.pushed = true;
                    cx.notify();
                }
                Err(f) => {
                    let title = if f.title.is_empty() { t("ship.err.pushFailed") } else { f.title.clone() };
                    let said = this.data.as_ref().map_or(title.clone(), |d| d.words(&title));
                    announce(said.clone(), Weight::Next, cx);
                    layer::toast_error(said, cx)
                }
            });
        })
        .detach();
    }

    /// Source Control on a folder, with the sheet gone.
    pub(super) fn show_changes(&mut self, root: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity_id();
        window.defer(cx, move |window, cx| {
            layer::close_view(view, window, cx);
            crate::open_repo(&root, window, cx);
        });
    }
}

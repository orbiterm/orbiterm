//! The sheets of a worktree's next step (worktree-ship.js): Create a pull request, Merge, Merge PR, Delete. They read git when
//! they open, and nothing is done until a sheet's own button is pressed.

use crate::look::{code_font, u};
use crate::parts_sheet::*;
use crate::worktree_ui::{self as app, ShipAi};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Enter, Input, InputEvent, InputState, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_git::model_source;
use orbiterm_git::run::CancelToken;
use orbiterm_git::ship::{self, ChecksKind, RemoteKind, WorktreeStatus};
use orbiterm_git::ship_ops::{self, CreatePage, DeletePage, FailKind, Failure, MergeOutcome, MergePage, PrMergePage, PrOutcome};
use orbiterm_git::ship_sheet::{self, DeleteState, Live, Via};
use orbiterm_git::ship_state::{Ship, ShipEvent};
use orbiterm_git::text::{and_list, here, list, pl, trash_name};
use orbiterm_git::worktrees::{self, StepState};
use orbiterm_model::streamer;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::{c, ca, kbd, layer, shape};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const MOD: &str = if cfg!(windows) { "Ctrl" } else { "\u{2318}" };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShipKind {
    Create,
    Merge,
    PrMerge,
    Delete,
}

/// Everything a sheet shows, read when it opened.
struct Data {
    s: WorktreeStatus,
    repo: String,
    folder: String,
    title: String,
    create: Option<CreatePage>,
    merge: Option<MergePage>,
    prmerge: Option<PrMergePage>,
    delete: Option<DeletePage>,
    live: Vec<Live>,
    /// Who is working in the base's folder: a merge changes files there.
    base_live: Vec<String>,
    ai: Option<ShipAi>,
    /// Streamer mode: the made-up name of every real one on the page. The work is done with the real ones.
    mask: Option<HashMap<String, String>>,
}

enum Phase {
    Load,
    Form,
    Busy,
    /// It worked: the pull request's number and address, the merge's commits, whether GitHub queued it.
    PrOpen { number: u64, url: String },
    Merged { commits: u32 },
    PrMerged { queued: bool },
}

struct Fail {
    title: String,
    text: String,
    git: String,
    /// The step it stopped at.
    at: Option<usize>,
}

pub struct ShipSheet {
    kind: ShipKind,
    top: String,
    /// The chat whose header asked.
    from: Option<String>,
    data: Option<Rc<Data>>,
    phase: Phase,
    /// The pull request's title, or the message of the commit before a merge.
    line: Entity<InputState>,
    text: Entity<TextareaState>,
    into: String,
    menu: bool,
    also_branch: bool,
    steps: Vec<String>,
    names: Vec<&'static str>,
    k: usize,
    fail: Option<Fail>,
    /// Why nothing was typed to the AI.
    unsent: Option<String>,
    conflicts: Vec<String>,
    pushed: bool,
    seq: u64,
    focus: FocusHandle,
    stops: Stops,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

thread_local! {
    static OPEN: RefCell<Vec<(WindowId, WeakEntity<ShipSheet>)>> = const { RefCell::new(Vec::new()) };
}

/// The app passes on what `model_source::events()` delivers: a sheet at work moves to the step it names.
pub fn on_ship_event(event: &ShipEvent, cx: &mut App) {
    let ShipEvent::Step(top, step) = event else { return };
    let open: Vec<_> = OPEN.with(|o| o.borrow().iter().filter_map(|(_, w)| w.upgrade()).collect());
    for sheet in open {
        sheet.update(cx, |s, cx| s.step(top, step, cx));
    }
}

/// Opens one of the sheets for a worktree's folder, instead of the one its window shows; `from`: the chat it was asked from.
pub(crate) fn open_sheet(kind: ShipKind, top: &str, from: Option<&str>, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let open = OPEN.with(|o| o.borrow().iter().find(|(w, s)| *w == id && s.upgrade().is_some()).and_then(|(_, s)| s.upgrade()));
    if let Some(open) = open.filter(|_| layer::has_sheet(window, cx)) {
        if open.read(cx).busy() {
            return;
        }
        layer::close_sheet(window, cx);
    }
    let view = cx.new(|cx| ShipSheet::new(kind, top, from, window, cx));
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.retain(|(_, s)| s.upgrade().is_some());
        o.push((id, view.downgrade()));
    });
    layer::sheet_bare(view, window, cx);
}

/// What a sheet reads, on a thread.
struct Read {
    s: WorktreeStatus,
    create: Option<CreatePage>,
    merge: Option<MergePage>,
    prmerge: Option<PrMergePage>,
    delete: Option<DeletePage>,
    base_top: Option<String>,
}

fn read(kind: ShipKind, top: &str) -> Option<Read> {
    let s = model_source::ship().read(top)?;
    let when = |k: ShipKind| (kind == k).then_some(&s);
    Some(Read {
        create: when(ShipKind::Create).map(ship_ops::create_page),
        merge: when(ShipKind::Merge).map(ship_ops::merge_check),
        prmerge: when(ShipKind::PrMerge).map(ship_ops::pr_merge_page),
        delete: when(ShipKind::Delete).map(ship_ops::delete_page),
        base_top: s.base_folder.as_ref().and_then(|b| worktrees::info(b)).map(|i| i.top),
        s,
    })
}

/// The chats and terminals in a folder, as the sheet's own rules take them.
fn live_in(top: &str, cx: &mut App) -> Vec<Live> {
    let all = app::host(cx).map(|h| h.live(top, cx)).unwrap_or_default();
    all.into_iter().map(|l| Live { working: matches!(l.status.as_str(), "busy" | "waiting"), kind: if l.chat { "chat" } else { "terminal" }.into(), id: l.id, name: l.name, in_app: l.in_app }).collect()
}

fn leaf(p: &str) -> String {
    p.trim_end_matches(['/', '\\']).rsplit(|c| c == '/' || (cfg!(windows) && c == '\\')).next().unwrap_or(p).to_string()
}

impl Data {
    fn new(r: Read, top: &str, from: Option<&str>, cx: &mut App) -> Data {
        let base_live = r.base_top.map(|b| live_in(&b, cx).into_iter().filter(|l| l.kind == "chat").map(|l| l.name).collect()).unwrap_or_default();
        let host = app::host(cx);
        let mut d = Data {
            repo: ship::repo_name(&r.s.main),
            folder: leaf(top),
            title: host.as_ref().and_then(|h| h.title(top, cx)).unwrap_or_default(),
            create: r.create,
            merge: r.merge,
            prmerge: r.prmerge,
            delete: r.delete,
            live: live_in(top, cx),
            base_live,
            ai: host.and_then(|h| h.ai(top, from, cx)),
            mask: None,
            s: r.s,
        };
        if streamer::on() {
            d.hide();
        }
        d
    }

    /// Made-up names for everything real on the page; the chat's title and the texts git wrote are left out, so they are typed.
    fn hide(&mut self) {
        let mut map = HashMap::new();
        let mut add = |kind: &str, v: &str| {
            if !v.is_empty() {
                map.insert(v.to_string(), streamer::fake(kind, v));
            }
        };
        let s = &self.s;
        for v in [&self.repo, &s.main, &self.folder, &leaf(s.base_folder.as_deref().unwrap_or(""))] {
            add("project", v);
        }
        for v in [&s.branch, &s.base] {
            add("branch", v);
        }
        if let Some(r) = &s.remote {
            for v in [&r.host, &r.owner, &r.repo] {
                add("project", v);
            }
            add("branch", &r.name);
        }
        for f in &s.dirty_files {
            add("file", f);
        }
        if let Some(p) = &s.pr {
            add("title", &p.title);
            add("branch", &p.base);
        }
        if let Some(c) = &mut self.create {
            for v in &c.commits {
                add("title", &v.subject);
            }
            for v in &c.into {
                add("branch", v);
            }
            for v in c.leftovers.iter().flatten() {
                add("file", &v.path);
            }
            c.body.clear();
            c.single_commit.clear();
        }
        if let Some(m) = &self.merge {
            for (_, subject) in &m.commits {
                add("title", subject);
            }
            for f in m.conflicts.iter().chain(&m.blocked) {
                add("file", f);
            }
        }
        for f in self.prmerge.iter().flat_map(|m| &m.conflicts) {
            add("file", f);
        }
        for f in self.delete.iter().flat_map(|d| &d.nested) {
            add("project", f);
        }
        for v in [Some(&s.top), s.base_folder.as_ref()].into_iter().flatten() {
            map.insert(v.clone(), streamer::folder(v));
        }
        self.title.clear();
        self.mask = Some(map);
    }

    /// A name as shown.
    fn nm(&self, s: &str) -> String {
        match &self.mask {
            Some(m) => m.get(s).cloned().unwrap_or_else(|| "\u{2026}".into()),
            None => s.to_string(),
        }
    }

    /// A file, by its own name.
    fn file(&self, f: &str) -> String {
        if self.mask.is_some() { self.nm(f) } else { leaf(f) }
    }

    /// A sentence with real names in it, as shown.
    fn words(&self, s: &str) -> String {
        let Some(m) = &self.mask else { return s.to_string() };
        let mut keys: Vec<&String> = m.keys().collect();
        keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
        keys.into_iter().fold(s.to_string(), |s, k| s.replace(k.as_str(), &m[k]))
    }

    fn host_name(&self) -> String {
        self.s.remote.as_ref().map_or_else(|| t("ship.theHost"), |r| if r.kind == RemoteKind::Other { self.nm(&r.host) } else { r.label() })
    }

    fn remote_name(&self) -> String {
        self.s.remote.as_ref().map_or("origin".into(), |r| r.name.clone())
    }

    /// The base's folder, by its name.
    fn there(&self) -> String {
        self.nm(&self.s.base_folder.as_deref().map_or_else(|| self.repo.clone(), leaf))
    }

    fn pr_base(&self) -> String {
        self.s.pr.as_ref().map(|p| p.base.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| self.s.base.clone())
    }

    fn delete_state(&self, also_branch: bool) -> Option<(DeleteState, &DeletePage)> {
        let page = self.delete.as_ref()?;
        Some((ship_sheet::delete_state(page, &self.live, also_branch, self.s.locked), page))
    }
}

impl ShipSheet {
    fn new(kind: ShipKind, top: &str, from: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| InputState::new(window, cx));
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 8));
        let subs = vec![
            cx.subscribe_in(&line, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                _ => cx.notify(),
            }),
            cx.observe(&text, |_, _, cx| cx.notify()),
        ];
        let mut me = ShipSheet {
            kind,
            top: top.to_string(),
            from: from.map(String::from),
            data: None,
            phase: Phase::Load,
            line,
            text,
            into: String::new(),
            menu: false,
            also_branch: false,
            steps: vec![],
            names: vec![],
            k: 0,
            fail: None,
            unsent: None,
            conflicts: vec![],
            pushed: false,
            seq: 0,
            focus: cx.focus_handle(),
            stops: Stops::default(),
            scroll: ScrollHandle::new(),
            _subs: subs,
        };
        me.load(kind, None, window, cx);
        me
    }

    /// Reads what the sheet shows, again or for another kind; `fail` is said on the fresh page.
    fn load(&mut self, kind: ShipKind, fail: Option<Fail>, window: &mut Window, cx: &mut Context<Self>) {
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
                this.show(Data::new(r, &this.top, this.from.as_deref(), cx), fail, window, cx);
            });
        })
        .detach();
    }

    fn show(&mut self, d: Data, fail: Option<Fail>, window: &mut Window, cx: &mut Context<Self>) {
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
            self.line.update(cx, |i, cx| {
                i.focus(window, cx);
                i.select_all(window, cx);
            });
        } else {
            self.focus_main(window, cx);
        }
    }

    fn set_phase(&mut self, phase: Phase, cx: &mut Context<Self>) {
        self.phase = phase;
        let off = !matches!(self.phase, Phase::Form);
        self.line.update(cx, |i, cx| i.set_disabled(off, cx));
        self.text.update(cx, |i, cx| i.set_disabled(off, cx));
        cx.notify();
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Busy)
    }

    /// The keyboard on the main button, but never on a red one.
    fn focus_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let red = self.kind == ShipKind::Delete && self.data.as_ref().and_then(|d| d.delete_state(self.also_branch)).is_some_and(|(s, _)| s.loses || s.blocked);
        let h = if red { self.focus.clone() } else { self.stops.get("go", cx) };
        window.focus(&h, cx);
    }

    fn step(&mut self, top: &str, name: &str, cx: &mut Context<Self>) {
        if top == self.top
            && self.busy()
            && let Some(i) = self.names.iter().position(|n| *n == name)
        {
            self.k = i;
            cx.notify();
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu {
            self.menu = false;
            cx.notify();
        } else if !self.busy() {
            close(window, cx);
        }
    }

    fn begin(&mut self, steps: Vec<String>, names: Vec<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        (self.steps, self.names, self.k, self.fail, self.unsent, self.menu) = (steps, names, 0, None, None, false);
        window.focus(&self.focus, cx);
        self.set_phase(Phase::Busy, cx);
    }

    fn failed(&mut self, f: Failure, window: &mut Window, cx: &mut Context<Self>) {
        let at = (!self.names.is_empty()).then(|| self.k.min(self.names.len() - 1));
        self.fail = Some(Fail { title: f.title, text: f.text, git: f.git, at });
        self.set_phase(Phase::Form, cx);
        self.focus_main(window, cx);
    }

    /// Enter: the sheet's main thing. A red main button is never pressed by it: nobody reads before they press it.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn off(&self) -> bool {
        let Some(d) = &self.data else { return true };
        match self.kind {
            ShipKind::Create => d.create.iter().flat_map(|c| c.leftovers.iter().flatten()).any(|f| f.big),
            ShipKind::Merge => self.conflicts.is_empty() && d.merge.as_ref().is_none_or(|m| m.problem.is_some() || m.in_middle || !m.blocked.is_empty()),
            ShipKind::PrMerge => d.s.pr.is_none(),
            ShipKind::Delete => d.delete_state(self.also_branch).is_none_or(|(s, _)| s.blocked),
        }
    }

    /// The words an AI gets when both sides changed the same lines (always English); None: there is no conflict.
    fn conflict(&self) -> Option<String> {
        let d = self.data.as_ref()?;
        match self.kind {
            ShipKind::Merge if !self.conflicts.is_empty() => Some(ship_sheet::conflict_prompt(&self.conflicts, &d.s.base, &d.remote_name(), "merge")),
            ShipKind::PrMerge if d.s.pr.as_ref()?.mergeable == "CONFLICTING" => Some(ship_sheet::conflict_prompt(&self.conflicts, &d.pr_base(), &d.remote_name(), "prmerge")),
            _ => None,
        }
    }

    // ---------- doing ----------

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn created(&mut self, out: PrOutcome, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let branch = d.nm(&d.s.branch);
        match out {
            PrOutcome::Failed(f) => return self.failed(f, window, cx),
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

    fn merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    MergeOutcome::Failed(f) => return this.failed(f, window, cx),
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

    fn merge_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pr, d)) = self.data.as_ref().and_then(|d| Some((d.s.pr.clone()?, d))) else { return };
        let method = d.prmerge.as_ref().map_or("merge", |m| m.method.as_str());
        let rx = model_source::ship().merge_pr(&self.top, pr.number, &pr.head_sha, method, CancelToken::new());
        self.begin(vec![tp("ship.step.mergingPr", &[("number", &pr.number.to_string())])], vec!["merge"], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, window, cx| match out {
                Err(f) => this.failed(f, window, cx),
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
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn deleted(&mut self, out: Result<ship_ops::Deleted, Failure>, window: &mut Window, cx: &mut Context<Self>) {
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
    fn not_deleted(&mut self, f: Failure, window: &mut Window, cx: &mut Context<Self>) {
        if f.kind == FailKind::Changed {
            return self.load(ShipKind::Delete, Some(Fail { title: f.title, text: f.text, git: String::new(), at: None }), window, cx);
        }
        self.failed(f, window, cx);
    }

    fn ask(&mut self, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        self.unsent = None;
        let (Some(h), Some(sid)) = (app::host(cx), self.data.as_ref().and_then(|d| d.ai.as_ref()).map(|a| a.sid.clone())) else { return };
        let sent = h.ask_ai(&sid, &prompt, cx);
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| match sent {
                Ok(()) => window.defer(cx, move |window, cx| {
                    layer::close_sheet(window, cx);
                    h.show_chat(&sid, window, cx);
                }),
                Err(why) => {
                    this.unsent = Some(if why.is_empty() { t("wtship.err.sendFailed") } else { why });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn copy(&mut self, prompt: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(prompt));
        layer::toast(t("ship.note.copied"), cx);
    }

    fn open_pr(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let url = if let Phase::PrOpen { url, .. } = &self.phase { url.clone() } else { d.s.pr.as_ref().map(|p| p.url.clone()).unwrap_or_default() };
        match d.s.remote.as_ref().and_then(|r| Ship::open_url(&url, &r.host)) {
            Some(url) => cx.open_url(&url),
            None => layer::toast(t("ship.note.openPrOnHost"), cx),
        }
    }

    fn push_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = model_source::ship().push_base(&self.top);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(out) = rx.recv().await else { return };
            let _ = this.update_in(cx, |this, _, cx| match out {
                Ok(()) => {
                    this.pushed = true;
                    cx.notify();
                }
                Err(f) => layer::toast_error(this.data.as_ref().map_or(f.title.clone(), |d| d.words(&f.title)), cx),
            });
        })
        .detach();
    }

    /// Source Control on a folder, with the sheet gone.
    fn show_changes(&mut self, root: String, window: &mut Window, cx: &mut Context<Self>) {
        window.defer(cx, move |window, cx| {
            layer::close_sheet(window, cx);
            crate::open_repo(&root, window, cx);
        });
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        match k.key.as_str() {
            "escape" => self.cancel(window, cx),
            "up" | "down" if self.menu => {
                let all = self.data.as_ref().and_then(|d| d.create.as_ref()).map(|c| c.into.clone()).unwrap_or_default();
                if let Some(i) = all.iter().position(|b| *b == self.into) {
                    self.into = all[(i + if k.key == "down" { 1 } else { all.len() - 1 }) % all.len()].clone();
                    cx.notify();
                }
            }
            "enter" if self.menu => {
                self.menu = false;
                cx.notify();
            }
            // A button is pressed by it; anywhere else it is the sheet's main thing.
            "enter" if !self.stops.any(window) => self.enter(window, cx),
            "tab" => self.stops.go_round(k.modifiers.shift, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // ---------- drawing ----------

    fn press(cx: &Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _, window, cx| f(this, window, cx))
    }

    fn cancel_btn(&mut self, text: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = self.stops.get("close", cx);
        btn("close", Btn::Glass, t(text), &f, self.busy()).on_click(Self::press(cx, |this, window, cx| {
            this.menu = false;
            this.cancel(window, cx)
        }))
    }

    /// The main button: what it says now and while it works.
    fn go_btn(&mut self, text: String, working: &str, kind: Btn, cx: &mut Context<Self>) -> Stateful<Div> {
        let (busy, off) = (self.busy(), self.off());
        let f = self.stops.get("go", cx);
        btn("go", kind, if busy { t(working) } else { text }, &f, busy || off)
            .map(|d| match (busy, kind) {
                (true, _) => d.child(ring("go-ring", 13.0, c("ink"), cx)),
                (_, Btn::Go) if !off => d.child(enter_key()),
                _ => d,
            })
            .when(!busy && !off, |d| d.on_click(Self::press(cx, Self::main)))
    }

    fn left_btn(&mut self, id: &'static str, art_of: Option<&'static str>, text: String, cx: &mut Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Div {
        let focus = self.stops.get(id, cx);
        let b = btn(id, Btn::Glass, text, &focus, false).children(art_of.map(|a| art(a, 13.0, c("accent-soft")))).on_click(Self::press(cx, f));
        div().flex().flex_1().child(b)
    }

    /// "3 commits · 4 files · +42 −7 · Show changes"
    fn stat(&self, d: &Data, cx: &mut Context<Self>) -> Div {
        let mono = |text: String, color: &str| div().flex_none().text_color(c(color)).font_family(code_font()).child(text);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(u(4.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(u(12.0))
            .text_color(c("txt3"))
            .child(format!("{} \u{00b7} {} \u{00b7}", pl(d.s.ahead as usize, "commit"), pl(d.s.files as usize, "file")))
            .child(mono(format!("+{}", d.s.add), "accent-soft"))
            .child(mono(format!("\u{2212}{}", d.s.del), "red-soft"))
            .child("\u{00b7}")
            .child(link("changes", t("ship.showChanges")).on_click(Self::press(cx, |this, window, cx| {
                if !this.busy() {
                    this.show_changes(this.top.clone(), window, cx);
                }
            })))
    }

    fn steps_view(&self, d: &Data, cx: &App) -> AnyElement {
        let bad = self.fail.as_ref().and_then(|f| f.at);
        steps(
            self.steps
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    let mark = if bad == Some(i) {
                        Mark::Bad
                    } else if i < self.k {
                        Mark::Step(StepState::Done)
                    } else if i == self.k && bad.is_none() {
                        Mark::Step(StepState::Now)
                    } else {
                        Mark::Step(StepState::Todo)
                    };
                    (d.words(text), String::new(), mark)
                })
                .collect(),
            cx,
        )
    }

    fn fail_view(&self, d: &Data) -> Option<AnyElement> {
        let f = self.fail.as_ref()?;
        Some(call_said(d.words(&f.title), d.words(&f.text), if d.mask.is_some() { String::new() } else { f.git.clone() }))
    }

    fn line_field(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.line.read(cx).focus_handle(cx);
        if !self.busy() {
            self.stops.add(focus.clone());
        }
        field(focus.is_focused(window), false).h(u(36.0)).px(u(12.0)).text_size(u(14.0)).when(self.busy(), |d| d.opacity(0.7)).child(div().flex_1().min_w_0().child(Input::new(&self.line))).into_any_element()
    }

    fn create_view(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let empty = CreatePage { commits: vec![], body: String::new(), into: vec![], into_note: None, leftovers: None, single_commit: String::new(), has_workflows: false };
        let page = d.create.as_ref().unwrap_or(&empty);
        let s = &d.s;
        let mut body = vec![head(PULL, t("ship.create.title"), sub(&d.nm(&d.repo), &format!("\u{00b7} {}", t("ship.from")), vec![d.nm(&s.branch)]))];
        if let Phase::PrOpen { number, url } = &self.phase {
            let mut lines = vec![];
            if d.mask.is_none() {
                lines.push(div().text_color(c("accent-soft")).font_family(code_font()).text_size(u(11.0)).child(url.trim_start_matches("https://").to_string()).into_any_element());
            }
            if page.has_workflows {
                lines.push(div().child(t("ship.create.checksRunning")).into_any_element());
            }
            body.push(done(tp("ship.create.open", &[("number", &number.to_string())]), lines));
            let f = self.stops.get("go", cx);
            let foot = foot().child(self.cancel_btn("ship.done", cx)).child(btn("go", Btn::Go, t("ship.openOnGitHub"), &f, false).child(enter_key()).on_click(Self::press(cx, |this, _, cx| this.open_pr(cx))));
            return (body, foot.into_any_element());
        }
        let busy = self.busy();
        body.push(label(t("ship.field.title")).mb(u(6.0)).into_any_element());
        body.push(self.line_field(window, cx));
        body.push(hint(ship_sheet::suggest_title(&d.title, d.create.as_ref(), &s.branch, d.mask.is_some()).hint));
        let text_focus = self.text.read(cx).focus_handle(cx);
        if !busy {
            self.stops.add(text_focus.clone());
        }
        body.push(label(t("ship.field.description")).mt(u(16.0)).mb(u(6.0)).into_any_element());
        let text = field(text_focus.is_focused(window), false).items_start().px(u(12.0)).py(u(8.0)).font_family(code_font()).when(busy, |d| d.opacity(0.7)).child(div().flex_1().min_w_0().child(Textarea::new(&self.text)));
        // Before the field makes a new line of it.
        let text = text.capture_action(cx.listener(|this, key: &Enter, window, cx| {
            if key.secondary {
                cx.stop_propagation();
                this.enter(window, cx);
            }
        }));
        body.push(text.into_any_element());
        body.push(self.base_row(d, page, cx));
        if let Some(n) = page.into_note.as_ref().filter(|_| page.into.first() == Some(&self.into) && !page.into.contains(&s.base)) {
            body.push(hint(d.words(n)));
        }
        let left = page.leftovers.as_deref().unwrap_or_default();
        if busy || self.fail.is_some() {
            body.push(self.steps_view(d, cx));
            body.extend(self.fail_view(d));
        } else {
            // Everything not committed goes in: the sheet says which files, and warns about the ones that look like secrets.
            let mut rows = vec![];
            let tags = |files: Vec<&ship_ops::Leftover>, max: usize, frame: Hsla, color: Hsla| {
                let more = files.len().saturating_sub(max);
                names(&files.iter().take(max).map(|f| d.nm(&f.path)).collect::<Vec<_>>(), (more > 0).then(|| tp("ship.andMoreBare", &[("count", &more.to_string())])), frame, color)
            };
            if s.dirty > 0 {
                let text = rich("ship.create.uncommitted", &[("count", &s.dirty.to_string())], c("txt2"));
                rows.push(note(COMMIT, div().child(text).when(!left.is_empty(), |x| x.child(tags(left.iter().collect(), 6, ca("accent", 0.18), c("txt2"))))));
            }
            let secret: Vec<_> = left.iter().filter(|f| f.secret).collect();
            if !secret.is_empty() {
                let n = secret.len().to_string();
                let text = rich("ship.create.secret", &[("count", &n), ("host", &d.host_name())], c("amber"));
                rows.push(note_warn(div().child(text).child(tags(secret, 4, ca("amber", 0.45), c("amber"))).child(tp("ship.create.secretTail", &[("count", &n)]))));
            }
            rows.push(note(PUSH, self.tail(d)));
            body.push(notes(rows));
        }
        if let Some(big) = left.iter().find(|f| f.big).filter(|_| !busy) {
            body.push(call(true, BAD, rich("ship.create.big", &[("name", &d.nm(&big.path)), ("mb", &(big.size as f64 / 1_048_576.0).round().to_string())], c("hi"))));
        }
        let text = if self.fail.is_some() {
            t("ship.tryAgain")
        } else {
            match ship_sheet::via(s) {
                Via::Gh => t("ship.create.btnPr"),
                Via::Browser => tp("ship.create.btnPushOpen", &[("host", &d.host_name())]),
                Via::Push => t("ship.create.btnPush"),
            }
        };
        let working = if ship_sheet::via(s) == Via::Gh { "ship.create.creating" } else { "ship.create.pushing" };
        let keys = div().flex().flex_1().items_center().gap(u(4.0)).text_size(u(11.0)).text_color(c("dim")).when(!busy, |x| x.child(kbd(format!("{MOD}\u{21a9}"))).child(t("ship.create.fromDescription")));
        let foot = foot().child(keys).child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, working, Btn::Go, cx));
        (body, foot.into_any_element())
    }

    /// How the branch gets there, and who opens the pull request.
    fn tail(&self, d: &Data) -> Rich {
        let s = &d.s;
        let pushed = if s.upstream.is_some() && s.unpushed == Some(0) && s.dirty == 0 { "pushed" } else { "push" };
        let (branch, remote, host) = (d.nm(&s.branch), d.nm(&d.remote_name()), d.host_name());
        let kind = s.remote.as_ref().map(|r| r.kind);
        let user = s.gh_user.clone().filter(|_| d.mask.is_none());
        let place = match &s.remote {
            None => format!(" ({})", t("ship.theRemote")),
            Some(r) if !r.host.is_empty() => format!(" ({})", d.nm(&r.host)),
            _ => String::new(),
        };
        let say = |way: &str| {
            let values = [("branch", branch.as_str()), ("remote", remote.as_str()), ("host", host.as_str()), ("user", user.as_deref().unwrap_or("")), ("where", place.as_str())];
            rich(&format!("ship.create.{pushed}.{way}"), &values, c("txt2"))
        };
        match (ship_sheet::via(s), kind) {
            (Via::Gh, _) => say(if user.is_some() { "ghUser" } else { "gh" }),
            (_, Some(RemoteKind::Github | RemoteKind::Ghe)) => say("github").then(&t(if s.gh_installed { "ship.create.ghNotSignedIn" } else { "ship.create.ghInstall" })),
            (_, Some(RemoteKind::Gitlab)) => say("gitlab"),
            (Via::Browser, _) => say("other"),
            _ => say("none"),
        }
    }

    fn base_row(&mut self, d: &Data, page: &CreatePage, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.busy();
        let f = self.stops.get("into", cx);
        let pop = with_tip(
            div()
                .id("into")
                .track_focus(&f)
                .flex()
                .items_center()
                .gap(u(6.0))
                .h(u(28.0))
                .px(u(9.0))
                .rounded(u(6.0))
                .border_1()
                .border_color(ca("accent", 0.38))
                .bg(black().opacity(0.34))
                .text_color(c("hi"))
                .font_family(code_font())
                .focus_visible(|s| s.border_color(c("accent-soft"))),
            &t("ship.field.intoTip"),
        )
        .aria_label(t("ship.field.into"))
        .child(art(BRANCH, 13.0, c("accent-soft")))
        .child(d.nm(&self.into))
        .child(art(DOWN, 10.0, c("txt3")))
        .map(|x| if busy { x.opacity(0.7) } else {
            x.cursor(shape::pointer()).hover(|s| s.border_color(c("accent-soft"))).on_click(cx.listener(|this, _, window, cx| {
                this.menu = !this.menu;
                window.focus(&this.focus, cx);
                cx.stop_propagation();
                cx.notify();
            }))
        });
        let menu = self.menu.then(|| {
            let rows = page.into.iter().enumerate().map(|(i, b)| {
                let (on, pick) = (*b == self.into, b.clone());
                div()
                    .id(("into", i))
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .h(u(28.0))
                    .px(u(8.0))
                    .rounded(u(5.0))
                    .cursor(shape::pointer())
                    .text_color(if on { c("hi") } else { c("txt") })
                    .when(on, |x| x.font_weight(FontWeight::SEMIBOLD).bg(ca("accent", 0.16)))
                    .hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi")))
                    .child(art(BRANCH, 12.0, c("accent-soft")))
                    .child(d.nm(b))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.into = pick.clone();
                        this.menu = false;
                        cx.notify();
                    }))
            });
            deferred(
                div()
                    .id("into-menu")
                    .occlude()
                    .absolute()
                    .left_0()
                    .top(u(32.0))
                    .min_w(u(192.0))
                    .max_h(u(192.0))
                    .overflow_y_scroll()
                    .p(u(4.0))
                    .rounded(u(8.0))
                    .border_1()
                    .border_color(ca("accent", 0.42))
                    .bg(c("panel"))
                    .shadow_lg()
                    .font_family(code_font())
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.menu = false;
                        cx.notify();
                    }))
                    .children(rows),
            )
            .with_priority(3)
        });
        div().flex().items_center().gap(u(10.0)).mt(u(16.0)).child(label(t("ship.field.into"))).child(div().relative().flex_none().child(pop).children(menu)).child(self.stat(d, cx)).into_any_element()
    }

    fn merge_view(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let s = &d.s;
        let empty = MergePage { conflicts: vec![], blocked: vec![], in_middle: false, problem: None, changed: None, new_commits: 0, commits: vec![] };
        let m = d.merge.as_ref().unwrap_or(&empty);
        let (base, branch_name) = (d.nm(&s.base), d.nm(&s.branch));
        let mut body = vec![head(MERGE, tp("ship.merge.title", &[("base", &base)]), sub(&d.nm(&d.repo), "\u{00b7}", vec![branch_name.clone(), base.clone()]))];
        if let Phase::Merged { commits } = &self.phase {
            let has = tp("ship.merge.has", &[("base", &base), ("count", &commits.to_string())]);
            let line = div().flex().flex_wrap().gap(u(4.0)).child(has);
            let line = match (&s.remote, self.pushed) {
                (None, _) => line.child(tp("ship.merge.stays", &[("here", &here())])),
                (_, true) => line.child(tp("ship.merge.isPushed", &[("base", &base)])),
                _ => line.child(t("ship.merge.notPushed")).child(link("push-base", tp("ship.merge.pushBase", &[("base", &base)])).on_click(Self::press(cx, Self::push_base))),
            };
            body.push(done(tp("ship.merge.isIn", &[("branch", &branch_name), ("base", &base)]), vec![line.into_any_element()]));
            return (body, self.done_foot(cx));
        }
        body.push(div().flex().items_center().gap(u(10.0)).child(label(t("ship.merge.whatGoesIn"))).child(self.stat(d, cx)).into_any_element());
        let row = |text: String, hash: String, new: bool| {
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .min_w_0()
                .text_color(if new { c("txt3") } else { c("txt") })
                .when(new, |x| x.italic())
                .child(div().flex_none().size(u(6.5)).rounded_full().border_1().border_color(c("accent-soft")).when(new, |x| x.border_dashed()))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
                .child(div().flex_none().text_color(c("dim")).font_family(code_font()).text_size(u(11.0)).child(hash))
        };
        let more = m.commits.len().saturating_sub(5);
        body.push(
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .mt(u(8.0))
                .px(u(12.0))
                .py(u(8.0))
                .rounded(u(8.0))
                .border_1()
                .border_color(ca("accent", 0.18))
                .bg(black().opacity(0.22))
                .children(m.commits.iter().take(5).map(|(hash, subject)| row(d.nm(subject), hash.clone(), false)))
                .when(more > 0, |x| x.child(div().pl(u(14.5)).text_color(c("dim")).child(tp("ship.andMoreBare", &[("count", &more.to_string())]))))
                .when(s.dirty > 0, |x| x.child(row(tp("ship.merge.notCommitted", &[("count", &s.dirty.to_string())]), t("ship.merge.new"), true)))
                .into_any_element(),
        );
        if s.dirty > 0 {
            body.push(label(tp("ship.merge.msgLabel", &[("count", &s.dirty.to_string())])).mt(u(16.0)).mb(u(6.0)).into_any_element());
            body.push(self.line_field(window, cx));
        }
        if self.busy() {
            body.push(self.steps_view(d, cx));
            let foot = foot().child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(t("ship.merge.btn"), "ship.merge.merging", Btn::Go, cx));
            return (body, foot.into_any_element());
        }
        if !self.conflicts.is_empty() {
            let files = list(&self.conflicts.iter().map(|f| d.file(f)).collect::<Vec<_>>(), 6);
            let words = tp("ship.conflict.wordsMerge", &[("base", &base), ("files", &files)]);
            let foot = self.conflict_view(d, &base, words, &mut body, cx);
            return (body, foot);
        }
        body.extend(self.fail_view(d));
        let there = d.there();
        let mut blocked = false;
        match &m.problem {
            Some(p) if p == "nobase" => body.push(call(true, BAD, rich("ship.merge.noBase", &[("base", &base), ("here", &here())], c("hi")))),
            Some(p) => body.push(call_said(t("ship.merge.cantCheck"), t("ship.nothingChanged"), d.words(p))),
            None if m.in_middle => body.push(call(true, BAD, rich("ship.merge.inMiddle", &[("there", &there)], c("hi")))),
            None if !m.blocked.is_empty() => {
                blocked = true;
                let files = list(&m.blocked.iter().map(|f| d.file(f)).collect::<Vec<_>>(), 3);
                body.push(call(true, BAD, rich("ship.merge.blocked", &[("there", &there), ("files", &files)], c("hi"))));
            }
            None => {
                let n = if m.new_commits > 0 { m.new_commits } else { s.ahead };
                let mut rows = vec![note_marked(mark_ok(), c("txt3"), rich("ship.merge.noConflicts", &[("base", &base), ("branch", &branch_name), ("commits", &pl(n as usize, "commit"))], c("txt2")))];
                if !d.base_live.is_empty() {
                    let values = [("count", d.base_live.len().to_string()), ("names", list(&d.base_live, 3)), ("there", there.clone()), ("files", pl(m.changed.unwrap_or(0), "file"))];
                    rows.push(note_warn(rich("ship.merge.baseLive", &values.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>(), c("amber"))));
                }
                rows.push(note(INFO, tp("ship.merge.nothingPushed", &[("base", &base), ("here", &here())])));
                body.push(notes(rows));
            }
        }
        let mut foot = foot();
        if blocked {
            let root = s.base_folder.clone().unwrap_or_else(|| self.top.clone());
            foot = foot.child(self.left_btn("scm", None, t("ship.merge.openScm"), cx, move |this, window, cx| this.show_changes(root.clone(), window, cx)));
        }
        let text = t(if self.fail.is_some() { "ship.tryAgain" } else { "ship.merge.btn" });
        let foot = foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.merge.merging", Btn::Go, cx));
        (body, foot.into_any_element())
    }

    /// After a merge: Done, or on to the Delete sheet.
    fn done_foot(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let f = self.stops.get("go", cx);
        let next = btn("go", Btn::Go, t("ship.deleteWorktree"), &f, false).child(enter_key()).on_click(Self::press(cx, |this, window, cx| this.load(ShipKind::Delete, None, window, cx)));
        foot().child(self.cancel_btn("ship.done", cx)).child(next).into_any_element()
    }

    /// Both sides changed the same lines: which files, and who fixes it. `words` is what the user reads (in their language).
    fn conflict_view(&mut self, d: &Data, into: &str, words: String, body: &mut Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let pr = self.kind == ShipKind::PrMerge;
        let prompt = self.conflict().unwrap_or_default();
        let n = self.conflicts.len();
        let what = if n > 0 { tp("ship.conflict.whatFiles", &[("into", into), ("count", &n.to_string())]) } else { tp("ship.conflict.what", &[("into", into)]) };
        let more = n.saturating_sub(6);
        body.push(call(
            true,
            BAD,
            div()
                .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(what))
                .when(!pr, |x| x.child(t("ship.conflict.cant")))
                .child(names(&self.conflicts.iter().take(6).map(|f| d.nm(f)).collect::<Vec<_>>(), (more > 0).then(|| tp("ship.andMoreBare", &[("count", &more.to_string())])), ca("red", 0.35), c("hi"))),
        ));
        let branch = d.nm(&d.s.branch);
        body.push(notes(vec![note(
            CHAT,
            match &d.ai {
                Some(ai) => rich("ship.conflict.ai", &[("ai", &ai.name), ("branch", &branch), ("words", &words)], c("txt2")).then(&t(if pr { "ship.conflict.prUpdates" } else { "ship.conflict.mergeAgain" })),
                None => rich("ship.conflict.noAi", &[("branch", &branch), ("prompt", &d.words(&prompt))], c("txt2")),
            },
        )]));
        if let Some(why) = &self.unsent {
            body.push(call_said(why.clone(), t("ship.conflict.nothingTyped"), String::new()));
        }
        let mut foot = foot();
        foot = if pr {
            foot.child(self.left_btn("open-pr", Some(OUT), t("ship.openOnGitHub"), cx, |this, _, cx| this.open_pr(cx)))
        } else {
            foot.child(self.left_btn("copy", None, t("ship.conflict.copy"), cx, move |this, _, cx| this.copy(prompt.clone(), cx)))
        };
        let text = d.ai.as_ref().map_or_else(|| t("ship.conflict.copy"), |ai| tp("ship.conflict.askFix", &[("ai", &ai.name)]));
        foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "", Btn::Go, cx)).into_any_element()
    }

    fn pr_view(&mut self, d: &Data, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let Some(pr) = &d.s.pr else {
            let body = vec![head(MERGE, t("ship.pr.title"), div().into_any_element()), call(true, BAD, rich("ship.pr.none", &[], c("hi")))];
            return (body, foot().child(self.cancel_btn("ship.close", cx)).into_any_element());
        };
        let number = pr.number.to_string();
        let (base, branch_name) = (d.nm(&d.pr_base()), d.nm(&d.s.branch));
        let title = if pr.title.is_empty() { d.title.clone() } else { d.nm(&pr.title) };
        let under = div().flex().min_w_0().gap(u(4.0)).child(div().min_w_0().overflow_hidden().text_ellipsis().child(title)).child(div().flex_none().child(format!("\u{00b7} {}", t("ship.intoLower")))).child(branch(&base));
        let mut body = vec![head(MERGE, tp("ship.pr.titleN", &[("number", &number)]), under.into_any_element())];
        if let Phase::PrMerged { queued } = &self.phase {
            let line = if *queued { t("ship.pr.queuedNote") } else { tp("ship.pr.mergedNote", &[("base", &base), ("branch", &branch_name)]) };
            body.push(done(tp(if *queued { "ship.pr.queued" } else { "ship.pr.merged" }, &[("number", &number)]), vec![div().child(line).into_any_element()]));
            return (body, self.done_foot(cx));
        }
        let small = |text: String| div().text_size(u(12.0)).text_color(c("txt3")).child(text);
        let count = |key: &str, n: usize| tp(key, &[("count", &n.to_string())]);
        let dd = || div().flex().flex_1().flex_wrap().items_center().min_w_0().gap(u(8.0));
        let ck = &pr.checks;
        let passed = count("ship.pr.checksPassed", ck.passed.len());
        let checks = match ck.kind {
            ChecksKind::Fail => {
                let name = ck.failed.first().cloned();
                let n = pr.number;
                dd().child(mark_bad())
                    .child(count("ship.pr.checksFailed", ck.failed.len()))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(list(&ck.failed, 2)))
                    .when(!ck.passed.is_empty(), |x| x.child(small(format!("\u{00b7} {passed}"))))
                    .when_some(d.ai.as_ref().filter(|_| !self.busy()), |x, ai| {
                        x.child(link("ask-check", tp("ship.pr.askFixIt", &[("ai", &ai.name)])).on_click(Self::press(cx, move |this, window, cx| this.ask(ship_sheet::failed_check_prompt(name.as_deref(), n), window, cx))))
                    })
            }
            ChecksKind::Run => dd().child(ring("checks", 16.0, c("amber"), cx)).child(count("ship.pr.checksRunning", ck.running.len())).when(!ck.passed.is_empty(), |x| x.child(small(format!("\u{00b7} {passed}")))),
            ChecksKind::Pass => dd().child(mark_ok()).child(passed).child(small(list(&ck.passed, 3))),
            ChecksKind::None => dd().child(mark_none()).child(t("ship.pr.noChecks")),
        };
        let by = if pr.review_by.is_empty() || d.mask.is_some() { String::new() } else { format!(" {}", tp("ship.pr.reviewBy", &[("name", &pr.review_by)])) };
        let review = match pr.review.as_str() {
            "APPROVED" => dd().child(mark_ok()).child(format!("{}{by}", t("ship.pr.approved"))),
            "CHANGES_REQUESTED" => dd().child(mark_bad()).child(format!("{}{by}", t("ship.pr.changesRequested"))),
            r => dd().child(mark_none()).child(t("ship.pr.noReview")).child(small(format!("\u{00b7} {}", t(if r == "REVIEW_REQUIRED" { "ship.pr.reviewNeeded" } else { "ship.pr.reviewNotRequired" })))),
        };
        let clash = pr.mergeable == "CONFLICTING";
        let conflicts = match pr.mergeable.as_str() {
            "CONFLICTING" => dd().child(mark_bad()).child(tp("ship.conflict.what", &[("into", &base)])),
            "MERGEABLE" => dd().child(mark_ok()).child(t("ship.pr.none2")),
            _ => dd().child(ring("conflicts", 16.0, c("amber"), cx)).child(t("ship.pr.stillChecking")),
        };
        let rows = [("ship.pr.rowChecks", checks), ("ship.pr.rowReview", review), ("ship.pr.rowConflicts", conflicts)]
            .into_iter()
            .map(|(key, value)| div().flex().gap(u(12.0)).child(div().flex_none().w(u(84.0)).pt(u(1.0)).text_size(u(12.0)).text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).child(t(key))).child(value));
        body.push(div().flex().flex_col().gap(u(8.0)).px(u(14.0)).py(u(12.0)).rounded(u(8.0)).border_1().border_color(ca("accent", 0.18)).bg(black().opacity(0.22)).children(rows).into_any_element());
        if self.busy() {
            body.push(self.steps_view(d, cx));
            let foot = foot().child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(t("ship.pr.btn"), "ship.merge.merging", Btn::Go, cx));
            return (body, foot.into_any_element());
        }
        body.extend(self.fail_view(d));
        if clash {
            let words = tp("ship.conflict.wordsPr", &[("into", &base)]);
            let foot = self.conflict_view(d, &base, words, &mut body, cx);
            return (body, foot);
        }
        let how = match d.prmerge.as_ref().map(|m| m.method.as_str()) {
            Some("squash") => "ship.pr.howSquash",
            Some("rebase") => "ship.pr.howRebase",
            _ => "ship.pr.howMerge",
        };
        let mut rows = vec![];
        if ck.kind == ChecksKind::Fail {
            rows.push(note_warn(rich("ship.pr.checkFailedWarn", &[], c("amber"))));
        }
        rows.push(note(INFO, tp(how, &[("base", &base)])));
        body.push(notes(rows));
        if let Some(why) = &self.unsent {
            body.push(call_said(why.clone(), t("ship.conflict.nothingTyped"), String::new()));
        }
        let text = t(if self.fail.is_some() { "ship.tryAgain" } else { "ship.pr.btn" });
        let foot = foot().child(self.left_btn("open-pr", Some(OUT), t("ship.openOnGitHub"), cx, |this, _, cx| this.open_pr(cx))).child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.merge.merging", Btn::Go, cx));
        (body, foot.into_any_element())
    }

    fn delete_view(&mut self, d: &Data, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let s = &d.s;
        let Some((st, page)) = d.delete_state(self.also_branch) else { return (vec![], div().into_any_element()) };
        let (branch_name, base, trash) = (d.nm(&s.branch), d.nm(&s.base), trash_name());
        let why = match (s.pr.as_ref().filter(|p| p.state == "MERGED"), page.safe_reason.as_str()) {
            (None, "base") => tp("ship.del.whyBase", &[("base", &base)]),
            _ => ship_sheet::delete_why(s, page),
        };
        let mut body = vec![head(TRASH, tp("ship.del.title", &[("branch", &branch_name)]), sub(&d.nm(&d.folder), &format!("\u{00b7} {why}"), vec![]))];
        let mut rows = vec![if s.gone { note(TRASH, t("ship.del.folderGone")) } else { note(TRASH, rich("ship.del.folderGoes", &[("trash", &trash)], c("txt2"))) }];
        if !s.gone && s.dirty > 0 {
            rows.push(note_warn(rich("ship.del.dirty", &[("count", &s.dirty.to_string()), ("trash", &trash)], c("amber"))));
        }
        if page.safe && !s.detached {
            let key = match page.safe_reason.as_str() {
                "pr" => "ship.del.branchPr",
                "base" => "ship.del.branchBase",
                _ => "ship.del.branchOrigin",
            };
            let number = s.pr.as_ref().map(|p| p.number.to_string()).unwrap_or_default();
            rows.push(note(BRANCH, rich(key, &[("branch", &branch_name), ("number", &number), ("base", &base)], c("txt2"))));
        }
        if !d.live.is_empty() && st.working.is_none() && st.outside.is_none() {
            let mut parts: Vec<String> = st.chats.iter().map(|x| x.name.clone()).collect();
            if st.terminals > 0 {
                parts.push(pl(st.terminals, "terminal"));
            }
            let count = if parts.len() > 1 || st.terminals > 1 { "2" } else { "1" };
            rows.push(note(CHAT, rich("ship.del.live", &[("count", count), ("who", &and_list(&parts)), ("branch", &branch_name)], c("txt2"))));
        }
        body.push(div().flex().flex_col().gap(u(6.0)).children(rows).into_any_element());
        if !page.safe && !s.detached {
            body.push(self.branch_box(&branch_name, st.only_here, cx));
            if st.loses {
                body.push(call(true, WARN, rich("ship.del.loses", &[("count", &st.only_here.to_string()), ("branch", &branch_name), ("base", &base)], c("hi"))));
            }
        }
        if let Some(w) = &st.working {
            body.push(call(true, BAD, rich("ship.del.working", &[("name", &w.name), ("branch", &branch_name)], c("hi"))));
        } else if let Some(o) = &st.outside {
            body.push(call(true, BAD, rich(if o.working { "ship.del.outsideWorking" } else { "ship.del.outsideOpen" }, &[("name", &o.name), ("branch", &branch_name)], c("hi"))));
        }
        let with_code = |text: Rich, code: String| div().child(text).child(div().text_color(c("txt2")).font_family(code_font()).child(code));
        if page.orphans > 0 {
            let sha = if page.orphan_sha.is_empty() { "HEAD" } else { &page.orphan_sha };
            body.push(call(true, WARN, with_code(rich("ship.del.orphans", &[("count", &page.orphans.to_string())], c("hi")), format!("git branch <name> {sha}"))));
        }
        if let Some(inside) = page.nested.first() {
            body.push(call(true, BAD, rich("ship.del.nested", &[("path", &d.nm(inside)), ("trash", &trash)], c("hi"))));
        }
        if s.locked {
            body.push(call(true, BAD, with_code(rich("ship.del.locked", &[("branch", &branch_name)], c("hi")), format!("git worktree unlock {}", d.nm(&s.top)))));
        }
        if page.unknown {
            body.push(call_said(t("gitship.err.deleteRead.title"), t("gitship.err.deleteRead.text"), String::new()));
        }
        if self.busy() || self.fail.as_ref().is_some_and(|f| f.at.is_some()) {
            body.push(self.steps_view(d, cx));
        }
        body.extend(self.fail_view(d));
        let mut foot = foot();
        if let Some(w) = st.working.as_ref().filter(|_| !self.busy()) {
            let sid = w.id.clone();
            foot = foot.child(self.left_btn("show-chat", None, tp("ship.del.show", &[("name", &w.name)]), cx, move |_, window, cx| {
                let sid = sid.clone();
                window.defer(cx, move |window, cx| {
                    layer::close_sheet(window, cx);
                    if let Some(h) = app::host(cx) {
                        h.show_chat(&sid, window, cx);
                    }
                });
            }));
        }
        let text = t(if self.fail.as_ref().is_some_and(|f| f.at.is_some()) { "ship.tryAgain" } else if d.live.is_empty() { "ship.del.btn" } else { "ship.del.btnEnd" });
        let kind = if st.loses { Btn::Danger } else { Btn::Go };
        let foot = foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.del.deleting", kind, cx));
        (body, foot.into_any_element())
    }

    /// "Delete branch … too": off, the branch stays and nothing is lost.
    fn branch_box(&mut self, name: &str, only: u32, cx: &mut Context<Self>) -> AnyElement {
        let (on, busy) = (self.also_branch, self.busy());
        let f = self.stops.get("also-branch", cx);
        let text = tp("ship.del.alsoBranch", &[("branch", name)]);
        div()
            .id("also-branch")
            .flex()
            .items_start()
            .gap(u(8.0))
            .mt(u(16.0))
            .text_size(u(12.0))
            .aria_label(text.clone())
            .child(
                div()
                    .id("box")
                    .track_focus(&f)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(u(15.0))
                    .mt(u(1.0))
                    .rounded(u(4.0))
                    .border_1()
                    .border_color(if on { c("accent") } else { c("txt3") })
                    .bg(if on { c("accent") } else { black().opacity(0.34) })
                    .focus_visible(|s| s.border_color(c("accent-soft")))
                    .when(on, |x| x.child(art(CHECK, 11.0, c("ink")))),
            )
            .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(text)).when(!on, |x| x.child(div().text_color(c("txt3")).child(tp("ship.del.offHint", &[("count", &only.to_string())])))))
            .when(!busy, |x| {
                x.cursor(shape::pointer()).on_click(cx.listener(|this, _, _, cx| {
                    this.also_branch = !this.also_branch;
                    cx.notify();
                }))
            })
            .into_any_element()
    }
}

/// "repo · from ⎇ branch → ⎇ base"
fn sub(repo: &str, words: &str, branches: Vec<String>) -> AnyElement {
    let mut line = div().flex().min_w_0().gap(u(4.0)).child(strong(repo.to_string())).child(div().flex_none().child(words.to_string()));
    for (i, b) in branches.iter().enumerate() {
        if i > 0 {
            line = line.child(div().flex_none().child("\u{2192}"));
        }
        line = line.child(branch(b));
    }
    line.into_any_element()
}

fn hint(text: String) -> AnyElement {
    div().mt(u(6.0)).text_size(u(12.0)).text_color(c("txt3")).child(text).into_any_element()
}

fn foot() -> Div {
    div().flex().items_center().justify_end().gap(u(8.0))
}

fn mark(color: Hsla) -> Div {
    div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded_full().border_1().border_color(color.opacity(0.6))
}
fn mark_ok() -> Div {
    mark(c("accent-soft")).bg(ca("accent-soft", 0.18)).child(art(CHECK, 10.0, c("accent-soft")))
}
fn mark_bad() -> Div {
    mark(c("red")).bg(ca("red", 0.16)).child(art(CROSS, 10.0, c("red")))
}
fn mark_none() -> Div {
    mark(c("dim2"))
}

impl Focusable for ShipSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShipSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.stops.begin();
        let busy = self.busy();
        let loading = matches!(self.phase, Phase::Load);
        let (body, foot) = match self.data.clone().filter(|_| !loading) {
            None => {
                let art_of = match self.kind {
                    ShipKind::Create => PULL,
                    ShipKind::Delete => TRASH,
                    _ => MERGE,
                };
                (vec![head(art_of, t("ship.oneMoment"), div().into_any_element())], None)
            }
            Some(d) => {
                let (body, foot) = match self.kind {
                    ShipKind::Create => self.create_view(&d, window, cx),
                    ShipKind::Merge => self.merge_view(&d, window, cx),
                    ShipKind::PrMerge => self.pr_view(&d, cx),
                    ShipKind::Delete => self.delete_view(&d, cx),
                };
                (body, Some(foot))
            }
        };
        let this = cx.weak_entity();
        stage(card(496.0, busy || loading, &self.scroll, body, foot, cx), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.cancel(window, cx));
        })
        .track_focus(&self.focus)
        .on_key_down(cx.listener(Self::key))
        .backdrop(3.0, 1.0, px(0.0))
    }
}

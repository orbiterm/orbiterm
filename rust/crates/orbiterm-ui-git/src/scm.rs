//! The Source Control page (git.js): the repositories' changes with their message box and commit button, the history graph
//! below, and beside them the editor card with the diff of what is picked and the files that are open. This file holds what
//! the page knows and does; `side` draws the side bar, `card` the editor card and the status bar.

use crate::data::{self, Listing, Reach};
use crate::diffpane::{DiffPane, Spec};
use crate::fileedit::{self, Files, Shown};
use crate::look::u;
use crate::parts::Heights;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState};
use orbiterm_base::{now_ms, prefs, t};
use orbiterm_git::actions::{self, ChangesView, CommitHow, CommitStart, GroupKind};
use orbiterm_git::history::{self, CommitFile, GraphRow, RowKind};
use orbiterm_git::repos::{self, Repo};
use orbiterm_ui::ask::{self, Kind};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::menu::{self, Item};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, icons, layer};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub(crate) const MOD: &str = if cfg!(windows) { "Ctrl+" } else { "\u{2318}" };
/// The least the two parts of the page and of the side bar keep.
const MIN_SIDE: f32 = 170.0;
const MIN_CARD: f32 = 360.0;
const MIN_PANE: f32 = 44.0;

/// A row of the changes tree: indexes into `view`.
#[derive(Clone, Copy)]
pub(crate) enum CRow {
    Repo(usize),
    Input(usize),
    Button(usize),
    Group(usize, usize),
    File(usize, usize, usize),
}

/// A row of the graph list.
#[derive(Clone, Copy)]
pub(crate) enum GLine {
    Commit(usize),
    File(usize, usize),
    More,
}

pub(crate) struct GraphData {
    pub root: Option<String>,
    pub rows: Vec<GraphRow>,
    n: usize,
    more: bool,
    sig: String,
    at: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Drag {
    Side,
    Graph,
}

/// A tab of the editor card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Diff,
    File(u64),
}

/// A git job of a repo that the user started.
type Job = Box<dyn FnOnce(&repos::Sources) -> Result<(), String> + Send>;

pub struct SourceControl {
    pub(crate) key: SharedString,
    pub(crate) focus: FocusHandle,
    /// The lists' own keys: the changes, the graph.
    pub(crate) lists: [FocusHandle; 2],
    pub(crate) repos: Vec<Repo>,
    no_git: bool,
    pub(crate) loaded: bool,
    loading: bool,
    /// Look again once the look under way is back.
    again: bool,
    /// The loop that looks every few seconds is running: only while the page is in front.
    watching: bool,
    last_look: f64,
    /// How long the last look took, in ms.
    took: f64,
    pub(crate) view: ChangesView,
    pub(crate) rows: Vec<CRow>,
    pub(crate) changes: ListState,
    pub(crate) heights: Heights,
    pub(crate) drafts: HashMap<String, (Entity<TextareaState>, Subscription)>,
    /// The repos a commit runs in: another isn't started.
    committing: HashSet<String>,
    pub(crate) sel: Option<String>,
    /// The row of Changes under the mouse.
    pub(crate) over: Option<usize>,
    pub(crate) shut: HashSet<String>,
    pub(crate) pane_shut: [bool; 2],
    pub(crate) graph_root: Option<String>,
    pub(crate) graph: GraphData,
    pub(crate) graph_all: bool,
    pub(crate) opened: HashMap<String, Option<Vec<CommitFile>>>,
    pub(crate) lines: Vec<GLine>,
    pub(crate) graph_scroll: UniformListScrollHandle,
    graph_seq: u64,
    /// The diff's tab, and what its file's numbers were when it was read.
    pub(crate) diff: Option<(Entity<DiffPane>, Subscription)>,
    diff_sig: String,
    /// The tab picked last.
    front: Tab,
    pub(crate) files: Entity<Files>,
    pub(crate) tabs_scroll: ScrollHandle,
    pub(crate) all_repos: bool,
    pub(crate) side_off: bool,
    pub(crate) side_w: f32,
    /// 0: not set yet, two fifths of the side bar.
    pub(crate) graph_h: f32,
    pub(crate) drag: Option<Drag>,
    /// Where the side bar is drawn.
    pub(crate) side_at: Bounds<Pixels>,
    pub(crate) page_w: f32,
    pub(crate) menu: Option<(Entity<menu::Menu>, Subscription)>,
    _subs: Vec<Subscription>,
}

/// The page that is open, for what comes from elsewhere (a file clicked in a terminal, the icon's click).
struct Open(WeakEntity<SourceControl>);
impl Global for Open {}

pub fn open_page(cx: &App) -> Option<Entity<SourceControl>> {
    cx.try_global::<Open>()?.0.upgrade()
}

impl SourceControl {
    pub fn new(key: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let files = fileedit::files(cx);
        let (me, win) = (cx.weak_entity(), window.window_handle());
        cx.set_global(Open(me.clone()));
        let subs = vec![
            // What the sessions write is the news that something changed.
            cx.subscribe_in(&hub, window, |this, _, event: &HubEvent, window, cx| {
                if !matches!(event, HubEvent::Chats) && this.shown(window, cx) {
                    this.refresh_soon(window, cx);
                }
            }),
            cx.observe_window_visibility(window, |this, _, window, cx| {
                this.files_shown(window, cx);
                cx.notify();
            }),
            // Another app in front: what was typed is saved. Back again: the files may be others.
            cx.observe_window_activation(window, |this, window, cx| {
                let active = window.is_window_active();
                this.files.update(cx, |f, cx| if active { f.look(window, cx) } else { f.save_all(window, cx) });
            }),
            cx.subscribe_in(&files, window, |this, _, shown: &Shown, window, cx| {
                if !shown.new {
                    this.all_repos = false;
                }
                this.pick(Tab::File(shown.id), window, cx);
            }),
            cx.observe_in(&files, window, |this, _, window, cx| this.follow(window, cx)),
            // Before the app's own keys: Cmd+W closes a tab of the card, not the page.
            cx.intercept_keystrokes(move |ev, window, cx| {
                if window.window_handle() == win
                    && let Some(this) = me.upgrade()
                    && this.update(cx, |this, cx| this.key(&ev.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }),
        ];
        let num = |k: &str, d: f64| prefs::number(k).filter(|v| *v > 0.0).unwrap_or(d) as f32;
        SourceControl {
            key: key.into(),
            focus: cx.focus_handle(),
            lists: [cx.focus_handle(), cx.focus_handle()],
            repos: vec![],
            no_git: false,
            loaded: false,
            loading: false,
            again: false,
            watching: false,
            last_look: 0.0,
            took: 0.0,
            view: actions::changes_view(&[], None, false),
            rows: vec![],
            changes: ListState::new(0, ListAlignment::Top, px(400.0)),
            heights: Heights::default(),
            drafts: HashMap::new(),
            committing: HashSet::new(),
            sel: None,
            over: None,
            shut: HashSet::new(),
            pane_shut: [prefs::bool("git.shut.changes", false), prefs::bool("git.shut.graph", false)],
            graph_root: None,
            graph: GraphData { root: None, rows: vec![], n: 50, more: false, sig: String::new(), at: 0.0 },
            graph_all: false,
            opened: HashMap::new(),
            lines: vec![],
            graph_scroll: UniformListScrollHandle::new(),
            graph_seq: 0,
            diff: None,
            diff_sig: String::new(),
            front: Tab::Diff,
            files,
            tabs_scroll: ScrollHandle::new(),
            all_repos: false,
            side_off: false,
            side_w: num("git.sideWidth", 300.0),
            graph_h: num("git.graphHeight", 0.0),
            drag: None,
            side_at: Bounds::default(),
            page_w: 0.0,
            menu: None,
            _subs: subs,
        }
    }

    /// Shows this repo's changes and its history.
    pub fn show_repo(&mut self, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.shut.remove(&format!("r:{root}"));
        self.all_repos = self.view.scoped.as_deref().is_some_and(|r| r != root);
        self.graph_root = Some(root.to_string());
        self.graph.sig.clear();
        self.side_off = false;
        self.refresh(window, cx);
    }

    /// The icon's click while the page shows: its side bar goes, or comes back.
    pub fn toggle_side(&mut self, cx: &mut Context<Self>) {
        self.side_off = !self.side_off;
        cx.notify();
    }

    /// The page is in front, in a window that can be seen: only then is anything read.
    pub(crate) fn shown(&self, window: &Window, cx: &App) -> bool {
        data::seen(window) && pages::frame(cx).is_none_or(|f| f.front_page(cx).is_some_and(|k| k == self.key))
    }

    /// Looks every 4 s while the page is in front, never closer than ten times what the last look took; the loop ends
    /// when it no longer is, and the next drawing of the page starts it again with a look.
    pub(crate) fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching || !self.shown(window, cx) {
            return;
        }
        self.watching = true;
        self.files_shown(window, cx);
        self.refresh(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let on = this.update_in(cx, |this, window, cx| {
                    this.watching = this.shown(window, cx);
                    if !this.watching {
                        this.files_shown(window, cx);
                    } else if !this.loading && now_ms() - this.last_look >= (10.0 * this.took).max(3500.0) {
                        this.refresh(window, cx);
                    }
                    this.watching
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// News: a burst of it is one look.
    fn refresh_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wait = 700.0 - (now_ms() - self.last_look);
        if wait <= 0.0 {
            return self.refresh(window, cx);
        }
        if std::mem::replace(&mut self.again, true) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait as u64)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.again && !this.loading {
                    this.refresh(window, cx);
                }
            });
        })
        .detach();
    }

    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            self.again = true;
            return;
        }
        (self.loading, self.again, self.last_look) = (true, false, now_ms());
        let (reach, began) = (Reach::of(cx), now_ms());
        cx.spawn_in(window, async move |this, cx| {
            let listing = cx.background_executor().spawn(async move { data::listing(&reach) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.took = now_ms() - began;
                this.loading = false;
                if this.again {
                    // Something was done since it was asked for.
                    this.refresh(window, cx);
                }
                this.apply(listing, window, cx);
            });
        })
        .detach();
    }

    fn apply(&mut self, l: Listing, window: &mut Window, cx: &mut Context<Self>) {
        self.loaded = true;
        data::looked(&l, cx);
        let same = self.repos == l.repos && self.no_git == l.no_git && !self.rows.is_empty();
        (self.repos, self.no_git) = (l.repos, l.no_git);
        if self.graph_root.as_ref().is_none_or(|r| !self.repos.iter().any(|x| &x.root == r)) {
            self.graph_root = self.repos.first().map(|r| r.root.clone());
        }
        for r in &self.repos {
            if self.drafts.contains_key(&r.root) {
                continue;
            }
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 10));
            let root = r.root.clone();
            let sub = cx.subscribe_in(&state, window, move |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => this.use_repo(&root, window, cx),
                InputEvent::Change | InputEvent::Blur => cx.notify(),
                _ => {}
            });
            self.drafts.insert(r.root.clone(), (state, sub));
        }
        if !same {
            self.rebuild(cx);
        }
        if self.graph_sig() != self.graph.sig || now_ms() - self.graph.at > 30_000.0 {
            self.load_graph(false, window, cx);
        }
        self.refresh_diff(cx);
        if !same {
            cx.notify();
        }
    }

    /// The repo of the file shown last, while Changes is narrowed to it.
    fn file_repo(&self, cx: &App) -> Option<String> {
        let path = self.files.read(cx).editor.current()?.path.clone()?;
        Some(actions::file_repo(&self.repos, &path)?.root.clone())
    }

    /// The tree again from the repos.
    pub(crate) fn rebuild(&mut self, cx: &mut Context<Self>) {
        let file = if self.all_repos { None } else { self.files.read(cx).editor.current().and_then(|t| t.path.clone()) };
        self.view = actions::changes_view(&self.repos, file.as_deref(), self.no_git);
        let mut rows = vec![];
        for (ri, rc) in self.view.repos.iter().enumerate() {
            if !self.view.single {
                rows.push(CRow::Repo(ri));
                if self.shut.contains(&format!("r:{}", rc.repo.root)) {
                    continue;
                }
            }
            rows.extend([CRow::Input(ri), CRow::Button(ri)]);
            for (gi, g) in rc.groups.iter().enumerate() {
                rows.push(CRow::Group(ri, gi));
                if !self.shut.contains(&group_key(&rc.repo.root, g.kind)) {
                    rows.extend((0..g.files.len()).map(|fi| CRow::File(ri, gi, fi)));
                }
            }
        }
        let keep = self.changes.logical_scroll_top();
        self.changes.reset_with_uniform_height(rows.len(), px(crate::side::ROW));
        if keep.item_ix < rows.len() {
            self.changes.scroll_to(keep);
        }
        self.rows = rows;
        cx.notify();
    }

    /// Changes narrows to the project of the file shown (or widens when none is), and the graph shows its history.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = if self.all_repos { None } else { self.file_repo(cx) };
        if repo != self.view.scoped {
            self.rebuild(cx);
            if let Some(r) = repo {
                self.use_repo(&r, window, cx);
            }
        }
        cx.notify();
    }

    // ---------- the graph ----------

    fn graph_sig(&self) -> String {
        self.graph_root.as_ref().and_then(|g| self.repos.iter().find(|r| &r.root == g)).map(|r| format!("{}|{}|{:?}|{:?}", r.root, r.branch, r.ahead, r.behind)).unwrap_or_default()
    }

    /// The graph follows the repo last used in Changes (VS Code's "Auto").
    pub(crate) fn use_repo(&mut self, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.graph_root.as_deref() != Some(root) {
            self.graph_root = Some(root.to_string());
            self.load_graph(false, window, cx);
        }
    }

    pub(crate) fn load_graph(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_seq += 1;
        let seq = self.graph_seq;
        let sig = self.graph_sig();
        let Some(root) = self.graph_root.clone() else {
            self.graph = GraphData { root: None, rows: vec![], n: 50, more: false, sig, at: now_ms() };
            self.rebuild_lines();
            cx.notify();
            return;
        };
        let same = self.graph.root.as_deref() == Some(root.as_str());
        let n = if !same { 50 } else { self.graph.n + if more { 50 } else { 0 } };
        let all = self.graph_all;
        // Not asked for twice while it is being read.
        (self.graph.sig, self.graph.at) = (sig.clone(), now_ms());
        let from = root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (rows, count) = cx
                .background_executor()
                .spawn(async move {
                    let log = history::log(&from, n, all);
                    (history::graph(&log, true), log.commits.len())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if seq != this.graph_seq {
                    return;
                }
                if !same {
                    this.opened.clear();
                }
                this.graph = GraphData { root: Some(root), rows, n, more: count >= n, at: now_ms(), sig };
                this.rebuild_lines();
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_lines(&mut self) {
        self.lines.clear();
        for (i, row) in self.graph.rows.iter().enumerate() {
            self.lines.push(GLine::Commit(i));
            if let Some(Some(files)) = self.opened.get(&row.item.id) {
                self.lines.extend((0..files.len()).map(|j| GLine::File(i, j)));
            }
        }
        if self.graph.more {
            self.lines.push(GLine::More);
        }
    }

    fn toggle_commit(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.opened.remove(&hash).is_some() {
            return self.rebuild_lines();
        }
        let Some(root) = self.graph.root.clone() else { return };
        self.opened.insert(hash.clone(), None);
        cx.spawn_in(window, async move |this, cx| {
            let h = hash.clone();
            let info = cx.background_executor().spawn(async move { history::show(&root, &h) }).await;
            let _ = this.update(cx, |this, cx| {
                if !this.opened.contains_key(&hash) {
                    return;
                }
                match info {
                    Ok(i) => {
                        let mut files = i.files;
                        files.sort_by(|a, b| actions::compare_paths(&a.path, &b.path));
                        this.opened.insert(hash, Some(files));
                    }
                    Err(e) => {
                        this.opened.remove(&hash);
                        layer::toast_error(e, cx);
                    }
                }
                this.rebuild_lines();
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- doing things ----------

    /// Runs a git change on a thread, then looks again; `graph`: the history may have moved too.
    fn run(&mut self, graph: bool, window: &mut Window, cx: &mut Context<Self>, job: Job) {
        let reach = Reach::of(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job(&reach.sources()) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.done(result, graph, window, cx));
        })
        .detach();
    }

    fn done(&mut self, result: Result<(), String>, graph: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = result {
            layer::toast_error(e, cx);
        }
        repos::forget();
        self.refresh(window, cx);
        if graph {
            self.load_graph(false, window, cx);
        }
    }

    pub(crate) fn stage(&mut self, root: &str, paths: Vec<String>, staged: bool, window: &mut Window, cx: &mut Context<Self>) {
        let root = root.to_string();
        self.run(false, window, cx, Box::new(move |src| if staged { actions::unstage(src, &root, &paths) } else { actions::stage(src, &root, &paths) }));
    }

    pub(crate) fn commit(&mut self, root: &str, how: CommitHow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.repos.iter().find(|r| r.root == root).cloned() else { return };
        if self.committing.contains(root) {
            return;
        }
        let message = self.drafts.get(root).map(|(s, _)| s.read(cx).value().to_string()).unwrap_or_default();
        match actions::commit_start(&repo, &message) {
            CommitStart::NeedMessage(m) | CommitStart::NothingStaged(m) => layer::toast(m, cx),
            CommitStart::Go { all } => self.do_commit(repo, message, all, how, window, cx),
            CommitStart::Ask { text, buttons } => {
                // The system's alert puts the first button at the right: Cancel, Never, Always, Yes; Return takes Yes.
                let n = buttons.len();
                let mut all = vec![(t("common.cancel"), Kind::Plain)];
                all.extend(buttons.into_iter().enumerate().rev().map(|(i, b)| (b, if i == 0 { Kind::Main } else { Kind::Plain })));
                let this = cx.weak_entity();
                let picked = all.len() - 1;
                let (title, detail) = split_message(&text);
                ask::ask_picking(title, detail, all, picked, window, cx, move |answer, window, cx| {
                    let Some(i) = answer.filter(|a| *a > 0).map(|a| (n - a) as i32) else { return };
                    if let Some(all) = actions::commit_answer(i) {
                        let _ = this.update(cx, |this, cx| this.do_commit(repo, message, all, how, window, cx));
                    }
                });
            }
        }
    }

    fn do_commit(&mut self, repo: Repo, message: String, all: bool, how: CommitHow, window: &mut Window, cx: &mut Context<Self>) {
        let root = repo.root.clone();
        if !self.committing.insert(root.clone()) {
            return;
        }
        let reach = Reach::of(cx);
        cx.spawn_in(window, async move |this, cx| {
            let (r, sent) = (repo.clone(), message.clone());
            let committed = cx
                .background_executor()
                .spawn({
                    let reach = reach.clone();
                    async move { actions::commit_with(&reach.sources(), &r, &sent, all, CommitHow::Commit) }
                })
                .await;
            let ok = committed.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.committing.remove(&root);
                // The message has done its work, unless another one was begun meanwhile.
                if ok
                    && let Some((s, _)) = this.drafts.get(&root)
                    && *s.read(cx).value() == *message
                {
                    s.clone().update(cx, |s, cx| s.set_value("", window, cx));
                }
                this.done(committed, true, window, cx);
            });
            if ok && how != CommitHow::Commit {
                let sent = cx
                    .background_executor()
                    .spawn(async move {
                        let src = reach.sources();
                        if how == CommitHow::Sync { actions::sync(&src, &repo) } else { actions::push(&src, &repo.root) }
                    })
                    .await;
                let _ = this.update_in(cx, |this, window, cx| this.done(sent, true, window, cx));
            }
        })
        .detach();
    }

    pub(crate) fn network(&mut self, root: &str, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let root = root.to_string();
        let repo = self.repos.iter().find(|r| r.root == root).cloned();
        let job: Job = Box::new(move |src| match (what, repo) {
            ("pull", _) => actions::pull(src, &root),
            ("push", _) => actions::push(src, &root),
            ("fetch", _) => actions::fetch(src, &root),
            ("publish", _) => actions::publish(src, &root),
            (_, Some(r)) => actions::sync(src, &r),
            _ => Ok(()),
        });
        self.run(true, window, cx, job);
    }

    pub(crate) fn discard(&mut self, root: &str, list: Vec<repos::Change>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = actions::discard_prompt(&list) else { return };
        // As the system's alert: the first button is at the right and takes Return.
        let n = prompt.buttons.len();
        let mut buttons = vec![(t("common.cancel"), Kind::Plain)];
        buttons.extend(prompt.buttons.iter().rev().map(|b| (b.clone(), Kind::Danger)));
        let (root, this, choices) = (root.to_string(), cx.weak_entity(), prompt.choices);
        let picked = buttons.len() - 1;
        let (message, rest) = split_message(&prompt.text);
        let detail = [rest, prompt.detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        ask::ask_picking(message, detail, buttons, picked, window, cx, move |answer, window, cx| {
            let Some(paths) = answer.filter(|a| *a > 0).and_then(|a| choices.get(n - a).cloned()) else { return };
            let _ = this.update(cx, |this, cx| this.run(false, window, cx, Box::new(move |src| actions::discard(src, &root, &paths))));
        });
    }

    // ---------- the tabs of the card ----------

    /// The tab in front: the one picked, else the diff, else the file shown last (or the last one opened).
    pub fn front(&self, cx: &App) -> Option<Tab> {
        let editor = &self.files.read(cx).editor;
        match self.front {
            Tab::File(id) if editor.tab(id).is_some() => return Some(self.front),
            _ if self.diff.is_some() => return Some(Tab::Diff),
            _ => {}
        }
        editor.current().or(editor.tabs().last()).map(|t| Tab::File(t.id))
    }

    pub fn tabs(&self, cx: &App) -> Vec<Tab> {
        self.diff.iter().map(|_| Tab::Diff).chain(self.files.read(cx).editor.tabs().iter().map(|t| Tab::File(t.id))).collect()
    }

    /// A tab picked: the diff or a file, with the keyboard.
    pub fn pick(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.front = tab;
        match tab {
            Tab::Diff => {
                if let Some((pane, _)) = &self.diff {
                    window.focus(&pane.focus_handle(cx), cx);
                }
            }
            Tab::File(id) => self.files.update(cx, |f, cx| f.show(id, window, cx)),
        }
        if let Some(ix) = self.tabs(cx).iter().position(|t| *t == tab) {
            self.tabs_scroll.scroll_to_item(ix);
        }
        self.follow(window, cx);
    }

    /// The tab goes: a file is saved first, a new one with text asks (`Files`).
    pub fn close_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            Tab::Diff => {
                self.diff = None;
                self.after_close(window, cx);
            }
            Tab::File(id) => self.files.update(cx, |f, cx| f.close(id, window, cx)),
        }
    }

    /// The keyboard stays in the card when the tab it was in went.
    pub(crate) fn after_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.front(cx) {
            Some(tab) => self.pick(tab, window, cx),
            None => {
                window.focus(&self.focus, cx);
                self.follow(window, cx);
            }
        }
    }

    /// The diff on show, if any.
    pub fn diff_pane(&self) -> Option<Entity<DiffPane>> {
        self.diff.as_ref().map(|d| d.0.clone())
    }

    pub fn open_diff(&mut self, spec: Spec, cx: &mut Context<Self>) {
        self.front = Tab::Diff;
        self.tabs_scroll.scroll_to_item(0);
        cx.notify();
        let same = |s: &Spec| (&s.root, &s.path, s.staged, &s.commit) == (&spec.root, &spec.path, spec.staged, &spec.commit);
        match &self.diff {
            // Read again, where it is.
            Some((pane, _)) if same(pane.read(cx).spec()) => pane.clone().update(cx, |p, cx| p.reload(cx)),
            _ => {
                let pane = cx.new(|cx| DiffPane::new(spec, cx));
                let sub = cx.subscribe(&pane, |_, _, _: &crate::diffpane::Changed, cx| cx.notify());
                self.diff = Some((pane, sub));
            }
        }
        self.diff_sig = self.sig_of_diff(cx);
    }

    /// What git says of the diff's file now: "gone" when it no longer has a change.
    fn sig_of_diff(&self, cx: &App) -> String {
        let Some((pane, _)) = &self.diff else { return String::new() };
        let s = pane.read(cx).spec();
        let file = self.repos.iter().find(|r| r.root == s.root).and_then(|r| r.files.iter().find(|f| f.path == s.path && f.staged == s.staged));
        file.map_or("gone".into(), |f| format!("{:?}/{:?}/{}", f.add, f.del, f.status))
    }

    /// The open diff reads itself again when its file's numbers moved.
    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        let Some((pane, _)) = &self.diff else { return };
        let sig = self.sig_of_diff(cx);
        if !pane.read(cx).spec().commit.is_empty() || sig == self.diff_sig {
            return;
        }
        let letter = sig.rsplit('/').next().filter(|_| sig != "gone").map(String::from);
        self.diff_sig = sig;
        pane.clone().update(cx, |p, cx| {
            if let Some(l) = letter {
                p.set_status(&l);
            }
            p.reload(cx);
        });
        cx.notify();
    }

    /// A file of a repo, in a tab beside the diff (or in its app when it isn't text).
    pub(crate) fn open_file(&mut self, abs: String, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        let roots: Vec<String> = self.repos.iter().map(|r| r.root.clone()).collect();
        let cwd = root.to_string();
        self.files.update(cx, |f, cx| f.ask(&abs, None, None, &roots, &cwd, window, cx));
    }

    /// Whether the files on the disk are to be watched.
    fn files_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.shown(window, cx);
        self.files.update(cx, |f, cx| f.set_shown(on, window, cx));
    }

    // ---------- the keys ----------

    /// The keys the card takes before the app does. True: taken.
    fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.shown(window, cx) || layer::has_sheet(window, cx) || self.menu.is_some() || !self.focus.contains_focused(window, cx) {
            return false;
        }
        let m = &k.modifiers;
        let command = if cfg!(target_os = "macos") { m.platform && !m.control } else { m.control && !m.platform };
        let front = self.front(cx);
        if command && !m.alt && !m.shift && k.key == "w" && let Some(tab) = front {
            self.close_tab(tab, window, cx);
            return true;
        }
        if m.control && !m.platform && !m.alt && k.key == "tab" {
            let tabs = self.tabs(cx);
            if tabs.len() < 2 {
                return false;
            }
            let at = tabs.iter().position(|t| Some(*t) == front).unwrap_or(0);
            let next = (at + if m.shift { tabs.len() - 1 } else { 1 }) % tabs.len();
            self.pick(tabs[next], window, cx);
            return true;
        }
        match front {
            Some(Tab::File(id)) => self.files.read(cx).view(id).is_some_and(|v| v.update(cx, |v, cx| v.key(k, window, cx))),
            _ => false,
        }
    }

    /// Up and down move through a list's rows, Enter opens, left and right fold (VS Code's list keys).
    pub(crate) fn list_key(&mut self, graph: bool, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "left" | "right" | "enter") {
            return;
        }
        let keys: Vec<(usize, String)> = if graph {
            (0..self.lines.len()).filter_map(|i| Some((i, self.line_key(i)?))).collect()
        } else {
            (0..self.rows.len()).filter_map(|i| Some((i, self.row_key(i)?))).collect()
        };
        let now = keys.iter().position(|(_, k)| Some(k) == self.sel.as_ref());
        match (key, now) {
            ("up" | "down", _) => {
                let to = match now {
                    Some(i) if key == "down" => (i + 1).min(keys.len().saturating_sub(1)),
                    Some(i) => i.saturating_sub(1),
                    None => 0,
                };
                let Some((ix, k)) = keys.get(to) else { return };
                self.sel = Some(k.clone());
                if graph {
                    self.graph_scroll.scroll_to_item(*ix, ScrollStrategy::Nearest);
                } else {
                    self.changes.scroll_to_reveal_item(*ix);
                }
                if k.starts_with("f:") || k.starts_with("h:") {
                    self.click(graph, *ix, window, cx);
                }
            }
            ("enter", Some(i)) => self.click(graph, keys[i].0, window, cx),
            (_, Some(i)) => {
                let k = &keys[i].1;
                let open = key == "right";
                if let Some(hash) = k.strip_prefix("c:") {
                    if open != self.opened.contains_key(hash) {
                        self.click(graph, keys[i].0, window, cx);
                    }
                } else if k.starts_with("r:") || k.starts_with("g:") {
                    if open { self.shut.remove(k) } else { self.shut.insert(k.clone()) };
                    self.rebuild(cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn row_key(&self, i: usize) -> Option<String> {
        match *self.rows.get(i)? {
            CRow::Repo(r) => Some(format!("r:{}", self.view.repos[r].repo.root)),
            CRow::Group(r, g) => Some(group_key(&self.view.repos[r].repo.root, self.view.repos[r].groups[g].kind)),
            CRow::File(r, g, f) => {
                let f = &self.view.repos[r].groups[g].files[f];
                Some(format!("f:{}|{}|{}", self.view.repos[r].repo.root, f.change.path, u8::from(f.staged)))
            }
            _ => None,
        }
    }

    pub(crate) fn line_key(&self, i: usize) -> Option<String> {
        match *self.lines.get(i)? {
            GLine::Commit(r) => Some(format!("c:{}", self.graph.rows[r].item.id)),
            GLine::File(r, f) => {
                let id = &self.graph.rows[r].item.id;
                Some(format!("h:{id}|{}", self.opened.get(id)?.as_ref()?.get(f)?.path))
            }
            GLine::More => None,
        }
    }

    /// A row's click, the mouse's or Enter's.
    pub(crate) fn click(&mut self, graph: bool, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let key = if graph { self.line_key(i) } else { self.row_key(i) };
        if key.is_some() {
            self.sel = key.clone();
            window.focus(&self.lists[usize::from(graph)], cx);
        }
        if graph {
            match self.lines.get(i).copied() {
                Some(GLine::More) => self.load_graph(true, window, cx),
                Some(GLine::Commit(r)) => {
                    let row = &self.graph.rows[r];
                    if !matches!(row.kind, RowKind::Incoming | RowKind::Outgoing) {
                        self.toggle_commit(row.item.id.clone(), window, cx);
                    }
                }
                Some(GLine::File(r, f)) => {
                    let item = &self.graph.rows[r].item;
                    let Some(f) = self.opened.get(&item.id).and_then(|o| o.as_ref()?.get(f)) else { return };
                    let spec = Spec {
                        root: self.graph.root.clone().unwrap_or_default(),
                        path: f.path.clone(),
                        staged: false,
                        commit: item.id.clone(),
                        parent: item.parent_ids.first().cloned(),
                        status: f.status.clone(),
                    };
                    self.open_diff(spec, cx);
                }
                None => {}
            }
            return;
        }
        let Some(row) = self.rows.get(i).copied() else { return };
        let (CRow::Repo(ri) | CRow::Input(ri) | CRow::Button(ri) | CRow::Group(ri, _) | CRow::File(ri, ..)) = row;
        let root = self.view.repos[ri].repo.root.clone();
        self.use_repo(&root, window, cx);
        match row {
            // A group folds with a click anywhere on it; a repo with its twistie (its row has buttons).
            CRow::Group(..) => self.fold(key.unwrap_or_default(), cx),
            CRow::File(_, gi, fi) => {
                let f = &self.view.repos[ri].groups[gi].files[fi];
                let spec = Spec { root, path: f.change.path.clone(), staged: f.staged, commit: String::new(), parent: None, status: f.change.status.clone() };
                self.open_diff(spec, cx);
            }
            _ => {}
        }
    }

    pub(crate) fn fold(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.shut.remove(&key) {
            self.shut.insert(key);
        }
        self.rebuild(cx);
    }

    pub(crate) fn toggle_pane(&mut self, which: usize, cx: &mut Context<Self>) {
        self.pane_shut[which] = !self.pane_shut[which];
        prefs::set(if which == 0 { "git.shut.changes" } else { "git.shut.graph" }, self.pane_shut[which]);
        cx.notify();
    }

    /// "Show All Repositories" and back, while a file is open. None: there is nothing to switch.
    pub(crate) fn scope_switch(&self, cx: &App) -> Option<bool> {
        if !self.all_repos && self.file_repo(cx).is_some() {
            return Some(true);
        }
        (self.all_repos && self.files.read(cx).editor.tabs().iter().any(|t| !t.untitled())).then_some(false)
    }

    pub(crate) fn set_all_repos(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.all_repos = all;
        self.rebuild(cx);
        if let Some(r) = self.view.scoped.clone() {
            self.use_repo(&r, window, cx);
        }
    }

    // ---------- menus and sashes ----------

    pub(crate) fn open_menu(&mut self, items: Vec<Item>, ev: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let before = window.focused(cx);
        let at = ev.position();
        let menu = menu::Menu::open(items, point(at.x - px(8.0), at.y + px(14.0)), window, cx);
        let gone = cx.subscribe_in(&menu, window, move |this, menu, _: &DismissEvent, window, cx| {
            // The keyboard goes back to where it was.
            if menu.focus_handle(cx).is_focused(window)
                && let Some(f) = &before
            {
                window.focus(f, cx);
            }
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    /// A menu's row that does something to the page.
    pub(crate) fn item(cx: &Context<Self>, label: String, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Item {
        let this = cx.weak_entity();
        Item::new(label, move |window, cx| {
            let _ = this.update(cx, |this, cx| f(this, window, cx));
        })
    }

    fn dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let side = self.side_at;
        match self.drag {
            Some(Drag::Side) => self.side_w = f32::from(at.x - side.left()).min(self.page_w - MIN_CARD).max(MIN_SIDE),
            Some(Drag::Graph) => self.graph_h = f32::from(side.bottom() - at.y).min(f32::from(side.size.height) - 35.0 - MIN_PANE).max(MIN_PANE),
            None => return,
        }
        cx.notify();
    }

    fn drop_sash(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Side) => prefs::set("git.sideWidth", self.side_w.round() as f64),
            Some(Drag::Graph) => prefs::set("git.graphHeight", self.graph_h.round() as f64),
            None => return,
        }
        cx.notify();
    }
}

/// A question's first paragraph is the alert's message (bold), the rest its smaller text.
fn split_message(text: &str) -> (String, String) {
    match text.split_once("\n\n") {
        Some((message, rest)) => (message.to_owned(), rest.to_owned()),
        None => (text.to_owned(), String::new()),
    }
}

fn group_key(root: &str, kind: GroupKind) -> String {
    format!("g:{root}|{}", if kind == GroupKind::Index { "index" } else { "work" })
}

impl Focusable for SourceControl {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for SourceControl {
    fn title(&self, _: &App) -> SharedString {
        t("git.title").into()
    }

    fn icon(&self) -> &'static str {
        icons::SOURCE_CONTROL
    }

    fn dirty(&self, cx: &App) -> bool {
        fileedit::dirty(cx)
    }

    /// The files stay open behind it, saved; a new one's text is kept.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.files.update(cx, |f, cx| f.save_all(window, cx));
        true
    }
}

impl Render for SourceControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch(window, cx);
        let side = (!self.side_off).then(|| self.side(window, cx));
        let sash = (!self.side_off).then(|| {
            div()
                .id("sash-v")
                .absolute()
                .left(px(self.side_w + 2.0))
                .top_0()
                .bottom_0()
                .w(px(4.0))
                .cursor_col_resize()
                .when(self.drag == Some(Drag::Side), |d| d.bg(c("accent")))
                .hover(|s| s.bg(c("accent")))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.drag = Some(Drag::Side);
                    cx.notify();
                }))
        });
        let card = self.card(window, cx);
        let status = self.status_bar(cx);
        let this = cx.weak_entity();
        div()
            .id("scm")
            .track_focus(&self.focus)
            .key_context("SourceControl")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .text_color(c("txt"))
            .font_family(orbiterm_ui::shape::family_of("system"))
            .text_size(u(13.0))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.drag.is_some() && ev.pressed_button != Some(MouseButton::Left) {
                    this.drop_sash(cx);
                }
                this.dragged(ev.position, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_sash(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_sash(cx)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(8.0))
                    // How wide the page is, for the sash.
                    .child(canvas(move |b, _, cx| drop(this.update(cx, |this, _| this.page_w = f32::from(b.size.width))), |_, _, _, _| ()).absolute().size_full())
                    .children(side)
                    .child(card)
                    .children(sash),
            )
            .child(status)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

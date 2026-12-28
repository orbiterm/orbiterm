//! The Source Control page (git.js): the repositories' changes with their message box and commit button, the history
//! graph below, and beside them the diff of what is picked, with the status bar under all of it.

use crate::codicon::ci;
use crate::data::{self, Listing, Reach};
use crate::diffpane::{DiffPane, Spec};
use crate::graph;
use crate::look::{self, u};
use crate::parts::{al, card, count_badge, file_icon, soft_line};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState, Textarea};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_git::actions::{self, ActionButton, ChangesView, CommitHow, CommitStart, GroupKind};
use orbiterm_git::history::{self, CommitFile, GraphRow, RowKind};
use orbiterm_git::repos::{self, Repo};
use orbiterm_ui::ask::{self, Kind};
use orbiterm_ui::menu::{self, Item};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, hair, icons, layer, one_line};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const MOD: &str = if cfg!(windows) { "Ctrl+" } else { "\u{2318}" };
const ROW: f32 = 22.0;

/// A row of the changes tree: indexes into `view`.
#[derive(Clone, Copy)]
enum CRow {
    Repo(usize),
    Input(usize),
    Button(usize),
    Group(usize, usize),
    File(usize, usize, usize),
}

/// A row of the graph list.
#[derive(Clone, Copy)]
enum GLine {
    Commit(usize),
    File(usize, usize),
    More,
}

struct GraphData {
    root: Option<String>,
    rows: Vec<GraphRow>,
    n: usize,
    more: bool,
    sig: String,
    at: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Side,
    Graph,
}

pub struct SourceControl {
    key: SharedString,
    focus: FocusHandle,
    repos: Vec<Repo>,
    no_git: bool,
    loaded: bool,
    loading: bool,
    /// Something happened while the page wasn't in front: look again when it is.
    stale: bool,
    last_look: f64,
    /// How long the last pass took, in ms.
    took: f64,
    view: ChangesView,
    rows: Vec<CRow>,
    changes: ListState,
    drafts: HashMap<String, (Entity<TextareaState>, Subscription)>,
    sel: Option<String>,
    shut: HashSet<String>,
    pane_shut: [bool; 2],
    graph_root: Option<String>,
    graph: GraphData,
    graph_all: bool,
    opened: HashMap<String, Option<Vec<CommitFile>>>,
    lines: Vec<GLine>,
    graph_scroll: UniformListScrollHandle,
    graph_seq: u64,
    /// The file a diff shows, with its entity.
    diff: Option<(Spec, Entity<DiffPane>, Subscription)>,
    scoped_file: Option<String>,
    all_repos: bool,
    side_w: f32,
    graph_h: f32,
    drag: Option<Drag>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    _subs: Vec<Subscription>,
}

impl SourceControl {
    pub fn new(key: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = orbiterm_ui::hub::Hub::global(cx);
        let subs = vec![
            // What the sessions write is the news that something changed.
            cx.subscribe_in(&hub, window, |this, _, event: &orbiterm_ui::hub::HubEvent, window, cx| {
                if !matches!(event, orbiterm_ui::hub::HubEvent::Chats) {
                    this.poke(window, cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.poke(window, cx);
                }
            }),
        ];
        // The list moves with the disk: a look every 4 s while the page is in front, never closer than ten times what
        // the last one took, and none while the window is hidden. A closed page ends the loop.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    if this.loaded && !this.loading && this.shown(window, cx) && now_ms() - this.last_look >= (10.0 * this.took).max(4000.0) {
                        this.refresh(window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let num = |k: &str, d: f64| prefs::number(k).filter(|v| *v > 0.0).unwrap_or(d) as f32;
        let me = SourceControl {
            key: key.into(),
            focus: cx.focus_handle(),
            repos: vec![],
            no_git: false,
            loaded: false,
            loading: false,
            stale: true,
            last_look: 0.0,
            took: 0.0,
            view: actions::changes_view(&[], None, false),
            rows: vec![],
            changes: ListState::new(0, ListAlignment::Top, px(400.0)),
            drafts: HashMap::new(),
            sel: None,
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
            scoped_file: None,
            all_repos: false,
            side_w: num("git.sideWidth", 300.0),
            graph_h: num("git.graphHeight", 0.0),
            drag: None,
            menu: None,
            _subs: subs,
        };
        me
    }

    /// Shows this repo in the graph and looks at the page again.
    pub fn show_repo(&mut self, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.shut.remove(&format!("r:{root}"));
        self.graph_root = Some(root.to_string());
        self.graph.sig.clear();
        self.stale = true;
        self.refresh(window, cx);
    }

    /// The front page, or the window being the one in use: only then is it worth a look.
    fn shown(&self, window: &Window, cx: &App) -> bool {
        if !window.is_window_active() {
            return false;
        }
        match pages::frame(cx) {
            Some(f) => f.front_page(cx).is_none_or(|k| k == self.key),
            None => true,
        }
    }

    /// Something changed: look again when the page is in front, else remember to.
    fn poke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown(window, cx) {
            // A burst of news is one look.
            if !self.loading && now_ms() - self.last_look > 700.0 {
                self.refresh(window, cx);
            } else {
                self.stale = true;
                let wait = Duration::from_millis(800);
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.stale && this.shown(window, cx) {
                            this.refresh(window, cx);
                        }
                    });
                })
                .detach();
            }
        } else {
            self.stale = true;
        }
    }

    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            self.stale = true;
            return;
        }
        self.loading = true;
        self.stale = false;
        self.last_look = now_ms();
        let reach = Reach::of(cx);
        let began = now_ms();
        cx.spawn_in(window, async move |this, cx| {
            let listing = cx.background_executor().spawn(async move { data::listing(&reach) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.took = now_ms() - began;
                this.apply(listing, window, cx)
            });
        })
        .detach();
    }

    fn apply(&mut self, l: Listing, window: &mut Window, cx: &mut Context<Self>) {
        self.loading = false;
        self.loaded = true;
        self.repos = l.repos;
        self.no_git = l.no_git;
        if self.graph_root.as_ref().is_none_or(|r| !self.repos.iter().any(|x| &x.root == r)) {
            self.graph_root = self.repos.first().map(|r| r.root.clone());
        }
        let roots: HashSet<String> = self.repos.iter().map(|r| r.root.clone()).collect();
        self.drafts.retain(|k, _| roots.contains(k));
        for r in &self.repos {
            let placeholder = tp("git.msg.placeholder", &[("mod", MOD), ("branch", &r.branch)]);
            match self.drafts.get(&r.root) {
                Some((state, _)) => {
                    let state = state.clone();
                    state.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
                }
                None => {
                    let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 10).placeholder(placeholder));
                    let root = r.root.clone();
                    let sub = cx.subscribe_in(&state, window, move |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::PressEnter { secondary: true, .. } => this.commit(&root, CommitHow::Commit, window, cx),
                        InputEvent::Focus => {
                            if this.graph_root.as_deref() != Some(root.as_str()) {
                                this.graph_root = Some(root.clone());
                                this.load_graph(false, window, cx);
                            }
                        }
                        _ => {}
                    });
                    self.drafts.insert(r.root.clone(), (state, sub));
                }
            }
        }
        self.rebuild(cx);
        let sig = self.graph_root.as_ref().and_then(|g| self.repos.iter().find(|r| &r.root == g)).map(|r| format!("{}|{}|{:?}|{:?}", r.root, r.branch, r.ahead, r.behind)).unwrap_or_default();
        if sig != self.graph.sig || now_ms() - self.graph.at > 30_000.0 {
            self.load_graph(false, window, cx);
        }
        self.refresh_diff(cx);
        cx.notify();
    }

    /// The tree again from the repos.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
        let scoped = if self.all_repos { None } else { self.scoped_file.as_deref() };
        self.view = actions::changes_view(&self.repos, scoped, self.no_git);
        let mut rows = vec![];
        for (ri, rc) in self.view.repos.iter().enumerate() {
            let multi = !self.view.single;
            if multi {
                rows.push(CRow::Repo(ri));
                if self.shut.contains(&format!("r:{}", rc.repo.root)) {
                    continue;
                }
            }
            rows.push(CRow::Input(ri));
            rows.push(CRow::Button(ri));
            for (gi, g) in rc.groups.iter().enumerate() {
                rows.push(CRow::Group(ri, gi));
                if !self.shut.contains(&group_key(&rc.repo.root, g.kind)) {
                    rows.extend((0..g.files.len()).map(|fi| CRow::File(ri, gi, fi)));
                }
            }
        }
        let keep = self.changes.logical_scroll_top();
        self.changes.reset(rows.len());
        if keep.item_ix < rows.len() {
            self.changes.scroll_to(keep);
        }
        self.rows = rows;
    }

    // ---------- the graph ----------

    fn load_graph(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_seq += 1;
        let seq = self.graph_seq;
        let Some(root) = self.graph_root.clone() else {
            self.graph = GraphData { root: None, rows: vec![], n: 50, more: false, sig: String::new(), at: now_ms() };
            self.rebuild_lines();
            cx.notify();
            return;
        };
        let n = if more { self.graph.n + 50 } else if self.graph.root.as_deref() == Some(root.as_str()) { self.graph.n } else { 50 };
        let all = self.graph_all;
        let sig = self.repos.iter().find(|r| r.root == root).map(|r| format!("{}|{}|{:?}|{:?}", r.root, r.branch, r.ahead, r.behind)).unwrap_or_default();
        let from = root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (rows, count) = cx
                .background_executor()
                .spawn(async move {
                    let log = history::log(&from, n, all);
                    let count = log.commits.len();
                    (history::graph(&log, true), count)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if seq != this.graph_seq {
                    return;
                }
                if this.graph.root.as_deref() != Some(root.as_str()) {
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
        let mut lines = vec![];
        for (i, row) in self.graph.rows.iter().enumerate() {
            lines.push(GLine::Commit(i));
            if let Some(Some(files)) = self.opened.get(&row.item.id) {
                lines.extend((0..files.len()).map(|j| GLine::File(i, j)));
            }
        }
        if self.graph.more {
            lines.push(GLine::More);
        }
        self.lines = lines;
    }

    fn toggle_commit(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.remove(&hash).is_some() {
            self.rebuild_lines();
            cx.notify();
            return;
        }
        self.opened.insert(hash.clone(), None);
        let Some(root) = self.graph.root.clone() else { return };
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

    fn done(&mut self, result: Result<(), String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = result {
            layer::toast_error(e, cx);
        }
        repos::forget();
        self.stale = true;
        self.loading = false;
        self.refresh(window, cx);
        self.load_graph(false, window, cx);
    }

    /// Runs a git change on a thread and looks again.
    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>, job: impl FnOnce(&repos::Sources) -> Result<(), String> + Send + 'static) {
        let reach = Reach::of(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job(&reach.sources()) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.done(result, window, cx));
        })
        .detach();
    }

    fn stage(&mut self, root: &str, paths: Vec<String>, staged: bool, window: &mut Window, cx: &mut Context<Self>) {
        let root = root.to_string();
        self.run(window, cx, move |src| if staged { actions::unstage(src, &root, &paths) } else { actions::stage(src, &root, &paths) });
    }

    fn commit(&mut self, root: &str, how: CommitHow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.repos.iter().find(|r| r.root == root).cloned() else { return };
        let message = self.drafts.get(root).map(|(s, _)| s.read(cx).value().to_string()).unwrap_or_default();
        match actions::commit_start(&repo, &message) {
            CommitStart::NeedMessage(m) | CommitStart::NothingStaged(m) => layer::toast(m, cx),
            CommitStart::Go { all } => self.do_commit(repo, message, all, how, window, cx),
            CommitStart::Ask { text, buttons } => {
                let mut b: Vec<(String, Kind)> = buttons.into_iter().map(|s| (s, Kind::Plain)).collect();
                b.insert(0, (t("common.cancel"), Kind::Plain));
                if let Some(first) = b.get_mut(1) {
                    first.1 = Kind::Main;
                }
                let this = cx.weak_entity();
                ask::ask("", text, b, window, cx, move |answer, window, cx| {
                    // The buttons are Cancel, Yes, Always, Never.
                    let Some(i) = answer.filter(|a| *a > 0).map(|a| a as i32 - 1) else { return };
                    if let Some(all) = actions::commit_answer(i) {
                        let _ = this.update(cx, |this, cx| this.do_commit(repo, message, all, how, window, cx));
                    }
                });
            }
        }
    }

    fn do_commit(&mut self, repo: Repo, message: String, all: bool, how: CommitHow, window: &mut Window, cx: &mut Context<Self>) {
        let root = repo.root.clone();
        let reach = Reach::of(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { actions::commit_with(&reach.sources(), &repo, &message, all, how) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if result.is_ok()
                    && let Some((s, _)) = this.drafts.get(&root)
                {
                    let s = s.clone();
                    s.update(cx, |s, cx| s.set_value("", window, cx));
                }
                this.done(result, window, cx);
            });
        })
        .detach();
    }

    fn network(&mut self, root: &str, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let root = root.to_string();
        let repo = self.repos.iter().find(|r| r.root == root).cloned();
        self.run(window, cx, move |src| match what {
            "pull" => actions::pull(src, &root),
            "push" => actions::push(src, &root),
            "fetch" => actions::fetch(src, &root),
            "publish" => actions::publish(src, &root),
            _ => match &repo {
                Some(r) => actions::sync(src, r),
                None => Ok(()),
            },
        });
    }

    fn discard(&mut self, root: &str, list: Vec<repos::Change>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = actions::discard_prompt(&list) else { return };
        let mut buttons = vec![(t("common.cancel"), Kind::Plain)];
        let danger = prompt.buttons.len();
        buttons.extend(prompt.buttons.iter().enumerate().map(|(i, b)| (b.clone(), if i + 1 == danger { Kind::Danger } else { Kind::Plain })));
        let text = if prompt.detail.is_empty() { prompt.text.clone() } else { format!("{}\n\n{}", prompt.text, prompt.detail) };
        let (root, this) = (root.to_string(), cx.weak_entity());
        ask::ask("", text, buttons, window, cx, move |answer, window, cx| {
            let Some(i) = answer.filter(|a| *a > 0).map(|a| a - 1) else { return };
            let Some(paths) = prompt.choices.get(i).cloned() else { return };
            let _ = this.update(cx, |this, cx| this.run(window, cx, move |src| actions::discard(src, &root, &paths)));
        });
    }

    // ---------- the editor card ----------

    /// The diff on show, if any.
    pub fn diff_pane(&self) -> Option<Entity<DiffPane>> {
        self.diff.as_ref().map(|d| d.1.clone())
    }

    pub fn open_diff(&mut self, spec: Spec, cx: &mut Context<Self>) {
        let pane = cx.new(|cx| DiffPane::new(spec.clone(), cx));
        let sub = cx.subscribe(&pane, |_, _, _: &crate::diffpane::Changed, cx| cx.notify());
        self.diff = Some((spec, pane, sub));
        cx.notify();
    }

    fn close_diff(&mut self, cx: &mut Context<Self>) {
        self.diff = None;
        cx.notify();
    }

    /// A change in the work tree: the open diff reads itself again when its file's numbers moved.
    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        let Some((spec, pane, _)) = &self.diff else { return };
        if !spec.commit.is_empty() {
            return;
        }
        let pane = pane.clone();
        pane.update(cx, |p, cx| p.reload(cx));
    }

    fn open_file(&mut self, abs: String, window: &mut Window, cx: &mut Context<Self>) {
        let roots: Vec<String> = self.repos.iter().map(|r| r.root.clone()).collect();
        let cwd = self.graph_root.clone().unwrap_or_default();
        crate::fileedit::open_file(&abs, None, &roots, false, &cwd, window, cx);
    }

    fn open_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = menu::Menu::open(items, at, window, cx);
        let gone = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    fn below(ev: &ClickEvent) -> Point<Pixels> {
        let p = ev.position();
        point(p.x - px(8.0), p.y + px(14.0))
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
}

// ---------- drawing ----------

/// A row of a list: its twistie, its content, selected or not.
fn tree_row(id: impl Into<ElementId>, selected: bool, depth: usize, twistie: Option<bool>) -> Stateful<Div> {
    let pad = 8.0 + (depth.saturating_sub(1)) as f32 * 8.0;
    div()
        .id(id)
        .group("row")
        .relative()
        .flex()
        .items_center()
        .h(u(ROW))
        .w_full()
        .rounded(u(4.0))
        .cursor_pointer()
        .when(selected, |d| d.bg(look::selected()))
        .hover(|s| s.bg(if selected { look::selected() } else { look::hover() }))
        .child(match twistie {
            Some(shut) => div().flex().flex_none().items_center().justify_center().w(u(22.0)).pl(u(pad - 6.0)).child(ci(if shut { "chevron-right" } else { "chevron-down" }, look::icon_color())).into_any_element(),
            None => div().flex_none().w(u(pad)).into_any_element(),
        })
}

impl SourceControl {
    fn render_changes_item(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(ix).copied() else { return div().into_any_element() };
        let depth = if self.view.single { 1 } else { 2 };
        match row {
            CRow::Repo(ri) => self.repo_row(ri, cx),
            CRow::Input(ri) => self.input_row(ri, depth, window, cx),
            CRow::Button(ri) => self.button_row(ri, depth, cx),
            CRow::Group(ri, gi) => self.group_row(ri, gi, depth, cx),
            CRow::File(ri, gi, fi) => self.file_row(ri, gi, fi, depth + 1, cx),
        }
    }

    fn repo_row(&mut self, ri: usize, cx: &mut Context<Self>) -> AnyElement {
        let rc = &self.view.repos[ri];
        let r = &rc.repo;
        let root = r.root.clone();
        let key = format!("r:{root}");
        let shut = self.shut.contains(&key);
        let sync: AnyElement = if r.ahead.is_none() {
            let root = root.clone();
            al(("pub", ri), "cloud-upload", t("git.publishBranch")).on_click(cx.listener(move |this, _, window, cx| this.network(&root, "publish", window, cx))).into_any_element()
        } else {
            let root = root.clone();
            let n = (r.behind.unwrap_or(0), r.ahead.unwrap_or(0));
            al(("sync", ri), "sync", t("git.syncChanges"))
                .on_click(cx.listener(move |this, _, window, cx| this.network(&root, "sync", window, cx)))
                .when(n.0 > 0 || n.1 > 0, |d| d.child(div().ml(u(2.0)).text_size(u(11.0)).child(format!("{}\u{2193} {}\u{2191}", n.0, n.1))))
                .into_any_element()
        };
        let menu_root = root.clone();
        let selected = self.sel.as_deref() == Some(key.as_str());
        let k2 = key.clone();
        tree_row(("repo", ri), selected, 1, Some(shut))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sel = Some(k2.clone());
                if !this.shut.remove(&k2) {
                    this.shut.insert(k2.clone());
                }
                this.rebuild(cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h_full()
                    .overflow_hidden()
                    .pr(u(4.0))
                    .child(ci("repo-selected", look::icon_color()).pr(u(2.0)))
                    .child(one_line(rc.repo.name.clone()).font_weight(FontWeight::BOLD))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .justify_end()
                            .gap(u(2.0))
                            .min_w(u(24.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .id(("branch", ri))
                                    .flex()
                                    .items_center()
                                    .p(u(2.0))
                                    .text_size(u(11.0))
                                    .text_color(c("txt2"))
                                    .tooltip(orbiterm_ui::tip(rc.branch_tip.clone()))
                                    .child(ci("git-branch", look::icon_color()))
                                    .child(div().ml(u(2.0)).child(rc.branch_label.clone())),
                            )
                            .child(sync)
                            .child(al(("rmenu", ri), "ellipsis", t("git.moreActions")).on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                                this.repo_menu(&menu_root, SourceControl::below(ev), window, cx);
                            }))),
                    ),
            )
            .into_any_element()
    }

    fn repo_menu(&mut self, root: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let go = |what: &'static str, root: String, this: WeakEntity<Self>| {
            Item::new(
                t(match what {
                    "pull" => "git.pull",
                    "push" => "git.push",
                    _ => "git.fetch",
                }),
                move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.network(&root, what, window, cx));
                },
            )
        };
        let how = |label: &str, how: CommitHow, root: String, this: WeakEntity<Self>| Item::new(label.to_string(), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.commit(&root, how, window, cx));
        });
        let r = root.to_string();
        let items = vec![
            go("pull", r.clone(), this.clone()),
            go("push", r.clone(), this.clone()),
            go("fetch", r.clone(), this.clone()),
            Item::Separator,
            how(&t("git.commit"), CommitHow::Commit, r.clone(), this.clone()),
            how(&t("git.commitPush"), CommitHow::Push, r.clone(), this.clone()),
            how(&t("git.commitSync"), CommitHow::Sync, r, this),
        ];
        self.open_menu(items, at, window, cx);
    }

    fn input_row(&mut self, ri: usize, depth: usize, _window: &mut Window, _cx: &mut Context<Self>) -> AnyElement {
        let root = self.view.repos[ri].repo.root.clone();
        let Some((state, _)) = self.drafts.get(&root) else { return div().into_any_element() };
        let pad = 8.0 + (depth.saturating_sub(1)) as f32 * 8.0;
        div()
            .w_full()
            .py(u(3.0))
            .pl(u(pad + 3.0))
            .pr(u(4.0))
            .child(
                div()
                    .w_full()
                    .px(u(6.0))
                    .py(u(2.0))
                    .rounded(u(4.0))
                    .border_1()
                    .border_color(hair())
                    .bg(look::input_bg())
                    .text_color(c("txt"))
                    .child(Textarea::new(state)),
            )
            .into_any_element()
    }

    fn button_row(&mut self, ri: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let rc = &self.view.repos[ri];
        let root = rc.repo.root.clone();
        let pad = 8.0 + (depth.saturating_sub(1)) as f32 * 8.0;
        let (label, act, more, off) = match &rc.button {
            ActionButton::Commit { disabled, label } => (div().flex().items_center().gap(u(2.0)).child(ci("check", c("ink"))).child(label.clone()), "commit", true, *disabled),
            ActionButton::Publish { label } => (div().flex().items_center().gap(u(2.0)).child(ci("cloud-upload", c("ink"))).child(label.clone()), "publish", false, false),
            ActionButton::Sync { label, ahead, behind } => {
                let mut d = div().flex().items_center().gap(u(2.0)).child(ci("sync", c("ink"))).child(label.clone());
                if *behind > 0 {
                    d = d.child(behind.to_string()).child(ci("arrow-down", c("ink")));
                }
                if *ahead > 0 {
                    d = d.child(ahead.to_string()).child(ci("arrow-up", c("ink")));
                }
                (d, "sync", false, false)
            }
        };
        let r1 = root.clone();
        let r2 = root.clone();
        let main = div()
            .id(("main", ri))
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .min_w_0()
            .px(u(8.0))
            .py(u(4.0))
            .bg(c("accent"))
            .text_color(c("ink"))
            .text_size(u(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .rounded_l(u(4.0))
            .when(!more, |d| d.rounded_r(u(4.0)))
            .cursor_pointer()
            .aria_label(t("git.commit"))
            .hover(|s| s.bg(c("accent-soft")))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| match act {
                "commit" => this.commit(&r1, CommitHow::Commit, window, cx),
                "publish" => this.network(&r1, "publish", window, cx),
                _ => this.network(&r1, "sync", window, cx),
            }));
        div()
            .w_full()
            .h(u(28.0))
            .flex()
            .items_center()
            .pl(u(pad + 3.0))
            .pr(u(4.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .overflow_hidden()
                    .rounded(u(4.0))
                    .when(off, |d| d.opacity(0.4))
                    .child(main)
                    .when(more, |d| {
                        d.child(div().flex().flex_none().py(u(4.0)).bg(c("accent")).child(div().w(px(1.0)).h_full().bg(ca("ink", 0.35)))).child(
                            div()
                                .id(("more", ri))
                                .flex()
                                .items_center()
                                .px(u(4.0))
                                .bg(c("accent"))
                                .rounded_r(u(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(c("accent-soft")))
                                .aria_label(t("git.moreActions"))
                                .child(ci("chevron-down", c("ink")))
                                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                                    let this_w = cx.weak_entity();
                                    let how = |label: String, how: CommitHow, root: String, w: WeakEntity<Self>| {
                                        Item::new(label, move |window, cx| {
                                            let _ = w.update(cx, |this, cx| this.commit(&root, how, window, cx));
                                        })
                                    };
                                    let items = vec![
                                        how(t("git.commit"), CommitHow::Commit, r2.clone(), this_w.clone()),
                                        how(t("git.commitPush"), CommitHow::Push, r2.clone(), this_w.clone()),
                                        how(t("git.commitSync"), CommitHow::Sync, r2.clone(), this_w),
                                    ];
                                    this.open_menu(items, SourceControl::below(ev), window, cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    fn group_row(&mut self, ri: usize, gi: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let rc = &self.view.repos[ri];
        let g = &rc.groups[gi];
        let root = rc.repo.root.clone();
        let key = group_key(&root, g.kind);
        let shut = self.shut.contains(&key);
        let staged = g.kind == GroupKind::Index;
        let paths: Vec<String> = g.files.iter().map(|f| f.change.path.clone()).collect();
        let changes: Vec<repos::Change> = g.files.iter().map(|f| f.change.clone()).collect();
        let (r1, r2) = (root.clone(), root.clone());
        let p1 = paths.clone();
        let acts = div()
            .hidden()
            .group_hover("row", |s| s.flex())
            .items_center()
            .gap(u(2.0))
            .h_full()
            .child(if staged {
                al(("unstage-all", ri), "remove", t("git.unstageAll")).on_click(cx.listener(move |this, _, window, cx| this.stage(&r1, p1.clone(), true, window, cx))).into_any_element()
            } else {
                div()
                    .flex()
                    .gap(u(2.0))
                    .child(al(("discard-all", ri), "discard", t("git.discardAll")).on_click(cx.listener(move |this, _, window, cx| this.discard(&r1, changes.clone(), window, cx))))
                    .child(al(("stage-all", ri), "add", t("git.stageAll")).on_click(cx.listener(move |this, _, window, cx| this.stage(&r2, p1.clone(), false, window, cx))))
                    .into_any_element()
            });
        let label = g.label.clone();
        let n = g.files.len();
        let k = key.clone();
        tree_row(("group", ix_of(ri, gi)), self.sel.as_deref() == Some(key.as_str()), depth, Some(shut))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sel = Some(k.clone());
                if !this.shut.remove(&k) {
                    this.shut.insert(k.clone());
                }
                this.rebuild(cx);
                cx.notify();
            }))
            .child(div().flex().flex_1().min_w_0().items_center().h_full().pr(u(4.0)).child(one_line(label).flex_1()).child(acts).child(div().ml(u(6.0)).child(count_badge(n))))
            .into_any_element()
    }

    fn file_row(&mut self, ri: usize, gi: usize, fi: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let rc = &self.view.repos[ri];
        let f = &rc.groups[gi].files[fi];
        let root = rc.repo.root.clone();
        let key = format!("f:{root}|{}|{}", f.change.path, u8::from(f.staged));
        let path = f.change.path.clone();
        let abs = format!("{}/{}", root, path);
        let staged = f.staged;
        let status = f.change.status.clone();
        let (r1, r2, r3, r4) = (root.clone(), root.clone(), root.clone(), root.clone());
        let (p1, p2, p3) = (path.clone(), path.clone(), path.clone());
        let change = f.change.clone();
        let open = al(("open", ri * 1000 + fi), "go-to-file", t("git.openFile")).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_file(abs.clone(), window, cx);
        }));
        let acts = div()
            .hidden()
            .group_hover("row", |s| s.flex())
            .items_center()
            .gap(u(2.0))
            .h_full()
            .child(open)
            .child(if staged {
                al(("unstage", fi), "remove", t("git.unstage"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.stage(&r1, vec![p1.clone()], true, window, cx)
                    }))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .gap(u(2.0))
                    .child(al(("discard", fi), "discard", t("git.discard")).on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.discard(&r2, vec![change.clone()], window, cx)
                    })))
                    .child(al(("stage", fi), "add", t("git.stage")).on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.stage(&r3, vec![p2.clone()], false, window, cx)
                    })))
                    .into_any_element()
            });
        let selected = self.sel.as_deref() == Some(key.as_str());
        let k = key.clone();
        let spec = Spec { root: r4, path: p3, staged, commit: String::new(), parent: None, status: status.clone() };
        let strike = f.strike;
        let dir = f.dir.clone();
        let (name, edited, tip) = (f.name.clone(), f.edited, f.tip.clone());
        tree_row(("file", ri * 100_000 + gi * 50_000 + fi), selected, depth, None)
            .tooltip(orbiterm_ui::tip(tip))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sel = Some(k.clone());
                this.open_diff(spec.clone(), cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h_full()
                    .pr(u(4.0))
                    .child(file_icon(&path))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .when(strike, |d| d.line_through())
                            .child(div().whitespace_nowrap().child(name))
                            .child(div().ml(u(6.0)).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(u(11.0)).opacity(0.7).child(dir)),
                    )
                    .child(acts)
                    .child(div().flex_none().ml(u(5.0)).mt(u(7.0)).text_size(u(11.0)).opacity(0.75).font_weight(FontWeight::SEMIBOLD).child(status))
                    .when(edited, |d| d.child(div().flex().flex_none().items_center().justify_center().w(u(16.0)).ml(u(5.0)).text_color(c("accent")).text_size(u(10.0)).child("\u{2726}"))),
            )
            .into_any_element()
    }

    // ---------- the panes ----------

    fn pane_header(&mut self, which: usize, name: String, extra: Vec<AnyElement>, actions: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let shut = self.pane_shut[which];
        div()
            .id(("pane-head", which))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(u(28.0))
            .mx(u(4.0))
            .px(u(4.0))
            .rounded(u(4.0))
            .overflow_hidden()
            .cursor_pointer()
            .text_color(c("txt"))
            .hover(|s| s.bg(look::hover()))
            .when(which == 1, |d| d.child(div().absolute().top_0().left_0().right_0().h(px(1.0)).bg(soft_line())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pane_shut[which] = !this.pane_shut[which];
                prefs::set(if which == 0 { "git.shut.changes" } else { "git.shut.graph" }, this.pane_shut[which]);
                cx.notify();
            }))
            .child(div().mx(u(2.0)).child(ci(if shut { "chevron-right" } else { "chevron-down" }, look::icon_color())))
            .child(div().flex_none().min_w(u(30.0)).mr(u(6.0)).overflow_hidden().text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(name))
            .children(extra)
            .child(div().flex().flex_1().items_center().justify_end().min_w_0().h_full().overflow_hidden().children(actions))
            .into_any_element()
    }

    fn changes_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.graph_root.clone().or_else(|| self.repos.first().map(|r| r.root.clone()));
        let scope = self.view.scoped.as_ref().and_then(|r| self.repos.iter().find(|x| &x.root == r)).map(|r| r.name.clone()).unwrap_or_default();
        let (f1, f2, f3) = (focused.clone(), focused.clone(), focused.clone());
        let actions = vec![
            al("commit-focused", "check", t("git.commit"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if let Some(r) = &f1 {
                        this.commit(r, CommitHow::Commit, window, cx);
                    }
                }))
                .into_any_element(),
            al("refresh-all", "refresh", t("git.refresh"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    repos::forget();
                    this.refresh(window, cx)
                }))
                .into_any_element(),
            al("changes-menu", "ellipsis", t("git.moreActions"))
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if let Some(r) = &f2 {
                        this.repo_menu(r, SourceControl::below(ev), window, cx);
                    }
                }))
                .into_any_element(),
        ];
        let _ = f3;
        let extra = vec![one_line(scope).ml(u(8.0)).text_size(u(11.0)).text_color(c("dim")).into_any_element()];
        let head = self.pane_header(0, t("git.changes"), extra, actions, cx);
        let body: AnyElement = if let Some(msg) = self.view.empty.clone().filter(|_| self.loaded) {
            div().px(u(16.0)).pb(u(14.0)).child(msg).into_any_element()
        } else if !self.loaded {
            div().into_any_element()
        } else {
            let this = cx.entity();
            list(self.changes.clone(), move |ix, window, cx| this.update(cx, |this, cx| this.render_changes_item(ix, window, cx))).size_full().into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .when(self.pane_shut[0], |d| d.flex_none())
            .when(!self.pane_shut[0], |d| d.flex_1())
            .child(head)
            .when(!self.pane_shut[0], |d| d.child(div().flex_1().min_h_0().px(u(4.0)).child(body)))
            .into_any_element()
    }

    fn graph_pane(&mut self, cx: &mut Context<Self>, avail: f32) -> AnyElement {
        let root = self.graph_root.clone();
        let multi = self.repos.len() > 1;
        let repo_name = root.as_ref().and_then(|r| self.repos.iter().find(|x| &x.root == r)).map(|r| r.name.clone()).unwrap_or_default();
        let w = self.side_w;
        let opt = |min: f32| w >= min;
        let mut extra: Vec<AnyElement> = vec![];
        let picker = |id: &'static str, icon: &str, label: String, text: String| {
            div()
                .id(id)
                .flex()
                .items_center()
                .flex_none()
                .p(u(2.0))
                .mr(u(4.0))
                .rounded(u(6.0))
                .cursor_pointer()
                .aria_label(label.clone())
                .tooltip(orbiterm_ui::tip(label))
                .hover(|s| s.bg(look::tool_hover()))
                .child(ci(icon, look::icon_color()))
                .child(div().ml(u(2.0)).max_w(u(96.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(u(12.0)).text_color(look::icon_color()).child(text))
        };
        let _ = &mut extra;
        let mut actions: Vec<AnyElement> = vec![];
        if multi {
            actions.push(
                picker("graph-repo", "repo", t("git.repository"), repo_name)
                    .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let w = cx.weak_entity();
                        let items: Vec<Item> = this
                            .repos
                            .iter()
                            .map(|r| {
                                let (root, w) = (r.root.clone(), w.clone());
                                Item::new(r.name.clone(), move |window, cx| {
                                    let _ = w.update(cx, |this, cx| {
                                        this.graph_root = Some(root.clone());
                                        this.load_graph(false, window, cx);
                                    });
                                })
                            })
                            .collect();
                        this.open_menu(items, SourceControl::below(ev), window, cx);
                    }))
                    .into_any_element(),
            );
        }
        actions.push(
            picker("graph-refs", "git-branch", t("git.historyRef"), t(if self.graph_all { "git.all" } else { "git.auto" }))
                .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let w = cx.weak_entity();
                    let pick = |label: String, all: bool, w: WeakEntity<Self>| {
                        Item::new(label, move |window, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.graph_all = all;
                                this.graph.sig.clear();
                                this.load_graph(false, window, cx);
                            });
                        })
                    };
                    let items = vec![pick(t("git.auto"), false, w.clone()), pick(t("git.menu.allBranches"), true, w)];
                    this.open_menu(items, SourceControl::below(ev), window, cx);
                }))
                .into_any_element(),
        );
        let net = |id: &'static str, icon: &str, what: &'static str, key: &str, cx: &mut Context<Self>| {
            al(id, icon, t(key))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if let Some(r) = this.graph_root.clone() {
                        this.network(&r, what, window, cx);
                    }
                }))
                .into_any_element()
        };
        if opt(240.0) {
            actions.push(
                al("graph-current", "target", t("git.goCurrent"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(i) = this.graph.rows.iter().position(|r| r.kind == RowKind::Head) {
                            this.sel = Some(format!("c:{}", this.graph.rows[i].item.id));
                            let at = this.lines.iter().position(|l| matches!(l, GLine::Commit(x) if *x == i)).unwrap_or(0);
                            this.graph_scroll.scroll_to_item(at, ScrollStrategy::Center);
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        if opt(270.0) {
            actions.push(net("graph-fetch", "git-fetch", "fetch", "git.fetch", cx));
        }
        if opt(300.0) {
            actions.push(net("graph-pull", "repo-pull", "pull", "git.pull", cx));
        }
        if opt(330.0) {
            actions.push(net("graph-push", "repo-push", "push", "git.push", cx));
        }
        actions.push(
            al("graph-refresh", "refresh", t("git.refresh"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.load_graph(false, window, cx);
                }))
                .into_any_element(),
        );
        actions.push(
            al("graph-menu", "ellipsis", t("git.moreActions"))
                .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let w = cx.weak_entity();
                    let go = |label: String, what: &'static str, w: WeakEntity<Self>| {
                        Item::new(label, move |window, cx| {
                            let _ = w.update(cx, |this, cx| {
                                if let Some(r) = this.graph_root.clone() {
                                    this.network(&r, what, window, cx);
                                }
                            });
                        })
                    };
                    let w2 = w.clone();
                    let items = vec![
                        go(t("git.fetch"), "fetch", w.clone()),
                        go(t("git.pull"), "pull", w.clone()),
                        go(t("git.push"), "push", w),
                        Item::Separator,
                        Item::new(t("git.refresh"), move |window, cx| {
                            let _ = w2.update(cx, |this, cx| this.load_graph(false, window, cx));
                        }),
                    ];
                    this.open_menu(items, SourceControl::below(ev), window, cx);
                }))
                .into_any_element(),
        );
        let head = self.pane_header(1, t("git.graph"), vec![], actions, cx);
        let shut = self.pane_shut[1];
        let body: AnyElement = if self.graph.rows.is_empty() {
            if root.is_none() && self.loaded { div().px(u(16.0)).child(t("git.noRepo")).into_any_element() } else { div().into_any_element() }
        } else {
            let n = self.lines.len();
            uniform_list("graph", n, cx.processor(|this, range: std::ops::Range<usize>, _window, cx| range.map(|i| this.graph_item(i, cx)).collect::<Vec<_>>()))
                .track_scroll(&self.graph_scroll)
                .size_full()
                .into_any_element()
        };
        let height = if self.graph_h > 0.0 { self.graph_h } else { avail * 0.4 };
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .when(shut, |d| d.flex_none())
            .when(!shut, |d| if self.pane_shut[0] { d.flex_1() } else { d.flex_none().h(px(height)) })
            .when(!shut && !self.pane_shut[0], |d| {
                d.child(
                    div()
                        .id("sash-h")
                        .absolute()
                        .top(px(-2.0))
                        .left_0()
                        .right_0()
                        .h(px(4.0))
                        .cursor_row_resize()
                        .hover(|s| s.bg(c("accent")))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.drag = Some(Drag::Graph);
                            cx.notify();
                        })),
                )
            })
            .child(head)
            .when(!shut, |d| d.child(div().flex_1().min_h_0().px(u(4.0)).child(body)))
            .into_any_element()
    }

    fn graph_item(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line_) = self.lines.get(i).copied() else { return div().into_any_element() };
        match line_ {
            GLine::Commit(ri) => {
                let row = &self.graph.rows[ri];
                let item = &row.item;
                let synthetic = matches!(row.kind, RowKind::Incoming | RowKind::Outgoing);
                let key = format!("c:{}", item.id);
                let selected = self.sel.as_deref() == Some(key.as_str());
                let cur = row.kind == RowKind::Head;
                let hash = item.id.clone();
                let tip = if synthetic {
                    item.subject.clone()
                } else {
                    format!("{}, {} ({})\n\n{}\n\n{}", item.author, history::ago_short(&item.date), item.date, item.subject, &item.id[..item.id.len().min(7)])
                };
                let w = graph::width(row);
                let draw = row.clone();
                let badges = history::badges(&item.references);
                let k = key.clone();
                let gcol = canvas(|_, _, _| (), move |b, _, window, _| graph::paint_row(window, b, &draw)).w(u(w)).h(u(ROW)).flex_none();
                div()
                    .id(("c", i))
                    .flex()
                    .items_center()
                    .h(u(ROW))
                    .w_full()
                    .rounded(u(4.0))
                    .cursor_pointer()
                    .tooltip(orbiterm_ui::tip(tip))
                    .when(selected, |d| d.bg(look::selected()))
                    .hover(|s| s.bg(if selected { look::selected() } else { look::hover() }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sel = Some(k.clone());
                        if !synthetic {
                            this.toggle_commit(hash.clone(), window, cx);
                        }
                        cx.notify();
                    }))
                    .child(gcol)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .when(cur, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(div().whitespace_nowrap().child(item.subject.clone()))
                            .child(div().ml(u(6.0)).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(u(11.0)).opacity(0.7).child(item.author.clone())),
                    )
                    .child(div().flex().flex_none().gap(u(4.0)).ml(u(4.0)).pr(u(4.0)).children(badges.into_iter().map(|b| {
                        let color = look::lane(b.color);
                        div()
                            .flex()
                            .items_center()
                            .rounded(u(10.0))
                            .bg(color)
                            .text_color(c("ink"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(u(12.0))
                            .when(b.count > 1, |d| d.child(div().pl(u(4.0)).child(b.count.to_string())))
                            .child(div().p(u(2.0)).child(ci_for(b.icon, c("ink"))))
                            .when_some(b.name.clone(), |d, n| d.child(div().max_w(u(100.0)).pr(u(4.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(n)))
                    })))
                    .into_any_element()
            }
            GLine::File(ri, fi) => {
                let row = &self.graph.rows[ri];
                let hash = row.item.id.clone();
                let Some(Some(files)) = self.opened.get(&hash) else { return div().into_any_element() };
                let f = &files[fi];
                let key = format!("h:{hash}|{}", f.path);
                let selected = self.sel.as_deref() == Some(key.as_str());
                let lanes = row.output.clone();
                let own = Some(row.lane());
                let gw = graph::width(row);
                let spec = Spec {
                    root: self.graph.root.clone().unwrap_or_default(),
                    path: f.path.clone(),
                    staged: false,
                    commit: hash.clone(),
                    parent: row.item.parent_ids.first().cloned(),
                    status: f.status.clone(),
                };
                let (name, dir) = (actions::basename(&f.path), actions::dirname(&f.path));
                let status = f.status.clone();
                let k = key.clone();
                let lane_w = graph::W_LANES * (lanes.len() as f32 + 1.0);
                let _ = gw;
                div()
                    .id(("h", i))
                    .relative()
                    .flex()
                    .items_center()
                    .h(u(ROW))
                    .w_full()
                    .rounded(u(4.0))
                    .cursor_pointer()
                    .tooltip(orbiterm_ui::tip(f.path.clone()))
                    .when(selected, |d| d.bg(look::selected()))
                    .hover(|s| s.bg(if selected { look::selected() } else { look::hover() }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sel = Some(k.clone());
                        this.open_diff(spec.clone(), cx);
                    }))
                    .child(div().absolute().top_0().left_0().w(u(lane_w)).h(u(ROW)).child(canvas(|_, _, _| (), move |b, _, window, _| graph::paint_lanes(window, b, &lanes, own)).size_full()))
                    .child(div().flex_none().w(u(lane_w)))
                    .child(file_icon(&f.path))
                    .child(div().flex().flex_1().min_w_0().overflow_hidden().child(div().whitespace_nowrap().child(name)).child(div().ml(u(6.0)).text_size(u(11.0)).opacity(0.7).whitespace_nowrap().child(dir)))
                    .child(div().flex_none().mx(u(5.0)).text_size(u(11.0)).opacity(0.75).font_weight(FontWeight::SEMIBOLD).child(status))
                    .into_any_element()
            }
            GLine::More => {
                let lane_w = self.graph.rows.last().map_or(graph::W_LANES * 2.0, |r| graph::W_LANES * (r.output.len() as f32 + 1.0));
                let lanes = self.graph.rows.last().map(|r| r.output.clone()).unwrap_or_default();
                div()
                    .id("more")
                    .relative()
                    .flex()
                    .items_center()
                    .h(u(ROW))
                    .w_full()
                    .rounded(u(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(look::hover()))
                    .on_click(cx.listener(|this, _, window, cx| this.load_graph(true, window, cx)))
                    .child(div().absolute().top_0().left_0().w(u(lane_w)).h(u(ROW)).child(canvas(|_, _, _| (), move |b, _, window, _| graph::paint_lanes(window, b, &lanes, None)).size_full()))
                    .child(div().flex_none().w(u(lane_w)))
                    .child(div().child(t("git.loadMore")))
                    .into_any_element()
            }
        }
    }
}

fn ix_of(ri: usize, gi: usize) -> usize {
    ri * 4 + gi
}

fn ci_for(icon: history::RefIcon, color: Hsla) -> Div {
    use history::RefIcon::*;
    crate::codicon::ci_sized(
        match icon {
            Tag => "tag",
            Branch => "git-branch",
            Remote => "cloud",
            Target => "target",
        },
        12.0,
        color,
    )
}

impl Render for SourceControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.loading && (!self.loaded || (self.stale && self.shown(window, cx))) {
            self.refresh(window, cx);
        }
        let avail = f32::from(window.viewport_size().height);
        let side = div()
            .id("git-side")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.side_w))
            .h_full()
            .bg(look::side())
            .child(div().flex().items_center().h(u(35.0)).px(u(20.0)).text_size(u(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(c("txt2")).child(t("git.title").to_uppercase()))
            .child(self.changes_pane(cx))
            .child(self.graph_pane(cx, avail));
        let sash = div()
            .id("sash-v")
            .flex_none()
            .w(px(4.0))
            .h_full()
            .cursor_col_resize()
            .hover(|s| s.bg(c("accent")))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.drag = Some(Drag::Side);
                cx.notify();
            }));
        let card_body: AnyElement = match &self.diff {
            Some((spec, pane, _)) => {
                let title = spec.title();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(u(29.0))
                            .px(u(12.0))
                            .gap(u(8.0))
                            .border_b_1()
                            .border_color(hair())
                            .child(file_icon(&spec.path))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().italic().child(title))
                            .child(al("diff-close", "close", t("git.closeTab")).on_click(cx.listener(|this, _, _, cx| this.close_diff(cx)))),
                    )
                    .child(div().flex_1().min_h_0().child(pane.clone()))
                    .into_any_element()
            }
            None => {
                let how = if cfg!(windows) { "git.wm.openHowWin" } else { "git.wm.openHowMac" };
                let line = |a: String, b: String| div().flex().justify_between().gap(u(24.0)).child(div().text_color(c("txt2")).child(a)).child(div().text_color(c("dim")).child(b));
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().flex().flex_col().gap(u(10.0)).text_size(u(13.0)).child(line(t("git.wm.newFile"), format!("{MOD}N"))).child(line(t("git.wm.openFile"), t(how))))
                    .into_any_element()
            }
        };
        let status = {
            let f = self.diff.as_ref().map(|(_, p, _)| p.read(cx).facts());
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(u(22.0))
                .px(u(10.0))
                .gap(u(14.0))
                .bg(c("accent"))
                .text_color(c("ink"))
                .text_size(u(12.0))
                .child(div().flex_1().child(self.graph_root.as_ref().and_then(|g| self.repos.iter().find(|r| &r.root == g)).map(|r| r.branch.clone()).unwrap_or_default()))
                .when_some(f.filter(|f| f.ready), |d, f| {
                    d.child(f.blame.map(|b| b.line).unwrap_or_default())
                        .child(tp("git.sb.lnCol", &[("line", &f.line.to_string()), ("col", &f.col.to_string())]))
                        .child(f.indent)
                        .child(f.eol)
                        .child(f.language)
                })
        };
        if self.drag.is_some() {
            // handled by on_mouse_move below
        }
        div()
            .id("scm")
            .track_focus(&self.focus)
            .key_context("SourceControl")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(u(13.0))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| match this.drag {
                Some(Drag::Side) => {
                    this.side_w = f32::from(ev.position.x).clamp(170.0, 700.0);
                    cx.notify();
                }
                Some(Drag::Graph) => {
                    let h = f32::from(window.viewport_size().height) - f32::from(ev.position.y);
                    this.graph_h = h.clamp(80.0, 800.0);
                    cx.notify();
                }
                None => {}
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if let Some(d) = this.drag.take() {
                    match d {
                        Drag::Side => prefs::set("git.sideWidth", this.side_w as f64),
                        Drag::Graph => prefs::set("git.graphHeight", this.graph_h as f64),
                    }
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(side)
                    .child(sash)
                    .child(div().flex_1().min_w_0().h_full().p(u(8.0)).child(card().size_full().child(card_body))),
            )
            .child(status)
            .when_some(self.menu.as_ref().map(|(m, _)| m.clone()), |d, m| d.child(deferred(m)))
    }
}

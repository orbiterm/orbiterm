//! Which repositories are shown, watching them, refreshing and building the lists and the graph.
use super::*;

impl SourceControl {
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
    pub(super) fn refresh_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn apply(&mut self, l: Listing, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn file_repo(&self, cx: &App) -> Option<String> {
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
    pub(super) fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = if self.all_repos { None } else { self.file_repo(cx) };
        if repo != self.view.scoped {
            self.rebuild(cx);
            if let Some(r) = repo {
                self.use_repo(&r, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn graph_sig(&self) -> String {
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

    pub(super) fn rebuild_lines(&mut self) {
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
}

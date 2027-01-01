//! Staging, committing, discarding and the network buttons.
use super::*;

impl SourceControl {
    pub(super) fn toggle_commit(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Runs a git change on a thread, then looks again; `graph`: the history may have moved too.
    pub(super) fn run(&mut self, graph: bool, window: &mut Window, cx: &mut Context<Self>, job: Job) {
        let reach = Reach::of(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job(&reach.sources()) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.done(result, graph, window, cx));
        })
        .detach();
    }

    pub(super) fn done(&mut self, result: Result<(), String>, graph: bool, window: &mut Window, cx: &mut Context<Self>) {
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
                let (title, detail) = split_message(&text);
                ask::system(Look::Warning).sheet().ask(title, detail, all, window, cx, move |answer, window, cx| {
                    let Some(i) = answer.filter(|a| *a > 0).map(|a| (n - a) as i32) else { return };
                    if let Some(all) = actions::commit_answer(i) {
                        let _ = this.update(cx, |this, cx| this.do_commit(repo, message, all, how, window, cx));
                    }
                });
            }
        }
    }

    pub(super) fn do_commit(&mut self, repo: Repo, message: String, all: bool, how: CommitHow, window: &mut Window, cx: &mut Context<Self>) {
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
        let (message, rest) = split_message(&prompt.text);
        let detail = [rest, prompt.detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        ask::system(Look::Warning).sheet().ask(message, detail, buttons, window, cx, move |answer, window, cx| {
            let Some(paths) = answer.filter(|a| *a > 0).and_then(|a| choices.get(n - a).cloned()) else { return };
            let _ = this.update(cx, |this, cx| this.run(false, window, cx, Box::new(move |src| actions::discard(src, &root, &paths))));
        });
    }
}

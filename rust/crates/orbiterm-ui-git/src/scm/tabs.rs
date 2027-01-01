//! The editor tabs: opening a diff or a file, picking and closing.
use super::*;

impl SourceControl {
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
    pub(super) fn sig_of_diff(&self, cx: &App) -> String {
        let Some((pane, _)) = &self.diff else { return String::new() };
        let s = pane.read(cx).spec();
        let file = self.repos.iter().find(|r| r.root == s.root).and_then(|r| r.files.iter().find(|f| f.path == s.path && f.staged == s.staged));
        file.map_or("gone".into(), |f| format!("{:?}/{:?}/{}", f.add, f.del, f.status))
    }

    /// The open diff reads itself again when its file's numbers moved.
    pub(super) fn refresh_diff(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn files_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.shown(window, cx);
        self.files.update(cx, |f, cx| f.set_shown(on, window, cx));
    }
}

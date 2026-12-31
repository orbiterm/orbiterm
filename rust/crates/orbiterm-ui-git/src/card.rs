//! The page's editor card (git.js): the strip with the diff's tab and the files', the toolbar of the one in front, its path,
//! and the view; and the status bar under the page.

use orbiterm_ui::codicon::{ci, ci_sized};
use crate::fileview::FileView;
use crate::look::{self, cpx, u};
use crate::own;
use crate::parts::{Act, al, al_toggle, bare, file_icon, frame, hot};
use crate::scm::{MOD, SourceControl, Tab};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::diff::DiffToggles;
use orbiterm_git::editor::{Act as FileAct, Action, Mode, Row};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::Item;
use orbiterm_ui::{c, line, one_line, tip};

const WIN: bool = cfg!(windows);

impl SourceControl {
    pub(crate) fn card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let front = self.front(cx);
        let card = frame(front.is_some()).flex_1().flex_col().when(!hand::own(), |d| d.overflow_hidden().bg(look::code_bg()));
        let card = match front {
            None => card.child(watermark()),
            Some(tab) => {
                let view = match tab {
                    Tab::Diff => self.diff.as_ref().map(|(pane, _)| pane.clone().into_any_element()),
                    Tab::File(id) => {
                        let view = self.files.read(cx).view(id);
                        if view.is_none() {
                            // A new file kept from the last time, first in front now: its text is made.
                            let files = self.files.clone();
                            window.defer(cx, move |window, cx| files.update(cx, |f, cx| f.show(id, window, cx)));
                        }
                        view.map(|v| v.into_any_element())
                    }
                };
                card.child(self.strip(tab, cx)).child(self.crumbs(tab, cx)).child(div().relative().flex_1().min_h_0().children(view))
            }
        };
        card.children(orbiterm_ui::shape::brackets())
    }

    // ---------- the tabs ----------

    fn strip(&self, front: Tab, cx: &mut Context<Self>) -> Div {
        let mut tabs: Vec<AnyElement> = vec![];
        if let Some((pane, _)) = &self.diff {
            let spec = pane.read(cx).spec().clone();
            let color = look::letter(spec.staged, &spec.status);
            let repo = self.repos.iter().find(|r| r.root == spec.root).map_or(spec.root.clone(), |r| r.path.clone());
            let color = if hand::own() && front == Tab::Diff { own::tab_ink() } else { color };
            let label = one_line(spec.title()).text_color(color).when(!hand::own(), |d| d.italic());
            let letter = div().ml(u(6.0)).text_size(rems(0.9)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(spec.status.clone());
            tabs.push(self.tab(Tab::Diff, front, format!("{repo}/{}", spec.path), &spec.path, false, cx).child(label).child(letter).child(self.closer(Tab::Diff, front, false, cx)).into_any_element());
        }
        for Row { id, name, tip, twin, dirty, gone, .. } in self.files.read(cx).editor.list() {
            let tab = Tab::File(id);
            let label = one_line(name.clone()).when(gone, |d| d.line_through());
            let twin = (!twin.is_empty()).then(|| one_line(twin).ml(u(6.0)).text_size(rems(0.9)).text_color(c("dim")));
            tabs.push(self.tab(tab, front, tip, &name, dirty, cx).child(label).children(twin).child(self.closer(tab, front, dirty, cx)).into_any_element());
        }
        let row = div().id("tabs").flex().flex_shrink_1().h_full().min_w_0().overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::NONE).track_scroll(&self.tabs_scroll);
        if hand::own() {
            let row = row.h(u(if hand::characters() { 24.0 } else { 28.0 })).gap(cpx(1.0)).children(tabs);
            return own::top_row(row, self.toolbar(front, cx)).overflow_hidden();
        }
        div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(u(32.0))
            .pl(u(2.0))
            .bg(look::side())
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.0)).bg(line()))
            .child(row.items_end().children(tabs))
            .child(self.toolbar(front, cx))
    }

    fn tab(&self, tab: Tab, front: Tab, about: String, path: &str, dirty: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = tab == front;
        let id = if let Tab::File(id) = tab { id } else { 0 };
        let place = div().id(("tab", id)).group("tab").relative().flex().flex_none().items_center().pl(u(8.0)).cursor_pointer();
        let place = if hand::own() {
            own::tab(place, on)
        } else {
            place
                .h(u(30.0))
                .border_1()
                .border_b_0()
                .when(on, |d| d.border_color(line()).bg(look::code_bg()).child(div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).h(px(2.0)).bg(c("accent"))))
                .when(!on, |d| d.border_color(transparent_black()).text_color(c("dim")).hover(|s| s.bg(look::hover())))
        };
        place
            .aria_label(if dirty { format!("{about} *") } else { about.clone() })
            .tooltip(tip(about))
            .when(!hand::own(), |d| d.child(file_icon(path)))
            .act(cx, move |this, _, window, cx| this.pick(tab, window, cx))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(tab, window, cx)))
    }

    /// The tab's cross; a dot while the file has unsaved changes, a cross again under the mouse.
    fn closer(&self, tab: Tab, front: Tab, dirty: bool, cx: &mut Context<Self>) -> Div {
        let id = if let Tab::File(id) = tab { id } else { 0 };
        let shown = tab == front || dirty;
        let icon = || div().relative().size(u(16.0)).flex().items_center().justify_center();
        let on = tab == front && hand::blocks();
        let ink = if on { c("ink") } else if hand::own() { c("dim") } else { look::code_fg() };
        let (dot, dot_ink) = if hand::own() { (8.0, if on { ink } else { c("warn") }) } else { (12.0, look::code_fg()) };
        let over = if hand::own() && !on { c("red") } else if on { ink } else { look::icon_hi() };
        let mark = if dirty {
            icon()
                .child(ci_sized("circle-filled", dot, dot_ink).group_hover("al", |s| s.opacity(0.0)))
                .child(div().absolute().inset_0().opacity(0.0).group_hover("al", |s| s.opacity(1.0)).child(ci("close", over)))
        } else {
            icon().child(ci("close", ink).group_hover("al", move |s| s.text_color(over)))
        };
        div().flex().flex_none().items_center().justify_center().w(u(hand::either(28.0, 26.0))).when(!shown, |d| d.opacity(0.0).group_hover("tab", |s| s.opacity(1.0))).child(
            bare(("close", id), tp("git.closeTab", &[("mod", MOD)])).child(mark).act(cx, move |this, _, window, cx| this.close_tab(tab, window, cx)),
        )
    }

    // ---------- the toolbar ----------

    fn toggles(&self, cx: &App) -> DiffToggles {
        self.diff.as_ref().map_or_else(DiffToggles::load, |(p, _)| p.read(cx).toggles())
    }

    fn set_toggles(&mut self, f: impl FnOnce(&mut DiffToggles), cx: &mut Context<Self>) {
        if let Some((pane, _)) = &self.diff {
            pane.clone().update(cx, |p, cx| {
                let mut toggles = p.toggles();
                f(&mut toggles);
                p.set_toggles(toggles, cx);
            });
        }
    }

    fn open_diffs_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pane, _)) = &self.diff else { return };
        let (abs, root) = (pane.read(cx).facts().abs, pane.read(cx).spec().root.clone());
        if !abs.is_empty() {
            self.open_file(abs, &root, window, cx);
        }
    }

    fn step(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((pane, _)) = &self.diff {
            pane.clone().update(cx, |p, cx| p.reveal(by, window, cx));
        }
    }

    fn toolbar(&self, front: Tab, cx: &mut Context<Self>) -> Div {
        let bar = div().flex().flex_none().items_center().h_full().gap(u(4.0));
        let bar = if hand::characters() { bar } else { bar.ml_auto().pl(u(4.0)).pr(u(12.0)) };
        let Tab::File(id) = front else {
            let st = self.toggles(cx);
            return bar
                .child(al("open-file", "go-to-file", t("git.openFile")).act(cx, |this, _, window, cx| this.open_diffs_file(window, cx)))
                .child(al("prev-change", "arrow-up", t("git.prevChange")).act(cx, |this, _, window, cx| this.step(-1, window, cx)))
                .child(al("next-change", "arrow-down", t("git.nextChange")).act(cx, |this, _, window, cx| this.step(1, window, cx)))
                .child(al_toggle("whitespace", "whitespace", t("git.showWhitespace"), !st.ignore_trim).act(cx, |this, _, _, cx| this.set_toggles(|t| t.ignore_trim = !t.ignore_trim, cx)))
                .child(al_toggle("collapse", "map", t("git.collapseUnchanged"), st.collapse).act(cx, |this, _, _, cx| this.set_toggles(|t| t.collapse = !t.collapse, cx)))
                .child(al_toggle("inline", if st.inline { "diff-single" } else { "split-horizontal" }, t("git.toggleInline"), st.inline).act(cx, |this, _, _, cx| this.set_toggles(|t| t.inline = !t.inline, cx)))
                .child(al("editor-menu", "ellipsis", t("git.moreActions")).act_menu(cx, Self::diff_menu));
        };
        let editor = &self.files.read(cx).editor;
        let mode = editor.tab(id).map_or(Mode::Code, |t| t.mode);
        let preview = mode == Mode::Preview;
        bar.children(editor.actions(id).into_iter().enumerate().map(|(i, Action { act, title })| {
            let icon = match act {
                FileAct::Mode => if preview { "edit" } else { "open-preview" },
                FileAct::SaveAs => "save",
                FileAct::External => "go-to-file",
                FileAct::Reveal => "folder-opened",
            };
            let button = match act {
                FileAct::Mode if hand::own() => bare(("fact", i), title)
                    .h(u(22.0))
                    .gap(u(2.0))
                    .pl(u(6.0))
                    .pr(u(8.0))
                    .py_0()
                    .text_size(u(11.0))
                    .text_color(c("accent"))
                    .as_key()
                    .child(ci(icon, c("accent")))
                    .child(t(if preview { "common.edit" } else { "editor.preview" })),
                // The original's is as tall as this too: over the bar's edges.
                FileAct::Mode => bare(("fact", i), title)
                    .h(u(34.0))
                    .gap(u(2.0))
                    .py(u(2.0))
                    .text_size(u(11.0))
                    .pl(u(5.0))
                    .pr(u(7.0))
                    .rounded(u(5.0))
                    .border_1()
                    .border_color(line())
                    .child(hot(ci(icon, look::icon_color())))
                    .child(t(if preview { "common.edit" } else { "editor.preview" })),
                _ => al(("fact", i), icon, title),
            };
            button.act(cx, move |this, _, window, cx| this.file_act(id, act, window, cx))
        }))
    }

    fn file_act(&mut self, id: u64, act: FileAct, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.files.read(cx).editor.tab(id).and_then(|t| t.path.clone());
        match act {
            FileAct::Mode => self.on_file(id, window, cx, |v, window, cx| v.toggle_mode(window, cx)),
            FileAct::SaveAs => self.files.update(cx, |f, cx| f.save_key(id, window, cx)),
            FileAct::External => self.files.update(cx, |f, cx| f.open_outside(id, window, cx)),
            FileAct::Reveal => {
                if let Some(p) = path {
                    cx.reveal_path(std::path::Path::new(&p));
                }
            }
        }
    }

    fn on_file(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut FileView, &mut Window, &mut Context<FileView>)) {
        if let Some(view) = self.files.read(cx).view(id) {
            view.update(cx, |v, cx| f(v, window, cx));
        }
    }

    fn diff_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.toggles(cx);
        let items = vec![
            Self::item(cx, t(if st.inline { "git.menu.sideBySide" } else { "git.menu.inline" }), |this, _, cx| this.set_toggles(|t| t.inline = !t.inline, cx)),
            Self::item(cx, t(if st.collapse { "git.menu.showUnchanged" } else { "git.collapseUnchanged" }), |this, _, cx| this.set_toggles(|t| t.collapse = !t.collapse, cx)),
            Self::item(cx, t(if st.ignore_trim { "git.showWhitespace" } else { "git.menu.ignoreWhitespace" }), |this, _, cx| this.set_toggles(|t| t.ignore_trim = !t.ignore_trim, cx)),
            Item::Separator,
            Self::item(cx, t("git.openFile"), |this, window, cx| this.open_diffs_file(window, cx)),
        ];
        self.open_menu(items, at, window, cx);
    }

    // ---------- the path ----------

    fn crumbs(&self, front: Tab, cx: &App) -> Div {
        let (mut parts, path) = match front {
            Tab::Diff => {
                let path = self.diff.as_ref().map(|(p, _)| p.read(cx).spec().path.clone()).unwrap_or_default();
                (path.split('/').map(String::from).collect::<Vec<_>>(), path)
            }
            Tab::File(id) => {
                let parts = self.files.read(cx).editor.crumbs(id);
                let last = parts.last().cloned().unwrap_or_default();
                (parts, last)
            }
        };
        let file = parts.len().saturating_sub(1);
        if front == Tab::Diff {
            parts.push("\u{2026}".into());
        }
        let own = hand::own();
        let color = if own { c("txt2") } else { look::code_fg().opacity(0.6) };
        let last = parts.len().saturating_sub(1);
        let mut row = div().flex().flex_none().items_center().h(u(22.0)).pl(u(14.0)).overflow_hidden().whitespace_nowrap().text_color(color);
        for (i, part) in parts.into_iter().enumerate() {
            row = if own {
                row.when(i > 0, |d| d.child(own::chevron())).child(div().when(i < last, |d| d.text_color(c("sky"))).child(part))
            } else {
                row.when(i > 0, |d| d.child(ci("chevron-right", color))).when(i == file, |d| d.child(file_icon(&path))).child(part)
            };
        }
        row
    }

    // ---------- the status bar ----------

    pub(crate) fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let front = self.front(cx);
        let file = match front {
            Some(Tab::File(id)) => self.files.read(cx).view(id).map(|v| (id, v.read(cx).facts(cx), self.files.read(cx).editor.encoding(id))),
            _ => None,
        };
        let mut left = self.sync_items(cx);
        left.push(self.problems_item(file.as_ref().map(|(id, f, _)| (*id, f.errors, f.warnings)), cx));
        let mut right = match file {
            Some((id, f, encoding)) => self.file_items(id, f, encoding, cx),
            None if front == Some(Tab::Diff) => self.diff.as_ref().map(|(p, _)| p.read(cx).facts()).filter(|f| f.ready).map(diff_items).unwrap_or_default(),
            None => vec![],
        };
        right.push(item("bell", t("git.sb.noNotifications")).child(small("bell")));
        if hand::own() {
            (left, right) = (own::parted(left), own::parted(right));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(u(24.0))
            .px(u(4.0))
            .overflow_hidden()
            .border_1()
            .border_color(orbiterm_ui::hair())
            .bg(look::side())
            .text_color(c("dim"))
            .text_size(u(12.0))
            .line_height(look::line_of(12.0))
            .child(div().flex().items_center().h_full().min_w_0().overflow_hidden().children(left))
            .child(div().flex().flex_none().items_center().h_full().children(right))
    }

    /// The repository of what is open: its branch, and what there is to pull and push.
    fn sync_items(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let root = self.diff.as_ref().map(|(p, _)| p.read(cx).spec().root.clone()).or_else(|| self.graph_root.clone());
        let mut left: Vec<Stateful<Div>> = vec![item("remote", t("git.sb.remote")).child(small("remote"))];
        if let Some(r) = root.and_then(|root| self.repos.iter().find(|r| r.root == root)) {
            let marks = [(r.files.iter().any(|f| !f.staged), "*"), (r.files.iter().any(|f| f.staged), "+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>();
            left.push(item("branch", tp("git.sb.branchTip", &[("name", &r.name), ("branch", &r.branch)])).child(small("git-branch")).child(format!("{}{marks}", r.branch)));
            let root = r.root.clone();
            let (id, icon, about, what) = if r.ahead.is_none() { ("publish", "cloud-upload", "git.publishBranch", "publish") } else { ("sync", "sync", "git.syncChanges", "sync") };
            let (ahead, behind) = (r.ahead.unwrap_or(0), r.behind.unwrap_or(0));
            left.push(item(id, t(about)).child(small(icon)).when(ahead + behind > 0, |d| d.child(format!("{behind}\u{2193} {ahead}\u{2191}"))).act(cx, move |this, _, window, cx| this.network(&root, what, window, cx)));
        }
        left
    }

    /// How many errors and warnings the file in front has; a click goes to the next.
    fn problems_item(&self, file: Option<(u64, usize, usize)>, cx: &mut Context<Self>) -> Stateful<Div> {
        let (errors, warnings) = file.map_or((0, 0), |(_, e, w)| (e, w));
        let problems = item("problems", t(if errors + warnings > 0 { "git.sb.nextProblem" } else { "git.sb.noProblems" })).child(small("error")).child(errors.to_string()).child(small("warning")).child(warnings.to_string());
        match file {
            Some((id, ..)) if errors + warnings > 0 => problems.act(cx, move |this, _, window, cx| this.on_file(id, window, cx, |v, window, cx| v.next_problem(false, window, cx))),
            _ => problems,
        }
    }

    fn file_items(&self, id: u64, f: crate::fileview::Facts, encoding: Option<(&'static str, &'static str)>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let mut right = vec![];
        if f.preview {
            right.push(item("preview", t("git.sb.previewTip")).child(small("open-preview")).child(t("git.sb.preview")));
        } else {
            let sel = if f.selected > 0 { format!(" ({})", tp("git.sb.selected", &[("n", &f.selected.to_string())])) } else { String::new() };
            right.push(item("goto", t("git.sb.goto")).child(format!("{}{sel}", cursor_at(f.line, f.col))).act(cx, move |this, _, window, cx| this.on_file(id, window, cx, |v, window, cx| v.open_goto(window, cx))));
            right.push(item("indent", t("git.sb.indent")).child(f.indent));
        }
        if let Some((encoding, eol)) = encoding {
            right.push(item("encoding", t("git.sb.encoding")).child(encoding));
            right.push(item("eol", t("git.sb.eol")).child(eol));
        }
        right.push(language(f.language));
        right
    }
}

fn item(id: &'static str, about: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(u(4.0))
        .h_full()
        .px(u(5.0))
        .rounded(u(4.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(look::tool_hover()).text_color(look::icon_hi()))
        .when(!about.is_empty(), |d| d.aria_label(about.clone()).tooltip(tip(about)))
}

/// A picture in the bar's own colour, so it lights up with the text beside it.
fn small(name: &str) -> Div {
    let size = hand::either(14.0, 16.0);
    let mut d = ci(name, c("dim")).size(u(size)).text_size(u(size));
    d.style().text.color = None;
    d
}

fn cursor_at(line: u32, col: u32) -> String {
    tp("git.sb.lnCol", &[("line", &line.to_string()), ("col", &col.to_string())])
}

fn language(name: String) -> Stateful<Div> {
    item("language", t("git.sb.language")).child("{ }").child(name)
}

fn diff_items(f: crate::diffpane::Facts) -> Vec<Stateful<Div>> {
    let mut right = vec![];
    if let Some(b) = &f.blame {
        let about = if b.uncommitted { t("git.sb.uncommitted") } else { format!("{}, {}\n{}\n{}", b.author, b.when, b.summary, b.hash.get(..7).unwrap_or(&b.hash)) };
        right.push(item("blame", about).child(small("git-commit")).child(format!("{}, {}", b.who, b.when)));
    }
    right.push(item("lncol", t("git.sb.goto")).child(cursor_at(f.line, f.col)));
    right.push(item("indent", t("git.sb.indent")).child(f.indent));
    right.push(item("encoding", t("git.sb.encoding")).child("UTF-8"));
    right.push(item("eol", t("git.sb.eol")).child(f.eol));
    right.push(language(f.language));
    right
}

/// What the card says while nothing is open.
fn watermark() -> Div {
    let row = |label: &str| div().flex().gap(u(14.0)).child(div().w(u(110.0)).flex().justify_end().child(t(label)));
    let key = format!("{MOD}N");
    let kbd = if hand::own() { own::cap(key) } else { div().px(u(6.0)).rounded(u(4.0)).border_1().border_color(orbiterm_ui::hair()).text_size(u(12.0)).line_height(u(18.0)).child(key) };
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(u(12.0))
        .text_color(c("dim"))
        .child(row("git.wm.newFile").child(kbd))
        .child(row("git.wm.openFile").child(t(if WIN { "git.wm.openHowWin" } else { "git.wm.openHowMac" })))
}

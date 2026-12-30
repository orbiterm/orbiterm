//! The page's side bar (git.js): Changes with every repo's message box, button and files, and the history graph under it.

use orbiterm_ui::codicon::{ci, ci_sized};
use crate::graph;
use crate::look::{self, cpx, u};
use crate::parts::{Act, al, bare, count_badge, file_icon, frame, hot};
use crate::scm::{CRow, Drag, GLine, MOD, SourceControl};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Enter, Textarea};
use orbiterm_base::{t, tp};
use orbiterm_git::actions::{self, ActionButton, CommitHow, GroupKind};
use orbiterm_git::history::{self, RefIcon, RowKind};
use orbiterm_git::repos::Change;
use orbiterm_ui::fmt;
use orbiterm_ui::menu::Item;
use orbiterm_ui::{c, ca, hair, one_line, tip};
use std::time::Duration;

pub const ROW: f32 = 22.0;

/// How far in a row of this depth begins.
fn indent(depth: usize) -> f32 {
    8.0 * depth.max(1) as f32
}

/// A row of a list: its twistie (shut or open), then what it holds.
fn tree_row(id: impl Into<ElementId>, selected: bool, focused: bool, depth: usize) -> Stateful<Div> {
    div()
        .id(id)
        .group("row")
        .relative()
        .flex()
        .items_center()
        .h(u(ROW))
        .w_full()
        .pl(u(indent(depth)))
        .line_height(u(ROW))
        .rounded(u(4.0))
        // An outline: it takes no room.
        .when(selected && focused, |d| d.child(div().absolute().inset_0().rounded(u(4.0)).border_1().border_color(c("accent"))))
        .cursor_pointer()
        .when(selected, |d| d.bg(look::selected()))
        .hover(|s| s.bg(if selected { look::selected() } else { look::hover() }))
}

fn twistie(shut: bool) -> Stateful<Div> {
    // The shut one is main's open one turned on its side, which stands a pixel further left than the font's own.
    div().id("twistie").relative().left(u(if shut { 2.0 } else { 3.0 })).flex().flex_none().items_center().justify_center().w(u(16.0)).mr(u(6.0)).h_full().child(ci(if shut { "chevron-right" } else { "chevron-down" }, look::icon_color()))
}

/// The buttons a row shows under the mouse, or while it is selected.
fn acts(buttons: Vec<Stateful<Div>>) -> Div {
    div().flex().flex_none().items_center().gap(u(2.0)).h_full().children(buttons)
}

fn letter(status: &str) -> Div {
    div().flex_none().ml(u(5.0)).mr(u(4.0)).text_size(u(11.7)).opacity(0.75).font_weight(FontWeight::SEMIBOLD).child(status.to_string())
}

/// A file's name with its folder after it, cut at the end.
fn name_and(name: String, after: String, strike: bool, selected: bool) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .when(strike, |d| d.line_through())
        .child(one_line(name).flex_shrink_0().max_w_full())
        .child(After { text: after.into(), strike, selected })
}

/// The smaller words behind a name, on the name's baseline.
#[derive(IntoElement)]
struct After {
    text: SharedString,
    strike: bool,
    selected: bool,
}

/// How much further down the smaller words' line has to stand for one baseline.
fn lower(window: &Window) -> Pixels {
    let (high, scale) = (u(ROW).to_pixels(window.rem_size()), window.scale_factor());
    let run = window.text_style().to_run(1);
    let foot = |size: f32| window.text_system().shape_line("x".into(), u(size).to_pixels(window.rem_size()), std::slice::from_ref(&run), None).baseline(high, scale);
    foot(13.0) - foot(11.7)
}

impl RenderOnce for After {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        // Half of its own letter before it. A line always keeps its first letter: here that is one nobody sees, for the "…" to
        // stand alone where there is room for no more.
        let words = one_line(format!("\u{200b}{}", self.text)).relative().top(lower(window)).ml(u(5.85)).min_w_0().text_size(u(11.7));
        match (self.selected, self.strike) {
            (true, _) => words,
            (_, false) => words.opacity(0.7),
            // Solid: where the line crosses the letters both would shine through.
            _ => words.text_color(c("bg").blend(look::side()).blend(window.text_style().color.opacity(0.7))),
        }
    }
}

/// What a list says that has nothing to show.
fn welcome(text: impl Into<SharedString>) -> AnyElement {
    div().px(u(16.0)).pb(u(13.0)).line_height(relative(1.4)).child(text.into()).into_any_element()
}

impl SourceControl {
    pub(crate) fn side(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        frame()
            .flex_col()
            .flex_none()
            // Its lines are outside of it.
            .w(u(self.side_w + 2.0))
            .h_full()
            .bg(look::side())
            // Where it is, for the sashes.
            .child(canvas(move |b, _, cx| drop(this.update(cx, |this, _| this.side_at = b)), |_, _, _, _| ()).absolute().size_full())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(u(32.0))
                    .px(u(4.0))
                    .child(one_line(t("git.title")).flex_1().min_w_0().pl(u(8.0)).text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD))
                    .child(al("views-menu", "ellipsis", t("git.viewsMenu")).mx(u(4.0)).act_menu(cx, Self::views_menu)),
            )
            .child(self.changes_pane(window, cx))
            .child(self.graph_pane(window, cx))
            .children(orbiterm_ui::shape::brackets())
    }

    fn views_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let pane = |which: usize, shut: bool, open: &str, close: &str, cx: &Context<Self>| Self::item(cx, t(if shut { open } else { close }), move |this, _, cx| this.toggle_pane(which, cx));
        let mut items = vec![
            pane(0, self.pane_shut[0], "git.menu.expandChanges", "git.menu.collapseChanges", cx),
            pane(1, self.pane_shut[1], "git.menu.expandGraph", "git.menu.collapseGraph", cx),
        ];
        // While files are open: Changes narrowed to the file's project, or every repo.
        if let Some(all) = self.scope_switch(cx) {
            items.push(Item::Separator);
            items.push(Self::item(cx, t(if all { "git.menu.showAllRepos" } else { "git.menu.showFileProject" }), move |this, window, cx| this.set_all_repos(all, window, cx)));
        }
        self.open_menu(items, at, window, cx);
    }

    // ---------- Changes ----------

    /// The repo in use: the one a row was last picked in (VS Code's focused repository).
    fn focused(&self) -> Option<String> {
        self.graph_root.clone().or_else(|| self.repos.first().map(|r| r.root.clone()))
    }

    fn pane_header(&self, which: usize, title: String, scope: Option<String>, buttons: Vec<AnyElement>, cx: &mut Context<Self>) -> Stateful<Div> {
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
            .hover(|s| s.bg(look::hover()))
            // The head's round corners cut the ends of its line.
            .when(which == 1, |d| d.child(div().absolute().top_0().left(px(2.0)).right(px(2.0)).h(px(1.0)).bg(hair())))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_pane(which, cx)))
            .child(ci(if self.pane_shut[which] { "chevron-right" } else { "chevron-down" }, look::icon_color()).mx(u(2.0)).when(!self.pane_shut[which], |d| d.relative().top(u(1.0))))
            .child(one_line(title).flex_none().text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD))
            .children(scope.map(|s| one_line(s).min_w_0().ml(u(8.0)).text_size(u(11.0)).text_color(c("dim"))))
            .child(
                div()
                    .flex()
                    .flex_initial()
                    .min_w_0()
                    .ml_auto()
                    .overflow_hidden()
                    .items_center()
                    .justify_end()
                    .gap(u(4.0))
                    .h_full()
                    .children(buttons),
            )
    }

    fn changes_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pad = |d: Stateful<Div>| d.p(u(2.0));
        let buttons = vec![
            pad(al("commit-focused", "check", t("git.commit")))
                .act(cx, |this, _, window, cx| {
                    if let Some(r) = this.focused() {
                        this.commit(&r, CommitHow::Commit, window, cx);
                    }
                })
                .into_any_element(),
            pad(al("refresh-all", "refresh", t("git.refresh")))
                .act(cx, |this, _, window, cx| {
                    orbiterm_git::repos::forget();
                    this.refresh(window, cx);
                })
                .into_any_element(),
            pad(al("changes-menu", "ellipsis", t("git.moreActions")))
                .act_menu(cx, |this, at, window, cx| {
                    if let Some(r) = this.focused() {
                        this.repo_menu(&r, at, window, cx);
                    }
                })
                .into_any_element(),
        ];
        let scope = self.view.scoped.as_ref().and_then(|r| self.repos.iter().find(|x| &x.root == r)).map(|r| r.name.clone());
        let shut = self.pane_shut[0];
        let list_focused = self.lists[0].is_focused(window);
        let body: AnyElement = match self.view.empty.clone() {
            _ if !self.loaded => div().into_any_element(),
            Some(text) => welcome(text),
            None => {
                let this = cx.entity();
                list(self.changes.clone(), move |ix, _, cx| this.update(cx, |this, cx| this.changes_item(ix, list_focused, cx))).scroll_bar(orbiterm_ui::scroll::NONE).size_full().into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .map(|d| if shut { d.flex_none() } else { d.flex_1() })
            .child(self.pane_header(0, t("git.changes"), scope, buttons, cx))
            .when(!shut, |d| {
                d.child(
                    div()
                        .id("changes")
                        .track_focus(&self.lists[0])
                        .on_key_down(cx.listener(|this, ev, window, cx| {
                            if this.lists[0].is_focused(window) {
                                this.list_key(false, ev, window, cx);
                            }
                        }))
                        .flex_1()
                        .min_h_0()
                        .px(u(4.0))
                        .child(body)
                        .child(self.heights.keep(&self.changes, ROW, cx)),
                )
            })
    }

    fn changes_item(&mut self, ix: usize, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(ix).copied() else { return div().into_any_element() };
        let depth = if self.view.single { 1 } else { 2 };
        let selected = self.sel.is_some() && self.row_key(ix) == self.sel;
        let click = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| this.click(false, ix, window, cx));
        // Not a style of the hover: the name gives way to the buttons.
        let acts = selected || self.over == Some(ix);
        let over = cx.listener(move |this: &mut Self, on: &bool, _, cx| {
            if *on || this.over == Some(ix) {
                this.over = on.then_some(ix);
                cx.notify();
            }
        });
        match row {
            CRow::Repo(ri) => self.repo_row(ri, ix, tree_row(("row", ix), selected, focused, 1), cx).on_click(click).into_any_element(),
            CRow::Input(ri) => self.input_row(ri, depth, cx),
            CRow::Button(ri) => self.button_row(ri, depth, cx),
            CRow::Group(ri, gi) => self.group_row(ri, gi, acts, tree_row(("row", ix), selected, focused, depth), cx).on_hover(over).on_click(click).into_any_element(),
            CRow::File(ri, gi, fi) => self.file_row([ri, gi, fi], [selected, acts], tree_row(("row", ix), selected, focused, depth + 1), cx).on_hover(over).on_click(click).into_any_element(),
        }
    }

    fn repo_row(&self, ri: usize, ix: usize, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let rc = &self.view.repos[ri];
        let r = &rc.repo;
        let key = format!("r:{}", r.root);
        let (r1, r2) = (r.root.clone(), r.root.clone());
        let sync = match (r.ahead, r.behind.unwrap_or(0)) {
            (None, _) => al("sync", "cloud-upload", t("git.publishBranch")).p(u(2.0)).act(cx, move |this, _, window, cx| this.network(&r1, "publish", window, cx)),
            (Some(ahead), behind) => al("sync", "sync", t("git.syncChanges"))
                .p(u(2.0))
                .when(ahead > 0 || behind > 0, |d| d.child(div().ml(u(2.0)).text_size(u(11.0)).line_height(u(16.0)).child(format!("{behind}\u{2193} {ahead}\u{2191}"))))
                .act(cx, move |this, _, window, cx| this.network(&r1, "sync", window, cx)),
        };
        row.tooltip(tip(r.path.clone()))
            .child(twistie(self.shut.contains(&key)).act(cx, move |this, _, window, cx| {
                this.click(false, ix, window, cx);
                this.fold(key.clone(), cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h_full()
                    .pr(u(4.0))
                    .child(ci("repo-selected", look::icon_color()).mr(u(2.0)))
                    .child(one_line(r.name.clone()).min_w_0().font_weight(FontWeight::BOLD))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .justify_end()
                            .gap(u(4.0))
                            .pl(u(2.0))
                            .min_w(u(24.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("branch")
                                    .flex()
                                    .min_w_0()
                                    .items_center()
                                    .p(u(2.0))
                                    .text_size(u(11.0))
                                    .line_height(u(16.0))
                                    .tooltip(tip(rc.branch_tip.clone()))
                                    .child(ci("git-branch", look::icon_color()))
                                    .child(one_line(rc.branch_label.clone()).ml(u(2.0))),
                            )
                            .child(sync)
                            .child(al("menu", "ellipsis", t("git.moreActions")).p(u(2.0)).act_menu(cx, move |this, at, window, cx| {
                                this.use_repo(&r2, window, cx);
                                this.repo_menu(&r2, at, window, cx);
                            })),
                    ),
            )
    }

    fn commit_items(root: &str, cx: &Context<Self>) -> Vec<Item> {
        [("git.commit", CommitHow::Commit), ("git.commitPush", CommitHow::Push), ("git.commitSync", CommitHow::Sync)]
            .into_iter()
            .map(|(key, how)| {
                let root = root.to_string();
                Self::item(cx, t(key), move |this, window, cx| this.commit(&root, how, window, cx))
            })
            .collect()
    }

    fn net_item(root: &str, what: &'static str, cx: &Context<Self>) -> Item {
        let root = root.to_string();
        Self::item(cx, t(&format!("git.{what}")), move |this, window, cx| this.network(&root, what, window, cx))
    }

    fn repo_menu(&mut self, root: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = vec![Self::net_item(root, "pull", cx), Self::net_item(root, "push", cx), Self::net_item(root, "fetch", cx), Item::Separator];
        items.extend(Self::commit_items(root, cx));
        self.open_menu(items, at, window, cx);
    }

    fn input_row(&self, ri: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let repo = &self.view.repos[ri].repo;
        let Some((state, _)) = self.drafts.get(&repo.root) else { return div().into_any_element() };
        // The input's own hint isn't cut with dots.
        let hint = state.read(cx).value().is_empty().then(|| tp("git.msg.placeholder", &[("mod", MOD), ("branch", &repo.branch)]));
        // Its frame lights up through the page, which draws again when the focus moves.
        let on = state.read(cx).focus_handle(cx);
        let root = repo.root.clone();
        div()
            .w_full()
            .pl(u(indent(depth) + 11.0))
            .pr(u(4.0))
            .child(
                div()
                    .id(("message", ri))
                    .relative()
                    .w_full()
                    .px(u(6.0))
                    .py(u(2.0))
                    .rounded(u(4.0))
                    .border_1()
                    .border_color(hair())
                    .bg(look::input_bg())
                    .line_height(u(20.0))
                    // Before the field makes a new line of it.
                    .capture_action(cx.listener({
                        let root = root.clone();
                        move |this, key: &Enter, window, cx| {
                            if key.secondary {
                                cx.stop_propagation();
                                this.commit(&root, CommitHow::Commit, window, cx);
                            }
                        }
                    }))
                    .child(FocusRing { focus: on })
                    .children(hint.map(|h| div().child(h).overflow_hidden().whitespace_nowrap().absolute().top(u(2.0)).left(u(6.0)).right_0().text_color(c("faint"))))
                    .child(Textarea::new(state)),
            )
            .into_any_element()
    }

    fn button_row(&self, ri: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let rc = &self.view.repos[ri];
        let ink = || c("ink");
        let icon = |name: &str| ci(name, ink()).mx(u(2.4));
        let small = |name: &str| ci_sized(name, 13.0, ink()).mr(u(4.0));
        let (what, off, label) = match &rc.button {
            ActionButton::Commit { disabled, label } => ("commit", *disabled, vec![icon("check"), div().child(label.clone())]),
            ActionButton::Publish { label } => ("publish", false, vec![icon("cloud-upload"), div().child(label.clone())]),
            ActionButton::Sync { label, ahead, behind } => {
                let mut parts = vec![icon("sync"), div().mr(u(4.0)).child(label.clone())];
                for (n, arrow) in [(*behind, "arrow-down"), (*ahead, "arrow-up")] {
                    if n > 0 {
                        parts.extend([div().child(n.to_string()), small(arrow)]);
                    }
                }
                ("sync", false, parts)
            }
        };
        let more = what == "commit";
        let (r1, r2) = (rc.repo.root.clone(), rc.repo.root.clone());
        let part = |id: &'static str, left: bool| div().id(id).flex().items_center().justify_center().bg(c("accent")).map(|d| if left { d.rounded_l(u(4.0)) } else { d.rounded_r(u(4.0)) }).text_color(ink()).when(!off, |d| d.cursor_pointer().hover(|s| s.bg(c("accent-soft"))));
        div()
            .id(("button", ri))
            .w_full()
            .h(u(28.0))
            .flex()
            .items_center()
            .pl(u(indent(depth) + 11.0))
            .pr(u(4.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h(u(26.0))
                    .overflow_hidden()
                    .rounded(u(4.0))
                    .when(off, |d| d.opacity(0.4))
                    .child(
                        part("main", true)
                            .flex_1()
                            .min_w_0()
                            // Its frame, seen by nobody, is on its outer side alone.
                            .pl(u(9.0))
                            .pr(u(if more { 8.0 } else { 9.0 }))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(u(12.0))
                            .line_height(u(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .aria_label(t(match what {
                                "commit" => "git.commit",
                                "publish" => "git.publishBranch",
                                _ => "git.syncChanges",
                            }))
                            .children(label)
                            .when(!off, |d| {
                                d.act(cx, move |this, _, window, cx| {
                                    this.use_repo(&r1, window, cx);
                                    if what == "commit" { this.commit(&r1, CommitHow::Commit, window, cx) } else { this.network(&r1, what, window, cx) }
                                })
                            }),
                    )
                    .when(more, |d| {
                        d.child(div().flex_none().py(u(4.0)).bg(c("accent")).child(div().w(px(1.0)).h_full().bg(ca("ink", 0.35)))).child(
                            part("more", false).flex_none().pl(u(4.0)).pr(u(5.0)).aria_label(t("git.moreActions")).child(ci("chevron-down", ink())).when(!off, |d| {
                                d.act_menu(cx, move |this, at, window, cx| {
                                    this.use_repo(&r2, window, cx);
                                    let items = Self::commit_items(&r2, cx);
                                    this.open_menu(items, at, window, cx);
                                })
                            }),
                        )
                    }),
            )
            .into_any_element()
    }

    fn group_row(&self, ri: usize, gi: usize, over: bool, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let rc = &self.view.repos[ri];
        let g = &rc.groups[gi];
        let staged = g.kind == GroupKind::Index;
        let key = format!("g:{}|{}", rc.repo.root, if staged { "index" } else { "work" });
        // What the buttons do is looked up when they are pressed: a group can hold thousands of files.
        let of = move |this: &Self| -> Option<(String, Vec<Change>)> {
            let rc = this.view.repos.get(ri)?;
            Some((rc.repo.root.clone(), rc.groups.get(gi)?.files.iter().map(|f| f.change.clone()).collect()))
        };
        let move_all = move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
            if let Some((root, list)) = of(this) {
                this.stage(&root, list.into_iter().map(|f| f.path).collect(), staged, window, cx);
            }
        };
        let buttons = if staged {
            vec![al("unstage-all", "remove", t("git.unstageAll")).p(u(2.0)).act(cx, move_all)]
        } else {
            vec![
                al("discard-all", "discard", t("git.discardAll")).p(u(2.0)).act(cx, move |this, _, window, cx| {
                    if let Some((root, list)) = of(this) {
                        this.discard(&root, list, window, cx);
                    }
                }),
                al("stage-all", "add", t("git.stageAll")).p(u(2.0)).act(cx, move_all),
            ]
        };
        row.child(twistie(self.shut.contains(&key))).child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .h_full()
                .pr(u(4.0))
                .child(one_line(g.label.clone()).flex_1().min_w_0())
                .when(over, |d| d.child(acts(buttons)))
                .child(count_badge(g.files.len()).ml(u(6.0))),
        )
    }

    fn file_row(&self, [ri, gi, fi]: [usize; 3], [selected, over]: [bool; 2], row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let rc = &self.view.repos[ri];
        let f = &rc.groups[gi].files[fi];
        let one = |root: &str, change: &Change| (root.to_string(), change.clone());
        let (a, b, d) = (one(&rc.repo.root, &f.change), one(&rc.repo.root, &f.change), one(&rc.repo.root, &f.change));
        let staged = f.staged;
        let (name, icon) = if staged { ("git.unstage", "remove") } else { ("git.stage", "add") };
        let mut buttons = vec![al("open", "go-to-file", t("git.openFile")).p(u(2.0)).act(cx, move |this, _, window, cx| this.open_file(format!("{}/{}", a.0, a.1.path), &a.0, window, cx))];
        if !staged {
            buttons.push(al("discard", "discard", t("git.discard")).p(u(2.0)).act(cx, move |this, _, window, cx| this.discard(&b.0, vec![b.1.clone()], window, cx)));
        }
        buttons.push(al("stage", icon, t(name)).p(u(2.0)).act(cx, move |this, _, window, cx| this.stage(&d.0, vec![d.1.path.clone()], staged, window, cx)));
        row.tooltip(tip(f.tip.clone())).child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .h_full()
                .pr(u(4.0))
                .child(file_icon(&f.change.path))
                .child(name_and(f.name.clone(), f.dir.clone(), f.strike, selected))
                .when(over, |d| d.child(acts(buttons)))
                .child(letter(&f.change.status))
                .when(f.edited, |d| {
                    d.child(div().id("edited").flex().flex_none().justify_center().w(u(16.0)).ml(u(5.0)).text_color(c("accent")).text_size(u(10.0)).tooltip(tip(t("git.editedByClaude"))).child("\u{2726}"))
                }),
        )
    }

    // ---------- the graph ----------

    /// The header's buttons that fit, in the order they are shown: push goes first, then pull, fetch, the target.
    fn fits(&self, window: &Window, pickers: &[&str]) -> usize {
        let scale = f32::from(window.rem_size()) / orbiterm_ui::TEXT;
        let wide = |s: &str, size: f32, weight: FontWeight| {
            let font = window.text_system().resolve_font(&Font { weight, ..window.text_style().font() });
            s.chars().map(|ch| f32::from(window.text_system().layout_width(font, px(size * scale), ch))).sum::<f32>() / scale
        };
        let picker = |p: &&str| 26.0 + wide(p, 11.0, FontWeight::NORMAL).min(96.0);
        // The borders, the paddings and the chevron; the title; the pickers; the two buttons that always show.
        let taken = 2.0 + 16.0 + 20.0 + wide(&t("git.graph"), 12.0, FontWeight::SEMIBOLD) + pickers.iter().map(picker).sum::<f32>() + 2.0 * 24.0 - 4.0;
        ((self.side_w + 2.0 - taken) / 24.0).clamp(0.0, 4.0) as usize
    }

    /// The header's buttons: which repository, which branches, what is done with it.
    fn graph_buttons(&self, repo: Option<&str>, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let refs = t(if self.graph_all { "git.all" } else { "git.auto" });
        let many = self.repos.len() > 1;
        let picker = |id: &'static str, icon: &str, label: String, text: String| {
            bare(id, label)
                .p(u(2.0))
                .flex_shrink_1()
                .min_w(u(20.0))
                .child(hot(ci(icon, look::icon_color())))
                .child(one_line(text).ml(u(2.0)).max_w(u(96.0)).text_size(u(11.0)).text_color(c("txt")))
        };
        let shown = self.fits(window, &if many { vec![repo.unwrap_or(""), refs.as_str()] } else { vec![refs.as_str()] });
        let mut buttons = vec![];
        if many {
            buttons.push(
                picker("graph-repo", "repo", t("git.repository"), repo.unwrap_or_default().to_owned())
                    .act_menu(cx, |this, at, window, cx| {
                        let items = this
                            .repos
                            .iter()
                            .map(|r| {
                                let root = r.root.clone();
                                Self::item(cx, r.name.clone(), move |this, window, cx| this.use_repo(&root, window, cx))
                            })
                            .collect();
                        this.open_menu(items, at, window, cx);
                    })
                    .into_any_element(),
            );
        }
        buttons.push(
            picker("graph-refs", "git-branch", t("git.historyRef"), refs)
                .act_menu(cx, |this, at, window, cx| {
                    let pick = |key: &str, all: bool| {
                        Self::item(cx, t(key), move |this, window, cx| {
                            this.graph_all = all;
                            this.load_graph(false, window, cx);
                        })
                    };
                    let items = vec![pick("git.auto", false), pick("git.menu.allBranches", true)];
                    this.open_menu(items, at, window, cx);
                })
                .into_any_element(),
        );
        for (icon, key, what) in [("target", "git.goCurrent", ""), ("git-fetch", "git.fetch", "fetch"), ("repo-pull", "git.pull", "pull"), ("repo-push", "git.push", "push")].into_iter().take(shown) {
            buttons.push(
                al(key, icon, t(key))
                    .p(u(2.0))
                    .act(cx, move |this, _, window, cx| {
                        if what.is_empty() {
                            this.go_current(window, cx);
                        } else if let Some(r) = this.graph_root.clone() {
                            this.network(&r, what, window, cx);
                        }
                    })
                    .into_any_element(),
            );
        }
        buttons.push(al("graph-refresh", "refresh", t("git.refresh")).p(u(2.0)).act(cx, |this, _, window, cx| this.load_graph(false, window, cx)).into_any_element());
        buttons.push(
            al("graph-menu", "ellipsis", t("git.moreActions"))
                .p(u(2.0))
                .act_menu(cx, |this, at, window, cx| {
                    let Some(root) = this.graph_root.clone() else { return };
                    let items = vec![
                        Self::net_item(&root, "fetch", cx),
                        Self::net_item(&root, "pull", cx),
                        Self::net_item(&root, "push", cx),
                        Item::Separator,
                        Self::item(cx, t("git.refresh"), |this, window, cx| this.load_graph(false, window, cx)),
                    ];
                    this.open_menu(items, at, window, cx);
                })
                .into_any_element(),
        );
        buttons
    }

    fn graph_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let repo = self.graph_root.as_ref().and_then(|r| self.repos.iter().find(|x| &x.root == r)).map(|r| r.name.clone());
        let buttons = self.graph_buttons(repo.as_deref(), window, cx);
        let shut = self.pane_shut[1];
        let body = if !self.graph.rows.is_empty() {
            uniform_list("graph", self.lines.len(), cx.processor(|this, range: std::ops::Range<usize>, window, cx| range.map(|i| this.graph_item(i, window, cx)).collect::<Vec<_>>()))
                .track_scroll(&self.graph_scroll)
                .scroll_bar(orbiterm_ui::scroll::NONE)
                .size_full()
                .into_any_element()
        } else if repo.is_none() && self.loaded {
            welcome(t("git.noRepo"))
        } else {
            div().into_any_element()
        };
        let sash = (!shut && !self.pane_shut[0]).then(|| {
            div()
                .id("sash-h")
                .absolute()
                .top(cpx(-2.0))
                .left_0()
                .right_0()
                .h(cpx(4.0))
                .cursor_row_resize()
                .when(self.drag == Some(Drag::Graph), |d| d.bg(c("accent")))
                .transition(orbiterm_ui::motion::ms(100).after(Duration::from_millis(300)).coming())
                .hover(|s| s.bg(c("accent")))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.drag = Some(Drag::Graph);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .map(|d| match (shut, self.pane_shut[0]) {
                (true, _) => d.flex_none(),
                (_, true) => d.flex_1(),
                _ if self.graph_h > 0.0 => d.flex_none().h(u(self.graph_h)).max_h(relative(0.9)),
                _ => d.flex_none().h(relative(0.4)),
            })
            .child(self.pane_header(1, t("git.graph"), None, buttons, cx))
            .when(!shut, |d| {
                d.child(
                    div()
                        .id("graph-list")
                        .track_focus(&self.lists[1])
                        .on_key_down(cx.listener(|this, ev, window, cx| {
                            if this.lists[1].is_focused(window) {
                                this.list_key(true, ev, window, cx);
                            }
                        }))
                        .flex_1()
                        .min_h_0()
                        .px(u(4.0))
                        .child(body),
                )
            })
            .children(sash)
    }

    fn go_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.graph.rows.iter().position(|r| r.kind == RowKind::Head) else { return };
        let Some(at) = self.lines.iter().position(|l| matches!(l, GLine::Commit(x) if *x == i)) else { return };
        self.sel = self.line_key(at);
        self.graph_scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        window.focus(&self.lists[1], cx);
        cx.notify();
    }

    fn graph_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(i).copied() else { return div().into_any_element() };
        let selected = self.sel.is_some() && self.line_key(i) == self.sel;
        let row = tree_row(("c", i), selected, self.lists[1].is_focused(window), 1).pl(px(0.0)).on_click(cx.listener(move |this, _, window, cx| this.click(true, i, window, cx))).on_hover(cx.listener(move |this, on: &bool, _, cx| {
            if *on || this.over_line == Some(i) {
                this.over_line = on.then_some(i);
                cx.notify();
            }
        }));
        // The lanes that go on beside a row that has no node of its own.
        let lanes = |ri: usize, own: bool| {
            let r = &self.graph.rows[ri];
            let (lanes, own) = (r.output.clone(), own.then(|| r.lane()));
            let w = graph::W_LANES * (lanes.len() as f32 + 1.0);
            canvas(|_, _, _| (), move |b, _, window, _| graph::paint_lanes(window, b, &lanes, own)).flex_none().w(u(w)).h(u(ROW))
        };
        match line {
            GLine::Commit(ri) => {
                let r = &self.graph.rows[ri];
                let item = &r.item;
                let tip_text = if matches!(r.kind, RowKind::Incoming | RowKind::Outgoing) {
                    item.subject.clone()
                } else {
                    let when = history::parse_iso_ms(&item.date).map(|ms| format!(" ({})", fmt::stamp(ms))).unwrap_or_default();
                    format!("{}, {}{when}\n\n{}\n\n{}", item.author, history::ago_short(&item.date), item.subject, &item.id[..item.id.len().min(7)])
                };
                let (draw, open, over) = (r.clone(), self.opened.contains_key(&item.id), self.over_line == Some(i));
                let badges: Vec<Div> = history::badges(&item.references).into_iter().map(|b| {
                    div()
                        .flex()
                        .items_center()
                        .h(u(18.0))
                        .rounded(u(10.0))
                        .bg(look::lane(b.color))
                        .text_color(c("ink"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(12.0))
                        .line_height(u(18.0))
                        .when(b.count > 1, |d| d.child(div().pl(u(4.0)).child(b.count.to_string())))
                        .child(ref_icon(b.icon))
                        .children(b.name.map(|n| one_line(n).max_w(u(104.0)).pr(u(4.0))))
                }).collect();
                row.tooltip(tip(tip_text))
                    .pr(u(4.0))
                    .child(canvas(|_, _, _| (), move |b, _, window, _| graph::paint_row(window, b, &draw, open, over)).flex_none().w(u(graph::width(r))).h(u(ROW)))
                    // Main centres the line of the two sizes, which is higher than the row by what the smaller one stands lower.
                    .child(name_and(item.subject.clone(), item.author.clone(), false, selected).relative().top(-lower(window) / 2.0).when(r.kind == RowKind::Head, |d| d.font_weight(FontWeight::SEMIBOLD)))
                    .when(!badges.is_empty(), |d| d.child(div().flex().flex_none().gap(u(4.0)).ml(u(4.0)).children(badges)))
                    .into_any_element()
            }
            GLine::File(ri, fi) => {
                let Some(f) = self.opened.get(&self.graph.rows[ri].item.id).and_then(|o| o.as_ref()?.get(fi)) else { return div().into_any_element() };
                row.tooltip(tip(f.path.clone()))
                    .pr(u(4.0))
                    .child(lanes(ri, true))
                    .child(file_icon(&f.path))
                    .child(name_and(actions::basename(&f.path), actions::dirname(&f.path), false, selected))
                    .child(letter(&f.status))
                    .into_any_element()
            }
            GLine::More => row.child(lanes(self.graph.rows.len() - 1, false)).child(one_line(t("git.loadMore"))).into_any_element(),
        }
    }
}

fn ref_icon(icon: RefIcon) -> Div {
    let name = match icon {
        RefIcon::Tag => "tag",
        RefIcon::Branch => return ci_sized("git-branch", 12.0, c("ink")).m(u(3.0)),
        RefIcon::Remote => "cloud",
        RefIcon::Target => "target",
    };
    ci(name, c("ink")).m(u(1.0))
}

/// The accent frame of a text field while it is written in.
#[derive(IntoElement)]
struct FocusRing {
    focus: FocusHandle,
}

impl RenderOnce for FocusRing {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let on = self.focus.is_focused(window);
        div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).bottom(px(-1.0)).rounded(u(4.0)).when(on, |d| d.border_1().border_color(c("accent")))
    }
}

//! The worktree screens (worktree.js, worktree-ship.js): the New worktree sheet, the ship sheets (pull request, merge, merge
//! of a pull request, delete), and the chip and the note a terminal's header can hold.

use crate::codicon::ci;
use crate::look::u;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_git::model_source;
use orbiterm_git::nudge::Offer;
use orbiterm_git::run::CancelToken;
use orbiterm_git::ship::WorktreeStatus;
use orbiterm_git::ship_ops::{self, Failure, MergeOutcome, PrOutcome};
use orbiterm_git::ship_sheet;
use orbiterm_git::ship_state::{Chip, ShipEvent};
use orbiterm_git::text::{plain, tpp};
use orbiterm_git::worktrees::{self, Created, CreateFail, Describe, DescribeError, NameCheck, StepState, WorktreeEvent};
use orbiterm_ui::controls::{button, off, segments, Look};
use orbiterm_ui::pages;
use orbiterm_ui::{c, ca, hair, layer, one_line};
use std::cell::RefCell;
use std::rc::Rc;

/// What the app does when a worktree is ready: opens the AI (`ai`: claude, codex, agy, cursor or terminal) in `created.open`.
pub type Opened = Rc<dyn Fn(&Created, &str, &mut Window, &mut App)>;

fn field_box() -> Div {
    div().flex().items_center().h(u(32.0)).px(u(10.0)).rounded(u(6.0)).border_1().border_color(ca("accent", 0.4)).bg(c("bg")).text_color(c("txt"))
}

fn note(text: String, color: Hsla) -> Div {
    div().text_size(u(12.0)).text_color(color).child(text)
}

fn step_row(label: &str, detail: &str, state: StepState) -> Div {
    let (glyph, color) = match state {
        StepState::Done => ("check", c("green")),
        StepState::Warn => ("warning", c("amber")),
        StepState::Now => ("sync", c("accent")),
        StepState::Todo => ("circle-filled", ca("txt", 0.3)),
    };
    div()
        .flex()
        .items_center()
        .gap(u(8.0))
        .text_size(u(13.0))
        .text_color(if state == StepState::Todo { c("dim") } else { c("txt") })
        .child(ci(glyph, color))
        .child(div().child(label.to_string()))
        .when(!detail.is_empty(), |d| d.child(div().text_color(c("dim")).child(detail.to_string())))
}

fn callout(title: String, text: String, git: String, color: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .p(u(10.0))
        .rounded(u(6.0))
        .border_1()
        .border_color(color.opacity(0.5))
        .bg(color.opacity(0.1))
        .text_size(u(12.5))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .when(!text.is_empty(), |d| d.child(div().text_color(c("txt2")).child(text)))
        .when(!git.is_empty(), |d| d.child(div().font_family(crate::look::code_font()).text_size(u(11.5)).text_color(c("dim")).child(git)))
}

// ---------- the New worktree sheet ----------

enum Busy {
    Idle,
    /// Which step is under way.
    Working(usize),
    /// Made, but some files weren't copied: the user may open the AI anyway.
    Partial(Box<Created>),
    Failed(CreateFail),
}

pub struct NewWorktree {
    dir: String,
    info: Option<Result<Describe, DescribeError>>,
    name: Entity<InputState>,
    ai: String,
    busy: Busy,
    focus: FocusHandle,
    opened: Opened,
    _subs: Vec<Subscription>,
}

/// Opens the sheet for the folder of the terminal in front.
pub fn new_worktree(dir: &str, opened: Opened, window: &mut Window, cx: &mut App) {
    let dir = dir.to_string();
    let view = cx.new(|cx| NewWorktree::new(dir, opened, window, cx));
    layer::sheet(view, window, cx);
}

impl NewWorktree {
    fn new(dir: String, opened: Opened, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.create(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        let d = dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let info = cx.background_executor().spawn(async move { worktrees::describe(&d) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Ok(i) = &info {
                    this.ai = if worktrees::AIS.contains(&i.last_ai.as_str()) { i.last_ai.clone() } else { "claude".into() };
                    let s = i.suggest.clone();
                    this.name.update(cx, |n, cx| n.set_value(s, window, cx));
                    this.name.update(cx, |n, cx| n.focus(window, cx));
                }
                this.info = Some(info);
                cx.notify();
            });
        })
        .detach();
        NewWorktree { dir, info: None, name, ai: "claude".into(), busy: Busy::Idle, focus: cx.focus_handle(), opened, _subs: subs }
    }

    /// Spaces in a name become "-", as typing them does today.
    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string().trim().replace(' ', "-")
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.busy, Busy::Idle | Busy::Failed(_)) {
            return;
        }
        let Some(Ok(info)) = &self.info else { return };
        let name = self.typed(cx);
        if !worktrees::check(&name, info).is_ok() || info.problem.is_some() {
            return;
        }
        self.busy = Busy::Working(0);
        let rx = worktrees::create(self.dir.clone(), name, self.ai.clone());
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let end = matches!(ev, WorktreeEvent::Done(_));
                let _ = this.update_in(cx, |this, window, cx| this.event(ev, window, cx));
                if end {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn event(&mut self, ev: WorktreeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            WorktreeEvent::Step(k) => self.busy = Busy::Working(k),
            WorktreeEvent::Done(Ok(created)) if created.warnings.is_empty() => {
                layer::close_sheet(window, cx);
                let (opened, ai) = (self.opened.clone(), self.ai.clone());
                opened(&created, &ai, window, cx);
            }
            WorktreeEvent::Done(Ok(created)) => self.busy = Busy::Partial(Box::new(created)),
            WorktreeEvent::Done(Err(f)) => self.busy = Busy::Failed(f),
        }
        cx.notify();
    }
}

impl Focusable for NewWorktree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for NewWorktree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = layer::frame(t("worktree.title"), 34.0).track_focus(&self.focus);
        let cancel = button("wt-cancel", t("worktree.cancel"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx));
        let info = match &self.info {
            None => return frame.child(note(t("worktree.creating"), c("dim"))).into_any_element(),
            Some(Err(e)) => {
                let text = t(match e {
                    DescribeError::Gone => "worktree.folderGone",
                    DescribeError::NotRepo => "worktree.notRepo",
                });
                return frame.child(note(text, c("red"))).child(div().flex().justify_end().child(cancel)).into_any_element();
            }
            Some(Ok(i)) => i,
        };
        if let Some(p) = info.problem {
            let (title, text) = worktrees::problem_text(p, &info.repo);
            return frame.child(callout(title, text, String::new(), c("amber"))).child(div().flex().justify_end().child(cancel)).into_any_element();
        }
        let name = self.typed(cx);
        let check = worktrees::check(&name, info);
        let msg = check.message(&name);
        let folder = match &check {
            NameCheck::Ok { folder } | NameCheck::Folder { folder } => folder.clone(),
            _ => String::new(),
        };
        let working = matches!(self.busy, Busy::Working(_));
        let this = cx.entity();
        let ais: Vec<(String, SharedString)> = worktrees::AIS.iter().map(|a| (a.to_string(), worktrees::ai_label(a).into())).collect();
        let picker = segments("wt-ai", &self.ai, &ais, move |v, _, cx| {
            let v = v.clone();
            this.update(cx, |t, cx| {
                t.ai = v;
                cx.notify();
            });
        });
        let copy_line = if info.copy.is_empty() {
            div().flex().flex_col().child(note(t("worktree.copy.none"), c("dim"))).child(note(t("worktree.copy.noneHint"), c("dim")))
        } else {
            let names = worktrees::copy_names(&info.copy);
            let n = info.copy.len();
            div().flex().flex_col().child(note(
                format!(
                    "{} {}",
                    tpp(if n == 1 { "worktree.copy.line_one" } else { "worktree.copy.line_other" }, &[("files", &names)]),
                    t(if info.include_file { "worktree.copy.listed" } else { "worktree.copy.byDefault" })
                ),
                c("txt2"),
            ))
        };
        let mut body = frame
            .child(div().text_size(u(12.0)).text_color(c("dim")).child(format!("{} \u{00b7} {} {}", info.repo, t("worktree.from"), info.short.clone())))
            .child(div().text_size(u(12.0)).text_color(c("txt2")).child(t("worktree.name")))
            .child(
                field_box()
                    .border_color(if msg.is_some() { c("red") } else { ca("accent", 0.4) })
                    .child(div().flex_1().child(Input::new(&self.name)))
                    .child(if check.is_ok() { ci("check", c("green")) } else { ci("error", c("red")) }),
            );
        body = match msg {
            Some(m) => body.child(note(m, c("red"))),
            None => body.child(note(plain(&tp("worktree.hint", &[("name", &name), ("base", &info.base)])) + &format!(" {}", folder), c("dim"))),
        };
        body = body.child(div().text_size(u(12.0)).text_color(c("txt2")).child(t("worktree.openWith"))).child(picker).child(copy_line);
        if info.dirty > 0 {
            body = body.child(note(tpp(if info.dirty == 1 { "worktree.dirty_one" } else { "worktree.dirty_other" }, &[("count", &info.dirty.to_string()), ("base", &info.base)]), c("txt2")));
        }
        match &self.busy {
            Busy::Working(k) => {
                body = body.child(div().flex().flex_col().gap(u(6.0)).children(worktrees::steps(info, &name, &self.ai, info.copy.len(), *k, false).into_iter().map(|s| step_row(&s.label, &s.detail, s.state))));
            }
            Busy::Partial(created) => {
                let (title, first, more) = worktrees::partial_summary(&created.warnings);
                let hand = tpp(if created.warnings.len() == 1 { "worktree.partial.hand_one" } else { "worktree.partial.hand_other" }, &[("ai", &worktrees::ai_label(&self.ai))]);
                body = body
                    .child(div().flex().flex_col().gap(u(6.0)).children(worktrees::steps(info, &name, &self.ai, info.copy.len(), 1, true).into_iter().map(|s| step_row(&s.label, &s.detail, s.state))))
                    .child(callout(title, format!("{first} {more} {hand}"), String::new(), c("amber")));
            }
            Busy::Failed(f) => {
                let (title, text) = if matches!(f.kind, worktrees::AddKind::Name | worktrees::AddKind::Branch | worktrees::AddKind::Folder) { (f.title.clone(), String::new()) } else { (f.title.clone(), f.text.clone()) };
                body = body.child(callout(title, text, f.git.clone(), c("red")));
            }
            Busy::Idle => {}
        }
        let buttons = match &self.busy {
            Busy::Partial(created) => {
                let created = (**created).clone();
                let (opened, ai) = (self.opened.clone(), self.ai.clone());
                let path = created.path.clone();
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(button("wt-reveal", t(if cfg!(windows) { "wtship.menu.reveal.win" } else { "wtship.menu.reveal.mac" }), Look::Plain).on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&path))))
                    .child(button("wt-anyway", tp("worktree.openAnyway", &[("ai", &worktrees::ai_label(&self.ai))]), Look::Main).on_click(move |_, window, cx| {
                        layer::close_sheet(window, cx);
                        opened(&created, &ai, window, cx);
                    }))
            }
            _ => {
                let ok = check.is_ok() && !working;
                let label = if working { t("worktree.creating") } else if matches!(self.busy, Busy::Failed(_)) { t("worktree.tryAgain") } else { t("worktree.create") };
                let create = button("wt-create", label, Look::Main).on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
                div().flex().justify_end().gap(u(8.0)).child(cancel).child(if ok { create } else { off(create) })
            }
        };
        body.child(buttons).into_any_element()
    }
}

// ---------- the ship sheets ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShipKind {
    Create,
    Merge,
    PrMerge,
    Delete,
}

enum Phase {
    Ask,
    /// Index of the step under way.
    Running(usize),
    Done { title: String, text: String },
    Failed { title: String, text: String, git: String },
}

pub struct ShipSheet {
    kind: ShipKind,
    top: String,
    status: Option<WorktreeStatus>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    into: String,
    into_all: Vec<String>,
    delete_branch: bool,
    delete_page: Option<ship_ops::DeletePage>,
    method: String,
    phase: Phase,
    cancel: CancelToken,
    names: Vec<&'static str>,
    focus: FocusHandle,
}

thread_local! {
    static OPEN: RefCell<Vec<WeakEntity<ShipSheet>>> = const { RefCell::new(Vec::new()) };
}

/// The app passes on what `model_source::events()` delivers: a running sheet moves to the step it names.
pub fn on_ship_event(event: &ShipEvent, cx: &mut App) {
    let ShipEvent::Step(top, step) = event else { return };
    OPEN.with(|o| {
        for s in o.borrow().iter().filter_map(|w| w.upgrade()) {
            s.update(cx, |s, cx| s.step(top, step, cx));
        }
    });
}

/// Opens one of the ship sheets for a worktree folder.
pub fn ship(kind: ShipKind, top: &str, window: &mut Window, cx: &mut App) {
    let top = top.to_string();
    let view = cx.new(|cx| ShipSheet::new(kind, top, window, cx));
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.retain(|w| w.upgrade().is_some());
        o.push(view.downgrade());
    });
    layer::sheet(view, window, cx);
}

impl ShipSheet {
    fn new(kind: ShipKind, top: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = model_source::ship().status(&top);
        let page = status.as_ref().map(ship_ops::create_page);
        let suggest = status.as_ref().map(|s| ship_sheet::suggest_title("", page.as_ref(), &s.branch, false).text).unwrap_or_default();
        let title = cx.new(|cx| InputState::new(window, cx));
        title.update(cx, |i, cx| i.set_value(suggest, window, cx));
        let body_text = page.as_ref().map(|p| p.body.clone()).unwrap_or_default();
        let body = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 10));
        body.update(cx, |b, cx| b.set_value(body_text, window, cx));
        let into_all = page.as_ref().map(|p| p.into.clone()).unwrap_or_default();
        let into = status.as_ref().map(|s| s.base.clone()).filter(|b| into_all.contains(b)).or_else(|| into_all.first().cloned()).unwrap_or_default();
        let method = status.as_ref().filter(|_| kind == ShipKind::PrMerge).map(|s| ship_ops::pr_merge_page(s).method).unwrap_or_else(|| "merge".into());
        let delete_page = status.as_ref().filter(|_| kind == ShipKind::Delete).map(ship_ops::delete_page);
        let mut me = ShipSheet { kind, top, status, title, body, into, into_all, delete_branch: false, delete_page, method, phase: Phase::Ask, cancel: CancelToken::new(), names: vec![], focus: cx.focus_handle() };
        me.names = me.step_names();
        me
    }

    fn step_names(&self) -> Vec<&'static str> {
        let Some(s) = &self.status else { return vec![] };
        match self.kind {
            ShipKind::Create => ship_sheet::create_step_names(s),
            ShipKind::Merge => ship_sheet::merge_step_names(s),
            ShipKind::PrMerge => vec!["merge"],
            ShipKind::Delete => match &self.delete_page {
                Some(p) => ship_sheet::delete_step_names(s, &ship_sheet::delete_state(p, &[], self.delete_branch, s.locked), p, self.delete_branch),
                None => vec![],
            },
        }
    }

    fn steps(&self) -> Vec<String> {
        let Some(s) = &self.status else { return vec![] };
        match self.kind {
            ShipKind::Create => ship_sheet::create_steps(s),
            ShipKind::Merge => ship_sheet::merge_steps(s),
            ShipKind::PrMerge => vec![tp("ship.step.mergingPr", &[("number", &s.pr.as_ref().map_or(0, |p| p.number).to_string())])],
            ShipKind::Delete => match &self.delete_page {
                Some(p) => ship_sheet::delete_steps(s, &ship_sheet::delete_state(p, &[], self.delete_branch, s.locked), p, self.delete_branch),
                None => vec![],
            },
        }
    }

    fn step(&mut self, top: &str, name: &str, cx: &mut Context<Self>) {
        if top != self.top {
            return;
        }
        if let (Phase::Running(_), Some(i)) = (&self.phase, self.names.iter().position(|n| *n == name)) {
            self.phase = Phase::Running(i);
            cx.notify();
        }
    }

    fn fail(&mut self, f: Failure) {
        self.phase = Phase::Failed { title: f.title, text: f.text, git: f.git };
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Ask | Phase::Failed { .. }) {
            return;
        }
        let ship = model_source::ship();
        let top = self.top.clone();
        self.phase = Phase::Running(0);
        self.cancel = CancelToken::new();
        let cancel = self.cancel.clone();
        let kind = self.kind;
        match kind {
            ShipKind::Create => {
                let (title, body, into) = (self.title.read(cx).value().to_string(), self.body.read(cx).value().to_string(), self.into.clone());
                let rx = ship.create_pr(&top, &title, &body, &into, cancel);
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(out) = rx.recv().await {
                        let _ = this.update(cx, |this, cx| {
                            this.phase = match out {
                                PrOutcome::Done { number, .. } => Phase::Done { title: tp("ship.create.open", &[("number", &number.to_string())]), text: String::new() },
                                PrOutcome::Browser { .. } => Phase::Done { title: t("ship.done"), text: String::new() },
                                PrOutcome::PushedOnly => Phase::Done { title: t("ship.done"), text: String::new() },
                                PrOutcome::Failed(f) => {
                                    this.fail(f);
                                    return cx.notify();
                                }
                            };
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            ShipKind::Merge => {
                let message = self.title.read(cx).value().to_string();
                let rx = ship.merge_local(&top, &message, cancel);
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(out) = rx.recv().await {
                        let _ = this.update(cx, |this, cx| {
                            match out {
                                MergeOutcome::Done { base, .. } => this.phase = Phase::Done { title: tp("ship.merge.title", &[("base", &base)]), text: String::new() },
                                MergeOutcome::Conflict { conflicts, .. } => this.phase = Phase::Failed { title: t("ship.conflict.cant"), text: conflicts.join(", "), git: String::new() },
                                MergeOutcome::Blocked { blocked, .. } => this.phase = Phase::Failed { title: t("ship.err.mergeFailed"), text: blocked.join(", "), git: String::new() },
                                MergeOutcome::Middle { .. } => this.phase = Phase::Failed { title: t("ship.err.mergeFailed"), text: String::new(), git: String::new() },
                                MergeOutcome::Failed(f) => this.fail(f),
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            ShipKind::PrMerge => {
                let Some(pr) = self.status.as_ref().and_then(|s| s.pr.clone()) else { return };
                let rx = ship.merge_pr(&top, pr.number, &pr.head_sha, &self.method, cancel);
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(out) = rx.recv().await {
                        let _ = this.update(cx, |this, cx| {
                            match out {
                                Ok(queued) => this.phase = Phase::Done { title: tp(if queued { "ship.pr.queued" } else { "ship.pr.merged" }, &[("number", &pr.number.to_string())]), text: String::new() },
                                Err(f) => this.fail(f),
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            ShipKind::Delete => {
                let sha = self.delete_page.as_ref().map(|p| p.orphan_sha.clone()).unwrap_or_default();
                let del_branch = self.delete_branch;
                let rx = ship.delete(&top, del_branch, false, &sha, cancel);
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(out) = rx.recv().await {
                        let _ = this.update(cx, |this, cx| {
                            match out {
                                Ok(_) => this.phase = Phase::Done { title: t("ship.done"), text: String::new() },
                                Err(f) => this.fail(f),
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }
}

impl Focusable for ShipSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShipSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(s) = self.status.clone() else {
            return layer::frame(t("ship.err.readFailed"), 34.0).child(div().flex().justify_end().child(button("sh-close", t("ship.close"), Look::Plain).on_click(|_, w, cx| layer::close_sheet(w, cx)))).into_any_element();
        };
        let title = match self.kind {
            ShipKind::Create => t("ship.create.title"),
            ShipKind::Merge => tp("ship.merge.title", &[("base", &s.base)]),
            ShipKind::PrMerge => tp("ship.pr.titleN", &[("number", &s.pr.as_ref().map_or(0, |p| p.number).to_string())]),
            ShipKind::Delete => tp("ship.del.title", &[("branch", &s.branch)]),
        };
        let mut frame = layer::frame(title, 38.0).track_focus(&self.focus);
        let running = matches!(self.phase, Phase::Running(_));
        match &self.phase {
            Phase::Ask | Phase::Running(_) | Phase::Failed { .. } => {
                if self.kind == ShipKind::Create {
                    let this = cx.entity();
                    let all: Vec<(String, SharedString)> = self.into_all.iter().map(|b| (b.clone(), b.clone().into())).collect();
                    frame = frame
                        .child(div().text_size(u(12.0)).text_color(c("txt2")).child(t("ship.field.title")))
                        .child(field_box().child(div().flex_1().child(Input::new(&self.title))))
                        .child(div().text_size(u(12.0)).text_color(c("txt2")).child(t("ship.field.description")))
                        .child(div().p(u(6.0)).rounded(u(6.0)).border_1().border_color(hair()).bg(c("bg")).child(Textarea::new(&self.body)))
                        .child(div().text_size(u(12.0)).text_color(c("txt2")).child(t("ship.field.into")))
                        .child(segments("sh-into", &self.into, &all, move |v, _, cx| {
                            let v = v.clone();
                            this.update(cx, |t, cx| {
                                t.into = v;
                                cx.notify();
                            });
                        }));
                } else if self.kind == ShipKind::Merge && s.dirty > 0 {
                    frame = frame
                        .child(div().text_size(u(12.0)).text_color(c("txt2")).child(tp(if s.dirty == 1 { "ship.merge.msgLabel_one" } else { "ship.merge.msgLabel_other" }, &[("count", &s.dirty.to_string())])))
                        .child(field_box().child(div().flex_1().child(Input::new(&self.title))));
                } else if self.kind == ShipKind::Delete {
                    if let Some(p) = &self.delete_page {
                        frame = frame.child(note(ship_sheet::delete_why(&s, p), c("txt2"))).child(note(tpp("ship.del.folderGoes", &[("trash", &orbiterm_git::text::trash_name())]), c("txt2")));
                        if s.dirty > 0 {
                            frame = frame.child(note(tpp(if s.dirty == 1 { "ship.del.dirty_one" } else { "ship.del.dirty_other" }, &[("count", &s.dirty.to_string())]), c("amber")));
                        }
                        if !p.safe {
                            let this = cx.entity();
                            frame = frame.child(orbiterm_ui::controls::switch("sh-branch", self.delete_branch, tp("ship.del.alsoBranch", &[("branch", &s.branch)]), move |on, _, cx| {
                                this.update(cx, |t, cx| {
                                    t.delete_branch = on;
                                    t.names = t.step_names();
                                    cx.notify();
                                });
                            }));
                        }
                    }
                }
                let now = if let Phase::Running(i) = &self.phase { *i } else { usize::MAX };
                let steps = self.steps();
                frame = frame.child(div().flex().flex_col().gap(u(6.0)).children(steps.iter().enumerate().map(|(i, label)| {
                    let state = if !running { StepState::Todo } else if i < now { StepState::Done } else if i == now { StepState::Now } else { StepState::Todo };
                    step_row(label, "", state)
                })));
                if let Phase::Failed { title, text, git } = &self.phase {
                    frame = frame.child(callout(title.clone(), text.clone(), git.clone(), c("red")));
                }
            }
            Phase::Done { title, text } => {
                frame = frame.child(div().flex().items_center().gap(u(8.0)).child(ci("check", c("green"))).child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))).child(note(text.clone(), c("txt2")));
            }
        }
        let done = matches!(self.phase, Phase::Done { .. });
        let label = match (self.kind, running) {
            (ShipKind::Create, false) => t("ship.create.btnPr"),
            (ShipKind::Create, true) => t("ship.create.creating"),
            (ShipKind::Merge, false) => t("ship.merge.btn"),
            (ShipKind::Merge, true) => t("ship.merge.merging"),
            (ShipKind::PrMerge, false) => t("ship.pr.btn"),
            (ShipKind::PrMerge, true) => t("ship.merge.merging"),
            (ShipKind::Delete, false) => t("ship.del.btn"),
            (ShipKind::Delete, true) => t("ship.del.deleting"),
        };
        let blocked = self.kind == ShipKind::Delete && self.delete_page.as_ref().is_some_and(|p| ship_sheet::delete_state(p, &[], self.delete_branch, s.locked).blocked);
        let go = button("sh-go", label, if self.kind == ShipKind::Delete { Look::Danger } else { Look::Main }).on_click(cx.listener(|this, _, window, cx| this.go(window, cx)));
        let buttons = if done {
            div().flex().justify_end().child(button("sh-done", t("ship.done"), Look::Main).on_click(|_, w, cx| layer::close_sheet(w, cx)))
        } else {
            let cancel = button("sh-cancel", t("ship.cancel"), Look::Plain).on_click(cx.listener(|this, _, window, cx| {
                this.cancel.cancel();
                layer::close_sheet(window, cx);
            }));
            div().flex().justify_end().gap(u(8.0)).child(cancel).child(if running || blocked { off(go) } else { go })
        };
        frame.child(buttons).into_any_element()
    }
}

// ---------- the chip and the note ----------

/// The chip of a worktree: its word, as the list and a terminal's header hold it.
pub fn chip(id: impl Into<ElementId>, chip: &Chip) -> Stateful<Div> {
    let color = match chip.phase {
        "merged" => c("violet"),
        "pr" => c("green"),
        "work" => c("accent"),
        "gone" | "deleted" => c("red"),
        _ => c("dim"),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(u(4.0))
        .px(u(6.0))
        .h(u(18.0))
        .rounded(u(9.0))
        .border_1()
        .border_color(color.opacity(0.6))
        .text_size(u(11.0))
        .text_color(color)
        .aria_label(chip.label.clone())
        .when(!chip.tip.is_empty(), |d| d.tooltip(orbiterm_ui::tip(chip.tip.clone())))
        .child(ci("git-branch", color))
        .child(one_line(chip.word.clone()))
}

/// The note a second AI gets: two sentences, "Open in a worktree" and "Not now". The app gives what each button does.
pub fn nudge(offer: &Offer, open: impl Fn(&mut Window, &mut App) + 'static, later: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    let (main, rest) = offer.line();
    let words = ["wtship.nudge.open", "wtship.nudge.later"].map(t);
    div()
        .flex()
        .items_center()
        .gap(u(10.0))
        .px(u(12.0))
        .py(u(6.0))
        .border_b_1()
        .border_color(hair())
        .bg(ca("accent", 0.08))
        .text_size(u(12.0))
        .child(div().flex_1().min_w_0().child(div().child(format!("{main} {rest}"))))
        .child(button("nudge-open", words[0].clone(), Look::Main).on_click(move |_, w, cx| open(w, cx)))
        .child(button("nudge-later", words[1].clone(), Look::Quiet).on_click(move |_, w, cx| later(w, cx)))
}

/// Opens the folder as a terminal in the app (what the New worktree sheet does by default).
pub fn open_in_terminal(created: &Created, _ai: &str, window: &mut Window, cx: &mut App) {
    if let Some(frame) = pages::frame(cx) {
        frame.open_terminal(std::path::Path::new(&created.open), None, window, cx);
    }
}

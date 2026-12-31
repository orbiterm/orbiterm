//! The New worktree sheet (worktree.js): asks one thing, a name, then makes the worktree next to the repo, copies what git
//! doesn't keep, and hands it to the app, which starts the AI in it.

use crate::flow::{Piece, tail};
use crate::look::{cpx, u};
use crate::parts_sheet::*;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_git::worktrees::{self, AddKind, CreateFail, Created, Describe, DescribeError, NameCheck, WorktreeEvent};
use orbiterm_model::accounts::{ClaudeAccount, ClaudeAccounts};
use crate::sheet_own;
use orbiterm_ui::hand;
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui::motion::toward;
use orbiterm_ui::{c, ca, ease, layer, line, mono, shape};
use std::rc::Rc;
use std::time::Duration;

/// So many of the choices have a key (worktree.js); the terminal has none.
const KEYS: usize = 4;
const MOD: &str = if cfg!(windows) { "Ctrl" } else { "\u{2318}" };

/// The chat the sheet was opened from: it stays as it is, the sheet only says so.
#[derive(Clone, Default)]
pub struct Moving {
    /// The app's own name for the terminal, and the chat in it.
    pub session: String,
    pub sid: String,
    /// The AI's name ("Codex") and the folder's.
    pub tool: String,
    pub folder: String,
}

/// What the sheet starts with.
#[derive(Clone, Default)]
pub struct NewOptions {
    /// A folder in the repo.
    pub dir: String,
    /// claude, codex, agy, cursor or terminal; None: the one picked last.
    pub ai: Option<String>,
    /// The Claude account the choice starts on; None: the one new terminals in the repo start with.
    pub account: Option<String>,
    pub moving: Option<Moving>,
    /// It lies over another sheet (the folder picker): "Back" leaves it, where on its own it says "Cancel".
    pub back: bool,
}

/// What the app does with the finished worktree: opens the AI (`ai`) in `created.open`, for Claude under that account (which is
/// given when there is more than one; the app remembers it when it is another than the folder's own).
pub type Opened = Rc<dyn Fn(&Created, &str, Option<&str>, &mut Window, &mut App)>;

enum Busy {
    No,
    /// Which step is under way.
    Working(usize),
    /// Made, but some files weren't copied: the user may open the AI anyway.
    Partial(Box<Created>),
    Failed(CreateFail),
}

pub struct NewWorktree {
    opts: NewOptions,
    info: Describe,
    name: Entity<InputState>,
    ai: usize,
    /// Two or more Claude accounts: which one Claude starts with.
    accounts: Vec<ClaudeAccount>,
    account: String,
    busy: Busy,
    /// What git said of a name ("there is already a branch…"), while it stands in the field.
    name_err: Option<(String, String)>,
    touched: bool,
    focus: FocusHandle,
    stops: Stops,
    scroll: ScrollHandle,
    opened: Opened,
    _subs: Vec<Subscription>,
}

/// Opens the sheet; a folder that isn't in a repo gets a note instead.
pub fn new_worktree(opts: NewOptions, opened: Opened, window: &mut Window, cx: &mut App) {
    let dir = opts.dir.clone();
    window
        .spawn(cx, async move |cx| {
            let read = cx.background_executor().spawn(async move {
                let info = worktrees::describe(&dir);
                let accounts = if ClaudeAccounts::multiple() { ClaudeAccounts::all() } else { vec![] };
                let last = ClaudeAccounts::for_new_terminal(Some(&dir)).id;
                (info, accounts, last)
            });
            let (info, accounts, last) = read.await;
            let _ = cx.update(|window, cx| match info {
                Err(DescribeError::Gone) => layer::toast(t("worktree.folderGone"), cx),
                Err(DescribeError::NotRepo) => layer::toast(t("worktree.notRepo"), cx),
                Ok(info) => {
                    let view = cx.new(|cx| NewWorktree::new(opts, info, (accounts, last), opened, window, cx));
                    let name = view.read(cx).name.clone();
                    layer::sheet_bare(view, window, cx);
                    name.update(cx, |n, cx| {
                        n.focus(window, cx);
                        n.select_all(window, cx);
                    });
                }
            });
        })
        .detach();
}

impl NewWorktree {
    fn new(opts: NewOptions, info: Describe, (accounts, last): (Vec<ClaudeAccount>, String), opened: Opened, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        name.update(cx, |n, cx| n.set_value(info.suggest.clone(), window, cx));
        let (me, win) = (cx.weak_entity(), window.window_handle());
        let subs = vec![
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.create(window, cx),
                InputEvent::Change => this.typed(window, cx),
                _ => cx.notify(),
            }),
            // Before the app's own Cmd+1…: here they pick the AI.
            cx.intercept_keystrokes(move |ev, window, cx| {
                let k = &ev.keystroke;
                let command = if cfg!(target_os = "macos") { k.modifiers.platform } else { k.modifiers.control };
                let Some(n) = k.key.parse::<usize>().ok().filter(|n| command && (1..=KEYS).contains(n)) else { return };
                if window.window_handle() == win
                    && let Some(this) = me.upgrade()
                {
                    cx.stop_propagation();
                    this.update(cx, |this, cx| this.pick_ai(n - 1, cx));
                }
            }),
        ];
        let want = opts.ai.clone().unwrap_or_else(|| info.last_ai.clone());
        let ai = worktrees::AIS.iter().position(|a| *a == want).unwrap_or(0);
        let account = opts.account.clone().filter(|a| accounts.iter().any(|x| x.id == *a)).unwrap_or(last);
        NewWorktree { opts, info, name, ai, accounts, account, busy: Busy::No, name_err: None, touched: false, focus: cx.focus_handle(), stops: Stops::default(), scroll: ScrollHandle::new(), opened, _subs: subs }
    }

    /// A space becomes "-" as it is typed, so "fix login" is fine.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.name.read(cx).value().to_string();
        if value.contains(char::is_whitespace) {
            let at = self.name.read(cx).selected_range();
            let fixed = value.replace(char::is_whitespace, "-");
            self.name.update(cx, |n, cx| {
                n.set_value(fixed, window, cx);
                let end = n.value().len();
                n.set_selected_range(at.start.min(end)..at.end.min(end), cx);
            });
        }
        self.touched = true;
        self.name_err = None;
        if matches!(self.busy, Busy::Failed(_)) {
            self.busy = Busy::No;
        }
        cx.notify();
    }

    fn free(&self) -> bool {
        matches!(self.busy, Busy::No | Busy::Failed(_))
    }

    fn pick_ai(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.free() {
            self.ai = i;
            cx.notify();
        }
    }

    fn set_busy(&mut self, busy: Busy, cx: &mut Context<Self>) {
        self.busy = busy;
        let off = !self.free();
        self.name.update(cx, |n, cx| n.set_disabled(off, cx));
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.busy, Busy::Working(_)) {
            close(window, cx);
        }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Busy::Partial(made) = &self.busy {
            let made = (**made).clone();
            return self.finish(made, window, cx);
        }
        if !self.free() || self.info.problem.is_some() {
            return;
        }
        let name = self.name.read(cx).value().to_string();
        self.touched = true;
        if !worktrees::check(&name, &self.info).is_ok() || self.name_err.is_some() {
            return cx.notify();
        }
        self.set_busy(Busy::Working(0), cx);
        window.focus(&self.focus, cx);
        let rx = worktrees::create(self.opts.dir.clone(), name, worktrees::AIS[self.ai].to_string());
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let _ = this.update_in(cx, |this, window, cx| this.event(ev, window, cx));
            }
        })
        .detach();
    }

    fn event(&mut self, ev: WorktreeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            WorktreeEvent::Step(k) => {
                // The page's steps are a polite live region.
                let name = self.name.read(cx).value().to_string();
                if let Some(s) = worktrees::steps(&self.info, &name, worktrees::AIS[self.ai], self.info.copy.len(), k, false).into_iter().nth(k) {
                    announce(s.label, Weight::Soon, cx);
                }
                self.set_busy(Busy::Working(k), cx)
            }
            WorktreeEvent::Done(Ok(made)) if made.warnings.is_empty() => self.finish(made, window, cx),
            WorktreeEvent::Done(Ok(made)) => {
                let (title, ..) = worktrees::partial_summary(&made.warnings);
                announce(title, Weight::Next, cx);
                self.set_busy(Busy::Partial(Box::new(made)), cx);
                self.focus_main(window, cx);
            }
            WorktreeEvent::Done(Err(mut f)) if matches!(f.kind, AddKind::Name | AddKind::Branch | AddKind::Folder) => {
                if f.title.is_empty() {
                    f.title = t("worktree.err.generic");
                }
                announce(f.title.clone(), Weight::Next, cx);
                self.name_err = Some((self.name.read(cx).value().to_string(), f.title));
                self.set_busy(Busy::No, cx);
                self.name.update(cx, |n, cx| {
                    n.focus(window, cx);
                    n.select_all(window, cx);
                });
            }
            WorktreeEvent::Done(Err(mut f)) => {
                if f.title.is_empty() {
                    f.title = t("worktree.err.generic");
                }
                announce(format!("{} {}", f.title, f.text), Weight::Next, cx);
                self.set_busy(Busy::Failed(f), cx);
                self.focus_main(window, cx);
            }
        }
    }

    fn focus_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let go = self.stops.find("go", cx);
        window.focus(&go, cx);
    }

    /// The worktree is there: the sheet goes, the app opens the AI in it.
    fn finish(&mut self, made: Created, window: &mut Window, cx: &mut Context<Self>) {
        let ai = worktrees::AIS[self.ai];
        let account = (ai == "claude" && !self.accounts.is_empty()).then(|| self.account.clone());
        let (opened, view) = (self.opened.clone(), cx.entity_id());
        window.defer(cx, move |window, cx| {
            layer::close_view(view, window, cx);
            opened(&made, ai, account.as_deref(), window, cx);
        });
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        match k.key.as_str() {
            "escape" => self.cancel(window, cx),
            // Back and Show in Finder are pressed by it; anywhere else it makes the worktree.
            "enter" if !self.stops.any(window) || self.stops.on("ai", window) => self.create(window, cx),
            "left" | "right" if self.stops.on("ai", window) => {
                let n = worktrees::AIS.len();
                self.pick_ai((self.ai + if k.key == "right" { 1 } else { n - 1 }) % n, cx);
            }
            "tab" => self.stops.go_round(k.modifiers.shift, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn ai_row(&mut self, off: bool, cx: &mut Context<Self>) -> Div {
        let focus = self.stops.get("ai", matches!(self.busy, Busy::No | Busy::Failed(_)), cx);
        let n = worktrees::AIS.len() as f32;
        // `.wt-thumb`: the lit ground under the picked one slides over to it.
        let thumb = toward("thumb", self.ai as f32, Duration::from_millis(220), move |at| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(at / n))
                .w(relative(1.0 / n))
                .rounded(u(6.0))
                .border_1()
                .border_color(hand::rim(0.85))
                .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.34), 0.0), linear_color_stop(ca("accent", 0.18), 1.0)))
                .shadow(vec![glow(), edge_light()])
                .into_any_element()
        });
        if hand::own() {
            let row = div().id("wt-ai").track_focus(&focus).flex().flex_wrap().gap_x(u(4.0)).gap_y(u(2.0)).when(off, |d| d.opacity(0.55));
            return row.children(worktrees::AIS.iter().enumerate().map(|(i, _)| self.ai_cell(i, off, cx))).into_div();
        }
        div()
            .id("wt-ai")
            .track_focus(&focus)
            .flex()
            .h(u(32.0))
            .p(px(2.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(hand::rim(0.18))
            .focus_visible(|s| s.border_color(c("accent-soft")))
            .bg(hand::well(0.3))
            .when(off, |d| d.opacity(0.55))
            .child(div().relative().flex().flex_1().child(thumb.curve(ease::rest).calm()).children(worktrees::AIS.iter().enumerate().map(|(i, _)| self.ai_cell(i, off, cx))))
            .into_div()
    }

    /// One of the AIs, and the terminal without one.
    fn ai_cell(&self, i: usize, off: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, on) = (worktrees::AIS[i], i == self.ai);
        let name = worktrees::ai_label(id);
        let tip = if id == "terminal" { t("worktree.ai.terminalTip") } else { tp("worktree.ai.tip", &[("ai", &name)]) };
        let cell = div().id(("ai", i)).flex().items_center().justify_center().relative().aria_label(name.clone()).child(name);
        let cell = if hand::own() {
            sheet_own::choice(cell, on, None)
        } else {
            cell.flex_1()
                .rounded(u(6.0))
                .border_1()
                .border_color(transparent_black())
                .map(|d| if on { d.text_color(c("hi")).font_weight(FontWeight(650.0)) } else { d.text_color(c("txt2")).font_weight(FontWeight::MEDIUM) })
        };
        if off {
            return cell;
        }
        with_tip(cell, &format!("{tip} ({MOD}{})", i + 1))
            .cursor(shape::pointer())
            .when(!on, |d| d.hover(|s| s.bg(hand::touch(0.07)).text_color(hand::either(c("hi"), hand::on()))))
            .on_click(cx.listener(move |this, _, _, cx| this.pick_ai(i, cx)))
    }

    /// The accounts, joined to one control as in the picker's bar.
    fn account_row(&self, off: bool, cx: &mut Context<Self>) -> Div {
        let one = |(i, a): (usize, &ClaudeAccount)| {
            let p: Vec<f32> = a.hue.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let hue: Hsla = if let [r, g, b] = p[..] { Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: 1.0 }.into() } else { c("accent") };
            let (id, on) = (a.id.clone(), a.id == self.account);
            div()
                .id(SharedString::from(format!("acct-{}", a.id)))
                .role(Role::RadioButton)
                .aria_label(a.label.clone())
                .flex()
                .items_center()
                .gap(u(5.0))
                .h(u(26.0))
                .px(u(10.0))
                .when(i > 0 && !hand::own(), |d| d.border_l_1().border_color(hand::rim(0.3)))
                .map(|d| if hand::own() { sheet_own::choice(d, on, Some(hand::letters(hue))) } else if on { d.bg(hue.opacity(0.22)).text_color(c("hi")).font_weight(FontWeight::BOLD) } else { d.text_color(c("txt2")) })
                .when(!hand::own(), |d| d.child(div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded_full().bg(hue).text_color(c("ink")).text_size(u(9.5)).line_height(u(9.5)).font_weight(FontWeight::EXTRA_BOLD).shadow(vec![BoxShadow { color: black().opacity(0.35), offset: Point::default(), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }]).child(a.initial.clone())))
                .child(a.label.clone())
                .when(!off, |d| {
                    d.cursor(shape::pointer()).on_click(cx.listener(move |this, _, _, cx| {
                        this.account = id.clone();
                        cx.notify();
                    }))
                })
        };
        let all = div().flex().flex_none().when(hand::own(), |d| d.gap(u(4.0))).rounded(u(6.0)).when(!hand::own(), |d| d.border_1().border_color(hand::rim(0.45))).overflow_hidden().children(self.accounts.iter().enumerate().map(one));
        div().flex().items_center().gap(u(10.0)).mt(u(8.0)).child(label(t("worktree.account")).mb(u(6.0))).child(all)
    }
}

/// The light round the picked AI, and the line of light inside it.
fn glow() -> BoxShadow {
    BoxShadow { color: ca("accent", 0.35), offset: Point::default(), blur_radius: cpx(12.0), spread_radius: px(0.0), inset: false }
}
fn edge_light() -> BoxShadow {
    BoxShadow { color: white().opacity(0.14), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true }
}

/// `Stateful<Div>` in a plain one, where a row of them is wanted.
trait IntoDiv {
    fn into_div(self) -> Div;
}
impl IntoDiv for Stateful<Div> {
    fn into_div(self) -> Div {
        div().child(self)
    }
}

impl Focusable for NewWorktree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl NewWorktree {
    /// Below the name: what is wrong with it, else what will be made and where.
    fn under_name(&self, name: &str, check: &NameCheck, base: &str, bad: Option<Rich>) -> AnyElement {
        let info = &self.info;
        if let Some(text) = bad {
            let text = div().flex_1().min_w_0().child(text.as_code());
            return div().flex().items_start().gap(u(6.0)).mt(u(6.4)).text_size(u(12.0)).line_height(high(12.0, 1.45)).text_color(c("red-soft")).child(art(ALERT, 14.0, c("red-soft")).mt(u(1.6))).child(text).into_any_element();
        }
        let folder = if let NameCheck::Ok { folder } = &check { folder.clone() } else { format!("{}-\u{2026}", info.repo) };
        let shown = if check.is_ok() { name } else { "\u{2026}" };
        hint(div().child(rich("worktree.hint", &[("name", shown), ("base", base)], c("txt2"))).child(tail(format!("{}/{folder}", info.parent)))).into_any_element()
    }

    /// What goes with it into the new folder, and what stays.
    fn comes_along(&self, ai: &str, base: &str) -> AnyElement {
        let info = &self.info;
        let mut lines = vec![];
        if let Some(m) = &self.opts.moving {
            let key = if worktrees::AIS[self.ai] == "terminal" { "worktree.move.terminal" } else { "worktree.move.ai" };
            lines.push(note_in(RIGHT, c("accent"), c("txt3"), rich(key, &[("ai", ai), ("tool", &m.tool), ("folder", &m.folder)], c("txt2"))));
        }
        lines.push(if info.copy.is_empty() {
            note(COPY, rich("worktree.copy.none", &[], c("txt2")).quietly(t("worktree.copy.noneHint")))
        } else {
            let text = rich("worktree.copy.line", &[("files", &worktrees::copy_names(&info.copy)), ("count", &info.copy.len().to_string())], c("txt2"));
            note(COPY, text.quietly(t(if info.include_file { "worktree.copy.listed" } else { "worktree.copy.byDefault" })))
        });
        if info.dirty > 0 {
            lines.push(note(DIRTY, rich("worktree.dirty", &[("count", &info.dirty.to_string()), ("base", base)], c("txt2"))));
        }
        notes(lines)
    }

    /// The steps while it is made and what came of it, else what is in the way.
    fn state(&self, name: &str, ai: &str, cx: &App) -> Vec<AnyElement> {
        let info = &self.info;
        let mut body = vec![];
        let list = |k: usize, partial: bool| worktrees::steps(info, name, worktrees::AIS[self.ai], info.copy.len(), k, partial).into_iter().map(|s| (s.label, s.detail, Mark::Step(s.state))).collect();
        match &self.busy {
            Busy::Working(k) => body.push(steps(list(*k, false), cx)),
            Busy::Partial(made) => {
                body.push(steps(list(1, true), cx));
                let (title, first, more) = worktrees::partial_summary(&made.warnings);
                let hand = tp("worktree.partial.hand", &[("count", &made.warnings.len().to_string()), ("ai", ai)]);
                // "api/.env: no permission": the file as code.
                let first = first.split_once(": ").map_or_else(|| plain(&first), |(file, what)| format!("<code>{}</code>: {}", plain(file), plain(what)));
                let more = if more.is_empty() { hand } else { format!("{more} {hand}") };
                body.push(call(false, ALERT, titled(&title, "").then(&format!("{first}. {}", plain(&more)))));
            }
            Busy::Failed(f) => body.push(call_said(BAD, &f.title, &f.text, f.git.clone())),
            Busy::No => {
                if let Some(p) = info.problem {
                    let (title, text) = worktrees::problem_text(p, &info.repo);
                    body.push(call_said(BAD, &title, &text, String::new()));
                }
            }
        }
        body
    }

    fn foot(&mut self, name: &str, ai: &str, check: &NameCheck, cx: &mut Context<Self>) -> AnyElement {
        let working = matches!(self.busy, Busy::Working(_));
        let foot = div().flex().items_center().justify_end().gap(u(8.0));
        let foot = if let Busy::Partial(made) = &self.busy {
            let path = made.path.clone();
            let (f1, f2) = (self.stops.get("reveal", true, cx), self.stops.get("go", true, cx));
            foot.child(btn("reveal", Btn::Glass, None, t("worktree.showInFinder"), &f1, false).on_click(cx.listener(move |_, _, window, cx| {
                cx.reveal_path(std::path::Path::new(&path));
                close(window, cx);
            })))
            .child(btn("go", Btn::Go, None, tp("worktree.openAnyway", &[("ai", ai)]), &f2, false).child(enter_key()).on_click(cx.listener(|this, _, window, cx| this.create(window, cx))))
        } else {
            let can = check.is_ok() && !working && self.info.problem.is_none() && self.name_err.as_ref().is_none_or(|(n, _)| n != name);
            let failed = matches!(self.busy, Busy::Failed(_));
            let f1 = self.stops.get("back", !working, cx);
            let f2 = self.stops.get("go", can, cx);
            let text = t(if working { "worktree.creating" } else if failed { "worktree.tryAgain" } else { "worktree.create" });
            foot.when(!working && !failed, |d| {
                d.child(keys(&[format!("{MOD}1"), format!("{MOD}{KEYS}")], t("worktree.pickAi")))
            })
            .child(btn("back", Btn::Glass, None, t(if self.opts.back { "worktree.back" } else { "worktree.cancel" }), &f1, working).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))))
            .child(
                btn("go", Btn::Go, working.then(|| button_ring(cx).into_any_element()), text, &f2, !can)
                    .when(!working, |d| d.child(enter_key()))
                    .when(can, |d| d.on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))),
            )
        };
        foot.into_any_element()
    }
}

impl Render for NewWorktree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        unzoomed(Self::draw, cx)
    }
}

impl NewWorktree {
    fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.stops.begin();
        self.name.update(cx, |n, _| n.set_editor_style(typed()));
        let typing = self.name.read(cx).focus_handle(cx);
        if self.free() {
            self.stops.add(typing.clone());
        }
        let info = self.info.clone();
        let name = self.name.read(cx).value().to_string();
        let ai = worktrees::ai_label(worktrees::AIS[self.ai]);
        let working = matches!(self.busy, Busy::Working(_));
        let off = !self.free();
        let check = worktrees::check(&name, &info);
        let base = if info.base.is_empty() { tp("worktree.commitShort", &[("short", &info.short)]) } else { info.base.clone() };
        // The empty field says nothing before it was touched.
        let bad = match (&self.name_err, &check) {
            (Some((n, text)), _) if *n == name => Some(rich_of(plain(text))),
            (_, NameCheck::Empty) if !self.touched => None,
            _ => check.message(&name).map(rich_of),
        };
        let mark = if bad.is_some() { Some(art(FIELD_BAD, 16.0, c("red"))) } else { check.is_ok().then(|| art(FIELD_OK, 16.0, c(hand::either("accent-soft", "green")))) };
        let title = t("worktree.title");
        let mut under = sub(&info.repo, &format!("\u{00b7} {}", t("worktree.from")), &[]);
        let from = if info.base.is_empty() { Piece { text: base.clone(), ..branch("") } } else { branch(&info.base) };
        under.0.extend([Piece { text: " ".into(), ..Piece::default() }, from]);
        let written = field(typing.is_focused(window), bad.is_some())
            .h(u(36.0))
            .pl(u(12.0))
            .pr(u(36.0))
            .font_family(mono())
            .text_size(u(15.0))
            .line_height(line::normal(&mono(), 15.0))
            .when(off, |d| d.opacity(0.7))
            .when(hand::characters(), |d| d.pl(u(6.0)).children(crate::own::prompt()))
            .when(hand::own(), |d| d.h(u(28.0)).text_size(u(13.0)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.name)));
        let mut body = vec![
            head(BRANCH_HEAD, title.clone(), Some(under)).into_any_element(),
            label(t("worktree.name")).mb(u(6.0)).into_any_element(),
            div().relative().child(written).children(mark.map(|m| div().absolute().right(u(10.0)).top(u(hand::either(10.0, 6.0))).child(m))).into_any_element(),
        ];
        body.push(self.under_name(&name, &check, &base, bad));
        body.push(label(t("worktree.openWith")).mt(u(16.0)).mb(u(6.0)).into_any_element());
        body.push(self.ai_row(off, cx).into_any_element());
        if !self.accounts.is_empty() && worktrees::AIS[self.ai] == "claude" {
            body.push(self.account_row(off, cx).into_any_element());
        }
        if !off {
            body.push(self.comes_along(&ai, &base));
        }
        body.extend(self.state(&name, &ai, cx));
        let foot = self.foot(&name, &ai, &check, cx);
        let this = cx.weak_entity();
        let under = crate::worktree_ui::host(cx).filter(|_| self.opts.back).and_then(|h| h.picker(window, cx));
        let place = under.map_or(Place::Alone, Place::Under);
        stage(place, card(place, &title, 464.0, working, &self.scroll, body, Some(foot), cx), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.cancel(window, cx));
        })
        .track_focus(&self.focus)
        .on_key_down(cx.listener(Self::key))
        .into_any_element()
    }
}

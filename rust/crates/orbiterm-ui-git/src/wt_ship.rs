//! The sheets of a worktree's next step (worktree-ship.js): Create a pull request, Merge, Merge PR, Delete. They read git when
//! they open, and nothing is done until a sheet's own button is pressed.

mod actions;
mod createview;
mod data;
mod deleteview;
mod mergeview;

use data::*;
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
use orbiterm_ui::announce::{Weight, announce};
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

    // ---------- doing ----------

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

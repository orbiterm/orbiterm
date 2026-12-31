//! The sheets of a worktree's next step (worktree-ship.js): Create a pull request, Merge, Merge PR, Delete. They read git when
//! they open, and nothing is done until a sheet's own button is pressed.

mod actions;
mod createview;
mod data;
mod deleteview;
mod mergeview;

use data::*;
use crate::flow::{Line, Piece, flow, lower};
use crate::look::{cpx, u};
use crate::parts_sheet::*;
use crate::sheet_own;
use crate::worktree_ui::{self as app, Asked, ShipAi};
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
use orbiterm_ui::gradient;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui::{c, ca, layer, line, mono, shape};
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
    /// The terminal whose head asked.
    from: Option<Asked>,
    data: Option<Rc<Data>>,
    phase: Phase,
    /// The pull request's title, or the message of the commit before a merge.
    line: Entity<InputState>,
    text: Entity<TextareaState>,
    /// How high its field is, and where the corner of it was taken.
    area: f32,
    pull: Option<Pixels>,
    into: String,
    menu: bool,
    /// The lines of its menu, for the arrow keys.
    rows: Vec<FocusHandle>,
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

const AREA: f32 = 84.0;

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

/// Opens one of the sheets for a worktree's folder, instead of the one its window shows; `from`: the terminal it was asked from.
pub(crate) fn open_sheet(kind: ShipKind, top: &str, from: Option<Asked>, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let open = OPEN.with(|o| o.borrow().iter().find(|(w, s)| *w == id && s.upgrade().is_some()).and_then(|(_, s)| s.upgrade()));
    if let Some(open) = open.filter(|_| layer::has_sheet(window, cx)) {
        if open.read(cx).busy() {
            return;
        }
        layer::close_view(open.entity_id(), window, cx);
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
    fn new(kind: ShipKind, top: &str, from: Option<Asked>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| InputState::new(window, cx));
        let text = cx.new(|cx| TextareaState::new(window, cx));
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
            from,
            data: None,
            phase: Phase::Load,
            line,
            text,
            area: AREA,
            pull: None,
            into: String::new(),
            menu: false,
            rows: vec![],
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
            "up" | "down" if self.menu && !self.rows.is_empty() => {
                let (n, at) = (self.rows.len(), self.rows.iter().position(|r| r.is_focused(window)).unwrap_or(0));
                window.focus(&self.rows[(at + if k.key == "down" { 1 } else { n - 1 }) % n], cx);
            }
            "enter" if self.menu => {
                if let Some(i) = self.rows.iter().position(|r| r.is_focused(window)) {
                    self.pick_into(i, window, cx);
                }
            }
            // A button is pressed by it; anywhere else it is the sheet's main thing.
            "enter" if !self.stops.any(window) => self.enter(window, cx),
            "tab" => self.stops.go_round(k.modifiers.shift, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // ---------- drawing ----------

    fn title(&self, d: &Data) -> String {
        match (self.kind, &d.s.pr) {
            (ShipKind::Create, _) => t("ship.create.title"),
            (ShipKind::Merge, _) => tp("ship.merge.title", &[("base", &d.nm(&d.s.base))]),
            (ShipKind::PrMerge, Some(pr)) => tp("ship.pr.titleN", &[("number", &pr.number.to_string())]),
            (ShipKind::PrMerge, None) => t("ship.pr.title"),
            (ShipKind::Delete, _) => tp("ship.del.title", &[("branch", &d.nm(&d.s.branch))]),
        }
    }

    fn press(cx: &Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _, window, cx| f(this, window, cx))
    }

    fn cancel_btn(&mut self, text: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = self.stops.get("close", !self.busy(), cx);
        btn("close", Btn::Glass, None, t(text), &f, self.busy()).on_click(Self::press(cx, |this, window, cx| {
            this.menu = false;
            this.cancel(window, cx)
        }))
    }

    /// The main button: what it says now and while it works.
    fn go_btn(&mut self, text: String, working: &str, kind: Btn, cx: &mut Context<Self>) -> Stateful<Div> {
        let (busy, off) = (self.busy(), self.off());
        let f = self.stops.get("go", !busy && !off, cx);
        btn("go", kind, busy.then(|| button_ring(cx).into_any_element()), if busy { t(working) } else { text }, &f, busy || off)
            // Deleting has no key where it is stopped; the others keep theirs, dimmed.
            .when(!busy && kind == Btn::Go && !(off && self.kind == ShipKind::Delete), |d| d.child(enter_key()))
            .when(!busy && !off, |d| d.on_click(Self::press(cx, Self::main)))
    }

    fn left_btn(&mut self, id: &'static str, art_of: Option<&'static str>, text: String, cx: &mut Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Div {
        let focus = self.stops.get(id, true, cx);
        let b = btn(id, Btn::Glass, art_of.map(|a| art(a, 12.8, c("txt")).into_any_element()), text, &focus, false).on_click(Self::press(cx, f));
        div().flex().flex_1().child(b)
    }
}

fn foot() -> Div {
    div().flex().items_center().justify_end().gap(u(8.0))
}

fn mark(color: Hsla, line: f32) -> Div {
    let line = BoxShadow { color, offset: Point::default(), blur_radius: px(0.0), spread_radius: cpx(line), inset: true };
    div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded_full().shadow(vec![line])
}
fn mark_ok() -> Div {
    if hand::own() {
        return div().flex_none().child(art(CHECK, 16.0, c("green")));
    }
    mark(ca("accent-soft", 0.6), 1.0).bg(ca("accent-soft", 0.18)).child(art(CHECK, 10.0, c("accent-soft")))
}
fn mark_bad() -> Div {
    if hand::own() {
        return div().flex_none().child(art(CROSS, 16.0, c("red")));
    }
    mark(ca("red", 0.6), 1.0).bg(ca("red", 0.16)).child(art(CROSS, 10.0, c("red")))
}
fn mark_none() -> Div {
    if hand::own() {
        return div().flex().flex_none().w(u(16.0)).justify_center().text_color(c("dim")).font_weight(FontWeight::BOLD).child("-");
    }
    mark(c("dim2"), 1.5)
}

impl Focusable for ShipSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShipSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        unzoomed(Self::draw, cx)
    }
}

impl ShipSheet {
    fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.stops.begin();
        let busy = self.busy();
        let loading = matches!(self.phase, Phase::Load);
        let data = self.data.clone().filter(|_| !loading);
        let title = data.as_ref().map_or_else(|| t("ship.oneMoment"), |d| self.title(d));
        let (body, foot) = match data {
            None => (vec![head(PULL, title.clone(), None).mb_0().into_any_element()], None),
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
        let under = self.from.as_ref().and_then(|f| app::host(cx)?.place(&f.session, window, cx));
        let place = under.map_or(Place::Alone, Place::Hanging);
        stage(place, card(place, &title, 496.0, busy, &self.scroll, body, foot, cx), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.cancel(window, cx));
        })
        .track_focus(&self.focus)
        .on_key_down(cx.listener(Self::key))
        .when_some(self.pull, |d, from| {
            d.on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                this.area = ((ev.position.y - from) / cpx(1.0)).clamp(AREA, 160.0);
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.pull = None;
                cx.notify();
            }))
        })
        .into_any_element()
    }
}

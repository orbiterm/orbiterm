//! What an AI does in the note that is shown: the bar at its foot, and the marks in the text.

use crate::editor::others::AiMarks;
use crate::panel::{NotePanel, face_color};
use crate::state::{self, AiHere};
use crate::trust::popover;
use crate::motion::{self, Sign};
use crate::{c, ca, glyph, pt};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_notes::ai::{Mode, mode};
use orbiterm_notes::document::AiEdit;
use orbiterm_notes::library::AiRecord;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::shape;
use parking_lot::Mutex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// A change is offered for undo this long.
const FRESH: f64 = 600_000.0;

/// The changes the user kept (or, of a friend's AI, has seen): note and time.
static KEPT: LazyLock<Mutex<HashSet<(String, u64)>>> = LazyLock::new(Mutex::default);

pub(crate) fn kept(id: &str, at: f64) -> bool {
    KEPT.lock().contains(&(id.to_owned(), at as u64))
}

/// What a friend's AI changed last, by note, for the board: when, and the words.
static FRIENDS: LazyLock<Mutex<HashMap<String, (f64, String)>>> = LazyLock::new(Mutex::default);

pub(crate) fn friend_did(id: &str) -> Option<String> {
    FRIENDS.lock().get(id).filter(|(at, _)| now_ms() - at < FRESH).map(|(_, words)| words.clone())
}

fn keep(id: &str, at: f64) {
    KEPT.lock().insert((id.to_owned(), at as u64));
}

#[derive(Default)]
pub(crate) struct Bar {
    now: Option<Now>,
    landed: Option<(u64, Instant)>,
    /// Counts the seconds while an AI works, or waits for the next word's time.
    tick: Option<Task<()>>,
    sent: Option<bool>,
}

/// One at a time; my own AI before a friend's.
#[derive(Clone)]
enum Now {
    Undone,
    Works(AiHere),
    Did(Box<AiRecord>),
    FriendWorks { whose: String, color: Hsla },
    FriendDid { edit: AiEdit, whose: String, color: Hsla },
}

fn changed(edit: &AiEdit) -> String {
    tp("notes.ai.sum.changed", &[("count", &edit.blocks.len().to_string())])
}

fn secs(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 { tp("notes.secs", &[("s", &s.to_string())]) } else { tp("notes.minsecs", &[("m", &(s / 60).to_string()), ("s", &format!("{:02}", s % 60))]) }
}

pub(crate) fn clock(at: f64) -> String {
    orbiterm_ui::fmt::time(at)
}

impl NotePanel {
    /// My own AI, while it is at work in this note.
    pub(crate) fn ai_now(&self, cx: &App) -> Option<AiHere> {
        let n = state::global(cx)?;
        n.read(cx).ai.clone().filter(|a| self.id.as_ref() == Some(&a.id))
    }

    /// Tells the others in a shared note about my AI.
    pub(crate) fn tell_ai(&mut self, cx: &mut Context<Self>) {
        let a = self.ai_now(cx);
        let waits = a.as_ref().map(|a| a.waits.is_some());
        if let Some(line) = &self.line
            && self.bar.sent != waits
        {
            line.joined.set_ai(a.map(|a| json!({ "by": a.by, "s": if a.waits.is_some() { "waiting" } else { "working" } })));
            self.bar.sent = waits;
        }
    }

    /// Looks again at what the bar is about, and marks the blocks it is about.
    pub(crate) fn look_ai(&mut self, cx: &mut Context<Self>) {
        self.tell_ai(cx);
        if matches!(self.bar.now, Some(Now::Undone)) && self.bar.tick.is_some() {
            return;
        }
        self.bar.now = self.find_now(cx);
        if let (Some(Now::FriendDid { edit, whose, .. }), Some(id)) = (&self.bar.now, &self.id) {
            let words = format!("{whose} {} · {}", changed(edit), clock(edit.at));
            let new = FRIENDS.lock().insert(id.clone(), (edit.at, words)).is_none_or(|(at, _)| at != edit.at);
            if let Some(n) = state::global(cx).filter(|_| new) {
                n.update(cx, |_, cx| cx.emit(state::NotesEvent::Board));
            }
        }
        self.marks(cx);
        self.tick(cx);
        cx.notify();
    }

    fn find_now(&self, cx: &App) -> Option<Now> {
        let id = self.id.as_deref()?;
        self.editor()?;
        if let Some(a) = self.ai_now(cx) {
            return Some(Now::Works(a));
        }
        let lib = state::library(cx)?;
        if mode() != Mode::Off
            && let Some(r) = lib.ai_tag(id).filter(|r| !kept(id, r.at))
        {
            return Some(Now::Did(Box::new(r)));
        }
        self.shared()?;
        let whose = |who: &str, by: &str| if who.is_empty() { by.to_owned() } else { tp("notes.ai.whose", &[("who", who), ("by", by)]) };
        if let Some((p, (by, _))) = self.here().iter().find_map(|p| Some((p, p.ai.as_ref()?))) {
            return Some(Now::FriendWorks { whose: whose(&p.name, by), color: p.color });
        }
        let me = state::me(cx);
        let edits = lib.with_doc(id, |d| d.ai_edits())?;
        let edit = edits.into_iter().filter(|e| Some(&e.for_account) != me.as_ref() && now_ms() - e.at < FRESH && !kept(id, e.at)).max_by(|a, b| a.at.total_cmp(&b.at))?;
        let members = self.shared()?.get("members")?.as_array()?;
        let who = members.iter().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(&edit.for_account)).and_then(|m| m.get("name")?.as_str()).unwrap_or_default();
        Some(Now::FriendDid { whose: whose(who, &edit.by), color: face_color(&edit.for_account, "", self.brief.as_ref()), edit })
    }

    fn marks(&mut self, cx: &mut Context<Self>) {
        let marks = match &self.bar.now {
            Some(Now::Did(r)) => Some((r.ids.clone(), format!("{} · {}", r.by, clock(r.at)), r.at, tp("notes.ai.changedBy", &[("by", &r.by), ("time", &clock(r.at))]))),
            Some(Now::FriendDid { edit, whose, .. }) => Some((edit.blocks.clone(), format!("{whose} · {}", clock(edit.at)), edit.at, tp("notes.ai.changedBy", &[("by", whose), ("time", &clock(edit.at))]))),
            _ => None,
        };
        // An AI that waits for a pause in the typing outlines what it will change.
        let soon = match &self.bar.now {
            Some(Now::Works(a)) if a.waits.is_some_and(|u| u > Instant::now()) && !a.blocks.is_empty() => Some((a.blocks.clone(), tp("notes.ai.willEditHere", &[("by", &a.by)]))),
            _ => None,
        };
        // The light crosses a change once, when it lands.
        let marks = marks.map(|(ids, label, at, said)| {
            let new = self.bar.landed.is_none_or(|(a, _)| a != at as u64);
            if new {
                // What main's pages put in `aria-description` of each changed block: said once, when the change lands.
                orbiterm_ui::announce::announce(said, orbiterm_ui::announce::Weight::Soon, cx);
                let old = Instant::now().checked_sub(Duration::from_secs(60)).filter(|_| now_ms() - at > 5000.0);
                self.bar.landed = Some((at as u64, old.unwrap_or_else(Instant::now)));
            }
            AiMarks { ids, soon: false, label, landed: self.bar.landed.map_or_else(Instant::now, |l| l.1) }
        });
        let marks = marks.or_else(|| soon.map(|(ids, label)| AiMarks { ids, soon: true, label, landed: Instant::now() }));
        let has = self.bar.now.is_some();
        if let Some(ed) = self.editor().cloned() {
            ed.update(cx, |e, cx| {
                e.set_marks(marks, cx);
                e.set_foot(has, cx);
            });
        }
    }

    /// Once a second while an AI works here (its time runs), once more when a change is too old to offer, else never.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let left = match &self.bar.now {
            // While it waits the ring runs out, four times a second as in the earlier page.
            Some(Now::Works(a)) if a.waits.is_some_and(|u| u > Instant::now()) => Duration::from_millis(250),
            Some(Now::Works(_)) => Duration::from_secs(1),
            Some(Now::Undone) => Duration::from_millis(1500),
            Some(Now::Did(r)) => Duration::from_millis((FRESH - (now_ms() - r.at)).max(0.0) as u64 + 50),
            Some(Now::FriendDid { edit, .. }) => Duration::from_millis((FRESH - (now_ms() - edit.at)).max(0.0) as u64 + 50),
            _ => {
                self.bar.tick = None;
                return;
            }
        };
        self.bar.tick = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |p, cx| {
                p.bar.tick = None;
                p.look_ai(cx);
            });
        }));
    }

    fn ai_undo(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(lib)) = (self.id.clone(), state::library(cx)) else { return };
        if lib.agent_undo(&id).is_err() {
            return self.look_ai(cx);
        }
        self.bar.now = Some(Now::Undone);
        self.marks(cx);
        self.tick(cx);
        cx.notify();
    }

    fn ai_keep(&mut self, cx: &mut Context<Self>) {
        let at = match &self.bar.now {
            Some(Now::Did(r)) => r.at,
            Some(Now::FriendDid { edit, .. }) => edit.at,
            _ => return,
        };
        if let Some(id) = &self.id {
            keep(id, at);
        }
        self.look_ai(cx);
        // The board's mark goes too.
        if let Some(n) = state::global(cx) {
            n.update(cx, |_, cx| cx.emit(state::NotesEvent::AiHere));
        }
    }

    fn show_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = match &self.bar.now {
            Some(Now::Did(r)) => r.ids.first().cloned(),
            Some(Now::FriendDid { edit, .. }) => edit.blocks.first().cloned(),
            _ => None,
        };
        if let (Some(b), Some(ed)) = (first, self.editor().cloned()) {
            ed.update(cx, |e, cx| e.jump_to(&b, window, cx));
        }
    }

    /// The AI as a member of the note: a spark on a molten square, its owner's colour as a dot.
    pub(crate) fn ai_face(&self, owner: Hsla, sign: Sign, side: f32, cx: &App) -> Div {
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(side))
            .rounded(pt(side * 0.3))
            .bg(linear_gradient(155.0, linear_color_stop(rgb(0xffd27a), 0.0), linear_color_stop(rgb(0xf07400), 1.0)))
            .child(svg_icon_ink(side * 0.72))
            .children(motion::mark(sign, side, (owner.h * 1000.0) as u32, cx))
            .child(div().absolute().right(pt(-3.0)).bottom(pt(-3.0)).size(pt(6.0)).rounded_full().bg(owner).border_1().border_color(c("panel")))
    }

    pub(crate) fn ai_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = self.bar.now.clone()?;
        let mine = face_color(&state::me(cx).unwrap_or_default(), "", self.brief.as_ref());
        let narrow = self.wide() < 416.0;
        let bold = |s: &str| div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(s.to_owned());
        let small = |s: String| div().flex_none().text_size(pt(11.0)).text_color(c("txt3")).child(s);
        let line = |by: &str, what: AnyElement| div().flex().min_w_0().gap(pt(4.0)).overflow_hidden().whitespace_nowrap().child(bold(by)).child(div().min_w_0().overflow_hidden().text_ellipsis().child(what));
        let row = popover()
            .id("note-ai-bar")
            .flex()
            .items_center()
            .gap(pt(8.0))
            .min_h(pt(32.0))
            .max_w_full()
            .py(pt(4.0))
            .pl(pt(6.0))
            .rounded(pt(16.0))
            .line_height(pt(15.0))
            .role(Role::Status);
        let mut text_only = true;
        let row = match &now {
            Now::Undone => row.pl(pt(14.0)).child(bold(&t("notes.ai.undone"))),
            Now::Works(a) if a.waits.is_some_and(|u| u > Instant::now()) => {
                let left = a.waits.map(|u| u.saturating_duration_since(Instant::now())).unwrap_or_default();
                row.aria_label(tp("notes.ai.isWaiting", &[("by", &a.by)])).child(self.ai_face(mine, Sign::Wait(left.as_secs_f32() / motion::WAIT.as_secs_f32()), 20.0, cx)).child(line(&a.by, t("notes.ai.waitText").into_any_element())).child(small(secs(left)))
            }
            Now::Works(a) => row
                .aria_label(tp("notes.ai.isWorking", &[("by", &a.by)]))
                .child(self.ai_face(mine, Sign::Orbit, 20.0, cx))
                .child(line(&a.by, motion::shimmer(t("notes.ai.workingHere"), "ai-shim", cx)))
                .when(!a.label.is_empty() && !narrow, |d| d.child(small(format!("{} ·", a.label))))
                .child(small(secs(a.since.elapsed()))),
            Now::Did(a) => {
                text_only = false;
                let what = match a.kind.as_str() {
                    "create" => t("notes.ai.createdThis"),
                    "pin" => t("notes.ai.pinnedThis"),
                    _ if a.sum.is_empty() => t("notes.ai.changedNote"),
                    _ => a.sum.clone(),
                };
                row.child(self.ai_face(mine, Sign::Still, 20.0, cx))
                    .child(self.lead(line(&a.by, what.into_any_element()), !a.ids.is_empty(), cx))
                    .when(!narrow, |d| d.child(small(clock(a.at))))
                    .child(btn("ai-undo", t("notes.ai.undo"), false).on_click(cx.listener(|this, _, _, cx| this.ai_undo(cx))))
                    .child(btn("ai-keep", t("notes.ai.keep"), true).on_click(cx.listener(|this, _, _, cx| this.ai_keep(cx))))
            }
            Now::FriendWorks { whose, color } => {
                row.aria_label(tp("notes.ai.friendWorking", &[("whose", whose)])).child(self.ai_face(*color, Sign::Orbit, 20.0, cx)).child(line(whose, motion::shimmer(t("notes.ai.workingHere"), "ai-shim", cx)))
            }
            Now::FriendDid { edit, whose, color } => {
                text_only = false;
                let what = changed(edit);
                row.child(self.ai_face(*color, Sign::Still, 20.0, cx))
                    .child(self.lead(line(whose, what.into_any_element()), !edit.blocks.is_empty(), cx))
                    .when(!narrow, |d| d.child(small(clock(edit.at))))
                    .child(btn("ai-ok", t("common.ok"), false).on_click(cx.listener(|this, _, _, cx| this.ai_keep(cx))))
            }
        };
        Some(
            div()
                .absolute()
                .left(pt(8.0))
                .right(pt(8.0))
                .bottom(pt(10.0))
                .flex()
                .justify_center()
                .child(row.pr(pt(if text_only { 14.0 } else { 4.0 })).backdrop(18.0, 1.5, pt(16.0)))
                .into_any_element(),
        )
    }

    /// The bar's words; a press on them goes to the change.
    fn lead(&self, line: Div, goes: bool, cx: &mut Context<Self>) -> AnyElement {
        if !goes {
            return line.into_any_element();
        }
        line.id("ai-show")
            .cursor(shape::pointer())
            .role(Role::Button)
            .aria_label(t("notes.ai.showChange"))
            .tooltip(orbiterm_ui::tip(t("notes.ai.showChange")))
            .on_click(cx.listener(|this, _, window, cx| this.show_change(window, cx)))
            .into_any_element()
    }
}

fn svg_icon_ink(side: f32) -> Svg {
    crate::panel::svg_icon(glyph::SPARK, side, c("ink"))
}

fn btn(id: &'static str, label: String, main: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(pt(24.0))
        .px(pt(12.0))
        .rounded_full()
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor(shape::pointer())
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| {
            if main {
                let glow = |a: u32, b: u32| linear_gradient(180.0, linear_color_stop(rgb(a), 0.0), linear_color_stop(rgb(b), 1.0));
                d.bg(glow(0xffb057, 0xf88008)).text_color(c("ink")).hover(move |s| s.bg(glow(0xffc277, 0xff9420)))
            } else {
                d.border_1().border_color(ca("accent", 0.38)).bg(white().opacity(0.06)).text_color(c("txt")).hover(|s| s.bg(ca("accent", 0.2)).text_color(c("hi")))
            }
        })
        .child(label)
}

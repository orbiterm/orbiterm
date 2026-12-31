//! What an AI does in the note that is shown: the bar at its foot, and the marks in the text.

use crate::editor::others::AiMarks;
use crate::panel::{NotePanel, face_color};
use crate::state::{self, AiHere};
use crate::motion::{self, Sign};
use crate::pop::popover;
use crate::{c, ca, glyph, pt};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_notes::ai::{Mode, mode};
use orbiterm_notes::document::AiEdit;
use orbiterm_notes::library::AiRecord;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape;
use parking_lot::Mutex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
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
    // A Turkish hour under ten has no zero before it in WebKit, one in Chromium.
    if orbiterm_base::i18n::lang() == "tr" && cfg!(target_os = "macos") {
        let time = orbiterm_ui::fmt::hour(at);
        return time.strip_prefix('0').unwrap_or(&time).to_owned();
    }
    orbiterm_ui::fmt::time_of_day(at)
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
            Some(Now::Did(r)) => Some(((r.ids.clone(), r.fresh.clone()), format!("{} · {}", r.by, clock(r.at)), r.at, tp("notes.ai.changedBy", &[("by", &r.by), ("time", &clock(r.at))]))),
            Some(Now::FriendDid { edit, whose, .. }) => Some(((edit.blocks.clone(), Vec::new()), format!("{whose} · {}", clock(edit.at)), edit.at, tp("notes.ai.changedBy", &[("by", whose), ("time", &clock(edit.at))]))),
            _ => None,
        };
        // An AI that waits for a pause in the typing outlines what it will change.
        let soon = match &self.bar.now {
            Some(Now::Works(a)) if a.waits.is_some_and(|u| u > Instant::now()) && !a.blocks.is_empty() => Some((a.blocks.clone(), tp("notes.ai.willEditHere", &[("by", &a.by)]))),
            _ => None,
        };
        // The light crosses a change once, when it lands.
        let marks = marks.map(|((ids, fresh), label, at, said)| {
            let new = self.bar.landed.is_none_or(|(a, _)| a != at as u64);
            if new {
                // What main's pages put in `aria-description` of each changed block: said once, when the change lands.
                orbiterm_ui::announce::announce(said, orbiterm_ui::announce::Weight::Soon, cx);
                let old = Instant::now().checked_sub(Duration::from_secs(60)).filter(|_| now_ms() - at > 5000.0);
                self.bar.landed = Some((at as u64, old.unwrap_or_else(Instant::now)));
            }
            AiMarks { ids, fresh, soon: false, label, landed: self.bar.landed.map_or_else(Instant::now, |l| l.1) }
        });
        let marks = marks.or_else(|| soon.map(|(ids, label)| AiMarks { ids, fresh: Vec::new(), soon: true, label, landed: Instant::now() }));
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
        let Some(ed) = self.editor().cloned() else { return };
        let ids = match &self.bar.now {
            Some(Now::Did(r)) => &r.ids,
            Some(Now::FriendDid { edit, .. }) => &edit.blocks,
            _ => return,
        };
        ed.update(cx, |e, cx| e.show_first(ids, window, cx));
    }

    /// The AI as a member of the note: a spark on a molten square, its owner's colour as a dot. `bar`: in the bar at the foot,
    /// not in the strip.
    pub(crate) fn ai_face(&self, owner: Hsla, sign: Sign, bar: bool, cx: &App) -> Div {
        let own = self.window_note;
        if hand::own() {
            // Its owner's colour is a line under it.
            return div()
                .relative()
                .flex()
                .flex_none()
                .mx(pt(3.0))
                .text_color(c("amber"))
                .child(glyph::sign(glyph::SPARKLE_FULL, 16.0))
                .children(motion::mark(sign, 16.0, (owner.h * 1000.0) as u32, cx))
                .child(div().absolute().left_0().right_0().bottom(pt(-3.0)).h(px(1.0)).bg(owner));
        }
        let (side, spark, dot) = if bar { (20.0, 12.0, 7.0) } else if own { (18.0, 11.0, 6.0) } else { (14.0, 9.0, 6.0) };
        let (blur, glow) = if bar { (12.0, 0.55) } else if own { (10.0, 0.6) } else { (8.0, 0.55) };
        let glow = BoxShadow::new(px(0.0), px(0.0), ca("accent", glow)).blur_radius(pt(blur));
        let around = c(if bar { "glass-top" } else { "panel" });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(side))
            .when(bar, |d| d.mx(pt(2.0)))
            .rounded(pt(side * 0.3))
            .shadow(if bar { vec![glow] } else { vec![glow, self.face_ring()] })
            .text_color(c("ink"))
            .child(img(MOLTEN.clone()).absolute().inset_0().size_full())
            .child(glyph::sign(glyph::SPARKLE_FULL, spark).relative())
            .children(motion::mark(sign, side, (owner.h * 1000.0) as u32, cx))
            .child(div().absolute().right(pt(-3.0)).bottom(pt(-3.0)).size(pt(dot)).rounded_full().bg(owner).shadow(vec![BoxShadow::new(px(0.0), px(0.0), around).spread_radius(pt(1.5))]))
    }

    pub(crate) fn ai_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = self.bar.now.clone()?;
        let mine = face_color(&state::me(cx).unwrap_or_default(), "", self.brief.as_ref());
        let narrow = self.wide() < 416.0;
        let text_only = !matches!(now, Now::Did(_) | Now::FriendDid { .. });
        let small = |s: String| div().flex_none().text_size(pt(11.0)).text_color(c("txt3")).child(s);
        // One line of text: who, then what (its space is its own).
        let line = |by: &str, what: AnyElement| {
            let by = div().flex_none().font_weight(FontWeight(650.0)).text_color(c(hand::either("hi", "amber"))).group_hover(GO, |s| s.underline()).child(by.to_owned());
            div().flex().min_w_0().overflow_hidden().whitespace_nowrap().when(narrow, |d| if text_only { d.flex_1() } else { d.flex_auto() }).child(by).child(div().min_w_0().overflow_hidden().text_ellipsis().child(what))
        };
        let says = |s: String| div().child(format!(" {s}")).into_any_element();
        let works = |cx: &mut Context<Self>| motion::shimmer(format!(" {}", t("notes.ai.workingHere")), "ai-shim", cx);
        let round = if narrow && !text_only { 14.0 } else { 16.0 };
        let row = popover(0.16)
            .id("note-ai-bar")
            .flex()
            .items_center()
            .gap(pt(8.0))
            .when(narrow, |d| d.w_full().when(!text_only, |d| d.flex_wrap().gap_y(pt(4.0))))
            .min_h(pt(32.0))
            .max_w_full()
            .py(pt(4.0))
            .pl(pt(6.0))
            .pr(pt(if text_only { 14.0 } else { 4.0 }))
            .rounded(pt(round))
            .line_height(pt(15.0))
            .role(Role::Status);
        let row = match &now {
            Now::Undone => row.child(line(&t("notes.ai.undone"), div().into_any_element())),
            Now::Works(a) if a.waits.is_some_and(|u| u > Instant::now()) => {
                let left = a.waits.map(|u| u.saturating_duration_since(Instant::now())).unwrap_or_default();
                let sign = Sign::Wait(left.as_secs_f32() / motion::WAIT.as_secs_f32());
                row.aria_label(tp("notes.ai.isWaiting", &[("by", &a.by)]))
                    .child(self.ai_face(mine, sign, true, cx))
                    .child(line(&a.by, says(t("notes.ai.waitText"))))
                    .child(small(secs(Duration::from_secs(left.as_secs_f32().ceil() as u64))))
            }
            Now::Works(a) => row
                .aria_label(tp("notes.ai.isWorking", &[("by", &a.by)]))
                .child(self.ai_face(mine, Sign::Orbit, true, cx))
                .child(line(&a.by, works(cx)))
                .when(!a.label.is_empty() && !narrow, |d| d.child(small(format!("{} ·", a.label))))
                .child(small(secs(a.since.elapsed()))),
            Now::Did(a) => {
                let what = match a.kind.as_str() {
                    "create" => t("notes.ai.createdThis"),
                    "pin" => t("notes.ai.pinnedThis"),
                    _ if a.sum.is_empty() => t("notes.ai.changedNote"),
                    _ => a.sum.clone(),
                };
                let undo = btn("ai-undo", t("notes.ai.undo"), false, narrow).on_click(cx.listener(|this, _, _, cx| this.ai_undo(cx)));
                let keep = btn("ai-keep", t("notes.ai.keep"), true, narrow).on_click(cx.listener(|this, _, _, cx| this.ai_keep(cx)));
                row.child(self.ai_face(mine, Sign::Still, true, cx))
                    .child(self.lead(line(&a.by, says(what)), !a.ids.is_empty(), cx))
                    .when(!narrow, |d| d.child(small(clock(a.at))))
                    .child(div().flex().flex_none().gap(pt(4.0)).when(narrow, |d| d.ml_auto()).child(undo).child(keep))
            }
            Now::FriendWorks { whose, color } => row.aria_label(tp("notes.ai.friendWorking", &[("whose", whose)])).child(self.ai_face(*color, Sign::Orbit, true, cx)).child(line(whose, works(cx))),
            Now::FriendDid { edit, whose, color } => {
                let ok = btn("ai-ok", t("common.ok"), false, narrow).on_click(cx.listener(|this, _, _, cx| this.ai_keep(cx)));
                row.child(self.ai_face(*color, Sign::Still, true, cx))
                    .child(self.lead(line(whose, says(changed(edit))), !edit.blocks.is_empty(), cx))
                    .when(!narrow, |d| d.child(small(clock(edit.at))))
                    .child(ok.when(narrow, |d| d.ml_auto()))
            }
        };
        if hand::own() {
            return Some(div().absolute().left(pt(8.0)).right(pt(8.0)).bottom(pt(10.0)).flex().justify_center().child(row).into_any_element());
        }
        // It comes up from a little below.
        let come = Animation::new(Duration::from_millis(360)).with_easing(crate::pop::out);
        let row = div().absolute().left(pt(8.0)).right(pt(8.0)).bottom(pt(10.0)).flex().justify_center().child(row.backdrop(18.0, 1.5, pt(round)));
        Some(row.with_animation("note-ai-bar-in", come, |d, k| d.bottom(pt(2.0 + 8.0 * k)).opacity(k)).into_any_element())
    }

    /// The bar's words; a press on them goes to the change.
    fn lead(&self, line: Div, goes: bool, cx: &mut Context<Self>) -> AnyElement {
        if !goes {
            return line.into_any_element();
        }
        line.id("ai-show")
            .group(GO)
            .cursor(shape::pointer())
            .role(Role::Button)
            .aria_label(t("notes.ai.showChange"))
            .tooltip(orbiterm_ui::tip(t("notes.ai.showChange")))
            .on_click(cx.listener(|this, _, window, cx| this.show_change(window, cx)))
            .into_any_element()
    }
}

/// The bar's words that can be pressed.
const GO: &str = "ai-go";

/// `--np-molten` on a square with corners of 30 %: the colours along css's 155 degrees.
static MOLTEN: LazyLock<Arc<Image>> = LazyLock::new(|| {
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="60"><defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="13.15" y1="-6.13" x2="46.85" y2="66.13"><stop offset="0" stop-color="#ffe08a"/><stop offset=".28" stop-color="#ffb057"/><stop offset=".62" stop-color="#f88008"/><stop offset="1" stop-color="#b83c00"/></linearGradient></defs><rect width="60" height="60" rx="18" fill="url(#g)"/></svg>"##;
    Arc::new(Image::from_bytes(ImageFormat::Svg, SVG.into()))
});

fn btn(id: &'static str, label: String, main: bool, narrow: bool) -> Stateful<Div> {
    let inset = |y: f32, color: Hsla, spread: f32| vec![BoxShadow::new(px(0.0), px(y), color).spread_radius(px(spread)).inset()];
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(pt(24.0))
        .px(pt(if narrow { 10.0 } else { 12.0 }))
        .rounded_full()
        .whitespace_nowrap()
        .font_weight(FontWeight(650.0))
        .cursor(shape::pointer())
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| {
            if hand::own() {
                let d = d.border_1().border_color(transparent_black()).font_weight(FontWeight::BOLD).text_color(c("txt2"));
                return if main { d.as_main_key().hover(|s| s.as_main_key_over()) } else { d.as_key().hover(|s| s.as_key_over()) };
            }
            if main {
                let glow = |a: u32, b: u32| linear_gradient(180.0, linear_color_stop(rgb(a), 0.0), linear_color_stop(rgb(b), 1.0));
                d.bg(glow(0xffb057, 0xf88008)).shadow(inset(1.0, rgba(0xfff3_cf80).into(), 0.0)).text_color(c("ink")).hover(move |s| s.bg(glow(0xffc277, 0xff9420)))
            } else {
                d.bg(rgba(0xfff4_e612)).shadow(inset(0.0, ca("accent", 0.38), 1.0)).text_color(c("txt")).hover(|s| s.bg(ca("accent", 0.2)).text_color(c("hi")))
            }
        })
        .child(label)
}

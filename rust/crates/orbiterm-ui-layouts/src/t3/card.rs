//! One card of the Inbox, and the slim row a settled or sleeping one is (`mods/t3-inbox/row-view.js`).

use super::pops::Pop;
use super::T3;
use crate::look::{self, Words, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_model::inbox::{self, Card, Kind, State, Wants};
use orbiterm_ui::shape::pointer;

/// How long ago, as their cards say it.
fn ago(at: f64, now: f64) -> String {
    let minutes = ((now - at) / 60_000.0).max(0.0) as i64;
    match minutes {
        0 => t("t3.ago.now"),
        1..60 => some("t3.ago.m", minutes),
        60..1440 => some("t3.ago.h", minutes / 60),
        _ => some("t3.ago.d", minutes / 1440),
    }
}

/// A number with its unit, as the language writes it.
fn some(key: &str, n: i64) -> String {
    tp(key, &[("n", &n.to_string())])
}

/// How long a run takes so far: "12s", "4m", "1h 5m".
pub(crate) fn took(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0) as i64;
    match s {
        0..60 => format!("{s}{}", t("app.unit.s")),
        60..3600 => some("t3.ago.m", s / 60),
        _ => format!("{} {}", some("t3.ago.h", s / 3600), some("t3.ago.m", s % 3600 / 60)),
    }
}

/// How long a sleeper has left: "5m", "3h", "2d", each rounded up.
fn left(until: f64, now: f64) -> String {
    let minutes = ((until - now) / 60_000.0).ceil().max(1.0) as i64;
    match minutes {
        0..60 => some("t3.ago.m", minutes),
        60..1440 => some("t3.ago.h", (minutes + 59) / 60),
        _ => some("t3.ago.d", (minutes + 1439) / 1440),
    }
}

/// A small button on a card: an icon and maybe a word.
fn chip(id: impl Into<ElementId>, icon: &'static str, size: f32, label: Option<String>, tip: String) -> Stateful<Div> {
    let (hover, _) = look::lights(look::On::Card);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(u(20.0))
        .px(u(if label.is_some() { 6.0 } else { 3.0 }))
        .gap(u(4.0))
        .rounded(u(6.0))
        .words(12.0, 16.0)
        .text_color(ink("muted"))
        .cursor(pointer())
        .role(Role::Button)
        .aria_label(tip.clone())
        .tooltip(look::tip(tip))
        .hover(move |s| s.bg(hover).text_color(ink("foreground")))
        .child(ic(icon, size, ink("muted")))
        .children(label)
}

impl T3 {
    /// What a card says in its corner: its state, or since when it rests.
    fn corner(&self, card: &Card, woke: bool, now: f64) -> Div {
        let row = div().flex().flex_none().items_center().justify_end().h(u(20.0)).min_w(u(32.0)).gap(u(4.0));
        let color = look::state_ink(card.state);
        match card.state {
            State::Working => row.text_color(color).child(ic(lucide::CIRCLE_DASHED, 16.0, color)).child(t("t3.state.working")).child(div().font_family(orbiterm_ui::sysmono()).child(took(now - card.begun))),
            State::Blocked | State::Failed => {
                // As theirs: what it wants in a word, and "Needs you" when it didn't say.
                let says = t(match (card.state, card.attention.as_deref().map(inbox::wants)) {
                    (State::Failed, _) => "t3.state.failed",
                    (_, Some(Wants::Approval)) => "t3.state.approval",
                    (_, Some(Wants::Answer)) => "t3.state.input",
                    _ => "t3.state.blocked",
                });
                row.text_color(color).children(look::status_mark(card.state, 16.0)).child(div().max_w(u(120.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(says))
            }
            _ if woke => row.text_color(ink("accent")).child(ic(lucide::ALARM_CLOCK, 16.0, ink("accent"))).child(t("t3.state.woke")),
            State::Done => row.text_color(color).child(ic(lucide::CIRCLE_CHECK, 16.0, color)).child(t("t3.state.done")),
            State::Idle => row.children((card.since > 0.0).then(|| ago(card.since, now))),
        }
    }

    pub(crate) fn card(&self, card: &Card, viewed: bool, now: f64, cx: &mut Context<Self>) -> AnyElement {
        let group = SharedString::from(format!("t3-card-{}", card.id));
        let woke = self.kept.naps.get(&card.id).is_some_and(|until| *until <= now);
        let leads = viewed || woke || matches!(card.state, State::Blocked | State::Failed | State::Done);
        let quiet = card.state == State::Working && !viewed && !woke;
        let pinned = self.kept.pinned(&card.id);
        let (open, menu, settle, snooze) = (card.clone(), card.id.clone(), card.id.clone(), card.id.clone());
        let tools = div()
            .absolute()
            .top_0()
            .right_0()
            .flex()
            .items_center()
            .h(u(20.0))
            .gap(u(2.0))
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .child(chip("t3-snooze", lucide::CLOCK, 14.0, None, t("t3.snooze")).on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.pop = Some(Pop::Snooze(snooze.clone(), ev.position()));
                cx.notify();
            })))
            .child(chip("t3-settle", lucide::CHECK, 14.0, Some(t("t3.settle")), t("t3.settle.tip")).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.settle(&settle, window, cx);
            })));
        let title = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(ink(if leads { "foreground" } else { "muted" })).group_hover(group.clone(), |s| s.text_color(ink("foreground"))).when(leads, |d| d.font_weight(FontWeight::MEDIUM)).child(card.title.clone());
        div()
            .id(SharedString::from(format!("t3-card:{}", card.id)))
            .group(group.clone())
            .flex()
            .flex_col()
            .flex_none()
            .p(u(8.0))
            .rounded(u(6.0))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(format!("{}, {}", card.title, card.space_name))
            .when(viewed, |d| d.bg(ink("selected")))
            .when(quiet, |d| d.opacity(0.7))
            .hover(move |s| if viewed { s } else { s.bg(ink("hover")).opacity(1.0) })
            .on_click(cx.listener(move |this, _, window, cx| this.open(&open, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.pop = Some(Pop::Card(menu.clone(), ev.position));
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(u(20.0))
                    .gap(u(6.0))
                    .words(12.0, 16.0)
                    .text_color(ink("dim"))
                    .child(look::space_mark(&card.space_name, 16.0))
                    .children(pinned.then(|| ic(lucide::PIN, 12.0, ink("dim"))))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(card.space_name.clone()))
                    .child(self.corner(card, woke, now).group_hover(group, |s| s.invisible()))
                    .child(tools),
            )
            .child(div().flex().items_center().h(u(20.0)).mt(u(4.0)).gap(u(6.0)).child(title).child(div().flex_none().opacity(0.6).child(look::program_mark(&card.program, 14.0, ink("muted")))))
            .children((!card.branch.is_empty()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .h(u(16.0))
                    .mt(u(2.0))
                    .gap(u(6.0))
                    .words(12.0, 16.0)
                    .text_color(ink("dim"))
                    .children(card.worktree.then(|| ic(lucide::FOLDER_GIT_2, 14.0, ink("muted"))))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(card.branch.clone()))
            }))
            .into_any_element()
    }

    /// A settled or sleeping card: one line. `until`: when the sleeper wakes.
    pub(crate) fn slim(&self, card: &Card, at: f64, until: Option<f64>, now: f64, cx: &mut Context<Self>) -> AnyElement {
        let group = SharedString::from(format!("t3-slim-{}", card.id));
        let (open, menu, back) = (card.clone(), card.id.clone(), card.id.clone());
        let time = match until {
            Some(until) => div().flex().items_center().gap(u(4.0)).text_color(ink("accent")).child(ic(lucide::ALARM_CLOCK, 12.0, ink("accent"))).child(left(until, now)),
            None => div().children((at > 0.0).then(|| ago(at, now))),
        };
        let undo = match (until, card.kind) {
            (Some(_), _) => Some((lucide::ALARM_CLOCK_OFF, 12.0, t("t3.wake"))),
            (None, Kind::Saved) => None,
            (None, _) => Some((lucide::UNDO, 14.0, t("t3.unsettle"))),
        };
        let undo = undo.map(|(icon, size, tip)| {
            chip("t3-back", icon, size, None, tip).h(u(24.0)).px(u(6.0)).absolute().right_0().top(u(-4.0)).bg(ink("chrome")).invisible().group_hover(group.clone(), |s| s.visible()).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let id = back.clone();
                let sleeping = this.kept.naps.contains_key(&id);
                this.put(t(if sleeping { "t3.woken" } else { "t3.unsettled" }), cx, move |k| if sleeping { k.wake(&id) } else { k.unsettle(&id) });
            }))
        });
        div()
            .id(SharedString::from(format!("t3-slim:{}", card.id)))
            .group(group)
            .flex()
            .flex_none()
            .items_center()
            .h(u(36.0))
            .px(u(8.0))
            .gap(u(10.0))
            .rounded(u(6.0))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(card.title.clone())
            .hover(|s| s.bg(ink("hover")))
            .on_click(cx.listener(move |this, _, window, cx| this.open(&open, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.pop = Some(Pop::Card(menu.clone(), ev.position));
                cx.notify();
            }))
            .child(look::space_mark(&card.space_name, 16.0).opacity(0.4))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(ink("muted")).child(card.title.clone()))
            .child(div().relative().flex_none().words(12.0, 16.0).text_color(ink("dim")).child(time).children(undo))
            .into_any_element()
    }
}

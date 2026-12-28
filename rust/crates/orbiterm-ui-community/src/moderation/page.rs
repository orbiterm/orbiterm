//! The page of one person's moderation (a tab of its own), and the two controls a profile page wears: the mode's switch and
//! the admin's own shield.

use super::console::{Changed, Console};
use super::mode::{Mode, ModeEvent};
use super::parts::*;
use super::words::{text, tp};
use crate::common::{self, Load};
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::profile;
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::online;
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, em, icon, icons, layer, tip};
use serde_json::{Value, json};

/// The mode's switch, for the top row of a profile page: the plate, "Moderation", and the toggle. After the idle limit closed
/// the mode it says so.
pub fn mode_switch(mode: &Entity<Mode>, cx: &App) -> Div {
    let m = mode.read(cx);
    let (on, timed_out) = (m.on, m.timed_out);
    let label = text(if on { "admin.mode.on" } else { "admin.mode" });
    let tip_text = text(if on { "admin.mode.off.tip" } else { "admin.mode.tip" });
    let mode = mode.clone();
    div()
        .flex()
        .items_center()
        .gap(rem(0.5))
        .when(timed_out && !on, |d| d.child(div().px(rem(0.25)).text_color(c("txt3")).text_size(fs(12.0)).whitespace_nowrap().child(text("admin.mode.timedOut"))))
        .child(
            div()
                .id("mode-switch")
                .flex()
                .flex_none()
                .items_center()
                .gap(rem(0.5))
                .h(rem(2.0))
                .pl(rem(0.625))
                .pr(rem(0.5))
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .role(Role::Switch)
                .aria_label(label.clone())
                .tooltip(tip(tip_text))
                .map(|d| {
                    if on {
                        d.bg(bg()).text_color(cream(1.0)).border_1().border_color(orange().opacity(0.75))
                    } else {
                        d.bg(ca("accent", 0.1)).text_color(c("txt2")).border_1().border_color(orbiterm_ui::hair()).hover(|s| s.text_color(c("hi")))
                    }
                })
                .child(plate(0.875, 9.0))
                .child(label)
                .child(toggle(on))
                .on_click(move |_, _, cx| {
                    mode.update(cx, |m, cx| if m.on { m.turn_off(false, cx) } else { m.turn_on(cx) });
                }),
        )
}

/// The little switch of the console's colours.
fn toggle(on: bool) -> Div {
    div()
        .relative()
        .flex_none()
        .w(rem(2.0))
        .h(rem(1.125))
        .rounded_full()
        .bg(if on { orange() } else { black().opacity(0.5) })
        .border_1()
        .border_color(if on { orange() } else { cream(0.46) })
        .child(div().absolute().top(rem(0.1)).left(if on { rem(0.95) } else { rem(0.15) }).size(rem(0.75)).rounded_full().bg(if on { ink() } else { txt3() }))
}

/// Your own admin shield: a switch in its own row (it only touches you, and the switch is its own way back).
pub struct OwnShield {
    pub on: bool,
    busy: bool,
}

impl OwnShield {
    /// `on`: `me.adminShield` of the social snapshot.
    pub fn new(on: bool) -> Self {
        OwnShield { on, busy: false }
    }

    fn flip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let want = !self.on;
        let task = online::ask(cx, move |c| c.call("PUT", "v1/social/admin/shield", Some(&json!({ "on": want }))));
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match &r {
                    Ok(v) => this.on = v.get("adminShield").and_then(Value::as_bool).unwrap_or(want),
                    Err(e) => layer::toast_error(common::error_text(&e.code), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for OwnShield {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.on;
        let state = tp(if on { "admin.shield.isOn" } else { "admin.shield.isOff" }, &[]);
        div()
            .id("own-shield")
            .flex()
            .items_center()
            .gap(rem(0.625))
            .px(rem(0.75))
            .py(rem(0.5))
            .rounded(rem(0.5))
            .bg(bg())
            .border_1()
            .border_color(if on { orange().opacity(0.6) } else { line() })
            .text_color(cream(1.0))
            .font_family(sans())
            .text_size(fs(13.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(rem(2.0))
                    .rounded(rem(0.375))
                    .bg(if on { orange().opacity(0.14) } else { cream(0.14) })
                    .border_1()
                    .border_color(if on { orange().opacity(0.32) } else { cream(0.32) })
                    .child(icon(SHIELD, 1.28, if on { orange() } else { cream(1.0) })),
            )
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(text("admin.shield"))).child(div().text_color(txt3()).text_size(fs(12.0)).child(state.clone())))
            .child(
                div()
                    .id("own-shield-switch")
                    .flex_none()
                    .cursor_pointer()
                    .p(rem(0.5))
                    .role(Role::Switch)
                    .aria_label(format!("{}: {state}", text("admin.shield")))
                    .tooltip(tip(text("admin.shield.tip")))
                    .when(self.busy, |d| d.opacity(0.5))
                    .child(toggle(on))
                    .on_click(cx.listener(|this, _, window, cx| this.flip(window, cx))),
            )
    }
}

const KEY: &str = "moderation:";

/// Opens one person's moderation in a tab: their profile as an admin sees it, with the switch and the console.
pub fn open(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    pages::show(format!("{KEY}{id}"), window, cx, move |window, cx| cx.new(|cx| ModerationPage::new(&id, window, cx)));
}

pub struct ModerationPage {
    id: String,
    prof: Load<Value>,
    /// The social snapshot's `me`: whether this is an admin, and their own shield.
    me: Option<Value>,
    mode: Entity<Mode>,
    console: Option<Entity<Console>>,
    own: Option<Entity<OwnShield>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Focusable for ModerationPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for ModerationPage {
    fn title(&self, _: &App) -> SharedString {
        let name = self.prof.ready().map(|p| common::s(p, "name")).filter(|n| !n.is_empty());
        match name {
            Some(n) => format!("{} · {n}", text("admin.mode")).into(),
            None => text("admin.mode").into(),
        }
    }

    fn icon(&self) -> &'static str {
        SHIELD
    }
}

impl ModerationPage {
    pub fn new(id: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mode = Mode::global(cx);
        let subs = vec![cx.subscribe(&mode, |_, _, _: &ModeEvent, cx| cx.notify())];
        let mut this = ModerationPage { id: id.to_owned(), prof: Load::Loading, me: None, mode, console: None, own: None, scroll: ScrollHandle::new(), focus: cx.focus_handle(), _subs: subs };
        this.load(window, cx);
        this
    }

    /// A page with its answers already in (what a picture of it is made from).
    pub fn with(id: &str, prof: Value, snapshot: Value, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mode = Mode::global(cx);
        let subs = vec![cx.subscribe(&mode, |_, _, _: &ModeEvent, cx| cx.notify())];
        let mut this = ModerationPage { id: id.to_owned(), prof: Load::Loading, me: None, mode, console: None, own: None, scroll: ScrollHandle::new(), focus: cx.focus_handle(), _subs: subs };
        this.loaded(Ok(prof), Some(snapshot), window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let who = online::ask(cx, move |c| profile::of(c, &id));
        let snap = online::ask(cx, orbiterm_cloud::social::snapshot);
        cx.spawn_in(window, async move |this, cx| {
            let (who, snap) = (who.await, snap.await);
            let _ = this.update_in(cx, |this, window, cx| this.loaded(who.map_err(|e| e.code), snap.ok(), window, cx));
        })
        .detach();
    }

    fn loaded(&mut self, who: Result<Value, String>, snap: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(me) = snap.as_ref().and_then(|s| s.get("me")).cloned() {
            let shield = me.get("adminShield").and_then(Value::as_bool).unwrap_or(false);
            match &self.own {
                Some(o) => o.update(cx, |o, _| o.on = shield),
                None => self.own = Some(cx.new(|_| OwnShield::new(shield))),
            }
            self.me = Some(me);
        }
        match who {
            Err(code) => self.prof = Load::Failed(code),
            Ok(p) => {
                match &self.console {
                    Some(con) => con.update(cx, |c, cx| c.set_profile(Some(p.clone()), cx)),
                    None => {
                        let (id, name, tag) = (self.id.clone(), common::s(&p, "name"), common::int(&p, "tag"));
                        let con = cx.new(|cx| Console::new(&id, &name, tag, Some(p.clone()), window, cx));
                        self._subs.push(cx.subscribe_in(&con, window, |this: &mut Self, _, _: &Changed, window, cx| this.load(window, cx)));
                        self.console = Some(con);
                    }
                }
                self.prof = Load::Ready(p);
            }
        }
        cx.notify();
    }

    fn admin(&self) -> bool {
        self.me.as_ref().and_then(|m| m.get("admin")).and_then(Value::as_bool) == Some(true)
    }
}

impl Render for ModerationPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (outer, inner) = controls::column("moderation-page", &self.scroll, 84.0);
        let mut col = inner.pt(em(1.5)).flex().flex_col().gap(em(1.0));
        let name = self.prof.ready().map(|p| common::s(p, "name")).unwrap_or_default();
        let tag = self.prof.ready().map(|p| common::tag(common::int(p, "tag"))).unwrap_or_default();
        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(1.0))
                .child(div().flex().items_baseline().gap(em(0.5)).min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.3)).child(name)).child(div().text_color(c("txt3")).child(tag)))
                .when(self.admin(), |d| d.child(mode_switch(&self.mode, cx))),
        );
        match &self.prof {
            Load::Loading => col = col.child(div().text_color(c("txt3")).child(orbiterm_base::t("common.loading"))),
            Load::Failed(code) => {
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(0.8))
                        .child(div().text_color(c("red")).child(common::error_text(code)))
                        .child(controls::button("moderation-retry", orbiterm_base::t("common.retry"), Look::Plain).on_click(cx.listener(|this, _, window, cx| {
                            this.prof = Load::Loading;
                            this.load(window, cx);
                            cx.notify();
                        }))),
                )
            }
            Load::Ready(_) if !self.admin() => col = col.child(div().text_color(c("txt3")).child(text("admin.noView"))),
            Load::Ready(_) => {
                if self.mode.read(cx).on {
                    if let Some(con) = &self.console {
                        col = col.child(con.clone());
                    }
                } else {
                    col = col.child(div().flex().items_center().gap(em(0.6)).text_color(c("txt3")).child(icon(icons::TICK, 1.1, c("txt3"))).child(text("admin.mode.tip")));
                }
                if let Some(own) = &self.own {
                    col = col.child(own.clone());
                }
            }
        }
        outer.child(col)
    }
}

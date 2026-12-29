//! The console: what an admin knows about a person and the three things an admin can do, drawn over a profile while
//! moderation mode is on. Every action goes to the API as soon as it is confirmed; the heavy one (a 7 day rocket ban) needs a
//! one second press-and-hold (the keyboard, and a click without a pointer, asks once instead).

mod rows;

mod form;

use form::*;
use super::{Mode, ModeEvent};
use super::parts::*;
use super::words::{self, text, tp};
use crate::common::{self, arrive, read_font, upper};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::now_ms;
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::social;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::{icon, layer, mono, shape, tip};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_millis(1100);
const REASON_MAX: usize = 300;
const COOLS: [u32; 3] = [10, 30, 60];

/// The curbs of a person changed on the server: the host may read the profile again.
pub struct Changed;

impl EventEmitter<Changed> for Console {}

#[derive(Clone, Copy, PartialEq)]
enum Fresh {
    None,
    Log,
    Curb(Kind),
}

/// The open form: what it is for, how long, how often, and whether the keyboard's one question is up.
#[derive(Clone, Copy)]
struct Form {
    act: Kind,
    dur: Dur,
    cool: u32,
    kb: bool,
}

#[derive(Clone)]
enum Job {
    Give { kind: Kind, dur: Dur, cool: Option<u32>, reason: Option<String> },
    Lift(Kind),
}

pub struct Console {
    id: String,
    name: String,
    tag: String,
    /// What the API said of the person; None while it is on its way.
    prof: Option<Value>,
    mode: Entity<Mode>,
    form: Option<Form>,
    reason: Entity<InputState>,
    fresh: Fresh,
    /// The press on the heavy button: since when, and how far (0 to 1).
    hold: Option<(Instant, u64)>,
    progress: f32,
    hold_gen: u64,
    just_held: bool,
    /// 0: two columns, 1: one, 2: a very narrow one (the page's 46rem and 30rem).
    tier: u8,
    durs: FocusHandle,
    cools: FocusHandle,
    focus: FocusHandle,
    /// The three tiles, the give / hold button and the keyboard's "cancel": where the keys go back to when a form closes or asks.
    tiles: [FocusHandle; 3],
    go: FocusHandle,
    kb_no: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Focusable for Console {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Console {
    /// `prof`: the answer of `v1/social/profile/<id>`, which holds `adminView` for an admin; None while it loads.
    pub fn new(id: &str, name: &str, tag: i64, prof: Option<Value>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mode = Mode::global(cx);
        let reason = cx.new(|cx| InputState::new(window, cx));
        // A profile just opened: "turned itself off" belonged to the one before.
        mode.update(cx, |m, _| m.timed_out = false);
        let mut subs = vec![
            cx.subscribe(&mode, |this: &mut Self, _, _: &ModeEvent, cx| {
                this.form = None;
                cx.notify();
            }),
            cx.observe(&mode, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.mode.update(cx, |m, cx| m.check(cx));
                }
            }),
            cx.subscribe_in(&reason, window, |this: &mut Self, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let v = input.read(cx).value().to_string();
                    if v.chars().count() > REASON_MAX {
                        let cut: String = v.chars().take(REASON_MAX).collect();
                        input.update(cx, |s, cx| s.set_value(cut, window, cx));
                    }
                    this.touch(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                _ => {}
            }),
        ];
        // The line to the server gone or back greys or frees the tiles.
        if let Some(online) = Online::global(cx) {
            let mut was = offline(cx);
            subs.push(cx.subscribe(&online, move |_, _, event: &OnlineEvent, cx| {
                if matches!(event, OnlineEvent::State) && offline(cx) != was {
                    was = !was;
                    cx.notify();
                }
            }));
        }
        Console {
            id: id.to_owned(),
            name: name.to_owned(),
            tag: common::tag(tag),
            prof,
            mode,
            form: None,
            reason,
            fresh: Fresh::None,
            hold: None,
            progress: 0.0,
            hold_gen: 0,
            just_held: false,
            tier: 0,
            durs: cx.focus_handle(),
            cools: cx.focus_handle(),
            focus: cx.focus_handle(),
            tiles: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            go: cx.focus_handle(),
            kb_no: cx.focus_handle(),
            _subs: subs,
        }
    }

    /// The profile came in (or came again): what is on screen follows it, an open form stays.
    pub fn set_profile(&mut self, prof: Option<Value>, cx: &mut Context<Self>) {
        self.prof = prof;
        cx.notify();
    }

    fn touch(&mut self, cx: &mut Context<Self>) {
        self.mode.update(cx, |m, cx| m.touch(cx));
    }

    fn view(&self) -> Option<&Value> {
        self.prof.as_ref()?.get("adminView").filter(|v| v.is_object())
    }

    fn curb(&self, k: Kind) -> Option<&Value> {
        self.view()?.pointer(&format!("/curbs/{}", k.id())).filter(|v| v.is_object())
    }

    fn other_admin(&self) -> bool {
        let p = self.prof.as_ref();
        p.and_then(|p| p.get("admin")).and_then(Value::as_bool) == Some(true) || self.view().and_then(|v| v.get("admin")).and_then(Value::as_bool) == Some(true)
    }

    fn sending(&self, cx: &App) -> bool {
        self.mode.read(cx).sending
    }

    // ---------- doing ----------

    /// Esc closes an open form first: true when it did; the keys go back to its tile.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(f) = self.form.take() {
            self.back(f.act, window, cx);
            cx.notify();
            true
        } else {
            false
        }
    }

    /// The keys go back to a curb's tile: what they were on is gone (its form), and without this they would stop working.
    fn back(&self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.tiles[kind as usize], cx);
    }

    fn open_form(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.touch(cx);
        self.form = if self.form.is_some_and(|f| f.act == kind) { None } else { Some(Form { act: kind, dur: Dur::default_for(kind), cool: 60, kb: false }) };
        self.reason.update(cx, |s, cx| s.set_value("", window, cx));
        self.back(kind, window, cx);
        cx.notify();
    }

    fn reason_text(&self, cx: &App) -> String {
        self.reason.read(cx).value().to_string()
    }

    /// Enter in the field: the heavy tier asks once (no holding on a keyboard); the others give.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.form else { return };
        self.touch(cx);
        if f.act != Kind::Shield && self.reason_text(cx).trim().is_empty() {
            return self.reason.update(cx, |s, cx| s.focus(window, cx));
        }
        if heavy(f) {
            self.form = Some(Form { kb: true, ..f });
            // The question's cancel has the keys, so a stray Enter doesn't give.
            window.focus(&self.kb_no, cx);
            cx.notify();
        } else {
            self.commit(window, cx);
        }
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.form else { return };
        if self.sending(cx) {
            return;
        }
        let reason = self.reason_text(cx).trim().to_owned();
        if f.act != Kind::Shield && reason.is_empty() {
            return self.reason.update(cx, |s, cx| s.focus(window, cx));
        }
        self.touch(cx);
        self.form = Some(Form { kb: false, ..f });
        let job = Job::Give { kind: f.act, dur: f.dur, cool: (f.act == Kind::Slow).then_some(f.cool), reason: (f.act != Kind::Shield).then_some(reason) };
        self.send(job, window, cx);
    }

    fn what_of(kind: Kind, dur: Dur) -> String {
        format!("{} {}", words::dur_name(dur), words::kind_lower(kind))
    }

    fn send(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending(cx) {
            return;
        }
        let mode = self.mode.clone();
        mode.update(cx, |m, cx| m.set_sending(true, cx));
        let (id, j) = (self.id.clone(), job.clone());
        let task = online::ask(cx, move |client| match j {
            Job::Give { kind, dur, cool, reason } => social::admin_curb(client, &id, kind.id(), dur.minutes(), cool, reason.as_deref()),
            Job::Lift(k) => social::admin_lift(client, &id, k.id()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            // Also when this console is gone by now: the answer is then only said.
            mode.update(cx, |m, cx| m.set_sending(false, cx));
            let said = match (&r, &job) {
                (Err(e), Job::Lift(_)) => common::error_text(&e.code),
                (Err(e), Job::Give { kind, dur, .. }) => tp("admin.failed", &[("what", &Self::what_of(*kind, *dur)), ("why", &common::error_text(&e.code))]),
                (Ok(_), Job::Lift(k)) => tp("admin.lifted", &[("what", &words::kind_name(*k))]),
                (Ok(_), Job::Give { kind, dur, .. }) => tp("admin.done", &[("what", &text(&format!("admin.done.{}", kind.id()))), ("dur", &words::dur_name(*dur))]),
            };
            if r.is_ok() {
                let _ = this.update_in(cx, |this, window, cx| this.sent(&job, window, cx));
            }
            cx.update(|_, cx| if r.is_ok() { layer::toast(said, cx) } else { layer::toast_error(said, cx) })
        })
        .detach_and_log_err(cx);
    }

    fn sent(&mut self, job: &Job, window: &mut Window, cx: &mut Context<Self>) {
        let me = Online::global(cx).and_then(|o| o.read(cx).state.hacker_name.clone()).unwrap_or_default();
        if let Some(av) = self.prof.as_mut().and_then(|p| p.get_mut("adminView")).and_then(Value::as_object_mut) {
            let entry = match job {
                Job::Lift(k) => {
                    if let Some(curbs) = av.get_mut("curbs").and_then(Value::as_object_mut) {
                        curbs.remove(k.id());
                    }
                    json!({ "at": iso_now(), "fresh": true, "action": "attack_lift", "note": null, "detail": { "kind": k.id() }, "by": { "name": me } })
                }
                Job::Give { kind, dur, cool, reason } => {
                    let now = now_ms();
                    let curb = json!({ "kind": kind.id(), "endsAt": now + dur.minutes() as f64 * 60_000.0, "createdAt": now, "reason": reason, "cooldownMin": cool });
                    let curbs = av.entry("curbs").or_insert_with(|| json!({}));
                    if let Some(o) = curbs.as_object_mut() {
                        o.insert(kind.id().to_owned(), curb);
                    }
                    json!({ "at": iso_now(), "fresh": true, "action": format!("attack_{}", kind.id()), "note": reason, "detail": { "minutes": dur.minutes(), "cooldownMin": cool }, "by": { "name": me } })
                }
            };
            let log = av.entry("log").or_insert_with(|| json!([]));
            if let Some(a) = log.as_array_mut() {
                a.insert(0, entry);
            }
        }
        // Given: the form closes (it would offer the same thing again).
        // The form's button is gone now: the keys go back to its tile (a lift has no form), unless they are elsewhere by now.
        if let (Some(f), Job::Give { .. }) = (self.form, job)
            && self.focus.contains_focused(window, cx)
        {
            self.back(f.act, window, cx);
        }
        self.form = None;
        self.fresh = match job {
            Job::Give { kind, .. } => Fresh::Curb(*kind),
            Job::Lift(_) => Fresh::Log,
        };
        self.reason.update(cx, |s, cx| s.set_value("", window, cx));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |t, cx| {
                t.fresh = Fresh::None;
                cx.notify();
            });
        })
        .detach();
        cx.emit(Changed);
        cx.notify();
    }

    // ---------- pressing and holding ----------

    fn hold_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hold.is_some() || self.sending(cx) {
            return;
        }
        self.touch(cx);
        self.hold_gen += 1;
        let gen_ = self.hold_gen;
        self.hold = Some((Instant::now(), gen_));
        self.progress = 0.0;
        // Only while the button is held: a step for each frame, then gone.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let more = this.update_in(cx, |this, window, cx| {
                    let Some((t0, g)) = this.hold else { return false };
                    if g != gen_ {
                        return false;
                    }
                    let f = (t0.elapsed().as_secs_f32() / HOLD.as_secs_f32()).min(1.0);
                    this.progress = f;
                    cx.notify();
                    if f >= 1.0 {
                        this.hold = None;
                        this.progress = 0.0;
                        this.just_held = true;
                        this.commit(window, cx);
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_millis(400)).await;
                            let _ = this.update(cx, |t, _| t.just_held = false);
                        })
                        .detach();
                        return false;
                    }
                    true
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn hold_end(&mut self, cx: &mut Context<Self>) {
        if self.hold.take().is_some() {
            self.progress = 0.0;
            cx.notify();
        }
    }
}

fn offline(cx: &App) -> bool {
    Online::global(cx).is_some_and(|o| o.read(cx).state.link == Link::Unreachable)
}

fn heavy(f: Form) -> bool {
    f.act == Kind::Ban && f.dur == Dur::D7
}

fn iso_now() -> String {
    chrono::Utc::now().to_rfc3339()
}

// ---------- drawing ----------

fn heading(s: String) -> Div {
    div().mb(rem(0.625)).text_color(orange()).font_family(mono()).font_weight(FontWeight::BOLD).text_size(fs(11.0)).line_height(fs(14.0)).child(shape::spaced(&upper(&s), 0.16, fs(11.0)))
}

fn small_button(id: impl Into<ElementId>, label: String, disabled: bool) -> Stateful<Div> {
    let b = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(rem(1.875))
        .px(rem(0.75))
        .rounded_full()
        .bg(cream(0.07))
        .border_1()
        .border_color(line())
        .text_color(cream(1.0))
        .font_family(read_font())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(fs(13.0))
        .whitespace_nowrap()
        .aria_label(label.clone())
        .child(label);
    if disabled { b.opacity(0.4).cursor_default() } else { b.cursor_pointer().hover(|s| s.bg(cream(0.13)).border_color(cream(0.4))) }
}

fn skel(w: Pixels, h: Pixels) -> Div {
    div().w(w).h(h).rounded(rem(0.375)).bg(cream(0.07))
}

impl Render for Console {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.tier > 0;
        let this = cx.weak_entity();
        let name = self.name.clone();
        let region = tp("admin.region", &[("name", &name)]);
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(rem(0.625))
            .gap_y(rem(0.25))
            .min_h(rem(2.75))
            .px(rem(1.25))
            .py(rem(0.5))
            .border_b_1()
            .border_color(hair())
            .child(admin_mark(Mark::Large).mx_0())
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(rem(0.375))
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(cream(1.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(fs(15.0))
                    .child(text("admin.mode"))
                    .child(orbiterm_ui::one_line(format!("· {name}")).text_color(txt2()).font_weight(FontWeight::MEDIUM))
                    .child(div().text_color(txt3()).font_family(orbiterm_ui::mono()).text_size(fs(13.0)).child(self.tag.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(rem(0.375))
                    .ml_auto()
                    .text_color(txt3())
                    .text_size(fs(12.0))
                    .whitespace_nowrap()
                    .child(icon(EYE, 0.95, txt3()))
                    .child(text("admin.only")),
            );
        let body = if self.prof.is_none() {
            self.skeleton(narrow)
        } else if self.view().is_none() {
            div().px(rem(1.25)).pb(rem(1.125)).pt(rem(0.5)).text_color(txt2()).child(text("admin.noView")).into_any_element()
        } else {
            self.full(narrow, cx)
        };
        div()
            .id("moderation-console")
            .track_focus(&self.focus)
            .key_context("Moderation")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" && this.escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(4.0))
            .bg(bg())
            .border_1()
            .border_color(line())
            .text_color(cream(1.0))
            .font_family(read_font())
            .text_size(fs(13.0))
            .role(Role::Region)
            .aria_label(region)
            .shadow_lg()
            .child(
                // Its own width decides the layout.
                canvas(
                    move |bounds, window, cx| {
                        let under = |n: f32| bounds.size.width < rem(n).to_pixels(window.rem_size());
                        let tier = u8::from(under(46.0)) + u8::from(under(30.0));
                        let _ = this.update(cx, |this, cx| {
                            if this.tier != tier {
                                this.tier = tier;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(div().absolute().top(px(-1.0)).left(px(-1.0)).size(px(10.0)).border_t_2().border_l_2().border_color(orange()))
            .child(div().absolute().bottom(px(-1.0)).right(px(-1.0)).size(px(10.0)).border_b_2().border_r_2().border_color(orange()))
            .child(head)
            .child(body)
    }
}

impl Console {
    fn skeleton(&self, narrow: bool) -> AnyElement {
        let strip = div().flex().rounded(rem(0.5)).bg(raise()).border_1().border_color(hair()).children((0..3).map(|i| {
            div().flex_1().flex().flex_col().gap(px(4.0)).px(rem(0.875)).py(rem(0.6)).when(i > 0, |d| d.border_l_1().border_color(hair())).child(skel(rem(3.5).to_pixels(px(16.0)), px(10.0))).child(skel(rem(5.5).to_pixels(px(16.0)), px(18.0)))
        }));
        let left = div().flex().flex_col().gap(rem(1.0)).flex_1().min_w_0().p(rem(1.0)).px(rem(1.25)).child(strip).child(div().child(heading(text("admin.now"))).child(skel(px(200.0), px(14.0))));
        let right = div()
            .flex_1()
            .min_w_0()
            .p(rem(1.0))
            .px(rem(1.25))
            .border_l_1()
            .border_color(hair())
            .child(heading(text("admin.log")))
            .child(div().flex().flex_col().gap(px(8.0)).child(skel(px(240.0), px(14.0))).child(skel(px(190.0), px(14.0))));
        let act = div()
            .p(rem(1.0))
            .px(rem(1.25))
            .border_t_1()
            .border_color(hair())
            .child(heading(text("admin.act")))
            .child(div().flex().gap(rem(1.5)).child(skel(px(232.0), px(52.0))).child(div().flex().gap(rem(0.5)).child(skel(px(232.0), px(52.0))).child(skel(px(232.0), px(52.0)))));
        div().flex().flex_col().child(div().flex().when(narrow, |d| d.flex_col()).child(left).child(right)).child(act).into_any_element()
    }

    fn full(&mut self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let name = self.name.clone();
        let other = self.other_admin();
        let off = offline(cx);
        let (sending, tiny) = (self.sending(cx), self.tier > 1);
        let busy = sending || other || off;
        let view = self.view().cloned().unwrap_or(Value::Null);
        let rockets = |k: &str| view.pointer(&format!("/rockets7d/{k}")).and_then(Value::as_f64).unwrap_or(0.0) as i64;
        let pres = view.get("presence").and_then(Value::as_str).or_else(|| self.prof.as_ref().and_then(|p| p.get("presence")).and_then(Value::as_str)).unwrap_or("offline").to_owned();
        let pres_label = {
            let key = format!("social.presence.{pres}");
            let found = orbiterm_base::t(&key);
            if found == key { pres.clone() } else { found }
        };
        let dot = match pres.as_str() {
            "online" => rgb(0x4ade80),
            "idle" => rgb(0xffd23f),
            "dnd" => rgb(0xff4d4d),
            _ => rgb(0x7d7468),
        };
        let cell = |first: bool, label: String, value: AnyElement| {
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).px(rem(0.875)).py(rem(0.58)).when(!first, |d| if tiny { d.border_t_1() } else { d.border_l_1() }.border_color(hair())).child(div().text_color(txt3()).font_family(mono()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).line_height(fs(14.0)).child(shape::spaced(&upper(&label), 0.16, fs(10.0)))).child(value)
        };
        let number = |n: i64, word: String| div().flex().gap(rem(0.375)).line_height(rem(1.375)).text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).text_size(fs(17.0)).child(n.to_string()).child(orbiterm_ui::one_line(word).mt(px(1.5)).text_color(txt2()).font_weight(FontWeight::MEDIUM).text_size(fs(13.0))).into_any_element();
        let status = div()
            .flex()
            .flex_col()
            .child(div().flex().items_center().gap(rem(0.375)).text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).text_size(fs(17.0)).child(div().size(px(8.0)).rounded_full().bg(dot)).child(pres_label))
            .when(pres == "invisible", |d| d.child(div().text_color(txt3()).text_size(fs(12.0)).child(text("admin.invisible.note"))))
            .into_any_element();
        let strip = div()
            .flex()
            .when(tiny, |d| d.flex_col())
            .rounded(rem(0.5))
            .bg(raise())
            .border_1()
            .border_color(hair())
            .child(cell(true, text("admin.status"), status))
            .child(cell(false, text("admin.last7"), number(rockets("fired"), text("admin.fired"))))
            .child(cell(false, text("admin.last7"), number(rockets("taken"), text("admin.taken"))));

        // What runs on the person now.
        let now_list: AnyElement = if other {
            if view.get("adminShield").and_then(Value::as_bool) == Some(true) {
                let when = view
                    .get("log")
                    .and_then(Value::as_array)
                    .and_then(|l| l.iter().find(|x| x.get("action").and_then(Value::as_str) == Some("admin_shield") && x.pointer("/detail/on").and_then(Value::as_bool) == Some(true)))
                    .and_then(|l| l.get("at"))
                    .and_then(words::ms_of)
                    .map(words::when_text);
                let sub = match when {
                    Some(w) => format!("{} · {w}", text("admin.shield.self")),
                    None => text("admin.shield.self"),
                };
                self.curb_row_plain(Kind::Shield, text("admin.shield.theirs"), sub).into_any_element()
            } else {
                div().text_color(txt3()).child(text("admin.noCurbs")).into_any_element()
            }
        } else {
            let active: Vec<Kind> = [Kind::Ban, Kind::Slow, Kind::Shield].into_iter().filter(|k| self.curb(*k).is_some()).collect();
            if active.is_empty() {
                div().text_color(txt3()).child(text("admin.noCurbs")).into_any_element()
            } else {
                let rows: Vec<AnyElement> = active.into_iter().map(|k| self.curb_row(k, &view, sending || off, cx)).collect();
                div().flex().flex_col().gap(rem(0.5)).children(rows).into_any_element()
            }
        };
        let left = div().flex().flex_col().gap(rem(1.0)).min_w_0().px(rem(1.25)).pt(rem(1.0)).pb(rem(1.125)).when(!narrow, |d| d.w(relative(0.6))).child(strip).child(div().child(heading(text("admin.now"))).child(now_list));

        let logs = view.get("log").and_then(Value::as_array).cloned().unwrap_or_default();
        let log_el: AnyElement = if logs.is_empty() {
            div().text_color(txt3()).child(text("admin.log.none")).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .children(logs.iter().take(5).enumerate().map(|(i, l)| self.log_item(i, l)))
                .into_any_element()
        };
        let right = div()
            .flex_1()
            .min_w_0()
            .px(rem(1.25))
            .pt(rem(1.0))
            .pb(rem(1.125))
            .map(|d| if narrow { d.border_t_1().border_color(hair()) } else { d.border_l_1().border_color(hair()) })
            .child(heading(text("admin.log")))
            .child(log_el);
        let top = div().flex().when(narrow, |d| d.flex_col()).child(left).child(right);

        let tile = |kind: Kind, cx: &mut Context<Self>| {
            let open = self.form.is_some_and(|f| f.act == kind);
            let sub = if self.curb(kind).is_some() { text("admin.has") } else { text(&format!("admin.menu.{}.sub", kind.id())) };
            let title = text(&format!("admin.menu.{}", kind.id()));
            let b = div()
                .id(("tile", kind as usize))
                .track_focus(&self.tiles[kind as usize])
                .flex()
                .items_center()
                .gap(rem(0.625))
                .min_h(rem(3.25))
                .pl(rem(0.625))
                .pr(rem(0.75))
                .py(rem(0.5))
                .rounded(rem(0.625))
                .border_1()
                .aria_label(format!("{title}. {sub}"))
                .map(|d| if open { d.bg(kind.tint(0.12)).border_color(kind.lit(0.7)) } else { d.bg(raise()).border_color(line()) })
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(rem(2.0))
                        .rounded(rem(0.375))
                        .bg(kind.tint(0.14))
                        .border_1()
                        .border_color(kind.tint(0.32))
                        .child(icon(kind.icon(), 1.28, kind.lit(1.0))),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().text_color(if kind == Kind::Ban { red_text() } else { cream(1.0) }).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(orbiterm_ui::one_line(sub).text_color(txt3()).text_size(fs(12.0))),
                );
            let b = if narrow { b.flex_1().min_w(rem(12.0)) } else { b.w(rem(14.5)) };
            if busy {
                b.opacity(0.4).cursor_default()
            } else {
                b.cursor_pointer()
                    .hover(|s| s.bg(cream(0.08)).border_color(kind.lit(0.5)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_form(kind, window, cx)))
            }
        };
        let group = |label: String, tiles: Vec<Stateful<Div>>, first: bool| {
            div()
                .flex()
                .flex_col()
                .gap(rem(0.375))
                .min_w_0()
                .map(|d| if first { d } else if narrow { d.pt(rem(0.875)).border_t_1().border_color(line()) } else { d.flex_1().pl(rem(1.5)).border_l_1().border_color(line()) })
                .child(div().text_color(txt3()).font_family(mono()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).line_height(fs(14.0)).child(shape::spaced(&upper(&label), 0.16, fs(10.0))))
                .child(div().flex().flex_wrap().gap(rem(0.5)).children(tiles))
        };
        let protect = vec![tile(Kind::Shield, cx)];
        let curb = vec![tile(Kind::Slow, cx), tile(Kind::Ban, cx)];
        let mut act = div()
            .px(rem(1.25))
            .pt(rem(1.0))
            .pb(rem(1.125))
            .border_t_1()
            .border_color(hair())
            .child(heading(text("admin.act")))
            .child(div().flex().gap(rem(1.5)).when(narrow, |d| d.flex_col().gap(rem(0.875))).when(!narrow, |d| d.items_end()).child(group(text("admin.group.protect"), protect, true)).child(group(text("admin.group.curb"), curb, false)));
        if other {
            act = act.child(div().mt(rem(0.75)).text_color(txt2()).child(tp("admin.isAdmin", &[("name", &name)])));
        } else if let Some(f) = self.form {
            act = act.child(arrive(("form-in", f.act as usize), 0, div().child(self.form_view(f, cx))));
        }
        let foot = div()
            .flex()
            .items_center()
            .gap(rem(0.5))
            .px(rem(1.25))
            .pt(rem(0.56))
            .pb(rem(0.625))
            .border_t_1()
            .border_color(hair())
            .text_color(txt3())
            .text_size(fs(12.0))
            .when(off, |d| d.child(icon(WARN, 0.95, amber())))
            .child(if off { text("admin.foot.offline") } else { text("admin.foot") });
        div().flex().flex_col().child(top).child(act).child(foot).into_any_element()
    }
}

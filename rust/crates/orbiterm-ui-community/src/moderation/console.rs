//! The console: what an admin knows about a person and the three things an admin can do, drawn over a profile while
//! moderation mode is on. Every action goes to the API as soon as it is confirmed; the heavy one (a 7 day rocket ban) needs a
//! one second press-and-hold (the keyboard, and a click without a pointer, asks once instead).

use super::mode::{Mode, ModeEvent};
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
use orbiterm_ui::{icon, layer, tip};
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
    div().mb(rem(0.6)).text_color(orange()).font_weight(FontWeight::BOLD).text_size(fs(11.0)).child(upper(&s))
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
            .child(plate(1.5, 13.0))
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
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).px(rem(0.875)).py(rem(0.58)).when(!first, |d| if tiny { d.border_t_1() } else { d.border_l_1() }.border_color(hair())).child(div().text_color(txt3()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).whitespace_nowrap().child(upper(&label))).child(value)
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
                .child(div().text_color(txt3()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).child(upper(&label)))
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

    fn curb_row_plain(&self, kind: Kind, title: String, sub: String) -> Div {
        div()
            .flex()
            .gap(rem(0.75))
            .items_center()
            .px(rem(0.625))
            .py(rem(0.6))
            .rounded(rem(0.5))
            .bg(raise())
            .border_1()
            .border_color(hair())
            .child(kind_box(kind))
            .child(div().min_w_0().child(div().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_color(txt3()).text_size(fs(12.0)).child(sub)))
    }

    fn curb_row(&self, k: Kind, view: &Value, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = self.curb(k).cloned().unwrap_or(Value::Null);
        let now = now_ms();
        let ends = c.get("endsAt").and_then(words::ms_of).unwrap_or(now);
        let created = c.get("createdAt").and_then(words::ms_of);
        let total = (ends - created.unwrap_or(now)).max(1.0);
        let pct = ((ends - now) / total).clamp(0.0, 1.0) as f32;
        let by = view
            .get("log")
            .and_then(Value::as_array)
            .and_then(|l| l.iter().find(|x| x.get("action").and_then(Value::as_str) == Some(&format!("attack_{}", k.id())) && x.pointer("/by/name").and_then(Value::as_str).is_some_and(|n| !n.is_empty())))
            .and_then(|l| l.pointer("/by/name").and_then(Value::as_str))
            .map(str::to_owned);
        let reason = c.get("reason").and_then(Value::as_str).filter(|r| !r.is_empty()).map(|r| format!("“{r}”"));
        let sub: Vec<String> = [reason, by.map(|n| tp("admin.gaveBy", &[("name", &n)])), created.map(words::when_text)].into_iter().flatten().collect();
        let cool = c.get("cooldownMin").and_then(Value::as_i64).filter(|n| *n > 0);
        let until = tp("admin.until", &[("when", &words::full(ends))]);
        let left = tp("admin.left", &[("time", &words::left_text(ends - now))]);
        let what = words::kind_name(k);
        let fresh = self.fresh == Fresh::Curb(k);
        let lift = |cx: &mut Context<Self>| {
            let b = small_button(("lift", k as usize), text("admin.lift"), locked).aria_label(tp("admin.lift.aria", &[("what", &what)]));
            if locked { b } else { b.on_click(cx.listener(move |this, _, window, cx| {
                this.touch(cx);
                this.form = None;
                this.send(Job::Lift(k), window, cx);
            })) }
        };
        let tiny = self.tier > 1;
        let row = div()
            .relative()
            .flex()
            .items_start()
            .gap(rem(0.75))
            .px(rem(0.625))
            .pt(rem(0.56))
            .pb(rem(0.69))
            .overflow_hidden()
            .rounded(rem(0.5))
            .border_1()
            .border_color(hair())
            .bg(raise())
            .child(kind_box(k))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(rem(0.5))
                            .text_color(cream(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(what.clone())
                            .when_some(cool, |d, n| d.child(div().text_color(txt2()).font_weight(FontWeight::MEDIUM).child(tp("admin.every", &[("n", &n.to_string())]))))
                            .child(div().id(("until", k as usize)).ml_auto().whitespace_nowrap().tooltip(tip(until)).child(left)),
                    )
                    .child(div().text_color(txt3()).text_size(fs(12.0)).line_clamp(2).child(sub.join(" · ")))
                    .when(tiny, |d| d.child(div().flex().mt(rem(0.375)).child(lift(cx)))),
            )
            .when(!tiny, |d| d.child(div().flex_none().self_center().child(lift(cx))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(2.0)).bg(k.tint(0.14)).child(div().h_full().w(relative(pct)).bg(k.lit(0.7))));
        if !fresh {
            return row.into_any_element();
        }
        row.with_animation(("curb-new", k as usize), Animation::new(Duration::from_millis(1200)).with_easing(ease_out_quint()), move |d, t| d.bg(k.tint(0.045 + 0.215 * (1.0 - t)))).into_any_element()
    }

    fn log_item(&self, i: usize, l: &Value) -> Stateful<Div> {
        let (line_text, mark) = words::log_line(l);
        let at = l.get("at").and_then(words::ms_of);
        let note = l.get("note").and_then(Value::as_str).filter(|n| !n.is_empty()).map(|n| format!("“{n}”"));
        let fresh = self.fresh == Fresh::Log && l.get("fresh").and_then(Value::as_bool) == Some(true);
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(cream(1.0)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })]).unwrap_or_default();
        div()
            .id(("log", i))
            .flex()
            .gap(rem(0.75))
            .py(rem(0.44))
            .when(i > 0, |d| d.border_t_1().border_color(hair()))
            .child(div().id("at").flex_none().w(rem(4.75)).text_color(txt3()).font_family(orbiterm_ui::mono()).text_size(fs(12.0)).when_some(at, |d, at| d.tooltip(tip(words::full(at))).child(words::log_time(at))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(if fresh { orange() } else { txt2() })
                    .child(StyledText::new(line_text).with_highlights(marks))
                    .when_some(note, |d, n| d.child(orbiterm_ui::one_line(n).text_color(txt3()).text_size(fs(12.0)))),
            )
    }

    fn form_view(&mut self, f: Form, cx: &mut Context<Self>) -> AnyElement {
        let (narrow, tiny) = (self.tier > 0, self.tier > 1);
        let name = self.name.clone();
        let needs = f.act != Kind::Shield;
        let reason = self.reason_text(cx);
        let trimmed = reason.trim().to_owned();
        let ok = !needs || !trimmed.is_empty();
        let hv = heavy(f);
        let running = self.curb(f.act).is_some();
        let kind_text = text(&format!("admin.menu.{}", f.act.id()));
        let dur_text = words::dur_name(f.dur);
        let label = tp(&format!("admin.go.{}", f.act.id()), &[("dur", &dur_text)]);
        let hold_label = tp("admin.hold", &[("what", &label)]);
        let min = f.dur.minutes();
        let dur_short = words::dur_short(min);
        let n = f.cool.to_string();
        let title = tp(&format!("admin.notice.title.{}", f.act.id()), &[("dur", &dur_short)]);
        const MARK: &str = "\u{1}";
        let body_t = tp(&format!("admin.notice.{}", f.act.id()), &[("dur", &dur_short), ("n", &n), ("reason", MARK)]);
        let why = if trimmed.is_empty() { text("admin.notice.noReason") } else { trimmed.clone() };
        let (body_text, mark) = match body_t.find(MARK) {
            Some(at) => (body_t.replacen(MARK, &why, 1), Some(at..at + why.len())),
            None => (body_t, None),
        };
        let mark_color = if trimmed.is_empty() { amber() } else { cream(1.0) };
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(mark_color), ..Default::default() })]).unwrap_or_default();

        // The length, and between two rockets for slow mode.
        let durs: Vec<(Dur, SharedString)> = Dur::ALL.iter().map(|d| (*d, SharedString::from(words::dur_name(*d)))).collect();
        let this = cx.weak_entity();
        let t2 = this.clone();
        let row = |label: String, control: Stateful<Div>| div().flex().map(|d| if tiny { d.flex_col().gap(rem(0.25)) } else { d.items_center().gap(rem(0.75)) }).child(div().flex_none().w(rem(6.75)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).child(label)).child(control);
        let mut fields = div().flex().flex_col().gap(rem(0.75)).min_w_0().child(row(
            text("admin.duration"),
            choice("dur", text("admin.duration").into(), &f.dur, durs, hv, &self.durs, move |d, _, cx| {
                let d = *d;
                let _ = this.update(cx, |t, cx| {
                    if let Some(f) = t.form.as_mut() {
                        f.dur = d;
                        f.kb = false;
                    }
                    t.touch(cx);
                    cx.notify();
                });
            }),
        ));
        if f.act == Kind::Slow {
            let cools: Vec<(u32, SharedString)> = COOLS.iter().map(|n| (*n, SharedString::from(tp("admin.cool.n", &[("n", &n.to_string())])))).collect();
            fields = fields.child(row(
                text("admin.cooldown"),
                choice("cool", text("admin.cooldown").into(), &f.cool, cools, false, &self.cools, move |n, _, cx| {
                    let n = *n;
                    let _ = t2.update(cx, |t, cx| {
                        if let Some(f) = t.form.as_mut() {
                            f.cool = n;
                            f.kb = false;
                        }
                        t.touch(cx);
                        cx.notify();
                    });
                }),
            ));
        }
        if needs {
            let chips = [("spam", "admin.reason.spam"), ("harass", "admin.reason.harass"), ("cheat", "admin.reason.cheat")];
            let chip_row = div().id("chips").flex().flex_wrap().gap(rem(0.375)).role(Role::Group).aria_label(text("admin.reason.chips")).children(chips.into_iter().enumerate().map(|(i, (_, key))| {
                let label = text(key);
                let l2 = label.clone();
                div()
                    .id(("chip", i))
                    .flex()
                    .items_center()
                    .h(rem(1.5))
                    .px(rem(0.625))
                    .rounded_full()
                    .bg(cream(0.06))
                    .border_1()
                    .border_color(line())
                    .text_color(txt2())
                    .text_size(fs(12.0))
                    .cursor_pointer()
                    .aria_label(label.clone())
                    .hover(|s| s.border_color(cream(0.4)).text_color(cream(1.0)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.touch(cx);
                        let v = l2.clone();
                        this.reason.update(cx, |s, cx| {
                            s.set_value(v, window, cx);
                            s.focus(window, cx);
                        });
                        cx.notify();
                    }))
            }));
            let input = div()
                .relative()
                .flex()
                .items_center()
                .h(rem(2.125))
                .pl(rem(0.625))
                .pr(rem(3.25))
                .rounded(rem(0.375))
                .bg(black().opacity(0.45))
                .border_1()
                .border_color(line())
                .text_color(cream(1.0))
                .child(div().flex_1().min_w_0().child(Input::new(&self.reason)))
                .child(div().absolute().right(rem(0.5)).text_color(txt3()).font_family(orbiterm_ui::mono()).text_size(fs(11.0)).child(format!("{}/{REASON_MAX}", reason.chars().count())));
            let hint = div().text_size(fs(12.0)).text_color(if ok { txt3() } else { amber() }).child(tp(if ok { "admin.reason.hint" } else { "admin.reason.need" }, &[("name", &name)]));
            fields = fields.child(
                div()
                    .flex()
                    .map(|d| if tiny { d.flex_col().gap(rem(0.25)) } else { d.items_start().gap(rem(0.75)) })
                    .child(div().flex_none().w(rem(6.75)).pt(rem(0.2)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).child(text("admin.reason")))
                    .child(div().flex().flex_col().gap(rem(0.375)).flex_1().min_w_0().child(chip_row).child(input).child(hint)),
            );
        }

        // What the person will read, and the buttons.
        let preview = div()
            .child(div().mb(rem(0.375)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).child(tp("admin.preview", &[("name", &name)])))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(rem(0.625))
                    .px(rem(0.625))
                    .py(rem(0.625))
                    .rounded(rem(0.5))
                    .bg(cream(0.05))
                    .border_1()
                    .border_color(hair())
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(f.act.lit(0.75)))
                    .child(div().flex().flex_none().items_center().justify_center().size(rem(1.75)).rounded_full().bg(orange().opacity(0.14)).child(icon(BELL, 1.0, orange())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(div().mt(px(1.0)).text_color(txt2()).text_size(fs(12.0)).child(StyledText::new(body_text).with_highlights(marks))),
                    ),
            );

        let cancel = small_button("form-cancel", text("admin.cancel"), false).on_click(cx.listener(|this, _, window, cx| {
            if let Some(f) = this.form.take() {
                this.back(f.act, window, cx);
            }
            cx.notify();
        }));
        let asking = ok && hv && f.kb;
        let go_base = || div().relative().flex().flex_none().items_center().justify_center().h(rem(2.25)).px(rem(1.125)).overflow_hidden().rounded_full().font_weight(FontWeight::BOLD).text_size(fs(13.0)).whitespace_nowrap().cursor_pointer();
        let go: AnyElement = if !ok {
            let text_ = if hv { hold_label.clone() } else { label.clone() };
            go_base()
                .id("go")
                .when(hv, |d| d.min_w(rem(17.0)))
                .bg(cream(0.05))
                .border_1()
                .border_color(line())
                .text_color(txt3())
                .cursor_not_allowed()
                .aria_label(text_.clone())
                .child(text_)
                .on_click(cx.listener(|this, _, window, cx| this.reason.update(cx, |s, cx| s.focus(window, cx))))
                .into_any_element()
        } else if hv {
            if f.kb {
                let yes = go_base()
                    .id("kb-yes")
                    .bg(redc(0.16))
                    .border_1()
                    .border_color(redc(0.7))
                    .text_color(rgb(0xffd0d0))
                    .hover(|s| s.bg(redc(0.26)).text_color(white()))
                    .aria_label(text("admin.sure.yes"))
                    .child(text("admin.sure.yes"))
                    .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)));
                let no = small_button("kb-no", text("admin.cancel"), false).track_focus(&self.kb_no).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(f) = this.form.as_mut() {
                        f.kb = false;
                    }
                    // The question is gone: the keys go to the button it was about.
                    window.focus(&this.go, cx);
                    cx.notify();
                }));
                div()
                    .id("sure")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(rem(0.5))
                    .role(Role::Group)
                    .aria_label(text("admin.sure.aria"))
                    .child(div().w_full().text_right().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(text("admin.sure")))
                    .child(no)
                    .child(yes)
                    .into_any_element()
            } else {
                let p = self.progress;
                go_base()
                    .id("hold")
                    .track_focus(&self.go)
                    .min_w(rem(17.0))
                    .bg(redc(0.16))
                    .border_1()
                    .border_color(redc(0.7))
                    .text_color(if p > 0.0 { white() } else { rgb(0xffd0d0).into() })
                    .hover(|s| s.bg(redc(0.26)))
                    .aria_label(hold_label.clone())
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(p)).bg(rgb(0xc8322d)))
                    .child(div().relative().child(hold_label.clone()))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.hold_start(window, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.hold_end(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.hold_end(cx)))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        // Sliding off the button lets go too.
                        if !*hovered {
                            this.hold_end(cx);
                        }
                    }))
                    .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                        // Pressed without a pointer (the keyboard, VoiceOver): ask once. A mouse click never gives.
                        if ev.is_keyboard() {
                            if let Some(f) = this.form.as_mut() {
                                f.kb = true;
                            }
                            window.focus(&this.kb_no, cx);
                            cx.notify();
                        } else if !this.just_held {
                            layer::toast(text("admin.hold.short"), cx);
                        }
                    }))
                    .into_any_element()
            }
        } else {
            let ok_look = f.act == Kind::Shield;
            go_base()
                .id("go")
                .track_focus(&self.go)
                .map(|d| if ok_look { d.bg(orange()).text_color(ink()).hover(|s| s.bg(rgb(0xffad4d))) } else { d.bg(redc(0.16)).border_1().border_color(redc(0.7)).text_color(rgb(0xffd0d0)).hover(|s| s.bg(redc(0.26)).text_color(white())) })
                .aria_label(label.clone())
                .child(label.clone())
                .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
                .into_any_element()
        };
        let hint = (ok && hv && !asking).then(|| div().w_full().text_right().text_color(txt3()).text_size(fs(12.0)).child(text("admin.hold.hint")));
        let end = div().flex().flex_wrap().items_center().justify_end().gap(rem(0.5)).mt_auto().when_some(hint, |d, h| d.child(h)).when(!asking, |d| d.child(cancel)).child(go);
        let side = div().flex().flex_col().gap(rem(0.75)).min_w_0().child(preview).child(end);

        div()
            .id("form")
            .mt(rem(0.75))
            .flex()
            .gap(rem(1.5))
            .when(narrow, |d| d.flex_col())
            .px(rem(1.0))
            .pt(rem(0.875))
            .pb(rem(1.0))
            .rounded(rem(0.625))
            .bg(black().opacity(0.36))
            .border_1()
            .border_color(f.act.lit(0.38))
            .role(Role::Form)
            .aria_label(kind_text.clone())
            .flex_wrap()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_baseline()
                    .gap(rem(0.5))
                    .text_color(txt2())
                    .child(div().flex_none().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(kind_text))
                    .child(format!("{}{}", tp(&format!("admin.what.{}", f.act.id()), &[("name", &name)]), if running { format!(" {}", text("admin.replaces")) } else { String::new() })),
            )
            .child(div().flex_1().min_w(rem(18.0)).child(fields))
            .child(div().flex_1().min_w(rem(18.0)).child(side))
            .into_any_element()
    }
}

fn kind_box(k: Kind) -> Div {
    div().flex().flex_none().items_center().justify_center().size(rem(2.0)).rounded(rem(0.375)).bg(k.tint(0.14)).border_1().border_color(k.tint(0.32)).child(icon(k.icon(), 1.28, k.lit(1.0)))
}

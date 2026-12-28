//! Restrictions and appeals: what the account's bans and warnings say, when they end, and the one appeal each may have. Ports
//! cloud.js "restrictions and appeals" (the chip after your name, the window, the appeal's field).

use super::parts::{self, rem};
use crate::chrome;
use crate::common::{int, opt, s};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, Textarea, TextareaState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::account;
use orbiterm_ui::{c, ca, layer, online};
use serde_json::Value;
use std::collections::HashMap;

/// The lifted ones already shown, by id (prefs `sanctionsSeen`).
const SEEN: &str = "sanctionsSeen";

/// The user's restrictions as the API last said. The app subscribes to it to keep its chip right.
#[derive(Default)]
pub struct Sanctions {
    pub list: Vec<Value>,
    /// When the API last answered, in milliseconds.
    pub at: f64,
    /// The suspension's window was opened already this launch.
    opened: bool,
}

pub struct Changed;
impl EventEmitter<Changed> for Sanctions {}

struct Model(Entity<Sanctions>);
impl Global for Model {}

/// The model, made on first use.
pub fn model(cx: &mut App) -> Entity<Sanctions> {
    if let Some(m) = cx.try_global::<Model>() {
        return m.0.clone();
    }
    let m = cx.new(|_| Sanctions::default());
    cx.set_global(Model(m.clone()));
    m
}

/// Asks the API (the app does it when it starts, every 15 minutes, and when a ban was just answered).
pub fn refresh(cx: &mut App) {
    let m = model(cx);
    let task = online::ask(cx, account::sanctions);
    cx.spawn(async move |cx| {
        let Ok(list) = task.await else { return };
        let _ = m.update(cx, |m, cx| {
            m.list = list;
            m.at = orbiterm_base::now_ms();
            cx.emit(Changed);
            cx.notify();
        });
    })
    .detach();
}

fn seen() -> Vec<String> {
    prefs::get(SEEN).and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())).unwrap_or_default()
}

fn is_lifted_fresh(x: &Value, seen: &[String]) -> bool {
    s(x, "state") == "lifted" && !seen.contains(&s(x, "id"))
}

fn active(list: &[Value]) -> Vec<&Value> {
    list.iter().filter(|x| s(x, "state") == "active").collect()
}

/// Marks what the window shows of accepted appeals as seen: the chip goes.
fn mark_seen(cx: &mut App) {
    let m = model(cx);
    let known = seen();
    let mut ids = known.clone();
    for x in m.read(cx).list.iter().filter(|x| is_lifted_fresh(x, &known)) {
        ids.push(s(x, "id"));
    }
    ids.dedup();
    let keep: Vec<String> = ids.iter().rev().take(50).rev().cloned().collect();
    if keep != known {
        prefs::set(SEEN, serde_json::json!(keep));
        m.update(cx, |_, cx| {
            cx.emit(Changed);
            cx.notify();
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// Red: suspended.
    Full,
    /// Amber: restricted.
    On,
    /// Green: an accepted appeal not yet seen.
    Ok,
}

/// The chip after your name.
pub struct Chip {
    pub tone: Tone,
    pub word: String,
    pub title: String,
}

/// The chip the top bar draws after your name, None when there is nothing to say (also when signed out: the app asks).
pub fn chip(cx: &mut App) -> Option<Chip> {
    let list = model(cx).read(cx).list.clone();
    let act = active(&list);
    let fresh = list.iter().any(|x| is_lifted_fresh(x, &seen()));
    if act.is_empty() && !fresh {
        return None;
    }
    let full = act.iter().any(|x| s(x, "scope") == "full");
    let (tone, word) = if full {
        (Tone::Full, t("cloud.sx.chip.full"))
    } else if !act.is_empty() {
        (Tone::On, t("cloud.sx.chip.on"))
    } else {
        (Tone::Ok, t("cloud.sx.chip.ok"))
    };
    Some(Chip { tone, word, title: t(if act.is_empty() { "cloud.sx.chip.titleOk" } else { "cloud.sx.chip.titleOn" }) })
}

/// A suspension opens the window by itself, once a launch: nothing online works and this says why. The app calls it after
/// each answer of the API.
pub fn open_if_suspended(window: &mut Window, cx: &mut App) {
    let m = model(cx);
    let full = active(&m.read(cx).list).iter().any(|x| s(x, "scope") == "full");
    if full && !m.read(cx).opened && !layer::has_sheet(window, cx) {
        m.update(cx, |m, _| m.opened = true);
        open(window, cx);
    }
}

/// Opens the restrictions window over this window (the chip, the app menu).
pub fn open(window: &mut Window, cx: &mut App) {
    let m = model(cx);
    let view = cx.new(|cx| RestrictionsWindow::new(m.clone(), cx));
    layer::sheet(view, window, cx);
    mark_seen(cx);
    // The answer may have come since the last load (every 15 minutes): ask again; it repaints the open window.
    if orbiterm_base::now_ms() - m.read(cx).at > 60_000.0 {
        refresh(cx);
    }
}

fn what_of(scope: &str) -> (String, String) {
    match scope {
        "full" => (t("cloud.sx.full.title"), tp("cloud.sx.full.what", &[("machine", parts::machine())])),
        "social" => (t("cloud.sx.social.title"), t("cloud.sx.social.what")),
        "feedback" => (t("cloud.sx.feedback.title"), t("cloud.sx.feedback.what")),
        _ => (t("cloud.sx.other.title"), String::new()),
    }
}

/// An appeal's refusal: the line for this place, else the general one.
fn sx_err(code: &str) -> String {
    let key = format!("cloud.sx.err.{code}");
    let found = t(&key);
    if found == key { parts::err_msg(code) } else { found }
}

#[derive(Default, Clone)]
enum Say {
    #[default]
    Nothing,
    Wait,
    Bad(String),
}

pub struct RestrictionsWindow {
    model: Entity<Sanctions>,
    /// An appeal's field, by the restriction's id.
    fields: HashMap<String, Entity<TextareaState>>,
    says: HashMap<String, Say>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl RestrictionsWindow {
    fn new(model: Entity<Sanctions>, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.subscribe(&model, |_, _, _: &Changed, cx| {
            mark_seen(cx);
            cx.notify();
        })];
        RestrictionsWindow { model, fields: HashMap::new(), says: HashMap::new(), scroll: ScrollHandle::new(), focus: cx.focus_handle(), _subs: subs }
    }

    fn field(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(f) = self.fields.get(id) {
            return f.clone();
        }
        let f = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        let key = id.to_owned();
        self._subs.push(cx.subscribe_in(&f, window, move |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > account::APPEAL_MAX {
                    let cut: String = v.chars().take(account::APPEAL_MAX).collect();
                    input.update(cx, |i, cx| i.set_value(SharedString::from(cut), window, cx));
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary: true, .. } => this.send(&key, window, cx),
            _ => {}
        }));
        self.fields.insert(id.to_owned(), f.clone());
        f
    }

    fn send(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(id).cloned() else { return };
        let text = field.read(cx).value().trim().to_owned();
        if text.is_empty() || matches!(self.says.get(id), Some(Say::Wait)) {
            return;
        }
        self.says.insert(id.to_owned(), Say::Wait);
        cx.notify();
        let sid = id.to_owned();
        let task = online::ask(cx, {
            let sid = sid.clone();
            move |client| account::appeal(client, &sid, &text)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = cx.update(|_, cx| {
                match &result {
                    Ok(_) => {
                        layer::toast(t("cloud.sx.sentToast"), cx);
                        refresh(cx);
                    }
                    Err(_) => {}
                }
            });
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(_) => {
                        this.says.remove(&sid);
                        this.fields.remove(&sid);
                    }
                    Err(e) => {
                        this.says.insert(sid, Say::Bad(sx_err(&e.code)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn section(&mut self, x: &Value, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let scope = s(x, "scope");
        let (title, what) = what_of(&scope);
        let appeal = x.get("appeal").filter(|a| a.is_object());
        let id = s(x, "id");
        let tone = |ok: bool, full: bool| if ok { c("green") } else if full { c("red") } else { c("amber") };
        let reply = |a: &Value| {
            opt(a, "reply").map(|r| div().mt(px(8.0)).pl(px(10.0)).py(px(6.0)).border_l_2().border_color(ca("accent", 0.5)).text_color(c("hi")).child(r))
        };
        if s(x, "state") == "lifted" {
            let a = appeal.cloned().unwrap_or_default();
            let line = match opt(&a, "decided_at") {
                Some(d) => tp("cloud.sx.acceptedOn", &[("date", &parts::long_date(&d))]),
                None => t("cloud.sx.accepted"),
            };
            return section_box(c("green").opacity(0.4))
                .child(heading(tp("cloud.sx.lifted", &[("title", &title)]), c("green")))
                .child(div().mt(px(4.0)).text_color(c("green")).child(line))
                .children(reply(&a));
        }
        let full = scope == "full";
        let until = match opt(x, "ends_at") {
            Some(d) => tp("cloud.sx.until", &[("date", &parts::long_date(&d))]),
            None => t("cloud.sx.noEnd"),
        };
        let facts = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .mb(px(10.0))
            .child(fact(t("cloud.sx.ends"), until))
            .child(fact(t("cloud.sx.reasonLabel"), opt(x, "notice").unwrap_or_else(|| t("cloud.sx.reason"))));
        let mut out = section_box(if full { ca("red", 0.45) } else { ca("amber", 0.35) }).child(heading(title, tone(false, full))).child(div().mb(px(10.0)).text_color(c("hi")).line_height(relative(1.5)).child(what)).child(facts);
        let a_state = appeal.map(|a| s(a, "state")).unwrap_or_default();
        if a_state == "open" {
            let when = appeal.and_then(|a| opt(a, "created_at")).map(|d| parts::long_date(&d)).unwrap_or_default();
            out = out.child(div().mt(px(4.0)).text_color(c("amber")).child(tp("cloud.sx.appealSent", &[("date", &when)])));
        } else if a_state == "rejected" {
            let a = appeal.cloned().unwrap_or_default();
            let line = match opt(&a, "decided_at") {
                Some(d) => tp("cloud.sx.rejectedOn", &[("date", &parts::long_date(&d))]),
                None => t("cloud.sx.rejected"),
            };
            out = out.child(div().mt(px(4.0)).text_color(c("red")).child(line)).children(reply(&a));
        } else if int(x, "appeals_left") > 0 {
            let field = self.field(&id, window, cx);
            let text = field.read(cx).value();
            let n = text.chars().count();
            let say = self.says.get(&id).cloned().unwrap_or_default();
            let note: Div = match say {
                Say::Wait => div().text_color(c("accent-soft")).child(t("cloud.feedback.sending")),
                Say::Bad(m) => div().text_color(c("red")).child(format!("✕ {m}")),
                Say::Nothing if n >= account::APPEAL_MAX => div().text_color(c("amber")).child(format!("{n} / {}", account::APPEAL_MAX)),
                Say::Nothing if n > account::APPEAL_MAX - 300 => div().text_color(c("dim")).child(format!("{n} / {}", account::APPEAL_MAX)),
                Say::Nothing => div(),
            };
            let can = !text.trim().is_empty() && !matches!(self.says.get(&id), Some(Say::Wait));
            let sid = id.clone();
            let send = div()
                .id(SharedString::from(format!("sx-send-{id}")))
                .flex_none()
                .h(px(24.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .border_1()
                .border_color(c("green"))
                .text_color(c("green"))
                .aria_label(t("cloud.sx.send"))
                .child(t("cloud.sx.send"));
            let send = if can { send.cursor_pointer().hover(|s| s.bg(c("green")).text_color(c("ink"))).on_click(cx.listener(move |this, _, window, cx| this.send(&sid, window, cx))) } else { send.opacity(0.4).cursor_default() };
            out = out
                .child(div().h(px(96.0)).overflow_hidden().px(rem(0.75)).pt(rem(0.5)).border_1().border_color(ca("accent", 0.4)).bg(black().opacity(0.42)).text_color(c("hi")).relative().child(Textarea::new(&field)).when(field.read(cx).value().is_empty(), |d| d.child(div().absolute().top(rem(0.5)).left(rem(0.75)).right(rem(0.75)).text_color(c("dim2")).child(t("cloud.sx.placeholder")))))
                .child(div().mt(px(6.0)).flex().items_center().justify_between().gap(px(12.0)).child(note).child(send));
        }
        out
    }
}

fn section_box(border: Hsla) -> Div {
    div().p(px(12.0)).px(px(14.0)).border_1().border_color(border).bg(black().opacity(0.3))
}

fn heading(text: String, color: Hsla) -> Div {
    div().mb(px(6.0)).text_color(color).font_weight(FontWeight::SEMIBOLD).text_size(px(13.0)).child(text.to_uppercase())
}

fn fact(label: String, value: String) -> Div {
    div().flex().gap(px(14.0)).child(div().flex_none().w(rem(6.0)).text_color(c("dim")).child(label)).child(div().flex_1().min_w_0().text_color(c("hi")).child(value))
}

impl Focusable for RestrictionsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RestrictionsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.model.read(cx).list.clone();
        let shown: Vec<&Value> = all.iter().filter(|x| s(x, "state") == "active" || x.get("appeal").is_some_and(|a| s(a, "state") == "accepted")).collect();
        let body = if shown.is_empty() {
            div().text_color(c("dim")).child(t("cloud.sx.none"))
        } else {
            div().flex().flex_col().gap(px(12.0)).children(shown.into_iter().map(|x| self.section(x, window, cx)))
        };
        let widest = window.viewport_size().width * 0.92;
        chrome::pk(36.8)
            .max_w(widest)
            .id("restrictions")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("cloud.sx.aria"))
            .child(parts::title_bar(parts::SHIELD, t("cloud.sx.title"), |window, cx| layer::close_sheet(window, cx)))
            .child(chrome::pk_body().child(div().id("sx-body").max_h(px(560.0)).overflow_y_scroll().track_scroll(&self.scroll).child(body)))
            .child(chrome::pk_foot().child(div().flex_1()).child(chrome::pk_button("sx-ok", t("common.ok"), true).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}

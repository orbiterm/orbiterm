//! Restrictions and appeals: what the account's bans and warnings say, when they end, and the one appeal each may have. Ports
//! cloud.js "restrictions and appeals" (the chip after your name, the window, the appeal's field).

use super::parts::{self, rem};
use crate::chrome;
use crate::common::{int, opt, s, upper};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Enter, InputEvent, Textarea, TextareaState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::account;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::shape::{pointer, spaced, status_line};
use orbiterm_ui::{c, ca, layer, online};
use serde_json::Value;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// The lifted ones already shown, by id (prefs `sanctionsSeen`).
const SEEN: &str = "sanctionsSeen";

/// The user's restrictions as the API last said. The app subscribes to it to keep its chip right.
#[derive(Default)]
pub struct Sanctions {
    pub list: Vec<Value>,
    /// When the API was last asked, in milliseconds.
    pub at: f64,
    /// An appeal's text by the restriction's id, kept until it is sent.
    drafts: HashMap<String, String>,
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
    m.update(cx, |m, _| m.at = orbiterm_base::now_ms());
    let task = online::ask(cx, account::sanctions);
    cx.spawn(async move |cx| {
        let Ok(list) = task.await else { return };
        m.update(cx, |m, cx| {
            m.list = list;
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
    if layer::has_sheet(window, cx) {
        return;
    }
    let m = model(cx);
    let view = cx.new(|cx| RestrictionsWindow::new(m.clone(), window, cx));
    layer::sheet_screen(view, window, cx);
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
    /// The focused field has still to be brought into view (when the window opens).
    reveal: Rc<Cell<bool>>,
    /// The first appeal's field, else the window itself.
    first: FocusHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl RestrictionsWindow {
    fn new(model: Entity<Sanctions>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.subscribe(&model, |_, _, _: &Changed, cx| {
            mark_seen(cx);
            cx.notify();
        })];
        let focus = cx.focus_handle();
        let open = active(&model.read(cx).list).into_iter().find(|x| can_appeal(x)).map(|x| s(x, "id"));
        let mut this = RestrictionsWindow { model, fields: HashMap::new(), says: HashMap::new(), scroll: ScrollHandle::new(), reveal: Rc::new(Cell::new(open.is_some())), first: focus.clone(), focus, _subs: subs };
        if let Some(id) = open {
            this.first = this.field(&id, window, cx).focus_handle(cx);
        }
        this
    }

    fn field(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(f) = self.fields.get(id) {
            return f.clone();
        }
        let f = cx.new(|cx| TextareaState::new(window, cx).rows(1));
        if let Some(text) = self.model.read(cx).drafts.get(id).cloned() {
            f.update(cx, |f, cx| f.set_value(SharedString::from(text), window, cx));
        }
        let key = id.to_owned();
        self._subs.push(cx.subscribe_in(&f, window, move |this, input, event: &InputEvent, window, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let v = input.read(cx).value();
            if v.chars().count() > account::APPEAL_MAX {
                let cut: String = v.chars().take(account::APPEAL_MAX).collect();
                input.update(cx, |i, cx| i.set_value(SharedString::from(cut), window, cx));
                return;
            }
            this.model.update(cx, |m, _| m.drafts.insert(key.clone(), v.to_string()));
            if !matches!(this.says.get(&key), Some(Say::Wait)) {
                this.says.remove(&key);
            }
            cx.notify();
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
            if result.is_ok() {
                let _ = cx.update(|_, cx| {
                    layer::toast(t("cloud.sx.sentToast"), cx);
                    model(cx).update(cx, |m, cx| {
                        m.drafts.remove(&sid);
                        // Shown as sent at once; the API's own answer follows.
                        if let Some(x) = m.list.iter_mut().find(|x| s(x, "id") == sid) {
                            x["appeal"] = serde_json::json!({ "state": "open", "created_at": chrono::Utc::now().to_rfc3339() });
                        }
                        cx.emit(Changed);
                    });
                    refresh(cx);
                });
            }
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
            opt(a, "reply").map(|r| div().mt(cpx(8.0)).px(cpx(10.0)).py(cpx(6.0)).map(|d| if hand::own() { d.border_l_1().border_color(hand::tree()) } else { d.border_l_2().border_color(hand::rim(0.5)) }).text_color(c("hi")).child(r))
        };
        if s(x, "state") == "lifted" {
            let a = appeal.cloned().unwrap_or_default();
            let line = match opt(&a, "decided_at") {
                Some(d) => tp("cloud.sx.acceptedOn", &[("date", &parts::sx_date(&d))]),
                None => t("cloud.sx.accepted"),
            };
            return section_box(c("green").opacity(0.4))
                .child(heading(tp("cloud.sx.lifted", &[("title", &title)]), c("green"), "[ok] "))
                .child(div().mt(cpx(4.0)).text_color(c("green")).line_height(relative(1.5)).child(line))
                .children(reply(&a));
        }
        let full = scope == "full";
        let until = match opt(x, "ends_at") {
            Some(d) => tp("cloud.sx.until", &[("date", &parts::sx_date(&d))]),
            None => t("cloud.sx.noEnd"),
        };
        // main's grid column is as wide as its longest label
        let lw = [t("cloud.sx.ends"), t("cloud.sx.reasonLabel")].iter().map(|l| l.chars().count()).max().unwrap_or(4) as f32 * 0.62;
        let facts = div()
            .flex()
            .flex_col()
            .gap(cpx(4.0))
            .mb(cpx(10.0))
            .child(fact(t("cloud.sx.ends"), lw, until))
            .child(fact(t("cloud.sx.reasonLabel"), lw, opt(x, "notice").unwrap_or_else(|| t("cloud.sx.reason"))));
        let mut out = section_box(if full { ca("red", 0.45) } else { ca("amber", 0.35) }).child(heading(title, tone(false, full), "[!] ")).child(if what.is_empty() { div().h(cpx(4.0)) } else { div().mb(cpx(10.0)).text_color(c("hi")).line_height(relative(1.5)).child(what) }).child(facts);
        let a_state = appeal.map(|a| s(a, "state")).unwrap_or_default();
        if a_state == "open" {
            let when = appeal.and_then(|a| opt(a, "created_at")).map(|d| parts::sx_date(&d)).unwrap_or_default();
            out = out.child(div().mt(cpx(4.0)).text_color(c("amber")).child(tp("cloud.sx.appealSent", &[("date", &when)])));
        } else if a_state == "rejected" {
            let a = appeal.cloned().unwrap_or_default();
            let line = match opt(&a, "decided_at") {
                Some(d) => tp("cloud.sx.rejectedOn", &[("date", &parts::sx_date(&d))]),
                None => t("cloud.sx.rejected"),
            };
            out = out.child(div().mt(cpx(4.0)).text_color(c("red")).child(line)).children(reply(&a));
        } else if can_appeal(x) {
            let field = self.field(&id, window, cx);
            let text = field.read(cx).value();
            let n = text.chars().count();
            let say = self.says.get(&id).cloned().unwrap_or_default();
            let note: Div = match say {
                Say::Wait => div().flex().text_color(c("dim")).child(t("cloud.feedback.sending")).child(chrome::waiting_dots(cx)),
                Say::Bad(m) => status_line(&m, true),
                Say::Nothing if n >= account::APPEAL_MAX => div().text_color(c("amber")).child(format!("{n} / {}", account::APPEAL_MAX)),
                Say::Nothing if n > account::APPEAL_MAX - 300 => div().text_color(c("dim")).child(format!("{n} / {}", account::APPEAL_MAX)),
                Say::Nothing => div(),
            };
            let can = !text.trim().is_empty() && !matches!(self.says.get(&id), Some(Say::Wait));
            let (sid, sid2) = (id.clone(), id.clone());
            let send = div()
                .id(SharedString::from(format!("sx-send-{id}")))
                .flex_none()
                .h(cpx(24.0))
                .px(cpx(10.0))
                .flex()
                .items_center()
                .border_1()
                .border_color(c("green"))
                .text_color(c("green"))
                .aria_label(t("cloud.sx.send"))
                .child(t("cloud.sx.send"));
            let send = if hand::own() && can {
                send.border_color(transparent_black()).font_weight(FontWeight::BOLD).as_main_key().cursor(pointer()).hover(|s| s.as_main_key_over()).on_click(cx.listener(move |this, _, window, cx| this.send(&sid, window, cx)))
            } else if hand::own() {
                send.border_color(transparent_black()).text_color(c("dim2")).as_key().cursor_default()
            } else if can { send.cursor(pointer()).hover(|s| s.bg(c("green")).text_color(c("ink")).shadow(vec![orbiterm_ui::notice::light(ca("green", 0.45), 12.0)])).on_click(cx.listener(move |this, _, window, cx| this.send(&sid, window, cx))) } else { send.opacity(0.4).cursor_default() };
            out = out
                .capture_action(cx.listener(move |this, key: &Enter, window, cx| {
                    if key.secondary {
                        cx.stop_propagation();
                        this.send(&sid2, window, cx);
                    }
                }))
                // Today's page leaves this field without a look of its own (a white box beside its frame).
                .child(
                    chrome::pk_field(field.focus_handle(cx).is_focused(window))
                        .h(cpx(96.0))
                        .overflow_hidden()
                        .pl(rem(hand::either(0.75, 1.25)))
                        .pr(rem(0.75))
                        .pt(rem(0.5))
                        .children(parts::prompt(rem(0.5)))
                        .text_color(c("hi"))
                        .line_height(relative(1.5))
                        .child(Textarea::new(&field))
                        .child(into_view(&self.reveal, &self.scroll))
                        .when(text.is_empty(), |d| d.child(div().absolute().top(rem(0.5)).left(rem(hand::either(0.75, 1.25))).right(rem(0.75)).text_color(c(hand::either("dim2", "txt3"))).child(t("cloud.sx.placeholder")))),
                )
                .child(div().mt(cpx(6.0)).flex().items_center().justify_between().gap(cpx(12.0)).child(note).child(send));
        }
        out
    }
}

/// Laid over a field: scrolls it to the middle of `scroll` once, if it doesn't show whole.
fn into_view(wanted: &Rc<Cell<bool>>, scroll: &ScrollHandle) -> impl IntoElement {
    let (wanted, scroll) = (wanted.clone(), scroll.clone());
    canvas(
        move |field, window, cx| {
            if !wanted.take() {
                return;
            }
            let view = scroll.bounds();
            if field.top() >= view.top() && field.bottom() <= view.bottom() {
                return;
            }
            let down = field.center().y - view.center().y;
            window.defer(cx, move |window, _| {
                let at = scroll.offset();
                scroll.set_offset(point(at.x, (at.y - down).clamp(-scroll.max_offset().y, px(0.0))));
                window.refresh();
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Whether this restriction still takes an appeal.
fn can_appeal(x: &Value) -> bool {
    let state = x.get("appeal").map(|a| s(a, "state")).unwrap_or_default();
    state != "open" && state != "rejected" && int(x, "appeals_left") > 0
}

fn section_box(border: Hsla) -> Div {
    if hand::own() {
        return div().relative().pt(cpx(10.0)).pb(cpx(12.0)).px(cpx(2.0));
    }
    div().py(cpx(12.0)).px(cpx(14.0)).border_1().border_color(border).bg(hand::well(0.3))
}

/// `sign`: what the two themes write before it.
fn heading(text: String, color: Hsla, sign: &str) -> Div {
    let text = if hand::own() { format!("{sign}{text}") } else { text };
    spaced(&upper(&text), 0.04).mb(cpx(6.0)).text_color(color).font_weight(FontWeight::SEMIBOLD).text_size(cpx(13.0)).line_height(relative(1.3))
}

fn fact(label: String, label_w: f32, value: String) -> Div {
    div().flex().gap(cpx(14.0)).child(div().flex_none().w(cpx(label_w * 12.0)).text_color(c("dim")).child(label)).child(div().flex_1().min_w_0().text_color(c("hi")).child(value))
}

impl Focusable for RestrictionsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.first.clone()
    }
}

impl Render for RestrictionsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.model.read(cx).list.clone();
        let shown: Vec<&Value> = all.iter().filter(|x| s(x, "state") == "active" || x.get("appeal").is_some_and(|a| s(a, "state") == "accepted")).collect();
        let body = if shown.is_empty() {
            div().text_color(c("dim")).child(t("cloud.sx.none"))
        } else {
            let sections = shown.into_iter().enumerate().map(|(i, x)| self.section(x, window, cx).when(i > 0, |d| d.children(hand::parting())));
            div().flex().flex_col().gap(cpx(hand::either(12.0, 0.0))).children(sections)
        };
        let title = parts::title_bar(parts::SHIELD, t("cloud.sx.title"), layer::close_sheet, cx);
        // `max-height: min(64vh, 560px)`, over the body's own padding.
        let most = (window.viewport_size().height * 0.64).min(cpx(560.0));
        let dialog = chrome::pk(41.6)
            .id("restrictions")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("cloud.sx.aria"))
            .child(title)
            .child(chrome::pk_body().id("sx-body").max_h(most).overflow_y_scroll().track_scroll(&self.scroll).child(body.flex_none()))
            .child(chrome::pk_foot().child(div().flex_1()).child(chrome::pk_button("sx-ok", t("common.ok"), true).on_click(|_, window, cx| layer::close_sheet(window, cx))))
            .child(chrome::pk_edge());
        chrome::framed(dialog)
    }
}

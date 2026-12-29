//! The small notice in the corner of the screen: a new message with a quick reply, a friend request, a new friend, somebody
//! online, a chat that waits for you (messages.js, the NOTICES half). It shows one at a time; the app's window at the corner
//! holds it, and is told with every change.

use crate::chat::cut;
use crate::data::{self, Who};
use crate::parts::{admin_mark, dot, level_chip, rich};
use crate::store::{Messages, MessagesEvent, Notice, NoticeKind, Place};
use crate::{sfx, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{self as ui, c, ca, icons, mono, one_line};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const PEEK: Duration = Duration::from_secs(12);
const STRIP: Duration = Duration::from_secs(6);
/// A reply being written holds the notice: looked at again this often.
const AGAIN: Duration = Duration::from_secs(3);
const IN: Duration = Duration::from_millis(420);
const OUT: Duration = Duration::from_millis(190);
const REPLY_MAX: usize = 2000;

/// How wide a notice is, in em.
pub const WIDTH_EM: f32 = 372.0 / ui::TEXT;

/// What a notice asks of the app.
pub enum NoticeEvent {
    /// Show the chat with this friend.
    Open(String),
    /// A click on a chat that waits for you: show that chat (its session id).
    Chat(String),
    /// Nothing is showing any more.
    Empty,
}

/// A chat that waits for the user (an approval, a question), as the app's watch finds it.
#[derive(Clone, Debug)]
pub struct Wait {
    pub sid: String,
    pub title: String,
    pub folder: String,
    pub what: String,
}

#[derive(Clone)]
enum Card {
    Message { friend: String, who: Who, body: String, at: i64 },
    Request(data::Request),
    Friend { friend: String, who: Who },
    /// Friends who came online while the strip was up, the newest last.
    Online(Vec<String>),
    /// The newest of `waits`.
    Wait,
}

impl Card {
    fn friend(&self) -> Option<&str> {
        match self {
            Card::Message { friend, .. } | Card::Friend { friend, .. } => Some(friend),
            Card::Online(all) => all.last().map(String::as_str),
            _ => None,
        }
    }
}

pub struct NoticeStack {
    store: Entity<Messages>,
    now: Option<Card>,
    queue: VecDeque<Card>,
    /// Chats that wait for you, the newest last: they stay until the chat moves on, and go over the other notices.
    waits: Vec<Wait>,
    reply: Entity<TextareaState>,
    /// When the one showing came in, or began to go.
    since: Instant,
    leaving: bool,
    timer: Option<Task<()>>,
    /// A reply is being written, as last looked at.
    typing: bool,
    _subs: [Subscription; 3],
}

impl EventEmitter<NoticeEvent> for NoticeStack {}

impl NoticeStack {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reply = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 4).submit_on_enter(true).placeholder(t("messages.reply.placeholder")));
        let subs = [
            cx.subscribe_in(&store, window, |this, _, ev: &MessagesEvent, window, cx| match ev {
                MessagesEvent::Notice(n) => this.push((**n).clone(), window, cx),
                MessagesEvent::RequestGone(id) => this.drop_all(|c| matches!(c, Card::Request(r) if r.id == *id), window, cx),
                // Their chat was opened some other way: what is said of them here was seen.
                MessagesEvent::Open(id) => this.drop_all(|c| c.friend() == Some(id), window, cx),
                // The buttons of the request wait for its answer.
                MessagesEvent::Friends if matches!(this.now, Some(Card::Request(_))) => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&reply, window, |this, reply, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                InputEvent::Change => {
                    let v = reply.read(cx).value();
                    if v.encode_utf16().count() > REPLY_MAX {
                        let v = cut(&v, REPLY_MAX);
                        reply.update(cx, |r, cx| {
                            let end = v.len();
                            r.set_value(v, window, cx);
                            r.set_selected_range(end..end, cx);
                        });
                    }
                    this.look(window, cx);
                }
                InputEvent::Focus | InputEvent::Blur => this.look(window, cx),
                _ => {}
            }),
            cx.observe_window_activation(window, |this, window, cx| this.look(window, cx)),
        ];
        NoticeStack { store, now: None, queue: VecDeque::new(), waits: Vec::new(), reply, since: Instant::now(), leaving: false, timer: None, typing: false, _subs: subs }
    }

    fn showing(&self) -> Option<&Card> {
        self.now.as_ref().filter(|_| !self.leaving)
    }

    /// A reply is being written: the notice stays, and what else comes waits behind it.
    fn replying(&self, window: &Window, cx: &App) -> bool {
        let r = self.reply.read(cx);
        matches!(self.showing(), Some(Card::Message { .. })) && (!r.value().trim().is_empty() || (window.is_window_active() && r.focus_handle(cx).is_focused(window)))
    }

    fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.typing = self.replying(window, cx);
        cx.notify();
    }

    /// A card that stays in front is up: a chat that waits for you, or a reply being written. The app's other cards wait
    /// behind it; observers are told when it changes.
    pub fn holds(&self) -> bool {
        match self.showing() {
            Some(Card::Wait) => true,
            Some(Card::Message { .. }) => self.typing,
            _ => false,
        }
    }

    pub fn push(&mut self, n: Notice, window: &mut Window, cx: &mut Context<Self>) {
        let card = match n.kind {
            NoticeKind::Message { friend, who, body } => {
                // The friend you are answering wrote again: their newest words show above your reply.
                if self.replying(window, cx)
                    && let Some(Card::Message { friend: f, body: b, at, .. }) = &mut self.now
                    && *f == friend
                {
                    (*b, *at) = (body, n.at);
                    return cx.notify();
                }
                Card::Message { friend, who, body, at: n.at }
            }
            NoticeKind::Request(r) => Card::Request(r),
            NoticeKind::Friend { friend, who } => Card::Friend { friend, who },
            // Not over a message or a request; several at once share the strip.
            NoticeKind::Online { friend } => {
                let mut all = match self.showing() {
                    Some(Card::Online(all)) => all.clone(),
                    Some(_) => return,
                    None => Vec::new(),
                };
                sfx("online");
                all.retain(|f| *f != friend);
                all.push(friend);
                Card::Online(all)
            }
        };
        self.show(card, window, cx);
    }

    fn show(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        // A chat that needs you stays on top: the others wait behind it.
        let held = matches!(self.showing(), Some(Card::Wait)) && !matches!(card, Card::Wait);
        if held || self.replying(window, cx) {
            return self.queue.push_back(card);
        }
        if self.now.is_none() {
            self.since = Instant::now();
        } else if self.leaving {
            self.since = Instant::now() - IN;
        }
        self.leaving = false;
        self.reply.update(cx, |r, cx| r.set_value("", window, cx));
        let stays = match card {
            Card::Wait => None,
            Card::Online(_) => Some(STRIP),
            _ => Some(PEEK),
        };
        self.now = Some(card);
        // It goes once its time is up, unless a reply is being written in it.
        self.timer = stays.map(|first| {
            cx.spawn_in(window, async move |this, cx| {
                let mut wait = first;
                loop {
                    cx.background_executor().timer(wait).await;
                    let on = this.update_in(cx, |n, window, cx| {
                        let on = n.replying(window, cx);
                        if !on {
                            n.hide(window, cx);
                        }
                        on
                    });
                    if !matches!(on, Ok(true)) {
                        break;
                    }
                    wait = AGAIN;
                }
            })
        });
        cx.notify();
    }

    /// Fades out; then what comes next shows: a chat that needs you first, then what waited.
    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.now.is_none() || self.leaving {
            return;
        }
        (self.leaving, self.since) = (true, Instant::now());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OUT).await;
            let _ = this.update_in(cx, |n, window, cx| {
                if !n.leaving {
                    return;
                }
                (n.now, n.leaving, n.timer) = (None, false, None);
                if !n.waits.is_empty() {
                    n.show(Card::Wait, window, cx);
                } else if let Some(card) = n.queue.pop_front() {
                    n.show(card, window, cx);
                } else {
                    cx.emit(NoticeEvent::Empty);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn drop_all(&mut self, of: impl Fn(&Card) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        self.queue.retain(|c| !of(c));
        if self.showing().is_some_and(of) {
            self.hide(window, cx);
        }
    }

    /// A chat needs you: it goes over whatever shows (that comes back after it); a second one of the same chat takes the
    /// first's place. Do not disturb doesn't hold it back.
    pub fn wait(&mut self, w: Wait, window: &mut Window, cx: &mut Context<Self>) {
        if w.sid.is_empty() {
            return;
        }
        self.waits.retain(|x| x.sid != w.sid);
        self.waits.push(w);
        sfx("wait");
        // A reply being written stays; this comes right after it.
        if self.replying(window, cx) {
            return;
        }
        if let Some(card) = self.showing().filter(|c| !matches!(c, Card::Wait)).cloned() {
            self.queue.push_front(card);
        }
        self.show(Card::Wait, window, cx);
    }

    /// The chat moved on: the next one shows, or what was held back.
    pub fn wait_over(&mut self, sid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.waits.len();
        self.waits.retain(|w| w.sid != sid);
        if self.waits.len() < before && matches!(self.showing(), Some(Card::Wait)) {
            if self.waits.is_empty() { self.hide(window, cx) } else { cx.notify() }
        }
    }

    /// Put away with its ×: the chats waiting now don't come up again.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.now, Some(Card::Wait)) {
            self.waits.clear();
        }
        self.hide(window, cx);
    }

    /// A click on it: the chat it is about.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.showing() {
            Some(Card::Wait) => {
                if let Some(w) = self.waits.pop() {
                    cx.emit(NoticeEvent::Chat(w.sid));
                }
            }
            Some(c) => {
                if let Some(id) = c.friend() {
                    cx.emit(NoticeEvent::Open(id.to_owned()));
                }
            }
            None => return,
        }
        self.hide(window, cx);
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_owned();
        let Some(friend) = self.showing().and_then(Card::friend).map(str::to_owned).filter(|_| !text.is_empty()) else { return };
        self.store.update(cx, |m, cx| m.reply(&friend, text, cx));
        self.hide(window, cx);
    }

    fn who(&self, who: &Who, cx: &mut Context<Self>) -> Div {
        // As they are now, if they are a friend by now.
        let now = self.store.read(cx).friend(&who.id).map(Who::from);
        let w = now.as_ref().unwrap_or(who);
        // Beside the admin's mark there is no room for the tag.
        let short = w.nick || w.admin;
        let name = if short { &w.short } else { &w.handle };
        let shown = div().id("who").min_w_0().child(one_line(name.clone())).when(short, |d| d.tooltip(ui::tip(w.handle.clone())));
        div()
            .flex()
            .items_center()
            .gap(u(6.0))
            .min_w_0()
            .text_color(c("hi"))
            .font_weight(FontWeight::BOLD)
            .child(dot(&w.presence, 8.0, c("panel")))
            .child(shown)
            .when(w.admin, |d| d.child(admin_mark()))
            .when_some(w.xp.as_ref(), |d, x| d.child(level_chip(x.level)))
    }

    /// The strip at the top: what this is, slanted at its right end; who it is from; and its buttons.
    fn head(&self, tag: String, color: &'static str, who: AnyElement, at: Option<i64>, expand: bool, close: bool, cx: &mut Context<Self>) -> Div {
        let x = |id: &'static str, svg: &'static str, size: f32, label: &str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(20.0))
                .rounded(u(4.0))
                .cursor(pointer())
                .hover(|s| s.bg(ca("accent", 0.2)))
                .aria_label(t(label))
                .tooltip(ui::tip(t(label)))
                .child(ui::icon(svg, size, c("dim")))
        };
        let plate = canvas(|_, _, _| {}, move |b, _, window, _| {
            // The card's own corners: a card's top one, both of a strip.
            let r = b.size.height * (8.5 / 28.0);
            let mut path = PathBuilder::fill();
            path.move_to(b.origin + point(r, px(0.0)));
            path.line_to(b.top_right());
            path.line_to(b.bottom_right() - point(b.size.height * (8.0 / 28.0), px(0.0)));
            if close {
                path.line_to(b.bottom_left());
            } else {
                path.line_to(b.bottom_left() + point(r, px(0.0)));
                path.curve_to(b.bottom_left() - point(px(0.0), r), b.bottom_left());
            }
            path.line_to(b.origin + point(px(0.0), r));
            path.curve_to(b.origin + point(r, px(0.0)), b.origin);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, c(color));
            }
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .h(u(28.0))
            .pr(u(6.0))
            .rounded_t(u(8.5))
            .when(!close, |d| d.rounded_b(u(8.5)))
            .bg(linear_gradient(180.0, linear_color_stop(ca(color, 0.16), 0.0), linear_color_stop(ca(color, 0.0), 1.0)))
            .child(div().absolute().inset_0().child(canvas(|_, _, _| {}, move |b, _, window, cx| {
                // `repeating-linear-gradient(90deg, rgba(glow, .07) 0 1px, transparent 1px 18px)`
                let step = f32::from(u(18.0).to_pixels(window.rem_size()));
                let mut x = 0.0;
                while x < f32::from(b.size.width) {
                    window.paint_quad(fill(Bounds { origin: b.origin + point(px(x), px(0.0)), size: size(px(1.0), b.size.height) }, ca(color, 0.07)));
                    x += step;
                }
                let _ = cx;
            }).size_full()))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .pl(u(9.0))
                    .pr(u(14.0))
                    .text_size(u(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c("ink"))
                    .child(plate.absolute().inset_0().size_full())
                    .child(div().relative().child(tag)),
            )
            .child(div().min_w_0().overflow_hidden().child(who))
            .child(div().ml_auto().flex_none().text_size(u(11.0)).text_color(c("dim")).children(at.map(stamp)))
            .when(expand, |d| d.child(x("expand", icons::EXPAND, 0.9, "messages.openChat").on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))))
            .when(close, |d| {
                d.child(x("close", icons::CLOSE, 0.7, "messages.close").on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close(window, cx);
                })))
            })
    }

    fn words(&self, text: impl IntoElement) -> Stateful<Div> {
        div().id("words").pt(u(9.0)).px(u(12.0)).pb(u(4.0)).text_size(u(13.0)).line_height(relative(1.45)).text_color(c("hi")).child(text)
    }

    fn actions(&self, a: Stateful<Div>, b: Stateful<Div>) -> Div {
        div().flex().gap(u(8.0)).pt(u(6.0)).px(u(12.0)).pb(u(12.0)).child(a).child(b)
    }

    fn button(&self, id: &'static str, key: &str, main: bool, off: bool) -> Stateful<Div> {
        let label = t(key);
        div()
            .id(id)
            .flex()
            .items_center()
            .h(u(26.0))
            .px(u(12.0))
            .rounded(u(4.0))
            .border_1()
            .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(ca("accent", 0.5)).text_color(c("txt")) })
            .map(|d| if off { d.opacity(0.5) } else if main { d.cursor(pointer()).hover(|s| s.bg(c("accent-soft"))) } else { d.cursor(pointer()).hover(|s| s.border_color(c("accent")).text_color(c("hi"))) })
            .aria_label(label.clone())
            .child(label)
    }
}

impl Render for NoticeStack {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(card) = self.now.clone() else { return div().into_any_element() };
        let after = self.since.elapsed();
        let still = crate::native::reduce_motion();
        let (opacity, aside) = if self.leaving {
            (1.0 - (after.as_secs_f32() / OUT.as_secs_f32()).min(1.0), 0.0)
        } else {
            let p = 1.0 - (1.0 - (after.as_secs_f32() / IN.as_secs_f32()).min(1.0)).powi(3);
            (p, if still { 0.0 } else { 26.0 * (1.0 - p) })
        };
        if (self.leaving && opacity > 0.0) || (!self.leaving && after < IN) {
            window.request_animation_frame();
        }
        let request = |id: String, yes: bool| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| this.store.update(cx, |m, cx| m.answer(&id, yes, Place::Notice, cx))
        };
        let (color, whole, body) = match &card {
            Card::Message { who, body, at, .. } => {
                let empty = self.reply.read(cx).value().trim().is_empty();
                let focused = self.reply.read(cx).focus_handle(cx).is_focused(window) && window.is_window_active();
                let who = self.who(who, cx).into_any_element();
                let said = self.words(div().line_clamp(3).text_ellipsis().child(body.clone())).cursor(pointer()).tooltip(ui::tip(t("messages.openChat"))).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
                let field = div()
                    .flex()
                    .items_end()
                    .gap(u(8.0))
                    .mt(u(6.0))
                    .mx(u(10.0))
                    .mb(u(10.0))
                    .px(u(8.0))
                    .py(u(6.0))
                    .rounded(u(6.0))
                    .border_1()
                    .border_color(if focused { c("accent") } else { ca("accent", 0.35) })
                    .bg(black().opacity(0.42))
                    .text_size(u(13.0))
                    .line_height(u(20.0))
                    .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(c("accent")).child("$"))
                    .child(div().flex_1().min_w_0().text_color(c("hi")).child(Textarea::new(&self.reply)))
                    .child(
                        div()
                            .id("send")
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(u(20.0))
                            .px(u(7.0))
                            .rounded(u(3.0))
                            .bg(c("accent"))
                            .text_color(c("ink"))
                            .font_weight(FontWeight::BOLD)
                            .aria_label(t("messages.chat.send"))
                            .map(|d| if empty { d.opacity(0.3) } else { d.cursor(pointer()).on_click(cx.listener(|this, _, window, cx| this.send(window, cx))) })
                            .child("⏎"),
                    );
                ("accent", false, div().child(self.head(t("messages.incoming"), "accent", who, Some(*at), true, true, cx)).child(said).child(field))
            }
            Card::Request(r) => {
                let off = self.store.read(cx).answering.contains(&r.id);
                let who = Who { short: r.who.name.clone(), handle: r.who.handle(), presence: "offline".into(), admin: r.who.admin, xp: (r.who.level > 0).then(|| data::WhoXp { level: r.who.level, ..Default::default() }), ..Default::default() };
                let head = self.who(&who, cx).into_any_element();
                let yes = self.button("accept", "messages.accept", true, off).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), true))));
                let no = self.button("decline", "messages.decline", false, off).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), false))));
                (
                    "accent",
                    false,
                    div().child(self.head(t("messages.request.tag"), "accent", head, Some(r.at), false, true, cx)).child(self.words(rich(&t("messages.request.text"), &[("name", &who.handle)]))).child(self.actions(yes, no)),
                )
            }
            Card::Friend { who, .. } => {
                let head = self.who(who, cx).into_any_element();
                let hi = self.button("say-hi", "messages.friend.sayHi", true, false).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
                let later = self.button("later", "messages.friend.later", false, false).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
                ("accent", false, div().child(self.head(t("messages.friend.tag"), "accent", head, None, false, true, cx)).child(self.words(rich(&t("messages.friend.accepted"), &[("name", &who.handle)]))).child(self.actions(hi, later)))
            }
            Card::Online(all) => {
                let more = all.len() - 1;
                let who = self.store.read(cx).who(all.last().map_or("", String::as_str), cx);
                let said = if more > 0 { tp("messages.online.more", &[("count", &more.to_string())]) } else { t("messages.online.one") };
                let who = div()
                    .flex()
                    .gap(u(6.0))
                    .min_w_0()
                    .child(self.who(&who, cx).flex_none().max_w(u(190.0)))
                    .child(one_line(said).text_color(c("dim")))
                    .into_any_element();
                ("green", true, self.head(t("messages.online.tag"), "green", who, None, false, false, cx).pr(u(12.0)))
            }
            Card::Wait => {
                let Some(w) = self.waits.last().cloned() else { return div().into_any_element() };
                let more = self.waits.len() - 1;
                let place = if more > 0 { format!("{} · {}", w.folder, tp("messages.wait.more", &[("count", &more.to_string())])) } else { w.folder };
                let who = div()
                    .flex()
                    .gap(u(6.0))
                    .min_w_0()
                    .child(one_line(w.title).flex_none().max_w(u(176.0)).font_weight(FontWeight::BOLD).text_color(c("hi")))
                    .child(one_line(place).text_color(c("dim")))
                    .into_any_element();
                ("warn", true, div().child(self.head(t("messages.wait.tag"), "warn", who, None, false, true, cx)).child(self.words(div().line_clamp(3).text_ellipsis().child(w.what)).pb(u(11.0))))
            }
        };
        let strip = matches!(card, Card::Online(_));
        div()
            .id("notice")
            .relative()
            .left(u(aside))
            .opacity(opacity)
            .flex()
            .flex_col()
            .map(|d| if strip { d.max_w(u(372.0)) } else { d.w(u(372.0)) })
            .rounded(u(10.0))
            .overflow_hidden()
            // messages.css `.mb`: a sheen from the corner over the glass (`--glass-a` .8), the glow `0 0 26px` and the light top edge;
            // the turning edge goes over it all.
            .bg(linear_gradient(170.0, linear_color_stop(ca("glass-top", 0.8), 0.0), linear_color_stop(ca("surface", 0.8), 0.45)))
            .shadow(vec![
                BoxShadow { color: ca(color, 0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(26.0), spread_radius: px(0.0), inset: false },
                BoxShadow { color: gpui::white().opacity(0.14), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true },
            ])
            .font_family(mono())
            .text_size(u(12.0))
            .line_height(relative(1.4))
            .text_color(c("txt"))
            // A strip and a waiting chat are one button.
            .when(whole, |d| d.cursor(pointer()).aria_label(t("messages.openChat")).tooltip(ui::tip(t("messages.openChat"))).hover(|s| s.border_color(c("hi"))).on_click(cx.listener(|this, _, window, cx| this.open(window, cx))))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(body)
            .child(ui::edge::turning(6.0, 10.0, 1.5))
            .into_any_element()
    }
}

/// messages.js `time`: the hour with two digits ("09:21 PM").
fn stamp(at: i64) -> String {
    let s = data::clock(at);
    if s.chars().nth(1) == Some(':') { format!("0{s}") } else { s }
}

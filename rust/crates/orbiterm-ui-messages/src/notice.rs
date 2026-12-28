//! The small notice in the corner: a new message with a quick reply, a friend request, a new friend, a nudge, somebody online.
//! The app shows `NoticeStack` where it likes (a window of its own at a screen corner); it draws one notice at a time.

use crate::data::{self, Friend};
use crate::parts::{self, dot, level_chip, pic};
use crate::store::{Messages, MessagesEvent, Notice, NoticeKind, PEEK_SECS, STRIP_SECS};
use crate::text;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_ui::{self as ui, c, ca, em, icons, one_line};
use std::collections::VecDeque;
use std::time::Duration;

/// What a notice asks of the app.
pub enum NoticeEvent {
    /// Show the chat with this friend.
    Open(String),
    /// A click on a chat that waits for you: show that chat (its session id).
    Chat(String),
    /// Nothing is showing any more: the window can go.
    Empty,
    /// A notice came: the window can show.
    Showing,
    /// The notice showing now is this tall, in em (one em is the app's text size); sent with every change.
    Resize(f32),
}

/// A chat that waits for the user (an approval, a question), as the app's wait notifier finds it.
#[derive(Clone, Debug)]
pub struct Wait {
    pub sid: String,
    pub title: String,
    pub folder: String,
    pub what: String,
}

/// How wide the notice is, in em.
pub const WIDTH_EM: f32 = 30.0;

impl EventEmitter<NoticeEvent> for NoticeStack {}

pub struct NoticeStack {
    store: Entity<Messages>,
    queue: VecDeque<Notice>,
    now: Option<Notice>,
    /// Chats that wait for you, the newest last; they stay until the chat moves on, and go over the other notices.
    waits: Vec<Wait>,
    wait_on: bool,
    height: f32,
    reply: Entity<InputState>,
    hovered: bool,
    timer: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl NoticeStack {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reply = cx.new(|cx| InputState::new(window, cx).placeholder(t("messages.reply.placeholder")));
        let subs = vec![
            cx.subscribe_in(&store, window, |this, _, ev: &MessagesEvent, window, cx| {
                if let MessagesEvent::Notice(n) = ev {
                    this.push(n.clone(), window, cx);
                }
            }),
            cx.subscribe_in(&reply, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.send(window, cx),
                InputEvent::Change => {
                    // Writing a reply keeps the notice: its clock stops.
                    if !input.read(cx).value().is_empty() {
                        this.timer = None;
                    }
                }
                _ => {}
            }),
        ];
        NoticeStack { store, queue: VecDeque::new(), now: None, waits: Vec::new(), wait_on: false, height: 0.0, reply, hovered: false, timer: None, _subs: subs }
    }

    fn viewing(&self, n: &Notice, cx: &App) -> bool {
        match &n.kind {
            NoticeKind::Message { friend, .. } | NoticeKind::Nudge { friend, .. } => self.store.read(cx).reading(friend),
            _ => false,
        }
    }

    pub fn push(&mut self, n: Notice, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewing(&n, cx) {
            return;
        }
        // A second message from the same friend takes the place of the first.
        if let NoticeKind::Message { friend, .. } = &n.kind {
            if self.wait_on {
                self.queue.retain(|q| !matches!(&q.kind, NoticeKind::Message { friend: f, .. } if f == friend));
                self.queue.push_back(n);
                return;
            }
            if let Some(cur) = self.now.as_mut().filter(|c| matches!(&c.kind, NoticeKind::Message { friend: f, .. } if f == friend)) {
                *cur = n;
                self.arm(cx);
                cx.notify();
                return;
            }
            self.queue.retain(|q| !matches!(&q.kind, NoticeKind::Message { friend: f, .. } if f == friend));
        }
        self.queue.push_back(n);
        if self.now.is_none() && !self.wait_on {
            self.next(window, cx);
        }
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.timer = None;
        self.reply.update(cx, |i, cx| i.set_value("", window, cx));
        // A chat that needs you comes before anything that waits.
        self.wait_on = !self.waits.is_empty();
        self.now = if self.wait_on { None } else { self.queue.pop_front() };
        if self.wait_on || self.now.is_some() {
            if self.now.is_some() {
                self.arm(cx);
            }
            cx.emit(NoticeEvent::Showing);
        } else {
            cx.emit(NoticeEvent::Empty);
        }
        self.resized(cx);
        cx.notify();
    }

    /// The height of what shows now, in em: the header, the padding and the lines of text.
    pub fn height_em(&self) -> f32 {
        let lines = |chars: usize| (chars as f32 / 34.0).ceil().clamp(1.0, 3.0);
        let head = 2.5;
        if self.wait_on {
            return head + 0.7 + lines(self.waits.last().map_or(0, |w| w.what.chars().count())) * 1.5 + 1.0;
        }
        match self.now.as_ref().map(|n| &n.kind) {
            None => 0.0,
            Some(NoticeKind::Online { .. }) => head + 0.5 + 1.6 + 0.8,
            Some(NoticeKind::Message { body, .. }) => head + 0.7 + lines(body.chars().count()) * 1.5 + 0.6 + 2.6 + 0.8,
            Some(NoticeKind::Request { .. } | NoticeKind::Friend { .. }) => head + 0.7 + 1.6 + 0.6 + 2.3 + 0.8,
            Some(NoticeKind::Nudge { .. }) => head + 0.7 + 3.4 + 0.6 + 2.6 + 0.8,
        }
    }

    fn resized(&mut self, cx: &mut Context<Self>) {
        let h = self.height_em();
        if (h - self.height).abs() > 0.01 {
            self.height = h;
            cx.emit(NoticeEvent::Resize(h));
        }
    }

    /// A chat needs you: it goes over whatever shows (that comes back after it), a second one for the same chat takes the
    /// first's place, and it stays until the chat moves on or it is put away.
    pub fn wait(&mut self, w: Wait, window: &mut Window, cx: &mut Context<Self>) {
        if w.sid.is_empty() {
            return;
        }
        self.waits.retain(|x| x.sid != w.sid);
        self.waits.push(w);
        // A reply being written stays; this comes right after it.
        if self.now.is_some() && !self.reply.read(cx).value().is_empty() {
            return;
        }
        if let Some(n) = self.now.take() {
            self.queue.push_front(n);
        }
        self.timer = None;
        self.wait_on = true;
        cx.emit(NoticeEvent::Showing);
        self.resized(cx);
        cx.notify();
        let _ = window;
    }

    /// The chat moved on: it goes from the list, and the next one shows, or what was held back.
    pub fn wait_over(&mut self, sid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.waits.len();
        self.waits.retain(|w| w.sid != sid);
        if self.waits.len() == before {
            return;
        }
        if self.wait_on {
            if self.waits.is_empty() { self.next(window, cx) } else {
                self.resized(cx);
                cx.notify();
            }
        }
    }

    /// How long it stays: the clock runs only while a notice is showing, and not while the pointer is on it.
    fn arm(&mut self, cx: &mut Context<Self>) {
        let secs = match self.now.as_ref().map(|n| &n.kind) {
            Some(NoticeKind::Online { .. }) => STRIP_SECS,
            Some(_) => PEEK_SECS,
            None => return,
        };
        let n = self.now.as_ref().map_or(0, |n| n.n);
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(secs)).await;
            let _ = this.update_in(cx, |p, window, cx| {
                if p.hovered || p.now.as_ref().map(|c| c.n) != Some(n) {
                    return;
                }
                p.next(window, cx);
            });
        }));
    }

    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.next(window, cx);
    }

    fn friend_of(&self, n: &Notice, cx: &App) -> Option<Friend> {
        let id = match &n.kind {
            NoticeKind::Message { friend, .. } | NoticeKind::Friend { friend } | NoticeKind::Nudge { friend, .. } | NoticeKind::Online { friend } => friend,
            NoticeKind::Request { .. } => return None,
        };
        self.store.read(cx).friend(id).cloned()
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_owned();
        let Some(n) = self.now.clone() else { return };
        let (NoticeKind::Message { friend, .. } | NoticeKind::Nudge { friend, .. }) = n.kind else { return };
        if text.is_empty() {
            return;
        }
        self.store.update(cx, |m, cx| {
            m.send(&friend, text, None, cx);
            m.read(&friend, cx);
        });
        self.next(window, cx);
    }

    fn open(&mut self, friend: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(NoticeEvent::Open(friend));
        self.next(window, cx);
    }

    fn tag(&self, label: String, strong: bool) -> Div {
        div()
            .flex_none()
            .px(em(0.6))
            .h(em(1.5))
            .flex()
            .items_center()
            .text_size(em(0.74))
            .font_weight(FontWeight::BOLD)
            .map(|d| if strong { d.bg(c("accent")).text_color(c("ink")) } else { d.bg(c("green")).text_color(c("ink")) })
            .child(label)
    }
}

impl NoticeStack {
    /// A chat that needs you: which one, where, what it asks for, how many more wait. A click opens it.
    fn wait_card(&mut self, w: Wait, cx: &mut Context<Self>) -> Stateful<Div> {
        let more = self.waits.len() - 1;
        let sid = w.sid.clone();
        let sub = if more > 0 { format!("{} · {}", w.folder, tp("messages.wait.more", &[("count", &more.to_string())])) } else { w.folder.clone() };
        div()
            .id("notice-wait")
            .flex()
            .flex_col()
            .w(em(WIDTH_EM))
            .rounded(em(0.5))
            .border_1()
            .border_color(c("warn"))
            .bg(c("panel"))
            .shadow_lg()
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.bg(ca("warn", 0.08)))
            .aria_label(t("messages.openChat"))
            .tooltip(ui::tip(t("messages.openChat")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .h(em(2.4))
                    .pr(em(0.5))
                    .border_b_1()
                    .border_color(ui::hair())
                    .bg(ca("warn", 0.1))
                    .child(div().flex_none().px(em(0.6)).h(em(1.5)).flex().items_center().bg(c("warn")).text_color(c("ink")).text_size(em(0.74)).font_weight(FontWeight::BOLD).child(t("messages.wait.tag")))
                    .child(
                        div().flex().items_baseline().gap(em(0.5)).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(w.title.clone())).child(div().text_size(em(0.88)).text_color(c("dim")).child(sub)),
                    )
                    .child(ui::icon_button("wait-close", icons::CLOSE, t("messages.close")).size(em(1.7)).on_click(cx.listener(|this, _, window, cx| {
                        // Put away: the chats waiting now don't pop up again.
                        this.waits.clear();
                        this.next(window, cx);
                        cx.stop_propagation();
                    }))),
            )
            .child(div().px(em(0.9)).pt(em(0.7)).pb(em(1.0)).text_color(c("hi")).line_clamp(3).child(w.what))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.waits.retain(|x| x.sid != sid);
                cx.emit(NoticeEvent::Chat(sid.clone()));
                this.next(window, cx);
            }))
    }
}

impl Render for NoticeStack {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.wait_on
            && let Some(w) = self.waits.last().cloned()
        {
            return self.wait_card(w, cx).into_any_element();
        }
        let Some(n) = self.now.clone() else { return div().into_any_element() };
        self.resized(cx);
        let friend = self.friend_of(&n, cx);
        let (name, presence, level, avatar) = match (&friend, &n.kind) {
            (Some(f), _) => (f.short(), f.presence.clone(), f.level, f.avatar.clone()),
            (None, NoticeKind::Request { who, .. }) => (who.name.clone(), "online".into(), who.level, who.avatar.clone()),
            _ => (t("messages.chat.them"), "offline".into(), 0, None),
        };
        let fid = match &n.kind {
            NoticeKind::Message { friend, .. } | NoticeKind::Friend { friend } | NoticeKind::Nudge { friend, .. } | NoticeKind::Online { friend } => friend.clone(),
            NoticeKind::Request { who, .. } => who.id.clone(),
        };
        let (label, strong) = match &n.kind {
            NoticeKind::Message { .. } => (t("messages.incoming"), true),
            NoticeKind::Request { .. } => (t("messages.request.tag"), true),
            NoticeKind::Friend { .. } => (t("messages.friend.tag"), true),
            NoticeKind::Nudge { .. } => (t("messages.nudge.tag"), true),
            NoticeKind::Online { .. } => (t("messages.online.tag"), false),
        };
        let open_id = fid.clone();
        let header = div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .h(em(2.4))
            .pl(em(0.0))
            .pr(em(0.5))
            .border_b_1()
            .border_color(ui::hair())
            .child(self.tag(label, strong))
            .child(dot(&presence, 0.65, c("panel")))
            .child(one_line(name.clone()).flex_1().text_color(c("hi")).font_weight(FontWeight::BOLD))
            .when(level > 0, |d| d.child(level_chip(level)))
            .child(div().text_size(em(0.8)).text_color(c("dim")).child(data::clock(data::now())))
            .child(ui::icon_button("notice-open", icons::EXPAND, t("messages.openChat")).size(em(1.7)).on_click(cx.listener(move |this, _, window, cx| this.open(open_id.clone(), window, cx))))
            .child(ui::icon_button("notice-close", icons::CLOSE, t("messages.closeBtn")).size(em(1.7)).on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))));
        let reply_row = {
            div()
                .flex()
                .items_center()
                .gap(em(0.5))
                .mt(em(0.6))
                .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).child("$"))
                .child(div().flex_1().child(ui::field(Input::new(&self.reply))))
                .child(ui::icon_button("notice-send", icons::SEND, t("messages.chat.send")).on_click(cx.listener(|this, _, window, cx| this.send(window, cx))))
        };
        let body: Div = match &n.kind {
            NoticeKind::Message { body, sealed, .. } => {
                let said = if *sealed { t("social.preview.sealed") } else { data::preview(body, false) };
                let said = if said.is_empty() { text::quote_line(body) } else { said };
                div().flex().flex_col().child(div().max_h(em(4.8)).overflow_hidden().text_color(c("txt")).line_clamp(3).child(said)).child(reply_row)
            }
            NoticeKind::Request { id, who } => {
                let (a, d) = (id.clone(), id.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap(em(0.6))
                    .child(parts::rich(&tp("messages.request.text", &[("name", &who.handle())]), c("txt")))
                    .child(
                        div()
                            .flex()
                            .gap(em(0.5))
                            .child(ui::controls::button("notice-accept", t("messages.accept"), ui::controls::Look::Main).on_click(cx.listener(move |this, _, window, cx| {
                                this.store.update(cx, |m, cx| m.accept(&a, cx));
                                this.next(window, cx);
                            })))
                            .child(ui::controls::button("notice-decline", t("messages.decline"), ui::controls::Look::Quiet).on_click(cx.listener(move |this, _, window, cx| {
                                this.store.update(cx, |m, cx| m.decline(&d, cx));
                                this.next(window, cx);
                            }))),
                    )
            }
            NoticeKind::Friend { .. } => {
                let hi = fid.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(em(0.6))
                    .child(parts::rich(&tp("messages.friend.accepted", &[("name", &name)]), c("txt")))
                    .child(
                        div()
                            .flex()
                            .gap(em(0.5))
                            .child(ui::controls::button("notice-hi", t("messages.friend.sayHi"), ui::controls::Look::Main).on_click(cx.listener(move |this, _, window, cx| this.open(hi.clone(), window, cx))))
                            .child(ui::controls::button("notice-later", t("messages.friend.later"), ui::controls::Look::Quiet).on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))),
                    )
            }
            NoticeKind::Nudge { said, .. } => {
                let line = tp("messages.nudge.line", &[("name", &name)]);
                let meta = match said {
                    Some((s, at)) => tp("messages.last.them", &[("said", &text::quote_line(s)), ("ago", &data::ago(*at))]),
                    None => t("messages.last.none"),
                };
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(em(0.8))
                            .child(
                                div()
                                    .relative()
                                    .child(pic(avatar.as_deref(), &name, 3.0, &presence, cx))
                                    .child(div().absolute().right(em(-0.3)).top(em(-0.3)).size(em(1.5)).rounded_full().bg(c("accent")).flex().items_center().justify_center().child(ui::icon(icons::NUDGE, 0.95, c("ink")))),
                            )
                            .child(div().flex().flex_col().min_w_0().flex_1().justify_center().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(line)).child(div().text_size(em(0.88)).text_color(c("txt3")).child(parts::rich(&meta, c("txt3"))))),
                    )
                    .child(reply_row)
            }
            NoticeKind::Online { .. } => div().flex().items_center().gap(em(0.5)).text_color(c("txt2")).child(div().text_color(c("green")).font_weight(FontWeight::BOLD).child(name.clone())).child(t("messages.online.one")),
        };
        let thin = matches!(n.kind, NoticeKind::Online { .. });
        let this = cx.entity();
        div()
            .id("notice")
            .font_family(crate::sans())
            .on_hover(move |hovered, window, cx| {
                this.update(cx, |p, cx| {
                    p.hovered = *hovered;
                    // Leaving it starts the clock again, unless a reply is being written.
                    if !hovered && p.timer.is_none() && p.reply.read(cx).value().is_empty() {
                        let _ = window;
                        p.arm(cx);
                    }
                });
            })
            .flex()
            .flex_col()
            .w(em(30.0))
            .rounded(em(0.5))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .shadow_lg()
            .overflow_hidden()
            .child(header)
            .child(div().p(em(0.8)).pt(em(if thin { 0.5 } else { 0.7 })).child(body))
            .into_any_element()
    }
}

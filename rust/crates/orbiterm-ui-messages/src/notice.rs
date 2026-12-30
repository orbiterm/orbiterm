//! The small notice in the corner of the screen: a new message with a quick reply, a friend request, a new friend, somebody
//! online, a chat that waits for you or finished (messages.js, the NOTICES half). It shows one at a time; the app's window at the corner
//! holds it, and is told with every change.

mod cards;
mod pieces;
mod queue;

use crate::data::{self, Who};
use crate::store::{Messages, MessagesEvent, Notice, NoticeKind, Place};
use crate::{parts, sfx, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, InputEditorStyle, InputEvent, Textarea, TextareaState};
use orbiterm_base::text::cut_utf16 as cut;
use orbiterm_base::{t, tp};
use orbiterm_ui::notice::{self, Coming, Look, Stand, Tag, tag_words, whose};
use orbiterm_ui::person::{Mark, admin_mark, dot, level_chip};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::tagged::styled_as as rich_as;
use orbiterm_ui::{self as ui, c, ca, icons};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const PEEK: Duration = Duration::from_secs(12);
const STRIP: Duration = Duration::from_secs(6);
/// A chat that finished this long ago is no news any more: other notices were in its way.
const STALE: Duration = Duration::from_secs(60);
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
    /// A click on a chat that waits for you, or finished: show that chat (its session id).
    Chat(String),
    /// Nothing is showing any more.
    Empty,
}

/// A chat that waits for the user (an approval, a question) or finished, as the app's watch finds it.
#[derive(Clone, Debug)]
pub struct Wait {
    pub sid: String,
    pub title: String,
    pub folder: String,
    pub what: String,
    /// It comes without a sound: the app is in front, whose own ping says it.
    pub quiet: bool,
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
    /// The newest of `dones`.
    Done,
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
    /// Chats that finished while you looked elsewhere, the newest last, and when.
    dones: Vec<(Wait, Instant)>,
    /// Another card of the corner is up or comes next that a finished chat's stays behind.
    behind: bool,
    reply: Entity<TextareaState>,
    /// The reply box's words as last set.
    holder: String,
    /// When the one showing came in, or began to go.
    since: Instant,
    leaving: bool,
    timer: Option<Task<()>>,
    /// Another card of the corner is up: who came online isn't said over it.
    pub covered: bool,
    coming: Coming,
    /// The pointer is on a card that is one button.
    over: bool,
    /// The pointer is on the strip's ×: the card's own label would lie over the strip there.
    on_close: bool,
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
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            }),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        NoticeStack { store, now: None, queue: VecDeque::new(), waits: Vec::new(), dones: Vec::new(), behind: false, reply, holder: t("messages.reply.placeholder"), since: Instant::now(), leaving: false, timer: None, covered: false, coming: Coming::default(), over: false, on_close: false, _subs: subs }
    }
}

impl Render for NoticeStack {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(card) = self.now.clone() else {
            self.over = false;
            return div().into_any_element();
        };
        // The words follow the language the app has now.
        let holder = t("messages.reply.placeholder");
        if self.holder != holder {
            self.reply.update(cx, |r, cx| r.set_placeholder(holder.clone(), window, cx));
            self.holder = holder;
        }
        let after = self.since.elapsed();
        let ms = after.as_secs_f32() * 1000.0;
        let stand = if self.leaving { Stand::leaving(ms) } else { Stand::coming(ms) };
        if after < if self.leaving { OUT } else { IN } {
            window.request_animation_frame();
        }
        let light = stand.light * if self.over { 1.15 } else { 1.0 };
        let (color, whole, body) = match &card {
            Card::Message { who, body, at, .. } => self.message_card(who, body, at, light, window, cx),
            Card::Request(r) => self.request_card(r, light, cx),
            Card::Friend { who, .. } => self.friend_card(who, light, cx),
            Card::Online(all) => self.online_card(all, light, cx),
            Card::Wait | Card::Done => match if matches!(card, Card::Wait) { self.wait_card(light, cx) } else { self.done_card(light, cx) } {
                Some(card) => card,
                None => return div().into_any_element(),
            },
        };
        let strip = matches!(card, Card::Online(_) | Card::Done);
        let look = Look { light, ..Look::new(c(color)) };
        let look = match card {
            Card::Wait => look.edge([c("warn"), c("amber"), c("accent"), c("warn")], 2.4),
            Card::Done => look.edge([c("cyan"), c("accent"), c("cyan")], 6.0),
            _ => look,
        };
        let card = notice::card(look, body)
            .id("notice")
            .map(|d| if strip { d.max_w(u(372.0)) } else { d.w(u(372.0)) })
            .occlude()
            // A strip and a chat's card are one button.
            .when(whole, |d| {
                d.cursor(pointer())
                    .aria_label(t("messages.openChat"))
                    .when(!self.on_close, |d| d.tooltip(ui::tip(t("messages.openChat"))))
                    .on_hover(cx.listener(|this, over: &bool, _, cx| {
                        this.over = *over;
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
            })
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }));
        self.coming.place(stand, card).into_any_element()
    }
}

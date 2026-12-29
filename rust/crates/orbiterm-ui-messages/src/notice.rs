//! The small notice in the corner of the screen: a new message with a quick reply, a friend request, a new friend, somebody
//! online, a chat that waits for you (messages.js, the NOTICES half). It shows one at a time; the app's window at the corner
//! holds it, and is told with every change.

mod pieces;
mod queue;

use crate::chat::cut;
use crate::data::{self, Who};
use crate::parts;
use crate::store::{Messages, MessagesEvent, Notice, NoticeKind, Place};
use crate::{sfx, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_ui::notice::{self, Coming, Look, Stand, Tag, tag_words};
use orbiterm_ui::person::{self, Mark, admin_mark, dot, level_chip};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::tagged::styled_as as rich_as;
use orbiterm_ui::{self as ui, c, ca, icons};
use pieces::whose;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const PEEK: Duration = Duration::from_secs(12);
const STRIP: Duration = Duration::from_secs(6);
/// A reply being written holds the notice: looked at again this often.
const AGAIN: Duration = Duration::from_secs(3);
const IN: Duration = Duration::from_millis(420);
/// A nudge's card jolts this long after it came in.
const NUDGE_AFTER: Duration = Duration::from_millis(400);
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
    Nudge { friend: String, who: Who, at: i64, quiet: bool },
    /// Friends who came online while the strip was up, the newest last.
    Online(Vec<String>),
    /// The newest of `waits`.
    Wait,
}

impl Card {
    fn friend(&self) -> Option<&str> {
        match self {
            Card::Message { friend, .. } | Card::Friend { friend, .. } | Card::Nudge { friend, .. } => Some(friend),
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
        NoticeStack { store, now: None, queue: VecDeque::new(), waits: Vec::new(), reply, holder: t("messages.reply.placeholder"), since: Instant::now(), leaving: false, timer: None, covered: false, coming: Coming::default(), over: false, _subs: subs }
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
        let still = crate::native::reduce_motion();
        let ms = after.as_secs_f32() * 1000.0;
        let stand = match () {
            _ if self.leaving => Stand::leaving(ms),
            // With reduced motion only the nudge stands there at once.
            _ if still && matches!(card, Card::Nudge { .. }) => Stand::HERE,
            _ => Stand::coming(ms),
        };
        // `.mb.peek.nudge.in`: one jolt as it lands, the window's keyframes at three quarters, 0.4 s after it came; a quiet card has none.
        let jolt = match &card {
            Card::Nudge { quiet: false, .. } if !self.leaving && !still => after.checked_sub(NUDGE_AFTER).and_then(parts::jolt_css).map_or((0.0, 0.0), |(x, y)| (x * 0.75, y * 0.75)),
            _ => (0.0, 0.0),
        };
        let ring = match &card {
            Card::Nudge { .. } if still && !self.leaving => parts::ring(after),
            _ => None,
        };
        let jolting = matches!(card, Card::Nudge { quiet: false, .. }) && !still && after < NUDGE_AFTER + Duration::from_millis(1400);
        if (self.leaving && after < OUT) || (!self.leaving && (after < IN || jolting || ring.is_some())) {
            window.request_animation_frame();
        }
        let request = |id: String, yes: bool| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| this.store.update(cx, |m, cx| m.answer(&id, yes, Place::Notice, cx))
        };
        let mut aria = None;
        let light = stand.light * if self.over { 1.15 } else { 1.0 };
        let tag = |key: &str, color: &'static str| Tag::new(tag_words(&t(key)), c(color)).light(light);
        let (color, whole, body) = match &card {
            Card::Message { who, body, at, .. } => {
                let who = self.who(who, cx).into_any_element();
                let said = self.words(div().line_clamp(3).text_ellipsis().child(body.clone())).cursor(pointer()).tooltip(ui::tip(t("messages.openChat"))).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
                let field = self.reply_box(window, cx);
                ("accent", false, div().child(self.head(tag("messages.incoming", "accent"), "accent", who, Some(*at), true, cx)).child(said).child(field))
            }
            Card::Nudge { who, at, quiet: _, .. } => {
                let field = self.reply_box(window, cx);
                let friend = self.store.read(cx).friend(&who.id).cloned();
                let now = friend.as_ref().map(Who::from);
                let per = now.as_ref().unwrap_or(who);
                let line = tp("messages.nudge.line", &[("name", &per.short)]);
                let said = friend.as_ref().and_then(|f| f.last.as_ref()).map(|l| orbiterm_cloud::social::preview(&l.body, l.sealed));
                aria = Some(match said {
                    Some(said) => tp("messages.nudge.aria.last", &[("line", &line), ("said", &said)]),
                    None => tp("messages.nudge.aria", &[("line", &line)]),
                });
                let meta: AnyElement = match friend.as_ref().and_then(|f| f.last.as_ref()) {
                    Some(l) => rich_as(&tp(if l.mine { "messages.last.you" } else { "messages.last.them" }, &[("said", &orbiterm_cloud::social::preview(&l.body, l.sealed)), ("ago", &ui::fmt::passed(l.at as f64))]), &[], c("txt2"), FontWeight::NORMAL).into_any_element(),
                    None => t("messages.last.none").into_any_element(),
                };
                let head = self.who(who, cx).into_any_element();
                let mark = svg().data(parts::NUDGE.as_bytes()).size(u(13.0)).text_color(c("ink"));
                let nudge = Tag::new(div().flex().items_center().gap(u(6.0)).child(mark).child(tag_words(&t("messages.nudge.tag"))), c("accent-soft"));
                let picture = person::face(per.avatar.as_deref(), &per.short, per.xp.as_ref().map_or(0, |x| x.level), 44.0, 4.0, cx).text_size(u(18.0));
                let mark = div()
                    .absolute()
                    .right(u(-6.0))
                    .bottom(u(-6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(u(22.0))
                    .rounded_full()
                    .bg(c("glass-top"))
                    .shadow(vec![BoxShadow { color: c("surface"), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }, BoxShadow { color: ca("accent-soft", 0.55), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true }])
                    .child(svg().data(parts::NUDGE.as_bytes()).size(u(14.0)).text_color(c("accent-soft")));
                let one = div()
                    .id("nudge-one")
                    .flex()
                    .items_center()
                    .gap(u(12.0))
                    .pt(u(12.0))
                    .px(u(12.0))
                    .pb(u(4.0))
                    .cursor(pointer())
                    .tooltip(ui::tip(t("messages.openChat")))
                    .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
                    .child(div().relative().flex_none().when_some(ring, |d, k| d.rounded(u(4.0)).shadow(vec![parts::ring_shadow(k, window.rem_size())])).child(picture).child(mark))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::BOLD).text_size(u(14.0)).line_height(relative(1.35)).text_color(c("hi")).child(line))
                            .child(div().mt(u(2.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(u(12.0)).line_height(relative(1.4)).text_color(c("txt3")).child(meta)),
                    );
                ("accent-soft", false, div().child(self.head(nudge.light(light), "accent-soft", head, Some(*at), true, cx)).child(one).child(field))
            }
            Card::Request(r) => {
                let off = self.store.read(cx).answering.contains(&r.id);
                let who = Who { short: r.who.name.clone(), handle: r.who.handle(), presence: "offline".into(), admin: r.who.admin, xp: Some(r.who.xp_level).filter(|l| *l > 0).or_else(|| self.store.read(cx).friend(&r.who.id).map(|f| f.level).filter(|l| *l > 0)).map(|level| data::WhoXp { level, ..Default::default() }), ..Default::default() };
                let head = self.who(&who, cx).into_any_element();
                let yes = self.button("accept", "messages.accept", true, off).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), true))));
                let no = self.button("decline", "messages.decline", false, off).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), false))));
                (
                    "accent",
                    false,
                    div().child(self.head(tag("messages.request.tag", "accent"), "accent", head, Some(r.at), false, cx)).child(self.words(rich_as(&t("messages.request.text"), &[("name", &who.handle)], c("accent-soft"), FontWeight::NORMAL))).child(self.actions(yes, no)),
                )
            }
            Card::Friend { who, .. } => {
                let head = self.who(who, cx).into_any_element();
                let hi = self.button("say-hi", "messages.friend.sayHi", true, false).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
                let later = self.button("later", "messages.friend.later", false, false).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
                ("accent", false, div().child(self.head(tag("messages.friend.tag", "accent"), "accent", head, None, false, cx)).child(self.words(rich_as(&t("messages.friend.accepted"), &[("name", &who.handle)], c("accent-soft"), FontWeight::NORMAL))).child(self.actions(hi, later)))
            }
            Card::Online(all) => {
                let more = all.len() - 1;
                let who = self.store.read(cx).who(all.last().map_or("", String::as_str), cx);
                let said = if more > 0 { tp("messages.online.more", &[("count", &more.to_string())]) } else { t("messages.online.one") };
                let who = self.who(&who, cx).child(div().flex_none().text_size(u(10.0)).font_weight(FontWeight::NORMAL).text_color(c("dim")).child(said));
                ("green", true, notice::head(Tag::strip(tag_words(&t("messages.online.tag")), c("green")).light(light), [who.into_any_element()]))
            }
            Card::Wait => {
                let Some(w) = self.waits.last().cloned() else { return div().into_any_element() };
                let more = self.waits.len() - 1;
                let place = if more > 0 { format!("{} · {}", w.folder, tp("messages.wait.more", &[("count", &more.to_string())])) } else { w.folder };
                let who = whose().child(div().flex_none().child(w.title)).child(div().flex_none().text_size(u(10.0)).font_weight(FontWeight::NORMAL).text_color(c("dim")).child(place)).into_any_element();
                ("warn", true, div().child(self.head(tag("messages.wait.tag", "warn"), "warn", who, None, false, cx)).child(self.words(div().line_clamp(3).text_ellipsis().child(w.what)).pb(u(11.0))))
            }
        };
        let strip = matches!(card, Card::Online(_));
        let look = Look { light, ..Look::new(c(color)) };
        let look = if matches!(card, Card::Wait) { look.edge([c("warn"), c("amber"), c("accent"), c("warn")], 2.4) } else { look };
        let card = notice::card(look, body)
            .id("notice")
            .when_some(aria, |d, label| d.aria_label(label))
            .left(u(jolt.0))
            .top(u(jolt.1))
            .map(|d| if strip { d.max_w(u(372.0)) } else { d.w(u(372.0)) })
            .occlude()
            // A strip and a waiting chat are one button.
            .when(whole, |d| {
                d.cursor(pointer())
                    .aria_label(t("messages.openChat"))
                    .tooltip(ui::tip(t("messages.openChat")))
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

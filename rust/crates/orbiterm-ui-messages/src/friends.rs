//! The friends page: you, adding someone, the requests in and out, and everyone you know (cloud.js renderSocial).

use crate::data::{self, Friend, Request};
use crate::parts::{self, count_chip, dot, level_chip, marked, pic, rank_color, rich};
use crate::store::{Messages, MessagesEvent};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::{Look, button, off, segments};
use orbiterm_ui::menu::Menu;
use orbiterm_ui::pages::Page;
use orbiterm_ui::{self as ui, c, ca, em, icons, one_line};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq)]
enum Seg {
    All,
    Online,
}

/// How what was typed in the add field reads.
#[derive(Clone, PartialEq)]
enum Note {
    None,
    Ready,
    NeedTag(String),
    Sent(String),
    Error(String),
}

pub struct FriendsPage {
    store: Entity<Messages>,
    search: Entity<InputState>,
    add: Entity<InputState>,
    seg: Seg,
    note: Note,
    sending: bool,
    add_clear: bool,
    answering: HashSet<String>,
    menu: Option<(Entity<Menu>, Subscription)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

static ADD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.-]+( [A-Za-z0-9_.-]+)*#\d{1,4}$").expect("a fixed pattern"));

/// Names are compared without case and accents (ı as i).
/// A request's refusal in words: cloud.request.err.<code>, else the generic error.
fn error_text(e: &orbiterm_cloud::client::ApiError) -> String {
    let key = format!("cloud.request.err.{}", e.code);
    let said = t(&key);
    if said != key { said } else { e.message() }
}

fn fold(s: &str) -> String {
    s.to_lowercase().replace('ı', "i").chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect()
}

impl Focusable for FriendsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for FriendsPage {
    fn title(&self, _: &App) -> SharedString {
        t("cloud.friends.title").into()
    }

    fn icon(&self) -> &'static str {
        icons::PEOPLE
    }
}

impl FriendsPage {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.friends.search")));
        let add = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.friends.addPlaceholder")));
        let mut subs = vec![cx.observe(&store, |_, _, cx| cx.notify())];
        subs.push(cx.subscribe(&store, |_, _, _: &MessagesEvent, cx| cx.notify()));
        subs.push(cx.subscribe_in(&search, window, |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::Change = ev {
                this.searched(input.read(cx).value().to_string(), window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&add, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                this.typed(&input.read(cx).value(), cx);
            }
            InputEvent::PressEnter { .. } => this.send(cx),
            _ => {}
        }));
        let page = FriendsPage { store, search, add, seg: Seg::All, note: Note::None, sending: false, add_clear: false, answering: HashSet::new(), menu: None, scroll: ScrollHandle::new(), focus: cx.focus_handle(), _subs: subs };
        page.store.update(cx, |m, cx| {
            if !m.loaded {
                m.load(cx);
            }
        });
        page
    }

    /// A search with no friend in it hands its name to "Add a friend", with # after it.
    fn searched(&mut self, q: String, window: &mut Window, cx: &mut Context<Self>) {
        let typed = q.trim().to_owned();
        let none = !typed.is_empty() && !self.matches(&typed, cx);
        let current = self.add.read(cx).value().to_string();
        if none && (current.is_empty() || current.ends_with('#')) {
            let fill = if Regex::new(r"#\d{1,4}$").is_ok_and(|r| r.is_match(&typed)) { typed.clone() } else { format!("{}#", typed.split('#').next().unwrap_or("")) };
            self.add.update(cx, |i, cx| i.set_value(fill, window, cx));
        }
        cx.notify();
    }

    fn matches(&self, q: &str, cx: &App) -> bool {
        let q = fold(q);
        self.store.read(cx).list.iter().any(|f| fold(&format!("{} {}{}", f.nick.clone().unwrap_or_default(), f.name, data::tag4(f.tag))).contains(&q))
    }

    fn typed(&mut self, v: &str, cx: &mut Context<Self>) {
        let v = v.trim();
        self.note = if v.is_empty() {
            Note::None
        } else if ADD_RE.is_match(v) {
            Note::Ready
        } else if let Some((name, tag)) = v.split_once('#') {
            if !name.is_empty() && tag.is_empty() { Note::NeedTag(name.to_owned()) } else { Note::None }
        } else {
            Note::None
        };
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let v = self.add.read(cx).value().trim().to_owned();
        if self.sending || !ADD_RE.is_match(&v) {
            return;
        }
        self.sending = true;
        cx.notify();
        let sent = v.clone();
        let page = cx.weak_entity();
        self.store.update(cx, |m, cx| {
            m.request(
                &v,
                move |_, r, cx| {
                    let _ = page.update(cx, |p, cx| {
                        p.sending = false;
                        p.add_clear = r.is_ok();
                        p.note = match r {
                            Ok(()) => Note::Sent(sent.clone()),
                            Err(e) => Note::Error(error_text(&e)),
                        };
                        cx.notify();
                    });
                },
                cx,
            );
        });
    }

    /// The add field filled and its answer drawn, for a picture or a test by hand.
    pub fn set_note(&mut self, text: &str, cx: &mut Context<Self>) {
        self.note = Note::Error(text.to_owned());
        cx.notify();
    }

    /// Opens the menu of a friend where `at` is (a right click).
    pub fn show_menu_for(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu(id, at, window, cx);
    }

    fn open_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = parts::open_friend_menu(&self.store, id, false, at, window, cx);
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    fn chat(&self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.store.update(cx, |m, cx| {
            m.open(&id, cx);
            cx.emit(MessagesEvent::Open(id.clone()));
        });
    }

    fn profile(&self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(id)));
    }

    // ----- the parts -----

    fn me_card(&self, cx: &mut Context<Self>) -> Div {
        let s = self.store.read(cx);
        let me = s.me.clone();
        let handle = format!("{}{}", me.name, data::tag4(me.tag));
        let copy = handle.clone();
        let level = 0;
        let _ = level;
        div()
            .flex()
            .flex_1()
            .min_w(em(22.0))
            .items_center()
            .gap(em(1.0))
            .h(em(8.0))
            .px(em(1.0))
            .rounded(em(0.6))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .child(pic(None, &me.name, 4.2, &me.status, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(0.2))
                    .min_w_0()
                    .child(div().flex().items_center().gap(em(0.4)).child(one_line(me.name.clone()).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.2))).child(div().text_color(c("dim")).child(data::tag4(me.tag))).when(me.admin, |d| d.child(parts::admin_mark())))
                    .child(div().flex().items_center().gap(em(0.4)).text_color(c("txt3")).child(dot(&me.status, 0.7, c("panel"))).child(data::presence_label(&me.status, false)))
                    .child(
                        div()
                            .id("me-copy")
                            .mt(em(0.3))
                            .flex()
                            .items_center()
                            .gap(em(0.4))
                            .cursor_pointer()
                            .text_color(c("accent-soft"))
                            .hover(|s| s.text_color(c("hi")))
                            .aria_label(t("cloud.friends.copyTip"))
                            .tooltip(ui::tip(t("cloud.friends.copyTip")))
                            .child(div().text_color(c("dim")).child(t("cloud.friends.yours")))
                            .child(handle)
                            .child(ui::icon(icons::COPY, 1.0, c("accent-soft")))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                ui::layer::toast(tp("cloud.friends.copied", &[("text", &copy)]), cx);
                            }),
                    ),
            )
    }

    fn add_card(&self, cx: &mut Context<Self>) -> Div {
        let ready = ADD_RE.is_match(self.add.read(cx).value().trim());
        let hint: Option<(Hsla, Div)> = match &self.note {
            Note::None => None,
            Note::Ready => Some((c("green"), div().child(t("cloud.friends.addReady")))),
            Note::NeedTag(n) => Some((c("txt3"), rich(&tp("cloud.friends.addNeedTag", &[("name", n)]), c("txt3")))),
            Note::Sent(h) => Some((c("green"), rich(&tp("cloud.friends.addSent", &[("handle", h)]), c("green")))),
            Note::Error(e) => Some((c("red"), div().child(e.clone()))),
        };
        let go = button("add-send", t("cloud.friends.sendRequest"), Look::Main).child(ui::icon(icons::USER_PLUS, 1.1, c("ink")));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(em(22.0))
            .justify_center()
            .gap(em(0.5))
            .h(em(8.0))
            .px(em(1.0))
            .rounded(em(0.6))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .child(div().text_color(c("accent-soft")).font_weight(FontWeight::BOLD).child(t("cloud.friends.addTitle")))
            .child(
                div().flex().gap(em(0.5)).child(div().flex_1().child(ui::field(Input::new(&self.add)))).child(if ready && !self.sending { go.on_click(cx.listener(|this, _, _, cx| this.send(cx))) } else { off(go) }),
            )
            .child(div().h(em(1.4)).text_size(em(0.92)).when_some(hint, |d, (col, text)| d.text_color(col).child(text)))
    }

    fn request_card(&self, r: &Request, incoming: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.answering.contains(&r.id);
        let who = r.who.clone();
        let id = r.id.clone();
        let mut card = div()
            .id(SharedString::from(format!("rq-{}", r.id)))
            .flex()
            .flex_col()
            .gap(em(0.5))
            .flex_none()
            .w(em(if incoming { 23.0 } else { 20.0 }))
            .p(em(0.9))
            .rounded(em(0.6))
            .border_1()
            .when(!incoming, |d| d.border_dashed())
            .border_color(if incoming { ui::line() } else { ca("amber", 0.6) })
            .bg(c("panel"));
        let when = data::request_when(r.at);
        let fresh = data::now() - r.at < 86_400_000;
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(em(0.8))
                .child(ui::controls::avatar(who.avatar.as_deref(), &who.name, 3.4, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
                        .child(div().flex().items_baseline().gap(em(0.3)).child(one_line(who.name.clone()).text_color(c("hi")).italic().font_weight(FontWeight::BOLD)).child(div().text_color(c("dim")).child(data::tag4(who.tag))))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(em(0.4))
                                .when(who.level > 0, |d| d.child(level_chip(who.level)).child(div().text_size(em(0.88)).text_color(rank_color(who.level)).child(xp::rank(who.level).name())))
                                .child(if incoming && fresh { ui::controls::pill(t("cloud.friends.new"), c("accent")) } else if incoming { div().text_color(c("dim")).text_size(em(0.88)).child(when.clone()) } else { div().max_w_full().overflow_hidden().child(ui::controls::pill(tp("cloud.friends.waitingChip", &[("when", &when)]), c("amber"))) }),
                        ),
                ),
        );
        if incoming {
            let line = match &r.mutual {
                Some((n, _)) if *n > 0 => tp("cloud.friends.mutual", &[("count", &n.to_string())]),
                Some(_) => t("cloud.friends.mutualNone"),
                None => String::new(),
            };
            if !line.is_empty() {
                card = card.child(
                    div().flex().items_center().gap(em(0.5)).text_size(em(0.88)).text_color(c("txt3")).when_some(r.mutual.clone().filter(|(n, _)| *n > 0), |d, (_, people)| {
                        d.child(div().flex().children(people.into_iter().take(3).map(|p| div().ml(em(-0.3)).child(ui::controls::avatar(p.avatar.as_deref(), &p.name, 1.5, cx)))))
                    }).child(line),
                );
            }
        }
        let st = self.store.clone();
        let (acc, dec) = (id.clone(), id.clone());
        let (st2, st3) = (st.clone(), st.clone());
        let row = div().flex().gap(em(0.5)).mt(em(0.2));
        let row = if incoming {
            let a = button(SharedString::from(format!("acc-{id}")), t("cloud.friends.accept"), Look::Main).flex_1();
            let d = button(SharedString::from(format!("dec-{id}")), t("cloud.friends.decline"), Look::Quiet).flex_1();
            row.child(if busy { off(a) } else { a.on_click(cx.listener(move |this, _, _, cx| {
                this.answering.insert(acc.clone());
                let id = acc.clone();
                st2.update(cx, |m, cx| m.accept(&id, cx));
                cx.notify();
            })) })
            .child(if busy { off(d) } else { d.on_click(cx.listener(move |this, _, _, cx| {
                this.answering.insert(dec.clone());
                let id = dec.clone();
                st3.update(cx, |m, cx| m.decline(&id, cx));
                cx.notify();
            })) })
        } else {
            let k = button(SharedString::from(format!("cancel-{id}")), t("cloud.friends.cancelRequest"), Look::Plain).flex_1();
            row.child(if busy { off(k) } else { k.on_click(cx.listener(move |this, _, _, cx| {
                this.answering.insert(dec.clone());
                let id = dec.clone();
                st.update(cx, |m, cx| m.decline(&id, cx));
                cx.notify();
            })) })
        };
        card.child(row)
    }

    fn shelf(&self, title: String, cards: Vec<Stateful<Div>>) -> Div {
        div().mt(em(1.2)).child(div().mb(em(0.6)).text_color(c("accent-soft")).font_weight(FontWeight::BOLD).child(title)).child(div().flex().flex_wrap().gap(em(0.8)).children(cards))
    }

    /// The line under a friend's name: what happened last, else how they are.
    fn sub(&self, f: &Friend) -> Div {
        let msg_at = f.last.as_ref().map_or(0, |l| l.at);
        let atk_at = f.atk_last.map_or(0, |a| a.1);
        let ndg_at = f.nudge.last.map_or(0, |n| n.1);
        let ndg_new = f.nudge.last.is_some() && ndg_at > msg_at && ndg_at > atk_at;
        let atk_new = !ndg_new && f.atk_last.is_some() && atk_at > msg_at;
        let hot = (ndg_new && f.nudge.unread > 0) || (atk_new && f.atk_unseen > 0) || (f.last.is_some() && f.unread > 0);
        let base = div().flex().items_center().gap(em(0.3)).min_w_0().overflow_hidden().whitespace_nowrap().text_size(em(0.9)).text_color(if hot { c("hi") } else { c("txt3") });
        if ndg_new {
            let (mine, at) = f.nudge.last.unwrap_or((false, 0));
            return base.child(ui::icon(icons::NUDGE, 1.0, c("accent-soft"))).child(one_line(format!("{} · {}", t(if mine { "cloud.friends.nudgeMine" } else { "cloud.friends.nudgeTheirs" }), data::age_short(at))));
        }
        if atk_new {
            let (mine, at) = f.atk_last.unwrap_or((false, 0));
            return base.child(ui::icon(icons::ROCKET, 1.0, c("accent-soft"))).child(one_line(format!("{} · {}", t(if mine { "cloud.friends.rocketMine" } else { "cloud.friends.rocketTheirs" }), data::age_short(at))));
        }
        if let Some(l) = &f.last {
            return base.child(div().flex_none().text_color(c("accent-soft")).italic().child(t("cloud.friends.you")).when(!l.mine, |d| d.hidden())).child(one_line(data::preview(&l.body, l.sealed)));
        }
        if f.presence != "offline" {
            let rank = if f.level > 0 { format!(" · {}", xp::rank(f.level).name()) } else { String::new() };
            return base.text_color(parts::presence_color(&f.presence)).child(one_line(format!("{}{}", data::presence_label(&f.presence, f.afk), rank)));
        }
        let quiet = f.days.iter().rposition(|d| *d > 0).map(|i| f.days.len() - 1 - i);
        let text = match quiet {
            Some(0) => t("cloud.friends.activeToday"),
            Some(1) => t("cloud.friends.activeYesterday"),
            Some(n) => tp("cloud.friends.activeDays", &[("count", &n.to_string())]),
            None => t("social.presence.offline"),
        };
        base.text_color(c("dim")).child(one_line(text))
    }

    fn tile(&self, f: &Friend, query: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = f.id.clone();
        let on = f.presence != "offline";
        let count = f.unread_all();
        let (open, chat_id, menu_id, prof) = (id.clone(), id.clone(), id.clone(), id.clone());
        let name = f.nick.clone().unwrap_or_else(|| f.name.clone());
        let tag = if f.nick.is_some() { format!("{}{}", f.name, data::tag4(f.tag)) } else { data::tag4(f.tag) };
        let hover = ui::tip(t("cloud.friends.clickProfile"));
        div()
            .id(SharedString::from(format!("fr-{id}")))
            .group("tile")
            .relative()
            .flex()
            .gap(em(0.8))
            .w(em(21.0))
            .h(em(7.2))
            .p(em(0.8))
            .rounded(em(0.7))
            .border_1()
            .cursor_pointer()
            .border_color(if on { ca("accent", 0.4) } else { ui::hair() })
            .bg(if on { ca("accent", 0.06) } else { black().opacity(0.12) })
            .hover(|s| s.border_color(c("accent-soft")).bg(ca("accent", 0.1)))
            .aria_label(format!("{} {}", name, data::presence_label(&f.presence, f.afk)))
            .tooltip(hover)
            .child(pic(f.avatar.as_deref(), &f.name, 3.6, &f.presence, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(em(0.15))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(em(0.3))
                            .min_w_0()
                            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("hi")).font_weight(FontWeight::BOLD).child(marked(&name, query)))
                            .child(div().flex_none().text_size(em(0.82)).text_color(c("dim")).child(tag))
                            .when(f.admin, |d| d.child(parts::admin_mark()))
                            .child(div().flex_1())
                            .when(count > 0, |d| d.child(count_chip(count, true))),
                    )
                    .child(self.sub(f))
                    .child(
                        div().flex().items_center().gap(em(0.4)).mt(em(0.2)).min_w_0().overflow_hidden().when(f.level > 0, |d| d.child(level_chip(f.level)).child(one_line(xp::rank(f.level).name()).text_size(em(0.85)).text_color(rank_color(f.level)))).child(div().flex_1()).when(f.last24 > 0, |d| {
                            d.child(div().flex().items_baseline().gap(em(0.2)).text_size(em(0.85)).child(div().text_color(c("txt2")).font_weight(FontWeight::BOLD).child(data::active(f.last24))).child(div().text_color(c("dim")).text_size(em(0.8)).child(t("cloud.friends.h24"))))
                        }),
                    ),
            )
            .child(
                div().absolute().right(em(0.6)).bottom(em(0.5)).flex().gap(em(0.2)).invisible().group_hover("tile", |s| s.visible()).child(
                    ui::icon_button(SharedString::from(format!("p-{prof}")), icons::PEOPLE, t("cloud.friends.profile")).on_click(cx.listener(move |this, _, _, cx| this.profile(&prof, cx))),
                ).child(
                    ui::icon_button(SharedString::from(format!("m-{chat_id}")), icons::FEEDBACK, t("cloud.friends.messageTip")).on_click(cx.listener(move |this, _, _, cx| this.chat(&chat_id, cx))),
                ),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.chat(&open, cx);
                } else {
                    this.profile(&prof2(&open), cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.open_menu(&menu_id, ev.position, window, cx)))
    }
}

fn prof2(s: &str) -> String {
    s.to_owned()
}

impl Render for FriendsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.add_clear {
            self.add_clear = false;
            self.add.update(cx, |i, cx| i.set_value("", window, cx));
        }
        let (list, incoming, outgoing, loaded, offline, unread) = {
            let s = self.store.read(cx);
            (s.list.clone(), s.incoming.clone(), s.outgoing.clone(), s.loaded, s.offline, s.unread())
        };
        let online = list.iter().filter(|f| f.presence != "offline").count();
        let typed = self.search.read(cx).value().trim().to_owned();
        let query = fold(&typed);
        let by_text: Vec<&Friend> = list.iter().filter(|f| query.is_empty() || fold(&format!("{} {}{}", f.nick.clone().unwrap_or_default(), f.name, data::tag4(f.tag))).contains(&query)).collect();
        let mut shown: Vec<&Friend> = by_text.iter().copied().filter(|f| f.presence != "offline").collect();
        if self.seg == Seg::All {
            shown.extend(by_text.iter().copied().filter(|f| f.presence == "offline"));
        }
        let meta = {
            let m = tp(if list.len() == 1 { "cloud.friends.meta_one" } else { "cloud.friends.meta_other" }, &[("count", &list.len().to_string()), ("online", &online.to_string())]);
            if unread > 0 { format!("{m} · {}", tp(if unread == 1 { "cloud.friends.unread_one" } else { "cloud.friends.unread_other" }, &[("count", &unread.to_string())])) } else { m }
        };
        let (outer, inner) = ui::controls::column("friends-scroll", &self.scroll, 84.0);
        let in_cards: Vec<Stateful<Div>> = incoming.iter().map(|r| self.request_card(r, true, cx)).collect();
        let out_cards: Vec<Stateful<Div>> = outgoing.iter().map(|r| self.request_card(r, false, cx)).collect();
        let seg_now = self.seg;
        let this = cx.entity();
        let body: AnyElement = if !loaded && list.is_empty() {
            if offline { ui::controls::empty(icons::PEOPLE, t("cloud.friends.title"), t("cloud.friends.offline")).into_any_element() } else { skeleton().into_any_element() }
        } else if list.is_empty() {
            ui::controls::empty(icons::PEOPLE, t("cloud.friends.emptyTitle"), t("cloud.friends.emptyBody")).into_any_element()
        } else if shown.is_empty() {
            let (title, body) = if !typed.is_empty() && by_text.is_empty() { (tp("cloud.friends.noMatchTitle", &[("query", &typed)]), Some(t("cloud.friends.noMatchBody"))) } else { (t("cloud.friends.noneOnline"), None) };
            div().flex().items_center().gap(em(0.8)).p(em(1.2)).rounded(em(0.6)).border_1().border_color(ui::hair()).text_color(c("txt2")).child(ui::icon(icons::FIND, 1.6, c("dim"))).child(div().flex().flex_col().child(div().font_weight(FontWeight::BOLD).text_color(c("hi")).child(title)).when_some(body, |d, b| d.child(div().text_color(c("txt3")).child(b)))).into_any_element()
        } else {
            let tiles: Vec<Stateful<Div>> = shown.iter().map(|f| self.tile(f, &typed, cx)).collect();
            div().flex().flex_wrap().gap(em(0.7)).children(tiles).into_any_element()
        };
        outer
            .track_focus(&self.focus)
            .child(
                inner
                    .child(
                        div()
                            .pt(em(1.4))
                            .pb(em(0.8))
                            .flex()
                            .items_baseline()
                            .gap(em(1.0))
                            .child(div().text_size(em(1.5)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(t("cloud.friends.title")))
                            .child(div().text_color(c("txt3")).child(meta)),
                    )
                    .child(div().flex().flex_wrap().gap(em(0.9)).child(self.me_card(cx)).child(self.add_card(cx)))
                    .when(!in_cards.is_empty(), |d| d.child(self.shelf(t("cloud.friends.requestsTitle"), in_cards)))
                    .when(!out_cards.is_empty(), |d| d.child(self.shelf(t("cloud.friends.waitingTitle"), out_cards)))
                    .when(!list.is_empty(), |d| {
                        d.child(
                            div()
                                .mt(em(1.6))
                                .mb(em(0.8))
                                .flex()
                                .items_center()
                                .gap(em(0.8))
                                .child(div().text_color(c("accent-soft")).font_weight(FontWeight::BOLD).child(if query.is_empty() { list.len().to_string() } else { tp("cloud.friends.ofCount", &[("n", &by_text.len().to_string()), ("total", &list.len().to_string())]) }))
                                .child(segments("fr-seg", &seg_now, &[(Seg::All, tp("cloud.friends.segAll", &[]).into()), (Seg::Online, format!("{} {}", t("cloud.friends.segOnline"), online).into())], {
                                    let this = this.clone();
                                    move |s, _, cx| {
                                        let s = *s;
                                        this.update(cx, |p, cx| {
                                            p.seg = s;
                                            cx.notify();
                                        });
                                    }
                                }))
                                .child(div().flex_1())
                                .child(div().w(em(22.0)).relative().child(ui::field(Input::new(&self.search))).when(!typed.is_empty(), |d| {
                                    d.child(
                                        div().absolute().right(em(0.5)).top(em(0.45)).child(ui::icon_button("fr-clear", icons::CLOSE, t("cloud.friends.searchClear")).on_click(cx.listener(|this, _, window, cx| {
                                            this.search.update(cx, |i, cx| i.set_value("", window, cx));
                                        }))),
                                    )
                                })),
                        )
                    })
                    .child(body),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

fn skeleton() -> Div {
    div().flex().flex_wrap().gap(em(0.7)).children((0..8).map(|_| div().w(em(21.0)).h(em(7.2)).rounded(em(0.7)).bg(white().opacity(0.05))))
}


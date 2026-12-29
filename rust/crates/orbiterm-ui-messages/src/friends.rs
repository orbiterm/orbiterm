//! The friends page: you, adding someone, the requests in and out, and everyone you know (cloud.js renderSocial).

use crate::chat::cut;
use crate::data::{self, Friend, Request};
use crate::parts::{self, CHECK, NUDGE, Ring, act, admin_mark, count_chip, dot, level_and_rank, marked, portrait, rank_color, rich};
use crate::store::{Messages, MessagesEvent, Place};
use crate::{hooks, sans, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::xp;
use orbiterm_ui::controls::Look;
use orbiterm_ui::menu::Menu;
use orbiterm_ui::online::Online;
use orbiterm_ui::pages::Page;
use orbiterm_ui::shape::{pointer, spaced, upper};
use orbiterm_ui::{self as ui, c, ca, icons, mono, one_line};
use orbiterm_ui_community::moderation::Mode;
use regex::Regex;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

const HANDLE_MAX: usize = 21;
const SEARCH_MAX: usize = 40;
const BUBBLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 2.75h9a1.75 1.75 0 0 1 1.75 1.75v5a1.75 1.75 0 0 1-1.75 1.75H7.2L4.4 13.75v-2.5h-.9A1.75 1.75 0 0 1 1.75 9.5v-5A1.75 1.75 0 0 1 3.5 2.75z"/></svg>"#;
const CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 4.8V8l2.2 1.5"/></svg>"#;

static HANDLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.-]+( [A-Za-z0-9_.-]+)*#\d{1,4}$").expect("a fixed pattern"));
static HAS_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#\d{1,4}$").expect("a fixed pattern"));

/// What the last request came to, under the field until something else is typed.
enum Said {
    Asked(String),
    Friends(String),
    Error(String),
}

/// A card on the page, for the keys.
#[derive(Clone, PartialEq)]
enum Card {
    In(String),
    Out(String),
    Friend(String),
}

pub struct FriendsPage {
    store: Entity<Messages>,
    search: Entity<InputState>,
    /// The language the fields' hints are in.
    hinted: &'static str,
    add: Entity<InputState>,
    online: bool,
    said: Option<Said>,
    sending: bool,
    /// What a search with no friend in it put in the add field, and which search did: once for each, and taken back when a
    /// search finds somebody.
    filled: Option<String>,
    filled_for: Option<String>,
    menu: Option<(Entity<Menu>, Subscription)>,
    scroll: ScrollHandle,
    /// The page's width in points at the smallest text: how many cards stand beside each other.
    width: f32,
    /// Where each card was drawn, and the one the keys are on.
    places: Rc<RefCell<Vec<(Card, Bounds<Pixels>)>>>,
    at: Option<Card>,
    /// The new requests stop being new a moment after they were seen here.
    seen: Option<Task<()>>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

/// A request's refusal in words.
fn error_text(e: &ApiError) -> String {
    let key = format!("cloud.request.err.{}", e.code);
    let said = t(&key);
    if said == key { e.message() } else { said }
}

fn fold(s: &str) -> String {
    s.chars().flat_map(parts::fold).collect()
}

fn found(f: &Friend, query: &str) -> bool {
    query.is_empty() || fold(&format!("{} {}", f.nick.as_deref().unwrap_or(""), f.handle())).contains(query)
}

/// The first letter in capitals ("online" → "Online").
fn capital(s: &str) -> String {
    let mut all = s.chars();
    all.next().map(|f| upper(&f.to_string()) + all.as_str()).unwrap_or_default()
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
        let mut subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&search, window, |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    shorten(input, SEARCH_MAX, window, cx);
                    this.searched(window, cx);
                }
            }),
            cx.subscribe_in(&add, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    shorten(input, HANDLE_MAX, window, cx);
                    if this.filled.as_deref() != Some(&*input.read(cx).value()) {
                        this.filled = None;
                    }
                    this.said = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.send(window, cx),
                _ => {}
            }),
        ];
        // An admin's moderation mode shows who is invisible (the page's counts, order and dots follow it).
        let mode = Mode::global(cx);
        data::set_moderating(mode.read(cx).on);
        subs.push(cx.observe(&mode, |_, mode, cx| {
            data::set_moderating(mode.read(cx).on);
            cx.notify();
        }));
        // Your own card: only when what it shows is another.
        if let Some(online) = Online::global(cx) {
            let shown = |o: &Online| o.state.xp.as_ref().map(|x| (x.level, x.xp, x.today, x.total));
            let mut last = shown(online.read(cx));
            subs.push(cx.observe(&online, move |_, o, cx| {
                let now = shown(o.read(cx));
                if std::mem::replace(&mut last, now) != now {
                    cx.notify();
                }
            }));
        }
        store.update(cx, |m, cx| {
            if !m.loaded && !m.loading {
                m.load(cx);
            }
            m.load_me(cx);
        });
        let width = window.viewport_size().width / window.rem_size() * ui::TEXT;
        FriendsPage {
            store,
            search,
            hinted: orbiterm_base::i18n::lang(),
            add,
            online: false,
            said: None,
            sending: false,
            filled: None,
            filled_for: None,
            menu: None,
            scroll: ScrollHandle::new(),
            width,
            places: Rc::default(),
            at: None,
            seen: None,
            focus: cx.focus_handle(),
            _subs: subs,
        }
    }

    /// Puts the cursor in the search over your friends (⌘F, and the app's Find…). False when there is nobody to look for.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.store.read(cx).list.is_empty() {
            return false;
        }
        self.search.update(cx, |s, cx| {
            s.focus_handle(cx).focus(window, cx);
            s.select_all(window, cx);
        });
        true
    }

    fn typed(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// A search with no friend in it hands its name to "Add a friend" with # after it, ready for their tag.
    fn searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let query = fold(&typed);
        let none = !typed.is_empty() && !self.store.read(cx).list.iter().any(|f| found(f, &query));
        let now = self.add.read(cx).value().to_string();
        let put = if none {
            let free = now.is_empty() || self.filled.as_ref() == Some(&now);
            if self.filled_for.as_ref() == Some(&typed) || !free {
                None
            } else {
                self.filled_for = Some(typed.clone());
                let name = if HAS_TAG.is_match(&typed) { typed } else { format!("{}#", typed.split('#').next().unwrap_or("")) };
                Some(cut(&name, HANDLE_MAX))
            }
        } else {
            self.filled_for = None;
            self.filled.take().filter(|f| *f == now).map(|_| String::new())
        };
        if let Some(name) = put {
            self.filled = Some(name.clone()).filter(|n| !n.is_empty());
            self.said = None;
            self.add.update(cx, |i, cx| i.set_value(name, window, cx));
        }
        cx.notify();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        self.searched(window, cx);
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.add.read(cx).value().trim().to_owned();
        if self.sending || !HANDLE.is_match(&handle) {
            return;
        }
        self.sending = true;
        cx.notify();
        let (page, window) = (cx.weak_entity(), window.window_handle());
        self.store.update(cx, |m, cx| {
            let done = move |_: &mut Messages, r: Result<Option<String>, ApiError>, cx: &mut Context<Messages>| {
                // The store is still being changed: the page looks at it when it is done.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        page.update(cx, |p, cx| {
                            p.sending = false;
                            if r.is_ok() {
                                p.filled = None;
                                p.add.update(cx, |i, cx| i.set_value("", window, cx));
                            }
                            p.said = Some(match r {
                                Ok(Some(friend)) => Said::Friends(friend),
                                Ok(None) => Said::Asked(handle),
                                Err(e) => Said::Error(error_text(&e)),
                            });
                            cx.notify();
                        })
                    });
                });
            };
            m.request(self.add.read(cx).value().trim(), done, cx);
        });
    }

    fn open_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = parts::person_menu(&self.store, id, Place::Friends, at, window, cx);
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    fn chat(&self, id: &str, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| _ = m.open(Some(id), cx));
    }

    fn profile(&self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(id)));
    }

    fn answer(&self, id: &str, yes: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| m.answer(id, yes, Place::Friends, cx));
    }

    // ----- the keys -----

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if m.secondary(cx) && !m.shift && !m.alt && key == "f" {
            if self.find(window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if !self.focus.is_focused(window) || m.alt {
            return;
        }
        match (key, self.at.clone()) {
            ("enter", Some(Card::Friend(id))) => self.chat(&id, cx),
            ("enter", Some(Card::In(id))) => self.answer(&id, true, cx),
            ("backspace", Some(Card::In(id) | Card::Out(id))) if m.secondary(cx) => self.answer(&id, false, cx),
            ("left" | "right" | "up" | "down", _) if !m.secondary(cx) && !m.control => self.step(key, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// To the nearest card that way, the line this one is on counting most.
    fn step(&mut self, key: &str, cx: &mut Context<Self>) {
        let places = self.places.borrow();
        let from = self.at.as_ref().and_then(|a| places.iter().find(|p| p.0 == *a));
        let next = match from {
            None => places.first(),
            Some((_, from)) => {
                let (from, flat, sign) = (from.center(), matches!(key, "left" | "right"), if matches!(key, "left" | "up") { -1.0 } else { 1.0 });
                places
                    .iter()
                    .filter_map(|p| {
                        let to = p.1.center() - from;
                        let (x, y) = (f32::from(to.x), f32::from(to.y));
                        let (along, score) = if flat { (x, x.abs() + y.abs() * 4.0) } else { (y, y.abs() * 4.0 + x.abs()) };
                        (along * sign >= 4.0).then_some((p, score))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|b| b.0)
            }
        };
        let Some((card, bounds)) = next.cloned() else { return };
        drop(places);
        self.at = Some(card);
        // Into view, no further than needed.
        let (view, mut offset, room) = (self.scroll.bounds(), self.scroll.offset(), px(12.0));
        if bounds.top() < view.top() + room {
            offset.y += view.top() + room - bounds.top();
        } else if bounds.bottom() > view.bottom() - room {
            offset.y -= bounds.bottom() + room - view.bottom();
        }
        offset.y = offset.y.min(px(0.0));
        self.scroll.set_offset(offset);
        cx.notify();
    }

    /// Keeps where a card is drawn, and rings it while the keys are on it.
    fn placed(&self, card: Card, d: Stateful<Div>, window: &Window) -> Stateful<Div> {
        let (places, on) = (self.places.clone(), self.at.as_ref() == Some(&card) && self.focus.is_focused(window));
        d.child(canvas(move |b, _, _| places.borrow_mut().push((card, b)), |_, _, _, _| {}).absolute().inset_0().size_full())
            .when(on, |d| d.child(div().absolute().inset(u(-3.0)).rounded(u(12.0)).border_2().border_color(c("accent"))))
    }

    // ----- the parts -----

    fn me_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let who = self.store.read(cx).who("me", cx);
        let x = Online::global(cx).and_then(|o| o.read(cx).state.xp.clone());
        let hooks = hooks(cx);
        let badges = hooks.badges.as_ref().and_then(|f| f(cx));
        let shown = badges.as_ref().and_then(|b| b.shown.clone()).and_then(|(id, tier)| hooks.badge.as_ref().map(|f| f(&id, tier, 24.0 / ui::TEXT, cx)));
        let shield = hooks.shield.as_ref().and_then(|f| f(cx));
        let level = x.as_ref().map_or(0, |x| x.level);
        let color = rank_color(level);
        let on = !matches!(who.presence.as_str(), "offline" | "invisible");
        let narrow = self.width <= 560.0;
        let stat = |value: String, label: &str| {
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(u(2.0))
                .child(div().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(16.0)).line_height(u(20.0)).text_color(c("hi")).child(value))
                .child(spaced(&upper(&t(label)), 0.07, u(10.5)).font_weight(FontWeight::SEMIBOLD).text_size(u(10.5)).line_height(u(12.0)).text_color(c("txt3")))
        };
        div()
            .id("me")
            .group("me")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(18.0))
            .h(u(108.0))
            .px(u(22.0))
            .overflow_hidden()
            .rounded(u(12.0))
            .border_1()
            .border_color(ca("accent", 0.24))
            .bg(linear_gradient(115.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(black().opacity(0.12), 0.6)))
            .cursor(pointer())
            .hover(|s| s.border_color(ca("accent", 0.55)))
            .aria_label(t("cloud.me.cardTip"))
            .tooltip(ui::tip(t("cloud.me.cardTip")))
            .on_click(cx.listener(|this, _, _, cx| this.profile("me", cx)))
            .child(match (who.avatar.as_deref(), level > 0) {
                (None, true) => match ui::headband::headband(level, cx) {
                    Some(band) => div().flex_none().w(u(84.0)).h(u(84.0 * 0.4)).child(img(band).size_full()),
                    None => portrait(None, &who.short, level, 68.0, if on { Ring::On } else { Ring::Off }, cx),
                },
                (avatar, _) => portrait(avatar, &who.short, level, 68.0, if on { Ring::On } else { Ring::Off }, cx),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(5.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(8.0))
                            .min_w_0()
                            .child(one_line(who.short.clone()).font_weight(FontWeight::SEMIBOLD).text_size(u(19.0)).line_height(u(24.0)).text_color(c("hi")))
                            .child(div().flex_none().italic().font_weight(FontWeight::MEDIUM).text_size(u(15.0)).text_color(c("txt3")).child(data::tag4(who.tag)))
                            .children(shown.map(|b| div().flex_none().child(b)))
                            .children(level_and_rank(level, 12.5).into_iter().next()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.0))
                            .text_size(u(12.5))
                            .line_height(u(18.0))
                            .text_color(c("txt3"))
                            .child(dot(&who.presence, 7.0, c("panel")))
                            .child(one_line(if level > 0 { format!("{} · {}", capital(&data::presence_label(&who.presence, false)), xp::rank(level).name()) } else { capital(&data::presence_label(&who.presence, false)) }))
                            .children(shield),
                    )
                    .children(x.as_ref().map(|x| {
                        let share = (xp::pct(x) / 100.0).clamp(0.0, 1.0) as f32;
                        div().mt(u(4.0)).w(u(260.0)).max_w_full().h(u(4.0)).rounded(u(2.0)).bg(color.opacity(0.14)).child(div().h_full().w(relative(share)).rounded(u(2.0)).bg(color))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(if self.width <= 1400.0 { 18.0 } else { 30.0 }))
                    .when(!narrow, |d| d.children(x.as_ref().map(|x| stat(xp::dur(x.today), "cloud.me.today"))).children(x.as_ref().map(|x| stat(xp::hours(x.total), "cloud.me.total"))))
                    .when(badges.as_ref().is_some_and(|b| b.medal), |d| {
                        d.child(
                            div()
                                .id("medal")
                                .px(u(9.0))
                                .py(u(4.0))
                                .rounded(u(4.0))
                                .bg(linear_gradient(180.0, linear_color_stop(rgb(0xffe08a), 0.0), linear_color_stop(rgb(0xffb627), 1.0)))
                                .text_color(rgb(0x2a1a00))
                                .font_weight(FontWeight::BLACK)
                                .text_size(u(10.0))
                                .tooltip(ui::tip(t("cloud.me.medalTip")))
                                .child(format!("★ {}", t("cloud.me.medal"))),
                        )
                    })
                    .when(!narrow, |d| d.children(badges.as_ref().map(|b| stat(b.earned.to_string(), "cloud.me.badges"))))
                    .child(act("me-go", None, t("cloud.friends.profile"), Look::Plain, 30.0).child(ui::icon(icons::CHEVRON_RIGHT, 1.0, c("txt"))).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.profile("me", cx);
                    }))),
            )
    }

    fn add_card(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let value = self.add.read(cx).value().trim().to_owned();
        let ready = HANDLE.is_match(&value);
        // The card lights up with its field in focus, and while there are no friends yet (cloud.js `.fr-addc.focus`).
        let focused = self.add.read(cx).focus_handle(cx).is_focused(window);
        let active = focused || self.store.read(cx).list.is_empty();
        let handle = self.store.read(cx).who("me", cx).handle;
        let copy = handle.clone();
        let line = |icon: Option<&'static str>, col: &'static str, text: AnyElement| div().flex().items_center().gap(u(7.0)).min_w_0().text_color(c(col)).children(icon.map(|i| ui::icon(i, 14.0 / ui::TEXT, c(col)))).child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text));
        let note = match &self.said {
            Some(Said::Asked(h)) => Some(line(Some(CHECK), "green", rich(&t("cloud.friends.addSent"), &[("handle", h)]).into_any_element())),
            Some(Said::Friends(h)) => Some(line(Some(CHECK), "green", tp("leaderboard.nowFriends", &[("handle", h)]).into_any_element())),
            Some(Said::Error(e)) => Some(line(None, "red", e.clone().into_any_element())),
            None if ready => Some(line(Some(CHECK), "txt3", t("cloud.friends.addReady").into_any_element())),
            None => value.strip_suffix('#').filter(|n| !n.is_empty()).map(|n| line(None, "txt3", rich(&t("cloud.friends.addNeedTag"), &[("name", n)]).into_any_element())),
        };
        let go = act("add-send", None, t("cloud.friends.sendRequest"), Look::Main, 34.0);
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(u(10.0))
            .h(u(108.0))
            .px(u(16.0))
            .rounded(u(12.0))
            .border_1()
            .border_color(if active { c("accent") } else { ca("accent", 0.38) })
            .bg(ca("accent", 0.06))
            .when(active, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.14), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(3.0), inset: false }, BoxShadow { color: ca("accent", 0.18), offset: point(px(0.0), px(0.0)), blur_radius: px(30.0), spread_radius: px(0.0), inset: false }]))
            .map(|d| if self.width <= 1180.0 { d.w_full() } else { d.flex_none().w(u((self.width * 0.42).min(600.0))) })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .min_w_0()
                    .child(ui::icon(icons::USER_PLUS, 16.0 / ui::TEXT, c("accent-soft")))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_size(u(13.5)).text_color(c("hi")).child(t("cloud.friends.addTitle")))
                    .child(
                        div().flex().items_center().gap(u(7.0)).min_w_0().ml_auto().text_size(u(12.0)).text_color(c("txt3")).child(div().flex_none().child(t("cloud.friends.yours"))).child(
                            div()
                                .id("copy-mine")
                                .flex()
                                .items_center()
                                .gap(u(5.0))
                                .min_w_0()
                                .h(u(22.0))
                                .px(u(8.0))
                                .rounded(u(6.0))
                                .border_1()
                                .border_color(ca("accent", 0.28))
                                .bg(black().opacity(0.2))
                                .font_family(mono())
                                .text_color(c("txt2"))
                                .cursor(pointer())
                                .hover(|s| s.border_color(ca("accent", 0.6)).text_color(c("hi")))
                                .aria_label(t("cloud.friends.copyTip"))
                                .tooltip(ui::tip(t("cloud.friends.copyTip")))
                                .child(ui::icon(icons::COPY, 12.0 / ui::TEXT, c("txt2")))
                                .child(one_line(handle))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    ui::layer::toast(tp("cloud.friends.copied", &[("text", &copy)]), cx);
                                }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(field(&self.add, active, 34.0))
                    .child(if ready && !self.sending { go.on_click(cx.listener(|this, _, window, cx| this.send(window, cx))) } else { ui::controls::off(go) }),
            )
            .children(note.map(|n| n.mt(u(-2.0)).text_size(u(12.0)).line_height(u(17.0))))
    }

    fn request_card(&self, r: &Request, incoming: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (going, fresh) = {
            let s = self.store.read(cx);
            (s.answering.contains(&r.id), s.fresh.contains(&r.id))
        };
        let p = &r.who;
        let color = if incoming { "accent" } else { "amber" };
        let name = |s: String| one_line(s).font_weight(FontWeight::SEMIBOLD).text_size(u(13.5)).line_height(u(18.0)).text_color(c("hi"));
        let tag = |s: String| div().flex_none().italic().font_weight(FontWeight::MEDIUM).text_size(u(12.5)).text_color(c("txt3")).child(s);
        let head = div()
            .flex()
            .gap(u(12.0))
            .min_w_0()
            .child(portrait(p.avatar.as_deref(), &p.name, p.level, if incoming { 48.0 } else { 44.0 }, if incoming { Ring::Off } else { Ring::Waiting }, cx))
            .child(
                div()
                    .id("who")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(4.0))
                    .min_w_0()
                    .tooltip(ui::tip(t("cloud.friends.clickProfile")))
                    .child(div().flex().items_center().gap(u(6.0)).min_w_0().child(name(p.name.clone())).child(tag(data::tag4(p.tag))).when(incoming && p.admin, |d| d.child(admin_mark())))
                    .child(div().flex().items_center().gap(u(6.0)).min_w_0().children(level_and_rank(p.level, 12.5))),
            )
            .when(incoming, |d| {
                d.child(div().flex_none().font_family(mono()).text_size(u(11.5)).line_height(relative(1.0)).text_color(c("txt3")).child(if fresh {
                    div().flex().items_center().h(u(18.0)).px(u(6.0)).rounded(u(9.0)).bg(c("accent")).text_color(c("ink")).font_family(sans()).font_weight(FontWeight::BOLD).text_size(u(10.0)).child(t("cloud.friends.new"))
                } else {
                    div().child(data::request_when(r.at))
                }))
            });
        let button = |id: &'static str, icon, label: &str, look, yes: bool, cx: &mut Context<Self>| {
            let b = act(id, icon, t(label), look, 32.0).flex_1();
            let id = r.id.clone();
            if going {
                return b;
            }
            b.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.answer(&id, yes, cx);
            }))
        };
        let buttons = div().flex().gap(u(8.0)).mt_auto();
        let (line, buttons) = if incoming {
            let mutual = r.mutual.as_ref().map(|(n, people)| {
                if *n == 0 {
                    return div().id("mutual").text_color(c("txt3")).child(t("cloud.friends.mutualNone"));
                }
                let known: Vec<Option<Friend>> = people.iter().map(|m| self.store.read(cx).friend(&m.id).cloned()).collect();
                let names: Vec<String> = people.iter().zip(&known).map(|(m, f)| f.as_ref().and_then(|f| f.nick.clone()).unwrap_or_else(|| m.name.clone())).collect();
                let faces: Vec<Div> = people
                    .iter()
                    .zip(&known)
                    .enumerate()
                    .map(|(i, (m, f))| {
                        let url = m.avatar.as_deref().or(f.as_ref().and_then(|f| f.avatar.as_deref()));
                        div().rounded_full().border_2().border_color(c("panel")).when(i > 0, |d| d.ml(u(-5.0))).child(parts::face(url, &m.name, f.as_ref().map_or(m.level, |f| f.level), 18.0, 9.0, cx))
                    })
                    .collect();
                let d = div().id("mutual").flex().items_center().gap(u(7.0)).min_w_0().text_color(c("txt2")).child(div().flex().flex_none().children(faces)).child(one_line(tp("cloud.friends.mutual", &[("count", &n.to_string())])));
                if names.is_empty() { d } else { d.tooltip(ui::tip(names.join(", "))) }
            });
            let row = buttons.child(button("accept", Some(CHECK), "cloud.friends.accept", Look::Main, true, cx)).child(button("decline", None, "cloud.friends.decline", Look::Plain, false, cx));
            (mutual.map(|m| m.text_size(u(12.5)).line_height(u(18.0)).into_any_element()), row)
        } else {
            let chip = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(5.0))
                .h(u(20.0))
                .px(u(7.0))
                .rounded(u(5.0))
                .border_1()
                .border_color(ca("amber", 0.4))
                .bg(ca("amber", 0.1))
                .text_color(c("amber"))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(u(11.5))
                .whitespace_nowrap()
                .child(ui::icon(CLOCK, 12.0 / ui::TEXT, c("amber")))
                .child(tp("cloud.friends.waitingChip", &[("when", &data::age_short(r.at))]));
            (Some(div().flex().child(chip).into_any_element()), buttons.child(button("cancel", None, "cloud.friends.cancelRequest", Look::Plain, false, cx)))
        };
        let person = p.id.clone();
        let card = div()
            .id(SharedString::from(format!("rq-{}", r.id)))
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .gap(u(12.0))
            .w(u(if incoming { 300.0 } else { 260.0 }))
            .h(u(162.0))
            .p(u(14.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(ca(color, if incoming { 0.55 } else { 0.45 }))
            .cursor(pointer())
            .map(|d| if incoming { d.bg(linear_gradient(100.0, linear_color_stop(ca("accent", 0.17), 0.0), linear_color_stop(ca("accent", 0.05), 0.8))).shadow(vec![BoxShadow { color: ca("accent", 0.06), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }, BoxShadow { color: ca("accent", 0.1), offset: point(px(0.0), px(8.0)), blur_radius: px(30.0), spread_radius: px(0.0), inset: false }]) } else { d.border_dashed().bg(ca("amber", 0.035)) })
            .hover(move |s| s.border_color(ca(color, 0.8)))
            .when(fresh, |d| d.border_color(c("accent")).child(div().absolute().inset(u(-5.0)).rounded(u(15.0)).border(u(4.0)).border_color(ca("accent", 0.18))))
            .when(going, |d| d.opacity(0.5))
            .aria_label(if incoming { tp("cloud.friends.wantsYou", &[("handle", &p.handle())]) } else { p.handle() })
            .on_click(cx.listener(move |this, _, _, cx| this.profile(&person, cx)))
            .child(head)
            .children(line)
            .child(buttons);
        let card = self.placed(if incoming { Card::In(r.id.clone()) } else { Card::Out(r.id.clone()) }, card, window);
        if !fresh || crate::native::reduce_motion() {
            return card.into_any_element();
        }
        card.with_animation(SharedString::from(format!("in-{}", r.id)), Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()), |d, p| d.opacity(p).top(u(-6.0 * (1.0 - p)))).into_any_element()
    }

    /// The requests: yours to answer first, then the ones you sent, side by side.
    fn shelf(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (inc, out) = {
            let s = self.store.read(cx);
            (s.incoming.clone(), s.outgoing.clone())
        };
        if inc.is_empty() && out.is_empty() {
            return None;
        }
        let mut row = div().id("requests").flex().flex_none().mt(u(16.0)).mx(u(-8.0)).pt(u(6.0)).px(u(8.0)).pb(u(8.0)).overflow_x_scroll();
        row.style().restrict_scroll_to_axis = Some(true);
        let mut both = [(inc, true), (out, false)].into_iter().filter(|l| !l.0.is_empty()).peekable();
        while let Some((list, incoming)) = both.next() {
            let (title, col, count) = if incoming { ("cloud.friends.requestsTitle", "accent-pale", "accent-soft") } else { ("cloud.friends.waitingTitle", "amber", "dim") };
            let cards: Vec<AnyElement> = list.iter().map(|r| self.request_card(r, incoming, window, cx)).collect();
            row = row.child(div().flex().flex_none().flex_col().gap(u(8.0)).child(section(&t(title), list.len().to_string(), c(col), c(count))).child(div().flex().gap(u(12.0)).children(cards)));
            if both.peek().is_some() {
                row = row.child(div().flex_none().w(px(1.0)).my(u(6.0)).mx(u(12.0)).bg(ca("accent", 0.18)));
            }
        }
        Some(row)
    }

    /// The line under a friend's name: the newest of a nudge, a rocket and a message, else how they are.
    fn sub(&self, f: &Friend) -> Div {
        let msg = f.last.as_ref().map_or(0, |l| l.at);
        let rocket = f.atk_last.map_or(0, |a| a.1);
        let nudge = f.nudge.last.map_or(0, |n| n.1);
        let base = div().flex().items_center().gap(u(4.0)).min_w_0().text_size(u(12.5)).line_height(u(17.0)).text_color(c("txt2"));
        let bright = |d: Div, on: bool| if on { d.text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) } else { d };
        let line = |key: &str, at: i64| one_line(format!("{} · {}", t(key), data::age_short(at)));
        if let Some((mine, at)) = f.nudge.last.filter(|_| nudge > msg && nudge > rocket) {
            let col = if f.nudge.unread > 0 { "accent-soft" } else { "txt2" };
            return bright(base, f.nudge.unread > 0).text_color(c(col)).child(ui::icon(NUDGE, 12.0 / ui::TEXT, c(col))).child(line(if mine { "cloud.friends.nudgeMine" } else { "cloud.friends.nudgeTheirs" }, at));
        }
        if let Some((mine, at)) = f.atk_last.filter(|_| rocket > msg) {
            return bright(base, f.atk_unseen > 0).text_color(c("accent-soft")).child(div().flex_none().child("🚀")).child(line(if mine { "cloud.friends.rocketMine" } else { "cloud.friends.rocketTheirs" }, at));
        }
        if let Some(l) = &f.last {
            return bright(base, f.unread > 0).when(l.mine, |d| d.child(div().flex_none().text_color(c("txt3")).child(t("cloud.friends.you").trim_end().to_owned()))).child(one_line(data::preview(&l.body, l.sealed)));
        }
        if f.on() {
            let label = capital(&data::presence_label(f.seen(), f.afk));
            return base.when(f.seen() == "online", |d| d.text_color(c("green"))).child(one_line(if f.level > 0 { format!("{label} · {}", xp::rank(f.level).name()) } else { label }));
        }
        let quiet = f.days.iter().rposition(|d| *d > 0).map(|i| f.days.len() - 1 - i);
        base.text_color(c("txt3")).child(one_line(capital(&match quiet {
            Some(0) => t("cloud.friends.activeToday"),
            Some(1) => t("cloud.friends.activeYesterday"),
            Some(n) => tp("cloud.friends.activeDays", &[("count", &n.to_string())]),
            None => data::presence_label("offline", false),
        })))
    }

    fn tile(&self, i: usize, f: &Friend, query: &str, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = f.on();
        let joined = self.store.read(cx).joined.contains_key(&f.id);
        let hooks = hooks(cx);
        let [name, tag] = match &f.nick {
            Some(nick) => marked(nick, " ", &f.handle(), query),
            None => marked(&f.name, "", &data::tag4(f.tag), query),
        };
        let hover = if f.nick.is_some() { format!("{} · {}", f.handle(), t("cloud.friends.clickProfile")) } else { t("cloud.friends.clickProfile") };
        let count = f.unread_all();
        let badge = f.badge.as_ref().and_then(|(id, tier)| hooks.badge.as_ref().map(|b| b(id, *tier, 18.0 / ui::TEXT, cx)));
        let id = |s: &str| SharedString::from(format!("{s}-{}", f.id));
        let small = |name: &'static str, svg: &'static str, label: &str| {
            div()
                .id(name)
                .flex()
                .items_center()
                .justify_center()
                .size(u(26.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.35))
                .bg(c("bg"))
                .cursor(pointer())
                .hover(|s| s.border_color(c("accent")).bg(c("panel")))
                .aria_label(t(label))
                .tooltip(ui::tip(t(label)))
                .child(ui::icon(svg, 15.0 / ui::TEXT, c("txt")))
        };
        let strike = hooks.strike.as_ref().and_then(|s| s(&f.id, (12.0, 12.0, 44.0), cx));
        let (a, b, m, p) = (f.id.clone(), f.id.clone(), f.id.clone(), f.id.clone());
        let fire = (f.fire > 0).then_some(if f.fire >= 2 { 0x82beff } else { 0xff8008 });
        let tile = div()
            .id(id("fr"))
            .group("tile")
            .relative()
            .flex()
            .gap(u(12.0))
            .min_w_0()
            .h(u(84.0))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .cursor(pointer())
            .map(|d| if on { d.border_color(ca("green", 0.45)).bg(linear_gradient(160.0, linear_color_stop(ca("green", 0.08), 0.0), linear_color_stop(black().opacity(0.16), 0.6))) } else { d.border_color(ca("accent", 0.12)).bg(black().opacity(0.16)) })
            .when_some(fire, |d, col| {
                let col: Hsla = rgb(col).into();
                // The glow lies under the whole card: only its edge is to show.
                d.border_color(col.opacity(0.85)).bg(c("panel")).shadow(vec![BoxShadow { color: col.opacity(0.4), offset: point(px(0.0), px(0.0)), blur_radius: px(10.0), spread_radius: px(0.0), inset: false }])
            })
            .when(joined, |d| d.border_color(c("accent")).bg(ca("accent", 0.3)))
            .hover(move |s| {
                let s = s.border_color(ca("accent", 0.55));
                // A see-through ground would show the whole glow behind the card.
                if fire.is_some() { s } else { s.bg(ca("accent", 0.08)) }
            })
            .aria_label(format!("{}, {}", f.label(), data::presence_label(f.seen(), f.afk)))
            .tooltip(ui::tip(match f.fire {
                0 => hover,
                1 => format!("{} · {hover}", t("leaderboard.fire.onFire")),
                _ => format!("{} · {hover}", t("leaderboard.fire.hottest")),
            }))
            .children(hooks.tongues.as_ref().filter(|_| f.fire > 0).map(|t| div().absolute().inset_0().rounded(u(10.0)).overflow_hidden().child(t(f.fire, i as u32))))
            .child(
                portrait(f.avatar.as_deref(), &f.name, f.level, 44.0, if on { Ring::On } else { Ring::Off }, cx)
                    .child(div().absolute().right(u(-5.5)).bottom(u(-5.5)).p(u(2.5)).rounded_full().bg(c("panel")).child(dot(f.seen(), 9.0, c("panel")))),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(3.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(5.0))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .line_height(u(18.0))
                            .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).text_size(u(13.5)).text_color(c("hi")).child(name))
                            .child(div().map(|mut d| {
                                d.style().flex_shrink = Some(4.0);
                                d
                            }).min_w_0().overflow_hidden().text_ellipsis().italic().font_weight(FontWeight::MEDIUM).text_size(u(12.5)).text_color(c("txt3")).child(tag))
                            .when(f.admin, |d| d.child(admin_mark()))
                            .children(badge.map(|b| div().flex_none().child(b)))
                            .when(f.fire >= 2, |d| d.child(div().id("five").flex_none().px(u(5.0)).rounded(u(3.0)).border_1().border_color(rgba(0x96c8fff2)).bg(rgba(0x040a24d1)).text_color(white()).font_family(sans()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(10.0)).line_height(u(14.0)).tooltip(ui::tip(t("leaderboard.fire.fiveDays"))).child("5🔥")))
                            .when(count > 0, |d| d.child(div().ml_auto().pl(u(4.0)).flex_none().child(count_chip(count)))),
                    )
                    .child(self.sub(f))
                    .child(
                        div().flex().items_center().gap(u(8.0)).mt_auto().min_w_0().children(level_and_rank(f.level, 11.5)).child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(u(10.0))
                                .ml_auto()
                                .font_family(mono())
                                .text_size(u(11.0))
                                .line_height(relative(1.0))
                                .text_color(c("txt3"))
                                .children(f.last24.filter(|s| *s > 0).map(|s| {
                                    div()
                                        .id("last24")
                                        .flex()
                                        .items_center()
                                        .gap(u(3.0))
                                        .tooltip(ui::tip(t("cloud.friends.last24")))
                                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(u(11.5)).text_color(c("hi")).child(xp::dur(s)))
                                        .child(div().font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(9.5)).text_color(c("dim")).child(upper(&t("cloud.friends.h24"))))
                                }))
                                .children(f.last.as_ref().map(|l| data::day_month(l.at))),
                        ),
                    ),
            )
            .child(
                div()
                    .id("buttons")
                    .absolute()
                    .right(u(9.0))
                    .bottom(u(8.0))
                    .flex()
                    .gap(u(5.0))
                    .when(!hooks.locking.is_some_and(|on| on(&f.id, cx)), |d| d.invisible().group_hover("tile", |s| s.visible()))
                    // A click between them is not one on the card.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .children(hooks.attack.as_ref().map(|h| h(&f.id, cx)))
                    .child(small("profile", icons::PERSON, "cloud.friends.profile").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.profile(&a, cx);
                    })))
                    .child(small("chat", BUBBLE, "cloud.friends.messageTip").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.chat(&b, cx);
                    }))),
            )
            .when_some(strike, |d, s| d.left(u(s.shake.0)).top(u(s.shake.1)).child(div().absolute().inset_0().rounded(u(10.0)).overflow_hidden().child(s.over)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| if ev.click_count() >= 2 { this.chat(&p, cx) } else { this.profile(&p, cx) }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.open_menu(&m, ev.position, window, cx)));
        self.placed(Card::Friend(f.id.clone()), tile, window)
    }

    /// The friends' own header: how many, all or online, and the search.
    fn head(&self, by_text: usize, total: usize, online: usize, searching: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let active = self.search.read(cx).focus_handle(cx).is_focused(window);
        let count = if searching { tp("cloud.friends.ofCount", &[("n", &by_text.to_string()), ("total", &total.to_string())]) } else { total.to_string() };
        let seg = |id: &'static str, key: &str, n: usize, value: bool, cx: &mut Context<Self>| {
            let on = self.online == value;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(u(6.0))
                .h(u(24.0))
                .px(u(11.0))
                .rounded(u(6.0))
                .border_1()
                .cursor(pointer())
                .font_weight(FontWeight::MEDIUM)
                .text_size(u(12.5))
                .map(|d| if on { d.border_color(ca("accent", 0.45)).bg(ca("accent", 0.2)).text_color(c("hi")) } else { d.border_color(transparent_black()).text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
                .aria_label(t(key))
                .aria_selected(on)
                .child(t(key))
                .child(div().font_family(mono()).text_size(u(11.0)).text_color(c("dim")).child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.online = value;
                    cx.notify();
                }))
        };
        let search = field(&self.search, active || searching, 32.0)
            .child(ui::icon(icons::FIND, 15.0 / ui::TEXT, c(if active || searching { "accent-soft" } else { "txt3" })).absolute().left(u(11.0)))
            .pl(u(35.0))
            .max_w(u(340.0))
            .ml_auto()
            .when(!searching, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(u(5.0))
                        .rounded(u(4.0))
                        .border_1()
                        .border_color(ca("accent", 0.24))
                        .bg(white().opacity(0.03))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(10.5))
                        .line_height(u(16.0))
                        .text_color(c("txt3"))
                        .child(if cfg!(windows) { "Ctrl+F" } else { "⌘F" }),
                )
            })
            .when(searching, |d| {
                d.child(
                    div()
                        .id("clear")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(u(20.0))
                        .rounded_full()
                        .bg(ca("accent", 0.18))
                        .cursor(pointer())
                        .hover(|s| s.bg(ca("accent", 0.35)))
                        .aria_label(t("cloud.friends.searchClear"))
                        .tooltip(ui::tip(t("cloud.friends.searchClear")))
                        .child(ui::icon(icons::CLOSE, 0.65, c("txt2")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_search(window, cx);
                            this.find(window, cx);
                        })),
                )
            });
        div()
            .flex()
            .items_center()
            .gap(u(14.0))
            .mb(u(12.0))
            .child(section(&t("cloud.friends.title"), count, c("txt3"), c("dim")))
            .child(div().flex().flex_none().p(u(3.0)).rounded(u(8.0)).border_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.25)).child(seg("all", "cloud.friends.segAll", total, false, cx)).child(seg("online", "cloud.friends.segOnline", online, true, cx)))
            .child(search)
    }

    fn columns(&self) -> u16 {
        match self.width {
            w if w <= 560.0 => 1,
            w if w <= 860.0 => 2,
            w if w <= 1180.0 => 3,
            w if w <= 1500.0 => 4,
            _ => 5,
        }
    }

    fn grid(&self) -> Div {
        div().grid().grid_cols(self.columns()).gap(u(10.0))
    }
}

/// Keeps a field to its longest, as the page's `maxlength` does.
fn shorten(input: &Entity<InputState>, max: usize, window: &mut Window, cx: &mut App) {
    let v = input.read(cx).value();
    if v.encode_utf16().count() > max {
        let v = cut(&v, max);
        input.update(cx, |i, cx| {
            let end = v.len();
            i.set_value(v, window, cx);
            i.set_selected_range(end..end, cx);
        });
    }
}

fn field(input: &Entity<InputState>, on: bool, height: f32) -> Div {
    let state = input.clone();
    div()
        // Its padding and its icon put the cursor in it too.
        .on_mouse_up(MouseButton::Left, move |_, window, cx| state.read(cx).focus_handle(cx).focus(window, cx))
        .cursor_text()
        .relative()
        .flex()
        .flex_1()
        .items_center()
        .gap(u(9.0))
        .min_w_0()
        .h(u(height))
        .pl(u(11.0))
        .pr(u(8.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ca("accent", if on { 0.8 } else { 0.24 }))
        .bg(black().opacity(if on { 0.42 } else { 0.34 }))
        .when(on, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.14), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(3.0), inset: false }]))
        .font_family(sans())
        .text_size(u(13.0))
        .text_color(c("hi"))
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}

/// "FRIENDS 12"
fn section(title: &str, count: String, col: Hsla, count_col: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .h(u(26.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(11.0))
        .text_color(col)
        .child(spaced(&upper(title), 0.07, u(11.0)))
        .child(div().font_family(mono()).text_color(count_col).child(count))
}

/// Cards of the friends' own size while they load, so nothing jumps when they come.
fn skeleton(grid: Div) -> Div {
    let bone = |w: f32, h: f32| div().w(relative(w)).h(u(h)).rounded(u(4.0)).bg(ca("accent", 0.1));
    let widths = [(0.64, 0.40, 0.56), (0.52, 0.48, 0.62), (0.72, 0.36, 0.50), (0.58, 0.44, 0.66), (0.46, 0.52, 0.54)];
    grid.mt(u(66.0)).children((0..10).map(|i| {
        let (a, b, d) = widths[i % 5];
        div()
            .flex()
            .gap(u(12.0))
            .h(u(84.0))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(ca("accent", 0.12))
            .bg(black().opacity(0.16))
            .child(div().flex_none().size(u(44.0)).rounded(u(7.0)).bg(ca("accent", 0.1)))
            .child(div().flex().flex_col().flex_1().gap(u(7.0)).pt(u(2.0)).child(bone(a, 13.0)).child(bone(d, 11.0)).child(bone(b, 11.0)))
    }))
}

impl Render for FriendsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        orbiterm_ui::controls::hints(&mut self.hinted, &[(&self.search, "cloud.friends.search"), (&self.add, "cloud.friends.addPlaceholder")], window, cx);
        let (list, loaded, offline, unread, fresh) = {
            let s = self.store.read(cx);
            (s.list.clone(), s.loaded, s.offline, s.unread(), !s.fresh.is_empty())
        };
        if !fresh {
            self.seen = None;
        } else if self.seen.is_none() {
            self.seen = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = this.update(cx, |p, cx| {
                    p.store.update(cx, |m, cx| {
                        m.fresh.clear();
                        cx.notify();
                    })
                });
            }));
        }
        self.places.borrow_mut().clear();
        let typed = self.typed(cx);
        let query = fold(&typed);
        let online = list.iter().filter(|f| f.on()).count();
        let by_text: Vec<&Friend> = list.iter().filter(|f| found(f, &query)).collect();
        let mut shown: Vec<&Friend> = by_text.iter().copied().filter(|f| f.on()).collect();
        if !self.online {
            shown.extend(by_text.iter().copied().filter(|f| !f.on()));
        }
        let mut meta = String::new();
        if loaded {
            meta = tp("cloud.friends.meta", &[("count", &list.len().to_string()), ("online", &online.to_string())]);
            if unread > 0 {
                meta = format!("{meta} · {}", tp("cloud.friends.unread", &[("count", &unread.to_string())]));
            }
        }
        let shelf = self.shelf(window, cx).filter(|_| loaded);
        let hint = |icon: &'static str, title: String, text: Option<String>| {
            div()
                .flex()
                .items_center()
                .gap(u(16.0))
                .p(u(18.0))
                .rounded(u(10.0))
                .bg(ca("accent", 0.05))
                .child(div().flex().flex_none().items_center().justify_center().size(u(40.0)).rounded_full().bg(ca("accent", 0.13)).child(ui::icon(icon, 19.0 / ui::TEXT, c("accent-soft"))))
                .child(div().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).text_size(u(14.5)).line_height(u(20.0)).text_color(c("hi")).child(title)).children(text.map(|t| div().text_color(c("txt2")).child(t))))
        };
        let body: AnyElement = if !loaded {
            if offline { div().mt(u(40.0)).text_center().text_color(c("dim")).child(t("cloud.friends.offline")).into_any_element() } else { skeleton(self.grid()).into_any_element() }
        } else if list.is_empty() {
            div()
                .flex()
                .flex_col()
                .items_center()
                .mt(u(90.0))
                .text_center()
                .child(div().flex().items_center().justify_center().size(u(92.0)).rounded_full().bg(ca("accent", 0.1)).child(div().flex().items_center().justify_center().size(u(72.0)).rounded_full().border_1().border_dashed().border_color(ca("accent", 0.35)).child(ui::icon(icons::PEOPLE, 34.0 / ui::TEXT, c("accent-soft")))))
                .child(div().mt(u(18.0)).font_weight(FontWeight::BOLD).text_size(u(22.0)).line_height(u(28.0)).text_color(c("hi")).child(t("cloud.friends.emptyTitle")))
                .child(div().mt(u(8.0)).max_w(u(500.0)).text_size(u(13.5)).line_height(u(20.0)).text_color(c("txt2")).child(t("cloud.friends.emptyBody")))
                .child(div().flex().items_center().gap(u(6.0)).mt(u(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(ui::icon(icons::USER_PLUS, 15.0 / ui::TEXT, c("accent-soft"))).child(t("cloud.friends.emptyUp")))
                .into_any_element()
        } else if !shown.is_empty() {
            let tiles: Vec<Stateful<Div>> = shown.iter().enumerate().map(|(i, f)| self.tile(i, f, &typed, window, cx)).collect();
            self.grid().children(tiles).into_any_element()
        } else if !typed.is_empty() && by_text.is_empty() {
            let ours = self.filled.as_deref() == Some(&*self.add.read(cx).value());
            hint(icons::FIND, tp("cloud.friends.noMatchTitle", &[("query", &typed)]), ours.then(|| t("cloud.friends.noMatchBody"))).into_any_element()
        } else {
            hint(icons::PEOPLE, t("cloud.friends.noneOnline"), None).into_any_element()
        };
        let head = (loaded && !list.is_empty()).then(|| self.head(by_text.len(), list.len(), online, !typed.is_empty(), window, cx).mt(u(if shelf.is_some() { 14.0 } else { 22.0 })));
        let (this, known) = (cx.weak_entity(), self.width);
        ui::panel(t("cloud.view.friends"), meta)
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &gpui_base::input::Search, window, cx| {
                this.find(window, cx);
            }))
            // Escape in the search empties it first.
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.menu.is_none() && this.search.read(cx).focus_handle(cx).is_focused(window) && !this.search.read(cx).value().is_empty() {
                    cx.stop_propagation();
                    this.clear_search(window, cx);
                }
            }))
            .child(
                div()
                    .id("friends")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .font_family(sans())
                    .text_size(u(13.0))
                    .line_height(u(18.0))
                    .text_color(c("txt"))
                    .child(
                        div()
                            .relative()
                            .px(u(22.0))
                            .pt(u(18.0))
                            .pb(u(22.0))
                            .child(
                                canvas(
                                    move |b, window, cx| {
                                        // The panel's 1 px borders are inside main's 906 px body: its container is 2 px wider than this box.
                                        let width = ((b.size.width + px(2.0)) / window.rem_size() * ui::TEXT).round();
                                        if width != known {
                                            cx.defer(move |cx| {
                                                let _ = this.update(cx, |p, cx| {
                                                    p.width = width;
                                                    cx.notify();
                                                });
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .w_full()
                                .h(px(0.0)),
                            )
                            .child(div().flex().gap(u(16.0)).when(self.width <= 1180.0, |d| d.flex_col()).child(self.me_card(cx).when(self.width <= 1180.0, |d| d.flex_none())).child(self.add_card(window, cx)))
                            .children(shelf)
                            .children(head)
                            .child(body),
                    ),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

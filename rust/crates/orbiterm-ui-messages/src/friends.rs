//! The friends page: you, adding someone, the requests in and out, and everyone you know (cloud.js renderSocial).

mod actions;
pub mod ask;
mod mine;
mod tiles;

use tiles::*;
use crate::chat::cut;
use crate::data::{self, Friend, Request};
use crate::parts::{self, CHECK, NUDGE, Ring, act, count_chip, level_and_rank, marked, portrait};
use crate::store::{Messages, MessagesEvent, Place};
use crate::{hooks, sans, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::xp;
use orbiterm_ui::controls::Look;
use orbiterm_ui::menu::Menu;
use orbiterm_ui::online::Online;
use orbiterm_ui::pages::Page;
use orbiterm_ui::person::{self, Mark, admin_mark, dot, rank_color};
use orbiterm_ui::tagged::styled as rich;
use orbiterm_ui::shape::{pointer, spaced, upper};
use orbiterm_ui::{self as ui, c, ca, icons, mono, one_line};
use orbiterm_ui::moderation::Mode;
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

/// Where the page is on screen: the boxes that ask (remove, nickname) cover and centre in it, as `.fc-ask` does.
pub(crate) struct FriendsArea(pub Bounds<Pixels>);
impl Global for FriendsArea {}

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
        add.update(cx, |s, _| s.set_editor_style(add_style()));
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

    // ----- the keys -----

    // ----- the parts -----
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
                .child(div().relative().flex().items_center().justify_center().size(u(92.0)).children((1..=8).rev().map(|k| { let r = 44.0 * k as f32 / 8.0; div().absolute().top(u(46.0 - r)).left(u(46.0 - r)).size(u(2.0 * r)).rounded_full().bg(ca("accent", 0.0225)) })).child(div().absolute().top(u(6.0)).left(u(60.0)).size(u(8.0)).rounded_full().bg(c("accent-soft")).shadow(vec![BoxShadow { color: ca("accent", 0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(12.0), spread_radius: px(3.0), inset: false }])).child(div().flex().items_center().justify_center().size(u(72.0)).rounded_full().border_1().border_dashed().border_color(ca("accent", 0.35)).child(ui::icon(icons::PEOPLE, 34.0 / ui::TEXT, c("accent-soft")))))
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
            .relative()
            .child(canvas(|b, _, cx| cx.set_global(FriendsArea(b)), |_, _, _, _| {}).absolute().size_full())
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
                            .child(div().flex().gap(u(16.0)).when(self.width <= 1180.0, |d| d.flex_col()).child(self.me_card(cx).when(self.width <= 1180.0, |d| d.flex_none())).child(self.add_card(list.is_empty() || (!typed.is_empty() && by_text.is_empty()), window, cx)))
                            .children(shelf)
                            .children(head)
                            .child(body),
                    ),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

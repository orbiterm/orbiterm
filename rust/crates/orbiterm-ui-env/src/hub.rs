//! The page of shares and invites (Swift EnvHubView): the list at the left, the chosen share or invite at the right.

use crate::kit::{self, Kind, Lap, MARK, Move, Orbit, Size, Step, Tile, btn, ic, r, round, sans};
use crate::{history, icons, link, people};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, InputState};
use orbiterm_base::i18n::lang;
use orbiterm_base::{t, tp};
use orbiterm_env::hub::{Detail, HubModel, HubRow, HubState, InvitePane, RowKind, SharePane, Status, Tab};
use orbiterm_env::kit::os_key;
use orbiterm_env::people::Who;
use orbiterm_ui::menu::{ButtonPlace, Item, Menu, Picture, Place};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::hand::{self, Pieces};
use orbiterm_ui::{c, ca, hair, mix, one_line, shape};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const KEY: &str = "env-hub";

pub struct HubPage {
    model: Arc<HubModel>,
    st: HubState,
    /// The "Add people" search.
    pub(crate) search: Entity<InputState>,
    menu: Option<(Entity<Menu>, Subscription)>,
    focus: FocusHandle,
    list: ScrollHandle,
    body: ScrollHandle,
    /// What the right side shows: something else starts at its top.
    shown: String,
    /// The question that ends the share is open; the card that adds people is.
    ending: bool,
    adding: bool,
    /// Since when the question that ends the share is open: the page follows it down.
    asked: Option<Instant>,
    /// Who has just left the share, or an invite.
    pub(crate) left: [kit::Leaving<Who>; 2],
    /// The history is on the screen, and it is looked after whether it still is.
    watching: bool,
    /// The language `st` has its words in.
    lang: &'static str,
    _subs: Vec<Subscription>,
}

struct Open(WeakEntity<HubPage>);
impl Global for Open {}

fn page(cx: &App) -> Option<Entity<HubPage>> {
    cx.try_global::<Open>()?.0.upgrade()
}

pub fn open(window: &mut Window, cx: &mut App) {
    pages::show(KEY, window, cx, |window, cx| {
        let page = cx.new(|cx| HubPage::new(window, cx));
        cx.set_global(Open(page.downgrade()));
        page
    });
}

/// The hub with a share chosen, its people in front.
pub fn open_at(id: &str, window: &mut Window, cx: &mut App) {
    open(window, cx);
    if let Some(page) = page(cx) {
        page.update(cx, |p, cx| {
            p.model.select(id);
            p.model.set_tab(Tab::People);
            p.refresh(window, cx);
        });
    }
}

/// The hub at an invite: where its files would go.
pub fn open_invite(id: &str, window: &mut Window, cx: &mut App) {
    open(window, cx);
    if let Some(page) = page(cx) {
        page.update(cx, |p, cx| {
            p.model.open_invite(id);
            p.refresh(window, cx);
        });
    }
}

pub fn streamer_changed(on: bool, cx: &mut App) {
    if let Some(page) = page(cx) {
        page.update(cx, |p, cx| {
            p.model.streamer_changed(on);
            p.st = p.model.state();
            cx.notify();
        });
    }
}

/// The system's dialog for a folder. Nothing happens when it is put off.
pub(crate) fn choose_folder(cx: &mut App, then: impl FnOnce(&str) + 'static) {
    // A hidden run puts nothing on the screen.
    if orbiterm_base::paths::hidden() {
        return;
    }
    let prompt = t("env.invite.folder.choose").replace('…', "");
    let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(prompt.into()), title: None, message: None });
    cx.spawn(async move |_| {
        if let Ok(Ok(Some(chosen))) = paths.await
            && let Some(p) = chosen.first()
        {
            then(&p.to_string_lossy());
        }
    })
    .detach();
}

/// Whether the hub is what its window shows now.
fn in_front(cx: &App) -> bool {
    pages::in_front(KEY, cx)
}

impl Focusable for HubPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for HubPage {
    fn title(&self, _: &App) -> SharedString {
        t("env.hub.title").into()
    }
}

impl Drop for HubPage {
    fn drop(&mut self) {
        self.model.close();
    }
}

impl HubPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = HubModel::new(&crate::sync(cx), None);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("env.share.sheet.search")));
        let env = crate::rev_source(cx);
        let me = cx.weak_entity();
        let subs = vec![
            cx.observe_in(&env, window, |this, _, window, cx| this.refresh(window, cx)),
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change)
                    && let Detail::Share(p) = &this.st.detail
                {
                    p.people.set_query(&state.read(cx).value());
                }
            }),
            // Before the app's own: Cmd+1 and Cmd+2 are a share's tabs while the keyboard is in the hub.
            cx.intercept_keystrokes(move |ev, window, cx| {
                if let Some(this) = me.upgrade()
                    && this.update(cx, |this, cx| this.tab_key(&ev.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }),
        ];
        let st = model.state();
        HubPage {
            model,
            st,
            search,
            menu: None,
            focus: cx.focus_handle(),
            list: ScrollHandle::new(),
            body: ScrollHandle::new(),
            shown: String::new(),
            ending: false,
            adding: false,
            asked: None,
            left: Default::default(),
            watching: false,
            lang: lang(),
            _subs: subs,
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st = self.model.state();
        let shown = match &self.st.detail {
            Detail::Empty { .. } => String::new(),
            Detail::Invite(p) => format!("invite {}", p.id),
            Detail::Link(m) => format!("link {}", m.state().share.id),
            Detail::Share(p) => format!("share {} {:?}", p.share.id, p.tab),
        };
        if self.shown != shown {
            self.shown = shown;
            self.body = ScrollHandle::new();
            (self.ending, self.adding) = (false, false);
        }
        let people = match &self.st.detail {
            Detail::Share(p) if p.tab == Tab::People => p.people.state(),
            _ => None,
        };
        let ending = people.as_ref().is_some_and(|p| p.danger.confirm.is_some());
        if ending && !self.ending {
            // It may have been asked from the menu, far above it.
            self.asked = Some(Instant::now());
            self.body.scroll_to_bottom();
        }
        self.ending = ending;
        let adding = people.is_some_and(|p| p.adding.is_some());
        if self.adding != adding {
            self.adding = adding;
            if self.search.focus_handle(cx).is_focused(window) {
                self.focus.focus(window, cx);
            }
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    /// The history's values hide, and nothing is asked for, once another page is in front of it.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let on = matches!(&self.st.detail, Detail::Share(p) if p.history.is_some());
        if !on || !in_front(cx) {
            return;
        }
        self.model.set_in_front(true);
        if std::mem::replace(&mut self.watching, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let still = this.update(cx, |this, cx| {
                    let front = in_front(cx);
                    this.model.set_in_front(front);
                    this.watching = front && matches!(&this.st.detail, Detail::Share(p) if p.history.is_some());
                    this.watching
                });
                if !still.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    // ---------- the keys ----------

    fn tab_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ours = k.modifiers.secondary(cx) && k.modifiers.number_of_modifiers() == 1 && self.focus.contains_focused(window, cx) && matches!(self.st.detail, Detail::Share(_));
        let tab = match k.key.as_str() {
            "1" => Tab::People,
            "2" => Tab::History,
            _ => return false,
        };
        if ours {
            self.model.set_tab(tab);
        }
        ours
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt || k.modifiers.function {
            return;
        }
        match k.key.as_str() {
            "escape" => {
                if !self.step_back() {
                    return;
                }
            }
            // On a button, Return is that button's.
            "up" | "down" if cfg!(windows) && !self.search.focus_handle(cx).is_focused(window) => self.model.step(if k.key == "up" { -1 } else { 1 }),
            "enter" if self.focus.is_focused(window) => match &self.st.detail {
                Detail::Invite(p) => self.model.open_invite(&p.id.clone()),
                Detail::Link(m) => link::go(m),
                _ => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Esc: the question that is open, else the card or the step.
    fn step_back(&mut self) -> bool {
        match &self.st.detail {
            Detail::Link(m) => link::back(m),
            Detail::Invite(p) if p.asking => self.model.ask_decline(None),
            Detail::Share(p) => match (&p.history, p.people.state()) {
                (Some(h), _) if h.state().rows.iter().any(|r| r.confirming) => h.confirm(None),
                (None, Some(s)) if s.danger.confirm.is_some() || s.inside.iter().chain(&s.waiting).any(|w| w.confirm.is_some()) => p.people.set_ask(None),
                (None, Some(s)) if s.adding.is_some() => p.people.set_adding(false),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// "Decline": Windows asks first.
    fn decline(&self, id: &str) {
        if cfg!(windows) { self.model.ask_decline(Some(id)) } else { self.model.decline(id) }
    }

    /// A menu; the keyboard comes back to the page after it.
    pub(crate) fn popup(&mut self, items: Vec<Item>, at: impl Into<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::mac_system(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus.focus(window, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    // ---------- the list ----------

    fn list(&mut self, room: Room, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut col: Vec<AnyElement> = Vec::new();
        let groups = [("env.hub.group.waiting", self.st.waiting.clone(), true), ("env.hub.group.mine", self.st.mine.clone(), false), ("env.hub.group.withMe", self.st.with_me.clone(), false)];
        let mut n = 0;
        for (key, rows, hot) in groups {
            if rows.is_empty() {
                continue;
            }
            col.push(kit::section(t(key), Some(rows.len().to_string()), hot, true).pt(r(1.125)).px(r(0.625)).pb(r(0.5)).into_any_element());
            for row in rows {
                col.push(self.row(n, row, cx));
                n += 1;
            }
        }
        // In the smallest room the title stands alone.
        let count = |key: &str, n: usize| (n > 0 && room != Room::Tight).then(|| kit::count(key, n));
        let counts: Vec<String> = [count("env.hub.count.projects", self.st.projects), count("env.hub.count.invites", self.st.invites)].into_iter().flatten().collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .w(r(if room == Room::Tight { 17.75 } else { 20.5 }))
            .h_full()
            .map(|d| if hand::own() { d } else { d.bg(ca("deep", 0.42)).border_r_1().border_color(hair()) })
            // The two columns are parted by a line, or by two of them.
            .when(hand::own(), |d| d.child(hand::upright().absolute().top_0().right_0()))
            .when(hand::characters(), |d| d.child(hand::upright().absolute().top_0().right(px(3.0))))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .gap(r(0.5))
                    .pt(r(1.25))
                    .px(r(1.25))
                    .pb(r(0.75))
                    .child(kit::title(t("env.hub.title"), 1.25, 1.0).flex_1())
                    .child(div().flex_none().text_size(r(0.75)).text_color(c("txt3")).child(counts.join(" · "))),
            )
            .child(div().id("env-hub-list").role(Role::List).aria_label(t("env.hub.list.aria")).track_scroll(&self.list).flex_1().min_h_0().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::NONE).px(r(0.625)).pb(r(1.25)).children(col))
    }

    fn row(&mut self, n: usize, row: HubRow, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id.clone();
        let gap = r(hand::either(0.5, 0.25));
        let small = || div().flex().items_center().gap(gap).min_w_0().overflow_hidden().whitespace_nowrap().text_size(r(0.6875)).text_color(hand::either(c("txt2"), c("txt3")));
        let point = || div().flex_none().text_color(hand::either(c("faint"), hand::tree())).child("·");
        let title = one_line(row.title.clone()).text_size(r(0.875)).font_weight(FontWeight::SEMIBOLD).text_color(if row.selected { hand::either(c("hi"), hand::on()) } else { kit::name_ink() });
        let under = if hand::own() && row.selected { hand::pick(0.0) } else { mix(kit::win_top(), c("bg"), 0.4) };
        let (art, body) = match row.kind {
            RowKind::Invite { from, line, vars, ago, answering } => {
                let art = div()
                    .relative()
                    .flex_none()
                    .size(r(2.5))
                    .child(kit::tile(&row.letter, row.variant, 2.5, Tile::Waiting))
                    .child(div().absolute().right(r(-0.375)).bottom(r(-0.375)).when(!hand::own(), |d| d.p(px(2.0))).rounded_full().bg(under).child(kit::face(&from, 1.375, cx)));
                let (yes, no) = (row.id.clone(), row.id.clone());
                let body = div()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(r(0.4375))
                            .child(title)
                            .child(if hand::own() {
                                div().flex_none().font_weight(FontWeight::BOLD).text_color(c("orange")).child("*")
                            } else {
                                div().flex_none().size(r(0.4375)).rounded_full().bg(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.9), offset: Point::default(), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }])
                            }),
                    )
                    .child(one_line(line.render()).pt(r(0.1875)).text_size(r(0.6875)).text_color(hand::either(c("txt2"), c("txt3"))))
                    .child(small().pt(r(0.4375)).child(row.files.render()).child(point()).child(vars.render()).children(ago.map(|a| div().flex().gap(gap).child(point()).child(a))))
                    .child(
                        div()
                            .flex()
                            .gap(r(0.375))
                            .pt(r(0.625))
                            .child(btn(("hub-yes", n), t("env.hub.invite.open"), Kind::Primary, Size::Xs).off(answering).click(cx.listener(move |this, _, _, _| this.model.open_invite(&yes))))
                            .child(btn(("hub-no", n), t("env.hub.invite.decline"), Kind::Second, Size::Xs).off(answering).click(cx.listener(move |this, _, _, _| this.decline(&no)))),
                    );
                (art, body)
            }
            RowKind::Share { faces, folder, not_linked, role, status, failed } => {
                let ground = if row.selected { mix(kit::win_top(), c("accent"), 0.3) } else { mix(kit::win_top(), c("bg"), 0.4) };
                let place = div().flex().items_center().gap(r(0.3125)).min_w_0().pt(r(0.1875)).text_size(r(0.6875)).text_color(c("txt3"));
                let path = hand::either(c("txt3"), c(if row.selected { "txt2" } else { "sky" }));
                let place = match folder.as_ref() {
                    Some(f) => place.child(ic(icons::FOLDER, kit::os(0.625, 0.6875), c("txt3"))).child(kit::folder(f.clone()).text_color(path)),
                    None => place.child(kit::unlinked(0.625, 0.6875, c("txt3"))).child(one_line(not_linked.render()).when(!hand::own(), |d| d.italic())),
                };
                let body = div()
                    .child(div().flex().items_center().gap(r(0.5)).child(title.flex_1()).child(div().flex_none()).child(kit::faces(&faces, 1.25, 3, ground, cx)))
                    .child(place)
                    .child(small().pt(r(0.4375)).child(t(role.key())).child(point()).child(row.files.render()).children(status.map(|s| div().flex().gap(gap).child(point()).child(pill(("hub-state", n), s, failed)))));
                (kit::tile(&row.letter, row.variant, 2.5, if folder.is_some() { Tile::Normal } else { Tile::Off }), body)
            }
        };
        div()
            .id(("hub-row", n))
            .role(Role::ListItem)
            .aria_label(row.title.clone())
            .aria_selected(row.selected)
            .flex()
            .gap(r(0.75))
            .pt(r(0.6875))
            .pr(r(0.75))
            .pb(r(0.75))
            .pl(r(0.625))
            .relative()
            .rounded(r(0.875))
            .map(|d| if row.selected && hand::own() { d.as_your_row() } else if row.selected { d.bg(kit::chosen()).shadow(vec![kit::shade(ca("accent", 0.1), 0.0, 1.5)]) } else { d.child(kit::under(ca("txt", 0.045), 0.875)) })
            .cursor(shape::pointer())
            .tab_index(0)
            .focus_visible(|s| if cfg!(windows) { kit::focused(s) } else { s.shadow(vec![BoxShadow { color: c("hi"), offset: Point::default(), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }]) })
            .on_click(cx.listener(move |this, _, _, _| this.model.select(&id)))
            .when(row.selected && !hand::own(), |d| d.child(div().absolute().inset_0().rounded(r(0.875)).border_1().border_color(kit::ring())))
            .child(art)
            .child(body.flex_1().min_w_0())
            .into_any_element()
    }

    // ---------- the right side ----------

    fn empty(&self, recent: &[(String, String)]) -> AnyElement {
        let button = t("env.share.button");
        let text = tp("env.hub.empty.text", &[("button", &button)]);
        let first = recent.first().map(|(folder, name)| {
            let folder = folder.clone();
            btn("hub-first", tp("env.hub.empty.open", &[("project", name)]), Kind::Primary, Size::Lg).icon(icons::TERMINAL).click(move |_, window, cx| crate::open_env(&folder, window, cx))
        });
        // Windows' row has the first one again.
        let more: Vec<AnyElement> = recent
            .iter()
            .enumerate()
            .skip(usize::from(!cfg!(windows)))
            .map(|(i, (folder, name))| {
                let to = folder.clone();
                let tile = kit::tile(&orbiterm_env::kit::tile_letter(name), orbiterm_env::kit::tile_variant(folder), 1.125, Tile::Normal);
                btn(("hub-recent", i), name.clone(), Kind::Second, Size::Sm).lead(tile).click(move |_, window, cx| crate::open_env(&to, window, cx)).into_any_element()
            })
            .collect();
        div()
            .id("hub-empty")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::NONE)
            .px(r(1.0))
            .pb(r(2.0))
            .child(div().flex().flex_none().items_center().h(r(3.25)).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("txt2")).child(if hand::own() { kit::title(t("env.hub.title"), 0.8125, 0.8125) } else { div().child(t("env.hub.title")) }))
            .child(Orbit { letter: "", width: 15.0, empty: true, ember: Lap::Slow, ..Default::default() }.draw().mt(r(1.5)).mb(r(1.25)))
            .child(div().flex().justify_center().child(kit::title(t("env.hub.empty.title"), 1.375, 1.125)))
            .child(kit::spread(div(), 0.875, 17.0, 0.5, 1.5).max_w(r(26.0)).pt(r(0.5)).text_center().text_color(c("txt2")).child(kit::stress(&text, &button)))
            .children(first.map(|b| div().pt(r(1.5)).child(b)))
            .when(!more.is_empty(), |d| {
                d.child(div().flex().flex_wrap().justify_center().items_center().gap(r(0.5)).pt(r(0.75)).child(div().text_size(r(0.75)).text_color(c("txt3")).child(t("env.hub.empty.recent"))).children(more))
            })
            .into_any_element()
    }

    /// A waiting invite read in full: the hand-over, who wants to share what, its files and the people in it, and the two answers.
    fn invite(&self, p: &InvitePane, cx: &mut Context<Self>) -> AnyElement {
        let heading = tp("env.invite.card.title", &[("name", MARK[0]), ("title", &p.title)]);
        let (before, after) = heading.split_once(MARK[0]).unwrap_or(("", &heading));
        let (plain, lit) = if hand::own() { ("txt", if hand::blocks() { "magenta" } else { "amber" }) } else { ("hi", "accent-pale") };
        let mut parts = vec![(before, plain), (&p.from.name, lit)];
        // Windows lights the project's name too.
        match after.split_once(p.title.as_str()).filter(|_| cfg!(windows)) {
            Some((between, rest)) => parts.extend([(between, plain), (&p.title, lit), (rest, plain)]),
            None => parts.push((after, plain)),
        }
        let heading: Vec<(String, Hsla)> = parts.into_iter().map(|(text, color)| (text.to_owned(), c(color))).collect();
        // The light behind the hand-over: its box in rem.
        let (w, h) = if cfg!(windows) { (30.8, 14.0) } else { (30.0, 14.0) };
        let art = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(r(hand::either(12.5, 9.0)))
            .rounded(r(1.25))
            .overflow_hidden()
            .border_1()
            .border_color(if hand::own() { hair() } else if cfg!(windows) { kit::hair2() } else { ca("accent", 0.28) })
            .bg(hand::either(ca("deep", 0.45), hand::page_box()))
            .when(!hand::own(), |d| d.child(div().absolute().top(relative(0.5)).left(relative(0.5)).mt(r(h / -2.0)).ml(r(w / -2.0)).w(r(w)).h(r(h)).child(kit::bloom(0.2))))
            .child(kit::handoff(&p.from, &p.letter, p.variant, 4.5, cx).relative());
        let people = (!p.people.is_empty()).then(|| {
            kit::chip(kit::names(&p.names), None, false).pr(kit::os(kit::inside(0.5), r(0.375))).gap(r(0.3125)).flex_row_reverse().child(kit::faces(&p.people, 1.125, 3, kit::win_top(), cx))
        });
        let (yes, no, sure) = (p.id.clone(), p.id.clone(), p.id.clone());
        let wrong = p.error.as_ref().map(|e| e.render());
        let question = p.asking.then(|| {
            let ask = kit::Confirm {
                id: 0,
                icon: icons::PERSON_X,
                title: t("env.invite.decline.title"),
                text: tp("env.invite.decline.text", &[("name", &p.from.name)]),
                button: t("env.invite.decline.go"),
                warm: false,
                busy: p.declining.then(|| t("env.invite.card.declining")),
                error: wrong.clone(),
            };
            ask.draw(cx.listener(|this, _, _, _| this.model.ask_decline(None)), cx.listener(move |this, _, _, _| this.model.decline(&sure)))
        });
        // The Mac's button itself says that it works; on Windows the question does.
        let step = if p.declining && !p.asking { Step::Busy } else { Step::Idle };
        div()
            .id("hub-invite")
            .size_full()
            .overflow_y_scroll()
            .scroll_bar(if cfg!(windows) { orbiterm_ui::scroll::NONE } else { orbiterm_ui::scroll::light() })
            .track_scroll(&self.body)
            .px(r(2.5))
            .pt(r(2.25))
            .pb(r(3.0))
            .child(
                div()
                    .max_w(r(40.0))
                    .mx_auto()
                    .child(art)
                    .child(kit::spread(crate::track::tight_lines(heading, hand::either(-0.02, 0.0), FontWeight::BOLD), hand::either(1.625, 1.125), hand::either(30.0, 21.0), 0.12, 1.25).id("invite-heading").role(Role::Heading).aria_label(p.heading.render()).pt(r(1.75)))
                    .child(kit::spread(div(), hand::either(0.9375, 0.8125), hand::either(19.0, 16.0), 0.4, 1.55).pt(r(0.75)).text_color(c("txt2")).child(kit::sentence(p.text.render())))
                    .child(div().flex().flex_wrap().gap(r(0.375)).when(hand::own(), |d| d.gap_x(r(1.0))).pt(r(1.0)).children(p.paths.iter().map(|f| kit::chip(f.clone(), Some(kit::os(icons::DOC_MAC, icons::DOC)), cfg!(windows)).pr(kit::os(kit::inside(0.5), r(0.375))))).children(people))
                    .child(
                        div()
                            .flex()
                            .gap(r(0.625))
                            .pt(r(1.75))
                            .child(btn("invite-open", t("env.invite.card.open"), Kind::Primary, Size::Lg).key("\u{21a9}").click(cx.listener(move |this, _, _, _| this.model.open_invite(&yes))))
                            .child(
                                btn("invite-no", t("env.invite.card.decline"), Kind::Second, Size::Lg)
                                    .step(step, t("env.invite.card.declining"))
                                    .off(p.declining && p.asking)
                                    .click(cx.listener(move |this, _, _, _| this.decline(&no))),
                            ),
                    )
                    .children(question.map(|q| q.mt(r(0.75))))
                    .children(wrong.filter(|_| !p.asking).map(|e| kit::trouble(e).pt(r(0.75))))
                    .child(kit::note(icons::LOCK, t("env.invite.card.safe")).pt(r(1.5))),
            )
            .into_any_element()
    }

    /// What can be done with the share that is open.
    fn share_menu(&mut self, at: impl Into<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let Detail::Share(p) = &self.st.detail else { return };
        let mut items = Vec::new();
        if let Some(root) = p.facts.root.clone() {
            items.push(Item::new(p.show_in_finder.render(), move |_, cx| cx.reveal_path(Path::new(&root))).picture(Picture::Symbol("folder")));
        }
        let (hist, ask, id) = (self.model.clone(), self.model.clone(), p.share.id.clone());
        let end_sign = if p.facts.role == orbiterm_env::kit::Role::Owner { "stop.circle" } else { "rectangle.portrait.and.arrow.right" };
        items.push(Item::new(t("env.share.manage.history"), move |_, _| hist.set_tab(Tab::History)).picture(Picture::Symbol("clock.arrow.circlepath")));
        items.push(Item::Separator);
        items.push(Item::danger(p.end.render(), move |_, _| ask.ask_end(&id)).picture(Picture::Symbol(end_sign)));
        self.popup(items, at, window, cx);
    }

    fn share(&mut self, p: &SharePane, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let root = p.facts.root.clone();
        let place = ButtonPlace::default();
        let more = place.clone();
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(r(0.5))
            .h(r(3.25))
            .px(r(1.25))
            .children(root.map(|root| btn("hub-open-env", t("env.hub.bar.openEnv"), Kind::Second, Size::Sm).icon(icons::TERMINAL).click(move |_, window, cx| crate::open_env(&root, window, cx))))
            .child(div().relative().child(place.mark()).child(round("hub-more", icons::DOTS, t(&os_key("env.hub.bar.more")), Size::Sm).click(cx.listener(move |this, _, window, cx| {
                this.share_menu(more.right_below(px(6.0)), window, cx);
            }))));
        // Windows opens the same menu on a right click up here.
        let menu = |d: Div, cx: &mut Context<Self>| {
            d.when(cfg!(windows), |d| d.on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, window, cx| this.share_menu(ev.position, window, cx))))
        };
        let bar = menu(bar, cx);
        let lap = if p.facts.root.is_none() { Lap::Off } else if crate::sync(cx).syncing() { Lap::Fast } else { Lap::Slow };
        let room = Room::of(window);
        let side = r(if room == Room::Tight { 1.25 } else { 2.5 });
        let top = head(p, &self.model, lap, room, window);
        let top = menu(top, cx);
        let model = self.model.clone();
        let both = vec![(Tab::People, t("env.hub.tab.people"), Some(p.inside)), (Tab::History, t("env.hub.tab.history"), None)];
        let switch = kit::segments("hub-tabs", String::new(), &p.tab, both, false, false, move |tab, _, _| model.set_tab(*tab));
        let tabs = div().flex().flex_wrap().items_center().gap(r(0.75)).pb(r(1.25)).child(switch).child(div().flex_1()).children(p.history.as_ref().and_then(history::filter));
        let body = match (&p.history, p.tab) {
            (Some(h), Tab::History) => history::pane(h, &p.letter, p.variant, cx),
            (None, Tab::History) => div().into_any_element(),
            (_, Tab::People) => div().children(p.added.as_ref().map(|o| link::added(o, 1.5))).child(people::pane(&p.people, &p.share.id, self, window, cx)).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(bar)
            .child(div().flex_none().px(side).child(div().max_w(r(42.0)).mx_auto().child(top).child(tabs)))
            .child(div().id("hub-body").track_scroll(&self.body).flex_1().min_h_0().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::NONE).px(side).child(div().max_w(r(42.0)).mx_auto().pb(r(3.0)).child(body)))
            .into_any_element()
    }
}

/// How wide the page is. Main's window never got under 56 rem; ours is a tab beside the rail and can.
#[derive(Clone, Copy, PartialEq)]
enum Room {
    Full,
    Narrow,
    /// Hardly wider than the list: no picture in the head.
    Tight,
}

impl Room {
    fn of(window: &Window) -> Room {
        let under = |x: f32| window.viewport_size().width < r(x).to_pixels(window.rem_size());
        if under(50.0) { Room::Tight } else if under(60.5) { Room::Narrow } else { Room::Full }
    }
}

fn pill(id: impl Into<ElementId>, s: Status, failed: Option<orbiterm_env::api::Msg>) -> Stateful<Div> {
    kit::status(id, s.kind, s.msg.render(), failed.map(|e| e.render()))
}

/// A share's head: its people around it, its name, its folder here, and what there is to know of it.
fn head(p: &SharePane, model: &Arc<HubModel>, ember: Lap, room: Room, window: &Window) -> Div {
    // On Windows the lines always wrap.
    let wraps = cfg!(windows) || room != Room::Full;
    let place = div().flex().when(wraps && p.folder.is_none(), |d| d.flex_wrap()).items_center().gap(r(0.375)).min_w_0().pt(r(0.5)).text_size(r(0.8125));
    let place = match &p.folder {
        Some(f) => place.text_color(c("txt2")).child(ic(icons::FOLDER, 0.75, c("txt2"))).child(kit::folder(f.clone()).when(hand::own(), |d| d.text_color(c("sky")))),
        None => {
            let (model, id) = (model.clone(), p.share.id.clone());
            place
                .text_color(c("txt3"))
                .child(div().flex().items_center().gap(r(0.375)).min_w_0().child(kit::unlinked(0.75, 0.75, c("txt3"))).child(one_line(p.not_linked.render())))
                .child(div().flex_none().when(!wraps, |d| d.pl(r(0.5))).child(btn("hub-choose", t("env.invite.folder.choose"), Kind::Second, Size::Xs).click(move |_, _, cx| {
                    let (model, id) = (model.clone(), id.clone());
                    choose_folder(cx, move |folder| model.link_folder(&id, folder));
                })))
        }
    };
    // Several lines, or one in which each gets the same room, none more than it needs, and is cut there (as SwiftUI does it).
    let fact = |words: kit::Rich| {
        let whole = words.width(r(0.75).to_pixels(window.rem_size()), window).ceil();
        div().map(|d| if wraps { d.flex_none() } else { d.flex_1().min_w_0().max_w(whole).overflow_hidden().text_ellipsis() }).child(words)
    };
    let facts = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_x(r(0.875))
        .when(wraps, |d| d.flex_wrap().gap_y(r(0.5)))
        .pt(r(0.875))
        .text_size(r(0.75))
        .text_color(hand::either(c("txt2"), c("txt3")))
        .whitespace_nowrap()
        .child(fact(kit::stress(&p.files.render(), &p.share.files.len().to_string())))
        .child(kit::dot())
        .child(fact(kit::stress(&p.vars.render(), &p.share.vars.to_string())))
        .child(kit::dot())
        .child(fact(kit::stress(&p.you.render(), &t(p.facts.role.key()))))
        .when_some(p.status.clone(), |d, s| d.child(kit::dot()).child(pill("hub-pill", s, p.facts.failed.clone())));
    div()
        .flex()
        .items_center()
        .gap(r(1.75))
        .pt(r(0.25))
        .pb(r(1.5))
        .when(room != Room::Tight, |d| d.child(Orbit { letter: &p.letter, variant: p.variant, seats: &p.seats, width: 11.0, ember, ..Default::default() }.draw()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(kit::project_title(p.title.clone()))
                .child(place)
                .child(facts),
        )
}

impl Render for HubPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch(cx);
        if std::mem::replace(&mut self.lang, lang()) != self.lang {
            self.st = self.model.state();
        }
        let detail = self.st.detail.clone();
        if self.asked.is_some_and(|at| at.elapsed() < Duration::from_millis(300)) {
            self.body.scroll_to_bottom();
        }
        // The Mac's right side comes anew with another share, Windows' with another tab too.
        let shown = match &detail {
            Detail::Share(p) if cfg!(target_os = "macos") => p.share.id.clone(),
            _ => self.shown.clone(),
        };
        let whole = matches!(detail, Detail::Empty { .. });
        let list = (!whole).then(|| self.list(Room::of(window), cx));
        let right = match &detail {
            Detail::Empty { recent } => self.empty(recent),
            Detail::Invite(p) => self.invite(p, cx),
            Detail::Link(m) => link::pane(m, &self.body, cx),
            Detail::Share(p) => self.share(p, window, cx),
        };
        let come = kit::os(Move::Out(0.24), Move::Glide(0.24));
        let right = kit::anew("hub-pane", shown, come, |k, _| kit::rise(div().size_full().child(right), k).into_any_element()).at_first(cfg!(windows));
        div()
            .id("env-hub")
            .text_selectable(cfg!(windows))
            .track_focus(&self.focus)
            .key_context("EnvHub")
            .on_key_down(cx.listener(Self::key))
            .flex()
            .size_full()
            .relative()
            .font_family(sans())
            .text_size(r(0.8125))
            .line_height(kit::lines(0.0, 1.45))
            .text_color(c("txt"))
            .child(kit::ground())
            .children(list)
            .child(div().relative().flex_1().min_w_0().h_full().child(right))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

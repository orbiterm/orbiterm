//! Orbiterm T3: Herdr T3 (JinJieBeWater/herdr-t3, Apache-2.0) in Orbiterm. A list of every chat and terminal at the left, the
//! Inbox, with what needs its person on top and what was settled at its foot; the terminals beside it in tabs and splits; Go
//! to and Home a key away. Its sizes, colours and words are that layout's own (`layouts/herdr-t3.json` and its mods).

mod card;
mod chrome;
mod home;
mod list;
mod lists;
mod pick;
mod pops;
mod tabs;

use crate::host::{self, Ask, Tab};
use crate::look::{self, ink, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, InputState};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_model::inbox::{self, Card, Kept, Kind, Shelves, State};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::layout::Layout;
use pops::Pop;
use serde_json::json;
use std::time::Duration;

/// What the window looks like, kept on this computer.
const VIEW: &str = "layout.t3";
/// How long a note with its Undo stays.
const NOTE: Duration = Duration::from_secs(5);

/// The line between the list and the terminals, while it is dragged.
struct SideLine;
impl Render for SideLine {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The shelves at the list's foot.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shelf {
    Working,
    Snoozed,
    Settled,
}

pub struct T3 {
    hub: Entity<Hub>,
    layout: Entity<Layout>,
    kept: Kept,
    /// The two lists, Spaces and Agents, in place of the Inbox.
    lists: bool,
    /// The list is there at all.
    side: bool,
    /// Which shelves are open: Working, Snoozed, Settled.
    open: [bool; 3],
    search: Entity<InputState>,
    query: String,
    /// The folders picked to be the only ones listed.
    spaces: Vec<String>,
    /// How many settled ones are listed.
    limit: usize,
    pop: Option<Pop>,
    /// Go to's and New's own field, and the row the keys are on.
    pick: Entity<InputState>,
    picked: usize,
    /// The dashboard with the orbit map shows in Home's place.
    map: bool,
    /// What the last doing said, and the cards as they were before it.
    note: Option<(String, Kept, Task<()>)>,
    tick: Option<Task<()>>,
    /// Has the keys while Home is in the tabs' place.
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl T3 {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hub, layout) = (Hub::global(cx), Layout::global(cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("t3.search")));
        let pick = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("t3.goto.search")));
        let view = prefs::get(VIEW).unwrap_or_default();
        let on = |key: &str, or: bool| view[key].as_bool().unwrap_or(or);
        let subs = vec![
            cx.subscribe(&hub, |this, _, event: &HubEvent, cx| {
                if matches!(event, HubEvent::State | HubEvent::Chats | HubEvent::Renamed(_)) {
                    this.follow(cx);
                    cx.notify();
                }
            }),
            cx.observe(&layout, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe_in(&pick, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.picked = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.pick_enter(window, cx),
                _ => {}
            }),
        ];
        let mut this = T3 {
            hub,
            layout,
            kept: Kept::kept(),
            lists: on("lists", false),
            side: on("side", true),
            open: [on("working", true), on("snoozed", false), on("settled", false)],
            search,
            query: String::new(),
            spaces: Vec::new(),
            limit: inbox::FIRST,
            pop: None,
            pick,
            picked: 0,
            map: false,
            note: None,
            tick: None,
            focus: cx.focus_handle(),
            _subs: subs,
        };
        this.follow(cx);
        this
    }

    fn keep_view(&self) {
        prefs::set(VIEW, json!({"lists": self.lists, "side": self.side, "working": self.open[0], "snoozed": self.open[1], "settled": self.open[2]}));
    }

    /// The list shows or hides (the app's own key for its list of chats).
    pub fn toggle_side(&mut self, cx: &mut Context<Self>) {
        self.side = !self.side;
        self.keep_view();
        cx.notify();
    }

    pub(crate) fn toggle_lists(&mut self, cx: &mut Context<Self>) {
        self.lists = !self.lists;
        self.keep_view();
        cx.notify();
    }

    pub(crate) fn toggle_shelf(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        let at = shelf as usize;
        self.open[at] = !self.open[at];
        self.keep_view();
        cx.notify();
    }

    /// Every chat and terminal as a card, unsorted.
    pub(crate) fn cards(&self, cx: &App) -> Vec<Card> {
        let hub = self.hub.read(cx);
        let folders = &hub.list.folders;
        let space = |key: &str, cwd: &str| {
            let found = folders.get_key_value(key).or_else(|| folders.iter().find(|(_, f)| f.cwd == cwd || f.path == cwd));
            let name = |path: &str| orbiterm_base::folders::last_part(path).to_owned();
            found.map_or_else(|| (cwd.to_owned(), name(cwd)), |(key, f)| (key.clone(), name(&f.path)))
        };
        let mut live: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for s in hub.sessions().iter().filter(|s| s.live && s.status != "ended") {
            live.push(&s.id);
            live.extend(s.conv_id.iter().flatten().map(String::as_str));
            let (key, name) = space("", &s.cwd);
            let title = [&s.title, &s.last_prompt, &s.name].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_else(|| s.tool.clone());
            let seen = self.kept.is_seen(&s.id, s.status_since);
            let limit_hit = hub.chats.briefs.get(&s.id).is_some_and(|b| b.limit_hit);
            out.push(Card {
                id: s.id.clone(),
                kind: Kind::Agent,
                title,
                space: key,
                space_name: name,
                branch: s.branch.clone(),
                worktree: s.wt.as_ref().is_some_and(|w| w.linked),
                program: look::program(&s.tool).into(),
                state: inbox::state(&s.status, seen, s.prompts == 0, limit_hit),
                attention: s.waiting_for.clone().filter(|w| !w.trim().is_empty()),
                since: s.status_since,
                begun: s.status_since,
                agents: s.agents_running,
            });
        }
        for term in &hub.list.terms {
            let (key, name) = space(&term.key, &term.cwd);
            let title = [&term.job, &term.title].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_else(|| t("t3.terminal"));
            out.push(Card { id: term.id.clone(), kind: Kind::Shell, title, space: key, space_name: name, branch: String::new(), worktree: false, program: String::new(), state: State::Idle, attention: None, since: 0.0, begun: 0.0, agents: 0 });
        }
        for r in hub.list.rows.iter().filter(|r| !live.contains(&r.id.as_str()) && r.sid.as_deref().is_none_or(|sid| !live.contains(&sid))) {
            let (key, name) = space(&r.key, &r.cwd);
            let title = if r.title.trim().is_empty() { r.last_prompt.clone() } else { r.title.clone() };
            out.push(Card { id: r.id.clone(), kind: Kind::Saved, title, space: key, space_name: name, branch: String::new(), worktree: false, program: look::program(&r.tool).into(), state: State::Idle, attention: None, since: r.mtime.unwrap_or(0.0), begun: 0.0, agents: 0 });
        }
        out
    }

    /// The cards the search and the picked folders leave, each on its shelf.
    pub(crate) fn shelves(&self, cx: &App) -> Shelves {
        inbox::shelve(inbox::sift(self.cards(cx), &self.query, &self.spaces), &self.kept, now_ms())
    }

    /// The folders with something in them, by name: their key and name.
    pub(crate) fn all_spaces(&self, cx: &App) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = Vec::new();
        for c in self.cards(cx) {
            if !all.iter().any(|(key, _)| *key == c.space) {
                all.push((c.space, c.space_name));
            }
        }
        all.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        all
    }

    /// The folder of a space on the disk, to start something in.
    pub(crate) fn folder(&self, space: &str, cx: &App) -> std::path::PathBuf {
        let hub = self.hub.read(cx);
        let path = hub.list.folders.get(space).map_or(space, |f| f.path.as_str());
        match path.strip_prefix('~') {
            Some(rest) => orbiterm_base::paths::home().join(rest.trim_start_matches(orbiterm_base::folders::is_sep)),
            None => path.into(),
        }
    }

    /// The card whose terminal is in front.
    pub(crate) fn viewed(&self, cx: &App) -> Option<String> {
        let front = self.front_tab(cx)?.terminal?;
        let hub = self.hub.read(cx);
        Some(hub.sessions().iter().find(|s| s.live && s.tab.as_deref() == Some(front.as_str())).map_or(front, |s| s.id.clone()))
    }

    pub(crate) fn tabs(&self, cx: &App) -> Vec<Tab> {
        host::host(cx).map(|h| h.tabs(cx)).unwrap_or_default()
    }

    pub(crate) fn front_tab(&self, cx: &App) -> Option<Tab> {
        self.tabs(cx).into_iter().find(|t| t.front)
    }

    /// What the engine says now: new work brings a settled card back, and the card in view is seen.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let cards = self.cards(cx);
        let mut changed = self.kept.follow(&cards, now_ms());
        if let Some(c) = self.viewed(cx).and_then(|id| cards.iter().find(|c| c.id == id)) {
            changed |= self.kept.look(&c.id, c.since, now_ms());
        }
        if changed {
            self.kept.keep();
        }
    }

    /// Does something to the cards and says it, with a way back.
    pub(crate) fn put(&mut self, said: String, cx: &mut Context<Self>, act: impl FnOnce(&mut Kept)) {
        let before = self.kept.clone();
        act(&mut self.kept);
        self.kept.keep();
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            let _ = this.update(cx, |this, cx| {
                this.note = None;
                cx.notify();
            });
        });
        self.note = Some((said, before, gone));
        cx.notify();
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some((_, before, _)) = self.note.take() {
            self.kept = before;
            self.kept.keep();
            cx.notify();
        }
    }

    /// Settles a card: out of the way until it has news. The one in view gives way to Home.
    pub(crate) fn settle(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (id, now) = (id.to_owned(), now_ms());
        if self.viewed(cx).as_deref() == Some(id.as_str()) {
            host::ask(Ask::Place("home"), window, cx);
        }
        self.put(t("t3.settled"), cx, move |k| k.settle(&id, now));
    }

    pub(crate) fn snooze(&mut self, id: &str, until: f64, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_owned();
        if self.viewed(cx).as_deref() == Some(id.as_str()) {
            host::ask(Ask::Place("home"), window, cx);
        }
        self.put(t("t3.snoozed"), cx, move |k| k.snooze(&id, until));
    }

    /// Opens what a card stands for: its terminal comes to the front, a saved chat starts again.
    pub(crate) fn open(&mut self, card: &Card, window: &mut Window, cx: &mut Context<Self>) {
        self.map = false;
        if self.kept.look(&card.id, card.since, now_ms()) {
            self.kept.keep();
        }
        let ask = if card.kind == Kind::Shell { Ask::ShowTerminal(card.id.clone()) } else { Ask::OpenChat(card.id.clone()) };
        host::ask(ask, window, cx);
        cx.notify();
    }

    /// The next card of the list from the one in view, or the one before; from Home the first one.
    pub(crate) fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let shelves = self.shelves(cx);
        let round = shelves.round();
        if round.is_empty() {
            return;
        }
        let viewed = self.viewed(cx);
        let at = round.iter().position(|c| Some(&c.id) == viewed.as_ref());
        let next = at.map_or(0, |at| (at as isize + by).rem_euclid(round.len() as isize) as usize);
        let card = round[next].clone();
        self.open(&card, window, cx);
    }

    pub(crate) fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.map = false;
        host::ask(Ask::Place("home"), window, cx);
        cx.notify();
    }

    /// The clocks of the ones at work go on while they are drawn.
    fn keep_time(&mut self, working: bool, cx: &mut Context<Self>) {
        self.tick = working.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
    }

    fn side_width(&self, window: &Window, cx: &App) -> Pixels {
        let wide = window.viewport_size().width;
        let kept = self.layout.read(cx).shares().0.map(|share| wide * share as f32);
        kept.unwrap_or(u(256.0)).clamp(u(208.0), u(480.0)).min(wide * 0.6)
    }
}

impl Render for T3 {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shelves = self.shelves(cx);
        let viewed = self.viewed(cx);
        self.keep_time(!shelves.work.is_empty() && self.side, cx);
        let wide = self.side_width(window, cx);
        let side = self.side.then(|| {
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w(wide)
                .h_full()
                .bg(ink("chrome"))
                .border_r_1()
                .border_color(ink("border"))
                .child(self.brand(window, cx))
                .child(if self.lists { self.lists_view(&shelves, viewed.as_deref(), cx).into_any_element() } else { self.inbox(&shelves, viewed.as_deref(), window, cx).into_any_element() })
                .child(self.ours(cx))
                .child(self.footer(cx))
                .child(
                    div()
                        .id("t3-side-line")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(u(-3.0))
                        .w(u(6.0))
                        .cursor_col_resize()
                        .on_drag(SideLine, |_, _, _, cx| cx.new(|_| SideLine))
                        .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                            if ev.click_count() == 2 {
                                let screen = window.viewport_size();
                                this.layout.update(cx, |l, cx| l.set_chats_width(None, screen, cx));
                            }
                        })),
                )
        });
        div()
            .id("t3")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(ink("canvas"))
            .text_color(ink("foreground"))
            .font_family(look::font())
            .text_size(u(14.0))
            .line_height(u(20.0))
            // Escape closes what is open before a terminal below gets the key.
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.pop.is_some() && ev.keystroke.key == "escape" {
                    this.close_pop(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<SideLine>, window, cx| {
                let screen = window.viewport_size();
                let w = ev.event.position.x.clamp(u(208.0), u(480.0));
                this.layout.update(cx, |l, cx| l.set_chats_width(Some(w), screen, cx));
            }))
            .children(side)
            .child(self.work(window, cx))
            .children(self.pop_layer(window, cx))
    }
}

/// What a note says of several cards at once ("Settled 3").
pub(crate) fn counted(key: &str, n: usize) -> String {
    tp(key, &[("count", &n.to_string())])
}

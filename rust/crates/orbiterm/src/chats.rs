//! The chats panel: the live sessions' cards on top, the saved chats by folder below.

use crate::home::panels::waiting_text;
use crate::hub::{Hub, HubEvent, keep_pref_set, pref_set};
use crate::ui::{self, c, ca, em, fmt, icon, icons, menu, one_line};
use crate::ui::scope::cpx;
use crate::worktrees;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEditorStyle, InputEvent, InputState, MoveDown};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_engine::view::SessionView;
use orbiterm_model::chats_view::{self as view, Empty, FolderSection, ListView, PageState, RowItem, TermItem};
use orbiterm_model::sidebar::{RowView, SidebarModel, TermView};
use orbiterm_model::streamer;
use orbiterm_model::trash::{self, Roots};
use orbiterm_ui::{modes, party};
use orbiterm_ui_git as git;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod archiving;
mod cards;
mod controls;
mod moves;
mod renaming;
mod saved;
pub use cards::bars;

/// What a click in the list asks of the window.
pub enum ChatsEvent {
    /// Show this chat: where it runs, or in a new terminal.
    Open { id: String, fork: bool },
    ShowTerminal(String),
    EndTerminal(String),
    NewTerminal(String),
    /// Pick a folder; a terminal opens in it.
    OpenFolder,
    EndSession(String),
    Delete(Vec<String>),
}

/// What the arrow keys stop at, top to bottom.
#[derive(Clone, PartialEq)]
enum Stop {
    Card(String),
    Fold,
    Folder(String),
    Term(String),
    Row(String),
    More(String),
    /// "Archived (n)" under the list, and "Undo" at the panel's foot.
    Archived,
    Undo,
}

/// Two chats that write one file: each one's own list of the files and the others, by its session.
type Clashes = HashMap<String, Vec<String>>;

pub struct ChatsView {
    hub: Entity<Hub>,
    page: PageState,
    list: ListView,
    search: Entity<InputState>,
    rename: Option<renaming::Renaming>,
    /// Live cards folded to one line.
    collapsed: HashSet<String>,
    saved_shown: bool,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// Where the arrow keys are.
    at: Option<Stop>,
    /// Whether the list has the keyboard, as last drawn.
    keyboard: bool,
    /// Where the stop was drawn, and whether it still has to be scrolled into sight.
    place: Rc<Cell<Option<Bounds<Pixels>>>>,
    reach: Rc<Cell<bool>>,
    /// A new favourite the list still has to scroll to, and since when.
    reveal: Rc<RefCell<Option<(String, Instant)>>>,
    /// The shared envs' row, once their panel runs.
    envs: Option<Subscription>,
    /// What Source Control found: the changes chip on the cards.
    scm: Entity<git::Last>,
    /// The row, the strip or the bar the pointer is over, by its id.
    over: Option<SharedString>,
    /// When each live card came.
    came: HashMap<String, Instant>,
    /// The live cards whose sessions were told to end.
    ending: HashSet<String>,
    /// What moves right now, and how many such moves there were: each is an animation of its own.
    moving: Option<moves::Moving>,
    /// What is done once it is there.
    after: Option<Box<dyn FnOnce(&mut Self, &mut Context<Self>)>>,
    turn: usize,
    /// "Archived · Undo" is there, until this is over.
    undo: Option<Task<()>>,
    /// Where the arrow keys were when it came, and where the strip was drawn.
    undo_from: Option<Stop>,
    undo_place: Rc<Cell<Bounds<Pixels>>>,
    window: AnyWindowHandle,
    /// How often the fold bar has dropped in.
    dropped: usize,
    /// The list's text size, for lights that are measured in it.
    fs: Pixels,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ChatsEvent> for ChatsView {}

impl ChatsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("chats.search.placeholder")));
        let scm = git::last(cx);
        let settings = orbiterm_ui_settings::bus(cx);
        let subs = vec![
            cx.observe(&scm, |_, _, cx| cx.notify()),
            cx.subscribe(&hub, |this, _, event: &HubEvent, cx| {
                if !matches!(event, HubEvent::Events) {
                    this.rebuild(cx);
                }
            }),
            // The ages and state words are texts: a new language redraws them.
            cx.subscribe(&settings, |this, _, what: &orbiterm_ui_settings::Changed, cx| {
                if matches!(what, orbiterm_ui_settings::Changed::Language) {
                    this.rebuild(cx);
                }
            }),
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.page.query = input.read(cx).value().to_string();
                    this.rebuild(cx);
                }
            }),
        ];
        // The cards' clocks, and the ages.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let gone = this.update_in(cx, |this: &mut Self, window, cx| {
                    if !window.is_covered() && this.hub.read(cx).sessions().iter().any(|s| s.live) {
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
        let page = PageState { mac: cfg!(target_os = "macos"), ..Default::default() };
        let mut this = ChatsView {
            list: view::build(&hub.read(cx).list, &page, now_ms()),
            hub,
            page,
            search,
            rename: None,
            collapsed: pref_set("cardsCollapsed"),
            saved_shown: !prefs::bool("sidebarHidden", false),
            menu: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            at: None,
            keyboard: false,
            place: Rc::default(),
            reach: Rc::default(),
            reveal: Rc::default(),
            envs: None,
            scm,
            over: None,
            came: HashMap::new(),
            ending: HashSet::new(),
            moving: None,
            after: None,
            turn: 0,
            undo: None,
            undo_from: None,
            undo_place: Rc::default(),
            window: window.window_handle(),
            dropped: 0,
            fs: px(13.0),
            _subs: subs,
        };
        this.rebuild(cx);
        this
    }

    /// The env panel started: its row shows under the live cards.
    pub fn follow_envs(&mut self, cx: &mut Context<Self>) {
        let side = orbiterm_ui_env::side_feed(cx);
        self.envs = Some(cx.observe(&side, |_, _, cx| cx.notify()));
        cx.notify();
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        self.page.card_ids = hub.chats.briefs.values().filter(|b| b.live).flat_map(|b| [Some(b.id.clone()), b.conv_id.clone()]).flatten().collect();
        self.page.folded = hub.list.folded.iter().cloned().collect();
        self.page.active_id = hub.list.active.clone();
        self.page.active_alt = hub.list.active_alt.clone();
        self.page.picked_chats = hub.chats.selected_chats.clone();
        self.page.picked_folders = hub.chats.selected_folders.clone();
        self.page.renaming = self.rename.as_ref().filter(|r| !r.card).map(|r| r.id.clone());
        self.list = view::build(&hub.list, &self.page, now_ms());
        self.settle(cx);
        cx.notify();
    }

    /// ⌘B: the saved chats fold away, the cards stay.
    pub fn toggle_saved(&mut self, cx: &mut Context<Self>) {
        self.fold_saved(self.saved_shown, cx);
    }

    /// Folds or opens one folder, by its key.
    pub fn fold_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(cwd) = self.list.folders.iter().find(|f| f.key == key).map(|f| f.cwd.clone()).filter(|_| self.saved_shown) {
            self.turn_folder(key, &cwd, cx);
        }
    }

    pub fn fold_saved(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.saved_shown = !folded;
        if folded {
            self.dropped += 1;
            // The search folds away with the list: its words must not go on hiding live cards.
            self.clear_search(cx);
        }
        self.settle(cx);
        prefs::set("sidebarHidden", folded);
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if !self.page.query.is_empty() {
            let search = self.search.clone();
            // The field may be what asks.
            cx.defer(move |cx| {
                if let Some(w) = crate::window::main_window(cx) {
                    let _ = w.update(cx, |_, window, cx| search.update(cx, |s, cx| s.set_value("", window, cx)));
                }
            });
            self.page.query.clear();
            self.rebuild(cx);
        }
    }

    /// The cursor in the search; the list opens for it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.saved_shown {
            self.fold_saved(false, cx);
        }
        self.search.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.scroll.set_offset(point(cpx(0.0), cpx(0.0)));
        cx.emit(ChatsEvent::OpenFolder);
    }

    /// Whether a live card is among what the search looks for.
    fn wanted(&self, s: &SessionView) -> bool {
        let words = self.page.query.trim().to_lowercase();
        words.is_empty() || [&s.name, &s.title, &s.last_prompt, &s.cwd, &s.branch, &s.model, &s.kind, &s.tool].iter().any(|text| text.to_lowercase().contains(&words))
    }

    fn cards(&self, cx: &App) -> Vec<SessionView> {
        let hidden = modes::names_on();
        let shown = |s: &SessionView| if hidden && !party::is_show(&s.id) { modes::made_up_session(s) } else { s.clone() };
        self.hub.read(cx).sessions().iter().map(shown).filter(|s| self.wanted(s)).collect()
    }

    // ---------- the keyboard ----------

    fn stops(&self, cx: &App) -> Vec<Stop> {
        let mut all: Vec<Stop> = self.cards(cx).into_iter().map(|s| Stop::Card(s.id)).collect();
        if !self.list.fold_hidden {
            all.push(Stop::Fold);
        }
        if self.saved_shown {
            let row = |r: &RowItem| Stop::Row(r.row.id.clone());
            all.extend(self.list.favorites.iter().map(row));
            for f in &self.list.folders {
                all.push(Stop::Folder(f.key.clone()));
                all.extend(f.terms.iter().map(|t| Stop::Term(t.term.id.clone())));
                all.extend(f.items.iter().map(row));
                all.extend((f.more > 0).then(|| Stop::More(f.key.clone())));
            }
        }
        all.extend(self.shows_archived().then_some(Stop::Archived));
        all.extend(self.undo.is_some().then_some(Stop::Undo));
        all
    }

    /// To the next or the one before; the first when the keys weren't in the list.
    fn walk(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.stops(cx);
        if stops.is_empty() {
            return;
        }
        let to = match self.at.as_ref().and_then(|at| stops.iter().position(|s| s == at)) {
            Some(i) => i.saturating_add_signed(step).min(stops.len() - 1),
            // Archived from under the keys: "Undo", the last stop, is next.
            None if self.at.is_some() && self.undo.is_some() => stops.len() - 1,
            None => 0,
        };
        self.at = Some(stops[to].clone());
        self.reach.set(true);
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = ev.keystroke.modifiers;
        if !self.focus.is_focused(window) || keys.platform || keys.control || keys.alt {
            return;
        }
        match ev.keystroke.key.as_str() {
            "down" => self.walk(1, window, cx),
            "up" => self.walk(-1, window, cx),
            "enter" => self.go(window, cx),
            "space" => self.menu_here(window, cx),
            "escape" if !self.page.query.is_empty() => self.clear_search(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Enter on the stop does what a click does.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not on what has gone from the list since.
        match self.at.clone().filter(|at| self.stops(cx).contains(at)) {
            Some(Stop::Card(id)) => cx.emit(ChatsEvent::Open { id, fork: false }),
            Some(Stop::Row(id)) if self.list.picked > 0 => self.edit(cx, |m| m.pick(&id)),
            Some(Stop::Row(id)) => cx.emit(ChatsEvent::Open { id, fork: false }),
            Some(Stop::Term(id)) => cx.emit(ChatsEvent::ShowTerminal(id)),
            Some(Stop::Folder(key)) => self.fold_folder(&key, cx),
            Some(Stop::More(key)) => {
                self.page.expanded.insert(key);
                self.rebuild(cx);
            }
            Some(Stop::Fold) => self.toggle_saved(cx),
            Some(Stop::Archived) => orbiterm_ui_settings::open_archive(window, cx),
            Some(Stop::Undo) => self.undo_archive(cx),
            None => {}
        }
    }

    /// Space opens the stop's menu under it.
    fn menu_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.place.get() else { return };
        let at = point(place.center().x, place.bottom());
        let all = || self.list.favorites.iter().chain(self.list.folders.iter().flat_map(|f| &f.items));
        match self.at.clone() {
            Some(Stop::Card(id)) => {
                if let Some(row) = self.row_of(&id, cx) {
                    self.row_menu(row, true, at, window, cx);
                }
            }
            Some(Stop::Row(id)) => {
                if let Some(row) = all().find(|r| r.row.id == id).map(|r| r.row.clone()) {
                    self.row_menu(row, false, at, window, cx);
                }
            }
            Some(Stop::Term(id)) => {
                if let Some(term) = self.list.folders.iter().flat_map(|f| &f.terms).find(|t| t.term.id == id).map(|t| t.term.clone()) {
                    self.term_menu(term, at, window, cx);
                }
            }
            Some(Stop::Folder(key)) => {
                if let Some((cwd, pinned)) = self.list.folders.iter().find(|f| f.key == key).map(|f| (f.cwd.clone(), f.pinned)) {
                    self.folder_menu(key, cwd, pinned, at, window, cx);
                }
            }
            Some(Stop::Fold | Stop::More(_) | Stop::Archived | Stop::Undo) | None => {}
        }
    }

    /// The ring around where the keys are; it brings itself into sight after a step.
    /// `outline: 2px`, `off` px outside of what has corners of `corner` (inside its border, if it has one: that counts too).
    fn ring(&self, stop: &Stop, corner: Pixels, off: f32) -> Option<AnyElement> {
        if !self.keyboard || self.at.as_ref() != Some(stop) {
            return None;
        }
        let (place, reach, scroll) = (self.place.clone(), self.reach.clone(), self.scroll.clone());
        // "Undo" lies over the rows; the folded list's bar stands on it.
        let on_top = *stop == Stop::Undo || (*stop == Stop::Fold && !self.saved_shown);
        let covered = if self.undo.is_some() && !on_top { self.fs * (controls::FOOT + archiving::UNDO) } else { px(0.0) };
        let seen = canvas(
            move |own, window, cx| {
                place.set(Some(own));
                if !reach.replace(false) {
                    return;
                }
                let (view, mut offset) = (scroll.bounds(), scroll.offset());
                let bottom = view.bottom() - covered;
                if own.top() < view.top() {
                    offset.y += view.top() - own.top() + cpx(6.0);
                } else if own.bottom() > bottom {
                    offset.y -= own.bottom() - bottom + cpx(6.0);
                } else {
                    return;
                }
                scroll.set_offset(offset);
                window.defer(cx, |window, _| window.refresh());
            },
            |_, _, _, _| {},
        );
        let out = px(off + 2.0);
        let round = if corner > px(0.0) { corner + out } else { corner };
        Some(div().absolute().inset(-out).border_2().border_color(c("accent-soft")).rounded(round).child(seen.size_full()).into_any_element())
    }

    /// The chat of a live card in the list: it has one once it is saved.
    fn row_of(&self, session: &str, cx: &App) -> Option<RowView> {
        self.hub.read(cx).list.rows.iter().find(|r| r.id == session || r.sid.as_deref() == Some(session)).cloned()
    }

    /// The files two chats wrote in the last 20 minutes, for their cards.
    fn clashes(&self, cx: &App) -> Clashes {
        let hub = self.hub.read(cx);
        let mut all = Clashes::new();
        let name = |id: &String| {
            let name = hub.session_name(id);
            if modes::names_on() { modes::name(&name) } else { name }
        };
        for f in hub.state.iter().flat_map(|s| &s.files).filter(|f| f.collision) {
            for id in &f.clash {
                let others: Vec<String> = f.clash.iter().filter(|o| *o != id).map(name).collect();
                let file = if modes::names_on() { streamer::fake("file", &f.short) } else { f.short.clone() };
                all.entry(id.clone()).or_default().push(tp("app.card.also", &[("file", &file), ("others", &others.join(", "))]));
            }
        }
        all
    }

    /// What the menus of a chat, a terminal and a folder share.
    fn folder_action(&mut self, action: &str, cwd: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            "new" => cx.emit(ChatsEvent::NewTerminal(cwd.to_owned())),
            "reveal" => cx.reveal_path(std::path::Path::new(cwd)),
            "worktree" => {
                let cwd = cwd.to_owned();
                window.defer(cx, move |window, cx| worktrees::new_worktree(&cwd, None, window, cx));
            }
            _ => {
                let top = self.hub.read(cx).list.folders.get(key).and_then(|f| f.wt.as_ref()).map(|wt| wt.top.clone());
                if let (Some(kind), Some(top)) = (action.strip_prefix("wt:").map(str::to_owned), top) {
                    window.defer(cx, move |window, cx| git::ship_action(&kind, &top, window, cx));
                }
            }
        }
    }

    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut orbiterm_model::sidebar::SidebarModel)) {
        self.hub.update(cx, |hub, cx| hub.edit(cx, f));
        self.rebuild(cx);
    }

    fn item(&self, id: &str, cx: &App) -> Option<orbiterm_engine::view::ChatItem> {
        self.hub.read(cx).chats.everything().into_iter().find(|i| i.id == id)
    }

    fn show_menu(&mut self, items: Vec<view::MenuItem>, at: Point<Pixels>, act: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let act = std::rc::Rc::new(act);
        let this = cx.weak_entity();
        let items = items
            .into_iter()
            .map(|i| {
                if i.separator {
                    return menu::Item::Separator;
                }
                let (this, act, id) = (this.clone(), act.clone(), i.id.clone());
                let run = move |window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |v, cx| act(v, &id, window, cx));
                };
                if !i.enabled {
                    menu::Item::off(i.title.into())
                } else {
                    menu::Item::new(i.title, run)
                }
            })
            .collect();
        let menu = menu::Menu::system(items, at, window, cx);
        let gone = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    fn row_menu(&mut self, row: RowView, card: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let selected = hub.chats.selected_chats.contains(&row.id);
        let many = (selected && hub.chats.selected_chats.len() > 1).then_some(hub.chats.selected_chats.len());
        let items = view::chat_menu(&row, many, selected, card, &hub.list, self.page.mac);
        self.show_menu(items, at, move |this, id, window, cx| this.row_action(&row, card, id, window, cx), window, cx);
    }

    fn row_action(&mut self, row: &RowView, card: bool, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = row.id.clone();
        match action {
            "rename" => self.start_rename(id, card, row.title.clone(), window, cx),
            "favorite" | "archive" => {
                let Some(item) = self.item(&id, cx) else { return };
                if action == "favorite" {
                    self.edit(cx, |m| m.toggle_favorite(&item));
                    self.arrive(&id, !row.fav, cx);
                } else {
                    self.leave([id], cx, move |this, cx| this.archive(cx, |m| {
                        if !m.is_archived(&item) {
                            m.toggle_archived(&item);
                        }
                    }));
                }
            }
            "select" => self.edit(cx, |m| m.pick(&id)),
            "open" => cx.emit(ChatsEvent::Open { id, fork: false }),
            "fork" => cx.emit(ChatsEvent::Open { id, fork: true }),
            "copyId" => cx.write_to_clipboard(ClipboardItem::new_string(id)),
            "delete" => {
                let picked = &self.hub.read(cx).chats.selected_chats;
                let ids = if picked.contains(&id) { picked.iter().cloned().collect() } else { vec![id] };
                cx.emit(ChatsEvent::Delete(ids));
            }
            _ => self.folder_action(action, &row.cwd, &row.key, window, cx),
        }
    }

    fn term_menu(&mut self, term: TermView, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = view::term_menu(&term, &self.hub.read(cx).list, self.page.mac);
        let act = move |this: &mut Self, id: &str, window: &mut Window, cx: &mut Context<Self>| match id {
            "show" => cx.emit(ChatsEvent::ShowTerminal(term.id.clone())),
            "end" => cx.emit(ChatsEvent::EndTerminal(term.id.clone())),
            _ => this.folder_action(id, &term.cwd, &term.key, window, cx),
        };
        self.show_menu(items, at, act, window, cx);
    }

    fn folder_menu(&mut self, key: String, cwd: String, pinned: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = view::folder_menu(&key, &self.hub.read(cx).list, &self.page, pinned);
        let act = move |this: &mut Self, id: &str, window: &mut Window, cx: &mut Context<Self>| match id {
            "bulkOn" => {
                let keys = this.hub.read(cx).chats.selected_folders.clone();
                this.leave(keys, cx, |this, cx| this.archive(cx, |m| m.set_selected_folders(true)));
            }
            "bulkOff" => this.edit(cx, |m| m.set_selected_folders(false)),
            "fold" => this.turn_folder(&key, &cwd, cx),
            "select" => this.edit(cx, |m| m.select_folder(&cwd)),
            "archive" => {
                let cwd = cwd.clone();
                this.leave([key.clone()], cx, move |this, cx| this.archive(cx, |m| m.set_folder(&cwd, true)));
            }
            "unpin" => this.edit(cx, |m| m.unpin(&cwd)),
            "delete" => {
                let model = &this.hub.read(cx).chats;
                let folders = if model.selected_folders.contains(&key) { model.selected_folders.clone() } else { HashSet::from([key.clone()]) };
                let ids = model.chats_in_folders(&folders);
                cx.emit(ChatsEvent::Delete(ids));
            }
            _ => this.folder_action(id, &cwd, &key, window, cx),
        };
        self.show_menu(items, at, act, window, cx);
    }

    fn toggle_card(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(id) {
            self.collapsed.insert(id.to_owned());
        }
        keep_pref_set("cardsCollapsed", &self.collapsed);
        cx.notify();
    }
}

impl ChatsView {
    /// The panel's tag and the buttons in its header.
    fn title_bar(&self, cx: &Context<Self>) -> (Stateful<Div>, Vec<AnyElement>) {
        let button = |id: &'static str, sign: &str, label: String| {
            div()
                .id(id)
                .group(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(em(2.0))
                .h_full()
                .cursor(ui::shape::pointer())
                .hover(|s| s.bg(ca("accent", 0.14)))
                .aria_label(label.clone())
                .tooltip(ui::tip(label))
                .child(saved::sign(sign, 1.15, c("txt3")).group_hover(id, |s| s.text_color(c("hi"))))
        };
        let find = tp("chats.find.title", &[("key", if cfg!(target_os = "macos") { "\u{2318}F" } else { "Ctrl+F" })]);
        let buttons = vec![
            button("chats-find", icons::FIND, find).on_click(cx.listener(|this, _, window, cx| this.find(window, cx))).into_any_element(),
            button("chats-open", icons::FOLDER_PLUS, t("chats.open.title")).mr(em(0.3)).on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))).into_any_element(),
        ];
        let tag = ui::shape::tag_filled(t("chats.tag"), Some(1))
            .id("chats-tag")
            .cursor(ui::shape::pointer())
            .hover(|s| s.bg(c("accent-soft")))
            .aria_label(self.fold_hint(cx))
            .tooltip(ui::tip(self.fold_hint(cx)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_saved(cx)));
        (tag, buttons)
    }

    /// The saved chats: favourites, folders, or why there are none.
    fn saved(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(cpx(1.0))
            .when(!self.list.favorites.is_empty(), |d| {
                let (label, n) = view::favorites_heading(self.list.favorites.len());
                d.child(self.section(label, Some(n), Some(icons::STAR_FILL), None)).children(self.list.favorites.iter().map(|r| self.row(r, cx)))
            })
            .children(self.list.folders.iter().map(|f| self.folder(f, cx)))
            .map(|d| match &self.list.empty {
                Empty::None => d,
                Empty::NoMatch { text, .. } => d.child(div().py(em(1.4)).px(em(0.6)).text_center().text_color(c("txt3")).child(text.clone())),
                Empty::Blank => d.child(self.blank(cx)),
            })
    }
}

impl Render for ChatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::companion::unmark("side:");
        self.fs = ui::scope::em_size(window.viewport_size().width);
        self.keyboard = self.focus.is_focused(window) && self.menu.is_none();
        let writes = self.search.read(cx).focus_handle(cx).is_focused(window);
        // The field paints itself with the page's own colours otherwise, not the theme's.
        self.search.update(cx, |s, _| s.set_editor_style(InputEditorStyle { foreground: c("txt"), muted_foreground: c("dim"), background: black().opacity(0.004), border: black().opacity(0.004), ..InputEditorStyle::default() }));
        let all = self.hub.read(cx).sessions();
        let (live, any) = (all.iter().filter(|s| s.live).count(), !all.is_empty());
        let need = all.iter().filter(|s| s.status == "waiting").count();
        let clash = self.clashes(cx);
        let sessions = self.cards(cx);
        self.note_cards(&sessions, cx);
        let cards: Vec<_> = sessions.iter().map(|s| self.card(s, clash.get(&s.id), cx)).collect();
        let nothing_found = cards.is_empty() && !self.page.query.trim().is_empty();
        let meta = tp("chats.meta", &[("live", &live.to_string()), ("saved", &self.list.saved.to_string())]);
        let envs = self.envs.is_some().then(|| orbiterm_ui_env::side_row(cx)).flatten();
        let body = div()
            .id("chats-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::NONE)
            .track_scroll(&self.scroll)
            .px(cpx(7.0))
            .pt(em(0.6))
            .pb(em(controls::FOOT))
            .when(self.saved_shown, |d| d.child(self.search_field(writes, cx)))
            .when(self.list.picked > 0, |d| d.child(self.bulk_bar(cx)))
            .when(!nothing_found, |d| {
                let need = (need > 0).then(|| tp("chats.live.need", &[("n", &need.to_string())]));
                d.child(self.section(t(if any { "chats.live.h" } else { "chats.live.none" }), any.then_some(live), None, need))
            })
            .child(div().flex().flex_col().gap(cpx(7.0)).children(cards))
            .children(envs)
            .when(!self.list.fold_hidden, |d| d.child(self.fold_bar(cx)))
            .children(self.saved_shown.then(|| self.saved(cx)))
            .children(self.shows_archived().then(|| self.archived_row(cx)))
            .children(self.undo.is_some().then(|| self.undo_strip(cx)));
        let (tag, buttons) = self.title_bar(cx);
        ui::panel_with(tag, meta, buttons)
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            // The ring is the keyboard's: a click takes it away.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                if this.at.take().is_some() {
                    cx.notify();
                }
            }))
            .child(body)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

/// Deleted chats go for good after 30 days. Looked at a minute after the start and every six hours.
pub fn empty_trash(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(60)).await;
        loop {
            let roots = Roots::for_user();
            let hub = cx.update(|cx| Hub::global(cx));
            if let Some(old) = cx.update(|cx| hub.read(cx).chats.trash_over()) {
                let own = roots.clone();
                let due = cx.background_spawn(async move { trash::due(&old, now_ms(), &own) }).await;
                let mut chats = Vec::new();
                cx.update(|cx| hub.update(cx, |h, cx| h.edit(cx, |m| {
                    let ids = m.apply_due(&due);
                    chats = m.begin_erase(&ids);
                })));
                if !chats.is_empty() {
                    let gone = chats.clone();
                    let failed = cx.background_spawn(async move { SidebarModel::erase_files(&gone, &roots) }).await;
                    cx.update(|cx| hub.update(cx, |h, cx| h.erased(&chats, &failed, cx)));
                }
            }
            cx.background_executor().timer(Duration::from_secs(6 * 60 * 60)).await;
        }
    })
    .detach();
}

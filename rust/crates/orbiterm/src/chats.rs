//! The chats panel: the live sessions' cards on top, the saved chats by folder below.

use crate::home::panels::waiting_text;
use crate::hub::{Hub, HubEvent, keep_pref_set, pref_set};
use crate::ui::{self, c, ca, em, fmt, icon, icons, kbd, menu, one_line};
use crate::worktrees;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEvent, InputState, MoveDown};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_engine::view::SessionView;
use orbiterm_model::chats_view::{self as view, Empty, FolderSection, ListView, PageState, RowItem, TermItem};
use orbiterm_model::sidebar::{RowView, SidebarModel, TermView};
use orbiterm_model::streamer;
use orbiterm_model::trash::{self, Roots};
use orbiterm_ui::{modes, party};
use orbiterm_ui_git as git;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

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
}

/// Two chats that write one file: each one's own list of the files and the others, by its session.
type Clashes = HashMap<String, Vec<String>>;

pub struct ChatsView {
    hub: Entity<Hub>,
    page: PageState,
    list: ListView,
    search: Entity<InputState>,
    /// The language its hint is in.
    hinted: &'static str,
    /// A chat being renamed: its id and its field.
    rename: Option<(String, Entity<InputState>, Subscription)>,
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
    /// The shared envs' row, once their panel runs.
    envs: Option<Subscription>,
    /// What Source Control found: the changes chip on the cards.
    scm: Entity<git::Last>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ChatsEvent> for ChatsView {}

impl ChatsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("chats.search.placeholder")));
        let scm = git::last(cx);
        let subs = vec![
            cx.observe(&scm, |_, _, cx| cx.notify()),
            cx.subscribe(&hub, |this, _, event: &HubEvent, cx| {
                if !matches!(event, HubEvent::Events) {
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
                    if window.is_window_active() && this.hub.read(cx).sessions().iter().any(|s| s.live) {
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
            hinted: orbiterm_base::i18n::lang(),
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
            envs: None,
            scm,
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
        self.page.renaming = self.rename.as_ref().map(|(id, _, _)| id.clone());
        self.list = view::build(&hub.list, &self.page, now_ms());
        cx.notify();
    }

    /// ⌘B: the saved chats fold away, the cards stay.
    pub fn toggle_saved(&mut self, cx: &mut Context<Self>) {
        self.fold_saved(self.saved_shown, cx);
    }

    /// Folds or opens one folder, by its key.
    pub fn fold_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(cwd) = self.list.folders.iter().find(|f| f.key == key).map(|f| f.cwd.clone()).filter(|_| self.saved_shown) {
            self.edit(cx, |m| m.toggle_fold(&cwd));
        }
    }

    pub fn fold_saved(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.saved_shown = !folded;
        if folded {
            // The search folds away with the list: its words must not go on hiding live cards.
            self.clear_search(cx);
        }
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
        self.scroll.set_offset(point(px(0.0), px(0.0)));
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
            "enter" => self.go(cx),
            "space" => self.menu_here(window, cx),
            "escape" if !self.page.query.is_empty() => self.clear_search(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Enter on the stop does what a click does.
    fn go(&mut self, cx: &mut Context<Self>) {
        match self.at.clone() {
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
            Some(Stop::Fold | Stop::More(_)) | None => {}
        }
    }

    /// The ring around where the keys are; it brings itself into sight after a step.
    fn ring(&self, stop: &Stop) -> Option<AnyElement> {
        if !self.keyboard || self.at.as_ref() != Some(stop) {
            return None;
        }
        let (place, reach, scroll) = (self.place.clone(), self.reach.clone(), self.scroll.clone());
        let seen = canvas(
            move |own, window, cx| {
                place.set(Some(own));
                if !reach.replace(false) {
                    return;
                }
                let (view, mut offset) = (scroll.bounds(), scroll.offset());
                if own.top() < view.top() {
                    offset.y += view.top() - own.top() + px(6.0);
                } else if own.bottom() > view.bottom() {
                    offset.y -= own.bottom() - view.bottom() + px(6.0);
                } else {
                    return;
                }
                scroll.set_offset(offset);
                window.defer(cx, |window, _| window.refresh());
            },
            |_, _, _, _| {},
        );
        Some(div().absolute().inset_0().border_2().border_color(c("accent-soft")).rounded(em(0.35)).child(seen.size_full()).into_any_element())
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

    fn start_rename(&mut self, id: String, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title.clone()));
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        // Enter keeps the name; Esc or a click elsewhere leaves it.
        let watch = cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                && let Some((id, _, _)) = this.rename.take()
            {
                let name = input.read(cx).value().trim().to_owned();
                if matches!(event, InputEvent::PressEnter { .. }) && name != title {
                    this.hub.update(cx, |hub, cx| hub.rename(&id, &name, cx));
                }
                this.rebuild(cx);
            }
        });
        self.rename = Some((id, input, watch));
        self.rebuild(cx);
    }

    /// The field of the chat being renamed, in its row or its card.
    fn rename_field(&self, id: &str, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (_, input, _) = self.rename.as_ref().filter(|r| r.0 == id)?;
        Some(
            div()
                .id("rename")
                .aria_label(t("chats.rename.aria"))
                .w_full()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.rename = None;
                        this.rebuild(cx);
                    }
                }))
                .child(ui::field(Input::new(input))),
        )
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
                    menu::Item::Off(i.title.into())
                } else if i.id == "delete" || i.id == "end" {
                    menu::Item::danger(i.title, run)
                } else {
                    menu::Item::new(i.title, run)
                }
            })
            .collect();
        let menu = menu::Menu::open(items, at, window, cx);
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
        self.show_menu(items, at, move |this, id, window, cx| this.row_action(&row, id, window, cx), window, cx);
    }

    fn row_action(&mut self, row: &RowView, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = row.id.clone();
        match action {
            "rename" => self.start_rename(id, row.title.clone(), window, cx),
            "favorite" | "archive" => {
                if let Some(item) = self.item(&id, cx) {
                    let star = action == "favorite";
                    self.edit(cx, |m| if star { m.toggle_favorite(&item) } else { m.toggle_archived(&item) });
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
            "bulkOn" => this.edit(cx, |m| m.set_selected_folders(true)),
            "bulkOff" => this.edit(cx, |m| m.set_selected_folders(false)),
            "fold" => this.edit(cx, |m| m.toggle_fold(&cwd)),
            "select" => this.edit(cx, |m| m.select_folder(&cwd)),
            "archive" => this.edit(cx, |m| m.set_folder(&cwd, true)),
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

    // ---------- the live cards ----------

    fn card(&self, s: &SessionView, clash: Option<&Vec<String>>, cx: &Context<Self>) -> Stateful<Div> {
        let hub = self.hub.read(cx);
        let folded = self.collapsed.contains(&s.id);
        let stripe = match s.status.as_str() {
            "busy" => c("accent"),
            "idle" => c("cyan"),
            "waiting" => c("warn"),
            _ => c("dim2"),
        };
        let waiting = s.status == "waiting";
        let front = hub.list.active.as_ref().is_some_and(|a| *a == s.id || s.conv_id.as_ref().is_some_and(|c| c.as_ref() == Some(a)));
        let status = t(&format!("app.status.{}", s.status));
        let pill = if s.status == "ended" { status } else { format!("{status} {}", fmt::clock(Hub::since(s))) };
        let kind = [
            (!s.kind.is_empty() && s.kind != "interactive").then(|| s.kind.clone()),
            match s.host.as_deref() {
                Some("app") => Some(t("app.card.inApp")),
                Some("term") => Some(tp("app.card.ext", &[("tty", &s.tty.as_deref().map_or_else(|| t("chats.term.label"), |t| t.replace("/dev/", "")))])),
                _ => None,
            },
        ];
        let kind = kind.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let light = |id: &'static str, color: u32, tip: String| {
            div().id(id).size(px(11.0)).rounded_full().bg(rgb(color)).cursor_pointer().tooltip(ui::tip(tip))
        };
        let (close, fold, open) = (s.id.clone(), s.id.clone(), s.id.clone());
        let row = hub.list.rows.iter().find(|r| r.id == s.id || r.sid.as_ref() == Some(&s.id)).cloned();
        // An ended chat has a row below too: the field is there.
        let below = |id: &str| self.saved_shown && self.list.favorites.iter().chain(self.list.folders.iter().flat_map(|f| &f.items)).any(|r| r.row.id == id);
        let rename = row.as_ref().filter(|r| !below(&r.id)).and_then(|r| self.rename_field(&r.id, cx));
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.0))
                    .child(light("end", 0xff5f57, t(if s.status == "ended" { "app.card.removeTitle" } else { "app.card.endTitle" })).on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(ChatsEvent::EndSession(close.clone()));
                    })))
                    .child(light("fold", 0xfebc2e, t(if folded { "app.card.expand" } else { "app.card.collapse" })).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_card(&fold, cx);
                    }))),
            )
            .child(one_line(s.name.clone()).text_color(c("hi")).font_weight(FontWeight::BOLD))
            .when(row.as_ref().is_some_and(|r| r.fav), |d| d.child(div().id("fav").flex_none().tooltip(ui::tip(t("chats.card.fav.title"))).child(icon(icons::STAR_FILL, 0.85, c("amber")))))
            .when(!kind.is_empty(), |d| {
                d.child(one_line(kind).px(px(4.0)).border_1().border_color(ca("violet", 0.45)).text_color(c("violet")).text_size(em(0.8)))
            })
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .px(px(5.0))
                    .border_1()
                    .text_size(em(0.84))
                    .map(|d| if waiting { d.border_color(c("warn")).bg(c("warn")).text_color(c("ink")) } else { d.border_color(stripe).text_color(if s.status == "ended" { c("dim") } else { stripe }) })
                    .child(pill),
            );
        div()
            .id(SharedString::from(format!("card-{}", s.id)))
            .relative()
            .flex_none()
            .pl(px(10.0))
            .pr(px(8.0))
            .py(px(7.0))
            .border_1()
            .border_color(if waiting { c("warn") } else if front { ca("accent", 0.6) } else { ui::shape::frame() })
            .bg(c("panel"))
            .when(s.status == "ended", |d| d.opacity(0.55))
            .cursor_pointer()
            .hover(|d| d.border_color(c("accent-soft")))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::Open { id: open.clone(), fork: false })))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                if let Some(row) = row.clone() {
                    this.row_menu(row, true, ev.position, window, cx);
                }
            }))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(if ui::shape::current().soft_lines { 2.0 } else { 3.0 })).bg(stripe))
            .child(head)
            .children(rename.map(|d| d.mt(px(4.0))))
            .when(!folded, |d| d.children(self.card_body(s, clash, hub, self.changes_chip(s, cx))))
            .children(self.ring(&Stop::Card(s.id.clone())))
    }

    /// The changes this chat's repo has, as Source Control counts them: the files it wrote (else all of them), their lines; a press
    /// opens that repo there (git.js `gchip`).
    fn changes_chip(&self, s: &SessionView, cx: &Context<Self>) -> Option<AnyElement> {
        let scm = self.scm.read(cx);
        let repo = scm.repos.iter().find(|r| r.sessions.iter().any(|x| x.id == s.id))?;
        if repo.files.is_empty() {
            return None;
        }
        let mine: Vec<_> = repo.files.iter().filter(|f| f.editors.iter().any(|e| *e == s.id)).collect();
        let list: Vec<_> = if mine.is_empty() { repo.files.iter().collect() } else { mine };
        let (add, del) = list.iter().fold((0, 0), |(a, d), f| (a + f.add.unwrap_or(0), d + f.del.unwrap_or(0)));
        let count = list.iter().map(|f| f.path.as_str()).collect::<HashSet<_>>().len();
        let root = repo.root.clone();
        Some(
            div()
                .id(SharedString::from(format!("changes-{}", s.id)))
                .flex()
                .items_center()
                .gap(px(6.0))
                .mt(px(4.0))
                .px(px(7.0))
                .py(px(2.0))
                .border_1()
                .border_color(ca("accent", 0.25))
                .rounded(px(5.0))
                .text_color(c("dim"))
                .text_size(em(0.86))
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|d| d.border_color(c("accent")).text_color(c("txt")))
                .tooltip(ui::tip(tp("git.chip.open", &[("name", &repo.name)])))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    git::open_repo(&root, window, cx);
                })
                .child(icon(icons::SOURCE_CONTROL, 0.9, c("accent")))
                .child(repo.name.clone())
                .child(div().text_color(c("txt")).child(tp("git.chip.files", &[("count", &count.to_string())])))
                .child(div().text_color(c("green")).child(format!("+{add}")))
                .child(div().text_color(c("red")).child(format!("\u{2212}{del}")))
                .into_any_element(),
        )
    }

    fn card_body(&self, s: &SessionView, clash: Option<&Vec<String>>, hub: &Hub, chip: Option<AnyElement>) -> Vec<AnyElement> {
        let small = |text: String| one_line(text).text_color(c("dim")).text_size(em(0.88));
        let title = [&s.title, &s.last_prompt].into_iter().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| "—".into());
        let path = if s.branch.is_empty() { s.cwd.clone() } else { format!("{}  ⎇ {}", s.cwd, s.branch) };
        let full = if s.ctx_max > 0.0 { (s.ctx as f64 / s.ctx_max).min(1.0) } else { 0.0 };
        let context = c(if full < 0.5 { "accent" } else if full < 0.8 { "amber" } else { "red" });
        let ctx = if s.ctx_max > 0.0 { format!("{} / {}", fmt::tokens(s.ctx as f64), fmt::tokens(s.ctx_max)) } else { fmt::tokens(s.ctx as f64) };
        let number = |key: &str, n: String, color: Hsla| {
            div().flex().flex_none().gap(em(0.4)).child(t(key)).child(div().text_color(color).font_weight(FontWeight::SEMIBOLD).child(n))
        };
        let model = [s.model.as_str(), s.effort.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        let memory = s.mem_tree.unwrap_or(0);
        let mut body = vec![
            one_line(title).mt(px(4.0)).text_color(c("title")).into_any_element(),
            small(path).into_any_element(),
        ];
        body.extend(chip);
        body.extend([
            self.action_line(s).into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .mt(px(5.0))
                .text_color(c("dim"))
                .text_size(em(0.88))
                .child(t("app.card.ctx"))
                .child(div().flex_1().h(px(5.0)).bg(white().opacity(0.07)).child(div().h_full().w(relative(full as f32)).bg(context)))
                .child(ctx)
                .into_any_element(),
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(10.0))
                .gap_y(px(1.0))
                .mt(px(4.0))
                .text_color(c("dim"))
                .text_size(em(0.88))
                .child(model)
                .child(number("app.card.tools", s.tools.to_string(), c("txt")))
                .child(number("app.card.web", s.web.to_string(), c("txt")))
                .child(number("app.card.err", s.errors.to_string(), c(if s.errors > 0 { "red" } else { "txt" })))
                .when(memory >= 2 << 30, |d| {
                    let list: Vec<String> = s.mem_top.iter().flatten().map(|(name, bytes)| format!("{name} {}", fmt::bytes(*bytes))).collect();
                    let tip = if list.is_empty() { t("app.mem.title") } else { tp("app.mem.title.top", &[("list", &list.join(" · "))]) };
                    d.child(number("app.card.mem", fmt::bytes(memory), c("amber")).id("mem").tooltip(ui::tip(tip)))
                })
                .when(s.tool.is_empty() || s.tool == "Claude Code", |d| {
                    d.child(div().ml_auto().text_color(c("accent-soft")).font_weight(FontWeight::BOLD).child(fmt::usd(s.cost)))
                })
                .into_any_element(),
            bars(&s.spark, hub.hue(&s.id)).h(px(20.0)).mt(px(5.0)).into_any_element(),
        ]);
        if !s.agents.is_empty() {
            let text = tp("app.card.agents", &[("running", &s.agents_running.to_string()), ("count", &s.agents.len().to_string())]);
            body.push(small(text).text_color(c("violet")).into_any_element());
        }
        if !s.flags.is_empty() || clash.is_some() {
            let same = clash.map(|files| {
                let tip = tp("app.card.sameFile.tip", &[("list", &files.join(" · "))]);
                div().id("same-file").px(px(5.0)).bg(c("red")).text_color(white()).font_weight(FontWeight::BOLD).text_size(em(0.82)).tooltip(ui::tip(tip)).child(t("app.card.sameFile"))
            });
            let flag = |f: &String| div().px(px(5.0)).bg(c("amber")).text_color(c("ink")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(match f.as_str() {
                "loop?" => t("app.flag.loop"),
                "slow tool" => t("app.flag.slow"),
                "ctx 80%+" => t("app.flag.ctx"),
                other => other.to_owned(),
            });
            body.push(div().flex().flex_wrap().gap(px(4.0)).mt(px(4.0)).children(s.flags.iter().map(flag)).children(same).into_any_element());
        }
        body
    }

    /// What it does now, in one line.
    fn action_line(&self, s: &SessionView) -> Div {
        let line = div().flex().gap(em(0.5)).mt(px(4.0)).overflow_hidden().whitespace_nowrap();
        let dim = |text: String| div().flex_none().text_color(c("dim")).child(text);
        let pending = s.pending.first().or_else(|| s.agents.iter().find_map(|a| a.pending.first()));
        match s.status.as_str() {
            "waiting" => {
                let what = s.waiting_for.as_deref().filter(|w| !w.is_empty()).map_or_else(|| t("app.act.waiting"), waiting_text);
                line.child(one_line(format!("⚠ {what}")).text_color(c("red")))
            }
            _ if pending.is_some() => {
                let p = pending.expect("checked");
                // A long name (an MCP tool's) gives way too, but keeps most of the line.
                line.child(one_line(format!("▸ {}", p.n)).flex_shrink_0().max_w(relative(0.8)).text_color(category(&p.c))).child(one_line(p.l.clone())).child(dim(fmt::duration(now_ms() - p.t)))
            }
            "busy" => line.child(div().flex_none().text_color(c("accent")).child(t("app.act.thinking"))).when_some(s.last.as_ref(), |d, last| {
                d.child(one_line(tp("app.act.last", &[("n", &last.n), ("what", &fmt::clip(&last.l, 36))])).text_color(c("dim")))
            }),
            "idle" => line
                .child(div().flex_none().text_color(c("amber")).child(t("app.act.finished")))
                .when(s.turn_ms > 0.0, |d| d.child(dim(tp("app.act.lastTurn", &[("dur", &fmt::duration(s.turn_ms))])))),
            _ => line.child(dim(tp("app.act.ended", &[("ago", &fmt::ago(s.last_ts))]))),
        }
    }

    // ---------- the saved chats ----------

    fn section(&self, label: String, count: Option<usize>, svg_text: Option<&'static str>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .pt(em(0.9))
            .pb(em(0.4))
            .px(em(0.5))
            .text_size(em(0.78))
            .text_color(c("txt3"))
            .when_some(svg_text, |d, s| d.child(icon(s, 0.9, c("amber"))))
            .child(div().flex_none().font_weight(FontWeight::BOLD).child(ui::shape::upper(&label)))
            .when_some(count, |d, n| d.child(div().flex_none().text_color(c("dim")).child(n.to_string())))
            .child(div().flex_1().h(px(1.0)).bg(ui::hair()))
    }

    fn row(&self, r: &RowItem, cx: &Context<Self>) -> AnyElement {
        if let Some(field) = self.rename_field(&r.row.id, cx) {
            return div().px(em(0.5)).h(em(2.4)).flex().items_center().child(field).into_any_element();
        }
        let group = SharedString::from(format!("row-{}", r.row.id));
        let mark = match r.state.as_str() {
            _ if r.selected => icon(icons::TICK, 0.96, c("accent")),
            "busy" => icon(icons::HEX, 0.9, c("accent")),
            "idle" => icon(icons::HEX, 0.9, c("cyan")),
            "waiting" => icon(icons::HEX, 0.9, c("warn")),
            _ => icon(icons::HEX_OUTLINE, 0.9, ca("txt3", 0.7)),
        };
        let (row, clicked, star, archive) = (r.row.clone(), r.row.id.clone(), r.row.clone(), r.row.clone());
        div()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .children(self.ring(&Stop::Row(r.row.id.clone())))
            .flex()
            .items_center()
            .gap(em(0.6))
            .h(em(2.4))
            .pl(em(1.3))
            .pr(em(0.55))
            .rounded(em(0.35))
            .cursor_pointer()
            .aria_label(r.label.clone())
            .tooltip(ui::tip(r.tip.clone()))
            .map(|d| {
                if r.front {
                    d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.30), 0.0), linear_color_stop(ca("accent", 0.09), 1.0)))
                } else if r.selected {
                    d.bg(ca("accent", 0.26))
                } else if r.in_window {
                    d.bg(ca("accent", 0.09))
                } else {
                    d.hover(|s| s.bg(ca("accent", 0.07)))
                }
            })
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let id = clicked.clone();
                let keys = ev.modifiers();
                if keys.shift {
                    let shown = this.list.shown_ids();
                    this.edit(cx, |m| m.pick_among(&id, &shown));
                } else if keys.secondary(cx) || this.list.picked > 0 {
                    this.edit(cx, |m| m.pick(&id));
                } else {
                    cx.emit(ChatsEvent::Open { id, fork: false });
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.row_menu(row.clone(), false, ev.position, window, cx)))
            .child(mark)
            .child(one_line(r.title.clone()).flex_1().text_color(if r.front || r.state != "ended" { c("hi") } else { c("txt") }))
            .when(!r.ai.is_empty(), |d| {
                d.child(div().flex_none().px(em(0.35)).border_1().border_color(ca("accent-soft", 0.4)).text_color(c("accent-soft")).text_size(em(0.78)).child(r.ai.clone()))
            })
            .when_some(r.state_word.clone(), |d, word| {
                let color = c(match r.state.as_str() {
                    "busy" => "accent",
                    "idle" => "cyan",
                    _ => "warn",
                });
                d.child(div().flex_none().px(em(0.4)).border_1().border_color(color).text_color(color).text_size(em(0.8)).child(ui::shape::upper(&word)))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .min_w(em(3.8))
                    .child(div().text_color(c("txt3")).text_size(em(0.88)).group_hover(group.clone(), |s| s.invisible()).child(r.age.clone()))
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top(em(-0.3))
                            .flex()
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .child(
                                ui::icon_button("star", if r.row.fav { icons::STAR_FILL } else { icons::STAR }, t(if r.row.fav { "chats.star.remove" } else { "chats.star.add.title" }))
                                    .size(em(1.8))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.row_action(&star, "favorite", window, cx);
                                    })),
                            )
                            .child(ui::icon_button("archive", icons::ARCHIVE, t("chats.archive.title")).size(em(1.8)).on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.row_action(&archive, "archive", window, cx);
                            }))),
                    ),
            )
            .into_any_element()
    }

    fn term_row(&self, item: &TermItem, cx: &Context<Self>) -> impl IntoElement {
        let (show, term) = (item.term.id.clone(), item.term.clone());
        div()
            .id(SharedString::from(format!("term-row-{}", item.term.id)))
            .relative()
            .children(self.ring(&Stop::Term(item.term.id.clone())))
            .flex()
            .items_center()
            .gap(em(0.6))
            .h(em(2.4))
            .pl(em(1.3))
            .pr(em(0.55))
            .rounded(em(0.35))
            .cursor_pointer()
            .hover(|s| s.bg(ca("accent", 0.07)))
            .when(item.term.shown, |d| d.bg(ca("accent", 0.09)))
            .aria_label(item.label.clone())
            .tooltip(ui::tip(item.term.tip.clone()))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::ShowTerminal(show.clone()))))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.term_menu(term.clone(), ev.position, window, cx)))
            .child(icon(icons::TERMINAL, 1.0, c("cyan")))
            .child(one_line(item.text.clone()).flex_1().text_color(c("txt2")))
    }

    fn folder(&self, f: &FolderSection, cx: &Context<Self>) -> impl IntoElement {
        let group = SharedString::from(format!("fold-{}", f.key));
        let (key, cwd, pinned) = (f.key.clone(), f.cwd.clone(), f.pinned);
        let (fold, archive, new) = (f.cwd.clone(), f.cwd.clone(), f.cwd.clone());
        let strip = div()
            .id(group.clone())
            .group(group.clone())
            .flex()
            .items_center()
            .gap(em(0.5))
            .h(em(2.4))
            .pl(em(0.3))
            .pr(em(0.4))
            .rounded(em(0.35))
            .cursor_pointer()
            .text_color(if f.gone { c("dim") } else { c("accent-soft") })
            .map(|d| if f.selected { d.bg(ca("accent", 0.22)) } else { d.hover(|s| s.bg(ca("accent", 0.07))) })
            .tooltip(ui::tip(f.tip.clone()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let pick = ev.modifiers().secondary(cx) || ev.modifiers().shift;
                this.edit(cx, |m| if pick { m.select_folder(&fold) } else { m.toggle_fold(&fold) });
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                this.folder_menu(key.clone(), cwd.clone(), pinned, ev.position, window, cx)
            }))
            .child(icon(if f.shut { icons::CHEVRON_RIGHT } else { icons::CHEVRON_DOWN }, 0.8, c("txt3")))
            .relative()
            .children(self.ring(&Stop::Folder(f.key.clone())))
            .children(crate::companion::mark(format!("side:{}", f.key)))
            .when(f.worktree.is_some(), |d| d.child(icon(icons::BRANCH, 0.95, c("accent-soft"))))
            .child(one_line(f.name.clone()).font_weight(FontWeight::BOLD))
            .when(f.total > 0, |d| d.child(div().flex_none().text_color(c("txt3")).text_size(em(0.9)).child(f.total.to_string())))
            .when(f.pinned, |d| d.child(div().id("pinned").aria_label(t("chats.pin.aria")).child(icon(icons::PIN, 0.95, ca("accent", 0.8)))))
            .when(f.term_count > 0, |d| {
                d.child(div().flex().flex_none().items_center().gap(em(0.2)).text_color(c("txt3")).text_size(em(0.9)).child(icon(icons::TERMINAL, 0.95, c("txt3"))).child(f.term_count.to_string()))
            })
            .child(div().flex_1())
            .when_some(f.worktree.as_ref().filter(|w| !w.state.text.is_empty()), |d, w| {
                d.child(changes(&w.state.text).flex_none().text_color(c("txt3")).text_size(em(0.9)))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(em(0.15))
                    .opacity(0.45)
                    .group_hover(group.clone(), |s| s.opacity(1.0))
                    .child(ui::icon_button("folder-archive", icons::ARCHIVE, t("chats.folder.archive.title")).size(em(1.9)).invisible().group_hover(group, |s| s.visible()).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.edit(cx, |m| m.set_folder(&archive, true));
                        },
                    )))
                    .when(!f.gone, |d| {
                        d.child(ui::icon_button("folder-new", icons::PLUS, t("chats.folder.new")).size(em(1.9)).on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ChatsEvent::NewTerminal(new.clone()));
                        })))
                    }),
            );
        let more = (f.more > 0).then(|| {
            let key = f.key.clone();
            div()
                .id(SharedString::from(format!("more-{key}")))
                .relative()
                .children(self.ring(&Stop::More(key.clone())))
                .pl(em(2.6))
                .py(em(0.35))
                .text_color(c("txt3"))
                .text_size(em(0.9))
                .cursor_pointer()
                .hover(|s| s.text_color(c("hi")))
                .child(view::more_text(f.more))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page.expanded.insert(key.clone());
                    this.rebuild(cx);
                }))
        });
        let empty = f.empty.then(|| {
            let cwd = f.cwd.clone();
            div()
                .flex()
                .gap(em(0.4))
                .pl(em(1.3))
                .py(em(0.35))
                .text_color(c("dim"))
                .text_size(em(0.95))
                .child(t("chats.empty.text"))
                .child(
                    div()
                        .id(SharedString::from(format!("empty-{cwd}")))
                        .cursor_pointer()
                        .underline()
                        .text_color(c("accent-soft"))
                        .child(t("chats.empty.btn"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::NewTerminal(cwd.clone())))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(strip)
            .children(f.terms.iter().map(|t| self.term_row(t, cx)))
            .children(f.items.iter().map(|r| self.row(r, cx)))
            .children(more)
            .children(empty)
    }

    /// Where the saved chats begin: a label with "Hide ⌘B", or one wide button while they are folded.
    fn fold_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let key = self.hub.read(cx).list.chats_key.clone();
        let shut = !self.saved_shown;
        let label = if shut { tp("chats.fold.show", &[("count", &self.list.saved.to_string())]) } else { t("chats.fold.hideAria") };
        let hint = format!("{}{}", t(if shut { "chats.fold.title.show" } else { "chats.fold.title.hide" }), if key.is_empty() { String::new() } else { format!(" ({key})") });
        let bar = div().id("fold-bar").relative().children(self.ring(&Stop::Fold)).cursor_pointer().aria_label(label).tooltip(ui::tip(hint)).on_click(cx.listener(|this, _, _, cx| this.toggle_saved(cx)));
        if self.saved_shown {
            return bar
                .flex()
                .items_center()
                .gap(em(0.6))
                .pt(em(0.9))
                .pb(em(0.35))
                .pl(em(0.5))
                .child(div().flex_none().text_color(c("txt3")).text_size(em(0.78)).font_weight(FontWeight::BOLD).child(ui::shape::upper(&t("chats.fold.saved"))))
                .child(div().flex_none().text_color(c("dim")).text_size(em(0.78)).child(self.list.saved.to_string()))
                .child(div().flex_1().h(px(1.0)).bg(ui::hair()))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(em(0.4))
                        .h(em(2.1))
                        .px(em(0.5))
                        .border_1()
                        .border_color(ca("accent", 0.5))
                        .rounded(em(0.4))
                        .bg(ca("accent", 0.1))
                        .text_color(c("accent-soft"))
                        .font_weight(FontWeight::BOLD)
                        .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.22)).text_color(c("hi")))
                        .child(icon(icons::CHEVRON_UP, 0.9, c("accent-soft")))
                        .child(t("chats.fold.hide"))
                        .when(!key.is_empty(), |d| d.child(kbd(key))),
                );
        }
        bar.flex()
            .items_center()
            .gap(em(0.75))
            .min_h(em(3.6))
            .mt(em(0.8))
            .px(em(0.65))
            .border_1()
            .border_color(ca("accent", 0.55))
            .rounded(em(0.5))
            .bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.22), 0.0), linear_color_stop(ca("accent", 0.06), 1.0)))
            .hover(|s| s.border_color(c("accent")))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(em(2.2))
                    .rounded_full()
                    .border_1()
                    .border_color(ca("accent", 0.75))
                    .bg(ca("accent", 0.18))
                    .child(icon(icons::CHEVRON_DOWN, 1.0, c("accent-pale"))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(tp("chats.fold.show", &[("count", &self.list.saved.to_string())])).font_weight(FontWeight::BOLD).text_color(c("accent-pale")))
                    .child(one_line(t("chats.fold.sub")).text_color(c("txt3")).text_size(em(0.9))),
            )
            .when(!key.is_empty(), |d| d.child(kbd(key)))
    }

    fn bulk_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, text: String| div().id(id).flex().items_center().h(em(1.9)).px(em(0.7)).rounded(em(0.3)).border_1().cursor_pointer().font_weight(FontWeight::SEMIBOLD).child(text);
        div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .mt(em(0.5))
            .pl(em(0.4))
            .text_color(c("accent-soft"))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.list.picked_text.clone())
            .child(div().flex_1())
            .child(button("bulk-archive", t("chats.bulk.archive")).border_color(c("accent")).bg(c("accent")).text_color(c("ink")).on_click(cx.listener(|this, _, _, cx| {
                this.edit(cx, |m| if m.selected_folders.is_empty() { m.archive_picked() } else { m.set_selected_folders(true) });
            })))
            .child(button("bulk-delete", t("chats.bulk.delete")).border_color(c("red")).text_color(c("red")).on_click(cx.listener(|this, _, _, cx| {
                let model = &this.hub.read(cx).chats;
                let ids = if model.selected_folders.is_empty() { model.selected_chats.iter().cloned().collect() } else { model.chats_in_folders(&model.selected_folders) };
                cx.emit(ChatsEvent::Delete(ids));
            })))
            .child(ui::icon_button("bulk-clear", icons::CLOSE, t("chats.bulk.clear")).size(em(1.9)).on_click(cx.listener(|this, _, _, cx| {
                this.edit(cx, |m| m.clear_picked());
            })))
    }

    fn search_field(&self, cx: &Context<Self>) -> impl IntoElement {
        let typed = !self.page.query.is_empty();
        div()
            // Down goes on into the list; Esc clears the words and leaves.
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.at = None;
                this.walk(1, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.clear_search(cx);
                this.focus.focus(window, cx);
                cx.stop_propagation();
            }))
            .child(ui::field(Input::new(&self.search)).child(if typed {
                ui::icon_button("chats-clear", icons::CLOSE, t("chats.search.clear"))
                    .size(em(1.6))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.clear_search(cx);
                        this.search.update(cx, |s, cx| s.focus(window, cx));
                    }))
                    .into_any_element()
            } else {
                icon(icons::FIND, 1.1, c("txt3")).into_any_element()
            }))
    }

    fn blank(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(em(0.5))
            .pt(em(2.2))
            .px(em(1.0))
            .text_center()
            .child(icon(icons::HEX_OUTLINE, 3.0, c("accent")))
            .child(div().mt(em(0.6)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.35)).child(t("chats.blank.title")))
            .child(div().text_color(c("txt2")).child(t("chats.blank.text")))
            .child(
                div()
                    .id("blank-open")
                    .mt(em(0.6))
                    .px(em(1.1))
                    .py(em(0.55))
                    .border_1()
                    .border_color(ca("accent", 0.45))
                    .rounded(em(0.35))
                    .bg(ca("accent", 0.1))
                    .text_color(c("accent-soft"))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .child(t("chats.blank.btn"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
            )
    }
}

/// A worktree's "+12 −3" in its two colours; other words as they are.
fn changes(text: &str) -> Div {
    let two = text.split_once(' ').and_then(|(a, r)| Some((a.strip_prefix('+')?, r.strip_prefix(['−', '-'])?)));
    match two.filter(|(a, r)| [a, r].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))) {
        Some((a, r)) => div().flex().gap(em(0.4)).child(div().text_color(c("green")).child(format!("+{a}"))).child(div().text_color(c("red")).child(format!("−{r}"))),
        None => one_line(text.to_owned()),
    }
}

/// A kind of tool call's colour.
pub fn category(cat: &str) -> Hsla {
    c(match cat {
        "web" => "sky",
        "browser" => "blue",
        "read" => "green",
        "search" => "lime",
        "edit" => "amber",
        "bash" => "orange",
        "agent" => "violet",
        "mcp" => "magenta",
        _ => "lavender",
    })
}

/// A row of bars, one for each value, the tallest as high as the room.
pub fn bars(values: &[i64], color: Hsla) -> Div {
    let max = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    div().flex().items_end().gap(px(1.0)).w_full().children(values.iter().map(|v| {
        let bar = div().flex_1();
        if *v > 0 { bar.h(relative((*v as f32 / max).max(0.08))).bg(color) } else { bar.h(px(1.0)).bg(white().opacity(0.09)) }
    }))
}

impl Render for ChatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::companion::unmark("side:");
        ui::controls::hints(&mut self.hinted, &[(&self.search, "chats.search.placeholder")], window, cx);
        self.keyboard = self.focus.is_focused(window) && self.menu.is_none();
        let all = self.hub.read(cx).sessions();
        let (live, any) = (all.iter().filter(|s| s.live).count(), !all.is_empty());
        let need = all.iter().filter(|s| s.status == "waiting").count();
        let clash = self.clashes(cx);
        let cards: Vec<_> = self.cards(cx).iter().map(|s| self.card(s, clash.get(&s.id), cx)).collect();
        let nothing_found = cards.is_empty() && !self.page.query.trim().is_empty();
        let meta = tp("chats.meta", &[("live", &live.to_string()), ("saved", &self.list.saved.to_string())]);
        let saved = self.saved_shown.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .when(!self.list.favorites.is_empty(), |d| {
                    let (label, n) = view::favorites_heading(self.list.favorites.len());
                    d.child(self.section(label, Some(n), Some(icons::STAR_FILL))).children(self.list.favorites.iter().map(|r| self.row(r, cx)))
                })
                .children(self.list.folders.iter().map(|f| self.folder(f, cx)))
                .map(|d| match &self.list.empty {
                    Empty::None => d,
                    Empty::NoMatch { text, .. } => d.child(div().py(em(1.4)).text_center().text_color(c("txt3")).child(text.clone())),
                    Empty::Blank => d.child(self.blank(cx)),
                })
        });
        let envs = self.envs.is_some().then(|| orbiterm_ui_env::side_row(cx)).flatten();
        let body = div()
            .id("chats-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(7.0))
            .pt(em(0.6))
            .pb(em(1.2))
            .when(self.saved_shown, |d| d.child(self.search_field(cx)))
            .when(self.list.picked > 0, |d| d.child(self.bulk_bar(cx)))
            .when(!nothing_found, |d| {
                d.child(
                    self.section(t(if any { "chats.live.h" } else { "chats.live.none" }), any.then_some(live), None)
                        .when(need > 0, |d| d.child(div().flex_none().text_color(c("warn")).font_weight(FontWeight::BOLD).child(ui::shape::upper(&tp("chats.live.need", &[("n", &need.to_string())]))))),
                )
            })
            .child(div().flex().flex_col().gap(px(7.0)).children(cards))
            .children(envs)
            .when(!self.list.fold_hidden, |d| d.child(self.fold_bar(cx)))
            .children(saved);
        let buttons = vec![
            ui::header_button("chats-find", icons::FIND, t("chats.find.title.plain")).on_click(cx.listener(|this, _, window, cx| this.find(window, cx))).into_any_element(),
            ui::header_button("chats-open", icons::FOLDER_PLUS, t("chats.open.title")).on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))).into_any_element(),
        ];
        ui::panel_with(t("chats.tag"), meta, Some(1), buttons)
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
                    cx.update(|cx| hub.update(cx, |h, cx| h.edit(cx, |m| _ = m.finish_erase(&chats, &failed))));
                }
            }
            cx.background_executor().timer(Duration::from_secs(6 * 60 * 60)).await;
        }
    })
    .detach();
}

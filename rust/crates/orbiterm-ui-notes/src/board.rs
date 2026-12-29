//! The board: every note a small page. A click opens it in its window, a drag gives it another place; the projects as chips, the
//! search, what AI may do, and the notes friends share that wait for an answer.

mod cards;
mod drag;
mod scopes;

use cards::*;
use drag::*;
use crate::ai::{self, AiCard};
use crate::host::host;
use crate::state::{self, NotesEvent};
use crate::{aibar, c, ca, glyph, pt, window};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::social;
use orbiterm_notes::document::Block;
use orbiterm_notes::library::{AiRecord, Card, ProjectRow};
use orbiterm_notes::{markdown, secrets};
use orbiterm_ui::controls::{Look, button};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::online::ask;
use orbiterm_ui::{icons, layer, pages, shape};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The least a note is wide, and the room between two.
const MIN: f32 = 250.0;
const GAP: f32 = 12.0;
/// This many projects beside each other, the rest under "more".
const CHIPS: usize = 4;
/// A place is taken by the note in the hand once it rested over it this long.
const DWELL: Duration = Duration::from_millis(80);
/// How long the others take to make room.
const SLIDE: f32 = 0.32;
/// Shared notes whose text is on its way are drawn as bars, this long at most.
const COMING: Duration = Duration::from_secs(8);
const PAGE: &str = "notes";

pub struct NotesBoard {
    find: Entity<InputState>,
    said: &'static str,
    focus: FocusHandle,
    scope: Option<String>,
    notes: Vec<Rc<Tile>>,
    projects: Vec<ProjectRow>,
    /// The folders of projects that aren't there any more.
    lost: HashSet<String>,
    /// The notes the search finds.
    found: Option<HashSet<String>>,
    /// The notes changed: read again before the next drawing.
    stale: bool,
    /// The note the keys are on.
    picked: Option<String>,
    list: UniformListScrollHandle,
    /// Columns and a tile's side, as drawn last, and where.
    grid: (usize, f32, Bounds<Pixels>),
    lift: Option<Lift>,
    /// Where a tile that got another place comes from, and since when.
    slides: HashMap<String, (Point<f32>, Instant)>,
    /// Shared notes that just came, without their text yet.
    coming: HashMap<String, Instant>,
    /// The invites being answered.
    answering: HashSet<String>,
    spark: Option<AiRecord>,
    banner: Option<String>,
    timers: [Option<Task<()>>; 4],
    card: Option<(Entity<AiCard>, Subscription)>,
    closing: bool,
    /// Between two squares; it grows with the text.
    gap: f32,
    menu: Option<(Entity<Menu>, Subscription)>,
    hint: Option<bool>,
    _subs: Vec<Subscription>,
}

/// Which of the board's timers.
enum Wait {
    Undo,
    Banner,
    Ago,
    Coming,
}

/// A note as its tile has it.
struct Tile {
    note: Card,
    lines: Vec<Line>,
}

/// The board there is, for `open_ai`.
struct Shown(WeakEntity<NotesBoard>);
impl Global for Shown {}

/// The notes board as a tab (the icons' bar has it).
pub fn open(window: &mut Window, cx: &mut App) {
    pages::show(PAGE, window, cx, |window, cx| cx.new(|cx| NotesBoard::new(window, cx)));
}

/// The board with its AI card open (Settings' link).
pub fn open_ai(window: &mut Window, cx: &mut App) {
    open(window, cx);
    window.defer(cx, |window, cx| {
        if let Some(b) = cx.try_global::<Shown>().and_then(|s| s.0.upgrade()) {
            b.update(cx, |b, cx| b.open_card(window, cx));
        }
    });
}

/// Opens the shared note with this server id in its window. One that isn't here yet (its invite was just accepted) is asked for
/// and waited for.
pub fn open_shared(id: &str, _: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        let mut asked = false;
        for _ in 0..40 {
            let (here, sharing) = cx.update(|cx| (state::library(cx).and_then(|l| l.find_shared(&id)), state::sharing(cx)));
            if let Some(note) = here {
                return cx.update(|cx| window::show(&note, cx));
            }
            if let Some(s) = sharing.filter(|_| !std::mem::replace(&mut asked, true)) {
                cx.background_spawn(async move { s.reconcile() }).detach();
            }
            cx.background_executor().timer(Duration::from_millis(250)).await;
        }
        cx.update(|cx| layer::toast(t("notes.share.notYet"), cx));
    })
    .detach();
}

impl Focusable for NotesBoard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl pages::Page for NotesBoard {
    fn title(&self, _: &App) -> SharedString {
        t("notes.board.tag").into()
    }
    fn icon(&self) -> &'static str {
        icons::NOTES
    }
}

impl NotesBoard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(t("notes.board.search")));
        let mut subs = vec![cx.subscribe(&find, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.search(cx);
                cx.notify();
            }
        })];
        if let Some(n) = state::global(cx) {
            subs.push(cx.subscribe(&n, |this, _, ev: &NotesEvent, cx| this.told(ev, cx)));
        }
        cx.set_global(Shown(cx.weak_entity()));
        let mut me = NotesBoard {
            find,
            said: orbiterm_base::i18n::lang(),
            focus: cx.focus_handle(),
            scope: None,
            notes: Vec::new(),
            projects: Vec::new(),
            lost: HashSet::new(),
            found: None,
            stale: true,
            picked: None,
            list: UniformListScrollHandle::new(),
            grid: (1, MIN, Bounds::default()),
            lift: None,
            slides: HashMap::new(),
            coming: HashMap::new(),
            answering: HashSet::new(),
            spark: None,
            banner: None,
            timers: [const { None }; 4],
            card: None,
            closing: false,
            gap: GAP,
            menu: None,
            hint: None,
            _subs: subs,
        };
        me.look_folders(cx);
        me
    }

    fn told(&mut self, ev: &NotesEvent, cx: &mut Context<Self>) {
        match ev {
            NotesEvent::Deleted(_) => self.after(Wait::Undo, Duration::from_millis(6050), cx, |_| {}),
            NotesEvent::Gone { title, why, .. } => {
                self.banner = state::gone_text(title, why);
                self.after(Wait::Banner, Duration::from_secs(9), cx, |b| b.banner = None);
            }
            NotesEvent::AiAsked { .. } => ai::hint_done(),
            _ => {}
        }
        self.stale = true;
        cx.notify();
    }

    /// Draws again in a while, after `then`.
    fn after(&mut self, what: Wait, wait: Duration, cx: &mut Context<Self>, then: impl FnOnce(&mut Self) + 'static) {
        self.timers[what as usize] = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |b, cx| {
                then(b);
                cx.notify();
            });
        }));
    }

    fn query(&self, cx: &App) -> String {
        self.find.read(cx).value().trim().to_owned()
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let q = self.query(cx);
        self.found = if q.is_empty() { None } else { state::library(cx).map(|l| l.search(&q)) };
    }

    /// The notes as they are now.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(lib) = state::library(cx) else { return };
        let had: HashSet<String> = self.notes.iter().map(|n| n.note.id.clone()).collect();
        let first = std::mem::replace(&mut self.stale, false) && self.notes.is_empty();
        let notes: Vec<Rc<Tile>> = lib.cards().into_iter().map(|note| Rc::new(Tile { lines: lines_of(&note.lines), note })).collect();
        // Its text is on its way until it has some.
        let empty = |n: &Tile| n.note.shared.is_some() && n.lines.is_empty();
        for n in &notes {
            if empty(n) && !first && !had.contains(&n.note.id) {
                self.coming.insert(n.note.id.clone(), Instant::now());
            }
        }
        self.coming.retain(|id, since| since.elapsed() < COMING && notes.iter().any(|n| n.note.id == *id && empty(n)));
        if !self.coming.is_empty() {
            self.after(Wait::Coming, COMING, cx, |b| b.coming.clear());
        }
        self.projects = lib.projects();
        if self.scope.as_ref().is_some_and(|s| !self.projects.iter().any(|p| p.dir == *s)) {
            self.scope = None;
        }
        self.spark = lib.last_ai().and_then(|a| lib.ai_tag(&a.id)).filter(|_| orbiterm_notes::ai::mode() != orbiterm_notes::ai::Mode::Off);
        self.search(cx);
        self.notes = notes;
    }

    /// Which projects' folders are gone.
    fn look_folders(&mut self, cx: &mut Context<Self>) {
        let dirs: Vec<String> = state::library(cx).map(|l| l.projects().into_iter().map(|p| p.dir).collect()).unwrap_or_default();
        if dirs.is_empty() {
            return;
        }
        let look = cx.background_spawn(async move { dirs.into_iter().filter(|d| !std::path::Path::new(d).is_dir()).collect::<HashSet<_>>() });
        cx.spawn(async move |this, cx| {
            let lost = look.await;
            let _ = this.update(cx, |b, cx| {
                if b.lost != lost {
                    b.lost = lost;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The notes on show, in their order; the one in the hand where it would land.
    fn shown(&self) -> Vec<Rc<Tile>> {
        let mut all: Vec<Rc<Tile>> = self
            .notes
            .iter()
            .filter(|n| self.found.as_ref().is_none_or(|f| f.contains(&n.note.id)))
            .filter(|n| self.scope.as_ref().is_none_or(|s| n.note.project.as_ref().is_some_and(|(d, _)| d == s)))
            .cloned()
            .collect();
        if let Some(l) = &self.lift
            && let Some(from) = all.iter().position(|n| n.note.id == l.id)
        {
            let n = all.remove(from);
            all.insert(l.at.min(all.len()), n);
        }
        all
    }

    // ---------- what is done to the notes ----------

    fn new_note(&mut self, cx: &mut Context<Self>) {
        let Some(lib) = state::library(cx) else { return };
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref()).map(|p| (p.dir.as_str(), p.name.as_str()));
        let id = lib.new_note(project);
        window::show(&id, cx);
    }

    fn open_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.card.is_some() {
            return;
        }
        ai::hint_done();
        self.hint = Some(false);
        let card = cx.new(AiCard::new);
        let sub = cx.subscribe_in(&card, window, |this, _, _: &DismissEvent, window, cx| {
            this.card = None;
            // What an AI asked for was said.
            if let Some(n) = state::global(cx) {
                n.update(cx, |n, _| n.asked = None);
            }
            window.focus(&this.focus, cx);
            cx.notify();
        });
        window.focus(&card.focus_handle(cx), cx);
        self.card = Some((card, sub));
        cx.notify();
    }

    fn answer(&mut self, id: String, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.answering.insert(id.clone()) {
            return;
        }
        cx.notify();
        let (key, me) = (id.clone(), state::me(cx).unwrap_or_default());
        let done = ask(cx, move |c| if accept { social::accept_note(c, &key) } else { social::leave_note(c, &key, &me) });
        cx.spawn_in(window, async move |this, cx| {
            let got = done.await;
            let sharing = cx.update(|_, cx| state::sharing(cx)).ok().flatten();
            if let (true, Ok(v), Some(s)) = (accept, &got, sharing) {
                let v = v.get("note").unwrap_or(v).clone();
                cx.background_spawn(async move { s.add_shared(&v) }).await;
            }
            let _ = this.update_in(cx, |b, window, cx| {
                b.answering.remove(&id);
                match got {
                    Ok(_) => {
                        if accept {
                            open_shared(&id, window, cx);
                        }
                        if let Some(n) = state::global(cx) {
                            n.update(cx, |n, cx| n.load_invites(cx));
                        }
                    }
                    Err(e) => layer::toast_error(crate::share::error_text(&e.to_string()), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn context_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lib) = state::library(cx) else { return };
        let Some(n) = self.notes.iter().find(|n| n.note.id == id) else { return };
        self.picked = Some(id.to_owned());
        let here = n.note.project.clone();
        let act = |f: fn(&orbiterm_notes::library::Library, &str)| {
            let (lib, id) = (lib.clone(), id.to_owned());
            move |_: &mut Window, _: &mut App| f(&lib, &id)
        };
        let (opened, deleted) = (id.to_owned(), id.to_owned());
        let mut items = vec![
            Item::new(t("notes.ctx.open"), move |_, cx| window::show(&opened, cx)),
            if n.note.pinned {
                Item::off(t("notes.ctx.pinned").into())
            } else {
                Item::new(t("notes.ctx.pin"), act(|l, id| {
                    l.pin_note(id);
                }))
            },
        ];
        // The projects of the notes, then those of the live chats that have no note yet.
        let mut projects: Vec<(String, String, String)> = self.projects.iter().map(|p| (p.dir.clone(), p.name.clone(), p.label.clone())).collect();
        for (dir, name) in host(cx).map(|h| h.projects(cx)).unwrap_or_default() {
            if !projects.iter().any(|p| p.0 == dir) {
                projects.push((dir, name.clone(), name));
            }
        }
        // Main folds these into a list that opens beside "Move to project"; the kit has no flyout, so they follow it.
        let mut moves = Vec::new();
        for (dir, name, label) in projects.into_iter().take(12) {
            let on = here.as_ref().is_some_and(|(d, _)| *d == dir);
            let gone = if self.lost.contains(&dir) { t("notes.project.gone") } else { String::new() };
            let (lib, id) = (lib.clone(), id.to_owned());
            moves.push(Item::choice(label, gone, on, move |_, _| lib.set_project(&id, Some((&dir, &name)))));
        }
        moves.push(Item::choice(t("notes.project.none"), t("notes.project.noneHint"), here.is_none(), act(|l, id| l.set_project(id, None))));
        items.push(Item::Under { label: t("notes.ctx.move").into(), items: moves });
        items.push(if n.note.ai_hidden { Item::new(t("notes.ctx.aiShow"), act(|l, id| l.set_ai_hidden(id, false))) } else { Item::new(t("notes.ctx.aiHide"), act(|l, id| l.set_ai_hidden(id, true))) });
        items.push(Item::Separator);
        items.push(Item::danger(t("notes.ctx.delete"), move |window, cx| crate::panel::ask_delete(&deleted, false, window, cx)));
        self.show_menu(items, at, window, cx);
    }

    fn show_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::open(items, at, window, cx);
        menu.update(cx, |m, _| m.panel_look());
        let sub = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if self.find.read(cx).focus_handle(cx).contains_focused(window, cx) {
            if k.key == "escape" && !self.query(cx).is_empty() {
                self.find.update(cx, |f, cx| f.set_value("", window, cx));
                self.search(cx);
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if k.key == "escape" && self.lift.take().is_some() {
            cx.stop_active_drag(window);
            cx.stop_propagation();
            return cx.notify();
        }
        if !self.focus.is_focused(window) || k.modifiers.platform || k.modifiers.control {
            return;
        }
        let all = self.shown();
        let at = self.picked.as_ref().and_then(|p| all.iter().position(|n| n.note.id == *p));
        let step: isize = match k.key.as_str() {
            "left" => -1,
            "right" => 1,
            "up" => -(self.grid.0 as isize),
            "down" => self.grid.0 as isize,
            "enter" | "space" | "delete" | "backspace" => {
                let Some(n) = at.map(|i| all[i].clone()) else { return };
                cx.stop_propagation();
                return if matches!(k.key.as_str(), "enter" | "space") { window::show(&n.note.id, cx) } else { crate::panel::ask_delete(&n.note.id, false, window, cx) };
            }
            _ => return,
        };
        cx.stop_propagation();
        if k.modifiers.alt {
            // The note goes a place back or on, as dragging it would.
            let (Some(i), None, None) = (at, &self.scope, &self.found) else { return };
            let to = if step < 0 { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < all.len()) };
            if let Some(to) = to {
                self.move_to(&all[i].note.id, to, cx);
            }
            return;
        }
        let to = at.map_or(0, |i| i.saturating_add_signed(step).min(all.len().saturating_sub(1)));
        if let Some(n) = all.get(to) {
            self.picked = Some(n.note.id.clone());
            let row = (to + self.lead(cx)) / self.grid.0.max(1);
            self.list.scroll_to_item(row, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    // ---------- a note picked up and moved ----------

    /// The squares before the first note.
    fn lead(&self, cx: &App) -> usize {
        if self.found.is_some() { 0 } else { 1 + self.invites(cx).len() }
    }

    fn invites(&self, cx: &App) -> Vec<Value> {
        state::global(cx).map(|n| n.read(cx)).filter(|n| n.sharing.is_some()).map(|n| n.invites.clone()).unwrap_or_default()
    }

    // ---------- drawing ----------

    /// The squares, laid out once their room is known.
    fn squares(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let u = orbiterm_ui::scope::zoom();
        let (gap, w) = (GAP * u, f32::from(area.size.width));
        let cols = (((w + gap) / (MIN * u + gap)) as usize).max(1);
        let side = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
        (self.grid, self.gap) = ((cols, side, area), gap);
        self.slides.retain(|_, (_, since)| since.elapsed().as_secs_f32() < SLIDE);
        if !self.slides.is_empty() {
            window.request_animation_frame();
        }
        let shown = self.shown();
        let invites = if self.found.is_some() { Vec::new() } else { self.invites(cx) };
        let lead = self.lead(cx);
        let count = lead + shown.len();
        uniform_list(
            "notes-squares",
            count.div_ceil(cols),
            cx.processor(move |b, rows: std::ops::Range<usize>, window, cx| {
                rows.map(|r| {
                    let cells = (r * cols..((r + 1) * cols).min(count)).map(|i| match i {
                        0 if lead > 0 => b.new_square(side, cx),
                        i if i < lead => b.invite(&invites[i - 1], side, cx),
                        i => b.tile(&shown[i - lead], side, window, cx),
                    });
                    div().flex().gap(px(gap)).pb(px(gap)).children(cells.collect::<Vec<_>>()).into_any_element()
                })
                .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.list)
        .pb(pt(12.0))
        .size_full()
        .into_any_element()
    }
}

impl Render for NotesBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if state::library(cx).is_none() {
            return orbiterm_ui::controls::empty(icons::NOTES, t("notes.board.tag"), state::not_opened(cx)).into_any_element();
        }
        if self.stale {
            self.read(cx);
        }
        if self.lift.is_some() && !cx.has_active_drag() {
            self.put_down(cx);
        }
        // "5 min ago" stays true, while the board is on the screen.
        if let Some(next) = self.notes.iter().filter(|n| n.note.changed > 0.0).filter_map(|n| state::ago_holds(n.note.changed)).min() {
            self.after(Wait::Ago, next, cx, |_| {});
        }
        orbiterm_ui::controls::hints(&mut self.said, &[(&self.find, "notes.board.search")], window, cx);
        let shown = self.shown().len();
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref());
        let count = self.notes.len().to_string();
        let meta = match project {
            Some(p) => tp("notes.board.countOf", &[("shown", &shown.to_string()), ("count", &count), ("project", &p.label)]),
            None => tp("notes.board.count", &[("count", &count)]),
        };
        let lib = state::library(cx);
        let deleted = lib.as_ref().and_then(|l| l.deleted_name()).map(|name| {
            div()
                .flex()
                .items_center()
                .gap(pt(6.0))
                .min_w_0()
                .text_color(c("dim"))
                .child(orbiterm_ui::one_line(tp("notes.board.deleted", &[("name", &name)])))
                .child(
                    div()
                        .id("undo-delete")
                        .flex_none()
                        .px(pt(8.0))
                        .border_1()
                        .border_color(c("accent"))
                        .text_color(c("accent"))
                        .cursor(shape::pointer())
                        .hover(|s| s.bg(c("accent")).text_color(c("ink")))
                        .role(Role::Button)
                        .aria_label(t("notes.board.undo"))
                        .on_click(move |_, _, _| {
                            if let Some(l) = &lib {
                                l.restore_note();
                            }
                        })
                        .child(t("notes.board.undo")),
                )
        });
        let open = self.card.is_some();
        let tall = window.viewport_size().height - px(90.0);
        let chip = ai::chip(open, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, _, cx| {
                    // The press puts an open card away: its click must not bring it back.
                    b.closing = b.card.is_some();
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(|b, _, window, cx| {
                if !std::mem::take(&mut b.closing) {
                    b.open_card(window, cx);
                }
            }));
        let chip = div().relative().ml_auto().child(chip).children(self.card.as_ref().map(|(card, _)| div().absolute().top(pt(33.0)).right(px(0.0)).child(deferred(div().max_h(tall).child(card.clone())).with_priority(1))));
        let tools = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(pt(10.0))
            .child(
                div()
                    .id("notes-find")
                    .role(Role::SearchInput)
                    .aria_label(t("notes.board.searchAria"))
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w(pt(160.0))
                    .max_w(pt(300.0))
                    .h(pt(24.0))
                    .px(pt(9.0))
                    .border_1()
                    .border_color(if self.find.read(cx).focus_handle(cx).contains_focused(window, cx) { c("accent") } else { crate::line() })
                    .bg(black().opacity(0.25))
                    .text_color(c("hi"))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.find))),
            )
            .children(deleted)
            .child(chip)
            .child(button("board-new", t("notes.board.new"), Look::Main).h(pt(24.0)).on_click(cx.listener(|b, _, _, cx| b.new_note(cx))));

        // The first word about AI: while some note has words, it is off, and nothing about it is open.
        let quiet = orbiterm_notes::ai::mode() == orbiterm_notes::ai::Mode::Off && !open && state::global(cx).is_some_and(|n| n.read(cx).asked.is_none());
        let hint = if quiet && self.notes.iter().any(|n| !n.lines.is_empty()) { *self.hint.get_or_insert_with(ai::hint_today) } else { false };
        let hint = hint.then(|| {
            let yes = cx.listener(|b: &mut Self, _: &ClickEvent, window, cx| b.open_card(window, cx));
            let no = cx.listener(|b: &mut Self, _: &ClickEvent, _, cx| {
                ai::hint_done();
                b.hint = Some(false);
                cx.notify();
            });
            ai::hint_card(yes, no)
        });
        let banner = self.banner.clone().map(|text| {
            div().id("notes-banner").flex_none().px(pt(10.0)).py(pt(7.0)).rounded(pt(6.0)).bg(ca("accent", 0.12)).text_color(c("hi")).text_size(pt(11.5)).role(Role::Status).aria_label(text.clone()).child(text)
        });
        let none = (self.found.is_some() && shown == 0).then(|| div().px(pt(2.0)).py(pt(20.0)).text_color(c("dim2")).child(tp("notes.board.noMatch", &[("query", &self.query(cx))])));
        let view = cx.entity();
        let grid = canvas(
            move |area, window, cx| {
                let mut list = view.update(cx, |b, cx| b.squares(area, window, cx));
                list.prepaint_as_root(area.origin, area.size.into(), window, cx);
                list
            },
            |_, mut list, window, cx| list.paint(window, cx),
        )
        .size_full();
        let scopes = self.scopes(cx);
        let menu = self.menu.as_ref().map(|m| m.0.clone());
        let body = orbiterm_ui::panel_numbered(t("notes.board.tag"), meta, Some(1)).size_full().child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(pt(12.0))
                .px(pt(14.0))
                .pt(pt(12.0))
                .children(banner)
                .child(tools)
                .children(scopes)
                .children(hint)
                .children(none)
                .child(div().id("notes-grid").role(Role::List).aria_label(t("notes.board.tag")).flex_1().min_h_0().child(grid)),
        );
        div()
            .id("notes-board")
            .size_full()
            .p(px(0.0))
            .text_color(c("txt"))
            .track_focus(&self.focus)
            .key_context("NotesBoard")
            .capture_key_down(cx.listener(|b, ev: &KeyDownEvent, window, cx| {
                // (The search takes Escape for itself otherwise.)
                if ev.keystroke.key == "escape" {
                    b.key(ev, window, cx);
                }
            }))
            .on_key_down(cx.listener(|b, ev: &KeyDownEvent, window, cx| b.key(ev, window, cx)))
            .on_drag_move(cx.listener(|b, ev: &DragMoveEvent<Carried>, _, cx| {
                let id = ev.drag(cx).tile.note.id.clone();
                b.carry(&id, ev.event.position, cx);
            }))
            .on_drop(cx.listener(|b, _: &Carried, _, cx| b.put_down(cx)))
            .child(orbiterm_ui::scope::fs(body))
            .children(menu)
            .into_any_element()
    }
}

//! The board: every note a small page. A click opens it in its window, a drag gives it another place; the projects as chips, the
//! search, what AI may do, and the notes friends share that wait for an answer.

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

struct Line {
    kind: String,
    indent: u8,
    done: bool,
    mark: String,
    text: SharedString,
}

/// The note in the hand.
struct Lift {
    id: String,
    /// Its place among the others now, and the one the pointer rests over.
    at: usize,
    over: usize,
    wait: Option<Task<()>>,
    /// Scrolls while it is held at the list's edge.
    edge: Option<Task<()>>,
    pointer: Point<Pixels>,
}

#[derive(Clone)]
struct Carried {
    tile: Rc<Tile>,
    side: f32,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glow = |color: Hsla, y: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(y)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        page(&self.tile, self.side * 1.04, None, Vec::new(), Vec::new(), None, cx)
            .bg(ca("bg", 1.0))
            .border_color(c("accent"))
            .shadow(vec![glow(black().opacity(0.6), 22.0, 54.0), glow(ca("accent", 0.35), 0.0, 24.0)])
            .font_family(orbiterm_ui::mono())
            .text_size(pt(12.5))
    }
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
                Item::Off(t("notes.ctx.pinned").into())
            } else {
                Item::new(t("notes.ctx.pin"), act(|l, id| {
                    l.pin_note(id);
                }))
            },
            if n.note.ai_hidden { Item::new(t("notes.ctx.aiShow"), act(|l, id| l.set_ai_hidden(id, false))) } else { Item::new(t("notes.ctx.aiHide"), act(|l, id| l.set_ai_hidden(id, true))) },
            Item::Separator,
            Item::Off(t("notes.ctx.move").into()),
        ];
        // The projects of the notes, then those of the live chats that have no note yet.
        let mut projects: Vec<(String, String, String)> = self.projects.iter().map(|p| (p.dir.clone(), p.name.clone(), p.label.clone())).collect();
        for (dir, name) in host(cx).map(|h| h.projects(cx)).unwrap_or_default() {
            if !projects.iter().any(|p| p.0 == dir) {
                projects.push((dir, name.clone(), name));
            }
        }
        for (dir, name, label) in projects.into_iter().take(12) {
            let on = here.as_ref().is_some_and(|(d, _)| *d == dir);
            let gone = if self.lost.contains(&dir) { t("notes.project.gone") } else { String::new() };
            let (lib, id) = (lib.clone(), id.to_owned());
            items.push(Item::choice(label, gone, on, move |_, _| lib.set_project(&id, Some((&dir, &name)))));
        }
        items.push(Item::choice(t("notes.project.none"), t("notes.project.noneHint"), here.is_none(), act(|l, id| l.set_project(id, None))));
        items.push(Item::Separator);
        items.push(Item::danger(t("notes.ctx.delete"), move |window, cx| crate::panel::ask_delete(&deleted, window, cx)));
        self.show_menu(items, at, window, cx);
    }

    fn show_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::open(items, at, window, cx);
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
                return if matches!(k.key.as_str(), "enter" | "space") { window::show(&n.note.id, cx) } else { crate::panel::ask_delete(&n.note.id, window, cx) };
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

    /// A note to a place among all of them; the others slide over.
    fn move_to(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let Some(from) = self.notes.iter().position(|n| n.note.id == id).filter(|f| *f != to) else { return };
        let was = self.shown();
        let n = self.notes.remove(from);
        let to = to.min(self.notes.len());
        self.notes.insert(to, n);
        self.slide(&was, cx);
        let (other, after) = if to > 0 { (&self.notes[to - 1], true) } else { (&self.notes[1], false) };
        if let Some(lib) = state::library(cx) {
            lib.move_note(id, &other.note.id, after);
        }
        cx.notify();
    }

    /// The squares before the first note.
    fn lead(&self, cx: &App) -> usize {
        if self.found.is_some() { 0 } else { 1 + self.invites(cx).len() }
    }

    fn invites(&self, cx: &App) -> Vec<Value> {
        state::global(cx).map(|n| n.read(cx)).filter(|n| n.sharing.is_some()).map(|n| n.invites.clone()).unwrap_or_default()
    }

    fn place(&self, i: usize, cx: &App) -> Point<f32> {
        let (cols, side, _) = self.grid;
        let i = i + self.lead(cx);
        let step = side + self.gap;
        point((i % cols) as f32 * step, (i / cols) as f32 * step)
    }

    /// What is drawn elsewhere now sets out from where it was.
    fn slide(&mut self, was: &[Rc<Tile>], cx: &App) {
        let now = Instant::now();
        let held = self.lift.as_ref().map(|l| l.id.clone());
        for (i, n) in self.shown().iter().enumerate() {
            let id = &n.note.id;
            let Some(old) = was.iter().position(|w| w.note.id == *id).filter(|o| *o != i && held.as_ref() != Some(id)) else { continue };
            let left = self.offset(id);
            let from = self.place(old, cx) - self.place(i, cx);
            self.slides.insert(id.clone(), (point(from.x + left.x, from.y + left.y), now));
        }
    }

    /// How far from its place a tile is drawn now.
    fn offset(&self, id: &str) -> Point<f32> {
        let Some((from, since)) = self.slides.get(id) else { return Point::default() };
        let k = 1.0 - (since.elapsed().as_secs_f32() / SLIDE).min(1.0);
        let k = k * k * k;
        point(from.x * k, from.y * k)
    }

    fn carry(&mut self, id: &str, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.scope.is_some() || self.found.is_some() {
            return;
        }
        let Some(from) = self.notes.iter().position(|n| n.note.id == id) else { return };
        let lift = self.lift.get_or_insert_with(|| Lift { id: id.to_owned(), at: from, over: from, wait: None, edge: None, pointer });
        lift.pointer = pointer;
        let over = self.under(pointer, cx);
        let lift = self.lift.as_mut().expect("just set");
        if over != lift.over {
            lift.over = over;
            lift.wait = (over != lift.at).then(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(DWELL).await;
                    let _ = this.update(cx, |b, cx| {
                        let was = b.shown();
                        if let Some(l) = &mut b.lift {
                            l.at = l.over;
                        }
                        b.slide(&was, cx);
                        cx.notify();
                    });
                })
            });
        }
        self.edge(cx);
        cx.notify();
    }

    /// The place under the pointer, among the notes.
    fn under(&self, p: Point<Pixels>, cx: &App) -> usize {
        let (cols, side, area) = self.grid;
        let step = side + self.gap;
        let top = self.list.0.borrow().base_handle.offset().y;
        let x = (f32::from(p.x - area.origin.x) / step).clamp(0.0, cols as f32 - 1.0) as usize;
        let y = (f32::from(p.y - area.origin.y - top) / step).max(0.0) as usize;
        (y * cols + x).saturating_sub(self.lead(cx)).min(self.notes.len().saturating_sub(1))
    }

    /// At the list's edge the board scrolls under the note in the hand.
    fn edge(&mut self, cx: &mut Context<Self>) {
        let area = self.grid.2;
        let Some(l) = &mut self.lift else { return };
        let room = px(40.0);
        let by = if l.pointer.y < area.top() + room { area.top() + room - l.pointer.y } else if l.pointer.y > area.bottom() - room { area.bottom() - room - l.pointer.y } else { px(0.0) };
        if by == px(0.0) {
            l.edge = None;
        } else if l.edge.is_none() {
            l.edge = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                    let on = this.update(cx, |b, cx| {
                        let Some(p) = b.lift.as_ref().map(|l| l.pointer) else { return false };
                        let area = b.grid.2;
                        let by = if p.y < area.center().y { (area.top() + room - p.y).max(px(0.0)) } else { (area.bottom() - room - p.y).min(px(0.0)) };
                        let handle = b.list.0.borrow().base_handle.clone();
                        let was = handle.offset();
                        let y = (was.y + by * 0.3).clamp(-handle.max_offset().y, px(0.0));
                        handle.set_offset(point(was.x, y));
                        cx.notify();
                        y != was.y
                    });
                    if !on.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }

    /// The note in the hand was let go: it stays where the board made room for it.
    fn put_down(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.lift.take() else { return };
        self.move_to(&l.id, l.at, cx);
        cx.notify();
    }

    // ---------- drawing ----------

    fn tile(&self, n: &Rc<Tile>, side: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (note, id) = (&n.note, n.note.id.clone());
        let me = state::me(cx);
        let u = orbiterm_ui::scope::zoom();
        let held = self.lift.as_ref().is_some_and(|l| l.id == id);
        let coming = self.coming.contains_key(&id);
        if held {
            // Its place, kept empty.
            return div().size(px(side)).border_1().border_dashed().border_color(ca("accent", 0.45)).bg(ca("accent", 0.04)).into_any_element();
        }
        let small = |text: String, color: Hsla| div().flex_none().ml(pt(14.0)).text_size(pt(11.0)).whitespace_nowrap().text_color(color).child(text);
        let mut marks: Vec<AnyElement> = Vec::new();
        if let Some(s) = &note.shared {
            let members = s.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
            let field = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let others: Vec<String> = members.iter().filter(|m| Some(field(m, "id")) != me).map(|m| field(m, "name")).collect();
            let names = if others.is_empty() { t("notes.tile.noOne") } else { others.join(", ") };
            let in_it = members.iter().filter(|m| m.get("invited") != Some(&Value::Bool(true))).count();
            marks.push(
                small(in_it.to_string(), c("accent"))
                    .id("shared")
                    .flex()
                    .flex_row_reverse()
                    .items_center()
                    .gap(pt(3.0))
                    .child(crate::panel::svg_icon(icons::PEOPLE, 11.0, c("accent")))
                    .tooltip(orbiterm_ui::tip(tp("notes.tile.sharedWith", &[("names", &names)])))
                    .into_any_element(),
            );
            let here = state::sharing(cx).map(|sh| sh.presence(s.get("id").and_then(Value::as_str).unwrap_or_default())).unwrap_or_default();
            let here: Vec<String> = here
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|p| Some(*p) != me.as_deref())
                .filter_map(|p| members.iter().find(|m| field(m, "id") == p).map(|m| field(m, "name")))
                .collect();
            if !here.is_empty() {
                let more = if here.len() > 2 { format!(" +{}", here.len() - 2) } else { String::new() };
                let names = format!("{}{more}", here.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
                marks.push(small(tp("notes.tile.here", &[("names", &names)]), rgb(0x6fdc8c).into()).id("here").tooltip(orbiterm_ui::tip(t("notes.tile.inNote"))).into_any_element());
            }
        }
        let icon = |id: &'static str, svg: &'static str, color: Hsla, label: String| {
            div().id(id).flex_none().ml(pt(8.0)).mr(pt(if id == "ai-off" { 3.0 } else { 0.0 })).child(crate::panel::svg_icon(svg, 13.0, color)).role(Role::Image).aria_label(label.clone()).tooltip(orbiterm_ui::tip(label))
        };
        if let Some(tip) = aibar::friend_did(&id) {
            marks.push(icon("ai", glyph::SPARK, c("accent-soft"), tip).into_any_element());
        } else if let Some(a) = self.spark.as_ref().filter(|a| a.id == id && !aibar::kept(&a.id, a.at)) {
            let kind = if a.kind.is_empty() { "edit" } else { &a.kind };
            let tip = tp(&format!("notes.ai.mark.{kind}"), &[("by", &a.by), ("when", &state::ago(a.at))]);
            marks.push(icon("ai", glyph::SPARK, c("accent-soft"), tip).into_any_element());
        }
        if note.ai_hidden {
            marks.push(icon("ai-off", glyph::EYE_OFF, c("dim"), t("notes.ai.hidden")).into_any_element());
        }
        if !coming {
            let key = id.clone();
            marks.push(
                div()
                    .id("delete")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(21.0))
                    .h(px(18.0))
                    .ml(pt(8.0))
                    .mr(pt(1.0))
                    .text_color(c("dim"))
                    .cursor(shape::pointer())
                    .hover(|s| s.bg(ca("red", 0.18)))
                    .role(Role::Button)
                    .aria_label(t("notes.delete.tip"))
                    .tooltip(orbiterm_ui::tip(t("notes.delete.tip")))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        crate::panel::ask_delete(&key, window, cx);
                    })
                    .child(crate::panel::svg_icon(glyph::TRASH, 14.0, c("dim")))
                    .into_any_element(),
            );
        }
        let mut whose = Vec::new();
        if note.pinned {
            whose.push(t("notes.tile.pinned"));
        }
        if note.in_window {
            whose.push(t("notes.tile.open"));
        }
        let lit = note.pinned || note.in_window;
        let label = note.project.as_ref().filter(|_| !coming).map(|(dir, name)| {
            let gone = self.lost.contains(dir);
            div()
                .id("project")
                .absolute()
                .left(pt(8.0))
                .bottom(pt(7.0))
                .flex()
                .items_center()
                .gap(pt(5.0))
                .max_w(px(side - 16.0 * u))
                .h(pt(18.0))
                .pl(pt(6.0))
                .pr(pt(7.0))
                .border_1()
                .border_color(crate::line())
                .bg(c("panel"))
                .text_size(pt(11.25))
                .text_color(c(if gone { "dim" } else { "txt2" }))
                .child(crate::panel::svg_icon(glyph::FOLDER, 11.0, c("accent-soft")))
                .child(orbiterm_ui::one_line(name.clone()).when(gone, |d| d.line_through()))
                .tooltip(orbiterm_ui::tip(self.folder(dir)))
                .into_any_element()
        });
        let off = self.offset(&id);
        let picked = self.picked.as_ref() == Some(&id) && self.focus.is_focused(window);
        let aria = if coming { t("notes.tile.loading") } else { note.title.clone() };
        let (open, menu) = (id.clone(), id.clone());
        let carried = Carried { tile: n.clone(), side };
        page(n, side, Some((whose.join(" · "), coming)), marks, label.into_iter().collect(), crate::motion::sweep(window, cx), cx)
            .id(SharedString::from(format!("note-{id}")))
            .role(Role::ListItem)
            .aria_label(aria)
            .left(px(off.x))
            .top(px(off.y))
            .cursor(shape::pointer())
            .when(lit, |d| d.border_color(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.25), offset: Point::default(), blur_radius: px(14.0), spread_radius: px(0.0), inset: false }]))
            .when(picked, |d| d.child(div().absolute().inset(px(-4.0)).border_1().border_color(c("accent"))))
            .hover(|s| s.border_color(c("accent-soft")))
            .on_click(move |_, _, cx| window::show(&open, cx))
            .on_mouse_down(MouseButton::Right, cx.listener(move |b, ev: &MouseDownEvent, window, cx| b.context_menu(&menu, ev.position, window, cx)))
            .when(self.scope.is_none() && self.found.is_none(), |d| d.on_drag(carried, |c, _, _, cx| cx.new(|_| c.clone())))
            .into_any_element()
    }

    /// A project's folder, and whether it is gone.
    fn folder(&self, dir: &str) -> String {
        if self.lost.contains(dir) { format!("{dir} · {}", t("notes.project.gone")) } else { dir.to_owned() }
    }

    fn new_square(&self, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref());
        let short = t("notes.board.newShort");
        div()
            .id("new-note")
            .size(px(side))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(pt(6.0))
            .border_1()
            .border_dashed()
            .border_color(crate::line())
            .text_color(c("dim"))
            .cursor(shape::pointer())
            .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.05)).text_color(c("hi")))
            .role(Role::Button)
            .aria_label(short.clone())
            .on_click(cx.listener(|b, _, _, cx| b.new_note(cx)))
            .child(div().text_size(pt(30.0)).line_height(pt(30.0)).text_color(c("accent")).child("+"))
            .child(short)
            .children(project.map(|p| div().text_size(pt(10.5)).child(tp("notes.board.inProject", &[("name", &p.label)]))))
            .into_any_element()
    }

    fn invite(&self, v: &Value, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let text = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default();
        let id = text("/id").to_owned();
        let title = secrets::veil(text("/title"));
        let or = |s: &str, key: &str| if s.is_empty() { t(key) } else { s.to_owned() };
        let words = tp("notes.invite.text", &[("name", &or(text("/owner/name"), "notes.invite.friend")), ("title", &or(&title, "notes.invite.aNote"))]);
        let busy = self.answering.contains(&id);
        let answer = |what: &'static str, look: Look, accept: bool, cx: &mut Context<Self>| {
            let id = id.clone();
            let b = button(what, t(&format!("notes.invite.{what}")), look);
            if busy { orbiterm_ui::controls::off(b) } else { b.on_click(cx.listener(move |b, _, window, cx| b.answer(id.clone(), accept, window, cx))) }
        };
        let (yes, no) = (answer("accept", Look::Main, true, cx), answer("decline", Look::Plain, false, cx));
        div()
            .id(SharedString::from(format!("invite-{id}")))
            .size(px(side))
            .flex()
            .flex_col()
            .justify_center()
            .gap(pt(10.0))
            .p(pt(12.0))
            .border_1()
            .border_dashed()
            .border_color(c("accent"))
            .rounded(pt(8.0))
            .bg(ca("accent", 0.05))
            .text_color(c("txt"))
            .text_size(pt(12.0))
            .role(Role::ListItem)
            .aria_label(tp("notes.invite.aria", &[("title", &title)]))
            .child(div().child(words))
            .child(div().flex().gap(pt(6.0)).child(yes).child(no))
            .into_any_element()
    }

    fn scopes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.projects.is_empty() {
            return None;
        }
        // The one picked is always among those in view.
        let mut order: Vec<&ProjectRow> = self.projects.iter().collect();
        if let Some(i) = order.iter().position(|p| Some(&p.dir) == self.scope.as_ref()).filter(|i| *i >= CHIPS) {
            order.swap(CHIPS - 1, i);
        }
        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(pt(6.0))
                .h(pt(24.0))
                .px(pt(9.0))
                .border_1()
                .whitespace_nowrap()
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(label)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .map(|d| {
                    if on {
                        d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD)
                    } else {
                        d.border_color(crate::line()).text_color(c("txt3")).hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    }
                })
        };
        let number = |n: usize| div().text_size(pt(11.25)).opacity(0.8).child(n.to_string());
        let all = chip("scope-all".into(), t("notes.scope.all"), self.scope.is_none()).on_click(cx.listener(|b, _, _, cx| b.pick(None, cx))).child(t("notes.scope.all")).child(number(self.notes.len()));
        let shown = order.iter().take(CHIPS).map(|p| {
            let on = self.scope.as_ref() == Some(&p.dir);
            let (dir, gone) = (p.dir.clone(), self.lost.contains(&p.dir));
            chip(format!("scope-{dir}").into(), p.label.clone(), on)
                .tooltip(orbiterm_ui::tip(self.folder(&dir)))
                .on_click(cx.listener(move |b, _, _, cx| b.pick(Some(dir.clone()), cx)))
                .child(crate::panel::svg_icon(glyph::FOLDER, 12.0, c(if on { "ink" } else { "txt3" })))
                .child(orbiterm_ui::one_line(p.label.clone()).max_w(pt(135.0)).when(gone, |d| d.line_through()))
                .child(number(p.count))
        });
        let shown: Vec<_> = shown.collect();
        let rest: Vec<(String, String, usize)> = order.iter().skip(CHIPS).map(|p| (p.dir.clone(), p.label.clone(), p.count)).collect();
        let more = (!rest.is_empty()).then(|| {
            let aria = tp("notes.scope.moreAria", &[("count", &rest.len().to_string())]);
            chip("scope-more".into(), aria, false)
                .on_click(cx.listener(move |b, ev: &ClickEvent, window, cx| {
                    let this = cx.weak_entity();
                    let items = rest.iter().map(|(dir, label, count)| {
                        let (this, dir) = (this.clone(), dir.clone());
                        Item::new(format!("{label}  {count}"), move |_, cx| drop(this.update(cx, |b, cx| b.pick(Some(dir.clone()), cx))))
                    });
                    b.show_menu(items.collect(), ev.position() + point(px(-8.0), px(12.0)), window, cx);
                }))
                .child(t("notes.scope.more"))
                .child(crate::panel::svg_icon(icons::CHEVRON_DOWN, 9.0, c("txt3")))
        });
        Some(div().id("scopes").role(Role::Group).aria_label(t("notes.board.project")).flex().flex_none().flex_wrap().items_center().gap(pt(6.0)).child(all).children(shown).children(more).into_any_element())
    }

    fn pick(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        self.scope = scope;
        self.list.0.borrow().base_handle.set_offset(Point::default());
        cx.notify();
    }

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

/// The page of a note: its strip, what it says, smaller, and `over` them. `strip`: what stands before the time, and whether the
/// text is still on its way; None for the note in the hand.
fn page(n: &Tile, side: f32, strip: Option<(String, bool)>, marks: Vec<AnyElement>, over: Vec<AnyElement>, sweep: Option<AnyElement>, cx: &App) -> Div {
    let note = &n.note;
    let coming = strip.as_ref().is_some_and(|s| s.1);
    let bar = |w: f32| div().w(relative(w)).h(pt(7.0)).mt(pt(5.0)).mb(pt(9.0)).rounded(pt(4.0)).bg(ca("accent", 0.12));
    let hidden = state::streamer(cx);
    let name = if hidden { t("notes.windowTitle") } else { note.title.clone() };
    let when = if note.changed > 0.0 { tp("notes.edited", &[("when", &state::ago(note.changed))]) } else { t("notes.tile.empty") };
    let place = strip.map(|s| s.0).filter(|s| !s.is_empty());
    let head = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(19.0))
        .border_b_1()
        .border_color(shape::header_rule())
        .children(shape::header_ground())
        .map(|d| {
            if coming {
                return d.child(bar(0.38).flex_none().my(px(0.0)).ml(px(7.0))).child(div().flex_1());
            }
            let tip = if note.title == note.name { t("notes.nameHint") } else { name.clone() };
            d.child(div().id("name").max_w(relative(0.62)).flex_shrink_0().h_full().overflow_hidden().child(shape::tag_written(name.clone()).max_w_full().overflow_hidden().whitespace_nowrap().text_ellipsis()).tooltip(orbiterm_ui::tip(tip)))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .pl(px(8.0))
                        .pr(px(7.0))
                        .text_size(crate::em(0.9))
                        .text_color(shape::meta_color().unwrap_or_else(|| c("dim")))
                        .child({
                            // One run, cut as one ("pinne…"), as the page's single line of text is.
                            let (text, lead) = match &place {
                                Some(p) => (format!("{p} · {when}"), p.len()),
                                None => (when.clone(), 0),
                            };
                            let bold = HighlightStyle { color: Some(c("accent")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
                            div()
                                .relative()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .when(note.pinned && place.is_some(), |d| d.pl(pt(14.0 + 4.5)))
                                .when(note.pinned && place.is_some(), |d| d.child(div().absolute().left(px(0.0)).top(px(0.0)).bottom(px(0.0)).flex().items_center().child(crate::panel::svg_icon(icons::PIN, 14.0, c("accent")))))
                                .child(StyledText::new(text).with_highlights(if lead > 0 { vec![(0..lead, bold)] } else { Vec::new() }))
                        }),
                )
        })
        .children(marks)
        .child(div().w(px(if coming { 4.0 } else { 0.0 })))
        .children(sweep);
    let body = div().flex_1().min_h_0().overflow_hidden().px(pt(10.0)).py(pt(8.0)).text_size(crate::em(0.86)).line_height(crate::em(1.333)).text_color(c("txt"));
    let body = if coming {
        body.child(bar(1.0)).child(bar(1.0)).child(bar(0.55))
    } else if n.lines.is_empty() {
        body.text_color(c("dim2")).child(t("notes.tile.empty"))
    } else {
        // No more than there is room for.
        let room = (side / 12.0) as usize;
        body.children(n.lines.iter().take(room).enumerate().map(|(i, l)| small_line(l, if i == 0 { None } else { Some(n.lines[i - 1].kind.as_str()) }, hidden)))
    };
    let fade = div().absolute().left(px(0.0)).right(px(0.0)).bottom(px(0.0)).h(relative(0.18)).bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.0), 0.0), linear_color_stop(ca("panel", 1.0), 1.0)));
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .size(px(side))
        .border_1()
        .border_color(shape::frame())
        .bg(c("panel"))
        .child(head)
        .child(body)
        .child(fade)
        .children(shape::corner_marks())
        .children(over)
}

const BULLETS: [&str; 3] = ["•", "◦", "▪"];

/// The lines a tile shows: what is hidden veiled, links by their words, no empty lines at the end.
fn lines_of(blocks: &[Block]) -> Vec<Line> {
    let mut counts: Vec<u32> = Vec::new();
    let mut out: Vec<Line> = blocks
        .iter()
        .map(|b| {
            let ind = b.indent as usize;
            let mark = match b.kind.as_str() {
                "num" => {
                    counts.resize(ind + 1, 0);
                    counts[ind] += 1;
                    format!("{}.", counts[ind])
                }
                "bullet" => BULLETS[ind % 3].to_owned(),
                _ => String::new(),
            };
            if b.kind != "num" {
                counts.truncate(if b.is_list() { ind } else { 0 });
            }
            let text = if b.kind == "file" {
                b.file().and_then(|f| f.get("name")?.as_str().map(|n| format!("{n} "))).unwrap_or_default()
            } else {
                markdown::unlink(&secrets::veil_of(&b.text, &b.hide, &b.show))
            };
            Line { kind: b.kind.clone(), indent: b.indent, done: b.checked, mark, text: text.into() }
        })
        .collect();
    while out.last().is_some_and(|l| l.kind == "p" && l.text.is_empty()) {
        out.pop();
    }
    out
}

fn small_line(l: &Line, prev: Option<&str>, hidden: bool) -> Div {
    let line = div().flex().flex_none().gap(pt(6.0)).pl(pt(l.indent as f32 * 20.0));
    let words = if hidden {
        let w = (l.text.chars().count() as f32 / 34.0).clamp(0.08, 1.0);
        div().flex_1().py(pt(5.0)).child(div().w(relative(w)).h(pt(6.0)).rounded(pt(3.0)).bg(ca("txt", 0.22)))
    } else {
        div().flex_1().min_w_0().min_h(crate::em(1.333)).child(l.text.clone())
    };
    match l.kind.as_str() {
        "h1" | "h2" | "h3" => {
            // Margins as the page has them: the larger of two neighbours counts, not their sum.
            let margins = |k: &str| -> Option<(f32, f32)> { match k {
                "h1" => Some((10.0, 2.0)),
                "h2" => Some((8.0, 1.0)),
                "h3" => Some((6.0, 0.0)),
                _ => None,
            } };
            let (top, bottom) = margins(&l.kind).unwrap_or_default();
            let top = top - prev.and_then(margins).map_or(0.0f32, |p| p.1).min(top);
            let size = match l.kind.as_str() {
                "h1" => 1.875,
                "h2" => 1.5,
                _ => 1.25,
            };
            line.pl(px(0.0)).mt(pt(top)).mb(pt(bottom)).child(shape::semibold(words.text_size(crate::em(0.86 * size)).line_height(crate::em(0.86 * size * 1.3)).text_color(c("hi"))))
        }
        "divider" => line.py(pt(9.0)).child(div().flex_1().h(px(1.0)).bg(crate::line())),
        "quote" => line.child(words.pl(pt(10.0)).border_l_3().border_color(c("accent")).text_color(c("hi"))),
        "code" => line.my(pt(4.0)).child(words.px(pt(10.0)).py(pt(7.0)).border_1().border_color(crate::hair()).rounded(pt(4.0)).bg(c("code-bg")).text_color(c("code-fg")).font_family(orbiterm_ui::mono()).text_size(crate::em(0.727)).line_height(crate::em(1.096))),
        "todo" => line
            .child(div().flex_none().size(pt(12.0)).rounded(pt(2.0)).border_1().border_color(c("accent")).when(l.done, |d| d.bg(c("accent")).child(crate::panel::svg_icon(glyph::CHECK, 10.0, c("ink")))))
            .child(words.when(l.done, |d| d.text_color(c("dim")).line_through())),
        "bullet" | "num" => line.child(div().flex_none().min_w(pt(14.0)).text_color(c("accent")).child(l.mark.clone())).child(words),
        "file" => line.child(div().flex_none().mt(pt(2.0)).child(crate::panel::svg_icon(glyph::FILE, 12.0, c("accent-soft")))).child(words),
        _ => line.child(words),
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

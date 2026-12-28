//! The folder picker (picker.js, picker.css): a Finder-like window for choosing the folder of a new terminal, with the 14
//! saved places round it. Opened to fill a Ring slice, it is the plain window without the places.

use crate::host::host;
use crate::motion::{bezier, into, mix, out, part, slowly};
use crate::places::{self, Entry, Listing, Place, Places};
use crate::slots::{self, Set, Shown, Slot};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{now_ms, paths, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_ui::controls::{Look, button, off};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::shape::spaced;
use orbiterm_ui::{c, ca, em, icon, layer, mono, one_line};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

type Pick = Box<dyn FnOnce(String, &mut Window, &mut App)>;
type Cancel = Box<dyn FnOnce(&mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Options {
    /// Opened for a new worktree (Chat > New Worktree): the main button is the name sheet's.
    pub worktree: bool,
}

#[derive(Clone, Default)]
struct Git {
    repo: bool,
    branch: String,
    ais: Vec<String>,
    /// The Claude account a terminal there gets by itself.
    account: Option<String>,
}

/// How long its movements take, in ms.
const ON: f32 = 620.0;
const OFF: f32 = 450.0;
const TILE_IN: f32 = 460.0;
const TILE_OUT: f32 = 300.0;
const FLASH: f32 = 1300.0;
const HOT: f32 = 180.0;
/// The border turns this long after the last move of the user's; a picker left open rests.
const LIVELY: Duration = Duration::from_secs(20);

pub struct Picker {
    title: String,
    for_label: String,
    worktree: bool,
    /// The 14 places round the window: only for a new terminal.
    around: bool,
    on_pick: Option<Pick>,
    on_cancel: Option<Cancel>,
    cwd: String,
    list: Option<Listing>,
    loading: bool,
    visible: Vec<usize>,
    sel: Option<usize>,
    back: Vec<String>,
    fwd: Vec<String>,
    show_hidden: bool,
    filter: Entity<InputState>,
    query: String,
    places: Option<Places>,
    slots: Vec<Option<Shown>>,
    assign: Option<usize>,
    git: HashMap<String, Git>,
    wt_ok: bool,
    account: Option<String>,
    account_picked: bool,
    menu: Option<(Entity<Menu>, Subscription)>,
    scroll: UniformListScrollHandle,
    requests: usize,
    asking: Option<Task<()>>,
    opened: Instant,
    closing: Option<Instant>,
    /// When the list came, for its rows' coming in.
    listed: Instant,
    /// When the saved places were read, and the one just saved.
    tiled: Option<Instant>,
    flash: Option<(usize, Instant)>,
    hot: Option<usize>,
    pops: [(f32, Instant); 14],
    moved: Instant,
    tick: Option<Task<()>>,
    _sub: Subscription,
}

/// The one picker there is.
struct Current(AnyWindowHandle, WeakEntity<Picker>);
impl Global for Current {}

fn current(cx: &App) -> Option<(AnyWindowHandle, Entity<Picker>)> {
    let Current(at, picker) = cx.try_global::<Current>()?;
    Some((*at, picker.upgrade()?))
}

/// The worktree asked for in the picker is there: the picker, which stayed under the name sheet, goes. Without one it does nothing.
/// Call it when the name sheet has closed and before the new terminal opens (the terminal takes the keyboard after it).
pub fn close_picker(window: &mut Window, cx: &mut App) {
    if current(cx).is_some_and(|(at, _)| at == window.window_handle()) {
        cx.remove_global::<Current>();
        layer::close_sheet(window, cx);
    }
}

/// The picker for a new terminal (`Options::worktree`: for a new worktree), with the saved places round it.
pub fn open_picker(options: Options, window: &mut Window, cx: &mut App) {
    let title = t(if options.worktree { "overlay.worktree.title" } else { "overlay.terminal.title" });
    show(Picker::make(title, t("overlay.choose"), options.worktree, true, "~/Documents/Repos".into(), None, None, window, cx), window, cx);
}

/// The picker to choose one folder (the Ring's empty slice): `on_pick` gets it, `on_cancel` runs when it is left.
pub fn open_choose(
    for_label: String,
    start: String,
    on_pick: impl FnOnce(String, &mut Window, &mut App) + 'static,
    on_cancel: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let this = Picker::make(t("picker.title.default"), for_label, false, false, start, Some(Box::new(on_pick)), Some(Box::new(on_cancel)), window, cx);
    show(this, window, cx);
}

fn show(picker: Entity<Picker>, window: &mut Window, cx: &mut App) {
    crate::ring::clear(window, cx);
    if let Some((at, old)) = current(cx) {
        if at == window.window_handle() {
            // Asked for again while it is open: it stays, with what was looked for in it.
            return window.focus(&old.focus_handle(cx), cx);
        }
        let _ = at.update(cx, |_, window, cx| layer::close_sheet(window, cx));
    }
    cx.set_global(Current(window.window_handle(), picker.downgrade()));
    layer::sheet_bare(picker, window, cx);
}

impl Picker {
    #[allow(clippy::too_many_arguments)]
    fn make(title: String, for_label: String, worktree: bool, around: bool, start: String, on_pick: Option<Pick>, on_cancel: Option<Cancel>, window: &mut Window, cx: &mut App) -> Entity<Picker> {
        let this = cx.new(|cx| {
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("picker.filter.placeholder")));
            let sub = cx.subscribe(&filter, |this: &mut Picker, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = input.read(cx).value().trim().to_lowercase();
                    this.sel = None;
                    this.refilter();
                    cx.notify();
                }
            });
            Picker {
                title,
                for_label,
                worktree,
                around,
                on_pick,
                on_cancel,
                cwd: String::new(),
                list: None,
                loading: true,
                visible: Vec::new(),
                sel: None,
                back: Vec::new(),
                fwd: Vec::new(),
                show_hidden: false,
                filter,
                query: String::new(),
                places: None,
                slots: Vec::new(),
                assign: None,
                git: HashMap::new(),
                wt_ok: host(cx).worktrees(),
                account: None,
                account_picked: false,
                menu: None,
                scroll: UniformListScrollHandle::new(),
                requests: 0,
                asking: None,
                opened: Instant::now(),
                closing: None,
                listed: Instant::now(),
                tiled: None,
                flash: None,
                hot: None,
                pops: [(0.0, Instant::now()); 14],
                moved: Instant::now(),
                tick: None,
                _sub: sub,
            }
        });
        let h = host(cx);
        let recents = h.recent_folders(30, cx);
        this.update(cx, |p, cx| {
            p.go(start, None, window, cx);
            if p.around {
                cx.spawn_in(window, async move |this, cx| {
                    let slots = cx.background_spawn(async { slots::load(Set::Around) }).await;
                    let _ = this.update(cx, |p, cx| {
                        p.slots = slots;
                        p.tiled = Some(Instant::now());
                        cx.notify();
                    });
                })
                .detach();
            }
            cx.spawn_in(window, async move |this, cx| {
                let found = cx.background_spawn(async move { places::places(recents) }).await;
                let _ = this.update(cx, |p, cx| {
                    p.places = Some(found);
                    cx.notify();
                });
            })
            .detach();
        });
        let focus = this.read(cx).filter.read(cx).focus_handle(cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        this
    }

    /// Opens `target` (None for how: a new place; Some("back") / Some("fwd") move through the history).
    fn go(&mut self, target: String, how: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        self.requests += 1;
        let request = self.requests;
        self.loading = true;
        cx.notify();
        let prev = self.cwd.clone();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async move { places::list(&target) }).await;
            let _ = this.update_in(cx, |p, window, cx| {
                if p.requests != request {
                    return;
                }
                if !prev.is_empty() {
                    match how {
                        Some("back") => p.fwd.push(prev),
                        Some("fwd") => p.back.push(prev),
                        _ => {
                            p.back.push(prev);
                            p.fwd.clear();
                        }
                    }
                }
                p.cwd = found.path.clone();
                p.list = Some(found);
                p.loading = false;
                p.listed = Instant::now();
                p.sel = None;
                p.query.clear();
                p.filter.update(cx, |f, cx| f.set_value("", window, cx));
                p.refilter();
                p.ask_git(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn refilter(&mut self) {
        let Some(l) = &self.list else { return };
        self.visible = l.entries.iter().enumerate().filter(|(_, e)| (self.show_hidden || !e.hidden) && (self.query.is_empty() || e.name.to_lowercase().contains(&self.query))).map(|(i, _)| i).collect();
    }

    fn entry(&self, v: usize) -> Option<&Entry> {
        self.list.as_ref()?.entries.get(*self.visible.get(v)?)
    }

    /// The folder the buttons act on: the selected one, else the one shown.
    fn target(&self) -> String {
        self.sel.and_then(|v| self.entry(v)).map_or_else(|| self.cwd.clone(), |e| e.path.clone())
    }

    fn select(&mut self, v: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sel = Some(v);
        self.scroll.scroll_to_item(v, ScrollStrategy::Nearest);
        self.ask_git(window, cx);
        cx.notify();
    }

    fn up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.list.as_ref().and_then(|l| l.parent.clone()) {
            self.go(parent, None, window, cx);
        }
    }

    /// What the bottom bar says of the folder (a branch, who works there, the account), asked 80 ms after the selection stops moving.
    fn ask_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moved = Instant::now();
        let path = self.target();
        if let Some(g) = self.git.get(&path) {
            if !self.account_picked {
                self.account = g.account.clone();
            }
            return;
        }
        if self.assign.is_some() {
            return;
        }
        let ais = host(cx).ais();
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            let dir = path.clone();
            let (info, mut who, account) = cx
                .background_spawn(async move {
                    let info = orbiterm_git::worktrees::info(&dir);
                    let who = ais.map(|ais| if info.is_some() { ais(&dir) } else { Vec::new() });
                    (info, who, ClaudeAccounts::multiple().then(|| ClaudeAccounts::for_new_terminal(Some(&dir)).id))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                if who.is_none() && info.is_some() {
                    who = Some(host(cx).ais_in(&path));
                }
                if p.git.len() > 300 {
                    p.git.clear();
                }
                if !p.account_picked {
                    p.account = account.clone();
                }
                p.git.insert(path, Git { repo: info.is_some(), branch: info.map(|i| i.branch).unwrap_or_default(), ais: who.unwrap_or_default(), account });
                cx.notify();
            });
        }));
    }

    /// It goes dark like an old screen, then the sheet goes and `then` runs (what comes next takes the keyboard after it).
    fn leave(&mut self, then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing.is_some() {
            return;
        }
        self.closing = Some(Instant::now());
        self.menu = None;
        cx.notify();
        let wait = if cx.reduce_motion() { 0 } else { OFF as u64 - 20 };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                layer::close_sheet(window, cx);
                then(this, window, cx);
            });
        })
        .detach();
    }

    fn cancel(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !force && self.assign.is_some() {
            return self.end_assign(cx);
        }
        self.leave(
            |this, window, cx| {
                if let Some(f) = this.on_cancel.take() {
                    f(window, cx);
                }
            },
            window,
            cx,
        );
    }

    fn pick_dir(&mut self, dir: String, meta: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(move |this, window, cx| this.picked(dir, meta, window, cx), window, cx);
    }

    fn picked(&mut self, dir: String, meta: bool, window: &mut Window, cx: &mut Context<Self>) {
        let account = if meta { self.account.clone() } else { None };
        if let Some(a) = &account {
            // Leaving the chip on what the folder would get anyway is no pick; another account is.
            let rule = self.git.get(&dir).and_then(|g| g.account.clone()).unwrap_or_else(|| ClaudeAccounts::for_new_terminal(Some(&dir)).id);
            if *a != rule {
                ClaudeAccounts::picked(a, Some(&dir));
            }
        }
        if let Some(f) = self.on_pick.take() {
            return f(dir, window, cx);
        }
        let told = meta && self.git.get(&dir).is_some_and(|g| g.repo && !g.ais.is_empty());
        host(cx).new_terminal(&dir, account.as_deref(), told, window, cx);
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cwd.is_empty() {
            return;
        }
        if self.assign.is_some() {
            return self.save_assign(window, cx);
        }
        let dir = self.target();
        self.pick_dir(dir, true, window, cx);
    }

    fn open_worktree(&mut self, dir: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.assign.is_some() || !self.wt_ok || self.closing.is_some() {
            return;
        }
        let from = dir.unwrap_or_else(|| self.target());
        if !self.git.get(&from).is_some_and(|g| g.repo) && !self.slots.iter().flatten().any(|s| s.dir == from && s.git) {
            return;
        }
        // The name sheet lies over the picker: left, the picker is there again; done, the app calls `close_picker`.
        host(cx).new_worktree(&from, self.account.as_deref(), window, cx);
    }

    // ---------- the places round the window ----------

    fn tile_click(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.slots.get(i).cloned().flatten() {
            Some(s) => self.pick_dir(s.dir, false, window, cx),
            None if self.assign == Some(i) => self.end_assign(cx),
            None => self.start_assign(i, None, window, cx),
        }
    }

    /// Filling place `i`: the picker's own choice goes into it.
    fn start_assign(&mut self, i: usize, dir: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.assign = Some(i);
        match dir {
            Some(d) => self.go(d, None, window, cx),
            None => cx.notify(),
        }
    }

    fn end_assign(&mut self, cx: &mut Context<Self>) {
        self.assign = None;
        cx.notify();
    }

    fn save_slot(&mut self, i: usize, slot: Option<Slot>, window: &mut Window, cx: &mut Context<Self>) {
        let name = slot.as_ref().map(|s| s.name.clone());
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { slots::save(Set::Around, i, slot) }).await;
            let _ = this.update(cx, |p, cx| match done {
                Ok(list) => {
                    p.slots = list;
                    if let Some(name) = name {
                        p.assign = None;
                        p.flash = Some((i, Instant::now()));
                        layer::toast(tp("picker.saved", &[("n", &(i + 1).to_string()), ("name", &name)]), cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    tracing::warn!("picker-shortcuts.json: {e:#}");
                    layer::toast_error(tp("picker.saveFailed", &[("error", &t("common.error.generic"))]), cx);
                }
            });
        })
        .detach();
    }

    fn save_assign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.assign {
            let dir = self.target();
            self.save_slot(i, Some(Slot::new(&dir)), window, cx);
        }
    }

    fn tile_menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.slots.get(i).cloned().flatten() else { return };
        let this = cx.weak_entity();
        let go = |f: fn(&mut Picker, usize, &mut Window, &mut Context<Picker>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |p, cx| f(p, i, window, cx));
            }
        };
        let mut items = vec![Item::Off(s.display.clone().into()), Item::new(t("picker.menu.terminal"), go(|p, i, window, cx| p.tile_click(i, window, cx)))];
        if s.git && !s.missing && self.wt_ok {
            items.push(Item::new(t("picker.menu.worktree"), go(|p, i, window, cx| {
                let dir = p.slots[i].as_ref().map(|s| s.dir.clone());
                p.open_worktree(dir, window, cx);
            })));
        }
        items.push(Item::new(t("picker.menu.change"), go(|p, i, window, cx| {
            let dir = p.slots[i].as_ref().map(|s| s.dir.clone());
            p.start_assign(i, dir, window, cx);
        })));
        items.push(Item::danger(tp("picker.menu.remove", &[("n", &(i + 1).to_string())]), go(|p, i, window, cx| p.save_slot(i, None, window, cx))));
        self.open_menu(items, at, window, cx);
    }

    fn open_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            let focus = this.filter.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    fn account_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let items = ClaudeAccounts::all()
            .into_iter()
            .map(|a| {
                let (this, id) = (this.clone(), a.id.clone());
                Item::choice(format!("{}  {}", a.initial, a.label), "", self.account.as_deref() == Some(a.id.as_str()), move |_, cx| {
                    let _ = this.update(cx, |p, cx| {
                        p.account = Some(id.clone());
                        p.account_picked = true;
                        cx.notify();
                    });
                })
            })
            .collect();
        self.open_menu(items, at, window, cx);
    }
}

fn since(ms: f64) -> String {
    let s = ((now_ms() - ms) / 1000.0).max(0.0);
    let n = |x: f64| (x as i64).to_string();
    if s < 60.0 {
        t("common.time.now")
    } else if s < 3600.0 {
        tp("common.time.min", &[("count", &n(s / 60.0))])
    } else if s < 86400.0 {
        tp("common.time.hour", &[("count", &n(s / 3600.0))])
    } else if s < 86400.0 * 30.0 {
        tp("common.time.day", &[("count", &n(s / 86400.0))])
    } else {
        tp("picker.time.month", &[("count", &n(s / (86400.0 * 30.0)))])
    }
}

/// The path cut from its left, so the folder's own name always shows.
fn tail(path: &str, keep: usize) -> String {
    let n = path.chars().count();
    if n <= keep { path.to_owned() } else { format!("…{}", path.chars().skip(n - keep + 1).collect::<String>()) }
}

fn glyph(icon: Option<&str>) -> &'static str {
    match icon {
        Some("home") => "⌂",
        Some("desktop") => "▭",
        Some("doc") => "▤",
        Some("down") => "⇣",
        Some("code") => "⌥",
        _ => "▸",
    }
}

fn tild(path: &str) -> String {
    paths::tilde(Path::new(path))
}

/// The folder a shown path is in: "~/Repos" for "~/Repos/app", "/" for "/app", a drive's root as "C:\".
fn parent(shown: &str) -> String {
    match shown.rfind(if cfg!(windows) { &['/', '\\'][..] } else { &['/'][..] }) {
        Some(0) => shown[..1].to_owned(),
        Some(2) if cfg!(windows) && shown.as_bytes()[1] == b':' => shown[..3].to_owned(),
        Some(i) => shown[..i].to_owned(),
        None => shown.to_owned(),
    }
}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.filter.read(cx).focus_handle(cx)
    }
}

const TILE_W: f32 = 150.0;
const TILE_H: f32 = 96.0;

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let (w, h) = if self.around { ((860.0f32).min(vw - 2.0 * (TILE_W + 26.0) - 48.0), (540.0f32).min(vh - 2.0 * (TILE_H + 22.0) - 48.0)) } else { ((900.0f32).min(vw * 0.92), (580.0f32).min(vh * 0.84)) };
        let (w, h) = (w.max(520.0), h.max(320.0));
        let calm = cx.reduce_motion();
        let ms = |i: Instant| i.elapsed().as_secs_f32() * 1000.0;
        let quick = ms(self.opened) < ON
            || self.closing.is_some()
            || ms(self.listed) < 520.0
            || self.tiled.is_some_and(|i| ms(i) < 160.0 + 13.0 * 32.0 + TILE_IN)
            || self.flash.is_some_and(|f| ms(f.1) < FLASH)
            || self.pops.iter().any(|p| ms(p.1) < HOT);
        if quick {
            window.request_animation_frame();
        } else if !calm && window.is_window_active() && self.moved.elapsed() < LIVELY {
            self.tick = Some(slowly(cx));
        }
        let window_el = self.window_panel(w, h, calm, cx);
        let tiles = |from: usize, n: usize, side: Side, cx: &mut Context<Self>| {
            let col = matches!(side, Side::Left | Side::Right);
            div().flex().when(col, |d| d.flex_col()).gap(px(18.0)).items_center().justify_center().children((from..from + n).map(|i| self.tile(i, side, calm, cx)))
        };
        let body = if self.around {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(22.0))
                .child(tiles(0, 4, Side::Top, cx).h(px(TILE_H)))
                .child(div().flex().items_center().gap(px(26.0)).child(tiles(11, 3, Side::Left, cx).w(px(TILE_W)).flex_none()).child(window_el).child(tiles(4, 3, Side::Right, cx).w(px(TILE_W)).flex_none()))
                .child(tiles(7, 4, Side::Bottom, cx).h(px(TILE_H)))
                .into_any_element()
        } else {
            window_el.into_any_element()
        };
        let focus = self.filter.read(cx).focus_handle(cx);
        let dim = 0.32 * part(self.opened, 0.0, 200.0) * (1.0 - self.closing.map_or(0.0, |c| part(c, 200.0, 250.0)));
        div()
            .id("picker")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .absolute()
            .inset_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(dim))
            .font_family(mono())
            .text_size(em(1.0))
            .text_color(c("txt"))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                // While it rests, a move sets the border turning again.
                if this.moved.elapsed() > LIVELY / 2 {
                    this.moved = Instant::now();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                if this.menu.is_none() {
                    this.cancel(false, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .track_focus(&focus)
            .child(body)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

#[derive(Clone, Copy)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// Away from the window: up for the places above it.
    fn out(self) -> (f32, f32) {
        match self {
            Side::Top => (0.0, -1.0),
            Side::Right => (1.0, 0.0),
            Side::Bottom => (0.0, 1.0),
            Side::Left => (-1.0, 0.0),
        }
    }
}

/// An old screen going on or off (crt-on, crt-off in chat.css): a dot, a line, the picture. Width, height, how white, how seen.
fn crt(x: f32, off: bool) -> (f32, f32, f32, f32) {
    type Key = (f32, [f32; 4]);
    const ON_KEYS: [Key; 6] = [(0.0, [0.003, 0.003, 1.0, 0.4]), (0.1, [0.03, 0.003, 1.0, 1.0]), (0.36, [1.0, 0.006, 0.85, 1.0]), (0.62, [1.0, 1.0, 0.3, 1.0]), (0.78, [1.0, 0.988, 0.08, 1.0]), (1.0, [1.0, 1.0, 0.0, 1.0])];
    const OFF_KEYS: [Key; 4] = [(0.0, [1.0, 1.0, 0.0, 1.0]), (0.38, [1.0, 0.006, 0.8, 1.0]), (0.7, [0.004, 0.004, 1.0, 1.0]), (1.0, [0.0, 0.002, 1.0, 0.0])];
    let keys: &[Key] = if off { &OFF_KEYS } else { &ON_KEYS };
    let i = keys.windows(2).position(|k| x <= k[1].0).unwrap_or(keys.len() - 2);
    let (a, b) = (keys[i], keys[i + 1]);
    let f = (x - a.0) / (b.0 - a.0);
    let f = if off { bezier(0.55, 0.0, 0.85, 0.4, f) } else { bezier(0.2, 0.75, 0.25, 1.0, f) };
    let at = |n: usize| mix(a.1[n], b.1[n], f);
    (at(0), at(1), at(2), at(3))
}

/// The window's edge: accent, amber, cyan and back round it, turned by `turn`.
fn edge(turn: f32) -> impl IntoElement {
    const PARTS: usize = 72;
    let colors = [c("accent"), c("amber"), c("cyan"), c("accent")];
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (r, w, h) = (11.0, f32::from(b.size.width) - 2.0, f32::from(b.size.height) - 2.0);
            let (straight_w, straight_h, bend) = (w - 2.0 * r, h - 2.0 * r, std::f32::consts::FRAC_PI_2 * r);
            let round = 2.0 * (straight_w + straight_h) + 4.0 * bend;
            // The point `d` along the edge, from the end of the top left corner clockwise.
            let along = |d: f32| {
                let mut d = d.rem_euclid(round);
                let sides = [(straight_w, r, 0.0, 1.0, 0.0), (straight_h, w, r, 0.0, 1.0), (straight_w, w - r, h, -1.0, 0.0), (straight_h, 0.0, h - r, 0.0, -1.0)];
                let corners = [(w - r, r, -90.0f32), (w - r, h - r, 0.0), (r, h - r, 90.0), (r, r, 180.0)];
                for i in 0..4 {
                    let (long, x, y, dx, dy) = sides[i];
                    if d <= long {
                        return point(px(x + dx * d), px(y + dy * d));
                    }
                    d -= long;
                    if d <= bend {
                        let (cx, cy, a) = corners[i];
                        let a = a.to_radians() + d / r;
                        return point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                    }
                    d -= bend;
                }
                point(px(r), px(0.0))
            };
            let from = b.origin + point(px(1.0), px(1.0));
            let mid = point(px(w / 2.0), px(h / 2.0));
            for i in 0..PARTS {
                let at = |f: f32| along(round * f / PARTS as f32);
                let m = at(i as f32 + 0.5) - mid;
                let angle = (f32::from(m.y).atan2(f32::from(m.x)) / std::f32::consts::TAU + 0.25 - turn).rem_euclid(1.0) * 3.0;
                let k = (angle as usize).min(2);
                let color = colors[k].blend(colors[k + 1].opacity(angle - k as f32));
                let mut line = PathBuilder::stroke(px(2.0));
                line.move_to(from + at(i as f32));
                for step in 1..=4 {
                    line.line_to(from + at(i as f32 + step as f32 / 4.0 + if step == 4 { 0.02 } else { 0.0 }));
                }
                if let Ok(p) = line.build() {
                    window.paint_path(p, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl Picker {
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.closing.is_some() {
            return;
        }
        let m = ev.keystroke.modifiers;
        let n = self.visible.len();
        let cmd = m.platform || m.control;
        match ev.keystroke.key.as_str() {
            "escape" => self.cancel(false, window, cx),
            "down" if cmd => {
                if let Some(e) = self.sel.and_then(|v| self.entry(v)) {
                    let p = e.path.clone();
                    self.go(p, None, window, cx);
                }
            }
            "down" if n > 0 => self.select(self.sel.map_or(0, |s| (s + 1).min(n - 1)), window, cx),
            "up" if cmd => self.up(window, cx),
            "up" if n > 0 => self.select(self.sel.map_or(0, |s| s.saturating_sub(1)), window, cx),
            "right" if self.sel.is_some() => {
                if let Some(p) = self.sel.and_then(|v| self.entry(v)).map(|e| e.path.clone()) {
                    self.go(p, None, window, cx);
                }
            }
            "left" if self.query.is_empty() => self.up(window, cx),
            "enter" => {
                if m.alt || (self.worktree && self.assign.is_none()) {
                    self.open_worktree(None, window, cx);
                } else {
                    self.choose(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn tile(&self, i: usize, side: Side, calm: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let slot = self.slots.get(i).cloned().flatten();
        let assigning = self.assign == Some(i);
        let dim = self.assign.is_some() && !assigning;
        // It flies out of the window as that opens, back into it as it closes, and leans out under the pointer.
        let hot = self.hot == Some(i) && self.closing.is_none();
        let come = self.tiled.map_or(0.0, |s| bezier(0.2, 0.9, 0.3, 1.2, part(s, if calm { 0.0 } else { (160.0 + i as f32 * 32.0 - (s - self.opened).as_secs_f32() * 1000.0).max(0.0) }, TILE_IN)));
        let gone = self.closing.map_or(0.0, |s| into(part(s, 0.0, TILE_OUT)));
        let (from, since) = self.pops[i];
        let pop = mix(from, if hot { 6.0 } else { 0.0 }, bezier(0.2, 0.9, 0.3, 1.3, part(since, 0.0, HOT)));
        let reach = if calm { 0.0 } else { pop - 46.0 * (1.0 - come) - 27.6 * gone };
        let (dx, dy) = side.out();
        let flash = self.flash.filter(|f| f.0 == i).map_or(0.0, |f| 1.0 - out(part(f.1, 0.0, FLASH)));
        let glow = if !assigning { 0.0 } else if calm { 0.5 } else { 0.5 - 0.5 * (self.opened.elapsed().as_secs_f32() / 1.2 * std::f32::consts::TAU).cos() };
        let shade = |color: Hsla, dy: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        let shadows = if assigning {
            vec![shade(ca("accent-soft", mix(0.35, 0.8, glow)), 0.0, mix(14.0, 32.0, glow)), shade(black().opacity(0.55), 12.0, 30.0)]
        } else {
            vec![shade(black().opacity(0.55), 12.0, 30.0), shade(ca("accent", if hot { 0.45 } else { 0.16 }), 0.0, if hot { 26.0 } else { 16.0 })]
        };
        let mut tile = div()
            .id(("tile", i))
            .role(Role::Button)
            .tab_index(0)
            .relative()
            .left(px(dx * reach))
            .top(px(dy * reach))
            .shadow(shadows)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                for at in [this.hot, Some(i)].into_iter().flatten() {
                    let (from, since) = this.pops[at];
                    let now = mix(from, if this.hot == Some(at) { 6.0 } else { 0.0 }, part(since, 0.0, HOT));
                    this.pops[at] = (now, Instant::now());
                }
                this.hot = if *over { Some(i) } else { this.hot.filter(|h| *h != i) };
                this.moved = Instant::now();
                cx.notify();
            }))
            .w(px(TILE_W))
            .h(px(TILE_H))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .px(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .cursor_pointer()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(come.min(1.0) * (1.0 - gone) * if dim { 0.55 } else { 1.0 })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.tile_click(i, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.tile_menu(i, ev.position, window, cx);
            }))
            .child(div().absolute().top(px(6.0)).left(px(9.0)).text_size(px(8.5)).text_color(c("dim")).child((i + 1).to_string()));
        tile = match &slot {
            Some(s) => {
                let seen = |d: Div| d.opacity(if s.missing { 0.4 } else { 1.0 });
                tile.border_color(ca("accent", 0.55).blend(c("hi").opacity(flash)))
                    .bg(ca("panel", 0.94).blend(ca("accent", 0.85 * flash)))
                    .hover(|d| d.border_color(c("accent-soft")).bg(ca("accent", 0.3)))
                    .aria_label(s.display.clone())
                    .tooltip(orbiterm_ui::tip(format!("{}{}", s.display, if s.missing { t("picker.tile.missing") } else { String::new() })))
                    .child(
                        seen(div())
                            .relative()
                            .size(px(30.0))
                            .child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.18)).size(px(30.0)))
                            .child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, c(if hot { "hi" } else { "accent" })).size(px(30.0))))
                            .child(div().absolute().inset_0().flex().items_center().justify_center().pt(px(5.0)).text_size(px(6.5)).font_weight(FontWeight::BOLD).text_color(c("accent-soft")).child(">_")),
                    )
                    .child(seen(one_line(s.name.clone())).max_w_full().text_color(c("txt")))
                    .child(seen(one_line(parent(&s.display))).max_w_full().text_size(px(9.0)).font_weight(FontWeight::NORMAL).text_color(c("dim")))
            }
            None => tile
                .when(!assigning && !hot, |d| d.border_dashed())
                .border_color(if assigning { c("accent-soft") } else { ca("accent", 0.45) })
                .bg(if assigning { ca("accent", 0.18) } else { ca("panel", 0.84) })
                .hover(|d| d.bg(ca("accent", 0.16)))
                .aria_label(tp("picker.tile.tip", &[("n", &(i + 1).to_string())]))
                .tooltip(orbiterm_ui::tip(tp("picker.tile.tip", &[("n", &(i + 1).to_string())])))
                .child(icon(crate::icons::PLUS_RING, 0.0, c("accent")).size(px(26.0)))
                .child(div().text_color(if assigning || hot { c("hi") } else { c("dim") }).child(t(if assigning { "picker.tile.pick" } else { "picker.tile.add" }))),
        };
        tile
    }

    fn window_panel(&mut self, w: f32, h: f32, calm: bool, cx: &mut Context<Self>) -> Div {
        let assign = self.assign;
        let label = if let Some(i) = assign { tp("picker.assign.for", &[("n", &(i + 1).to_string())]) } else { self.for_label.clone() };
        let turned = |seconds: f32| if calm { 0.0 } else { (self.opened.elapsed().as_secs_f32() / seconds).fract() };
        let light = |color: u32| div().size(px(12.0)).rounded_full().bg(rgb(color));
        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.0))
            .h(px(34.0))
            .px(px(14.0))
            .bg(ca("accent", 0.1))
            .child(
                div()
                    .flex()
                    .gap(px(7.0))
                    .mr(px(4.0))
                    .child(light(0xff5f57).id("pk-close").cursor_pointer().aria_label(t("common.cancel")).tooltip(orbiterm_ui::tip(t("common.cancel"))).on_click(cx.listener(|this, _, window, cx| this.cancel(true, window, cx))))
                    .child(light(0xffbd2e))
                    .child(light(0x28c840)),
            )
            .child(hexagon(turned(6.0)))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(spaced(&self.title, 0.14, em(1.0))))
            .child(div().text_color(c("accent-soft")).child(label));

        let flat = |id: &'static str, text: &'static str, on: bool, label: String| {
            let b = div().id(id).flex().items_center().justify_center().w(px(26.0)).h(px(24.0)).border_1().border_color(ca("accent", 0.35)).aria_label(label).child(text);
            if on { b.cursor_pointer().hover(|d| d.border_color(c("accent")).text_color(c("hi"))) } else { b.opacity(0.3) }
        };
        let cmd = if cfg!(windows) { "Ctrl+↑" } else { "⌘↑" };
        let parent = self.list.as_ref().is_some_and(|l| l.parent.is_some());
        let turn = turned(5.0);
        let crumbs = self.crumbs(&tild(&self.cwd), &paths::home().to_string_lossy(), cx);
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(36.0))
            .px(px(12.0))
            .border_y_1()
            .border_color(ca("accent", 0.25))
            .bg(black().opacity(0.25))
            .child(flat("pk-back", "‹", !self.back.is_empty(), t("common.back")).when(!self.back.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.back.pop() {
                    this.go(p, Some("back"), window, cx);
                }
            }))))
            .child(flat("pk-fwd", "›", !self.fwd.is_empty(), t("picker.forward")).when(!self.fwd.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.fwd.pop() {
                    this.go(p, Some("fwd"), window, cx);
                }
            }))))
            .child(flat("pk-up", "↑", parent, tp("picker.up.title", &[("key", cmd)])).when(parent, |d| d.on_click(cx.listener(|this, _, window, cx| this.up(window, cx)))))
            .child(div().flex().flex_1().min_w_0().items_center().overflow_hidden().whitespace_nowrap().children(crumbs))
            .child(div().w(px(170.0)).h(px(24.0)).px(px(8.0)).flex().items_center().border_1().border_color(ca("accent", 0.3)).bg(black().opacity(0.35)).text_color(c("hi")).child(div().flex_1().child(Input::new(&self.filter))))
            .child(
                div()
                    .id("pk-hidden")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .cursor_pointer()
                    .text_color(c("dim"))
                    .aria_label(t("picker.hidden"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_hidden = !this.show_hidden;
                        this.sel = None;
                        this.refilter();
                        cx.notify();
                    }))
                    .child(div().size(px(12.0)).border_1().border_color(c("accent")).when(self.show_hidden, |d| d.bg(c("accent"))))
                    .child(t("picker.hidden")),
            );

        let side = self.side(cx);
        let list = self.list_el(cx);
        let main = div().flex().flex_1().min_h_0().child(side).child(div().flex_1().min_w_0().child(list));
        let foot = self.foot(cx);
        let (sx, sy, white, seen) = match self.closing {
            _ if calm => (1.0, 1.0, 0.0, 1.0),
            Some(at) => crt(part(at, 0.0, OFF), true),
            None => crt(part(self.opened, 0.0, ON), false),
        };
        let panel = div()
            .id("pk")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .rounded(px(12.0))
            .bg(c("panel"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(title_bar)
            .child(bar)
            .child(main)
            .child(foot);
        // The picture keeps its size; what is seen of it opens from the middle.
        let (cut_x, cut_y) = (w * (1.0 - sx) / 2.0, h * (1.0 - sy) / 2.0);
        let shade = |color: Hsla, dy: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        let shadows = vec![shade(black().opacity(0.6), 30.0, 90.0), shade(if white > 0.0 { ca("accent-soft", mix(0.3, 0.85, white)) } else { ca("accent", 0.3) }, 0.0, 40.0)];
        div().relative().flex_none().w(px(w)).h(px(h)).opacity(seen).child(
            div()
                .absolute()
                .left(px(cut_x))
                .top(px(cut_y))
                .w(px(w * sx))
                .h(px(h * sy))
                .rounded(px(12.0))
                .shadow(shadows)
                .child(
                    div()
                        .size_full()
                        .relative()
                        .overflow_hidden()
                        .child(div().absolute().left(px(-cut_x)).top(px(-cut_y)).w(px(w)).h(px(h)).child(panel).child(edge(turn)))
                        .when(white > 0.0, |d| d.child(div().absolute().inset_0().bg(gpui::white().opacity(white)))),
                ),
        )
    }

    fn crumbs(&self, shown: &str, home: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let win = cfg!(windows);
        let parts: Vec<&str> = if win { shown.split(['/', '\\']).filter(|p| !p.is_empty()).collect() } else { shown.split('/').enumerate().filter(|(i, p)| !p.is_empty() || *i == 0).map(|(_, p)| p).collect() };
        let mut acc = String::new();
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.iter().enumerate() {
            if i == 0 && *part == "~" {
                acc = home.to_owned();
            } else if win {
                acc = if i > 0 { format!("{}{}{part}", acc.trim_end_matches('\\'), '\\') } else { format!("{part}\\") };
            } else {
                acc = format!("{}/{part}", if acc == "/" { "" } else { &acc });
            }
            if i > 0 {
                out.push(div().text_color(c("dim")).child("›").into_any_element());
            }
            let target = if i == 0 && part.is_empty() { "/".to_owned() } else { acc.clone() };
            out.push(
                div()
                    .id(("crumb", i))
                    .px(px(5.0))
                    .py(px(2.0))
                    .cursor_pointer()
                    .text_color(if i == last { c("accent") } else { c("dim") })
                    .when(i == last, |d| d.font_weight(FontWeight::BOLD))
                    .hover(|d| d.text_color(c("hi")).bg(ca("accent", 0.12)))
                    .on_click(cx.listener(move |this, _, window, cx| this.go(target.clone(), None, window, cx)))
                    .child(if part.is_empty() { "/".to_owned() } else { (*part).to_owned() })
                    .into_any_element(),
            );
        }
        out
    }

    fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let head = |text: String| div().mx(px(8.0)).mt(px(10.0)).mb(px(4.0)).text_color(c("accent")).text_size(em(0.82)).font_weight(FontWeight::BOLD).child(text);
        let row = |id: (&'static str, usize), p: &Place, glyph: &str, sub: Option<String>, cx: &mut Context<Self>| {
            let path = p.path.clone();
            let on = p.path == self.cwd;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .overflow_hidden()
                .text_color(if on { c("hi") } else { c("txt") })
                .when(on, |d| d.bg(ca("accent", 0.2)))
                .hover(|d| d.bg(ca("accent", 0.1)))
                .tooltip(orbiterm_ui::tip(tild(&p.path)))
                .aria_label(p.name.clone())
                .on_click(cx.listener(move |this, _, window, cx| this.go(path.clone(), None, window, cx)))
                .child(div().flex_none().w(px(14.0)).text_center().text_color(c("accent")).child(glyph.to_owned()))
                .child(div().flex_1().min_w_0().child(one_line(p.name.clone())).when_some(sub, |d, s| d.child(one_line(s).text_size(em(0.85)).text_color(c("dim")))))
        };
        let mut col = div().id("pk-side").flex().flex_col().w(px(200.0)).flex_none().overflow_y_scroll().px(px(6.0)).py(px(10.0)).border_r_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.12)).child(head(t("picker.favorites")));
        match &self.places {
            Some(pl) => {
                for (i, f) in pl.favorites.iter().enumerate() {
                    col = col.child(row(("fav", i), f, glyph(f.icon), None, cx));
                }
                if !pl.recents.is_empty() {
                    col = col.child(head(t("picker.recent")));
                    for (i, r) in pl.recents.iter().enumerate() {
                        col = col.child(row(("rec", i), r, "✻", Some(format!("{} · {}", parent(&tild(&r.path)), since(r.at))), cx));
                    }
                }
            }
            None => col = col.child(skeleton()).child(skeleton()),
        }
        col
    }

    fn list_el(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.loading && self.list.is_none() {
            return div().p(px(8.0)).child(skeleton()).child(skeleton()).child(skeleton()).into_any_element();
        }
        if let Some(e) = self.list.as_ref().and_then(|l| l.error.clone()) {
            return div().p(px(30.0)).text_center().text_color(c("red")).child(format!("⚠ {e}: {}", tild(&self.cwd))).into_any_element();
        }
        if self.visible.is_empty() {
            let text = if self.query.is_empty() { t("picker.empty.none") } else { tp("picker.empty.filter", &[("q", &self.query)]) };
            return div().p(px(30.0)).text_center().text_color(c("dim")).child(text).into_any_element();
        }
        uniform_list("pk-rows", self.visible.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|v| this.row(v, cx)).collect::<Vec<_>>()))
            .track_scroll(&self.scroll)
            .size_full()
            .px(px(8.0))
            .py(px(6.0))
            .opacity(if self.loading { 0.5 } else { 1.0 })
            .into_any_element()
    }

    fn row(&self, v: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.entry(v) else { return div().into_any_element() };
        let on = self.sel == Some(v);
        let badge = |text: String, color: Hsla| div().px(px(5.0)).border_1().border_color(color.opacity(0.5)).text_color(color).text_size(em(0.82)).whitespace_nowrap().child(text);
        let path = e.path.clone();
        let come = if cx.reduce_motion() { 1.0 } else { out(part(self.listed, v.min(18) as f32 * 14.0, 250.0)) };
        div()
            .id(("pk-row", v))
            .role(Role::ListItem)
            .aria_label(e.name.clone())
            .relative()
            .w_full()
            .top(px(5.0 * (1.0 - come)))
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(30.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .opacity(come * if e.hidden { 0.55 } else { 1.0 })
            .when(on, |d| d.bg(ca("accent", 0.22)).border_l_4().border_color(c("accent")))
            .hover(|d| d.bg(ca("accent", 0.08)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if ev.click_count() >= 2 {
                    this.go(path.clone(), None, window, cx);
                } else {
                    this.select(v, window, cx);
                }
            }))
            .child(div().relative().size(px(22.0)).flex_none().child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.2)).size(px(22.0))).child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, if on { c("accent-pale") } else { c("accent") }).size(px(22.0)))))
            .child(one_line(e.name.clone()).flex_1().text_color(c("hi")))
            .child(
                div()
                    .flex()
                    .gap(px(5.0))
                    .when(e.worktree, |d| d.child(badge(t("picker.badge.worktree"), c("amber"))))
                    .when(e.git && !e.worktree, |d| d.child(badge(t("picker.badge.git"), c("green"))))
                    .when(e.claude, |d| d.child(badge(t("picker.badge.claude"), c("accent-soft")))),
            )
            .child(div().w(px(70.0)).flex_none().text_right().text_color(c("dim")).child(if e.modified > 0.0 { since(e.modified) } else { String::new() }))
            .into_any_element()
    }

    fn foot(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let target = self.target();
        let assign = self.assign;
        let label = if let Some(i) = assign { tp("picker.foot.assign", &[("n", &(i + 1).to_string())]) } else if self.worktree { t("picker.foot.worktree") } else { t("picker.foot.terminal") };
        let git = if assign.is_some() { None } else { self.git.get(&target) };
        let working = git.filter(|g| g.repo && !g.ais.is_empty()).map(|g| {
            let who = match g.ais.len() {
                1 => g.ais[0].clone(),
                2 => tp("picker.who.two", &[("a", &g.ais[0]), ("b", &g.ais[1])]),
                n => tp("picker.who.many", &[("count", &n.to_string())]),
            };
            tp(if g.ais.len() > 1 { "picker.working.many" } else { "picker.working.one" }, &[("who", &who)])
        });
        let repo = git.is_some_and(|g| g.repo);
        let wt_main = self.worktree && self.wt_ok;
        let account = self.account.as_ref().filter(|_| assign.is_none() && ClaudeAccounts::multiple()).and_then(|id| ClaudeAccounts::account(Some(id)));
        let key = if cfg!(windows) { "Alt+↩" } else { "⌥↩" };

        let mut sel = div().flex().flex_1().min_w_0().gap(em(0.45)).overflow_hidden().whitespace_nowrap().text_color(c("accent-soft")).child(div().flex_none().text_color(c("dim")).child(label)).child(one_line(tail(&tild(&target), 70)));
        if let Some(g) = git {
            sel = sel.child(if g.repo { div().flex_none().text_color(c("txt3")).child(format!("⎇ {}", g.branch)) } else { div().flex_none().text_color(c("dim")).child(t("picker.nogit")) });
        }
        if let Some(w) = working {
            sel = sel.child(div().flex_none().flex().items_center().gap(em(0.4)).text_color(c("txt2")).child("·").child(div().size(px(6.0)).rounded_full().bg(c("accent"))).child(w));
        }
        let chip = account.map(|a| {
            let hue: Vec<f32> = a.hue.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let color = if let [r, g, b] = hue[..] { Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: 1.0 }.into() } else { c("accent") };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .text_color(c("dim"))
                .child("claude")
                .child(
                    div()
                        .id("pk-acct")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(6.0))
                        .h(px(22.0))
                        .rounded_full()
                        .border_1()
                        .border_color(color.opacity(0.6))
                        .cursor_pointer()
                        .text_color(c("hi"))
                        .aria_label(tp("picker.account.label", &[("name", &a.label)]))
                        .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.account_menu(ev.position(), window, cx)))
                        .child(div().flex().items_center().justify_center().size(px(16.0)).rounded_full().bg(color).text_color(c("ink")).text_size(px(10.0)).font_weight(FontWeight::BOLD).child(a.initial.clone()))
                        .child(a.label.clone())
                        .child(div().text_size(px(9.0)).child("▾")),
                )
        });
        let cancel_label = if assign.is_some() { t("common.back") } else { t("common.cancel") };
        let use_label = assign.map_or_else(|| t("picker.use"), |i| tp("picker.assign.save", &[("n", &(i + 1).to_string())]));
        let wt = button("pk-wt", t("picker.worktree.btn"), if wt_main { Look::Main } else { Look::Plain }).h(px(24.0)).tooltip(orbiterm_ui::tip(if repo { tp("picker.worktree.title", &[("key", key)]) } else { t("picker.worktree.only") })).child(icon(crate::icons::BRANCH_SMALL, 0.0, if wt_main { c("ink") } else { c("accent-soft") }).size(px(13.0)));
        let wt = if repo { wt.on_click(cx.listener(|this, _, window, cx| this.open_worktree(None, window, cx))) } else { off(wt) };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(44.0))
            .px(px(14.0))
            .border_t_1()
            .border_color(ca("accent", 0.3))
            .bg(black().opacity(0.3))
            .child(sel)
            .children(chip)
            .child(button("pk-cancel", cancel_label, Look::Plain).h(px(24.0)).on_click(cx.listener(|this, _, window, cx| this.cancel(false, window, cx))))
            .when(self.wt_ok && assign.is_none(), |d| d.child(wt))
            .child(button("pk-use", use_label, if wt_main { Look::Plain } else { Look::Main }).h(px(24.0)).on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))))
    }
}

/// The mark in the title bar, turning.
fn hexagon(turn: f32) -> impl IntoElement {
    let color = c("accent");
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let mut line = PathBuilder::stroke(px(1.2));
            for i in 0..6 {
                let a = (turn + i as f32 / 6.0) * std::f32::consts::TAU;
                let p = b.center() + point(px(5.2 * a.cos()), px(5.2 * a.sin()));
                if i == 0 { line.move_to(p) } else { line.line_to(p) }
            }
            line.close();
            if let Ok(p) = line.build() {
                window.paint_path(p, color);
            }
        },
    )
    .flex_none()
    .size(px(12.0))
}

fn skeleton() -> impl IntoElement {
    div().h(px(30.0)).my(px(2.0)).rounded(px(4.0)).bg(ca("accent", 0.09))
}

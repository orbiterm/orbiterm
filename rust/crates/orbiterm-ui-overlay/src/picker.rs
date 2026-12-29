//! The folder picker (picker.js, picker.css): a Finder-like window for choosing the folder of a new terminal, with the 14
//! saved places round it. Opened to fill a Ring slice, it is the plain window without the places.

use crate::host::host;
use crate::motion::{bezier, into, mix, out, part, slowly};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::folders::tildify;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::places::{self, Entry, Listing, Place, Places};
use orbiterm_model::slots::{self, Set, Shown, Slot};
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_ui::controls::{Look, button, off};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::shape::spaced;
use orbiterm_ui::{c, ca, em, icon, layer, mono, one_line};
use std::collections::HashMap;
use std::time::{Duration, Instant};

mod view;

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
    /// The window's own: keys reach the picker wherever Tab has put the focus, as main's listener is on the whole page.
    root: FocusHandle,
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

/// Whether the window has the folder picker open (a name sheet over it says "Back" where it would say "Cancel").
pub fn picker_open(window: &Window, cx: &App) -> bool {
    current(cx).is_some_and(|(at, _)| at == window.window_handle())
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
                root: cx.focus_handle(),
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
        // The path is the menu's title, cut at the end where main cuts it (about 260 px).
        let shown: String = if s.display.chars().count() > 44 { s.display.chars().take(43).collect::<String>() + "\u{2026}" } else { s.display.clone() };
        let mut items = vec![Item::off(shown.into()), Item::new(t("picker.menu.terminal"), go(|p, i, window, cx| p.tile_click(i, window, cx)))];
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
    tildify(path)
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
        let focus = self.root.clone();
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
            .text_size(cpx(12.0))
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
            .backdrop(3.0, 1.0, px(0.0))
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

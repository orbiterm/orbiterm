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
use orbiterm_ui::crt::OFF;
use orbiterm_ui::glow::glow;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::{ButtonPlace, Item, Menu, Place as MenuPlace};
use orbiterm_ui::shape::{self, spaced};
use orbiterm_ui::{c, ca, icon, layer, mono, one_line, plain_hint};
use std::collections::HashMap;
use std::time::{Duration, Instant};

mod around;
mod foot;
mod lists;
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
const TILE_IN: f32 = 460.0;
const TILE_OUT: f32 = 300.0;
const FLASH: f32 = 1300.0;
const HOT: f32 = 180.0;
/// The border turns this long after the last move of the user's; a picker left open rests.
const LIVELY: Duration = Duration::from_secs(20);

pub struct Picker {
    /// Text keys, not words: the language can change while it is open.
    title: &'static str,
    for_slice: Option<usize>,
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
    /// The language the places' names were made in.
    places_lang: &'static str,
    slots: Vec<Option<Shown>>,
    assign: Option<usize>,
    git: HashMap<String, Git>,
    wt_ok: bool,
    account: Option<String>,
    account_picked: bool,
    menu: Option<(Entity<Menu>, Subscription)>,
    /// Where the account's chip stands, for its menu.
    chip_at: ButtonPlace,
    /// Where its window stands, for the name sheet that hangs in it.
    window_at: ButtonPlace,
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
    if let Some((_, picker)) = current(cx).filter(|(at, _)| *at == window.window_handle()) {
        cx.remove_global::<Current>();
        layer::close_view(picker.entity_id(), window, cx);
    }
}

/// The picker for a new terminal (`Options::worktree`: for a new worktree), with the saved places round it.
pub fn open_picker(options: Options, window: &mut Window, cx: &mut App) {
    let title = if options.worktree { "overlay.worktree.title" } else { "overlay.terminal.title" };
    show(Picker::make(title, None, options.worktree, true, "~/Documents/Repos".into(), None, None, window, cx), window, cx);
}

/// Whether the window has the folder picker open (a name sheet over it says "Back" where it would say "Cancel").
pub fn picker_open(window: &Window, cx: &App) -> bool {
    current(cx).is_some_and(|(at, _)| at == window.window_handle())
}

/// Where the open picker is, under its title bar.
pub fn picker_under(window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    let (_, picker) = current(cx).filter(|(at, _)| *at == window.window_handle())?;
    let at = picker.read(cx).window_at.bounds();
    Some(Bounds::from_corners(at.origin + point(px(0.0), px(view::TITLE)), at.bottom_right()))
}

/// The picker to choose one folder (the Ring's empty slice): `on_pick` gets it, `on_cancel` runs when it is left.
pub fn open_choose(
    slice: usize,
    start: String,
    on_pick: impl FnOnce(String, &mut Window, &mut App) + 'static,
    on_cancel: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let this = Picker::make("picker.title.default", Some(slice), false, false, start, Some(Box::new(on_pick)), Some(Box::new(on_cancel)), window, cx);
    show(this, window, cx);
}

fn show(picker: Entity<Picker>, window: &mut Window, cx: &mut App) {
    crate::ring::clear(window, cx);
    if let Some((at, old)) = current(cx) {
        if at == window.window_handle() {
            // Asked for again while it is open: it stays, with what was looked for in it.
            return window.focus(&old.focus_handle(cx), cx);
        }
        let _ = at.update(cx, |_, window, cx| layer::close_view(old.entity_id(), window, cx));
    }
    cx.set_global(Current(window.window_handle(), picker.downgrade()));
    layer::sheet_bare(picker, window, cx);
}

impl Picker {
    #[allow(clippy::too_many_arguments)]
    fn make(title: &'static str, for_slice: Option<usize>, worktree: bool, around: bool, start: String, on_pick: Option<Pick>, on_cancel: Option<Cancel>, window: &mut Window, cx: &mut App) -> Entity<Picker> {
        let this = cx.new(|cx| {
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("picker.filter.placeholder")));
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
                for_slice,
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
                places_lang: orbiterm_base::i18n::lang(),
                slots: Vec::new(),
                assign: None,
                git: HashMap::new(),
                wt_ok: host(cx).worktrees(),
                account: None,
                account_picked: false,
                menu: None,
                chip_at: ButtonPlace::default(),
                window_at: ButtonPlace::default(),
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
            p.load_places(window, cx);
        });
        // As main: nothing in the window has the keyboard until it is clicked; the keys still reach the picker.
        let focus = this.read(cx).root.clone();
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        this
    }

    /// The usual places and the recent folders; their names are words, so it is done again when the language changes.
    fn load_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = orbiterm_base::i18n::lang();
        self.places_lang = lang;
        let recents = host(cx).recent_folders(12, cx);
        cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async move { places::places(recents()) }).await;
            let _ = this.update(cx, |p, cx| {
                p.places = Some(found);
                p.places_lang = lang;
                cx.notify();
            });
        })
        .detach();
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
                p.scroll.scroll_to_item(0, ScrollStrategy::Top);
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
        let wait = if cx.reduce_motion() { Duration::ZERO } else { OFF - Duration::from_millis(20) };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |this, window, cx| {
                layer::close_view(cx.entity_id(), window, cx);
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

    fn open_menu(&mut self, items: Vec<Item>, at: impl Into<MenuPlace>, look: impl FnOnce(&mut Menu), window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::open(items, at, window, cx);
        menu.update(cx, |menu, _| look(menu));
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            let focus = this.root.clone();
            window.focus(&focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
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

pub(crate) fn shade(color: Hsla, dy: f32, blur: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false }
}

impl Focusable for Picker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root.clone()
    }
}

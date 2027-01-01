//! Orbiterm's settings screens: the Settings page, the Themes page, the shortcuts sheet and the Claude accounts popover.
//!
//! How the app uses it:
//! - `init(cx)` once, after `orbiterm_ui::init`; `set_host(...)` with what only the app can do (see `Host`).
//! - `open_settings`, `open_looks`, `open_themes`, `open_cheatsheet` open the screens; `accounts_popover` is the view for a popover.
//! - The one thing it tells the rest of the app is `Changed` on `bus(cx)` (an entity to subscribe to). Every change also refreshes
//!   the windows at once, so what is open redraws.
//! - `redraw(cx)` when something only the app knows moved: Discord came or went, Viktoria's download went on.
//! - Screens of other crates (account, feedback, restriction) join with `register_pane` and `register_group`.

mod acct_menu;
mod accounts_pop;
mod appearance;
mod archive;
mod cheatsheet;
mod chats;
mod claude;
mod esc_ask;
mod find;
mod fonts;
mod general;
pub mod icons;
mod keys;
pub mod kit;
pub mod layouts;
mod links;
mod notices;
mod page;
mod privacy;
mod themes_page;
mod update;

use gpui::*;
use orbiterm_notes::mcp::Config;
use orbiterm_usage::savers::{Bundled, Savers};
use std::rc::Rc;
use std::sync::Arc;

pub use accounts_pop::AccountsPopover;
pub use cheatsheet::Cheatsheet;
pub use page::SettingsPage;
pub use privacy::{FRIENDS_BOARD, share_tokens_row};
pub use themes_page::ThemesPage;

/// What changed in a setting. Told on `bus(cx)` after it is saved under its preference key.
#[derive(Clone, Debug, PartialEq)]
pub enum Changed {
    /// The theme kept (or shown): the colours and the structure.
    Theme,
    /// The language: every text is read again.
    Language,
    /// The interface font (`uiFont`).
    InterfaceFont,
    /// The interface size (`uiScale`): the window sets its rem size from `look::ui_scale()` when it draws.
    InterfaceSize,
    /// The terminals' font or size, applied already by the `Host`.
    TerminalLook,
    /// A shortcut was set, reset or the wheel's way to open changed: build the keys again from `Shortcuts`.
    Shortcuts,
    /// Any other setting by its preference key (`powerSaveAuto`, `discordPresence`, `shareTokens`, `mcpMode`, `notesAI`, ...), or
    /// by the server's for the two kept with the account (`social.feed`, `social.hitCard`).
    Pref(&'static str),
}

pub struct Bus;
impl EventEmitter<Changed> for Bus {}

struct BusGlobal(Entity<Bus>);
impl Global for BusGlobal {}

/// The entity to subscribe to for `Changed`.
pub fn bus(cx: &mut App) -> Entity<Bus> {
    if let Some(b) = cx.try_global::<BusGlobal>() {
        return b.0.clone();
    }
    let b = cx.new(|_| Bus);
    cx.set_global(BusGlobal(b.clone()));
    b
}

/// Tells the app a setting changed (it is saved already) and redraws every window.
pub fn changed(what: Changed, cx: &mut App) {
    bus(cx).update(cx, |_, cx| cx.emit(what));
    cx.refresh_windows();
}

/// Draws the open settings again: what the `Host` says of Discord or of Viktoria's download moved.
pub fn redraw(cx: &mut App) {
    bus(cx).update(cx, |_, cx| cx.notify());
}

/// Where Viktoria's model download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MascotAsset {
    Missing,
    Downloading { got: u64, total: u64 },
    Failed,
    Ready,
}

/// What only the app can do for the settings. Every method has a harmless default, so a program that only draws needs none.
pub trait Host {
    /// The terminals' font or size changed: the app applies them (`look::apply`), before `Changed::TerminalLook` is told.
    fn terminal_look_changed(&self, _cx: &mut App) {}
    /// The notes server's setup (`orbiterm_notes::mcp::Config`): None where there is no server (Connect buttons are off then).
    fn mcp(&self) -> Option<Arc<Config>> {
        None
    }
    /// The notes server's version for the extension file ("0.40.0").
    fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
    /// The token savers; the default builds one without the bundled programs.
    fn savers(&self) -> Option<Arc<Savers>> {
        None
    }
    /// A terminal with `claude` to sign in the account in (its folder is the account's own).
    fn sign_in(&self, _account: &str, _window: &mut Window, _cx: &mut App) {}
    /// How many chats run on this account now (an account with one running can't be removed).
    fn chats_running(&self, _account: &str, _cx: &App) -> usize {
        0
    }
    /// Notes AI went off, read or write: add or take away the server in the AIs (`orbiterm_notes::ai::sync`).
    fn notes_ai_changed(&self, _cx: &mut App) {}
    /// The Viktoria companion's download: where it is (None: nothing has to be downloaded here), start, cancel, remove it.
    /// Call `redraw` when it moved.
    fn mascot_asset(&self, _cx: &App) -> Option<MascotAsset> {
        None
    }
    fn mascot_get(&self, _cx: &mut App) {}
    fn mascot_cancel(&self, _cx: &mut App) {}
    fn mascot_remove(&self, _cx: &mut App) {}
    /// Discord's presence: None where this build can't show it, else whether Discord is running and connected. Call `redraw` when
    /// that changed.
    fn discord(&self) -> Option<bool> {
        None
    }
    /// Opens the memory clean-up window.
    fn open_cleanup(&self, _window: &mut Window, _cx: &mut App) {}
    /// Opens the What's New sheet.
    fn open_whats_new(&self, _window: &mut Window, _cx: &mut App) {}
    /// Opens Notes with its AI choices ("Notes \u{203a} AI" in the texts).
    fn open_notes_ai(&self, _window: &mut Window, _cx: &mut App) {}
    /// Opens a link in the browser.
    fn open_url(&self, url: &str, cx: &mut App) {
        cx.open_url(url);
    }
}

struct NoHost;
impl Host for NoHost {}

struct HostGlobal(Rc<dyn Host>);
impl Global for HostGlobal {}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(HostGlobal(host));
}

pub(crate) fn host(cx: &App) -> Rc<dyn Host> {
    cx.try_global::<HostGlobal>().map_or_else(|| Rc::new(NoHost) as Rc<dyn Host>, |h| h.0.clone())
}

/// The token savers: the host's, else one that knows no bundled program.
pub(crate) fn savers(cx: &App) -> Arc<Savers> {
    static OWN: std::sync::OnceLock<Arc<Savers>> = std::sync::OnceLock::new();
    host(cx).savers().unwrap_or_else(|| OWN.get_or_init(|| Arc::new(Savers::new(Bundled::default()))).clone())
}

type Make = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// One screen of another crate in Settings: a name in the list at the left and the view at the right.
#[derive(Clone)]
struct Extra {
    key: SharedString,
    title_key: SharedString,
    icon: &'static str,
    make: Make,
}

/// A part another crate puts into a pane of ours.
#[derive(Clone)]
struct Part {
    pane: SharedString,
    order: i32,
    make: Make,
}

#[derive(Default)]
struct Registry {
    panes: Vec<Extra>,
    parts: Vec<Part>,
}

struct RegistryGlobal(Rc<std::cell::RefCell<Registry>>);
impl Global for RegistryGlobal {}

fn registry(cx: &mut App) -> Rc<std::cell::RefCell<Registry>> {
    if let Some(r) = cx.try_global::<RegistryGlobal>() {
        return r.0.clone();
    }
    let r = Rc::new(std::cell::RefCell::new(Registry::default()));
    cx.set_global(RegistryGlobal(r.clone()));
    r
}

pub(crate) fn extras(cx: &App) -> (Vec<Extra>, Vec<Part>) {
    cx.try_global::<RegistryGlobal>().map_or_else(Default::default, |r| {
        let r = r.0.borrow();
        (r.panes.clone(), r.parts.clone())
    })
}

/// Puts a screen in Settings' list: "account" goes first (where it stands today), "feedback" and the like after the built-in ones.
/// `title_key` is the text key of its name, `icon` one of the icons' svg texts, `make` draws it (called once, when it is first shown).
/// A pane of the same key replaces the one before it.
pub fn register_pane(key: &str, title_key: &str, icon: &'static str, make: impl Fn(&mut Window, &mut App) -> AnyView + 'static, cx: &mut App) {
    let reg = registry(cx);
    let mut reg = reg.borrow_mut();
    reg.panes.retain(|p| p.key != key);
    reg.panes.push(Extra { key: key.to_owned().into(), title_key: title_key.to_owned().into(), icon, make: Rc::new(make) });
}

/// Puts a group (a heading and a box of rows) into one of the built-in panes ("appearance", "chats", "claude", "shortcuts",
/// "privacy", "general"). `order` places it among ours, which stand at 10, 20, 30...: 25 is between the second and the third.
pub fn register_group(pane: &str, order: i32, make: impl Fn(&mut Window, &mut App) -> AnyView + 'static, cx: &mut App) {
    let reg = registry(cx);
    reg.borrow_mut().parts.push(Part { pane: pane.to_owned().into(), order, make: Rc::new(make) });
}

/// What this crate needs before its first screen: the fonts of the structural themes and the bus.
pub fn init(cx: &mut App) {
    orbiterm_ui::shape::load_fonts(cx);
    bus(cx);
    registry(cx);
}

/// Opens Settings over the window; `pane` picks the category ("shortcuts"), else the one it was left on.
pub fn open_settings(pane: Option<&str>, window: &mut Window, cx: &mut App) {
    page::open(pane, window, cx);
}

/// Closes Settings, if it is open. Its own doors to a page call this first, else the page comes up behind it.
pub fn close_settings(window: &mut Window, cx: &mut App) {
    page::close(window, cx);
}

/// Whether Settings is open.
pub fn settings_open(cx: &App) -> bool {
    page::is_open(cx)
}

/// Opens the page with the layouts and the themes, on the tab last looked at (the icons' bar has it).
pub fn open_looks(window: &mut Window, cx: &mut App) {
    themes_page::open(window, cx);
}

/// The same page on its themes, with Viktoria over them.
pub fn open_themes(window: &mut Window, cx: &mut App) {
    themes_page::open_themes(window, cx);
}

/// Settings > Claude with the form for one more account open.
pub fn add_claude_account(window: &mut Window, cx: &mut App) {
    page::open_add_account(window, cx);
}

/// Opens the shortcuts sheet over the window (the `?` key, when no text field has the keyboard).
pub fn open_cheatsheet(window: &mut Window, cx: &mut App) {
    cheatsheet::open(window, cx);
}

/// The Claude accounts popover's content: put it in a popover under the top bar's limits and drop it on its `DismissEvent`.
pub fn accounts_popover(window: &mut Window, cx: &mut App) -> Entity<AccountsPopover> {
    cx.new(|cx| AccountsPopover::new(window, cx))
}

/// Opens the update sheet.
pub fn open_update(window: &mut Window, cx: &mut App) {
    update::open(window, cx);
}

/// Whether the update sheet is open.
pub fn update_open(cx: &App) -> bool {
    update::is_open(cx)
}

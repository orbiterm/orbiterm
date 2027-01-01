//! What the layouts ask of the app around them: its tabs, its own screens, and what the user wants done with a chat or a
//! terminal.

use gpui::*;
use std::path::PathBuf;
use std::rc::Rc;

/// One tab of the main window.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    /// A screen's key ("home", "settings"); None: terminals.
    pub page: Option<SharedString>,
    pub title: String,
    /// The terminal that has the keys in it, by its session's name.
    pub terminal: Option<String>,
    pub front: bool,
    /// The dashboard's own tab, which is always there: a layout shows its Home in its place.
    pub home: bool,
}

/// What a screen is to a layout's frame: some get a place of their own in it.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Dashboard,
    Notifications,
    Other,
}

/// One of the app's own screens.
#[derive(Clone)]
pub struct Place {
    pub key: &'static str,
    pub name: String,
    /// Its icon in the app: one of the icon font by its name, or an svg's text.
    pub icon: &'static str,
    /// The number on its corner; 0: none.
    pub badge: usize,
    pub part: Part,
}

pub enum Ask {
    SelectTab(usize),
    /// The tab goes from the screen; what runs in it goes on.
    CloseTab(usize),
    /// A shell in a folder, or an AI's command line there, in a tab of its own.
    NewTab(PathBuf, Option<Vec<String>>),
    /// The app's own way to a new chat: the folder and the AI are picked there.
    NewChat,
    /// A chat by its id: its terminal comes to the front, a saved one starts again.
    OpenChat(String),
    /// A terminal by its session's name.
    ShowTerminal(String),
    /// Asks, then ends a chat with what runs in it.
    EndChat(String),
    EndTerminal(String),
    /// Asks, then deletes a saved chat.
    DeleteChat(String),
    /// The tab in front takes the keys back.
    Keys,
    Place(&'static str),
    Settings,
    CleanUp,
    SourceControl,
}

pub trait Host {
    /// What the tabs show: the terminals with their splits, or a screen.
    fn stage(&self, cx: &App) -> Option<AnyView>;
    fn tabs(&self, cx: &App) -> Vec<Tab>;
    /// The keys are with one of the tabs, or with nothing at all.
    fn holds_keys(&self, window: &Window, cx: &App) -> bool;
    fn ask(&self, ask: Ask, window: &mut Window, cx: &mut App);
    fn places(&self, cx: &mut App) -> Vec<Place>;
    /// The user's own corner: their picture and name, which open the account's menu; the menu itself while it is open.
    fn account(&self, cx: &App) -> Vec<AnyView>;
    /// The button of an update that waits. None: there is none.
    fn update(&self, cx: &App) -> Option<AnyView>;
}

struct Handle(Rc<dyn Host>);
impl Global for Handle {}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(Handle(host));
}

pub(crate) fn host(cx: &App) -> Option<Rc<dyn Host>> {
    cx.try_global::<Handle>().map(|h| h.0.clone())
}

/// Asks the app for something, once what is being drawn or updated is done.
pub(crate) fn ask(ask: Ask, window: &mut Window, cx: &mut App) {
    let Some(host) = host(cx) else { return };
    window.defer(cx, move |window, cx| host.ask(ask, window, cx));
}

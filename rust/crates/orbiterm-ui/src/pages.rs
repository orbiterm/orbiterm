//! The screens that open as tabs beside the terminals: settings, notes, source control, messages…
//!
//! A screen is an entity that draws itself and implements `Page`. `pages::show(key, …)` opens it, or brings its tab to the
//! front when one with that key is open already.

use gpui::prelude::*;
use gpui::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub trait Page: Render + Focusable {
    /// What its tab says.
    fn title(&self, cx: &App) -> SharedString;

    fn icon(&self) -> &'static str;

    /// Unsaved work: a dot on the tab.
    fn dirty(&self, _: &App) -> bool {
        false
    }

    /// The tab is about to close. False keeps it open: the page asks its question itself, and closes with `pages::close`.
    fn may_close(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        true
    }
}

type Closes = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// An open page, whatever its type.
#[derive(Clone)]
pub struct Handle {
    /// What it shows, one tab for each: "settings", "git:/Users/…/repo".
    pub key: SharedString,
    pub view: AnyView,
    pub icon: &'static str,
    title: Rc<dyn Fn(&App) -> SharedString>,
    dirty: Rc<dyn Fn(&App) -> bool>,
    focus: Rc<dyn Fn(&App) -> FocusHandle>,
    may_close: Closes,
}

impl Handle {
    pub fn new<P: Page>(key: impl Into<SharedString>, page: Entity<P>, cx: &App) -> Handle {
        let (t, d, f, c) = (page.clone(), page.clone(), page.clone(), page.clone());
        Handle {
            key: key.into(),
            icon: page.read(cx).icon(),
            title: Rc::new(move |cx| t.read(cx).title(cx)),
            dirty: Rc::new(move |cx| d.read(cx).dirty(cx)),
            focus: Rc::new(move |cx| f.focus_handle(cx)),
            may_close: Rc::new(move |window, cx| c.update(cx, |p, cx| p.may_close(window, cx))),
            view: page.into(),
        }
    }

    pub fn title(&self, cx: &App) -> SharedString {
        (self.title)(cx)
    }

    pub fn dirty(&self, cx: &App) -> bool {
        (self.dirty)(cx)
    }

    pub fn focus(&self, cx: &App) -> FocusHandle {
        (self.focus)(cx)
    }

    pub fn may_close(&self, window: &mut Window, cx: &mut App) -> bool {
        (self.may_close)(window, cx)
    }
}

/// What a screen can ask of the main window around it.
pub trait Frame {
    /// Brings an open page's tab to the front. False: there is none with this key.
    fn show_page(&self, key: &str, window: &mut Window, cx: &mut App) -> bool;
    fn open_page(&self, page: Handle, window: &mut Window, cx: &mut App);
    /// Takes a page's tab away, without a question.
    fn drop_page(&self, key: &str, window: &mut Window, cx: &mut App);
    /// The key of the page in front, if a page is.
    fn front_page(&self, cx: &App) -> Option<SharedString>;
    /// Shows a chat: where it runs, or in a new terminal.
    fn open_chat(&self, id: &str, window: &mut Window, cx: &mut App);
    /// A new terminal in a folder, with a command line in it (`["claude", "--resume", …]`) or only the shell.
    fn open_terminal(&self, cwd: &Path, command: Option<Vec<String>>, window: &mut Window, cx: &mut App);
    /// The folder of the terminal in front, else the home folder.
    fn front_dir(&self, cx: &App) -> PathBuf;
    /// Opens a file in the app's own editor.
    fn open_file(&self, path: &Path, window: &mut Window, cx: &mut App);
}

struct Main(Rc<dyn Frame>);
impl Global for Main {}

pub fn set_frame(frame: Rc<dyn Frame>, cx: &mut App) {
    cx.set_global(Main(frame));
}

/// Whether the page with this key is the one in front. True where no frame is known (a picture).
pub fn in_front(key: &str, cx: &App) -> bool {
    frame(cx).is_none_or(|f| f.front_page(cx).is_some_and(|k| k == key))
}

/// The main window. None only before its first one is made.
pub fn frame(cx: &App) -> Option<Rc<dyn Frame>> {
    Some(cx.try_global::<Main>()?.0.clone())
}

/// Opens a page in a tab, made by `make` unless one with this key is open.
pub fn show<P: Page>(key: impl Into<SharedString>, window: &mut Window, cx: &mut App, make: impl FnOnce(&mut Window, &mut App) -> Entity<P>) {
    let Some(frame) = frame(cx) else { return };
    let key = key.into();
    if frame.show_page(&key, window, cx) {
        return;
    }
    let page = make(window, cx);
    let handle = Handle::new(key, page, cx);
    frame.open_page(handle, window, cx);
}

/// Closes a page's tab without asking.
pub fn close(key: &str, window: &mut Window, cx: &mut App) {
    if let Some(frame) = frame(cx) {
        frame.drop_page(key, window, cx);
    }
}

/// Shows a chat: where it runs, or in a new terminal.
pub fn open_chat(id: &str, window: &mut Window, cx: &mut App) {
    if let Some(frame) = frame(cx) {
        frame.open_chat(id, window, cx);
    }
}

//! The screens that open as tabs beside the terminals: settings, notes, source control, messages…
//!
//! A screen is an entity that draws itself and implements `Page`. `pages::show(key, …)` opens it, or brings its tab to the
//! front when one with that key is open already.

use crate::workspace::Workspace;
use gpui::prelude::*;
use gpui::*;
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

/// The main window's tabs, for whoever opens a page.
struct Tabs(WeakEntity<Workspace>);
impl Global for Tabs {}

pub(crate) fn set_workspace(workspace: &Entity<Workspace>, cx: &mut App) {
    cx.set_global(Tabs(workspace.downgrade()));
}

pub fn workspace(cx: &App) -> Option<Entity<Workspace>> {
    cx.try_global::<Tabs>()?.0.upgrade()
}

/// Opens a page in a tab, made by `make` unless one with this key is open.
pub fn show<P: Page>(key: impl Into<SharedString>, window: &mut Window, cx: &mut App, make: impl FnOnce(&mut Window, &mut App) -> Entity<P>) {
    let Some(tabs) = workspace(cx) else { return };
    let key = key.into();
    if tabs.update(cx, |w, cx| w.show_page(&key, window, cx)) {
        return;
    }
    let page = make(window, cx);
    let handle = Handle::new(key, page, cx);
    tabs.update(cx, |w, cx| w.open_page(handle, window, cx));
}

/// Closes a page's tab without asking.
pub fn close(key: &str, window: &mut Window, cx: &mut App) {
    if let Some(tabs) = workspace(cx) {
        tabs.update(cx, |w, cx| w.drop_page(key, window, cx));
    }
}

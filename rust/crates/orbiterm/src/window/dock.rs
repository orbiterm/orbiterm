//! The layouts that keep the terminals in the main window (`orbiterm-ui-layouts`): what their frames ask of the app.

use super::*;
use crate::activity;
use orbiterm_ui_layouts::Docked;
use orbiterm_ui_layouts::host::{Ask, Host, Part, Place, Tab};

pub(super) struct Dock {
    pub workspace: WeakEntity<Workspace>,
    pub top: WeakEntity<TopBar>,
}

impl Host for Dock {
    fn stage(&self, _: &App) -> Option<AnyView> {
        Some(self.workspace.upgrade()?.into())
    }

    fn tabs(&self, cx: &App) -> Vec<Tab> {
        self.workspace.upgrade().map(|w| w.read(cx).tab_facts(cx)).unwrap_or_default()
    }

    fn holds_keys(&self, window: &Window, cx: &App) -> bool {
        self.workspace.upgrade().is_some_and(|w| w.read(cx).holds_keys(window, cx))
    }

    fn ask(&self, ask: Ask, window: &mut Window, cx: &mut App) {
        let Some(tabs) = self.workspace.upgrade() else { return };
        match ask {
            Ask::SelectTab(i) => tabs.update(cx, |w, cx| w.select(i, window, cx)),
            Ask::CloseTab(i) => tabs.update(cx, |w, cx| w.shelve_tab(i, window, cx)),
            Ask::NewTab(cwd, command) => _ = tabs.update(cx, |w, cx| w.open(Launch { command, ..shell_in(cwd) }, false, window, cx)),
            Ask::NewChat => orbiterm_ui_overlay::open_picker(Default::default(), window, cx),
            Ask::OpenChat(id) => behind(window, cx, move |w, window, cx| w.open_chat(&id, false, window, cx)),
            Ask::ShowTerminal(name) => _ = desk::show(&name, window, cx),
            Ask::EndChat(id) => behind(window, cx, move |w, window, cx| w.ask_end(id, window, cx)),
            Ask::EndTerminal(name) => behind(window, cx, move |w, window, cx| w.end_terminal(name, window, cx)),
            Ask::DeleteChat(id) => behind(window, cx, move |w, window, cx| w.ask_delete(&[id], window, cx)),
            Ask::Keys => tabs.update(cx, |w, cx| w.take_keys(window, cx)),
            Ask::Place(key) => {
                if let Some(place) = activity::places().into_iter().find(|p| p.key == key) {
                    (place.open)(window, cx);
                }
            }
            Ask::Settings => orbiterm_ui_settings::open_settings(None, window, cx),
            Ask::CleanUp => cleanup::open(window, cx),
            Ask::SourceControl => orbiterm_ui_git::open(window, cx),
        }
    }

    fn places(&self, cx: &mut App) -> Vec<Place> {
        let part = |key: &str| match key {
            crate::workspace::HOME => Part::Dashboard,
            orbiterm_ui_community::inbox::KEY => Part::Notifications,
            _ => Part::Other,
        };
        activity::places().into_iter().map(|p| Place { key: p.key, name: t(&format!("dock.place.{}", p.view())), icon: p.icon, badge: (p.badge)(cx), part: part(p.key) }).collect()
    }

    fn account(&self, cx: &App) -> Vec<AnyView> {
        self.top.upgrade().map(|top| top.read(cx).own_corner()).unwrap_or_default()
    }

    fn update(&self, cx: &App) -> Option<AnyView> {
        self.top.upgrade()?.read(cx).update_button(cx)
    }
}

impl MainWindow {
    /// The layout that is on has a frame of its own, or none any more: the terminals move in with it, or out to their windows.
    pub(super) fn dress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.layout.read(cx).docked().map(str::to_owned);
        if wanted.as_deref() == self.docked.as_ref().map(Docked::id) {
            return;
        }
        let was = self.docked.is_some();
        self.docked = wanted.and_then(|id| Docked::new(&id, window, cx));
        if was != self.docked.is_some() {
            desk::dock(!was, window, cx);
        }
    }
}

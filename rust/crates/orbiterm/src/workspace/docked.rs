//! The main window under a layout that keeps the terminals in it: they are its tabs, each in the layout's own frame.

use super::*;
use orbiterm_ui_layouts::{host, pane};

impl Workspace {
    /// The dashboard as Orbit has it: its terminals are in windows of their own.
    pub(super) fn apart(&self) -> bool {
        self.dashboard && !self.docked
    }

    /// The tabs as the layout's frame lists them.
    pub fn tab_facts(&self, cx: &App) -> Vec<host::Tab> {
        let fact = |(i, tab): (usize, &Tab)| {
            let pane = tab.page.is_none().then(|| self.pane(tab.active)).flatten();
            let title = match &tab.page {
                Some(page) => page.title(cx).to_string(),
                None => pane.map(|p| self.title(p, cx)).unwrap_or_default(),
            };
            host::Tab { page: tab.page.as_ref().map(|p| p.key.clone()), title, terminal: pane.map(|p| p.view.read(cx).session().name()), front: i == self.active, home: tab.page.as_ref().is_some_and(|p| p.key == HOME) }
        };
        self.tabs.iter().enumerate().map(fact).collect()
    }

    /// The keys are with a terminal or a page of this window, or with nothing: the layout's frame takes them while it shows
    /// something of its own in the tabs' place, or its keys would have nowhere to go.
    pub fn holds_keys(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else { return true };
        let mut mine = self.tabs.iter().filter_map(|t| t.page.as_ref()).map(|p| p.focus(cx)).chain(self.panes.iter().chain(&self.parked).map(|p| p.view.focus_handle(cx)));
        focused == self.focus || mine.any(|f| f == focused)
    }

    /// The tab in front has the keys again, after something of the layout's frame had them.
    pub fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_front(window, cx);
    }

    /// The header the layout gives a terminal. `alone`: its tab has no other.
    pub(super) fn dock_bar(&self, facts: &head::Facts, alone: bool, cx: &mut Context<Self>) -> Div {
        let (id, this) = (facts.id, cx.weak_entity());
        let act = move |act: pane::Act, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |w, cx| {
                w.focus_pane(id, window, cx);
                match act {
                    pane::Act::SplitRight => w.split(Axis::Horizontal, window, cx),
                    pane::Act::SplitDown => w.split(Axis::Vertical, window, cx),
                    pane::Act::Zoom => {
                        if let Some(tab) = w.tabs.get_mut(w.active) {
                            tab.maximized = !tab.maximized;
                            cx.notify();
                        }
                    }
                    pane::Act::Close => w.park(id, window, cx),
                }
            });
        };
        let zoomed = self.tabs.get(self.active).is_some_and(|t| t.maximized);
        let program = facts.brief.as_ref().map(|b| worktrees::ai_name(b).to_owned()).unwrap_or_default();
        // The chat's own name, as its card and the row above have it.
        let name = self.pane(id).map_or_else(|| facts.title.clone(), |p| self.title(p, cx));
        pane::header(&pane::Facts { name, folder: orbiterm_base::folders::tildify(&facts.cwd), program, focused: facts.focused, alone: alone && !zoomed, zoomed }, Rc::new(act))
    }

    /// A tab goes from the screen: a page closes, and what runs in a tab of terminals goes on, as after ⌘W.
    pub fn shelve_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(i) {
            Some(tab) if tab.page.is_some() => self.close_tab(i, window, cx),
            Some(tab) => tab.panes().into_iter().for_each(|id| self.park(id, window, cx)),
            None => {}
        }
    }

    /// Every tab of terminals, out of this window: the layout that kept them here is off, and each goes to a window of its own.
    pub fn unload_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Contents> {
        let mut out: Vec<Contents> = (0..self.tabs.len()).rev().filter_map(|i| self.unload_tab(i, window, cx)).map(Contents::from).collect();
        out.reverse();
        cx.emit(WorkspaceEvent::Changed);
        out
    }
}

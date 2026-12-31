//! The tabs that hold a page of the app instead of terminals.

use super::*;

impl Workspace {
    /// The key of the page in front, if a page is.
    pub fn front_page(&self) -> Option<SharedString> {
        self.tabs.get(self.active)?.page.as_ref().map(|p| p.key.clone())
    }

    /// Whether the chats list is on the screen: a page in front takes its room, but for the home page.
    pub fn shows_chats(&self) -> bool {
        self.front_page().is_none_or(|p| p == HOME)
    }

    pub fn page(&self, key: &str) -> Option<crate::pages::Handle> {
        self.tabs.iter().filter_map(|t| t.page.as_ref()).find(|p| p.key == key).cloned()
    }

    /// Brings an open page's tab to the front. False: there is none with this key.
    pub fn show_page(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = self.tabs.iter().position(|t| t.page.as_ref().is_some_and(|p| p.key == key));
        if let Some(i) = at {
            self.select(i, window, cx);
        }
        at.is_some()
    }

    pub fn open_page(&mut self, page: pages::Handle, window: &mut Window, cx: &mut Context<Self>) {
        let id = page.view.entity_id();
        let at = if page.key == HOME { 0 } else { self.tabs.len() };
        self.insert_tab(at, Tab { page: Some(page), ..Tab::terminal(id) });
        self.select(at, window, cx);
    }

    /// Takes a page's tab away, without a question. The dashboard comes to the front when it was there.
    pub fn drop_page(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.page.as_ref().is_some_and(|p| p.key == key)) else { return };
        self.tabs.remove(i);
        if self.active == i {
            self.active = self.tabs.iter().position(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)).unwrap_or(i.saturating_sub(1));
        } else if self.active > i {
            self.active -= 1;
        }
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Front);
        cx.notify();
    }
}

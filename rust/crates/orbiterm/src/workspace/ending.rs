//! Ending terminals, and the questions before it.

use super::{HOME, Tab, Workspace};
use crate::{outside, pages, ui};
use crate::hub::Hub;
use orbiterm_base::{proc, t, tp};
use gpui::prelude::*;
use gpui::*;

/// What ending a copy says while the Claude it was copied from still runs in its iTerm2 tab: that one ends too.
pub fn copied_text(ids: &[EntityId], cx: &mut App) -> Option<String> {
    let pid = ids.iter().find_map(|id| outside::original_of(*id, cx))?;
    let busy = Hub::global(cx).read(cx).chats.briefs.values().any(|b| b.pid == Some(pid) && b.status == "busy");
    Some(tp("chat.copiedStops", &[("busy", &if busy { t("chat.copiedStops.busy") } else { String::new() })]))
}

impl Workspace {
    /// Ends a terminal of a worktree that is being deleted. Its tab stays, to say what became of the folder.
    pub fn end_deleted(&mut self, id: EntityId, top: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.pane_mut(id) {
            Some(pane) => {
                pane.deleted = Some(top.to_owned());
                pane.view.read(cx).session().end();
            }
            None => self.close(id, window, cx),
        }
    }

    pub fn note_deleted(&self, top: &str, line: &str, cx: &mut Context<Self>) {
        for pane in self.panes.iter().filter(|p| p.deleted.as_deref() == Some(top)) {
            pane.view.update(cx, |v, cx| v.note(line, cx));
        }
        cx.notify();
    }

    /// The same from the chats list or the clean up. False: unsaved env edits over it are asked about first.
    pub fn close_at(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let go = !self.env_holds(&[id], window, cx);
        if go {
            self.close(id, window, cx);
        }
        go
    }

    /// Something runs in one of these tabs besides the shells.
    fn runs(&self, tabs: &[usize], cx: &App) -> bool {
        let panes = tabs.iter().filter_map(|i| self.tabs.get(*i)).flat_map(Tab::panes);
        panes.filter_map(|id| self.pane(id)?.view.read(cx).session().pid()).any(|shell| !proc::children(shell).is_empty())
    }

    /// Closes tabs from a menu: asks first when something runs in them.
    pub(super) fn ask_close_tabs(&mut self, tabs: Vec<usize>, title: &str, text: &str, yes: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<EntityId> = tabs.iter().filter_map(|i| self.tabs.get(*i)).flat_map(Tab::panes).collect();
        if self.env_holds(&ids, window, cx) {
            return;
        }
        let fronts: Vec<EntityId> = tabs.iter().filter_map(|i| Some(self.tabs.get(*i)?.active)).collect();
        let close = move |w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            for front in &fronts {
                if let Some(i) = w.tabs.iter().position(|t| t.active == *front) {
                    w.close_tab(i, window, cx);
                }
            }
        };
        let copied = copied_text(&ids, cx);
        if copied.is_none() && !self.runs(&tabs, cx) {
            return close(self, window, cx);
        }
        let this = cx.weak_entity();
        ui::ask::confirm(t(title), copied.unwrap_or_else(|| t(text)), t(yes), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| close(w, window, cx));
        });
    }

    pub fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.tabs.get(i).and_then(|t| t.page.clone()) {
            if page.key == HOME {
                return;
            }
            // The page may ask first, and looks at the tabs while it does.
            return window.defer(cx, move |window, cx| {
                if page.may_close(window, cx) {
                    pages::close(&page.key, window, cx);
                }
            });
        }
        let ids = self.tabs.get(i).map(Tab::panes).unwrap_or_default();
        if self.env_holds(&ids, window, cx) {
            return;
        }
        for id in ids {
            self.close(id, window, cx);
        }
    }

    /// The head's End button: asks, then the terminal goes with what runs in it.
    pub fn ask_end(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.env_holds(&[id], window, cx) {
            return;
        }
        // The other terminals of the window run on: it says so.
        let others = self.panes.len() > 1;
        let copied = copied_text(&[id], cx);
        let (title, text, yes) = match self.brief(id) {
            Some(b) if b.id.starts_with("ai:") => {
                let rest = if others { t("chat.toolStops.others") } else { String::new() };
                ("chat.endChat.title", tp("chat.toolStops", &[("tool", &b.name)]) + &rest, "chat.endChat.ok")
            }
            None if copied.is_none() && !self.pane_runs(id, cx) => return self.close(id, window, cx),
            None if copied.is_none() && others => ("chat.endTerminal.title", t("chat.shellTabStops"), "chat.endTerminal.ok"),
            None if copied.is_none() => ("chat.closeTerminal.title", t("chat.shellStops"), "chat.closeTerminal.ok"),
            _ => ("chat.endChat.title", t(if others { "chat.claudeTabStops" } else { "chat.claudeStops" }), "chat.endChat.ok"),
        };
        let this = cx.weak_entity();
        ui::ask::confirm(t(title), copied.unwrap_or(text), t(yes), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.close(id, window, cx));
        });
    }

    fn pane_runs(&self, id: EntityId, cx: &App) -> bool {
        self.pane(id).and_then(|p| p.view.read(cx).session().pid()).is_some_and(|shell| !proc::children(shell).is_empty())
    }

    /// The × of a terminal in a split.
    pub fn ask_close_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.env_holds(&[id], window, cx) {
            return;
        }
        let copied = copied_text(&[id], cx);
        if copied.is_none() && !self.pane_runs(id, cx) {
            return self.close(id, window, cx);
        }
        let this = cx.weak_entity();
        ui::ask::confirm(t("chat.closePane.title"), copied.unwrap_or_else(|| t("chat.runsStops")), t("chat.pane.close"), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.close(id, window, cx));
        });
    }
}

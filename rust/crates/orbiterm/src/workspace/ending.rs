//! Ending terminals, and the questions before it.

use super::{HOME, Pane, Tab, Workspace, WorkspaceEvent};
use crate::{desk, mcp, outside, pages};
use crate::hub::Hub;
use crate::ui::ask::{self, Look};
use crate::worktrees::ai_name;
use orbiterm_base::{proc, t, tp};
use gpui::prelude::*;
use gpui::*;

/// What ending a copy says while the Claude it was copied from still runs in its iTerm2 tab: that one ends too.
fn copied_text(id: EntityId, along: &Along, cx: &mut App) -> Option<String> {
    let pid = std::iter::once(&id).chain(&along.beside).chain(&along.closed).find_map(|id| outside::original_of(*id, cx))?;
    let busy = Hub::global(cx).read(cx).chats.briefs.values().any(|b| b.pid == Some(pid) && b.status == "busy");
    Some(tp("chat.copiedStops", &[("busy", &if busy { t("chat.copiedStops.busy") } else { String::new() })]))
}

/// What ends along with a terminal, and is told before it does.
#[derive(Clone, Default)]
pub struct Along {
    /// The others in its split.
    beside: Vec<EntityId>,
    /// Closed out of its window with ⌘W and still running, and the number they know that window by.
    closed: Vec<EntityId>,
    out_of: u64,
}

impl Along {
    fn is_empty(&self) -> bool {
        self.beside.is_empty() && self.closed.is_empty()
    }

    /// With the terminal itself.
    fn with(&self, id: EntityId) -> Vec<EntityId> {
        std::iter::once(id).chain(self.beside.iter().chain(&self.closed).copied()).collect()
    }

    /// Only what nobody sees goes along.
    pub fn is_hidden(&self) -> bool {
        self.beside.is_empty() && !self.closed.is_empty()
    }

    /// What the question before it says more because of them.
    pub fn told(&self) -> String {
        let part = |ids: &[EntityId], key: &str| if ids.is_empty() { String::new() } else { t(key) };
        part(&self.beside, "chat.toolStops.beside") + &part(&self.closed, "chat.toolStops.parked")
    }
}

/// What became of the terminal whose chat was ended by its card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Ended,
    /// Unsaved env edits over it are asked about first.
    Held,
    /// It stays: only the AI in it is to end.
    OnlyAi,
}

/// An AI ends and its terminal stays. Another one than Claude ends with all it started: Codex's launcher left its own program running.
pub fn end_ai(session: &str, pid: proc::Pid) {
    let started = if session.starts_with("ai:") { proc::descendants(pid, 6) } else { Vec::new() };
    for p in started.into_iter().rev().chain([pid]) {
        proc::end_one(p, false);
    }
}

impl Workspace {
    /// What goes with a terminal that is ended. On the Mac a window of one tab ends whole with the terminal it was opened for: its split
    /// and what was closed out of it. With more tabs, for any other terminal and on Windows it ends alone. `me`: this workspace.
    pub fn along(&self, id: EntityId, me: EntityId, cx: &App) -> Along {
        let (tabs, out_of) = self.tabs_with(id);
        let [tab] = &tabs[..] else { return Along::default() };
        if !cfg!(target_os = "macos") || !self.is_own(id) {
            return Along::default();
        }
        let mut closed = self.waiting(out_of, cx);
        let all = desk::Desk::try_global(cx).map(|d| d.read(cx).workspaces()).unwrap_or_default();
        for other in all.iter().filter(|w| w.entity_id() != me) {
            closed.extend(other.read(cx).waiting(out_of, cx));
        }
        Along { beside: tab.iter().copied().filter(|b| *b != id && self.any_pane(*b).is_some()).collect(), closed, out_of }
    }

    /// Ends a terminal and what was told to go along, as far as it is still where it was: what was opened again or moved to another
    /// window meanwhile goes on.
    fn end_with(&mut self, id: EntityId, along: Along, window: &mut Window, cx: &mut Context<Self>) {
        if self.any_pane(id).is_none() {
            return;
        }
        let ids: Vec<EntityId> = std::iter::once(id).chain(along.beside).collect();
        if !self.panes.is_empty() && self.panes.iter().all(|p| ids.contains(&p.view.entity_id())) {
            self.end_window(window, cx);
        } else {
            for one in ids {
                if self.any_pane(one).is_some() {
                    self.close(one, window, cx);
                }
            }
        }
        desk::end_closed(along.closed, along.out_of, cx);
    }

    /// All in this window ends, and the window goes. It keeps its last picture while it does.
    pub(super) fn end_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panes.iter_mut().for_each(|p| (p.ending, p.env) = (true, None));
        for pane in &self.panes {
            self.end_pane(pane, cx);
            outside::copy_gone(pane.view.entity_id(), true, cx);
        }
        cx.emit(WorkspaceEvent::Changed);
        desk::close_window(window, cx);
    }

    /// Its chat leaves the dashboard and its car the map now, not when they are next looked at.
    pub(super) fn end_pane(&self, pane: &Pane, cx: &mut Context<Self>) {
        let session = pane.view.read(cx).session();
        mcp::ended(&session.name(), true, None);
        session.end();
        if let Some(b) = pane.brief.as_ref().filter(|b| b.live) {
            self.hub.read(cx).engine.dismiss(&b.id, b.pid);
        }
        orbiterm_map::map::terminal_gone(&session.name(), cx);
    }

    /// Ends a terminal that was asked about elsewhere. False: unsaved env edits are asked about first.
    pub fn end_told(&mut self, id: EntityId, along: Along, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ids: Vec<EntityId> = std::iter::once(id).chain(along.beside.iter().copied()).collect();
        let go = !self.env_holds(&ids, window, cx);
        if go {
            self.end_with(id, along, window, cx);
        }
        go
    }

    /// A card's red light. On the Mac the shell of a terminal that is no window's own goes on.
    pub fn end_card(&mut self, id: EntityId, along: Along, window: &mut Window, cx: &mut Context<Self>) -> Card {
        if cfg!(target_os = "macos") && !self.is_own(id) {
            Card::OnlyAi
        } else if self.end_told(id, along, window, cx) {
            Card::Ended
        } else {
            Card::Held
        }
    }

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
        let copied = ids.iter().find_map(|id| copied_text(*id, &Along::default(), cx));
        if copied.is_none() && !self.runs(&tabs, cx) {
            return close(self, window, cx);
        }
        let this = cx.weak_entity();
        let text = copied.unwrap_or_else(|| t(text)) + &self.helpers_stop(&ids, cx);
        ask::system(Look::Warning).confirm(t(title), text, t(yes), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| close(w, window, cx));
        });
    }

    /// A tab's × and, with `menu`, its Close Tab. Windows asks at both, a tab of one terminal as its End button does; on the Mac the
    /// × ends it at once and the menu asks.
    pub(super) fn close_tab_by(&mut self, i: usize, menu: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.tabs.get(i).filter(|t| t.page.is_none()).map(Tab::panes).unwrap_or_default();
        match ids[..] {
            [id] if cfg!(windows) => self.ask_end(id, window, cx),
            [_, ..] if cfg!(windows) => self.ask_close_tabs(vec![i], "dialog.closeTab.title", "dialog.closeTab.body", "dialog.closeTab.confirm", window, cx),
            [_, ..] if menu => self.ask_close_tabs(vec![i], "chat.closeTab.title", "chat.runsStops", "chat.tab.close", window, cx),
            _ => self.close_tab(i, window, cx),
        }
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

    /// The chats list's End of a terminal: what goes along, and what is asked first, if anything is (title, text, button).
    pub fn before_end(&self, id: EntityId, cx: &mut Context<Self>) -> (Along, Option<[String; 3]>) {
        // The Mac's list ends what a window was opened for as that window's End button does.
        if cfg!(target_os = "macos") && self.is_own(id) {
            let along = self.along(id, cx.entity_id(), cx);
            let question = self.question(id, &along, cx);
            return (along, question);
        }
        let runs = self.pane_runs(id, cx);
        let question = || [t("chat.endTerminal.title"), t("chat.runsStops") + &self.helpers_stop(&[id], cx), t("chat.endTerminal.ok")];
        (Along::default(), runs.then(question))
    }

    /// A card's red light: what goes along, and what it says when the chat is a copy of one in iTerm2.
    /// Last: what is said more, whichever text it is.
    pub fn before_card(&self, id: EntityId, cx: &mut Context<Self>) -> (Along, Option<String>, String) {
        if cfg!(target_os = "macos") && !self.is_own(id) {
            return (Along::default(), None, self.helpers_stop(&[id], cx));
        }
        let along = self.along(id, cx.entity_id(), cx);
        let more = along.told() + &self.helpers_stop(&along.with(id), cx);
        let copied = copied_text(id, &along, cx);
        (along, copied, more)
    }

    /// What End asks (title, text, button). None: nothing runs in the terminal and nothing goes along. Main's window took what was
    /// beside an idle shell along without a word; this says it.
    fn question(&self, id: EntityId, along: &Along, cx: &mut Context<Self>) -> Option<[String; 3]> {
        let copied = copied_text(id, along, cx);
        let (tabs, _) = self.tabs_with(id);
        // The other terminals of the window run on: it says so.
        let others = tabs.iter().flatten().filter(|p| self.any_pane(**p).is_some()).count() > 1 + along.beside.len();
        let mac = cfg!(target_os = "macos");
        let over = self.any_pane(id)?.view.read(cx).session().finished();
        // With more tabs the Mac's asks about an idle shell too.
        let quiet = copied.is_none() && along.is_empty() && !self.pane_runs(id, cx) && (over || !(mac && tabs.len() > 1 && self.is_own(id)));
        let (title, text, yes) = match &self.any_pane(id)?.brief {
            None if quiet => return None,
            None if cfg!(windows) => ("dialog.endTerminal.title", t("dialog.endTerminal.body"), "dialog.endTerminal.confirm"),
            Some(b) if cfg!(windows) => {
                let who = if b.id.starts_with("ai:") { &b.name } else { "Claude" };
                ("dialog.endChat.title", tp("dialog.endChat.body", &[("who", who)]), "dialog.endChat.confirm")
            }
            Some(b) if b.id.starts_with("ai:") => {
                let rest = if others { t("chat.toolStops.others") } else { String::new() };
                ("chat.endChat.title", tp("chat.toolStops", &[("tool", &b.name)]) + &rest, "chat.endChat.ok")
            }
            None if copied.is_none() && over => ("chat.endTab.title", t("chat.runsStops"), "chat.endTab.ok"),
            None if copied.is_none() && others => ("chat.endTerminal.title", t("chat.shellTabStops"), "chat.endTerminal.ok"),
            None if copied.is_none() => ("chat.closeTerminal.title", t("chat.shellStops"), "chat.closeTerminal.ok"),
            _ => ("chat.endChat.title", t(if others { "chat.claudeTabStops" } else { "chat.claudeStops" }), "chat.endChat.ok"),
        };
        Some([t(title), copied.unwrap_or(text) + &along.told() + &self.helpers_stop(&along.with(id), cx), t(yes)])
    }

    /// The head's End button: asks, then the terminal goes with what runs in it.
    pub fn ask_end(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        // A tab beside the one the window was opened for ends whole.
        let beside = self.tabs.get(self.active).filter(|t| self.tabs.len() > 1 && t.panes().contains(&id) && !self.own.is_some_and(|own| t.panes().contains(&own)));
        if cfg!(target_os = "macos") && !self.dashboard && beside.is_some() {
            return self.ask_close_tabs(vec![self.active], "chat.endTab.title", "chat.runsStops", "chat.endTab.ok", window, cx);
        }
        let along = self.along(id, cx.entity_id(), cx);
        let ids: Vec<EntityId> = std::iter::once(id).chain(along.beside.iter().copied()).collect();
        if self.env_holds(&ids, window, cx) {
            return;
        }
        let Some([title, text, yes]) = self.question(id, &along, cx) else { return self.end_with(id, along, window, cx) };
        let this = cx.weak_entity();
        ask::system(Look::Warning).confirm(title, text, yes, window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.end_with(id, along, window, cx));
        });
    }

    /// "Close this chat", after another terminal was opened in its worktree: this one's AI alone, by its name.
    pub fn ask_end_opened(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool) = self.brief(id).map(|b| ai_name(b).to_owned()) else { return };
        if self.env_holds(&[id], window, cx) {
            return;
        }
        // Beside others it ends alone; alone in its window, with what was closed out of that.
        let along = if self.panes.len() > 1 { Along::default() } else { self.along(id, cx.entity_id(), cx) };
        let rest = if self.panes.len() > 1 { t("chat.toolStops.others") } else { along.told() } + &self.helpers_stop(&along.with(id), cx);
        let this = cx.weak_entity();
        ask::system(Look::Warning).confirm(t("chat.endChat.title"), tp("chat.toolStops", &[("tool", &tool)]) + &rest, t("chat.endChat.ok"), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.end_with(id, along, window, cx));
        });
    }

    fn pane_runs(&self, id: EntityId, cx: &App) -> bool {
        self.any_pane(id).and_then(|p| p.view.read(cx).session().pid()).is_some_and(|shell| !proc::children(shell).is_empty())
    }

    /// The × of a terminal in a split.
    pub fn ask_close_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            return self.ask_end(id, window, cx);
        }
        if self.env_holds(&[id], window, cx) {
            return;
        }
        let copied = copied_text(id, &Along::default(), cx);
        if copied.is_none() && !self.pane_runs(id, cx) {
            return self.close(id, window, cx);
        }
        let this = cx.weak_entity();
        let text = copied.unwrap_or_else(|| t("chat.runsStops")) + &self.helpers_stop(&[id], cx);
        ask::system(Look::Warning).confirm(t("chat.closePane.title"), text, t("chat.pane.close"), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.close(id, window, cx));
        });
    }
}

//! What lies over a terminal: the note in its corner, the speed reader, the env files of its folder.

use super::Workspace;
use crate::head;
use crate::reader::{self, Reader};
use orbiterm_base::{t, tp};
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui_env::{self as env};
use std::time::Duration;
use gpui::prelude::*;
use gpui::*;

impl Workspace {
    /// How much is selected in a terminal, in its corner.
    pub(super) fn show_selection(&mut self, id: EntityId, text: Option<String>, cx: &mut Context<Self>) {
        self.badge = text.filter(|t| !t.is_empty()).map(|text| {
            let lines = text.trim_end_matches('\n').lines().count().max(1);
            (id, tp("chat.selection", &[("count", &lines.to_string()), ("chars", &text.chars().count().to_string())]).into())
        });
        self.badge_gone = None;
        cx.notify();
    }

    /// Text from a terminal landed on the clipboard: the Mac counts its lines, Windows its characters.
    pub(super) fn copied(&mut self, id: EntityId, text: &str, cx: &mut Context<Self>) {
        let said = if cfg!(windows) {
            tp("chat.copied.chars", &[("count", &text.chars().count().to_string())])
        } else {
            tp("chat.copied.lines", &[("count", &text.trim_end_matches('\n').lines().count().max(1).to_string())])
        };
        self.say(id, said, cx);
    }

    fn say_copied(&mut self, id: EntityId, lines: usize, cx: &mut Context<Self>) {
        self.say(id, tp("chat.copied.lines", &[("count", &lines.to_string())]), cx);
    }

    fn say(&mut self, id: EntityId, said: String, cx: &mut Context<Self>) {
        self.badge = Some((id, said.into()));
        self.badge_gone = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(2600)).await;
            let _ = this.update(cx, |w, cx| {
                w.badge = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The AI's last reply onto the clipboard, the whole of it: on the terminal a reply can only be selected as far as it fits.
    pub fn copy_reply(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = self.brief(id).map(|b| head::last_reply(self.hub.read(cx), b)) else { return };
        cx.spawn(async move |this, cx| {
            let Some(text) = cx.background_spawn(async move { read() }).await else { return };
            let _ = this.update(cx, |w, cx| {
                let lines = text.lines().count().max(1);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                w.say_copied(id, lines, cx);
            });
        })
        .detach();
    }

    /// Opens the speed reader over a terminal, or closes it.
    pub fn speed_read(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.reader.as_ref().is_some_and(|r| r.0 == id);
        self.drop_reader(|_| true, cx);
        if same {
            return self.focus_front(window, cx);
        }
        let Some(session) = self.brief(id).map(|b| b.id.clone()) else { return };
        let reader = cx.new(|cx| Reader::new(session, cx));
        reader.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe_in(&reader, window, |this, reader, _: &reader::Closed, window, cx| {
            this.reader = None;
            this.focus_back(&reader.focus_handle(cx), window, cx);
            cx.notify();
        });
        self.reader = Some((id, reader, closed));
        cx.notify();
    }

    /// Closes the speed reader when it is over one of these terminals.
    pub(super) fn drop_reader(&mut self, over: impl FnOnce(EntityId) -> bool, cx: &mut Context<Self>) {
        if let Some((_, reader, _)) = self.reader.take_if(|r| over(r.0)) {
            reader.update(cx, |r, cx| r.close(cx));
            cx.notify();
        }
    }

    /// Shows the env files of a terminal's folder over it, or goes back to the terminal (asking about edits not saved).
    pub fn env_files(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_env(id, window, cx) {
            return;
        }
        let Some(session) = self.pane(id).map(|p| p.view.read(cx).session().clone()) else { return };
        let editor = env::editor(&session.current_dir().to_string_lossy(), &session.name(), window, cx);
        editor.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe_in(&editor, window, move |this, _, _: &env::Closed, window, cx| {
            let Some(p) = this.pane_mut(id) else { return };
            p.env = None;
            // Its shell ended meanwhile.
            if p.view.read(cx).session().finished() {
                return this.close(id, window, cx);
            }
            this.focus_front(window, cx);
            cx.notify();
        });
        if let Some(p) = self.pane_mut(id) {
            p.env = Some((editor, closed));
        }
        announce(t("chat.env.announce"), Weight::Soon, cx);
        cx.notify();
    }

    /// The env files over it, unless they are there already.
    pub fn show_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane(id).is_some_and(|p| p.env.is_none()) {
            self.env_files(id, window, cx);
        }
    }

    /// Whether the env files were over this terminal: they go, after a question when edits aren't saved.
    pub(super) fn leave_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.pane(id).and_then(|p| Some(p.env.as_ref()?.0.clone())) else { return false };
        editor.update(cx, |e, cx| e.leave(window, cx));
        true
    }

    pub(super) fn env_dirty(&self, id: EntityId, cx: &App) -> bool {
        self.pane(id).and_then(|p| p.env.as_ref()).is_some_and(|e| e.0.read(cx).dirty())
    }

    /// Env edits over one of these terminals that aren't saved: they are asked about, and what would close them doesn't go on.
    pub(super) fn env_holds(&mut self, ids: &[EntityId], window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = ids.iter().copied().find(|id| self.env_dirty(*id, cx));
        held.is_some_and(|id| {
            self.focus_pane(id, window, cx);
            self.leave_env(id, window, cx)
        })
    }

    /// The same for the whole window, before it closes.
    pub fn holds_env(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all: Vec<EntityId> = self.panes.iter().map(|p| p.view.entity_id()).collect();
        self.env_holds(&all, window, cx)
    }
}

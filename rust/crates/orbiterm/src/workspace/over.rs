//! What lies over a terminal: the note in its corner, the speed reader, the env files of its folder.

use super::{EnvOver, Workspace, selected};
use crate::{head, native};
use crate::reader::{self, Reader};
use orbiterm_base::{t, tp};
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui::shape;
use orbiterm_ui_env::{self as env};
use std::time::Duration;
use gpui::prelude::*;
use gpui::*;

/// Lines of a text; what ends the last one begins no other.
fn lines(text: &str) -> usize {
    text.strip_suffix('\n').unwrap_or(text).split('\n').count()
}

/// A count in the user's words, on Windows in capitals.
fn counted(key: &str, name: &str, count: usize, chars: Option<usize>) -> SharedString {
    let (count, chars) = (count.to_string(), chars.unwrap_or_default().to_string());
    let said = tp(key, &[(name, &count), ("chars", &chars)]);
    if cfg!(windows) { shape::upper(said.trim()).into() } else { said.into() }
}

impl Workspace {
    /// How much is selected in a terminal. What was copied stays told for its time first.
    pub(super) fn show_selection(&mut self, id: EntityId, text: Option<String>, cx: &mut Context<Self>) {
        if self.badge_gone.is_some() {
            return;
        }
        let badge = text.filter(|t| !t.is_empty()).map(|text| (id, counted("chat.selection", "count", lines(&text), Some(shape::letters(&text)))));
        if self.badge != badge {
            self.badge = badge;
            cx.notify();
        }
    }

    /// Text landed on the clipboard: the Mac counts its lines, Windows its characters. After a while what is selected is told again.
    pub(super) fn copied(&mut self, id: EntityId, text: &str, cx: &mut Context<Self>) {
        let (key, count, millis) = if cfg!(windows) { ("chat.copied.chars", shape::letters(text), 2200) } else { ("chat.copied.lines", lines(text), 2600) };
        selected::users_copy(text);
        self.badge = Some((id, counted(key, "count", count, None)));
        self.badge_gone = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(millis)).await;
            let _ = this.update(cx, |w, cx| {
                (w.badge, w.badge_gone) = (None, None);
                let selected = w.pane(id).and_then(|p| p.view.read(cx).selected_text());
                w.show_selection(id, selected, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The AI's last reply onto the clipboard, the whole of it: on the terminal a reply can only be selected as far as it fits.
    pub fn copy_reply(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let read = self.brief(id).map(|b| head::last_reply(self.hub.read(cx), b));
        cx.spawn(async move |this, cx| {
            let text = cx.background_spawn(async move { read.and_then(|read| read()) }).await;
            let _ = this.update(cx, |w, cx| match text {
                Some(text) => {
                    w.copied(id, &text, cx);
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None => native::beep(),
            });
        })
        .detach();
    }

    /// Opens the speed reader over a terminal, or closes it.
    pub fn speed_read(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        // A second press while Claude is asked opens no second one.
        if self.asking.is_some() {
            return;
        }
        let same = self.reader.as_ref().is_some_and(|r| r.0 == id);
        self.drop_reader(|_| true, cx);
        if same {
            return self.focus_front(window, cx);
        }
        if self.under_env(id) {
            return native::beep();
        }
        let Some(view) = self.pane(id).map(|p| p.view.clone()) else { return };
        // On Windows what the find bar found is selected too.
        let own = view.read(cx).selected_text().filter(|s| !(cfg!(windows) && view.read(cx).finding()) && reader::readable(s));
        if own.is_some() || !view.read(cx).picked() {
            return self.open_reader(id, own, window, cx);
        }
        let answer = selected::in_ai(&view, cx);
        let opens = cx.spawn_in(window, async move |this, cx| {
            let selected = answer.recv().await;
            let _ = this.update_in(cx, |w, window, cx| {
                w.asking = None;
                // Meanwhile something else may be in front, or the env files came over it. No answer: the user went on in the terminal.
                let tab = w.tabs.get(w.active).filter(|t| t.page.is_none());
                let seen = tab.is_some_and(|t| if t.maximized { t.active == id } else { t.panes().contains(&id) });
                if let Ok(selected) = selected
                    && seen
                    && !w.under_env(id)
                {
                    w.open_reader(id, selected.filter(|s| reader::readable(s)), window, cx);
                }
            });
        });
        self.asking = Some((id, opens));
    }

    /// Whether env files are over this terminal: the Mac's fill the whole tab.
    fn under_env(&self, id: EntityId) -> bool {
        let pane = if cfg!(target_os = "macos") { self.front() } else { self.pane(id) };
        pane.is_some_and(|p| p.env_shown().is_some())
    }

    /// The reader over a terminal: of what is selected there, else of the AI's last reply.
    fn open_reader(&mut self, id: EntityId, selected: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // Without an AI in it, it says that there is no reply.
        let session = self.brief(id).map(|b| b.id.clone()).unwrap_or_default();
        let reader = cx.new(|cx| Reader::new(session, selected, cx));
        reader.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe_in(&reader, window, |this, reader, _: &reader::Closed, window, cx| {
            this.reader = None;
            this.focus_back(&reader.focus_handle(cx), window, cx);
            cx.notify();
        });
        self.reader = Some((id, reader, closed));
        cx.notify();
    }

    /// The key for it: a reader anywhere in the window closes, else it opens over the terminal in front.
    pub(super) fn speed_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let over = self.reader.as_ref().map(|r| r.0).or_else(|| self.front().map(|p| p.view.entity_id()));
        if let Some(id) = over {
            self.speed_read(id, window, cx);
        }
    }

    /// Closes the speed reader when it is over one of these terminals, or about to open there.
    pub(super) fn drop_reader(&mut self, over: impl Fn(EntityId) -> bool, cx: &mut Context<Self>) {
        self.asking.take_if(|a| over(a.0));
        if let Some((_, reader, _)) = self.reader.take_if(|r| over(r.0)) {
            reader.update(cx, |r, cx| r.close(cx));
            cx.notify();
        }
    }

    /// Shows the env files of a terminal's folder, or goes back to the terminal (asking about edits not saved).
    pub fn env_files(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_env(id, window, cx) {
            return;
        }
        let Some(session) = self.pane(id).map(|p| p.view.read(cx).session().clone()) else { return };
        let folder = session.current_dir().to_string_lossy().into_owned();
        self.focus_pane(id, window, cx);
        // Ones that went behind the terminals come back as they were, unless the shell is in another folder now.
        let waits = self.pane_mut(id).and_then(|p| p.env.as_mut()).filter(|e| e.files.read(cx).dirty() || e.files.read(cx).folder() == folder);
        if let Some(env) = waits {
            env.away = false;
            env.files.read(cx).again();
            env.files.focus_handle(cx).focus(window, cx);
        } else {
            let files = env::editor(&folder, window, cx);
            files.focus_handle(cx).focus(window, cx);
            let closed = cx.subscribe_in(&files, window, move |this, _, _: &env::Closed, window, cx| {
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
                p.env = Some(EnvOver { files, away: false, _closed: closed });
            }
        }
        announce(t("chat.env.announce"), Weight::Soon, cx);
        cx.notify();
    }

    /// The env files over it, unless they are there already.
    pub fn show_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane(id).is_some_and(|p| p.env_shown().is_none()) {
            self.env_files(id, window, cx);
        }
    }

    /// Whether the env files were over this terminal: they go, after a question when edits aren't saved.
    pub(super) fn leave_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.pane(id).and_then(|p| p.env_shown().cloned()) else { return false };
        editor.update(cx, |e, cx| e.leave(window, cx));
        true
    }

    pub(super) fn env_dirty(&self, id: EntityId, cx: &App) -> bool {
        self.pane(id).and_then(|p| p.env.as_ref()).is_some_and(|e| e.files.read(cx).dirty())
    }

    /// Env edits over one of these terminals that aren't saved: they are asked about, and what would close them doesn't go on.
    pub(super) fn env_holds(&mut self, ids: &[EntityId], window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = ids.iter().copied().find(|id| self.env_dirty(*id, cx));
        held.is_some_and(|id| {
            self.focus_pane(id, window, cx);
            self.show_env(id, window, cx);
            self.leave_env(id, window, cx)
        })
    }

    /// The same for the whole window, before it closes.
    pub fn holds_env(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all: Vec<EntityId> = self.panes.iter().map(|p| p.view.entity_id()).collect();
        self.env_holds(&all, window, cx)
    }
}

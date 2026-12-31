//! The env view over a terminal's pane (Swift EnvPanel, EnvBands): the env files of a folder, one of them as text as in VS Code,
//! the bands that need an answer, what was deleted, and the status line.

use crate::kit::{self, Kind as Look, Size, btn, ic, os, r, say, u};
use crate::text::{PaneEvent, TextPane};
use crate::{icons, link};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputAccessibility, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_env::editor::{self as m, BandKind, EditorModel, Notice, Phase, SyncWord};
use orbiterm_env::files::Kind;
use orbiterm_env::kit::os_key;
use orbiterm_env::{EnvSync, files};
use orbiterm_ui::ask;
use orbiterm_ui::hand::{self, Looks, Pieces};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{c, ca, hair, layer, mix, one_line, shape, sysmono as mono, tip};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

mod bands;
mod list;
mod strip;
use list::{centred, quiet};

/// The view wants the terminal back.
pub struct Closed;

pub struct EnvEditor {
    model: Arc<EditorModel>,
    sync: Arc<EnvSync>,
    folder: String,
    st: m::EditorState,
    pane: Option<(Entity<TextPane>, Subscription)>,
    /// The document and the revision the field holds.
    held: (u64, u64),
    /// The error line that was shown already.
    revealed: Option<usize>,
    focus: FocusHandle,
    list: ScrollHandle,
    /// The list's filter: a field of its own on Windows. On the Mac what is typed anywhere in the list filters it.
    filter: Option<Entity<InputState>>,
    /// The question about unsaved edits is on the screen.
    asking: Rc<Cell<bool>>,
    menu: Option<(Entity<Menu>, Subscription)>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Closed> for EnvEditor {}

impl Focusable for EnvEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let field = self.filter.as_ref().filter(|_| self.st.phase == Phase::Picker);
        match (&self.pane, field) {
            (Some((pane, _)), _) => pane.focus_handle(cx),
            (None, Some(field)) => field.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Drop for EnvEditor {
    fn drop(&mut self) {
        self.model.close();
    }
}

type Then = Box<dyn FnOnce(bool, &mut App)>;

/// Hears whether edits are out of the way: saved, or given up on purpose. When nobody answers any more (the window is gone), they
/// are not.
pub(crate) struct Settled {
    then: Option<Then>,
    asking: Rc<Cell<bool>>,
}

impl Settled {
    fn tell(mut self, ok: bool, cx: &mut App) {
        self.asking.set(false);
        if let Some(f) = self.then.take() {
            f(ok, cx);
        }
    }
}

impl Drop for Settled {
    fn drop(&mut self) {
        self.asking.set(false);
    }
}

impl EnvEditor {
    pub(crate) fn new(sync: Arc<EnvSync>, folder: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = EditorModel::new(&sync, folder);
        let env = crate::rev_source(cx);
        let me = cx.weak_entity();
        let filter = cfg!(windows).then(|| {
            let files = model.clone();
            cx.new(|cx| {
                let mut field = InputState::new(window, cx).placeholder_from(move || tp("env.filter.placeholder", &[("count", &files.file_count().to_string())]));
                field.set_accessibility(InputAccessibility::new(Some(Role::SearchInput)).with_label(Some(t("env.filter.aria").into())));
                field
            })
        });
        let mut subs = vec![
            cx.observe_in(&env, window, |this, _, window, cx| this.refresh(window, cx)),
            // Before the app's own keys: Cmd+F, Cmd+D and the others are the editor's while the keyboard is in it.
            cx.intercept_keystrokes(move |ev, window, cx| {
                if let Some(this) = me.upgrade()
                    && this.update(cx, |this, cx| this.key(&ev.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }),
        ];
        if let Some(field) = &filter {
            subs.push(cx.subscribe(field, |this, field, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let typed = field.read(cx).value();
                    if typed != this.st.query.as_str() {
                        this.model.set_query(&typed);
                    }
                }
                InputEvent::PressEnter { .. } => this.model.open_selected(),
                _ => {}
            }));
        }
        EnvEditor {
            filter,
            st: model.state(),
            model,
            sync,
            folder: folder.to_owned(),
            pane: None,
            held: (0, 0),
            revealed: None,
            focus: cx.focus_handle(),
            list: ScrollHandle::new(),
            asking: Rc::default(),
            menu: None,
            _subs: subs,
        }
    }

    pub(crate) fn model(&self) -> Arc<EditorModel> {
        self.model.clone()
    }

    /// It is in front again after a while behind the terminals: the list is looked at again.
    pub fn again(&self) {
        self.model.scan(true);
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Something typed isn't saved.
    pub fn dirty(&self) -> bool {
        self.model.dirty()
    }

    /// The view is in front of a window in use (or not): it looks at the file on disk only then.
    pub fn set_visible(&self, visible: bool) {
        self.model.set_visible(visible);
    }

    /// The model has something new: the field takes a text that isn't the one typed in it.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (was, picked) = (self.st.phase, self.selected());
        self.st = self.model.state();
        if self.st.phase != Phase::Editor {
            if self.pane.is_some() {
                if self.focus.contains_focused(window, cx) {
                    self.focus.focus(window, cx);
                }
                self.pane = None;
            }
        } else if self.pane.is_none() || self.held.1 != self.st.text_rev {
            let text = self.model.text();
            match &self.pane {
                Some((pane, _)) if self.held.0 == text.doc => pane.update(cx, |p, cx| p.set_text(&text.text, window, cx)),
                _ => {
                    let had = self.focus.contains_focused(window, cx) || self.pane.as_ref().is_some_and(|p| p.0.focus_handle(cx).contains_focused(window, cx));
                    let (masked, editable) = (self.st.masked, self.st.editable);
                    let pane = cx.new(|cx| TextPane::new(text.text, masked, editable, window, cx));
                    let heard = cx.subscribe_in(&pane, window, |this, pane, ev: &PaneEvent, _, cx| match ev {
                        PaneEvent::Typed => {
                            let text = pane.read(cx).text(cx);
                            if let Some(rev) = this.model.typed(this.held.1, &text) {
                                this.held.1 = rev;
                            }
                        }
                        PaneEvent::Copied => {
                            layer::toast(t("common.copied"), cx);
                            orbiterm_ui::announce::announce(t("common.copied"), orbiterm_ui::announce::Weight::Soon, cx);
                        }
                        PaneEvent::Moved => cx.notify(),
                    });
                    if had {
                        pane.focus_handle(cx).focus(window, cx);
                    }
                    self.pane = Some((pane, heard));
                }
            }
            self.held = (text.doc, text.rev);
        }
        if let (Some((pane, _)), Phase::Editor) = (&self.pane, self.st.phase) {
            let editable = self.st.editable;
            pane.update(cx, |p, cx| p.set_editable(editable, cx));
            if self.st.reveal_line != self.revealed
                && let Some(line) = self.st.reveal_line
            {
                pane.update(cx, |p, cx| p.reveal(line, window, cx));
            }
        }
        self.revealed = self.st.reveal_line;
        if self.st.phase == Phase::Picker && (was != Phase::Picker || picked != self.selected()) {
            self.scroll_to_selected();
        }
        if let (Some(field), true) = (&self.filter, self.st.phase == Phase::Picker && was != Phase::Picker) {
            let query = self.st.query.clone();
            field.update(cx, |f, cx| f.set_value(query, window, cx));
            if self.focus.contains_focused(window, cx) {
                field.focus_handle(cx).focus(window, cx);
            }
        }
        cx.notify();
    }

    /// The chosen row of the list, counted with the folders' names above the files.
    fn selected(&self) -> Option<usize> {
        let mut n = 0;
        for g in &self.st.groups {
            n += 1;
            for f in &g.files {
                if f.selected {
                    return Some(n);
                }
                n += 1;
            }
        }
        None
    }

    fn scroll_to_selected(&self) {
        if let Some(i) = self.selected() {
            // The first file shows its folder's name with it.
            self.list.scroll_to_item(if i == 1 { 0 } else { i });
        }
    }

    // ---------- the keys ----------

    fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.focus.contains_focused(window, cx) || self.menu.is_some() {
            return false;
        }
        if self.st.phase == Phase::Editor && k.key == "s" && k.modifiers.secondary(cx) && k.modifiers.number_of_modifiers() == 1 {
            self.save(false, cx);
            return true;
        }
        // The arrows go through the list while the filter has the keyboard.
        if self.st.phase == Phase::Picker && self.filter.as_ref().is_some_and(|f| f.focus_handle(cx).is_focused(window)) && !k.modifiers.modified() {
            match k.key.as_str() {
                "down" => self.model.move_selection(1),
                "up" => self.model.move_selection(-1),
                _ => return false,
            }
            return true;
        }
        self.pane.as_ref().is_some_and(|p| p.0.clone().update(cx, |p, cx| p.key(k, window, cx)))
    }

    /// The keys while the view itself has the keyboard: Esc leaves, and in the list typing filters it.
    fn view_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let plain = !k.modifiers.platform && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.function;
        if !plain {
            return;
        }
        if k.key == "escape" {
            self.leave(window, cx);
            return cx.stop_propagation();
        }
        if self.st.phase != Phase::Picker || !self.focus.is_focused(window) {
            return;
        }
        match k.key.as_str() {
            "down" => self.model.move_selection(1),
            "up" => self.model.move_selection(-1),
            "enter" => self.model.open_selected(),
            _ if self.filter.is_some() => return,
            "backspace" => {
                let mut q = self.st.query.clone();
                q.pop();
                self.model.set_query(&q);
            }
            _ => {
                let Some(typed) = k.key_char.as_deref().filter(|c| !c.chars().any(char::is_control)) else { return };
                self.model.set_query(&format!("{}{typed}", self.st.query));
            }
        }
        cx.stop_propagation();
    }

    fn save(&mut self, force: bool, cx: &mut Context<Self>) {
        // The line of an error is shown again when it is still there.
        self.revealed = None;
        self.model.save(force);
        cx.notify();
    }

    // ---------- unsaved edits ----------

    /// Asks about the edits that aren't saved, if there are any; `then` hears whether they are out of the way.
    pub(crate) fn settle(me: &Entity<Self>, window: &mut Window, cx: &mut App, then: impl FnOnce(bool, &mut App) + 'static) {
        let this = me.read(cx);
        if !this.dirty() {
            return then(true, cx);
        }
        if this.asking.replace(true) {
            return then(false, cx);
        }
        let (model, me) = (this.model.clone(), me.downgrade());
        let done = Settled { then: Some(Box::new(then)), asking: this.asking.clone() };
        let (title, text, mut buttons) = if cfg!(windows) {
            let title = tp("env.ask.title", &[("name", &this.st.open_shown)]);
            (title, t("env.ask.text"), vec![(t("env.dontSave"), ask::Kind::Plain), (t("common.cancel"), ask::Kind::Plain)])
        } else {
            let name = model.open_file().and_then(|rel| rel.rsplit('/').next().map(str::to_owned)).unwrap_or_else(|| t("chat.envSave.fallback"));
            (tp("chat.envSave.title", &[("name", &name)]), t("chat.envSave.text"), vec![(t("chat.dontSave"), ask::Kind::Plain), (t("common.cancel"), ask::Kind::Plain)])
        };
        // Save is the first on the Mac, and at the end of the row on Windows (where Enter takes Cancel).
        let save = if cfg!(windows) { buttons.len() } else { 0 };
        buttons.insert(save, (t("common.save"), ask::Kind::Main));
        let placed = move |answer: Option<usize>| answer.map(|i| (i + 3 - save) % 3);
        ask::system(ask::Look::Plain).sheet().careful().mac_only().ask(title, text, buttons, window, cx, move |answer, _, cx| match placed(answer) {
            Some(0) => {
                let _ = me.update(cx, |this, _| this.revealed = None);
                let (tx, rx) = async_channel::bounded(1);
                model.save_then(false, move |ok| {
                    let _ = tx.send_blocking(ok);
                });
                cx.spawn(async move |cx| {
                    let ok = rx.recv().await == Ok(true);
                    cx.update(|cx| done.tell(ok, cx));
                })
                .detach();
            }
            Some(1) => done.tell(true, cx),
            _ => done.tell(false, cx),
        });
    }

    /// Back to the terminal, asking about unsaved edits first.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        // Asking reads this view: after this update.
        window.defer(cx, move |window, cx| {
            let gone = me.downgrade();
            Self::settle(&me, window, cx, move |ok, cx| {
                if ok {
                    let _ = gone.update(cx, |this, cx| {
                        this.model.close();
                        cx.emit(Closed);
                    });
                }
            });
        });
    }

    fn back_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        window.defer(cx, move |window, cx| {
            let gone = me.downgrade();
            Self::settle(&me, window, cx, move |ok, cx| {
                if ok {
                    let _ = gone.update(cx, |this, _| this.model.back_to_list());
                }
            });
        });
    }
}

/// What the view stands on: the code's own ground, or the window's where the theme draws everything on one.
fn ground() -> Hsla {
    if hand::own() { c("bg") } else { c("code-bg") }
}

impl Render for EnvEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bands: Vec<_> = self.st.bands.clone().iter().enumerate().map(|(i, b)| self.band(i, b, cx)).collect();
        let body: AnyElement = match self.st.phase {
            Phase::Scanning => centred(icons::LOOK, t("env.scanning"), &[]),
            Phase::Empty => centred(icons::DOC, t("env.empty.title"), os::<&[&str]>(&["env.empty.detail"], &["env.empty.detail1.w", "env.empty.detail2.w"])),
            Phase::Picker => self.picker(cx),
            Phase::Editor => div().size_full().children(self.pane.as_ref().map(|p| p.0.clone())).into_any_element(),
        };
        // A file of the list that couldn't be read: its error has no status line there.
        let failed = match &self.st.notice {
            Some(Notice::Error(msg)) if self.st.phase != Phase::Editor => Some(kit::band(m::Tone::Danger, icons::BAD, vec![say(msg.render())], vec![]).id("env-failed").role(Role::Alert).aria_label(msg.render())),
            _ => None,
        };
        let (strip, deleted) = (self.strip(cx), self.deleted(cx));
        // The Mac keeps a little room under the strip always, and as much again over the text's own bands.
        let any = cfg!(target_os = "macos") || !bands.is_empty() || failed.is_some() || deleted.is_some();
        let own = self.st.bands.first().is_some_and(|b| !matches!(b.kind, BandKind::Offer { .. } | BandKind::Ended | BandKind::Linked | BandKind::Missing { .. } | BandKind::Error));
        let above = div().id("env-bands").flex().flex_col().flex_none().gap(r(0.375)).px(r(0.75)).children(bands).children(failed);
        // Windows keeps them to a part of the view, what was deleted among them.
        let (above, deleted) = if cfg!(windows) { (above.pt(r(0.625)).max_h(relative(0.4)).overflow_y_scroll().children(deleted), None) } else { (above.pt(r(if own { 0.75 } else { 0.375 })), deleted) };
        let gap = r(if cfg!(windows) && self.st.phase == Phase::Editor { 0.625 } else { 0.0 });
        let status = (self.st.phase == Phase::Editor).then(|| self.status(cx));
        div()
            .id("env-editor")
            .track_focus(&self.focus)
            .key_context("EnvEditor")
            .role(Role::Group)
            .aria_label(t("env.aria"))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                // Esc the field had no use for: out of the text; the next one leaves the view. The list's filter leaves at once.
                if this.st.phase == Phase::Picker { this.leave(window, cx) } else { this.focus.focus(window, cx) }
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(Self::view_key))
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(ground())
            .map(|d| if cfg!(windows) { d.font_family(kit::sans()).text_size(r(0.8125)) } else { d.rounded(px(6.0)).font_family(mono()).text_size(u(11.5)) })
            .line_height(kit::lines(0.0, 1.45))
            .text_color(c("txt"))
            .child(strip)
            .when(any, |d| d.child(above))
            .children(deleted)
            .child(div().flex_1().min_h_0().pt(gap).child(body))
            .children(status)
            // The Mac's edge lies over the view.
            .when(cfg!(target_os = "macos"), |d| d.child(div().absolute().inset_0().rounded(px(6.0)).border_1().border_color(hair())))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

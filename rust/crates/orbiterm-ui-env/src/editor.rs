//! The env view over a terminal's pane (Swift EnvPanel, EnvBands): the env files of a folder, one of them as text as in VS Code,
//! the bands that need an answer, what was deleted, and the status line.

use crate::kit::{self, Kind as Look, Size, btn, ic, r, say, u};
use crate::text::{PaneEvent, TextPane};
use crate::{icons, link};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::Escape;
use orbiterm_base::{t, tp};
use orbiterm_env::editor::{self as m, BandKind, EditorModel, Notice, Phase, SyncWord};
use orbiterm_env::files::Kind;
use orbiterm_env::kit::os_key;
use orbiterm_env::{EnvSync, files};
use orbiterm_ui::ask;
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{c, ca, hair, layer, mono, one_line, shape, tip};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// The view wants the terminal back.
pub struct Closed;

pub struct EnvEditor {
    model: Arc<EditorModel>,
    sync: Arc<EnvSync>,
    folder: String,
    /// The terminal it is over: the file that is open here is opened again when the view comes back over it.
    session: String,
    st: m::EditorState,
    pane: Option<(Entity<TextPane>, Subscription)>,
    /// The document and the revision the field holds.
    held: (u64, u64),
    /// The error line that was shown already.
    revealed: Option<usize>,
    focus: FocusHandle,
    list: ScrollHandle,
    /// The question about unsaved edits is on the screen.
    asking: Rc<Cell<bool>>,
    menu: Option<(Entity<Menu>, Subscription)>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Closed> for EnvEditor {}

impl Focusable for EnvEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.pane.as_ref().map_or_else(|| self.focus.clone(), |p| p.0.focus_handle(cx))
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
    pub(crate) fn new(sync: Arc<EnvSync>, folder: &str, session: &str, last: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = EditorModel::new(&sync, folder, last);
        let env = crate::rev_source(cx);
        let me = cx.weak_entity();
        let subs = vec![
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
        EnvEditor {
            st: model.state(),
            model,
            sync,
            folder: folder.to_owned(),
            session: session.to_owned(),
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

    pub(crate) fn folder(&self) -> &str {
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
            crate::remember(&self.session, &self.folder, self.model.open_file(), cx);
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
        let name = model.open_file().and_then(|rel| rel.rsplit('/').next().map(str::to_owned)).unwrap_or_else(|| t("chat.envSave.fallback"));
        let buttons = vec![(t("common.save"), ask::Kind::Main), (t("chat.dontSave"), ask::Kind::Plain), (t("common.cancel"), ask::Kind::Plain)];
        ask::system(ask::Look::Plain).sheet().mac_only().ask(tp("chat.envSave.title", &[("name", &name)]), t("chat.envSave.text"), buttons, window, cx, move |answer, _, cx| match answer {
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

    // ---------- the strip ----------

    fn strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let st = &self.st;
        let editing = st.phase == Phase::Editor;
        let title = if editing { st.open_shown.clone() } else { st.folder.clone() };
        let dim = || c("txt3");
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.625))
            .h(r(2.75))
            .pl(r(0.625))
            .pr(r(0.75))
            .border_b_1()
            .border_color(hair())
            .child(btn("env-back", t("env.strip.terminal"), Look::Second, Size::Sm).icon(icons::BACK).help(t(if cfg!(windows) { "env.strip.back.w" } else { "env.strip.back.help" })).click(cx.listener(|this, _, window, cx| this.leave(window, cx))))
            .when(editing && st.has_list, |d| {
                d.child(btn("env-files", t("env.strip.files"), Look::Second, Size::Sm).icon(icons::LIST).help(t("env.strip.files.help")).click(cx.listener(|this, _, window, cx| this.back_to_list(window, cx))))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(r(0.5))
                    .font_family(mono())
                    .text_size(r(0.8125))
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(dim()).child(t("env.editor.strip.env")))
                    .child(div().flex_none().text_color(dim()).child("\u{b7}"))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_middle().font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(title))
                    .when(st.dirty, |d| d.child(div().id("env-dot").flex_none().size(r(0.4375)).rounded_full().bg(c("amber")).role(Role::Image).aria_label(t("env.unsaved")).tooltip(tip(t("env.unsaved"))))),
            )
            .when(st.masked, |d| {
                d.child(word("env-hidden", icons::EYE_OFF, t("env.hidden"), dim(), dim()).tooltip(tip(t("env.hidden.help"))))
            })
            .when_some(st.sync.filter(|_| editing), |d, w| {
                let (svg, icon) = match w {
                    SyncWord::Offline => (icons::OFFLINE, c("amber")),
                    SyncWord::Syncing => (icons::SYNC, c("accent-soft")),
                    SyncWord::Synced => (icons::CHECK, c("accent-soft")),
                };
                d.child(word("env-sync", svg, t(w.key()), icon, if w == SyncWord::Offline { c("amber") } else { dim() }))
            })
            .when(editing || st.phase == Phase::Picker, |d| d.child(self.share_button(cx)))
    }

    /// Share, with the pictures of who it is shared with once it is.
    fn share_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let share = &self.st.share;
        let folder = self.folder.clone();
        let open = move |window: &mut Window, cx: &mut App| crate::share_button(&folder, window, cx);
        if !share.linked {
            return btn("env-share", t("env.share.button"), Look::Primary, Size::Md).icon(icons::PERSON_ADD).help(t("env.share.button.help")).click(move |_, window, cx| open(window, cx)).into_any_element();
        }
        let names: Vec<String> = share.people.iter().map(|p| p.name.clone()).collect();
        let faces = kit::faces(&share.faces, 1.375, 3, c("code-bg"), cx);
        div()
            .id("env-share")
            .role(Role::Button)
            .aria_label(t("env.share.button"))
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.5))
            .h(r(2.0))
            .pl(r(0.375))
            .pr(r(0.75))
            .rounded_full()
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(ca("accent", 0.12))
            .font_family(kit::sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(0.8125))
            .text_color(c("accent-pale"))
            .cursor(shape::pointer())
            .tab_index(0)
            .focus_visible(|s| s.border_color(c("hi")))
            .hover(|s| s.bg(ca("accent", 0.22)))
            .tooltip(tip(tp("env.share.button.shared.help", &[("names", &names.join(", "))])))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| open(window, cx))
            .child(faces)
            .child(t("env.share.button"))
            .into_any_element()
    }

    // ---------- the bands ----------

    fn band(&self, i: usize, b: &m::Band, cx: &mut Context<Self>) -> Div {
        let act = |id: &'static str, label: String, look: Look| btn((id, i), label, look, Size::Sm);
        let (folder, sync, model) = (self.folder.clone(), self.sync.clone(), self.model.clone());
        let mut words = vec![];
        let mut actions: Vec<AnyElement> = vec![];
        let mut add = |b: kit::Btn| actions.push(b.into_any_element());
        let svg = match b.kind.clone() {
            BandKind::Offer { share, root } => {
                let (id, to) = (share.id.clone(), root.clone());
                add(act("band-go", t("env.share.offer.go"), Look::Primary).click(move |_, window, cx| link::from_offer(&id, &to, window, cx)));
                add(act("band-no", t("env.share.offer.dismiss"), Look::Second).click(move |_, _, _| sync.dismiss_offer(&share.id, &root)));
                icons::PEOPLE
            }
            BandKind::Ended => {
                add(act("band-ok", t("common.ok"), Look::Second).click(move |_, _, _| sync.dismiss_ended()));
                icons::PERSON_OFF
            }
            BandKind::Linked => {
                add(act("band-ok", t("common.ok"), Look::Second).click(move |_, _, _| sync.dismiss_linked_note()));
                icons::CHECK_ROUND
            }
            BandKind::Missing { path } => {
                add(act("band-stop", t("env.share.file.stopHere"), Look::Second).click(move |_, _, _| sync.stop_syncing_here(&folder, &path)));
                icons::DOC_DOTS
            }
            BandKind::Error => icons::BAD,
            BandKind::HardLinked => icons::CHAIN,
            BandKind::ChangedOnDisk => {
                add(act("band-load", t("env.loadDisk"), Look::Second).click(move |_, _, _| model.reload(true)));
                add(act("band-keep", t("env.keepMine"), Look::Primary).click(cx.listener(|this, _, _, cx| this.save(true, cx))));
                icons::WARN
            }
            BandKind::Held { people } => {
                if !people.is_empty() {
                    words.push(kit::faces(&people, 1.25, 2, c("code-bg"), cx).into_any_element());
                }
                add(act("band-save", t("env.band.held.save"), Look::Second).key(if cfg!(target_os = "macos") { "\u{2318}S" } else { "Ctrl+S" }).click(cx.listener(|this, _, _, cx| this.save(false, cx))));
                icons::CLOCK
            }
            BandKind::FileLocked | BandKind::OnlyMe { .. } => icons::LOCK,
            BandKind::LoneCr => icons::WARN,
            BandKind::Danger { name } => {
                words.push(kit::var(&name).into_any_element());
                let (apply, n) = (model.clone(), name.clone());
                add(act("band-skip", t("env.share.danger.skip"), Look::Second).click(move |_, _, _| model.skip_danger(&name)));
                add(act("band-apply", t("env.share.danger.apply"), Look::Primary).click(move |_, _, _| apply.resolve(&n, true)));
                icons::WARN
            }
            BandKind::Unwritable { name } => {
                words.push(kit::var(&name).into_any_element());
                add(act("band-skip", t("env.share.danger.skip"), Look::Primary).click(move |_, _, _| model.skip_danger(&name)));
                icons::WARN
            }
            BandKind::Conflict { name, .. } => {
                words.push(kit::var(&name).into_any_element());
                let (mine, n) = (model.clone(), name.clone());
                let pair = kit::pair(i, (t("env.share.conflict.theirs"), move |_: &mut Window, _: &mut App| model.resolve(&name, true)), (t("env.share.conflict.mine"), move |_: &mut Window, _: &mut App| mine.resolve(&n, false)));
                actions.push(pair.into_any_element());
                icons::WARN
            }
        };
        words.push(say(b.text.render()));
        if let BandKind::Conflict { tail: Some(tail), .. } = &b.kind {
            // Only the last four characters of their value, as the server sends it: never the whole of it.
            words.push(
                div()
                    .id(("band-peek", i))
                    .flex_none()
                    .px(r(0.5))
                    .py(r(0.125))
                    .rounded(r(0.375))
                    .bg(ca("deep", 0.5))
                    .font_family(mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(r(0.75))
                    .text_color(c("txt3"))
                    .tooltip(tip(t("env.band.theirs.peek.help")))
                    .child(crate::track::tight(tp("env.band.theirs.peek", &[("tail", tail)]), 0.1))
                    .into_any_element(),
            );
        }
        kit::band(b.tone, svg, words, actions)
    }

    // ---------- the list ----------

    fn picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let st = &self.st;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (g, group) in st.groups.iter().enumerate() {
            let name = if group.folder.is_empty() {
                let own = if st.masked { st.folder.clone() } else { self.folder.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(&self.folder).to_owned() };
                tp("env.group.thisFolder", &[("name", &own)])
            } else {
                group.shown.clone()
            };
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.0))
                    .px(u(14.0))
                    .pt(u(10.0))
                    .pb(u(4.0))
                    .text_size(u(10.5))
                    .text_color(c("amber"))
                    .child(ic(icons::FOLDER, 0.75, c("amber")))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().text_color(c("dim")).child(group.files.len().to_string()))
                    .into_any_element(),
            );
            for (i, f) in group.files.iter().enumerate() {
                rows.push(self.file_row(g * 1000 + i, f, cx));
            }
        }
        let nothing = rows.is_empty();
        let count = st.file_count.to_string();
        if st.truncated {
            rows.push(div().p(u(14.0)).text_size(u(10.0)).text_color(c("dim")).child(tp("env.truncated", &[("max", &files::MAX_FILES.to_string())])).into_any_element());
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(8.0))
                    .h(u(34.0))
                    .px(u(14.0))
                    .border_b_1()
                    .border_color(hair())
                    .child(ic(icons::LOOK, 0.8, c("txt3")))
                    .child(one_line(if st.query.is_empty() { tp("env.filter.placeholder", &[("count", &count)]) } else { st.query.clone() }).flex_1().text_color(if st.query.is_empty() { c("dim") } else { c("hi") }))
                    .child(div().flex_none().text_size(u(10.0)).text_color(c("dim")).child(t("env.picker.hint"))),
            )
            .child(if nothing {
                centred(icons::LOOK, tp("env.noMatch", &[("query", &st.query)]), None)
            } else {
                div().id("env-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.list).py(u(6.0)).children(rows).into_any_element()
            })
            .into_any_element()
    }

    fn file_row(&self, n: usize, f: &m::PickerFile, cx: &mut Context<Self>) -> AnyElement {
        let template = f.file.kind == Kind::Template;
        let badge = |text: String| div().flex_none().px(u(5.0)).py(u(1.0)).rounded(u(3.0)).border_1().border_color(c("dim")).text_size(u(9.5)).text_color(c("txt3")).child(text);
        let count = f.file.keys.to_string();
        let (rel, again, too, unshare) = (f.file.rel.clone(), f.file.rel.clone(), f.file.rel.clone(), f.file.rel.clone());
        let act = |id: &'static str, key: &str| btn((id, n), t(key), Look::Primary, Size::Xs);
        div()
            .id(("env-file", n))
            .role(Role::Button)
            .aria_label(tp(if template { "env.file.a11y.template" } else { "env.file.a11y" }, &[("name", &f.file.name), ("count", &count)]))
            .relative()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(30.0))
            .px(u(14.0))
            .cursor(shape::pointer())
            .when(f.selected, |d| d.bg(ca("accent", 0.16)).child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(c("accent"))))
            .when(!f.selected, |d| d.hover(|s| s.bg(ca("accent", 0.07))))
            .on_click(cx.listener(move |this, _, _, _| this.model.open(&rel)))
            .when(f.can_unshare, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        let (sync, folder, rel) = (this.sync.clone(), this.folder.clone(), unshare.clone());
                        let menu = Menu::mac_system(vec![Item::new(t("env.share.file.unshare"), move |_, _| sync.unshare_file(&folder, &rel))], ev.position, window, cx);
                        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
                            this.menu = None;
                            this.focus.focus(window, cx);
                            cx.notify();
                        });
                        this.menu = Some((menu, gone));
                        cx.notify();
                    }),
                )
            })
            .child(ic(if template { icons::DOC_DOTS } else if f.file.kind == Kind::Envrc { icons::TERMINAL } else { icons::DOC_LINES }, 0.875, if template { c("txt3") } else { c("accent") }))
            .child(one_line(f.file.name.clone()).flex_none().max_w(relative(0.5)).font_weight(FontWeight::SEMIBOLD).text_color(if template { c("txt3") } else { c("hi") }))
            .when(template, |d| d.child(badge(t("env.badge.template"))))
            .when(f.file.kind == Kind::Envrc, |d| d.child(badge(t("env.badge.direnv"))))
            .when(f.file.hard_linked, |d| d.child(badge(t("env.badge.hardLink"))))
            .children(if f.ignored { Some("env.share.file.notHere") } else if f.shared { Some("env.share.file.shared") } else if f.can_share { Some("env.share.file.notShared") } else { None }.map(|k| badge(t(k))))
            .child(div().flex_1())
            .child(div().flex_none().text_color(c("txt3")).child(kit::count("env.variables", f.file.keys)))
            .child(div().flex_none().min_w(u(74.0)).text_align(TextAlign::Right).text_color(c("dim")).child(kit::ago(f.file.mtime)))
            .when(f.ignored, |d| d.child(act("env-again", "env.share.file.syncAgain").click(cx.listener(move |this, _, _, _| this.sync.sync_here_again(&this.folder, &again)))))
            .when(f.can_share, |d| d.child(act("env-too", "env.share.file.shareToo").click(cx.listener(move |this, _, _, _| this.sync.share_file(&this.folder, &too)))))
            .into_any_element()
    }

    // ---------- under the bands ----------

    /// What was deleted in the last 14 days, with Restore.
    fn deleted(&self, cx: &mut Context<Self>) -> Option<Div> {
        let st = &self.st;
        if st.deleted.is_empty() || st.phase != Phase::Editor {
            return None;
        }
        let small = |id: ElementId, label: String| btn(id, label, Look::Second, Size::Xs);
        let rows = st.deleted.iter().enumerate().filter(|_| st.show_deleted).map(|(i, d)| {
            let (name, version) = (d.name.clone(), d.version);
            let when = d.at.map(|at| format!(" \u{b7} {}", kit::ago(at))).unwrap_or_default();
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("txt")).child(d.name.clone()))
                .child(one_line(format!("{}{when}", d.by)).flex_1().text_color(c("dim")))
                .child(small(("env-restore", i).into(), t("env.share.deleted.restore")).click(cx.listener(move |this, _, _, _| this.model.restore(&name, version))))
        });
        let rows: Vec<_> = rows.collect();
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(u(4.0))
                .px(u(14.0))
                .pt(u(6.0))
                .pb(u(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .child(div().text_color(c("txt3")).child(kit::count("env.share.deleted.summary", st.deleted.len())))
                        .child(small("env-deleted".into(), t(if st.show_deleted { "common.close" } else { "env.share.deleted.show" })).click(cx.listener(|this, _, _, _| this.model.toggle_deleted()))),
                )
                .children(rows),
        )
    }

    /// Where the cursor is, and what just happened: else what a friend changed, how the share is doing, or the hint.
    fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let st = &self.st;
        let (line, col) = self.pane.as_ref().map_or((1, 1), |p| p.0.read(cx).place());
        let said = |svg, text: String, color: Hsla| word("env-said", svg, text, color, color).into_any_element();
        let tail = match &st.notice {
            Some(Notice::Saved) => said(icons::CHECK, t("env.status.saved"), c("green")),
            Some(Notice::Reloaded) => said(icons::AGAIN, t("env.status.reloaded"), c("accent-pale")),
            Some(Notice::Error(msg)) => said(icons::BAD, msg.render(), c("red")),
            _ => match (&st.applied, st.sync) {
                (Some(line), _) => div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(r(0.5))
                    .child(one_line(line.render()).text_color(c("accent-pale")))
                    .child(btn("env-undo", t("env.share.undo"), Look::Second, Size::Xs).click(cx.listener(|this, _, _, _| this.sync.undo_applied())))
                    .into_any_element(),
                (None, Some(SyncWord::Offline)) => div().text_color(c("amber")).child(t("env.share.offline")).into_any_element(),
                (None, Some(SyncWord::Syncing)) => div().text_color(c("txt3")).child(t("env.share.syncing")).into_any_element(),
                _ => one_line(t(&os_key("env.status.hint"))).text_color(c("txt3")).into_any_element(),
            },
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.75))
            .h(r(2.0))
            .px(r(0.75))
            .border_t_1()
            .border_color(hair())
            .font_family(kit::sans())
            .text_size(r(0.75))
            .child(div().flex_none().text_color(c("txt3")).child(tp("env.status.cursor", &[("line", &line.to_string()), ("col", &col.to_string())])))
            .child(div().flex().flex_1().min_w_0().justify_end().child(tail))
    }
}

/// An icon and a word or two, small.
fn word(id: &'static str, svg: &'static str, text: String, icon: Hsla, color: Hsla) -> Stateful<Div> {
    div().id(id).flex().min_w_0().flex_shrink_0().items_center().gap(r(0.375)).font_family(kit::sans()).text_size(r(0.75)).text_color(color).child(ic(svg, 0.8, icon)).child(one_line(text))
}

/// A state without a file.
fn centred(svg: &'static str, text: String, detail: Option<String>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(u(8.0))
        .p(u(24.0))
        .child(ic(svg, 1.5, c("txt3")))
        .child(div().text_color(c("txt")).text_center().child(text))
        .children(detail.map(|d| div().max_w(u(460.0)).text_size(u(10.5)).text_center().text_color(c("txt3")).child(d)))
        .into_any_element()
}

impl Render for EnvEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bands: Vec<Div> = self.st.bands.clone().iter().enumerate().map(|(i, b)| self.band(i, b, cx)).collect();
        let body: AnyElement = match self.st.phase {
            Phase::Scanning => centred(icons::LOOK, t("env.scanning"), None),
            Phase::Empty => {
                let detail = if cfg!(windows) { format!("{} {}", t("env.empty.detail1.w"), t("env.empty.detail2.w")) } else { t("env.empty.detail") };
                centred(icons::DOC, t("env.empty.title"), Some(detail))
            }
            Phase::Picker => self.picker(cx),
            Phase::Editor => div().size_full().children(self.pane.as_ref().map(|p| p.0.clone())).into_any_element(),
        };
        // A file of the list that couldn't be read: its error has no status line there.
        let failed = match &self.st.notice {
            Some(Notice::Error(msg)) if self.st.phase != Phase::Editor => Some(kit::band(m::Tone::Danger, icons::BAD, vec![say(msg.render())], vec![])),
            _ => None,
        };
        let any = !bands.is_empty() || failed.is_some();
        let (strip, deleted) = (self.strip(cx), self.deleted(cx));
        let status = (self.st.phase == Phase::Editor).then(|| self.status(cx));
        div()
            .id("env-editor")
            .track_focus(&self.focus)
            .key_context("EnvEditor")
            .role(Role::Group)
            .aria_label(t("env.aria"))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                // Esc the field had no use for: out of the text; the next one leaves the view.
                this.focus.focus(window, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(Self::view_key))
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .rounded(px(6.0))
            .border_1()
            .border_color(hair())
            .bg(c("code-bg"))
            .font_family(mono())
            .text_size(u(11.5))
            .text_color(c("txt"))
            .child(strip)
            .when(any, |d| d.child(div().flex().flex_col().flex_none().gap(r(0.375)).px(r(0.75)).pt(r(0.375)).children(bands).children(failed)))
            .children(deleted)
            .child(div().flex_1().min_h_0().child(body))
            .children(status)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

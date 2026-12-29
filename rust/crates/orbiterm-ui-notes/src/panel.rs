//! A note as a page: its strip, the editor, its line when it is shared. The dashboard's notes panel (the pinned note) and a note's
//! own window.

use crate::aibar::Bar;
use crate::editor::{EditorEvent, NoteEditor};
use crate::share::ShareSheet;
use crate::state::{self, NotesEvent};
use crate::trust::Trust;
use crate::{c, ca, pt, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_notes::library::Brief;
use orbiterm_notes::sync::{Joined, ProviderEvent};
use orbiterm_ui::{ask, layer, shape};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// A shared note's line to the server.
pub(crate) struct Line {
    pub joined: Joined,
    /// "connecting", "live", "offline", "busy" or "big".
    pub status: String,
    pub was_live: bool,
    /// Since when it isn't live.
    pub down: Option<Instant>,
    /// Who was here when it was last live.
    pub here: Vec<Person>,
    slow: bool,
    _heard: Task<()>,
}

/// Somebody else in the note now.
#[derive(Clone, PartialEq)]
pub(crate) struct Person {
    pub id: String,
    pub name: String,
    pub color: Hsla,
    /// Their AI at work here: (its name, it waits).
    pub ai: Option<(String, bool)>,
}

pub struct NotePanel {
    pub(crate) id: Option<String>,
    editor: Option<Entity<NoteEditor>>,
    pub(crate) window_note: bool,
    focus: FocusHandle,
    pub(crate) brief: Option<Brief>,
    /// Something the strip says may be another now.
    stale: bool,
    saved: bool,
    pub(crate) line: Option<Line>,
    /// Since when a shared note has no line at all.
    pub(crate) opened: Instant,
    /// Draws the strip again when a chip's or a mark's time comes.
    pub(crate) later: Option<Task<()>>,
    /// Draws the strip again once "5 min ago" is over.
    ago: Option<Task<()>>,
    pub(crate) trust: Trust,
    pub(crate) bar: Bar,
    pub(crate) sheet: Option<(Entity<ShareSheet>, Subscription)>,
    pub(crate) closing: bool,
    /// How wide it is, in pixels at a text size of 100 %.
    width: Rc<Cell<f32>>,
    _events: Option<Subscription>,
    _ed: Option<Subscription>,
}

impl Focusable for NotePanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.as_ref().map_or_else(|| self.focus.clone(), |e| e.read(cx).focus_handle(cx))
    }
}

impl NotePanel {
    /// The dashboard's panel: the pinned note, whichever that is.
    pub fn pinned(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut me = Self::empty(false, window, cx);
        me.follow(window, cx);
        me
    }

    /// The note of a window of its own.
    pub fn windowed(id: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut me = Self::empty(true, window, cx);
        me.show(id, window, cx);
        me
    }

    fn empty(window_note: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let events = state::global(cx).map(|notes| cx.subscribe_in(&notes, window, |this: &mut Self, _, ev: &NotesEvent, window, cx| this.told(ev, window, cx)));
        NotePanel {
            id: None,
            editor: None,
            window_note,
            focus: cx.focus_handle(),
            brief: None,
            stale: true,
            saved: true,
            line: None,
            opened: Instant::now(),
            later: None,
            ago: None,
            trust: Trust::default(),
            bar: Bar::default(),
            sheet: None,
            closing: false,
            width: Default::default(),
            _events: events,
            _ed: None,
        }
    }

    pub fn note_id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn editor(&self) -> Option<&Entity<NoteEditor>> {
        self.editor.as_ref()
    }

    /// The note's first line with words in it (as it is typed), else the name it was made with.
    pub fn name(&self, cx: &App) -> String {
        let Some(b) = &self.brief else { return String::new() };
        match self.editor.as_ref().map(|e| e.read(cx).title()) {
            Some(t) if t.is_empty() => b.given.clone(),
            Some(t) => t,
            None => b.name.clone(),
        }
    }

    pub(crate) fn focus_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| e.focus(window, cx));
        }
    }

    /// `n` pixels of the original's style sheet on this screen is what `pt` gives; this is the panel's width in them.
    pub(crate) fn wide(&self) -> f32 {
        if self.width.get() > 0.0 { self.width.get() } else { 560.0 }
    }

    // ---------- which note ----------

    /// The dashboard's note: the pinned one, unless it is out in its own window.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_note {
            return;
        }
        let Some(lib) = state::library(cx) else { return };
        let pinned = lib.pinned();
        let id = match lib.brief(&pinned) {
            Some(_) => pinned,
            None => lib.cards().first().map(|r| r.id.clone()).unwrap_or_else(|| lib.new_note(None)),
        };
        let out = window::windows(cx).contains_key(&id) || lib.brief(&id).is_some_and(|b| b.in_window);
        if self.id.as_deref() == Some(&id) && self.editor.is_some() != out {
            return;
        }
        let had = self.editor.as_ref().is_some_and(|e| e.read(cx).is_focused(window));
        if out {
            self.drop_note(cx);
            self.id = Some(id);
            self.look(cx);
        } else {
            self.show(&id, window, cx);
            if had {
                self.focus_text(window, cx);
            }
        }
        cx.notify();
    }

    fn drop_note(&mut self, cx: &mut Context<Self>) {
        (self.editor, self._ed, self.line, self.sheet) = (None, None, None, None);
        self.bar = Bar::default();
        self.trust = Trust::default();
        cx.notify();
    }

    fn show(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_note(cx);
        self.id = Some(id.to_owned());
        self.opened = Instant::now();
        let wn = self.window_note;
        let ed = cx.new(|cx| NoteEditor::new(id, wn, window, cx));
        self._ed = Some(cx.subscribe_in(&ed, window, |this, ed, ev: &EditorEvent, window, cx| match ev {
            EditorEvent::Edited => {
                this.stale = true;
                this.tell_place(ed, window, cx);
                cx.notify();
            }
            EditorEvent::Caret => this.tell_place(ed, window, cx),
            EditorEvent::Say(s) => layer::toast(s.clone(), cx),
            EditorEvent::Leave => window.blur(cx),
        }));
        self.editor = Some(ed);
        self.look(cx);
        self.join(window, cx);
        self.look_ai(cx);
        self.first_word(cx);
    }

    /// What the strip says, asked again.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.stale = false;
        self.brief = self.id.as_deref().and_then(|id| state::library(cx)?.brief(id));
    }

    fn told(&mut self, ev: &NotesEvent, window: &mut Window, cx: &mut Context<Self>) {
        let own = |id: &String| self.id.as_ref() == Some(id);
        match ev {
            NotesEvent::Saved(ok) => {
                // What was typed has its time now.
                (self.saved, self.stale) = (*ok, true);
                cx.notify();
            }
            NotesEvent::Board => {
                let shared = self.shared().is_some();
                self.look(cx);
                self.follow(window, cx);
                if self.shared().is_some() != shared && self.editor.is_some() {
                    self.shared_changed(window, cx);
                }
                self.look_ai(cx);
                cx.notify();
            }
            NotesEvent::Changed(id) if own(id) => {
                self.stale = true;
                self.look_ai(cx);
                cx.notify();
            }
            NotesEvent::AiHere => self.look_ai(cx),
            NotesEvent::Online | NotesEvent::OtherAccount(_) => {
                self.join(window, cx);
                cx.notify();
            }
            // Its text is on nobody's screen a moment longer.
            NotesEvent::Deleted(id) | NotesEvent::Gone { id, .. } if own(id) => {
                self.drop_note(cx);
                self.id = None;
                if self.window_note {
                    let id = id.clone();
                    cx.defer(move |cx| window::close_window(&id, cx));
                } else {
                    self.follow(window, cx);
                }
            }
            _ => {}
        }
    }

    // ---------- the line of a shared note ----------

    pub(crate) fn shared(&self) -> Option<&Value> {
        self.brief.as_ref()?.shared.as_ref()
    }

    /// The note was just shared, or isn't any more.
    fn shared_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.line = None;
        self.opened = Instant::now();
        self.join(window, cx);
        self.first_word(cx);
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.line.is_some() || self.shared().is_none() || self.editor.is_none() {
            return;
        }
        let (Some(id), Some(sharing)) = (self.id.clone(), state::sharing(cx)) else { return self.wait_chip(cx) };
        let (tx, rx) = async_channel::unbounded::<ProviderEvent>();
        let Some(joined) = sharing.join(&id, Arc::new(move |e: &ProviderEvent| drop(tx.try_send(e.clone())))) else { return self.wait_chip(cx) };
        let heard = cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                // Everything that came meanwhile is one drawing.
                let mut all = vec![ev];
                while let Ok(ev) = rx.try_recv() {
                    all.push(ev);
                }
                if this.update_in(cx, |p, window, cx| all.iter().for_each(|e| p.heard(e, window, cx))).is_err() {
                    break;
                }
            }
        });
        self.line = Some(Line { joined, status: "connecting".into(), was_live: false, down: Some(Instant::now()), here: Vec::new(), slow: false, _heard: heard });
        self.wait_chip(cx);
        self.tell_ai(cx);
    }

    fn heard(&mut self, ev: &ProviderEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(line), Some(ed)) = (&mut self.line, self.editor.clone()) else { return };
        match ev {
            ProviderEvent::Status(s) => {
                line.status = s.clone();
                if s == "live" {
                    line.down = None;
                    if !std::mem::replace(&mut line.was_live, true) {
                        tracing::debug!("a shared note's line is live");
                    }
                    ed.update(cx, |e, cx| e.line_live(cx));
                    self.tell_place(&ed, window, cx);
                } else {
                    line.down.get_or_insert_with(Instant::now);
                }
                self.wait_chip(cx);
                // (The server says who is here before the line is live.)
                self.look_people(cx);
            }
            ProviderEvent::Cursors | ProviderEvent::Hello(_) => {
                let others = self.look_people(cx);
                if !others {
                    return;
                }
            }
            ProviderEvent::Error(code) if code != "too_big" && !std::mem::replace(&mut line.slow, true) => layer::toast(t("notes.sync.slow"), cx),
            // (Members, meta and gone come through the library's events.)
            _ => {}
        }
        cx.notify();
    }

    /// Who is in the note; whether that is another now. (Everybody says they are here again every 15 seconds.)
    fn look_people(&mut self, cx: &mut Context<Self>) -> bool {
        let me = state::me(cx);
        let (Some(line), Some(ed)) = (&mut self.line, &self.editor) else { return false };
        if line.status != "live" {
            ed.update(cx, |e, cx| e.set_others(Vec::new(), cx));
            return true;
        }
        let others = line.joined.others();
        let mut here: Vec<Person> = Vec::new();
        for (_, state) in &others {
            let Ok(v) = serde_json::from_str::<Value>(state) else { continue };
            let text = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default();
            let id = text("/u/id");
            if id.is_empty() || me.as_deref() == Some(id) {
                continue;
            }
            let ai = Some(text("/a/by")).filter(|b| !b.is_empty()).map(|b| (b.chars().take(24).collect(), text("/a/s") == "waiting"));
            match here.iter_mut().find(|p| p.id == id) {
                Some(p) => p.ai = p.ai.take().or(ai),
                None => here.push(Person { id: id.to_owned(), name: text("/u/name").to_owned(), color: face_color(id, text("/u/color"), self.brief.as_ref()), ai }),
            }
        }
        // In the order they came.
        let order = |p: &Person| line.here.iter().position(|o| o.id == p.id).unwrap_or(usize::MAX);
        here.sort_by_key(order);
        let changed = here != line.here;
        line.here = here;
        ed.update(cx, |e, cx| e.set_others(others, cx));
        if changed {
            self.look_ai(cx);
        }
        changed
    }

    fn tell_place(&mut self, ed: &Entity<NoteEditor>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = &self.line {
            line.joined.set_cursor(ed.read(cx).cursor_state(window));
        }
    }

    /// Somebody of the note: the page goes to where they are.
    pub(crate) fn go_to(&mut self, person: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| e.show_person(person, window, cx));
        }
    }

    // ---------- the strip ----------

    fn strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let own = self.window_note;
        let streamer = state::streamer(cx);
        // On a stream nobody reads the note's first line in its window.
        let name = if own && streamer { t("notes.windowTitle") } else { self.name(cx) };
        let unsaved = (!self.saved).then(|| state::library(cx).map(|l| l.unsaved()).unwrap_or_default());
        let mut meta: Vec<String> = unsaved.iter().map(|_| t("notes.unsaved.short")).collect();
        let written = self.editor.as_ref().is_none_or(|e| e.read(cx).blocks().iter().any(|b| b.kind != "p" || !b.text.is_empty()));
        if let Some(b) = &self.brief {
            if !own {
                meta.push(name.clone());
                meta.extend(b.project.clone());
            }
            if b.changed > 0.0 && written {
                meta.push(tp("notes.edited", &[("when", &state::ago(b.changed))]));
                self.ago = state::ago_holds(b.changed).map(|left| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(left).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                });
            }
        }
        let chip = self.chip(cx);
        let quiet = self.trust.speaks() || (own && (chip.is_some() || self.wide() < 336.0));
        let meta = (!quiet && (own || !streamer)).then(|| {
            div()
                .id("note-meta")
                .min_w_0()
                .child(orbiterm_ui::one_line(meta.join(" · ")).text_color(shape::meta_color().unwrap_or_else(|| c("dim"))))
                .when_some(unsaved, |d, why| d.tooltip(orbiterm_ui::tip(tp("notes.unsaved.title", &[("error", &why)]))))
        });
        let away = self.editor.is_none();
        let items = if away { self.back_item(cx).into_iter().collect() } else { self.strip_items(chip, window, cx) };
        let given = self.brief.as_ref().is_some_and(|b| b.given == name);
        let hint = if given { t("notes.nameHint") } else { name.clone() };
        let tag = if own { shape::tag_window(name) } else { shape::tag(t("app.panel.notes"), None) }.max_w_full().overflow_hidden().whitespace_nowrap().text_ellipsis();
        // In the dashboard the strip's word stays whole; the grey line beside it gives way.
        let label = div().id("note-name").child(tag).map(|d| if own { d.min_w_0().tooltip(orbiterm_ui::tip(hint)) } else { d.flex_none() });
        if own {
            let high = pt(28.0).max(px(if cfg!(windows) { orbiterm_ui::caption::HEIGHT } else { 0.0 }));
            let bar = div()
                .id("note-bar")
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(pt(6.0))
                .h(high)
                .pl(pt(12.0))
                .pr(pt(6.0))
                .border_b_1()
                .border_color(ca("accent", 0.25))
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                .child(label.max_w(relative(0.55)).mr(pt(4.0)))
                .child(div().flex_1().min_w_0().text_size(pt(10.5)).children(meta))
                .children(items);
            return orbiterm_ui::caption::with_buttons(bar, orbiterm_ui::caption::Controls::ALL, window, cx).h(high).flex_none().into_any_element();
        }
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(19.0))
            .border_b_1()
            .border_color(shape::header_rule())
            .children(shape::header_ground())
            .child(label)
            .child(div().flex_1())
            .child(div().min_w_0().px(px(7.0)).text_size(crate::em(0.9)).children(meta))
            .children(items)
            .children(crate::motion::sweep(window, cx))
            .into_any_element()
    }

    /// A button of the strip: only an icon.
    pub(crate) fn mini(&self, id: &'static str, svg: &'static str, label: String, on: bool) -> Stateful<Div> {
        self.mini_with(id, label, on, |color| svg_icon(svg, 14.0, color).into_any_element())
    }

    /// The same with a glyph of the icon font, as the page draws these.
    pub(crate) fn mini_code(&self, id: &'static str, code: char, label: String, on: bool) -> Stateful<Div> {
        self.mini_with(id, label, on, move |color| div().font_family("codicon").text_size(pt(14.0)).line_height(relative(1.0)).text_color(color).child(code.to_string()).into_any_element())
    }

    fn mini_with(&self, id: &'static str, label: String, on: bool, icon: impl FnOnce(Hsla) -> AnyElement) -> Stateful<Div> {
        let side = if self.window_note { 24.0 } else { 19.0 };
        let label = SharedString::from(label);
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(side))
            .rounded(pt(4.0))
            .cursor(shape::pointer())
            .role(Role::Button)
            .aria_label(label.clone())
            .tooltip(orbiterm_ui::tip(label))
            .when(on, |d| d.bg(ca("accent", 0.22)))
            .hover(move |s| s.bg(ca(if id == "note-delete" { "red" } else { "accent" }, 0.18)))
            // The strip under it drags the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(icon(c(if on { "accent" } else { "dim" })))
    }

    /// Asks, then deletes the note. A shared one of mine is taken from everybody first.
    pub(crate) fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = &self.id {
            ask_delete(id, true, window, cx);
        }
    }
}

/// "Delete note?" with what it means for the others in it: in the system's box from the note's own window.
pub(crate) fn ask_delete(id: &str, own: bool, window: &mut Window, cx: &mut App) {
    let Some((lib, b)) = state::library(cx).and_then(|l| Some((l.clone(), l.brief(id)?))) else { return };
    let mut text = tp("notes.delete.text", &[("name", &b.name)]);
    if let Some(s) = &b.shared {
        text = format!("{text} {}", t(if s.get("mine") == Some(&Value::Bool(true)) { "notes.delete.sharedMine" } else { "notes.delete.sharedTheirs" }));
    }
    let id = id.to_owned();
    let delete = move |_: &mut Window, cx: &mut App| {
        let shared = b.shared.is_some();
        let Some(sharing) = state::sharing(cx).filter(|_| shared) else {
            if shared { layer::toast_error(t("notes.share.stillShared"), cx) } else { lib.remove_note(&id, false) }
            return;
        };
        cx.spawn(async move |cx| {
            let key = id.clone();
            let over = cx.background_spawn(async move { sharing.end_sharing(&key) }).await;
            cx.update(|cx| if over { lib.remove_note(&id, false) } else { layer::toast_error(t("notes.share.stillShared"), cx) });
        })
        .detach();
    };
    let (title, yes) = (t("notes.delete.title"), t("common.delete"));
    if own {
        ask::system(ask::Look::Warning).sheet().red().careful().confirm(title, text, yes, window, cx, delete);
    } else {
        ask::confirm(title, text, yes, window, cx, delete);
    }
}

/// A person's colour: the one of their cursor, else the note's for that member, else one from their id.
pub(crate) fn face_color(id: &str, told: &str, note: Option<&Brief>) -> Hsla {
    let hex = |s: &str| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if hex(told) {
        return crate::editor::others::color_of(told);
    }
    let member = note.and_then(|b| b.shared.as_ref()).and_then(|s| s.get("members")?.as_array()?.iter().find(|m| m.get("id").and_then(Value::as_str) == Some(id))?.get("color")?.as_str());
    if let Some(m) = member.filter(|m| hex(m)) {
        return crate::editor::others::color_of(m);
    }
    let h = id.encode_utf16().fold(7u32, |h, c| (h * 31 + c as u32) % 360);
    hsla(h as f32 / 360.0, 0.62, 0.58, 1.0)
}

/// An icon `side` pixels tall at a text size of 100 %.
pub(crate) fn svg_icon(data: &'static str, side: f32, color: Hsla) -> Svg {
    svg().data(data.as_bytes()).size(pt(side)).flex_none().text_color(color)
}

impl Render for NotePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.stale) {
            self.look(cx);
        }
        let strip = self.strip(window, cx);
        let bar = self.ai_bar(cx);
        let body = match (&self.editor, &self.brief) {
            (Some(e), _) if !self.window_note && state::streamer(cx) => {
                let _ = e;
                todo_list().into_any_element()
            }
            (Some(e), _) => e.clone().into_any_element(),
            (None, Some(_)) => self.away(cx).into_any_element(),
            _ => div().into_any_element(),
        };
        let width = self.width.clone();
        let unit = f32::from(window.rem_size()) / orbiterm_ui::TEXT;
        let me = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, _, cx| {
                let class = |w: f32| (w < 336.0, w < 416.0, w >= 704.0);
                let w = f32::from(bounds.size.width) / unit;
                if class(width.replace(w)) != class(w) {
                    let me = me.clone();
                    cx.defer(move |cx| drop(me.update(cx, |_, cx| cx.notify())));
                }
            },
            |_, _, _, _| {},
        );
        let ground = |d: Stateful<Div>| {
            if self.window_note {
                return d.child(glass()).rounded(px(10.0));
            }
            d.border_1().border_color(if self.focus_handle(cx).contains_focused(window, cx) { ca("accent", 0.6) } else { shape::frame() }).bg(c("panel"))
        };
        let sheet = self.sheet.as_ref().map(|(s, _)| s.clone());
        div()
            .id("note-panel")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .map(ground)
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(t(if self.window_note { "notes.windowTitle" } else { "notes.board.tag" }))
            .child(measure.absolute().size_full())
            // The strip is a panel header: em of the dashboard's text (the note's own window keeps its own size).
            .child(if self.window_note { strip.into_any_element() } else { orbiterm_ui::scope::fs(strip).into_any_element() })
            // The sheet sits in the page below the strip, 34 px down (as main's `.sh-sheet` in its own page).
            .child(div().relative().flex_1().min_h_0().child(body).children(bar).children(sheet.map(|s| div().absolute().top(pt(34.0)).right(pt(8.0)).child(deferred(s).with_priority(1)))))
            .when(!self.window_note, |d| d.children(shape::corner_marks()))
            // The window's ring is a shadow in the page, not a border that takes room.
            .when(self.window_note, |d| {
                d.child(div().absolute().inset_0().rounded(px(10.0)).border_1().border_color(ca("accent", 0.5)))
                    .child(div().absolute().top_0().left(px(8.0)).right(px(8.0)).h(px(1.0)).bg(white().opacity(0.12)))
            })
    }
}

impl NotePanel {
    /// The note's own window closes; it is written here again.
    pub(crate) fn dock(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.id.clone() {
            cx.defer(move |cx| window::close_window(&id, cx));
        }
    }

    /// The pinned note is out in its own window.
    fn away(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(pt(6.0))
            .text_size(pt(11.0))
            .text_color(c("dim2"))
            .child(t("notes.away.text"))
            .child(
                div()
                    .id("note-back")
                    .px(pt(9.0))
                    .py(pt(1.0))
                    .border_1()
                    .border_color(c("accent"))
                    .text_color(c("accent"))
                    .cursor(shape::pointer())
                    .hover(|s| s.bg(c("accent")).text_color(c("ink")))
                    .role(Role::Button)
                    .aria_label(t("notes.away.back"))
                    .on_click(cx.listener(|this, _, _, cx| this.dock(cx)))
                    .child(t("notes.away.back")),
            )
    }
}

/// What others see of the notes panel in streamer mode.
fn todo_list() -> Div {
    div()
        .px(pt(14.0))
        .pt(pt(10.0))
        .flex()
        .flex_col()
        .gap(pt(6.0))
        .child(div().text_size(pt(15.6)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(t("app.streamer.todo.title")))
        .children(["☐", "☐", "☑", "☐"].iter().enumerate().map(|(i, b)| div().text_color(c("txt")).child(format!("{b}  {}", t(&format!("app.streamer.todo.{}", i + 1))))))
}

/// The ground of a note's window: as see-through as a terminal's.
fn glass() -> Div {
    let soft = |token: &str| ca(token, 0.9);
    div()
        .absolute()
        .inset_0()
        .rounded(px(10.0))
        .overflow_hidden()
        .bg(linear_gradient(170.0, linear_color_stop(soft("glass-top"), 0.0), linear_color_stop(soft("bg"), 1.0)))
        .child(div().absolute().inset_0().bg(linear_gradient(135.0, linear_color_stop(white().opacity(0.06), 0.0), linear_color_stop(white().opacity(0.0), 0.3))))
}

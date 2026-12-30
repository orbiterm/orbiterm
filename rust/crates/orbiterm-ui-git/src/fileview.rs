//! One open file in the editor card (file-editor.js): the text with VS Code's looks and keys, its find and go-to-line bars, or
//! a Markdown file as it reads.

mod overlays;
mod palette;
mod preview;
mod suggest;

use preview::*;
use suggest::*;
use orbiterm_ui::codicon::ci;
use crate::fileedit::Files;
use crate::highlight::{self, Lang};
use crate::look::{self, u};
use crate::parts::Act as _;
use crate::syntax::{self, Problem, Shared, Syntax};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    Diagnostic, DiagnosticSeverity, Editor as EditorView, EditorState, InputAccessibility, InputEditorStyle, InputEvent, Redo, RopeExt, TabSize, Undo,
};
use gpui_base::text::{CodeBlock, PageStyle, TextView, TextViewState, TextViewStyle};
use orbiterm_base::text::percent_decode;
use orbiterm_base::{t, tp};
use orbiterm_git::editor::{Banner, Editor, Href, Mode, Next, Place};
use orbiterm_git::files;
use orbiterm_ui::code::{self, Command, LineOp, Palette, PaletteEvent, Tools};
use orbiterm_ui::{c, ca, hair, shape};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the status bar says of the file in front.
#[derive(Clone, Default)]
pub struct Facts {
    pub errors: usize,
    pub warnings: usize,
    pub preview: bool,
    pub line: u32,
    pub col: u32,
    pub selected: usize,
    pub indent: String,
    pub language: String,
}

pub struct FileView {
    id: u64,
    files: WeakEntity<Files>,
    state: Entity<EditorState>,
    syntax: Rc<RefCell<Syntax>>,
    lang: Option<&'static Lang>,
    /// The file's name, for the language's one in the status bar.
    name: String,
    indent: TabSize,
    problems: Vec<Problem>,
    /// The find bar, the minimap, the marks of what the cursor is on, the keys for whole lines.
    tools: Entity<Tools>,
    /// The text's length after the last edit, and after one that nobody typed: a word taken from the list, what the disk says.
    len: usize,
    accepted: Option<usize>,
    /// The last key was a command (undo, paste): what it changes wasn't typed.
    chord: bool,
    palette: Option<(Entity<Palette>, Subscription)>,
    sug: Option<Sug>,
    preview: Option<Preview>,
    preview_focus: FocusHandle,
    /// How far down the text or the preview was, for the other one once it is on the screen.
    share: Option<f64>,
    seq: u64,
    /// Typed since the mouse moved: what it lies over isn't told.
    typed: bool,
    /// The problem F8 went to: it is told until the cursor leaves it.
    told: Option<usize>,
    _subs: Vec<Subscription>,
}

/// The editor's colours, and how its folds are marked.
fn editor_style(focused: bool) -> InputEditorStyle {
    InputEditorStyle {
        fold_icon_renderer: Some(Rc::new(|_, folded| {
            let mark = ci(if folded { "chevron-right" } else { "chevron-down" }, rgb(0xc5c5c5).into()).text_size(px(1.4 * look::code_size()));
            div().size_full().flex().items_center().justify_center().pl(look::cpx(4.0)).child(mark).into_any_element()
        })),
        ..code::style(focused)
    }
}

/// What a screen reader hears of the text: the file's name.
fn spoken(name: &str) -> InputAccessibility {
    InputAccessibility::new(Some(Role::MultilineTextInput)).with_label(Some(orbiterm_base::folders::last_part(name).to_owned().into()))
}

impl FileView {
    pub(crate) fn new(id: u64, name: &str, text: &str, files: Entity<Files>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = highlight::language_of(name);
        let syntax = Rc::new(RefCell::new(Syntax::new(lang)));
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .folding(true)
                .soft_wrap(true)
                .searchable(false)
                .language(lang.map_or("plaintext", |l| l.id))
        });
        let mut indent = TabSize::default();
        state.update(cx, |s, cx| {
            s.set_editor_style(editor_style(false));
            s.set_accessibility(spoken(name));
            s.set_editor_paddings(Edges { top: look::cpx(4.0), ..Default::default() });
            let shared = syntax.clone();
            s.set_highlighter_factory(Rc::new(move |_| Some(Box::new(Shared(shared.clone())))), cx);
            indent = syntax::indent(&text.into());
            syntax.borrow_mut().tab = indent.tab_size;
            s.set_value(text.to_string(), window, cx);
            s.set_tab_size(indent, cx);
        });
        let tools = cx.new(|cx| {
            let mut tools = Tools::new(state.clone(), window, cx);
            tools.tab = indent.tab_size;
            tools.outside = true;
            let syntax = syntax.clone();
            tools.brackets = Some(Rc::new(move |row| syntax.try_borrow().map(|s| s.brackets(row)).unwrap_or_default()));
            tools
        });
        let subs = vec![
            cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.changed(window, cx),
                // Another window, another tab, the find bar: what was typed is saved.
                InputEvent::Blur => {
                    this.sug = None;
                    this.with(window, cx, |e, id| e.save(id));
                }
                _ => {}
            }),
            cx.observe(&files, |this, files, cx| {
                let name = files.read(cx).editor.tab(this.id).map(|t| t.path.clone().unwrap_or_else(|| t.name.clone()));
                if let Some(name) = name {
                    this.named(&name, cx);
                }
                cx.notify();
            }),
            // The cursor moved: the status bar.
            cx.observe_in(&state, window, |this, _, _, cx| this.moved(cx)),
        ];
        let mut me = FileView {
            id,
            files: files.downgrade(),
            state,
            syntax,
            lang,
            name: name.to_owned(),
            indent,
            problems: vec![],
            tools,
            len: text.len(),
            accepted: None,
            chord: false,
            palette: None,
            sug: None,
            preview: None,
            preview_focus: cx.focus_handle(),
            share: None,
            seq: 0,
            typed: false,
            told: None,
            _subs: subs,
        };
        me.comment(cx);
        me.check(cx);
        me
    }

    /// What ⌘/ puts before a line.
    fn comment(&self, cx: &mut Context<Self>) {
        let mark = self.lang.and_then(|l| l.line.first().copied());
        self.tools.update(cx, |t, _| t.comment = mark);
    }

    /// The file has another name now (a new one was saved): its language's colours.
    fn named(&mut self, name: &str, cx: &mut Context<Self>) {
        name.clone_into(&mut self.name);
        self.state.update(cx, |s, _| s.set_accessibility(spoken(name)));
        let lang = highlight::language_of(name);
        if lang.map(|l| l.id) == self.lang.map(|l| l.id) {
            return;
        }
        self.lang = lang;
        self.comment(cx);
        *self.syntax.borrow_mut() = Syntax::new(lang);
        self.state.update(cx, |s, cx| {
            self.syntax.borrow_mut().set_text(s.text(), None);
            s.set_highlighter(lang.map_or("plaintext", |l| l.id), cx);
        });
        self.check(cx);
    }

    /// Something of the model's about this file, and what it asks for.
    fn with(&self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor, u64) -> Next) {
        let (id, win) = (self.id, window.window_handle());
        let _ = self.files.update(cx, |files, cx| {
            let next = f(&mut files.editor, id);
            files.run(next, win, cx);
        });
    }

    fn mode(&self, cx: &App) -> Mode {
        self.files.upgrade().and_then(|f| f.read(cx).editor.tab(self.id).map(|t| t.mode)).unwrap_or(Mode::Code)
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, win) = (self.id, window.window_handle());
        let text = self.state.read(cx).text().to_string();
        let _ = self.files.update(cx, |f, cx| f.edited(id, &text, win, cx));
        self.check(cx);
        (self.typed, self.told) = (true, None);
        self.suggest_typed(&text, window, cx);
        cx.notify();
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        // Another length: a letter was typed, and `changed` comes next, which goes on with the list's words.
        if self.sug.as_ref().is_some_and(|s| s.cursor != self.state.read(cx).cursor()) && self.state.read(cx).text().len() == self.len {
            self.sug = None;
        }
        // The caret's blinking is the editor's own business: the card draws again only for these.
        cx.notify();
    }

    /// A JSON file's problems, a moment after the last key.
    fn check(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        if self.lang.is_none_or(|l| !l.id.starts_with("json")) {
            if !self.problems.is_empty() {
                self.found(vec![], cx);
            }
            return;
        }
        let (seq, text) = (self.seq, self.state.read(cx).text().clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if this.update(cx, |this, _| this.seq == seq).unwrap_or(false) {
                let problems = cx.background_executor().spawn(async move { syntax::json_problems(&text.to_string()) }).await;
                let _ = this.update(cx, |this, cx| {
                    if this.seq == seq {
                        this.found(problems, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn found(&mut self, problems: Vec<Problem>, cx: &mut Context<Self>) {
        self.problems = problems;
        let marks = self.problems.iter().map(|(r, bad, _)| (r.clone(), *bad)).collect();
        self.tools.update(cx, |t, cx| t.problems(marks, cx));
        let list: Vec<Diagnostic> = self.state.update(cx, |s, _| {
            let text = s.text();
            let place = |at: usize| text.offset_to_position(at.min(text.len()));
            self.problems.iter().map(|(r, bad, key)| Diagnostic::new(place(r.start)..place(r.end), t(key)).with_severity(if *bad { DiagnosticSeverity::Error } else { DiagnosticSeverity::Warning })).collect()
        });
        self.state.update(cx, |s, cx| {
            let text = s.text().clone();
            if let Some(set) = s.diagnostics_mut() {
                set.reset(&text);
                set.extend(list);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// What the file on the disk says now: only the part that differs is put in, as one step to undo, with the cursor and the
    /// place on the screen left where they are.
    pub(crate) fn set_text(&mut self, new: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !code::put_text(&self.state, new, window, cx) {
            return;
        }
        self.accepted = Some(new.len());
        cx.notify();
    }

    /// The bar that asks for a line (the status bar's place, ⌃G).
    pub fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.update(cx, |t, cx| t.open_goto(window, cx));
    }

    /// The find bar, for the file that comes in front after this one.
    pub(crate) fn give_bar(&mut self, cx: &mut Context<Self>) -> code::Kept {
        self.tools.update(cx, |t, cx| t.give_bar(cx))
    }

    pub(crate) fn take_bar(&mut self, bar: code::Kept, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.update(cx, |t, cx| t.take_bar(bar, window, cx));
    }

    pub(crate) fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let line = place.line.saturating_sub(1).min(self.state.read(cx).text().lines_len().saturating_sub(1) as u32);
        self.tools.update(cx, |t, cx| t.go_to(line, place.column.saturating_sub(1), window, cx));
        cx.notify();
    }

    /// The keyboard goes to the text, or to the preview.
    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode(cx) == Mode::Preview {
            window.focus(&self.preview_focus, cx);
        } else {
            self.state.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    pub(crate) fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let top = if self.mode(cx) == Mode::Preview {
            self.preview.as_ref().map_or(0.0, |p| {
                let list = p.state.read(cx).list_state();
                list.logical_scroll_top().item_ix as f64 / list.item_count().max(1) as f64
            })
        } else {
            let s = self.state.read(cx);
            -s.scroll_y_f64() / s.content_height_f64().max(1.0)
        };
        self.share = Some(top);
        self.with(window, cx, |e, id| {
            e.toggle_mode(id);
            Next::default()
        });
        if self.mode(cx) == Mode::Code {
            self.preview = None;
        }
        self.focus(window, cx);
        cx.notify();
    }

    pub fn facts(&self, cx: &App) -> Facts {
        let s = self.state.read(cx);
        let (at, sel) = (s.cursor_position(), s.selected_range());
        Facts {
            errors: self.problems.iter().filter(|p| p.1).count(),
            warnings: self.problems.iter().filter(|p| !p.1).count(),
            preview: self.mode(cx) == Mode::Preview,
            line: at.line + 1,
            col: at.character + 1,
            selected: s.text().offset_to_char_index(sel.end) - s.text().offset_to_char_index(sel.start),
            indent: tp(if self.indent.hard_tabs { "editor.indent.tab" } else { "editor.indent.spaces" }, &[("n", &self.indent.tab_size.to_string())]),
            language: highlight::label_of(&self.name),
        }
    }

    /// The next problem after the cursor (before it: `back`), around the end.
    pub fn next_problem(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.state.read(cx).cursor();
        let next = if back { self.problems.iter().rev().find(|p| p.0.start < at).or(self.problems.last()) } else { self.problems.iter().find(|p| p.0.start > at).or(self.problems.first()) };
        let Some(start) = next.map(|p| p.0.start) else { return };
        let pos = self.state.read(cx).text().offset_to_position(start);
        self.go_to(Place { line: pos.line + 1, column: pos.character + 1 }, window, cx);
        self.told = Some(start);
        self.focus(window, cx);
    }

    // ---------- the keys ----------

    /// The keys of the file in front, before the app's. True: taken.
    pub(crate) fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let mac = cfg!(target_os = "macos");
        let command = if mac { m.platform && !m.control } else { m.control && !m.platform };
        let (plain, key) = (!m.control && !m.platform && !m.alt, k.key.as_str());
        let code = self.mode(cx) == Mode::Code;
        let writing = self.state.read(cx).presentation().focus_handle().is_focused(window);
        self.chord = command && !m.alt;
        // The palette has the keys while it is open: its field takes the letters.
        if let Some(palette) = self.palette.as_ref().map(|(p, _)| p.clone()) {
            return palette.update(cx, |p, cx| p.key(k, cx));
        }
        if code && writing && plain && !m.shift && self.sug.is_some() && self.suggest_key(key, window, cx) {
            return true;
        }
        match key {
            "s" if command && !m.alt && !m.shift => self.with(window, cx, |e, id| e.save_key(id)),
            "v" if command && !m.alt && m.shift && self.lang.is_some_and(|l| l.id == "markdown") => self.toggle_mode(window, cx),
            _ if !code => return false,
            "p" if command && !m.alt && m.shift => self.open_palette(window, cx),
            "f1" if plain && !m.shift => self.open_palette(window, cx),
            "space" if m.control && !m.platform && !m.alt && !m.shift && writing => self.suggest_now(cx),
            "f8" if plain => self.next_problem(m.shift, window, cx),
            _ if self.tools.update(cx, |t, cx| t.key(k, window, cx)) => {}
            "escape" if plain && !m.shift && self.told.is_some() => {
                self.told = None;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// The heading a link names, as GitHub names them.
    fn reveal(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(p) = &self.preview else { return };
        let Some(at) = headings(&p.text).into_iter().find(|(n, _)| *n == name.to_lowercase()).map(|h| h.1) else { return };
        p.state.update(cx, |s, cx| {
            if let Some(range) = s.rendered_text().range_for_source(at) {
                // From below, so that it comes to the top.
                s.list_state().scroll_to_end();
                let _ = s.reveal_range(range, cx);
            }
        });
    }
}

/// Where the lines' text starts, after the numbers and the folds.
fn s120(font: &SharedString, size: f32, window: &Window) -> Pixels {
    let id = window.text_system().resolve_font(&gpui::font(font.clone()));
    window.text_system().layout_width(id, px(size), '0') * 120.0
}

impl Focusable for FileView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.mode(cx) == Mode::Preview { self.preview_focus.clone() } else { self.state.focus_handle(cx) }
    }
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let banner = self.files.upgrade().and_then(|f| f.read(cx).editor.banner(self.id)).map(|b| self.banner(b, cx));
        let body = if self.mode(cx) == Mode::Preview { self.markdown(window, cx) } else { self.code(window, cx) };
        div().size_full().flex().flex_col().children(banner).child(div().relative().flex_1().min_h_0().text_selectable(false).child(body))
    }
}

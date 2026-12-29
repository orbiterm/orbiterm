//! One open file in the editor card (file-editor.js): the text with VS Code's looks and keys, its find and go-to-line bars, or
//! a Markdown file as it reads.

mod findbar;
mod overlays;
mod palette;
mod preview;
mod suggest;

use findbar::*;
use preview::*;
use suggest::*;
use crate::codicon::ci;
use crate::fileedit::Files;
use crate::highlight::{self, Lang};
use crate::look::{self, u};
use crate::parts::Act as _;
use crate::syntax::{self, LineOp, Problem, Shared, Syntax};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    Diagnostic, DiagnosticColors, DiagnosticSeverity, Editor as EditorView, EditorState, HighlightStyleResolver, Input, InputEditorStyle, InputEvent, InputState,
    OverviewRulerDecorationCollection, Position, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Redo, RopeExt, TabSize, Undo,
};
use gpui_base::text::{CodeBlock, TextView, TextViewState, TextViewStyle};
use orbiterm_base::text::percent_decode;
use orbiterm_base::{t, tp};
use orbiterm_git::editor::{Banner, Editor, Href, Mode, Next, Place};
use orbiterm_git::files;
use orbiterm_ui::code::{self, Command, Lights, MiniState, Palette, PaletteEvent};
use orbiterm_ui::{c, ca, hair, shape, tip};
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
    /// The language's name for the user: what it is called for this file ("JSON with Comments").
    language: String,
    indent: TabSize,
    problems: Vec<Problem>,
    /// The two brackets that belong together at the cursor.
    pair: RangeDecorationCollection,
    /// What the find bar found.
    marks: RangeDecorationCollection,
    /// The other places of the word at the cursor or of the selection, and the scroll bar's marks of all that is looked for.
    lights: Lights,
    lit: RangeDecorationCollection,
    lit_sel: Range<usize>,
    ruler: OverviewRulerDecorationCollection,
    /// Changes with each edit.
    rev: u64,
    /// The text's length after the last edit, and after one that nobody typed: a word taken from the list, what the disk says.
    len: usize,
    accepted: Option<usize>,
    /// The last key was a command (undo, paste): what it changes wasn't typed.
    chord: bool,
    mini: MiniState,
    /// The width the minimap is given at the right.
    mini_w: f32,
    palette: Option<(Entity<Palette>, Subscription)>,
    sug: Option<Sug>,
    find: Option<Find>,
    goto: Option<(Entity<InputState>, Subscription)>,
    preview: Option<Preview>,
    preview_focus: FocusHandle,
    /// Where to go once the text is on the screen: a line for the middle, or how far down it was.
    centre: Option<u32>,
    share: Option<f64>,
    seq: u64,
    /// Typed since the mouse moved: what it lies over isn't told.
    typed: bool,
    /// The problem F8 went to: it is told until the cursor leaves it.
    told: Option<usize>,
    _subs: Vec<Subscription>,
}

struct NoStyles;
impl HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

/// The editor's colours: the terminals', as the code in the diff has them.
fn editor_style(focused: bool) -> InputEditorStyle {
    InputEditorStyle {
        foreground: look::code_fg(),
        muted_foreground: look::ln(),
        background: look::code_bg(),
        border: hair(),
        selection: ca("selection", if focused { 0.33 } else { 0.18 }),
        caret: c("code-cursor"),
        diagnostics: DiagnosticColors { error: c("red"), warning: c("amber"), info: c("sky"), hint: c("dim") },
        highlight_styles: Arc::new(NoStyles),
        editor_invisible: Some(look::code_fg().opacity(0.15)),
        editor_active_line: Some(look::code_fg().opacity(0.04)),
        fold_icon_renderer: Some(Rc::new(|_, folded| ci(if folded { "chevron-right" } else { "chevron-down" }, look::icon_color()).into_any_element())),
        ..InputEditorStyle::default()
    }
}

/// The code's line height: the diff's.
fn line_height() -> f32 {
    (look::code_size() * 1.3).max(20.0)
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
                .indent_guides(true)
                .searchable(false)
                .language(lang.map_or("plaintext", |l| l.id))
        });
        let mut indent = TabSize::default();
        let (mut lit, mut ruler) = (None, None);
        let [pair, marks] = state.update(cx, |s, cx| {
            lit = Some(s.create_range_decorations_collection(vec![], cx));
            ruler = Some(s.create_overview_ruler_decorations_collection(vec![], cx));
            s.set_editor_style(editor_style(false));
            s.set_editor_paddings(Edges { top: px(4.0), ..Default::default() });
            let shared = syntax.clone();
            s.set_highlighter_factory(Rc::new(move |_| Some(Box::new(Shared(shared.clone())))), cx);
            s.set_value(text.to_string(), window, cx);
            indent = syntax::indent(s.text());
            s.set_tab_size(indent, cx);
            [(); 2].map(|_| s.create_range_decorations_collection(vec![], cx))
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
            // The cursor moved: its brackets, the status bar.
            cx.observe_in(&state, window, |this, _, _, cx| this.moved(cx)),
        ];
        let mut me = FileView {
            id,
            files: files.downgrade(),
            state,
            syntax,
            lang,
            language: highlight::label_of(name),
            indent,
            problems: vec![],
            pair,
            marks,
            lights: Lights::default(),
            lit: lit.expect("made above"),
            lit_sel: 0..0,
            ruler: ruler.expect("made above"),
            rev: 0,
            len: text.len(),
            accepted: None,
            chord: false,
            mini: MiniState::default(),
            mini_w: 0.0,
            palette: None,
            sug: None,
            find: None,
            goto: None,
            preview: None,
            preview_focus: cx.focus_handle(),
            centre: None,
            share: None,
            seq: 0,
            typed: false,
            told: None,
            _subs: subs,
        };
        me.check(cx);
        me
    }

    /// The file has another name now (a new one was saved): its language's colours.
    fn named(&mut self, name: &str, cx: &mut Context<Self>) {
        self.language = highlight::label_of(name);
        let lang = highlight::language_of(name);
        if lang.map(|l| l.id) == self.lang.map(|l| l.id) {
            return;
        }
        self.lang = lang;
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
        self.rev += 1;
        self.suggest_typed(&text, window, cx);
        self.light(cx);
        if self.find.is_some() {
            self.search(false, cx);
        }
        cx.notify();
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        let at = self.state.read(cx).selected_range();
        let pair = if at.is_empty() { self.syntax.borrow().pair(at.start) } else { None };
        let marks = pair.map_or(vec![], |(a, b)| {
            let mark = |at: usize| RangeDecoration::new(at..at + 1);
            vec![mark(a).with_style(RangeDecorationStyle::Fill).with_color(ca("accent", 0.13)), mark(b).with_style(RangeDecorationStyle::Fill).with_color(ca("accent", 0.13)), mark(a).with_color(ca("accent", 0.53)), mark(b).with_color(ca("accent", 0.53))]
        });
        if self.pair.get_ranges(cx).first() != marks.first().map(|m| m.range()) || self.pair.get_ranges(cx).len() != marks.len() {
            self.pair.set(marks, cx);
        }
        self.light(cx);
        // Another length: a letter was typed, and `changed` comes next, which goes on with the list's words.
        if self.sug.as_ref().is_some_and(|s| s.cursor != self.state.read(cx).cursor()) && self.state.read(cx).text().len() == self.len {
            self.sug = None;
        }
        // The caret's blinking is the editor's own business: the card draws again only for these.
        cx.notify();
    }

    /// The backgrounds of the other places of the word at the cursor (or of the selected text) and their marks at the scroll bar:
    /// looked for again only when it is another word, the text changed, or the selection moved.
    fn light(&mut self, cx: &mut Context<Self>) {
        let rev = self.rev;
        let (changed, sel) = self.state.update(cx, |s, _| (self.lights.update(s, rev), s.selected_range()));
        if !changed && !(self.lights.follow() && sel != self.lit_sel) {
            return;
        }
        self.lit_sel = sel.clone();
        self.lit.set(self.lights.marks(&sel), cx);
        self.paint_ruler(cx);
    }

    /// What the scroll bar marks: the places of the word or selection, what the find bar found, the problems.
    fn paint_ruler(&mut self, cx: &mut Context<Self>) {
        let mut marks = self.lights.ruler(&self.lit_sel);
        if let Some(f) = &self.find {
            marks.extend(code::ruler_found(&f.found, self.len));
        }
        marks.extend(self.problems.iter().map(|(r, bad, _)| code::ruler_problem(r.clone(), *bad)));
        self.ruler.set(marks, cx);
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
        self.paint_ruler(cx);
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
        let old = self.state.read(cx).text().to_string();
        if old == new {
            return;
        }
        let mut a = old.bytes().zip(new.bytes()).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(a) || !new.is_char_boundary(a) {
            a -= 1;
        }
        let most = old.len().min(new.len()) - a;
        let mut b = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(old.len() - b) || !new.is_char_boundary(new.len() - b) {
            b -= 1;
        }
        let (was, put) = (a..old.len() - b, &new[a..new.len() - b]);
        // Where a place of the old text is in the new one.
        let place = |at: usize| if at <= was.start { at } else if at >= was.end { at + new.len() - old.len() } else { was.start + (at - was.start).min(put.len()) };
        self.state.update(cx, |s, cx| {
            let (sel, top) = (s.selected_range(), s.scroll_y_f64());
            s.set_selected_range(was.clone(), cx);
            s.replace(put.to_string(), window, cx);
            let whole = |mut at: usize| {
                while !new.is_char_boundary(at) {
                    at -= 1;
                }
                at
            };
            s.set_selected_range(whole(place(sel.start))..whole(place(sel.end)), cx);
            s.set_scroll_y_f64(top, cx);
        });
        self.accepted = Some(new.len());
        cx.notify();
    }

    pub(crate) fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let line = place.line.saturating_sub(1).min(self.state.read(cx).text().lines_len().saturating_sub(1) as u32);
        self.state.update(cx, |s, cx| s.set_cursor_position(Position::new(line, place.column.saturating_sub(1)), window, cx));
        self.centre = Some(line);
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
            language: self.language.clone(),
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
            "f" if command && !m.alt && !m.shift => self.open_find(false, window, cx),
            "f" if mac && command && m.alt => self.open_find(true, window, cx),
            "h" if !mac && command && !m.alt && !m.shift => self.open_find(true, window, cx),
            "g" if m.control && !m.platform && !m.alt && !m.shift => self.open_goto(window, cx),
            "g" if mac && command && !m.alt && self.find.is_some() => self.step(m.shift, cx),
            "f3" if plain && self.find.is_some() => self.step(m.shift, cx),
            "f8" if plain => self.next_problem(m.shift, window, cx),
            "escape" if plain && !m.shift && (self.find.is_some() || self.goto.is_some()) => self.shut_bars(window, cx),
            "escape" if plain && !m.shift && self.told.is_some() => {
                self.told = None;
                cx.notify();
            }
            "/" if command && !m.alt && !m.shift && writing => self.lines(LineOp::Comment, window, cx),
            "up" if m.alt && !m.control && !m.platform && !m.shift && writing => self.lines(LineOp::Up, window, cx),
            "down" if m.alt && !m.control && !m.platform && !m.shift && writing => self.lines(LineOp::Down, window, cx),
            "k" if command && m.shift && !m.alt && writing => self.lines(LineOp::Delete, window, cx),
            "enter" if command && !m.shift && !m.alt && writing => self.lines(LineOp::Below, window, cx),
            _ => return false,
        }
        true
    }

    fn lines(&mut self, op: LineOp, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.state.update(cx, |s, cx| {
            if let Some((range, text, sel)) = syntax::line_op(s.text(), s.selected_range(), op, lang) {
                s.set_selected_range(range, cx);
                s.replace(text, window, cx);
                s.set_selected_range(sel, cx);
            }
        });
    }

    // ---------- the command palette ----------

    // ---------- the words under the cursor ----------

    // ---------- the bars ----------

    // ---------- drawing ----------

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
fn text_left(s: &EditorState) -> Option<Pixels> {
    Some(s.text_bounds()?.left() - s.input_bounds().left() + s.text_origin_offset()?)
}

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
        div().size_full().flex().flex_col().children(banner).child(div().relative().flex_1().min_h_0().child(body))
    }
}

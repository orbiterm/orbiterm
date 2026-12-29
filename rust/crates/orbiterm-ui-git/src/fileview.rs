//! One open file in the editor card (file-editor.js): the text with VS Code's looks and keys, its find and go-to-line bars, or
//! a Markdown file as it reads.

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

struct Find {
    query: Entity<InputState>,
    with: Entity<InputState>,
    /// The second row, with what to put in its place.
    replacing: bool,
    case: bool,
    word: bool,
    regex: bool,
    /// Only what lies inside this stretch (Find in Selection).
    only: Option<Range<usize>>,
    /// What the query is, or nothing when it isn't a pattern.
    re: Option<regex::Regex>,
    found: Vec<Range<usize>>,
    /// The one in front.
    at: usize,
    _subs: [Subscription; 2],
}

type CodeColors = Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

/// The pictures read from the text's own `data:` addresses, so that a page that draws again doesn't read them again.
type Pictures = Arc<Mutex<Vec<(SharedUri, Arc<Image>)>>>;

/// The list of words under the cursor while a word is typed (Monaco's word-based quick suggestions).
struct Sug {
    /// The words of the text, and how far each is from where the word began.
    all: Vec<(String, usize)>,
    words: Vec<String>,
    at: usize,
    top: usize,
    /// The word's first byte, and where the cursor is.
    start: usize,
    cursor: usize,
}

struct Preview {
    state: Entity<TextViewState>,
    text: Arc<str>,
    /// How long the empty space after the text is.
    tail: usize,
    /// One for as long as the theme stays: the blocks' colours are kept by it.
    code: (Hsla, CodeColors),
    pictures: Pictures,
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
        editor_gutter_background: None,
        fold_icon_renderer: Some(Rc::new(|_, folded| ci(if folded { "chevron-right" } else { "chevron-down" }, look::icon_color()).into_any_element())),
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

    /// The commands this editor has, with their keys (VS Code's, as they are on this system).
    fn commands(&self) -> Vec<Command> {
        let mac = cfg!(target_os = "macos");
        let k = |mac_keys: &[&str], win: &[&str]| (if mac { mac_keys } else { win }).iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let mut all = vec![
            ("find", k(&["\u{2318}", "F"], &["Ctrl", "F"])),
            ("replace", k(&["\u{2325}", "\u{2318}", "F"], &["Ctrl", "H"])),
            ("goto", k(&["\u{2303}", "G"], &["Ctrl", "G"])),
            ("problem-next", k(&["F8"], &["F8"])),
            ("problem-back", k(&["\u{21e7}", "F8"], &["Shift", "F8"])),
            ("comment", k(&["\u{2318}", "/"], &["Ctrl", "/"])),
            ("line-up", k(&["\u{2325}", "\u{2191}"], &["Alt", "Up"])),
            ("line-down", k(&["\u{2325}", "\u{2193}"], &["Alt", "Down"])),
            ("line-delete", k(&["\u{21e7}", "\u{2318}", "K"], &["Ctrl", "Shift", "K"])),
            ("line-below", k(&["\u{2318}", "\u{21a9}"], &["Ctrl", "Enter"])),
            ("select-all", k(&["\u{2318}", "A"], &["Ctrl", "A"])),
            ("undo", k(&["\u{2318}", "Z"], &["Ctrl", "Z"])),
            ("redo", k(&["\u{21e7}", "\u{2318}", "Z"], &["Ctrl", "Y"])),
            ("suggest", k(&["\u{2303}", "Space"], &["Ctrl", "Space"])),
            ("save", k(&["\u{2318}", "S"], &["Ctrl", "S"])),
        ];
        if self.lang.is_some_and(|l| l.id == "markdown") {
            all.push(("preview", k(&["\u{21e7}", "\u{2318}", "V"], &["Ctrl", "Shift", "V"])));
        }
        all.into_iter().map(|(id, keys)| Command { id, label: t(&format!("editor.cmd.{id}")), keys }).collect()
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sug = None;
        self.goto = None;
        let all = self.commands();
        let palette = cx.new(|cx| Palette::new(all, t("editor.palette.placeholder"), window, cx));
        let sub = cx.subscribe_in(&palette, window, |this, palette, event: &PaletteEvent, window, cx| {
            this.palette = None;
            // Shut because the user went elsewhere (another tab, another field): the keyboard stays there.
            if matches!(event, PaletteEvent::Run(_)) || palette.focus_handle(cx).is_focused(window) {
                this.state.update(cx, |s, cx| s.focus(window, cx));
            }
            if let PaletteEvent::Run(id) = event {
                this.command(id, window, cx);
            }
            cx.notify();
        });
        self.palette = Some((palette, sub));
        cx.notify();
    }

    fn command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "find" => self.open_find(false, window, cx),
            "replace" => self.open_find(true, window, cx),
            "goto" => self.open_goto(window, cx),
            "problem-next" => self.next_problem(false, window, cx),
            "problem-back" => self.next_problem(true, window, cx),
            "comment" => self.lines(LineOp::Comment, window, cx),
            "line-up" => self.lines(LineOp::Up, window, cx),
            "line-down" => self.lines(LineOp::Down, window, cx),
            "line-delete" => self.lines(LineOp::Delete, window, cx),
            "line-below" => self.lines(LineOp::Below, window, cx),
            "select-all" => self.state.update(cx, |s, cx| s.select_all(window, cx)),
            "undo" => window.dispatch_action(Undo.boxed_clone(), cx),
            "redo" => window.dispatch_action(Redo.boxed_clone(), cx),
            "suggest" => self.suggest_now(cx),
            "save" => self.with(window, cx, |e, id| e.save_key(id)),
            "preview" => self.toggle_mode(window, cx),
            _ => {}
        }
    }

    // ---------- the words under the cursor ----------

    /// A letter was typed: the list of words that fit its word, in code (not in comments and strings) of a language that has
    /// colours; a list that is open goes on anywhere.
    fn suggest_typed(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        let (before, len) = (self.len, text.len());
        self.len = len;
        let given = self.accepted.take() == Some(len) || self.chord;
        let s = self.state.read(cx);
        let cursor = s.cursor();
        let last = text.get(..cursor).filter(|_| s.selected_range().is_empty()).and_then(|t| t.chars().next_back());
        // One letter more, not two cursors' or a paste's.
        let typed = !given && last.is_some_and(|c| code::is_word(c) && len == before + c.len_utf8()) && s.presentation().focus_handle().is_focused(window);
        let here = self.sug.is_some() || (self.lang.is_some_and(|l| l.id != "markdown") && !self.syntax.borrow().quiet(cursor));
        if !typed || !here {
            self.sug = None;
            return;
        }
        let start = text[..cursor].char_indices().rev().take_while(|(_, c)| code::is_word(*c)).last().map_or(cursor, |(i, _)| i);
        self.words(text, start, cursor);
    }

    /// The list for the word `start..cursor`, from the words kept for it when it is the same word still being typed.
    fn words(&mut self, text: &str, start: usize, cursor: usize) {
        let all = match self.sug.take() {
            Some(s) if s.start == start => s.all,
            _ => code::gather(text, cursor, &(start..cursor)),
        };
        let typed = &text[start..cursor];
        let words = code::pick(&all, typed);
        // Not for nothing but the word as it stands.
        self.sug = words.iter().any(|w| w != typed).then_some(Sug { all, words, at: 0, top: 0, start, cursor });
    }

    /// ⌃Space: the list at the cursor, whether or not something was typed.
    fn suggest_now(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let (text, cursor) = (s.text().to_string(), s.cursor());
        if !text.is_char_boundary(cursor) {
            return;
        }
        let start = text[..cursor].char_indices().rev().take_while(|(_, c)| code::is_word(*c)).last().map_or(cursor, |(i, _)| i);
        self.sug = None;
        self.words(&text, start, cursor);
        cx.notify();
    }

    /// The list's keys: up and down, Enter and Tab take the word, Esc closes. True: taken.
    fn suggest_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(sug) = self.sug.as_mut() else { return false };
        // Scrolled away with its word: keys don't go to what isn't seen.
        if self.state.read(cx).range_to_bounds(&(sug.start..sug.cursor)).is_none() {
            self.sug = None;
            return false;
        }
        let n = sug.words.len();
        match key {
            "down" | "up" => {
                sug.at = if key == "down" { (sug.at + 1) % n } else { (sug.at + n - 1) % n };
                sug.top = code::suggest_top(sug.top, sug.at);
            }
            "escape" => self.sug = None,
            "enter" | "tab" => {
                let at = sug.at;
                self.accept(at, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The word of the list, instead of the one being typed.
    fn accept(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sug) = self.sug.take() else { return };
        let Some(word) = sug.words.get(at).cloned() else { return };
        self.state.update(cx, |s, cx| {
            s.set_selected_range(sug.start..sug.cursor, cx);
            s.replace(word, window, cx);
        });
        self.accepted = Some(self.state.read(cx).text().len());
        cx.notify();
    }

    /// The list under the word being typed (above it when there is no room below).
    fn suggest_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let this = cx.weak_entity();
        let take: code::Take = Rc::new(move |at, window, cx| drop(this.update(cx, |this, cx| this.accept(at, window, cx))));
        let sug = self.sug.as_ref()?;
        let s = self.state.read(cx);
        let at = s.range_to_bounds(&(sug.start..sug.cursor))?;
        let origin = s.input_bounds().origin;
        let rows = sug.words.len().min(12) as f32;
        let tall = rows * 22.0 + 6.0;
        let below = at.bottom() - origin.y + px(2.0);
        let room = s.input_bounds().size.height - below;
        let top = if room < px(tall) && at.top() - origin.y > px(tall) { at.top() - origin.y - px(tall) - px(2.0) } else { below };
        let typed = s.text().slice(sug.start..sug.cursor).to_string();
        let list = code::suggest_box(&sug.words, sug.at, sug.top, &typed, look::code_font(), look::code_size(), take)
            // The wheel moves the list's rows, not the text under it.
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let Some(sug) = this.sug.as_mut() else { return };
                let step = (f32::from(ev.delta.pixel_delta(px(22.0)).y) / 22.0).round() as isize;
                let last = sug.words.len().saturating_sub(code::SUGGEST_ROWS) as isize;
                sug.top = (sug.top as isize - step).clamp(0, last) as usize;
                cx.stop_propagation();
                cx.notify();
            }));
        // At the word, and moved in when it would run past the window's edge.
        Some(deferred(anchored().position(point(at.left(), origin.y + top)).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(1).into_any_element())
    }

    // ---------- the bars ----------

    fn open_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.goto = None;
        let picked = Some(self.state.read(cx).selected_text().to_string()).filter(|s| !s.is_empty() && !s.contains('\n') && s.len() < 200);
        if self.find.is_none() {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.find.placeholder")));
            let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("editor.find.replace")));
            let subs = [
                cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.search(true, cx),
                    InputEvent::PressEnter { shift, .. } => this.step(*shift, cx),
                    _ => {}
                }),
                cx.subscribe_in(&with, window, |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.replace(false, window, cx);
                    }
                }),
            ];
            self.find = Some(Find { query, with, replacing, case: false, word: false, regex: false, only: None, re: None, found: vec![], at: 0, _subs: subs });
        }
        let Some(f) = &mut self.find else { return };
        f.replacing |= replacing;
        let query = f.query.clone();
        query.update(cx, |q, cx| {
            if let Some(p) = picked {
                q.set_value(p, window, cx);
            }
            q.focus(window, cx);
            q.select_all(window, cx);
        });
        self.search(false, cx);
        cx.notify();
    }

    /// Looks for the text from the selection on. `go`: to the first place it is at from there.
    fn search(&mut self, go: bool, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        let query = f.query.read(cx).value().to_string();
        let text = self.state.read(cx).text().to_string();
        let pattern = if f.regex { query.clone() } else { regex::escape(&query) };
        let pattern = if f.word { format!(r"\b(?:{pattern})\b") } else { pattern };
        f.re = if query.is_empty() { None } else { regex::RegexBuilder::new(&pattern).case_insensitive(!f.case).multi_line(true).build().ok() };
        let mut found: Vec<Range<usize>> = f.re.as_ref().map(|re| re.find_iter(&text).filter(|m| !m.is_empty()).map(|m| m.range()).collect()).unwrap_or_default();
        if let Some(only) = &f.only {
            found.retain(|r| r.start >= only.start && r.end <= only.end);
        }
        f.found = found;
        let from = self.state.read(cx).selected_range().start;
        let next = f.found.partition_point(|r| r.start < from);
        f.at = if next < f.found.len() { next } else { 0 };
        self.show_found(go, cx);
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        let Some(f) = self.find.as_mut().filter(|f| !f.found.is_empty()) else { return };
        let (n, on) = (f.found.len(), f.found.get(f.at) == Some(&sel));
        // The user may have put the cursor elsewhere since.
        f.at = match (back, on) {
            (false, true) => (f.at + 1) % n,
            (true, true) => (f.at + n - 1) % n,
            (false, false) => f.found.partition_point(|r| r.start < sel.end) % n,
            (true, false) => (f.found.partition_point(|r| r.start < sel.start) + n - 1) % n,
        };
        self.show_found(true, cx);
    }

    /// The marks on what was found; `go`: the one in front selected, and on the screen.
    fn show_found(&mut self, go: bool, cx: &mut Context<Self>) {
        let marks = self.find.as_ref().map_or(vec![], |f| {
            // Of a great many, those around the one in front.
            let from = f.at.saturating_sub(2000);
            let mark = |(i, r): (usize, &Range<usize>)| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(ca("amber", if i == f.at { 0.33 } else { 0.15 }));
            f.found.iter().enumerate().skip(from).take(4000).map(mark).collect()
        });
        self.marks.set(marks, cx);
        self.paint_ruler(cx);
        if let Some(r) = self.find.as_ref().filter(|_| go).and_then(|f| f.found.get(f.at)).cloned() {
            let (row, seen) = self.state.update(cx, |s, cx| {
                s.set_selected_range(r.clone(), cx);
                (s.text().offset_to_position(r.start).line, s.visible_row_range())
            });
            // The bar lies over the first lines.
            if seen.is_none_or(|v| !(v.start + 3..v.end.saturating_sub(1)).contains(&(row as usize))) {
                self.centre = Some(row);
            }
        }
        cx.notify();
    }

    fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        let Some(f) = self.find.as_ref().filter(|f| !f.found.is_empty()) else { return };
        let with = f.with.read(cx).value().to_string();
        let (first, last) = (f.found[0].start, f.found[f.found.len() - 1].end);
        // As VS Code: the first press only goes there.
        if !all && f.found.get(f.at) != Some(&sel) {
            return self.step(false, cx);
        }
        let found = f.found.clone();
        // A pattern's `$1` and the like; a plain text goes in as it is.
        let re = f.re.clone().filter(|_| f.regex);
        let put = move |matched: &str| re.as_ref().map_or_else(|| with.clone(), |re| re.replace(matched, with.as_str()).into_owned());
        self.state.update(cx, |s, cx| {
            if all {
                // One edit, one step to undo.
                let (text, mut out, mut at) = (s.text().slice(first..last).to_string(), String::new(), first);
                for r in &found {
                    out += &text[at - first..r.start - first];
                    out += &put(&text[r.start - first..r.end - first]);
                    at = r.end;
                }
                let top = s.scroll_y_f64();
                s.set_selected_range(first..last, cx);
                s.replace(out, window, cx);
                s.set_selected_range(first..first, cx);
                s.set_scroll_y_f64(top, cx);
            } else {
                let replaced = put(&s.selected_text().to_string());
                s.replace(replaced, window, cx);
            }
        });
        self.search(!all, cx);
    }

    pub fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("git.sb.goto")));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                let text = input.read(cx).value().to_string();
                let mut parts = text.split([':', ',']).map(|p| p.trim().parse::<u32>().ok());
                if let Some(line) = parts.next().flatten().filter(|l| *l > 0) {
                    this.go_to(Place { line, column: parts.next().flatten().unwrap_or(1) }, window, cx);
                }
                this.shut_bars(window, cx);
            }
            InputEvent::Blur => {
                this.goto = None;
                cx.notify();
            }
            _ => {}
        });
        self.goto = Some((input, sub));
        cx.notify();
    }

    fn shut_bars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goto = None;
        self.find = None;
        self.marks.clear(cx);
        self.paint_ruler(cx);
        self.state.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Monaco's find widget: the field with its three switches, the count, the arrows, find in selection, close; under it,
    /// when the chevron is open, what to put in the place.
    fn find_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.find.as_ref()?;
        let none = f.found.is_empty();
        let widget_fg: Hsla = rgb(0xcccccc).into();
        let label = if none {
            t("editor.find.none")
        } else {
            tp("editor.find.count", &[("n", &(f.at + 1).to_string()), ("total", &f.found.len().to_string())])
        };
        let field = |input: &Entity<InputState>, tail: Vec<AnyElement>| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .w(u(221.0))
                .h(u(29.0))
                .pl(u(5.0))
                .pr(u(2.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.53))
                .child(div().flex_1().min_w_0().text_size(u(13.0)).child(Input::new(input)))
                .children(tail)
        };
        let toggle = |id: &'static str, name: &str, tip_text: String, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .mx(u(1.0))
                .rounded(u(3.0))
                .border_1()
                .border_color(if on { ca("accent", 0.6) } else { transparent_black() })
                .bg(if on { ca("accent", 0.2) } else { transparent_black() })
                .cursor_pointer()
                .hover(|s| s.bg(look::tool_hover()))
                .aria_label(tip_text.clone())
                .tooltip(tip(tip_text))
                .child(ci(name, widget_fg))
        };
        let button = |id: &'static str, name: &str, tip_text: String, off: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .rounded(u(5.0))
                .when(off, |d| d.opacity(0.3))
                .when(!off, |d| d.cursor_pointer().hover(|s| s.bg(look::tool_hover())))
                .aria_label(tip_text.clone())
                .tooltip(tip(tip_text))
                .child(ci(name, widget_fg))
        };
        let switches = vec![
            toggle("case", "case-sensitive", t("editor.find.case"), f.case)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.case = !f.case;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
            toggle("word", "whole-word", t("editor.find.word"), f.word)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.word = !f.word;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
            toggle("regex", "regex", t("editor.find.regex"), f.regex)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.regex = !f.regex;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
        ];
        let more = div()
            .id("more")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(u(24.0))
            .h(u(25.0))
            .mt(u(1.0))
            .mr(u(-3.0))
            .rounded(u(3.0))
            .cursor_pointer()
            .hover(|s| s.bg(look::tool_hover()))
            .aria_label(t("editor.find.replace"))
            .tooltip(tip(t("editor.find.replace")))
            .child(ci(if f.replacing { "chevron-down" } else { "chevron-right" }, widget_fg))
            .act(cx, |this, _, _, cx| {
                if let Some(f) = &mut this.find {
                    f.replacing = !f.replacing;
                }
                cx.notify();
            });
        let first = div()
            .flex()
            .items_center()
            .child(field(&f.query, switches))
            .child(div().flex_none().w(u(71.0)).ml(u(3.0)).pl(u(2.0)).text_size(u(12.0)).text_color(widget_fg).child(label))
            .child(button("prev", "arrow-up", t("chat.find.prev"), none).act(cx, |this, _, _, cx| this.step(true, cx)))
            .child(button("next", "arrow-down", t("chat.find.next"), none).act(cx, |this, _, _, cx| this.step(false, cx)))
            .child(div().ml(u(3.0)).child(toggle("sel", "selection", t("editor.find.selection"), f.only.is_some()).act(cx, |this, _, _, cx| {
                let sel = this.state.read(cx).selected_range();
                if let Some(f) = &mut this.find {
                    f.only = if f.only.is_some() || sel.is_empty() { None } else { Some(sel) };
                }
                this.search(true, cx);
            })))
            .child(div().ml(u(2.0)).child(button("shut", "close", t("chat.find.close"), false).act(cx, |this, _, window, cx| this.shut_bars(window, cx))));
        let second = f.replacing.then(|| {
            div()
                .flex()
                .items_center()
                .mt(u(2.0))
                .child(field(&f.with, vec![]))
                .child(div().ml(u(3.0)).child(button("one", "replace", t("editor.find.replace"), none).act(cx, |this, _, window, cx| this.replace(false, window, cx))))
                .child(button("all", "replace-all", t("editor.find.replaceAll"), none).act(cx, |this, _, window, cx| this.replace(true, window, cx)))
        });
        let right = self.mini_w + 28.0;
        Some(
            self.bar(u(432.0))
                .right(px(right))
                .items_start()
                .pt(u(3.0))
                .pb(u(2.0))
                .pl(u(5.0))
                .pr(u(3.0))
                .rounded_b(u(4.0))
                .border_0()
                .shadow(vec![])
                .bg(look::code_bg())
                .text_color(widget_fg)
                .child(div().absolute().left_0().top_0().bottom_0().w(u(2.5)).bg(ca("accent", 0.45)))
                .child(more)
                .child(div().flex().flex_col().child(first).children(second)),
        )
    }

    fn bar(&self, width: Rems) -> Div {
        div()
            .absolute()
            .top_0()
            .w(width)
            .max_w(relative(0.9))
            .flex()
            .p(u(4.0))
            .rounded_b(u(6.0))
            .border_1()
            .border_color(hair())
            .bg(c("panel"))
            .shadow_md()
            .font_family(shape::family_of("system"))
            .text_size(u(12.0))
            .occlude()
    }

    // ---------- drawing ----------

    fn banner(&self, banner: Banner, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, label: String, f: fn(&mut Editor, u64) -> Next| {
            div()
                .id(id)
                .flex_none()
                .px(u(9.0))
                .py(u(3.0))
                .rounded(u(5.0))
                .border_1()
                .border_color(hair())
                .cursor_pointer()
                .hover(|s| s.border_color(c("accent")))
                .child(label)
                .act(cx, move |this: &mut Self, _, window, cx| this.with(window, cx, f))
        };
        let (text, buttons) = match banner {
            Banner::Conflict(m) => (m, vec![button("use-disk", t("editor.useDisk"), |e, id| e.use_disk(id)), button("keep-mine", t("editor.keepMine"), |e, id| e.keep_mine(id))]),
            Banner::Failed(m) => (m, vec![button("retry", t("common.retry"), |e, id| e.retry(id))]),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .px(u(12.0))
            .py(u(6.0))
            .border_b_1()
            .border_color(ca("amber", 0.35))
            .bg(ca("amber", 0.09))
            .text_size(u(12.0))
            .child(div().flex_1().min_w_0().child(text))
            .children(buttons)
    }

    /// The first lines of the blocks the top of the screen is in, kept over it (VS Code's sticky scroll).
    fn sticky(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.state.read(cx);
        let line_h = s.line_height()?;
        let top = -s.scroll_y_f64();
        if top < 1.0 {
            return None;
        }
        let first = s.visible_row_range()?.start;
        let syntax = self.syntax.borrow();
        // A line kept hides one more: the blocks of the line under them count.
        let mut rows = syntax.above(first);
        for _ in 0..4 {
            let next = syntax.above((first + rows.len()).min(s.text().lines_len().saturating_sub(1)));
            let next: Vec<usize> = next.into_iter().filter(|r| *r < first + rows.len()).collect();
            if next.len() <= rows.len() {
                break;
            }
            rows = next;
        }
        rows.truncate(5);
        if rows.is_empty() {
            return None;
        }
        let gutter = text_left(s)?;
        let digits = s.text().lines_len().to_string().len();
        let lines = rows.into_iter().map(|row| {
            let (text, line) = syntax.line(row);
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            let runs: Vec<_> = line.runs.into_iter().filter(|(r, _)| r.end <= text.len()).collect();
            div()
                .id(("sticky", row))
                .flex()
                .h(line_h)
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(look::hover()))
                .child(div().flex_none().w(gutter).text_color(look::ln()).child(format!("{:>digits$}", row + 1)))
                .child(StyledText::new(text).with_highlights(runs))
                .act(cx, move |this: &mut Self, _, window, cx| {
                    this.go_to(Place { line: row as u32 + 1, column: 1 }, window, cx);
                    this.focus(window, cx);
                })
        });
        Some(div().absolute().top_0().left_0().right(px(14.0 + self.mini_w)).flex().flex_col().bg(look::code_bg()).border_b_1().border_color(hair()).children(lines))
    }

    /// The problem under the mouse.
    fn popover(&self, cx: &App) -> Option<Div> {
        let s = self.state.read(cx);
        let told = self.told.filter(|at| *at == s.cursor()).and_then(|at| self.problems.iter().find(|p| p.0.start == at));
        let (range, message): (_, SharedString) = match (told, s.diagnostic_popover()) {
            (Some((range, _, key)), _) => (range.clone(), t(key).into()),
            (_, Some(e)) if !self.typed => (e.range.clone(), e.message.clone()),
            _ => return None,
        };
        let at = s.range_to_bounds(&range)?;
        let origin = s.input_bounds().origin;
        Some(
            div()
                .absolute()
                .left(at.left() - origin.x)
                .top(at.bottom() - origin.y + px(2.0))
                .max_w(u(420.0))
                .px(u(8.0))
                .py(u(4.0))
                .rounded(u(5.0))
                .border_1()
                .border_color(hair())
                .bg(c("panel"))
                .shadow_md()
                .font_family(shape::family_of("system"))
                .text_size(u(12.0))
                .child(message),
        )
    }

    fn code(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (font, size, line_h) = (look::code_font(), look::code_size(), line_height());
        let focused = self.state.read(cx).presentation().focus_handle().is_focused(window);
        self.state.update(cx, |s, _| s.set_editor_style(editor_style(focused)));
        self.place(line_h as f64, cx);
        let mini = self.minimap(&font, size, window, cx);
        // VS Code's ruler, 120 characters in.
        let ruler = text_left(self.state.read(cx)).map(|x| x + s120(&font, size, window));
        let goto = self.goto.as_ref().map(|(input, _)| {
            self.bar(u(320.0)).left(relative(0.5)).ml(u(-160.0)).child(
                div().flex().flex_1().items_center().h(u(26.0)).px(u(7.0)).rounded(u(4.0)).border_1().border_color(c("accent")).bg(look::input_bg()).child(Input::new(input)),
            )
        });
        div()
            .id("fe-code")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(font)
            .text_size(px(size))
            .line_height(px(line_h))
            .text_color(look::code_fg())
            .children(ruler.map(|x| div().absolute().top_0().bottom_0().left(x).w(px(1.0)).bg(look::code_fg().opacity(0.1))))
            .child(EditorView::new(&self.state))
            .children(mini)
            .children(self.sticky(cx))
            .children(self.suggest_box(cx))
            .children(self.palette.as_ref().map(|(p, _)| deferred(p.clone())))
            .children(self.popover(cx).map(deferred))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if std::mem::take(&mut this.typed) {
                    cx.notify();
                }
            }))
            .children(self.find_bar(cx).map(deferred))
            .children(goto.map(deferred))
            .into_any_element()
    }

    /// The minimap at the right of the text (Monaco's default: the characters 1 by 2 points, the slider shown under the mouse).
    fn minimap(&mut self, font: &SharedString, size: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = window.text_system().resolve_font(&gpui::font(font.clone()));
        let char_w = f32::from(window.text_system().layout_width(id, px(size), '0'));
        let w = code::mini_width(self.state.read(cx), self.mini_w, char_w);
        if (w - self.mini_w).abs() > 0.5 {
            self.mini_w = w;
            self.state.update(cx, |s, _| s.set_editor_paddings(Edges { top: px(4.0), right: px(w), ..Default::default() }));
            cx.notify();
        }
        let (fg, tab) = (look::code_fg(), self.indent.tab_size as usize);
        let key = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            (self.rev, self.lang.map(|l| l.id), fg.h.to_bits(), fg.l.to_bits(), c("a12").h.to_bits(), c("a1").h.to_bits(), c("a14").h.to_bits()).hash(&mut h);
            h.finish()
        };
        let view = code::mini_view(self.state.read(cx), key).filter(|_| w > 0.0)?;
        let syntax = self.syntax.clone();
        let draw: code::Cells = Rc::new(move |row| {
            let Ok(syntax) = syntax.try_borrow() else { return vec![] };
            let (text, line) = syntax.line(row);
            let colors: Vec<_> = line.runs.iter().filter_map(|(r, st)| st.color.map(|c| (r.clone(), c))).collect();
            code::cells(&text, &colors, fg, tab)
        });
        Some(div().absolute().top_0().bottom_0().right(px(14.0)).w(px(w)).child(code::minimap(&self.mini, view, draw, code::mini_jump(self.state.clone()))).into_any_element())
    }

    /// The place asked for, once the text has been laid out.
    fn place(&mut self, line_h: f64, cx: &mut Context<Self>) {
        let view = f64::from(f32::from(self.state.read(cx).input_bounds().size.height));
        if view <= 0.0 {
            if self.centre.is_some() || self.share.is_some() {
                cx.notify();
            }
            return;
        }
        let share = self.share.take();
        if let Some(line) = self.centre.take() {
            self.state.update(cx, |s, cx| {
                let row = s.display_map().buffer_line_to_display_row(line as usize) as f64;
                s.set_scroll_y_f64(-(row * line_h - (view - line_h) / 2.0).max(0.0), cx);
            });
        } else if let Some(share) = share {
            self.state.update(cx, |s, cx| s.set_scroll_y_f64(-share * s.content_height_f64(), cx));
        }
    }

    fn markdown(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((text, path)) = self.files.upgrade().and_then(|f| f.read(cx).editor.tab(self.id).map(|t| (t.text().clone(), t.path.clone().unwrap_or_default()))) else {
            return div().into_any_element();
        };
        // The page ends in empty space, 40% of the window's height (the original's `padding-bottom: 40vh`): a paragraph of nothing but
        // a no-break space is about 37 points tall.
        let tail = "\n\n\u{a0}".repeat((f32::from(window.viewport_size().height) * 0.4 / 37.0).ceil() as usize);
        let shown = |text: &str| format!("{text}{tail}");
        match &mut self.preview {
            Some(p) if (Arc::ptr_eq(&p.text, &text) || p.text == text) && p.tail == tail.len() => {}
            Some(p) => {
                p.text = text.clone();
                p.tail = tail.len();
                if let Ok(mut pictures) = p.pictures.lock() {
                    pictures.retain(|(uri, _)| text.contains(uri.as_ref()));
                }
                p.state.update(cx, |s, cx| s.set_text(&shown(&text), cx));
            }
            None => {
                let state = cx.new(|cx| TextViewState::markdown(&shown(&text), cx).selectable(true).scrollable(true));
                self.preview = Some(Preview { state, text: text.clone(), tail: tail.len(), code: code_colors(), pictures: Pictures::default() });
            }
        }
        if let Some(p) = self.preview.as_mut().filter(|p| p.code.0 != look::code_fg()) {
            p.code = code_colors();
        }
        let Some(p) = &self.preview else { return div().into_any_element() };
        let list = p.state.read(cx).list_state().clone();
        if let Some(share) = self.share.filter(|_| list.item_count() > 0) {
            self.share = None;
            list.scroll_to(ListOffset { item_ix: (share * list.item_count() as f64).round() as usize, offset_in_item: px(0.0) });
        }
        let body = if text.trim().is_empty() {
            div().w_full().max_w(u(880.0)).px(u(26.0)).py(u(18.0)).italic().text_color(c("dim")).child(t("editor.empty")).into_any_element()
        } else {
            let this = cx.weak_entity();
            let dir = Path::new(&path).parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let pictures = p.pictures.clone();
            let view = TextView::new(&p.state)
                .style(markdown_style(&text))
                .selectable(true)
                .scrollable(true)
                .markdown_raw_html(true)
                .image_source(move |uri| picture(uri, &dir, &pictures))
                .shared_code_block_highlighter(p.code.1.clone())
                .on_link_click(move |link, _, window, cx| {
                    let link = link.to_string();
                    let _ = this.update(cx, |this, cx| this.follow(&link, window, cx));
                });
            div().w_full().h_full().max_w(u(880.0)).px(u(26.0)).pt(u(18.0)).child(view).into_any_element()
        };
        div()
            .id("fe-preview")
            .track_focus(&self.preview_focus)
            // Select-all takes the page's empty tail too: what is copied ends where the text does.
            .capture_action(cx.listener(|this, _: &gpui_base::input::Copy, _, cx| {
                let Some(p) = this.preview.as_ref() else { return };
                let text = p.state.read(cx).selected_text();
                let kept = text.trim_end_matches(|c: char| c.is_whitespace());
                if kept.len() != text.len() && !kept.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(kept.to_owned()));
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .justify_center()
            .overflow_hidden()
            .font_family(shape::family_of("system"))
            .text_size(u(14.0))
            .line_height(relative(1.6))
            .text_color(look::code_fg())
            .child(body)
            .into_any_element()
    }

    /// A link of the preview, clicked: a heading, a page in the browser, or a file beside this one.
    fn follow(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = self.files.upgrade() else { return };
        let (href, cwd) = {
            let e = &files.read(cx).editor;
            (e.href(self.id, link), e.tab(self.id).map(|t| t.cwd.clone()).unwrap_or_default())
        };
        match href {
            Href::Anchor(name) => self.reveal(&name, cx),
            Href::Web(url) => cx.open_url(&url),
            Href::File { path, line } => {
                let id = self.id;
                // The model may show another file at once: not while this one is being drawn.
                window.defer(cx, move |window, cx| files.update(cx, |f, cx| f.ask(&path, line, Some(id), &[], &cwd, window, cx)));
            }
            Href::Nothing => {}
        }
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
fn text_left(s: &EditorState) -> Option<Pixels> {
    Some(s.text_bounds()?.left() - s.input_bounds().left() + s.text_origin_offset()?)
}

fn s120(font: &SharedString, size: f32, window: &Window) -> Pixels {
    let id = window.text_system().resolve_font(&gpui::font(font.clone()));
    window.text_system().layout_width(id, px(size), '0') * 120.0
}

/// Where a picture of the preview is: beside the file (as the original, only a picture, and not too big), or on the web.
fn picture(uri: &SharedUri, dir: &Path, pictures: &Pictures) -> ImageSource {
    let s: &str = uri.as_ref();
    if s.starts_with("http://") || s.starts_with("https://") {
        return uri.clone().into();
    }
    // A picture written into the text itself: `data:image/png;base64,…`.
    if let Some(rest) = s.strip_prefix("data:") {
        let Ok(mut pictures) = pictures.lock() else { return Path::new("").into() };
        let found = pictures.iter().find(|(u, _)| std::ptr::eq::<str>(u.as_ref(), s) || u == uri).map(|(_, i)| i.clone());
        let image = found.or_else(|| data_picture(rest).inspect(|image| pictures.push((uri.clone(), image.clone()))));
        return image.map_or_else(|| Path::new("").into(), ImageSource::Image);
    }
    let name = files::percent_decode(s.strip_prefix("file://").unwrap_or(s).split(['?', '#']).next().unwrap_or_default());
    let path = dir.join(&name);
    if files::is_picture(&name) && files::is_picture(&path.to_string_lossy()) { path.into() } else { Path::new("").into() }
}

/// The picture a `data:` address holds (after "data:"): its type, then `;base64,` and the bytes, or the bytes in percent signs.
fn data_picture(rest: &str) -> Option<Arc<Image>> {
    let (head, body) = rest.split_once(',')?;
    // Not more than 24 MB.
    if body.len() > 24_000_000 {
        return None;
    }
    let mut parts = head.split(';');
    let mime = parts.next().unwrap_or_default().to_ascii_lowercase();
    let format = match mime.as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/svg+xml" => ImageFormat::Svg,
        "image/bmp" => ImageFormat::Bmp,
        "image/tiff" => ImageFormat::Tiff,
        "image/x-icon" | "image/vnd.microsoft.icon" => ImageFormat::Ico,
        _ => return None,
    };
    let bytes = if parts.any(|p| p.eq_ignore_ascii_case("base64")) { base64(body)? } else { files::percent_decode(body).into_bytes() };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// Base64 (the plain alphabet or the URL one; blanks and the `=` at the end are left out).
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn code_colors() -> (Hsla, CodeColors) {
    (look::code_fg(), Arc::new(|block| code_runs(&block.code(), block.lang().as_deref())))
}

/// A code block's colours, in the language its fence names.
fn code_runs(code: &str, lang: Option<&str>) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(lang) = lang.and_then(highlight::by_name) else { return vec![] };
    highlight::lex(code, lang)
        .into_iter()
        .zip(code.split('\n').scan(0, |at, l| {
            let from = *at;
            *at += l.len() + 1;
            Some(from)
        }))
        .flat_map(|(runs, from)| runs.into_iter().map(move |(r, k)| (from + r.start..from + r.end, highlight::style(k))))
        .collect()
}

fn markdown_style(text: &str) -> TextViewStyle {
    let hi = c("txt");
    let mut cell = StyleRefinement::default().px(u(12.0)).py(u(5.0));
    cell.border_color = Some(hair());
    // A column is given the width its longest cell is drawn with, and gpui breaks lines by the letters' own widths, a little
    // more than that: without long rows nothing is broken.
    if !text.lines().any(|l| l.trim_start().starts_with('|') && l.len() > 110) {
        cell = cell.whitespace_nowrap();
    }
    // Wider than the page, it scrolls.
    let mut table = StyleRefinement::default().bg(transparent_black());
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .with_foreground(look::code_fg())
        .with_muted_foreground(c("dim"))
        .with_link(c("accent"))
        .with_selection(ca("selection", 0.45))
        .with_code_background(ca("bg", 0.45))
        .with_border(hair())
        .with_paragraph_gap(rems(1.1))
        .with_heading(move |level| {
            let size = [2.0, 1.5, 1.25, 1.0, 0.875, 0.85][(level as usize).clamp(1, 6) - 1];
            let s = StyleRefinement::default().text_size(u(14.0 * size)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.25)).text_color(if level == 6 { c("dim") } else { hi }).pt(u(8.0));
            if level < 3 { s.pb(u(6.0)).border_b_1().border_color(hair()) } else { s }
        })
        .with_code_block(StyleRefinement::default().px(u(14.0)).py(u(12.0)).rounded(u(6.0)).border_1().border_color(hair()).font_family(look::code_font()).text_size(px(look::code_size())).line_height(relative(1.45)))
        .with_inline_code(HighlightStyle { background_color: Some(ca("accent", 0.1)), ..Default::default() })
        .with_blockquote_style(StyleRefinement::default().border_l(px(3.0)).border_color(hair()).pl(u(14.0)).text_color(c("dim")))
        .with_table(table)
        .with_table_cell(cell)
        .with_table_head(StyleRefinement::default().bg(transparent_black()).whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).text_color(hi))
}

/// A Markdown text's headings: the name GitHub links them by, and where each is in the source.
fn headings(text: &str) -> Vec<(String, Range<usize>)> {
    let mut out: Vec<(String, Range<usize>)> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut at, mut fence) = (0, None);
    for line in text.split_inclusive('\n') {
        let from = at;
        at += line.len();
        let bare = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| bare.starts_with(m));
        if mark.is_some() && (fence.is_none() || fence == mark) {
            fence = if fence.is_some() { None } else { mark };
            continue;
        }
        let level = bare.bytes().take_while(|b| *b == b'#').count();
        if fence.is_some() || !(1..=6).contains(&level) || !bare[level..].starts_with([' ', '\t']) {
            continue;
        }
        // A link's address isn't part of the name.
        let mut name = String::new();
        let mut rest = bare[level..].trim().trim_end_matches('#');
        while let Some(i) = rest.find("](") {
            name.push_str(&rest[..i]);
            rest = rest[i + 2..].split_once(')').map_or("", |x| x.1);
        }
        name.push_str(rest);
        let slug: String = name.trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-')).map(|c| if c == ' ' { '-' } else { c }).collect();
        let n = seen.entry(slug.clone()).or_insert(0);
        let start = from + (line.len() - bare.len()) + level + 1;
        out.push((if *n > 0 { format!("{slug}-{n}") } else { slug }, start..from + line.trim_end().len()));
        *n += 1;
    }
    out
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

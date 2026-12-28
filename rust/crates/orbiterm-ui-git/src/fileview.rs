//! One open file in the editor card (file-editor.js): the text with VS Code's looks and keys, its find and go-to-line bars, or
//! a Markdown file as it reads.

use crate::codicon::ci;
use crate::fileedit::Files;
use crate::highlight::{self, Lang};
use crate::look::{self, u};
use crate::parts::{Act as _, al, al_toggle};
use crate::syntax::{self, LineOp, Problem, Shared, Syntax};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    Diagnostic, DiagnosticColors, DiagnosticSeverity, Editor as EditorView, EditorState, HighlightStyleResolver, Input, InputEditorStyle, InputEvent, InputState,
    Position, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt, TabSize,
};
use gpui_base::text::{CodeBlock, TextView, TextViewState, TextViewStyle};
use orbiterm_base::{t, tp};
use orbiterm_git::editor::{Banner, Editor, Href, Mode, Next, Place};
use orbiterm_git::files;
use orbiterm_ui::{c, ca, hair, shape};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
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
    found: Vec<Range<usize>>,
    /// The one in front.
    at: usize,
    _subs: [Subscription; 2],
}

type CodeColors = Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

struct Preview {
    state: Entity<TextViewState>,
    text: Arc<str>,
    /// One for as long as the theme stays: the blocks' colours are kept by it.
    code: (Hsla, CodeColors),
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
        let [pair, marks] = state.update(cx, |s, cx| {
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
                InputEvent::Blur => this.with(window, cx, |e, id| e.save(id)),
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
        match key {
            "s" if command && !m.alt && !m.shift => self.with(window, cx, |e, id| e.save_key(id)),
            "v" if command && !m.alt && m.shift && self.lang.is_some_and(|l| l.id == "markdown") => self.toggle_mode(window, cx),
            _ if !code => return false,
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
            self.find = Some(Find { query, with, replacing, case: false, found: vec![], at: 0, _subs: subs });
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
        let (query, any_case) = (f.query.read(cx).value().to_string(), !f.case);
        let from = self.state.update(cx, |s, cx| {
            s.set_search_query(query, any_case, cx);
            f.found = s.search_session().matcher.matched_ranges().to_vec();
            // Its own marks aren't wanted: only what it finds.
            s.close_search(cx);
            s.selected_range().start
        });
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
        self.state.update(cx, |s, cx| {
            if all {
                // One edit, one step to undo.
                let (text, mut out, mut at) = (s.text().slice(first..last).to_string(), String::new(), first);
                for r in &found {
                    out += &text[at - first..r.start - first];
                    out += &with;
                    at = r.end;
                }
                let top = s.scroll_y_f64();
                s.set_selected_range(first..last, cx);
                s.replace(out, window, cx);
                s.set_selected_range(first..first, cx);
                s.set_scroll_y_f64(top, cx);
            } else {
                s.replace(with, window, cx);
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
        self.state.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn find_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.find.as_ref()?;
        let none = f.found.is_empty();
        let empty = f.query.read(cx).value().is_empty();
        let label = if empty { String::new() } else if none { t("chat.find.noMatch") } else { format!("{}/{}", f.at + 1, f.found.len()) };
        let field = |input: &Entity<InputState>, bad: bool| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .h(u(26.0))
                .px(u(7.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(if bad { ca("red", 0.7) } else { hair() })
                .bg(look::input_bg())
                .child(Input::new(input))
        };
        let row = || div().flex().items_center().gap(u(4.0));
        let first = row()
            .child(field(&f.query, none && !empty))
            .child(div().flex_none().min_w(u(54.0)).px(u(4.0)).text_color(if none && !empty { c("red") } else { c("dim") }).child(label))
            .child(al_toggle("case", "case-sensitive", t("editor.find.case"), f.case).act(cx, |this, _, _, cx| {
                if let Some(f) = &mut this.find {
                    f.case = !f.case;
                }
                this.search(true, cx);
            }))
            .child(al("prev", "arrow-up", t("chat.find.prev")).act(cx, |this, _, _, cx| this.step(true, cx)))
            .child(al("next", "arrow-down", t("chat.find.next")).act(cx, |this, _, _, cx| this.step(false, cx)))
            .child(al("shut", "close", t("chat.find.close")).act(cx, |this, _, window, cx| this.shut_bars(window, cx)));
        let second = f.replacing.then(|| {
            row()
                .child(field(&f.with, false))
                .child(al("one", "replace", t("editor.find.replace")).act(cx, |this, _, window, cx| this.replace(false, window, cx)))
                .child(al("all", "replace-all", t("editor.find.replaceAll")).act(cx, |this, _, window, cx| this.replace(true, window, cx)))
        });
        let more = al("more", if f.replacing { "chevron-down" } else { "chevron-right" }, t("editor.find.replace")).act(cx, |this, _, _, cx| {
            if let Some(f) = &mut this.find {
                f.replacing = !f.replacing;
            }
            cx.notify();
        });
        Some(self.bar(u(430.0)).right(u(26.0)).items_start().gap(u(2.0)).child(more).child(div().flex().flex_col().flex_1().min_w_0().gap(u(4.0)).child(first).children(second)))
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
        Some(div().absolute().top_0().left_0().right(px(14.0)).flex().flex_col().bg(look::code_bg()).border_b_1().border_color(hair()).children(lines))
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
            .children(self.sticky(cx))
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

    fn markdown(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some((text, path)) = self.files.upgrade().and_then(|f| f.read(cx).editor.tab(self.id).map(|t| (t.text().clone(), t.path.clone().unwrap_or_default()))) else {
            return div().into_any_element();
        };
        match &mut self.preview {
            Some(p) if Arc::ptr_eq(&p.text, &text) || p.text == text => {}
            Some(p) => {
                p.text = text.clone();
                p.state.update(cx, |s, cx| s.set_text(&text, cx));
            }
            None => self.preview = Some(Preview { state: cx.new(|cx| TextViewState::markdown(&text, cx).selectable(true).scrollable(true)), text: text.clone(), code: code_colors() }),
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
            let view = TextView::new(&p.state)
                .style(markdown_style(&text))
                .selectable(true)
                .scrollable(true)
                .markdown_raw_html(true)
                .image_source(move |uri| picture(uri, &dir))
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
fn picture(uri: &SharedUri, dir: &Path) -> ImageSource {
    let s = uri.to_string();
    if s.starts_with("http://") || s.starts_with("https://") {
        return uri.clone().into();
    }
    let name = files::percent_decode(s.strip_prefix("file://").unwrap_or(&s).split(['?', '#']).next().unwrap_or_default());
    let path = dir.join(&name);
    if files::is_picture(&name) && files::is_picture(&path.to_string_lossy()) { path.into() } else { Path::new("").into() }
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
        let body = if self.mode(cx) == Mode::Preview { self.markdown(cx) } else { self.code(window, cx) };
        div().size_full().flex().flex_col().children(banner).child(div().relative().flex_1().min_h_0().child(body))
    }
}

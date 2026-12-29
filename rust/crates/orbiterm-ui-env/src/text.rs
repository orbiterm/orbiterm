//! The env file as text (env-editor.js, EnvTextEditor): VS Code's editor in the terminals' font, with its dotenv colours, its
//! find bar and its keys. A copy is marked as a secret; while the streamer mode hides values the text is the masked one, is only
//! read, and nothing of it is copied.

use crate::kit::{self, r, sans, u};
use crate::{clipboard, icons};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    Copy, Cut, DiagnosticColors, Editor as TextView, EditorState as TextState, FoldRange, HighlightStyleResolver, Input, InputAccessibility, InputEdit, InputEditorStyle, InputEvent, InputHighlighter,
    InputState, OverviewRulerDecorationCollection, Paste, Position, RangeDecorationCollection, Rope, RopeExt,
};
use orbiterm_base::t;
use orbiterm_ui::code::{self, Lights, MiniState};
use orbiterm_ui::{c, ca, hair, icon_button};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

// ---------- the colours ----------

struct NoStyles;
impl HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

fn editor_style(finding: bool, focused: bool) -> InputEditorStyle {
    InputEditorStyle {
        foreground: c("code-fg"),
        muted_foreground: c("a8"),
        background: c("code-bg"),
        border: hair(),
        selection: if finding { ca("amber", 0.33) } else { ca("selection", if focused { 0.33 } else { 0.18 }) },
        caret: c("code-cursor"),
        diagnostics: DiagnosticColors { error: c("red"), warning: c("amber"), info: c("sky"), hint: c("dim") },
        highlight_styles: Arc::new(NoStyles),
        editor_invisible: Some(c("code-fg").opacity(0.15)),
        editor_active_line: Some(c("code-fg").opacity(0.04)),
        editor_gutter_background: None,
        fold_icon_renderer: None,
    }
}

/// The text as the grammar and the minimap read it, and how deep in brackets each line starts.
#[derive(Default)]
struct Doc {
    text: Rope,
    starts: Vec<u32>,
}

/// VS Code's dotenv grammar, over the lines that are drawn.
struct Dotenv {
    doc: Rc<RefCell<Doc>>,
}

/// The colours of the brackets one inside the other (`editorBracketHighlight.foreground1…6`).
const BRACKETS: [Token; 6] = ["a12", "a2", "a3", "a9", "a13", "a14"];

/// A longer text has no coloured brackets.
const BRACKETS_UP_TO: usize = 300_000;

type Token = &'static str;

/// The colour of each byte of a line ("": plain text), and where the line is a comment or a string: brackets there aren't
/// brackets of code.
fn line_colors(line: &str) -> (Vec<Token>, Vec<Range<usize>>) {
    let mut quoted: Vec<Range<usize>> = vec![];
    let mut out = vec![""; line.len()];
    let space = |s: &str| s.chars().next().filter(|c| c.is_whitespace()).map_or(0, char::len_utf8);
    let lead = space(line);
    let key = |out: &mut Vec<Token>, from: usize, to: usize| {
        let part = &line[from..to];
        let export = part.find("export").filter(|i| part[i + 6..].starts_with(char::is_whitespace)).filter(|i| *i == 0).map_or(0, |_| 6 + space(&part[6..]));
        out[from..from + export].fill("a1");
        out[from + export..to].fill("a3");
    };
    if line[lead..].starts_with('#') || line.starts_with('#') {
        let from = if line.starts_with('#') { 0 } else { lead };
        out[from..].fill("a8");
        quoted.push(from..line.len());
        return (out, quoted);
    }
    let Some(eq) = line.find('=') else { return (out, quoted) };
    out[eq] = "a1";
    if let Some((num, comment)) = number(line, eq) {
        key(&mut out, 0, eq);
        out[num].fill("a12");
        if let Some(at) = comment {
            out[at..].fill("a8");
            quoted.push(at..line.len());
        }
        return (out, quoted);
    }
    let end = eq - line[..eq].chars().next_back().filter(|c| c.is_whitespace()).map_or(0, char::len_utf8);
    key(&mut out, lead.min(end), end);
    // The value: what starts first wins, up to its last end, as TextMate looks for them.
    let mut at = eq + 1;
    while at < line.len() {
        let rest = &line[at..];
        let whole = |open: &str, close: &str| {
            let i = rest.find(open)?;
            let end = rest.rfind(close).filter(|e| *e >= i + open.len())?;
            Some((i, end + close.len()))
        };
        let found = [rest.find('#').map(|i| (i, rest.len(), 0)), whole("\"", "\"").map(|(a, b)| (a, b, 1)), whole("'", "'").map(|(a, b)| (a, b, 2)), whole("${", "}").map(|(a, b)| (a, b, 3))];
        let Some((a, b, kind)) = found.into_iter().flatten().min_by_key(|f| f.0) else { break };
        let (a, b) = (at + a, at + b);
        match kind {
            0 => out[a..b].fill("a8"),
            1 => {
                out[a..b].fill("a14");
                in_string(line, a + 1, b - 1, &mut out);
            }
            2 => out[a..b].fill("a14"),
            _ => interpolation(a, b, "a3", &mut out),
        }
        if kind < 3 {
            quoted.push(a..b);
        }
        at = b;
    }
    (out, quoted)
}

/// The brackets of code on a line: where each is, and how deep (from `depth` on). The depth after the line.
fn brackets(line: &str, quoted: &[Range<usize>], mut depth: u32) -> (Vec<(usize, u32)>, u32) {
    let mut out = vec![];
    for (i, b) in line.bytes().enumerate() {
        if !matches!(b, b'(' | b'[' | b'{' | b')' | b']' | b'}') || quoted.iter().any(|q| q.contains(&i)) {
            continue;
        }
        if matches!(b, b'(' | b'[' | b'{') {
            out.push((i, depth));
            depth += 1;
        } else {
            depth = depth.saturating_sub(1);
            out.push((i, depth));
        }
    }
    (out, depth)
}

fn interpolation(a: usize, b: usize, name: Token, out: &mut [Token]) {
    out[a..a + 2].fill("a1");
    out[a + 2..b - 1].fill(name);
    out[b - 1] = "a1";
}

/// Inside double quotes: `${NAME}` and the escapes.
fn in_string(line: &str, mut at: usize, end: usize, out: &mut [Token]) {
    while at < end {
        let rest = &line[at..end];
        let var = rest.find("${").and_then(|i| rest.rfind('}').filter(|e| *e >= i + 2).map(|e| (i, e + 1)));
        let escape = rest.match_indices('\\').find_map(|(i, _)| {
            let next = rest.as_bytes().get(i + 1)?;
            let hex = rest.as_bytes().get(i + 2..i + 6).is_some_and(|h| h.iter().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b)));
            if b"nrtfb\"'\\".contains(next) { Some((i, i + 2)) } else { (*next == b'u' && hex).then_some((i, i + 6)) }
        });
        match (var, escape) {
            (Some((a, b)), e) if e.is_none_or(|e| a < e.0) => {
                interpolation(at + a, at + b, "a12", out);
                at += b;
            }
            (_, Some((a, b))) => {
                out[at + a..at + b].fill("a1");
                at += b;
            }
            _ => break,
        }
    }
}

/// `NAME = 12.5 # words`: where the number is, and the comment.
fn number(line: &str, eq: usize) -> Option<(Range<usize>, Option<usize>)> {
    let blank = [' ', '\t'];
    let name = line[..eq].trim_matches(blank);
    let name = name.strip_prefix("export").filter(|n| n.starts_with(blank)).map_or(name, |n| n.trim_start_matches(blank));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return None;
    }
    let value = &line[eq + 1..];
    let from = eq + 1 + (value.len() - value.trim_start_matches(blank).len());
    let len = line[from..].find(|c: char| !matches!(c, '0'..='9' | '_' | '.' | '+' | '-')).unwrap_or(line.len() - from);
    let digits = line[from..from + len].trim_start_matches(['+', '-']);
    let fine = |p: &str| p.starts_with(|c: char| c.is_ascii_digit()) && p.ends_with(|c: char| c.is_ascii_digit()) && !p.contains(['+', '-', '.']);
    let sign = len - digits.len();
    if sign > 1 || !(match digits.split_once('.') {
        Some((a, b)) => fine(a) && fine(b),
        None => fine(digits),
    }) {
        return None;
    }
    let rest = line[from + len..].trim_start_matches(blank);
    (rest.is_empty() || rest.starts_with('#')).then(|| (from..from + len, (!rest.is_empty()).then(|| line.len() - rest.len())))
}

impl InputHighlighter for Dotenv {
    fn language(&self) -> SharedString {
        "dotenv".into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, _: bool, _: &mut Window, _: &mut Context<TextState>) {
        let mut doc = self.doc.borrow_mut();
        doc.text = text.clone();
        doc.starts.clear();
        if text.len() > BRACKETS_UP_TO {
            return;
        }
        let mut depth = 0;
        for line in text.to_string().split('\n') {
            doc.starts.push(depth);
            let line = line.strip_suffix('\r').unwrap_or(line);
            depth = brackets(line, &line_colors(line).1, depth).1;
        }
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let doc = self.doc.borrow();
        let text = &doc.text;
        let mut out: Vec<(Range<usize>, HighlightStyle)> = vec![];
        let end = range.end.min(text.len());
        let mut at = range.start;
        while at < end {
            let row = text.offset_to_point(at).row;
            let start = text.line_start_offset(row);
            let line = text.slice_line(row).to_string();
            let line = line.trim_end_matches(['\n', '\r']);
            let (mut colors, quoted) = line_colors(line);
            if let Some(depth) = doc.starts.get(row) {
                for (i, level) in brackets(line, &quoted, *depth).0 {
                    colors[i] = BRACKETS[level as usize % 6];
                }
            }
            let stop = (start + line.len()).min(end);
            while at < stop {
                let token = colors[at - start];
                let to = colors[at - start..stop - start].iter().position(|t| *t != token).map_or(stop, |n| at + n);
                out.push((at..to, HighlightStyle { color: (!token.is_empty()).then(|| c(token)), ..Default::default() }));
                at = to;
            }
            // The line's end, up to the next line.
            let next = (if row + 1 < text.lines_len() { text.line_start_offset(row + 1) } else { text.len() }).min(end);
            if next <= at {
                break;
            }
            out.push((at..next, HighlightStyle::default()));
            at = next;
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

// ---------- the keys that change whole lines ----------

#[derive(Clone, Copy, PartialEq)]
enum Lines {
    Comment,
    Up,
    Down,
    CopyUp,
    CopyDown,
    Delete,
    Above,
    Below,
}

/// What to replace with what, and the selection after it.
fn line_op(text: &Rope, sel: Range<usize>, op: Lines) -> Option<(Range<usize>, String, Range<usize>)> {
    let first = text.offset_to_point(sel.start).row;
    let mut last = text.offset_to_point(sel.end).row;
    if last > first && text.line_start_offset(last) == sel.end {
        last -= 1;
    }
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    let rows = text.lines_len();
    let part = |a: usize, b: usize| text.slice(a..b).to_string();
    match op {
        Lines::Comment => {
            let old = part(from, to);
            let lines: Vec<&str> = old.split('\n').collect();
            let filled = || lines.iter().filter(|l| !l.trim().is_empty());
            let on = filled().next().is_some() && filled().all(|l| l.trim_start().starts_with('#'));
            let lead = filled().map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let (mut before, mut after) = (0isize, 0isize);
            let mut new: Vec<String> = Vec::with_capacity(lines.len());
            for (i, l) in lines.iter().enumerate() {
                let line = if l.trim().is_empty() {
                    (*l).to_owned()
                } else if on {
                    let at = l.len() - l.trim_start().len();
                    let rest = &l[at + 1..];
                    format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
                } else {
                    format!("{}# {}", &l[..lead], &l[lead..])
                };
                let by = line.len() as isize - l.len() as isize;
                if i == 0 {
                    before = by;
                }
                after += by;
                new.push(line);
            }
            let start = (sel.start as isize + before).max(from as isize) as usize;
            let end = (sel.end as isize + after).max(start as isize) as usize;
            Some((from..to, new.join("\n"), start..end))
        }
        Lines::Up if first > 0 => {
            let above = text.line_start_offset(first - 1);
            let by = from - above;
            Some((above..to, format!("{}\n{}", part(from, to), part(above, from - 1)), sel.start - by..sel.end - by))
        }
        Lines::Down if last + 1 < rows => {
            let end = text.line_end_offset(last + 1);
            let below = part(text.line_start_offset(last + 1), end);
            let by = below.len() + 1;
            Some((from..end, format!("{below}\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        Lines::CopyUp => Some((to..to, format!("\n{}", part(from, to)), sel)),
        Lines::CopyDown => {
            let by = to - from + 1;
            Some((to..to, format!("\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        Lines::Delete => {
            let whole = whole_lines(text, first, last);
            let at = whole.start;
            Some((whole, String::new(), at..at))
        }
        Lines::Above => Some((from..from, "\n".into(), from..from)),
        Lines::Below => Some((to..to, "\n".into(), to + 1..to + 1)),
        Lines::Up | Lines::Down => None,
    }
}

/// Lines with the end that goes when they are deleted.
fn whole_lines(text: &Rope, first: usize, last: usize) -> Range<usize> {
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    if last + 1 < text.lines_len() { from..text.line_start_offset(last + 1) } else { from.saturating_sub(1)..to }
}

fn mark(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

// ---------- the field ----------

pub enum PaneEvent {
    Typed,
    /// Something was put on the clipboard.
    Copied,
    /// The cursor is somewhere else.
    Moved,
}

struct Find {
    query: Entity<InputState>,
    with: Entity<InputState>,
    /// The second row, with what to put in its place.
    replacing: bool,
    case: bool,
    _subs: [Subscription; 2],
}

/// One document in the field. Another file, or the masked text, is another one of these: an undo never brings one's text into
/// the other.
pub struct TextPane {
    state: Entity<TextState>,
    masked: bool,
    find: Option<Find>,
    /// A line for the middle of the view, once it is laid out.
    centre: Option<u32>,
    /// There may be more than one cursor.
    many: bool,
    /// Whole lines were copied with nothing selected (a mark of the text, never the text): they are pasted above the cursor's line.
    lines: Option<u64>,
    at: Position,
    /// The other places of the word at the cursor or of the selection, and the scroll bar's marks of them and of what is found.
    lights: Lights,
    lit: RangeDecorationCollection,
    lit_sel: Range<usize>,
    ruler: OverviewRulerDecorationCollection,
    rev: u64,
    doc: Rc<RefCell<Doc>>,
    mini: MiniState,
    mini_w: f32,
    _subs: [Subscription; 2],
}

impl EventEmitter<PaneEvent> for TextPane {}

impl Focusable for TextPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl TextPane {
    pub fn new(text: String, masked: bool, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            TextState::new(window, cx).line_number(true).folding(false).soft_wrap(false).searchable(false).auto_close(false).smart_indent(false).context_menu(false).language("plaintext")
        });
        let doc = Rc::new(RefCell::new(Doc::default()));
        let (mut lit, mut ruler) = (None, None);
        state.update(cx, |s, cx| {
            lit = Some(s.create_range_decorations_collection(vec![], cx));
            ruler = Some(s.create_overview_ruler_decorations_collection(vec![], cx));
            s.set_editor_style(editor_style(false, false));
            let shared = doc.clone();
            s.set_highlighter_factory(Rc::new(move |_| Some(Box::new(Dotenv { doc: shared.clone() }) as Box<dyn InputHighlighter>)), cx);
            s.set_accessibility(InputAccessibility::new(Some(Role::MultilineTextInput)).with_label(Some(t("env.text.a11y").into())));
            s.set_value(text, window, cx);
            s.set_readonly(!editable, cx);
        });
        let subs = [
            cx.subscribe(&state, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.rev += 1;
                    this.light(cx);
                    if this.find.is_some() {
                        this.paint_ruler(cx);
                    }
                    cx.emit(PaneEvent::Typed);
                }
            }),
            cx.observe(&state, |this: &mut Self, state, cx| {
                let at = state.read(cx).cursor_position();
                if at != this.at {
                    this.at = at;
                    cx.emit(PaneEvent::Moved);
                }
                this.light(cx);
                if this.find.is_some() {
                    cx.notify();
                }
            }),
        ];
        TextPane {
            state,
            masked,
            find: None,
            centre: None,
            many: false,
            lines: None,
            at: Position::default(),
            lights: Lights::default(),
            lit: lit.expect("made above"),
            lit_sel: 0..0,
            ruler: ruler.expect("made above"),
            rev: 0,
            doc,
            mini: MiniState::default(),
            mini_w: 0.0,
            _subs: subs,
        }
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

    /// What the scroll bar marks: the places of the word or selection, and what the find bar found.
    fn paint_ruler(&mut self, cx: &mut Context<Self>) {
        let mut marks = self.lights.ruler(&self.lit_sel);
        if self.find.is_some() {
            let s = self.state.read(cx);
            marks.extend(code::ruler_found(&s.search_session().matcher.matched_ranges(), s.text().len()));
        }
        self.ruler.set(marks, cx);
    }

    /// The minimap at the right of the text (Monaco's default: the characters 1 by 2 points, the slider shown under the mouse).
    fn minimap(&mut self, font: SharedString, size: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = window.text_system().resolve_font(&gpui::font(font));
        let char_w = f32::from(window.text_system().layout_width(id, px(size), '0'));
        let w = code::mini_width(self.state.read(cx), self.mini_w, char_w);
        if (w - self.mini_w).abs() > 0.5 {
            self.mini_w = w;
            self.state.update(cx, |s, _| s.set_editor_paddings(Edges { right: px(w), ..Default::default() }));
            cx.notify();
        }
        let (fg, key) = (c("code-fg"), self.rev ^ (u64::from(c("a1").h.to_bits()) << 20) ^ (u64::from(c("code-fg").l.to_bits()) << 40));
        let view = code::mini_view(self.state.read(cx), key).filter(|_| w > 0.0)?;
        let doc = self.doc.clone();
        let draw: code::Cells = Rc::new(move |row| {
            let Ok(doc) = doc.try_borrow() else { return vec![] };
            let line = doc.text.slice_line(row).to_string();
            let line = line.trim_end_matches(['\n', '\r']);
            let (colors, _) = line_colors(line);
            let mut runs: Vec<(Range<usize>, Hsla)> = vec![];
            for (i, token) in colors.iter().enumerate() {
                if token.is_empty() {
                    continue;
                }
                match runs.last_mut() {
                    Some((r, _)) if r.end == i && colors[i - 1] == *token => r.end = i + 1,
                    _ => runs.push((i..i + 1, c(token))),
                }
            }
            code::cells(line, &runs, fg, 4)
        });
        Some(div().absolute().top_0().bottom_0().right(px(14.0)).w(px(w)).child(code::minimap(&self.mini, view, draw, code::mini_jump(self.state.clone()))).into_any_element())
    }

    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).text().to_string()
    }

    /// The cursor's line and column, from 1.
    pub fn place(&self) -> (u32, u32) {
        (self.at.line + 1, self.at.character + 1)
    }

    pub fn set_editable(&mut self, on: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if s.presentation().is_readonly() == on {
                s.set_readonly(!on, cx);
            }
        });
    }

    /// The file has other words now: only the part that differs is put in, as one step to undo, with the cursor and the place on
    /// the screen left where they are.
    pub fn set_text(&mut self, new: &str, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.text(cx);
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
        let place = |at: usize| {
            let mut at = if at <= was.start { at } else if at >= was.end { at + new.len() - old.len() } else { was.start + (at - was.start).min(put.len()) };
            while !new.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        self.state.update(cx, |s, cx| {
            let (sel, top) = (s.selected_range(), s.scroll_y_f64());
            s.set_selected_range(was.clone(), cx);
            s.replace(put.to_owned(), window, cx);
            s.set_selected_range(place(sel.start)..place(sel.end), cx);
            s.set_scroll_y_f64(top, cx);
        });
        self.many = false;
        cx.notify();
    }

    /// To a line (from 1), in the middle of the view, with the keyboard.
    pub fn reveal(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let line = (line.saturating_sub(1)).min(self.state.read(cx).text().lines_len().saturating_sub(1)) as u32;
        self.state.update(cx, |s, cx| {
            s.set_cursor_position(Position::new(line, 0), window, cx);
            s.focus(window, cx);
        });
        self.centre = Some(line);
        cx.notify();
    }

    fn writing(&self, window: &Window, cx: &App) -> bool {
        self.state.read(cx).presentation().focus_handle().is_focused(window)
    }

    /// The keys, before the app's own. True: taken.
    pub fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let mac = cfg!(target_os = "macos");
        let command = if mac { m.platform && !m.control } else { m.control && !m.platform };
        let bare = !m.control && !m.platform && !m.alt;
        let writing = self.writing(window, cx);
        let alone = command && !m.alt && !m.shift;
        let lifted = m.alt && !m.control && !m.platform;
        match k.key.as_str() {
            "f" if alone => self.open_find(false, window, cx),
            "f" if mac && command && m.alt => self.open_find(true, window, cx),
            "h" if !mac && alone => self.open_find(true, window, cx),
            "g" if mac && command && !m.alt && self.find.is_some() => self.step(m.shift, cx),
            "f3" if bare && self.find.is_some() => self.step(m.shift, cx),
            "escape" if bare && !m.shift && self.find.is_some() => self.shut_find(window, cx),
            _ if !writing => return false,
            "escape" if bare => {
                self.many = false;
                return false;
            }
            "d" if alone => self.next_same(cx),
            "l" if alone => self.whole_line(cx),
            "/" if alone => self.lines(Lines::Comment, window, cx),
            "up" if lifted => self.lines(if m.shift { Lines::CopyUp } else { Lines::Up }, window, cx),
            "down" if lifted => self.lines(if m.shift { Lines::CopyDown } else { Lines::Down }, window, cx),
            "k" if command && m.shift && !m.alt => self.lines(Lines::Delete, window, cx),
            "enter" if command && !m.alt => self.lines(if m.shift { Lines::Above } else { Lines::Below }, window, cx),
            // The editor has the keyboard: what it has a key for goes to it, not to the app's menu.
            _ if command || m.alt || m.control => {
                let own = cx.all_bindings_for_input(std::slice::from_ref(k)).iter().rev().find(|b| b.action().name().starts_with("input::")).map(|b| b.action().boxed_clone());
                let Some(own) = own else { return false };
                self.many |= own.name().contains("AddCursor");
                window.dispatch_action(own, cx);
            }
            _ => return false,
        }
        true
    }

    fn lines(&mut self, op: Lines, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if s.presentation().is_readonly() {
                return;
            }
            if let Some((range, text, sel)) = line_op(s.text(), s.selected_range(), op) {
                s.set_selected_range(range, cx);
                s.replace(text, window, cx);
                s.set_selected_range(sel, cx);
            }
        });
    }

    fn whole_line(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let (sel, text) = (s.selected_range(), s.text());
            let last = text.offset_to_point(sel.end).row;
            let from = text.line_start_offset(text.offset_to_point(sel.start).row);
            let to = if last + 1 < text.lines_len() { text.line_start_offset(last + 1) } else { text.len() };
            s.set_selected_range(from..to, cx);
        });
    }

    /// The word at the cursor, then the next one like it, with a cursor each.
    fn next_same(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let sel = s.selected_range();
            let text = s.text().to_string();
            if sel.is_empty() {
                let word = |c: char| c.is_alphanumeric() || c == '_';
                let from = text[..sel.start].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(sel.start, |(i, _)| i);
                let to = text[sel.start..].find(|c| !word(c)).map_or(text.len(), |i| sel.start + i);
                if from < to {
                    s.set_selected_range(from..to, cx);
                }
                return;
            }
            let part = &text[sel.clone()];
            let next = text[sel.end..].find(part).map(|i| sel.end + i).or_else(|| text[..sel.start].find(part));
            if let Some(at) = next {
                s.add_selection(at..at + part.len(), cx);
                self.many = true;
            }
        });
    }

    // ---------- the clipboard ----------

    /// Copy and cut. True: done here; else the field does it itself.
    fn clip(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.masked {
            return true;
        }
        let state = self.state.read(cx);
        let sel = state.selected_range();
        if self.many && state.is_copyable() {
            // Only the field knows where all its cursors are: its own copy is marked right after it.
            self.lines = None;
            cx.defer_in(window, |_, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    clipboard::copy(&text, cx);
                    cx.emit(PaneEvent::Copied);
                }
            });
            return false;
        }
        let text = state.text();
        let (out, gone) = if sel.is_empty() {
            let row = text.offset_to_point(sel.start).row;
            (format!("{}\n", text.slice(text.line_start_offset(row)..text.line_end_offset(row))), whole_lines(text, row, row))
        } else {
            (text.slice(sel.clone()).to_string(), sel.clone())
        };
        let editable = !state.presentation().is_readonly();
        self.lines = sel.is_empty().then(|| mark(&out));
        clipboard::copy(&out, cx);
        cx.emit(PaneEvent::Copied);
        if cut && editable {
            self.state.update(cx, |s, cx| {
                s.set_selected_range(gone, cx);
                s.replace("", window, cx);
            });
        }
        true
    }

    /// Whole lines go above the cursor's line, and a paste brings the editor's own line ends. True: done here.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.many || self.state.read(cx).presentation().is_readonly() {
            return false;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return false };
        let plain = text.replace("\r\n", "\n").replace('\r', "\n");
        let above = self.lines == Some(mark(&plain)) && self.state.read(cx).selected_range().is_empty();
        if !above && plain == text {
            return false;
        }
        self.state.update(cx, |s, cx| {
            let at = s.selected_range();
            if above {
                let from = s.text().line_start_offset(s.text().offset_to_point(at.start).row);
                s.set_selected_range(from..from, cx);
            }
            let len = plain.len();
            s.replace(plain, window, cx);
            if above {
                s.set_selected_range(at.start + len..at.start + len, cx);
            }
        });
        true
    }

    // ---------- find ----------

    fn open_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picked = Some(self.state.read(cx).selected_text().to_string()).filter(|s| !s.is_empty() && !s.contains('\n') && s.len() < 200);
        if self.find.is_none() {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.find.placeholder")));
            let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("editor.find.replace")));
            let subs = [
                cx.subscribe(&query, |this: &mut Self, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => this.search(cx),
                    InputEvent::PressEnter { shift, .. } => this.step(*shift, cx),
                    _ => {}
                }),
                cx.subscribe_in(&with, window, |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.replace(false, window, cx);
                    }
                }),
            ];
            self.find = Some(Find { query, with, replacing: false, case: false, _subs: subs });
        }
        let Some(f) = &mut self.find else { return };
        f.replacing |= replacing && !self.masked;
        let query = f.query.clone();
        query.update(cx, |q, cx| {
            if let Some(p) = picked {
                q.set_value(p, window, cx);
            }
            q.focus(window, cx);
            q.select_all(window, cx);
        });
        self.search(cx);
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { return };
        let (query, any_case) = (f.query.read(cx).value().to_string(), !f.case);
        self.state.update(cx, |s, cx| s.set_search_query(query, any_case, cx));
        self.paint_ruler(cx);
        cx.notify();
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| if back { s.previous_search_match(cx) } else { s.next_search_match(cx) });
        cx.notify();
    }

    fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { return };
        let with = f.with.read(cx).value().to_string();
        self.state.update(cx, |s, cx| {
            if s.presentation().is_readonly() {
                return;
            }
            if all {
                s.replace_all_search_matches(&with, window, cx);
            } else {
                s.replace_current_search_match(&with, window, cx);
            }
        });
        cx.notify();
    }

    fn shut_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.state.update(cx, |s, cx| {
            s.close_search(cx);
            s.focus(window, cx);
        });
        self.paint_ruler(cx);
        cx.notify();
    }

    fn find_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.find.as_ref()?;
        let session = self.state.read(cx).search_session();
        let none = session.matcher.is_empty();
        let empty = f.query.read(cx).value().is_empty();
        let label = if empty { String::new() } else if none { t("chat.find.noMatch") } else { session.matcher.label() };
        let field = |input: &Entity<InputState>, bad: bool| {
            div().flex().flex_1().min_w_0().items_center().h(u(26.0)).px(u(7.0)).rounded(u(4.0)).border_1().border_color(if bad { ca("red", 0.7) } else { hair() }).bg(ca("deep", 0.45)).child(Input::new(input))
        };
        let row = || div().flex().items_center().gap(u(4.0));
        let first = row()
            .child(field(&f.query, none && !empty))
            .child(div().flex_none().min_w(u(54.0)).px(u(4.0)).text_color(if none && !empty { c("red-soft") } else { c("txt3") }).child(label))
            .child(
                icon_button("env-find-case", icons::CASE, t("editor.find.case")).when(f.case, |d| d.bg(ca("accent", 0.2))).aria_toggled(kit::toggled(f.case)).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.case = !f.case;
                    }
                    this.search(cx);
                })),
            )
            .child(icon_button("env-find-prev", icons::CHEVRON_UP, t("chat.find.prev")).on_click(cx.listener(|this, _, _, cx| this.step(true, cx))))
            .child(icon_button("env-find-next", icons::CHEVRON_DOWN, t("chat.find.next")).on_click(cx.listener(|this, _, _, cx| this.step(false, cx))))
            .child(icon_button("env-find-shut", icons::CROSS, t("chat.find.close")).on_click(cx.listener(|this, _, window, cx| this.shut_find(window, cx))));
        let second = f.replacing.then(|| {
            row()
                .child(field(&f.with, false))
                .child(kit::btn("env-find-one", t("editor.find.replace"), kit::Kind::Second, kit::Size::Xs).click(cx.listener(|this, _, window, cx| this.replace(false, window, cx))))
                .child(kit::btn("env-find-all", t("editor.find.replaceAll"), kit::Kind::Second, kit::Size::Xs).click(cx.listener(|this, _, window, cx| this.replace(true, window, cx))))
        });
        let more = (!self.masked).then(|| {
            icon_button("env-find-more", if f.replacing { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, t("editor.find.replace")).on_click(cx.listener(|this, _, _, cx| {
                if let Some(f) = &mut this.find {
                    f.replacing = !f.replacing;
                }
                cx.notify();
            }))
        });
        Some(
            div()
                .absolute()
                .top_0()
                .right(u(26.0))
                .w(u(430.0))
                .max_w(relative(0.9))
                .flex()
                .items_start()
                .gap(u(2.0))
                .p(u(4.0))
                .rounded_b(u(6.0))
                .border_1()
                .border_color(ca("accent", 0.27))
                .bg(c("code-bg"))
                .shadow_md()
                .font_family(sans())
                .text_size(u(12.0))
                .line_height(relative(1.3))
                .text_color(c("txt"))
                .occlude()
                .children(more)
                .child(div().flex().flex_col().flex_1().min_w_0().gap(u(4.0)).child(first).children(second)),
        )
    }

    /// The line asked for, once the text has been laid out.
    fn centre(&mut self, line_h: f64, cx: &mut Context<Self>) {
        let Some(line) = self.centre else { return };
        let view = f64::from(f32::from(self.state.read(cx).input_bounds().size.height));
        if view <= 0.0 {
            return cx.notify();
        }
        self.centre = None;
        self.state.update(cx, |s, cx| {
            let row = s.display_map().buffer_line_to_display_row(line as usize) as f64;
            s.set_scroll_y_f64(-(row * line_h - (view - line_h) / 2.0).max(0.0), cx);
        });
    }
}

impl Render for TextPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = orbiterm_term::settings::get().font_size;
        // Monaco's own line height for a font size.
        let line_h = (size * if cfg!(target_os = "macos") { 1.5 } else { 1.35 }).round();
        let (finding, focused) = (self.find.is_some(), self.writing(window, cx));
        self.state.update(cx, |s, _| s.set_editor_style(editor_style(finding, focused)));
        self.centre(line_h as f64, cx);
        let mini = self.minimap(orbiterm_term::settings::terminal_font().into(), size, window, cx);
        div()
            .id("env-text")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(orbiterm_term::settings::terminal_font())
            .text_size(px(size))
            .line_height(px(line_h))
            .text_color(c("a8"))
            .child(
                div()
                    .size_full()
                    .pt(r(0.25))
                    .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| this.many = ev.modifiers.alt || (this.many && ev.modifiers.shift)))
                    .capture_action(cx.listener(|this, _: &Copy, window, cx| {
                        if this.clip(false, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Cut, window, cx| {
                        if this.clip(true, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Paste, window, cx| {
                        if this.paste(window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(TextView::new(&self.state)),
            )
            .children(mini)
            .children(self.find_bar(cx).map(deferred))
    }
}

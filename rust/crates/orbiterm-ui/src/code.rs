//! What the code editors share (file-editor.js, env-editor.js: Monaco's defaults): the other places of the word at the cursor or of
//! the selected text, the minimap at the right, the command palette, and the list of words under the cursor.
//! The editors keep their own text and keys; this has no state of the document, only what is cheap to keep.

use super::{c, ca, hair};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    EditorState, Input, InputEvent, InputState, OverviewRulerDecoration, OverviewRulerLane, RangeDecoration, RangeDecorationStyle, RopeExt,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

// ---------- words ----------

/// A letter, a digit or an underscore: what a word of the code is made of (Monaco's separators are the rest).
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word the cursor is in or touches.
pub fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    if !text.is_char_boundary(at) {
        return None;
    }
    let start = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].find(|c: char| !is_word(c)).map_or(text.len(), |i| at + i);
    (start < end).then_some(start..end)
}

/// Where `needle` is in `text`; `whole`: only as a word of its own.
pub fn find_all(text: &str, needle: &str, whole: bool, limit: usize) -> Vec<Range<usize>> {
    let mut out = vec![];
    if needle.is_empty() {
        return out;
    }
    for (i, _) in text.match_indices(needle) {
        let end = i + needle.len();
        if whole && (text[..i].chars().next_back().is_some_and(is_word) || text[end..].chars().next().is_some_and(is_word)) {
            continue;
        }
        out.push(i..end);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// More places than this aren't looked for, and a text longer than `BIG` bytes isn't looked through at all.
const LIMIT: usize = 20_000;
const BIG: usize = 4_000_000;
/// How many of the marks are drawn in the text: those nearest the cursor.
const NEAR: usize = 1_500;

/// The other places of the word at the cursor (`occurrencesHighlight`), or of the selected text (`selectionHighlight`): the
/// text of one word is looked for once, and again only when it is another word or the text was changed.
#[derive(Default)]
pub struct Lights {
    needle: String,
    whole: bool,
    selection: bool,
    rev: u64,
    found: Vec<Range<usize>>,
    /// How long the text is.
    len: usize,
}

impl Lights {
    /// Whether the marks are other when only the cursor moved: the selection has none, and of a great many only the near ones are
    /// drawn.
    pub fn follow(&self) -> bool {
        self.selection || self.found.len() > NEAR
    }

    /// What to look for: the word at the cursor, or the selected text (one line, 200 characters at most, not only blanks); whether
    /// only whole words count; whether it is the selection.
    fn target(s: &EditorState) -> Option<(String, bool, bool)> {
        let (text, sel) = (s.text(), s.selected_range());
        let row = text.offset_to_point(sel.start).row;
        let from = text.line_start_offset(row);
        // A line of a minified file isn't copied at every move of the cursor.
        if text.line_end_offset(row) - from > 5000 {
            return None;
        }
        if sel.is_empty() {
            let line = text.slice(from..text.line_end_offset(row)).to_string();
            return word_at(&line, sel.start - from).map(|r| (line[r].to_string(), true, false));
        }
        if sel.len() > 200 || text.offset_to_point(sel.end).row != row {
            return None;
        }
        let line = text.slice(from..text.line_end_offset(row)).to_string();
        let (a, b) = (sel.start - from, sel.end - from);
        let picked = line.get(a..b)?;
        if picked.trim().is_empty() {
            return None;
        }
        // Whole words only when the selection is exactly a word.
        let whole = word_at(&line, a) == Some(a..b);
        Some((picked.to_string(), whole, true))
    }

    /// Looks again for what the cursor or the selection is on. `rev`: changes with each edit of the text. True: the places are other.
    pub fn update(&mut self, s: &EditorState, rev: u64) -> bool {
        let Some((needle, whole, selection)) = Self::target(s) else {
            let had = !self.found.is_empty() || !self.needle.is_empty();
            *self = Lights::default();
            return had;
        };
        if self.needle == needle && self.whole == whole && self.rev == rev {
            let was = self.selection;
            self.selection = selection;
            return was != selection;
        }
        let text = s.text();
        self.found = if text.len() > BIG { vec![] } else { find_all(&text.to_string(), &needle, whole, LIMIT) };
        (self.needle, self.whole, self.selection, self.rev, self.len) = (needle, whole, selection, rev, text.len());
        true
    }

    /// The places that are drawn: not the selection itself; the word at the cursor only when it is somewhere else too.
    fn shown(&self, sel: &Range<usize>) -> Vec<&Range<usize>> {
        let others: Vec<&Range<usize>> = self.found.iter().filter(|r| !(self.selection && *r == sel)).collect();
        if !self.selection && self.found.len() < 2 { vec![] } else { others }
    }

    /// The backgrounds in the text (`editor.wordHighlightBackground`, `editor.selectionHighlightBackground`).
    pub fn marks(&self, sel: &Range<usize>) -> Vec<RangeDecoration> {
        let shown = self.shown(sel);
        let color = if self.selection { ca("selection", 0.133) } else { c("code-fg").opacity(0.078) };
        let at = shown.partition_point(|r| r.start < sel.start);
        let (from, to) = (at.saturating_sub(NEAR / 2), (at + NEAR / 2).min(shown.len()));
        shown[from..to].iter().map(|r| RangeDecoration::new((*r).clone()).with_style(RangeDecorationStyle::Fill).with_color(color)).collect()
    }

    /// The marks at the scroll bar (`editorOverviewRuler.wordHighlightForeground`): all of them.
    pub fn ruler(&self, sel: &Range<usize>) -> Vec<OverviewRulerDecoration> {
        let color: Hsla = rgba(0xa0a0a0cc).into();
        joined(self.shown(sel).into_iter(), self.len).into_iter().map(|r| OverviewRulerDecoration::new(r).with_lane(OverviewRulerLane::Center).with_color(color)).collect()
    }
}

/// Places so near each other that the scroll bar shows them as one are one: a letter is in a big file 150,000 times.
fn joined<'a>(found: impl Iterator<Item = &'a Range<usize>>, len: usize) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for r in found {
        match out.last_mut() {
            Some(last) if r.start <= last.end + len / 2000 => last.end = last.end.max(r.end),
            _ => out.push(r.clone()),
        }
    }
    out
}

/// The scroll bar's marks of what the find bar found (`editorOverviewRuler.findMatchForeground`), and of the problems. `len`: the
/// text's.
pub fn ruler_found(found: &[Range<usize>], len: usize) -> Vec<OverviewRulerDecoration> {
    let color: Hsla = rgba(0xd186167e).into();
    joined(found.iter(), len).into_iter().map(|r| OverviewRulerDecoration::new(r).with_lane(OverviewRulerLane::Center).with_color(color)).collect()
}

pub fn ruler_problem(range: Range<usize>, error: bool) -> OverviewRulerDecoration {
    let color: Hsla = if error { rgba(0xff1212b3) } else { rgba(0xcca700ff) }.into();
    OverviewRulerDecoration::new(range).with_lane(OverviewRulerLane::Right).with_color(color)
}

// ---------- the minimap ----------

/// A line is this tall in the minimap and a character this wide (Monaco's `scale` 1), in points.
const ROW: f32 = 2.0;
const COL: f32 = 1.0;
/// The columns drawn (`minimap.maxColumn`).
pub const MAX_COLUMNS: usize = 120;
/// Lines kept drawn above and below the screen, so that a little scrolling draws nothing again.
const MARGIN: usize = 150;

/// How wide the minimap is for an editor `width` wide whose characters are `char_w` wide (Monaco's `proportional`: one share
/// of the width in the ratio of a minimap column to a column of the text).
pub fn minimap_width(width: f32, char_w: f32) -> f32 {
    (width * COL / (char_w + COL)).floor().min(MAX_COLUMNS as f32 * COL)
}

struct Quad {
    x: f32,
    y: f32,
    w: f32,
    color: Hsla,
}

#[derive(Default)]
struct Cache {
    key: u64,
    width: u32,
    rows: Range<usize>,
    quads: Vec<Quad>,
}

#[derive(Default)]
struct Inner {
    hover: Cell<bool>,
    /// Where on the slider it is held while it is dragged.
    grab: Cell<Option<f32>>,
    cache: RefCell<Cache>,
}

/// What the minimap remembers between two frames: whether the mouse is over it, the slider being dragged, the lines it has drawn.
#[derive(Clone, Default)]
pub struct MiniState(Rc<Inner>);

/// Where the editor is, in lines of the text.
#[derive(Clone, Copy)]
pub struct MiniView {
    pub lines: usize,
    /// The first line in view (with its fraction) and how many lines are in view.
    pub first: f64,
    pub seen: f64,
    /// Changes with the text and the colours: the cache is dropped.
    pub key: u64,
}

pub type Cells = Rc<dyn Fn(usize) -> Vec<(Range<usize>, Hsla)>>;
pub type Jump = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// A line's cells for the minimap: its runs of characters that aren't blank, as columns, each in the colour of its token (`colors`
/// from the first byte on, in order) or `plain`; a tab is `tab` columns. At most `MAX_COLUMNS`.
pub fn cells(line: &str, colors: &[(Range<usize>, Hsla)], plain: Hsla, tab: usize) -> Vec<(Range<usize>, Hsla)> {
    let (mut out, mut col, mut k): (Vec<(Range<usize>, Hsla)>, usize, usize) = (vec![], 0, 0);
    for (i, ch) in line.char_indices() {
        if col >= MAX_COLUMNS {
            break;
        }
        if ch == '\t' {
            col += tab;
            continue;
        }
        let width = if ch.is_ascii() { 1 } else { 1 + usize::from(ch > '\u{2e7f}') };
        if ch.is_whitespace() {
            col += 1;
            continue;
        }
        while colors.get(k).is_some_and(|(r, _)| r.end <= i) {
            k += 1;
        }
        let color = colors.get(k).filter(|(r, _)| r.start <= i).map_or(plain, |(_, color)| *color);
        match out.last_mut() {
            Some((r, last)) if r.end == col && *last == color => r.end = col + width,
            _ => out.push((col..col + width, color)),
        }
        col += width;
    }
    out
}

/// The text drawn small at the editor's right edge (Monaco's minimap): each line's runs of characters as thin blocks in their
/// colours, a slider over what is in view that shows while the mouse is over it, a click or a drag that scrolls. Only the lines
/// that can be seen are drawn, and they are kept until the text or the width changes. A click on it isn't one on the text under
/// it; the wheel is the text's.
pub fn minimap(state: &MiniState, v: MiniView, draw: Cells, jump: Jump) -> impl IntoElement {
    let st = state.clone();
    canvas(
        |b, window, _| window.insert_hitbox(b, HitboxBehavior::BlockMouseExceptScroll),
        move |b, hit, window, _| {
            let (h, w) = (f32::from(b.size.height), f32::from(b.size.width));
            if h < 8.0 || w < 4.0 || v.lines == 0 {
                return;
            }
            let lines = v.lines;
            let content = lines as f32 * ROW;
            let span = (lines as f64 - v.seen).max(0.0);
            // Longer than the minimap is tall: it moves along as far as the text has gone.
            let m = if content > h && span > 0.0 { (v.first / span).clamp(0.0, 1.0) as f32 * (content - h) } else { 0.0 };
            let (from, to) = ((m / ROW) as usize, (((m + h) / ROW).ceil() as usize + 1).min(lines));
            {
                let mut cache = st.0.cache.borrow_mut();
                let cols = (w / COL) as usize;
                if cache.key != v.key || cache.width != w as u32 || from < cache.rows.start || to > cache.rows.end || cache.rows.is_empty() {
                    let (a, z) = (from.saturating_sub(MARGIN), (to + MARGIN).min(lines));
                    cache.quads.clear();
                    for row in a..z {
                        for (r, color) in draw(row) {
                            let (x0, x1) = (r.start.min(cols), r.end.min(cols));
                            if x1 > x0 {
                                cache.quads.push(Quad { x: x0 as f32 * COL, y: row as f32 * ROW, w: (x1 - x0) as f32 * COL, color: color.opacity(0.8) });
                            }
                        }
                    }
                    (cache.key, cache.width, cache.rows) = (v.key, w as u32, a..z);
                }
                let lo = cache.quads.partition_point(|q| q.y < m - ROW);
                for q in &cache.quads[lo..] {
                    if q.y > m + h {
                        break;
                    }
                    window.paint_quad(fill(Bounds::new(b.origin + point(px(q.x), px(q.y - m + 0.3)), size(px(q.w), px(1.4))), q.color));
                }
            }
            let slider_h = (v.seen as f32 * ROW).clamp(6.0, h);
            let slider_top = v.first as f32 * ROW - m;
            let held = st.0.grab.get().is_some();
            if st.0.hover.get() || held {
                let alpha = if held { 0.2 } else { 0.08 };
                window.paint_quad(fill(Bounds::new(b.origin + point(px(0.0), px(slider_top)), size(b.size.width, px(slider_h))), c("code-fg").opacity(alpha)));
            }
            // Where the slider's top has to be for the first line to be at `at` (the inverse of the above).
            let first_at = move |top: f32| -> f64 {
                let k = if content > h { (h - v.seen as f32 * ROW) / (lines as f64 - v.seen).max(1.0) as f32 } else { ROW };
                ((top / k.max(0.01)) as f64).clamp(0.0, span)
            };
            let (down, hit_down) = (st.clone(), hit.clone());
            let go = jump.clone();
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && hit_down.is_hovered(window) {
                    let y = f32::from(ev.position.y - b.origin.y);
                    let grab = if (slider_top..slider_top + slider_h).contains(&y) { y - slider_top } else { slider_h / 2.0 };
                    down.0.grab.set(Some(grab));
                    go(first_at(y - grab), window, cx);
                    window.refresh();
                }
            });
            let (moved, hit_move, go) = (st.clone(), hit, jump);
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                if let Some(grab) = moved.0.grab.get() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        go(first_at(f32::from(ev.position.y - b.origin.y) - grab), window, cx);
                    } else {
                        moved.0.grab.set(None);
                        window.refresh();
                    }
                    return;
                }
                let over = hit_move.is_hovered(window);
                if moved.0.hover.replace(over) != over {
                    window.refresh();
                }
            });
            let up = st.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && up.0.grab.take().is_some() {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// How wide the minimap is for this editor: none when it would be narrower than 30 points. The scroll bar at the right is 14 wide.
/// `now`: the width it has, which the editor leaves free at its right.
pub fn mini_width(s: &EditorState, now: f32, char_w: f32) -> f32 {
    let w = minimap_width(f32::from(s.input_bounds().size.width) + now - 14.0, char_w);
    if w < 30.0 { 0.0 } else { w }
}

/// Where the editor is, in lines of its text. `key`: changes when what the minimap draws changes.
pub fn mini_view(s: &EditorState, key: u64) -> Option<MiniView> {
    let (h, view) = (f64::from(f32::from(s.line_height()?)), f64::from(f32::from(s.input_bounds().size.height)));
    let map = s.display_map();
    let rows = map.display_row_count();
    if rows == 0 {
        return None;
    }
    let top = (-s.scroll_y_f64()).max(0.0) / h;
    let (r0, r1) = ((top.floor() as usize).min(rows - 1), (((-s.scroll_y_f64()).max(0.0) + view) / h).ceil() as usize);
    let (l0, l1) = (map.display_row_to_buffer_line(r0), map.display_row_to_buffer_line(r1.min(rows - 1)));
    Some(MiniView { lines: s.text().lines_len(), first: l0 as f64 + top.fract(), seen: (l1 - l0 + 1) as f64, key })
}

/// What a click or a drag on the minimap does: puts the line at the top of the editor.
pub fn mini_jump(state: Entity<EditorState>) -> Jump {
    Rc::new(move |line, _, cx| {
        state.update(cx, |s, cx| {
            let Some(h) = s.line_height().map(|h| f64::from(f32::from(h))) else { return };
            let row = s.display_map().buffer_line_to_display_row(line.floor() as usize) as f64;
            s.set_scroll_y_f64(-(row * h + line.fract() * h), cx);
        });
    })
}

// ---------- fuzzy matching ----------

/// Whether `query` is in `text` as letters in order (any case), and how well: higher is better; with the places of the letters.
pub fn fuzzy(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let mut places = vec![];
    let want: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    let mut at = 0;
    let (mut score, mut last) = (0, None::<usize>);
    let mut prev = ' ';
    for (i, ch) in text.char_indices() {
        let Some(&w) = want.get(at) else { break };
        // A capital can lower to more than a letter ("İ" is "i" and a dot above): what was typed may have both.
        let lower: Vec<char> = ch.to_lowercase().collect();
        if lower.first() == Some(&w) {
            at += 1;
            for extra in &lower[1..] {
                if want.get(at) == Some(extra) {
                    at += 1;
                }
            }
            // At the start of a word, or right after the letter before it, counts more than far apart.
            score += if !prev.is_alphanumeric() { 8 } else if last.is_some_and(|l| l + prev.len_utf8() == i) { 5 } else { 1 };
            if places.is_empty() {
                score -= i.min(20) as i32;
            }
            places.push(i);
            last = Some(i);
        }
        prev = ch;
    }
    (at >= want.len()).then_some((score, places))
}

// ---------- the command palette ----------

/// One command of the palette: what it is called, and the keys that do it.
pub struct Command {
    pub id: &'static str,
    pub label: String,
    /// One box each: "⇧", "⌘", "P".
    pub keys: Vec<String>,
}

pub enum PaletteEvent {
    Run(&'static str),
    Shut,
}

const PALETTE_ROWS: usize = 10;
const ROW_H: f32 = 22.0;

/// The command palette of VS Code (⇧⌘P, F1): a field and the commands that fit what is typed, the keys at the right of each.
pub struct Palette {
    input: Entity<InputState>,
    all: Vec<Command>,
    /// The commands that fit, best first, and the one in front.
    shown: Vec<(usize, Vec<usize>)>,
    at: usize,
    top: usize,
    /// What the wheel has turned of a row.
    turned: f32,
    _sub: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Palette {
    pub fn new(all: Vec<Command>, placeholder: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => this.filter(cx),
            InputEvent::PressEnter { .. } => this.run(cx),
            InputEvent::Blur => cx.emit(PaletteEvent::Shut),
            _ => {}
        });
        let shown = (0..all.len()).map(|i| (i, vec![])).collect();
        Palette { input, all, shown, at: 0, top: 0, turned: 0.0, _sub: sub }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let mut hits: Vec<(i32, usize, Vec<usize>)> = self.all.iter().enumerate().filter_map(|(i, c)| fuzzy(&query, &c.label).map(|(s, p)| (s, i, p))).collect();
        // The best first; those that fit as well stay in the order the commands are in.
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        self.shown = hits.into_iter().map(|(_, i, p)| (i, p)).collect();
        (self.at, self.top) = (0, 0);
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        if let Some((i, _)) = self.shown.get(self.at) {
            cx.emit(PaletteEvent::Run(self.all[*i].id));
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.shown.len() as isize;
        if n == 0 {
            return;
        }
        self.at = (self.at as isize + by).rem_euclid(n) as usize;
        if self.at < self.top {
            self.top = self.at;
        } else if self.at >= self.top + PALETTE_ROWS {
            self.top = self.at + 1 - PALETTE_ROWS;
        }
        cx.notify();
    }

    /// The keys the palette takes: up and down, Esc. True: taken.
    pub fn key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if m.control || m.platform || m.alt {
            return false;
        }
        match k.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "pagedown" => self.step(PALETTE_ROWS as isize, cx),
            "pageup" => self.step(-(PALETTE_ROWS as isize), cx),
            "escape" => cx.emit(PaletteEvent::Shut),
            _ => return false,
        }
        true
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let u = |px_size: f32| rems(px_size / super::TEXT);
        let rows = self.shown.iter().enumerate().skip(self.top).take(PALETTE_ROWS).map(|(row, (i, places))| {
            let command = &self.all[*i];
            let on = row == self.at;
            let hit = HighlightStyle { color: Some(c("accent-soft")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
            let marks = places.iter().map(|p| (*p..*p + command.label[*p..].chars().next().map_or(1, char::len_utf8), hit)).collect::<Vec<_>>();
            div()
                .id(("palette-row", row))
                .flex()
                .items_center()
                .gap(u(8.0))
                .h(px(ROW_H))
                .px(u(8.0))
                .cursor_pointer()
                .when(on, |d| d.bg(ca("accent", 0.2)))
                .hover(|s| s.bg(ca("accent", 0.12)))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(StyledText::new(command.label.clone()).with_highlights(marks)))
                .children(command.keys.iter().map(|k| div().flex_none().px(u(4.0)).rounded(u(3.0)).border_1().border_color(hair()).text_size(u(11.0)).text_color(c("dim")).child(k.clone())))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.at = row;
                    this.run(cx);
                }))
        });
        let none = self.shown.is_empty().then(|| div().h(px(ROW_H)).px(u(8.0)).flex().items_center().text_color(c("dim")).child(orbiterm_base::t("editor.palette.none")));
        div()
            .id("palette")
            .absolute()
            .top_0()
            .left(relative(0.5))
            .ml(u(-250.0))
            .w(u(500.0))
            .max_w(relative(0.95))
            .flex()
            .flex_col()
            .gap(u(4.0))
            .p(u(4.0))
            .rounded_b(u(6.0))
            .border_1()
            .border_color(ca("accent", 0.27))
            .bg(c("code-bg"))
            .shadow_md()
            .text_size(u(12.0))
            .text_color(c("txt"))
            .occlude()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                this.turned += f32::from(ev.delta.pixel_delta(px(ROW_H)).y) / ROW_H;
                let by = this.turned.trunc();
                this.turned -= by;
                let rows = this.shown.len().saturating_sub(PALETTE_ROWS);
                this.top = (this.top as isize - by as isize).clamp(0, rows as isize) as usize;
                cx.notify();
            }))
            .child(div().flex().items_center().h(u(26.0)).px(u(7.0)).rounded(u(4.0)).border_1().border_color(c("accent")).bg(ca("bg", 0.65)).child(Input::new(&self.input)))
            .child(div().flex().flex_col().children(rows).children(none))
    }
}

// ---------- the words under the cursor ----------

pub const SUGGEST_ROWS: usize = 12;

/// The words of the text, once each, and how far from `near` the nearest one is; not the one being typed (`own`), and none under
/// three letters or only digits.
pub fn gather(text: &str, near: usize, own: &Range<usize>) -> Vec<(String, usize)> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    // A very long text is looked through around the cursor only.
    let (from, to) = if text.len() > 2_000_000 {
        let a = near.saturating_sub(500_000);
        let b = (near + 500_000).min(text.len());
        (text.ceil_char_boundary(a), text.floor_char_boundary(b))
    } else {
        (0, text.len())
    };
    let base = text.as_ptr() as usize;
    for part in text[from..to].split(|c: char| !is_word(c)) {
        let at = part.as_ptr() as usize - base;
        let typing = at <= own.start && own.start <= at + part.len();
        if part.chars().count() < 3 || part.chars().all(|c| c.is_ascii_digit()) || typing {
            continue;
        }
        let d = at.abs_diff(near);
        seen.entry(part).and_modify(|x| *x = (*x).min(d)).or_insert(d);
    }
    seen.into_iter().map(|(w, d)| (w.to_string(), d)).collect()
}

/// The words that fit what was typed, the best first: the word itself when the text has it, then those that start with it as
/// typed, then in any case, then the letters in order; the nearer first.
pub fn pick(all: &[(String, usize)], typed: &str) -> Vec<String> {
    let low = typed.to_lowercase();
    let mut hits: Vec<(u8, usize, &str)> = all
        .iter()
        .filter_map(|(w, d)| {
            let rank = if w == typed {
                0
            } else if typed.is_empty() || w.starts_with(typed) {
                1
            } else if w.to_lowercase().starts_with(&low) {
                2
            } else if w.chars().next().map(|c| c.to_lowercase().next()) == typed.chars().next().map(|c| c.to_lowercase().next()) && fuzzy(typed, w).is_some() {
                3
            } else {
                return None;
            };
            Some((rank, *d, w.as_str()))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    hits.into_iter().take(80).map(|h| h.2.to_string()).collect()
}

/// How many rows the list shows, and the first of them for the one in front.
pub fn suggest_top(top: usize, at: usize) -> usize {
    if at < top { at } else if at >= top + SUGGEST_ROWS { at + 1 - SUGGEST_ROWS } else { top }
}

/// What a click on a word of the list does.
pub type Take = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The list of words under the cursor (Monaco's suggest widget): `at` the one in front; the letters typed are in bold.
pub fn suggest_box(words: &[String], at: usize, top: usize, typed: &str, font: SharedString, size: f32, take: Take) -> Div {
    let hit = HighlightStyle { color: Some(c("accent-soft")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
    let rows = words.iter().enumerate().skip(top).take(SUGGEST_ROWS).map(|(i, w)| {
        let places = fuzzy(typed, w).map_or(vec![], |f| f.1);
        let marks = places.into_iter().map(|p| (p..p + w[p..].chars().next().map_or(1, char::len_utf8), hit)).collect::<Vec<_>>();
        let take = take.clone();
        div()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| take(i, window, cx))
            .flex()
            .items_center()
            .h(px(ROW_H))
            .px(px(8.0))
            .whitespace_nowrap()
            .when(i == at, |d| d.bg(ca("accent", 0.2)))
            .child(StyledText::new(w.clone()).with_highlights(marks))
    });
    div()
        .flex()
        .flex_col()
        .min_w(px(140.0))
        .max_w(px(420.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(ca("accent", 0.27))
        .bg(c("code-bg"))
        .shadow_md()
        .font_family(font)
        .text_size(px(size))
        .line_height(px(ROW_H))
        .text_color(c("code-fg"))
        .occlude()
        .children(rows)
}

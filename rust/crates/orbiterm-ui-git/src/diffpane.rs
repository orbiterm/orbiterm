//! A file's diff, as git-editor.js draws it: the two sides next to each other or inline, the changed words marked, the
//! unchanged parts folded, the lines wrapped under their own indent, the rulers at the right. Only the rows on the screen
//! are built.

use crate::highlight::{self, Kind, Run};
use crate::look::{self, u};
use crate::parts::Heights;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::diff::{self, DiffToggles, Mark, Row, Text, ViewMode};
use orbiterm_ui::{c, ca, hair, mono};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// What to show a diff of.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub root: String,
    pub path: String,
    pub staged: bool,
    /// The commit whose change it is; empty for a change in the work tree.
    pub commit: String,
    pub parent: Option<String>,
    pub status: String,
}

impl Spec {
    /// The tab's title, as the git extension names it.
    pub fn title(&self) -> String {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path).to_string();
        if !self.commit.is_empty() {
            let h = &self.commit[..self.commit.len().min(7)];
            let p = self.parent.as_deref().map_or("", |p| &p[..p.len().min(7)]);
            return match self.status.as_str() {
                "A" => format!("{name} ({h})"),
                "D" => format!("{name} ({p})"),
                _ => format!("{name} ({p}) \u{2194} {name} ({h})"),
            };
        }
        if self.staged {
            return format!("{name} ({})", t(if self.status == "D" { "git.tab.deleted" } else { "git.tab.index" }));
        }
        let key = match self.status.as_str() {
            "U" => "git.tab.untracked",
            "D" => "git.tab.deleted",
            _ => "git.tab.workingTree",
        };
        format!("{name} ({})", t(key))
    }
}

/// A block of changed rows, for the ruler.
#[derive(Clone, Copy)]
struct Block {
    side: char,
    from: usize,
    to: usize,
}

struct Ready {
    model: Box<diff::DiffView>,
    text: Arc<str>,
    runs_a: Vec<Vec<Run>>,
    runs_b: Vec<Vec<Run>>,
    /// What the list shows: a row of the model and which part of it (0 all, 1 removed half, 2 inserted half).
    flat: Vec<(u32, u8)>,
    marks: Arc<[Block]>,
}

impl Ready {
    fn line(&self, side: char, n: u32) -> &str {
        if side == 'a' { &self.model.side_a } else { &self.model.side_b }.get(n as usize).map_or("", |t| t.as_ref())
    }
}

enum State {
    Loading,
    /// Nothing to compare, and why.
    Note { abs: String, note: String },
    Ready(Box<Ready>),
}

/// The line last clicked.
#[derive(Clone, Copy)]
struct Cursor {
    line: u32,
    side: char,
    col: u32,
    /// Where its row starts, in pixels from the first row's top.
    top: f32,
}

/// What the status bar says of the diff.
#[derive(Clone, Default)]
pub struct Facts {
    pub abs: String,
    pub indent: String,
    pub eol: String,
    pub language: String,
    pub line: u32,
    pub col: u32,
    pub blame: Option<diff::Blame>,
    pub ready: bool,
}

pub struct DiffPane {
    spec: Spec,
    state: State,
    list: ListState,
    heights: Heights,
    focus: FocusHandle,
    cursor: Option<Cursor>,
    sel: Option<(char, Spot, Spot)>,
    selecting: bool,
    blame: Option<diff::Blame>,
    blame_seq: u64,
    /// Which of the changed blocks was shown last.
    at: Option<usize>,
    /// The block to put on the screen once its size is known.
    first: Option<usize>,
    /// The ruler being dragged, and where on its slider it is held.
    drag: Option<&'static str>,
    grab: f32,
    size: f32,
    line_h: f32,
    ch: f32,
    seq: u64,
}

/// The status bar and the tab have something new to say.
pub struct Changed;
impl EventEmitter<Changed> for DiffPane {}

impl DiffPane {
    pub fn new(spec: Spec, cx: &mut Context<Self>) -> Self {
        let mut me = DiffPane {
            spec,
            state: State::Loading,
            list: ListState::new(0, ListAlignment::Top, px(600.0)),
            heights: Heights::default(),
            focus: cx.focus_handle(),
            cursor: None,
            sel: None,
            selecting: false,
            blame: None,
            blame_seq: 0,
            at: None,
            first: None,
            drag: None,
            grab: 0.0,
            size: 13.0,
            line_h: 20.0,
            ch: 7.8,
            seq: 0,
        };
        me.load(DiffToggles::load(), cx);
        me
    }

    pub fn spec(&self) -> &Spec {
        &self.spec
    }

    /// The file's letter in git now: the tab shows it.
    pub fn set_status(&mut self, status: &str) {
        self.spec.status = status.to_string();
    }

    pub fn toggles(&self) -> DiffToggles {
        match &self.state {
            State::Ready(r) => r.model.toggles,
            _ => DiffToggles::load(),
        }
    }

    pub fn mode(&self) -> Option<ViewMode> {
        match &self.state {
            State::Ready(r) => Some(r.model.mode),
            _ => None,
        }
    }

    pub fn facts(&self) -> Facts {
        match &self.state {
            State::Ready(r) => Facts {
                abs: r.model.abs.clone(),
                indent: r.model.facts.indent.clone(),
                eol: r.model.facts.eol.to_string(),
                language: highlight::label_of(&self.spec.path),
                line: self.cursor.map_or(1, |c| c.line),
                col: self.cursor.map_or(1, |c| c.col),
                blame: self.blame.clone(),
                ready: true,
            },
            State::Note { abs, .. } => Facts { abs: abs.clone(), ..Default::default() },
            State::Loading => Facts::default(),
        }
    }

    /// Reads the diff again (a change in the work tree), keeping the toggles and the place.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let toggles = self.toggles();
        self.load(toggles, cx);
    }

    pub fn set_toggles(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        toggles.save();
        let State::Ready(r) = &self.state else { return self.load(toggles, cx) };
        // The rows again from the text we have: no second git call.
        let (abs, text) = (r.model.abs.clone(), r.text.clone());
        let lang = highlight::language_of(&self.spec.path);
        self.read(move || State::Ready(Box::new(make(abs, text, toggles, lang))), cx);
    }

    fn load(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        let spec = self.spec.clone();
        let lang = highlight::language_of(&spec.path);
        self.read(
            move || match diff::diff(&spec.root, &spec.path, spec.staged, &spec.commit) {
                Err(note) => State::Note { abs: String::new(), note },
                Ok(d) => match d.diff {
                    Some(text) if !text.is_empty() => State::Ready(Box::new(make(d.abs, text.into(), toggles, lang))),
                    _ => State::Note { abs: d.abs, note: d.note.unwrap_or_else(|| t("git.ed.noChanges")) },
                },
            },
            cx,
        );
    }

    fn read(&mut self, job: impl FnOnce() -> State + Send + 'static, cx: &mut Context<Self>) {
        self.seq += 1;
        let seq = self.seq;
        cx.spawn(async move |this, cx| {
            let state = cx.background_executor().spawn(async move { job() }).await;
            let _ = this.update(cx, |this, cx| {
                if seq == this.seq {
                    this.finish(state, cx);
                }
            });
        })
        .detach();
    }

    fn finish(&mut self, state: State, cx: &mut Context<Self>) {
        let was = matches!(self.state, State::Ready(_)).then(|| self.scroll().0);
        let same = match (&self.state, &state) {
            (State::Ready(a), State::Ready(b)) => a.text == b.text,
            _ => false,
        };
        let count = if let State::Ready(r) = &state { r.flat.len() } else { 0 };
        self.state = state;
        self.list.reset_with_uniform_height(count, px(self.line_h));
        match was {
            Some(top) => self.list.scroll_by(px(top)),
            None if count > 0 => self.first = Some(0),
            None => {}
        }
        if !same {
            (self.sel, self.cursor, self.blame) = (None, None, None);
            self.blame_seq += 1;
        }
        cx.emit(Changed);
        cx.notify();
    }

    /// Goes to the previous (-1) or the next (1) change.
    pub fn reveal(&mut self, step: i64, window: &Window, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        if let Some(k) = diff::reveal(&r.model.starts, self.at, step, false) {
            self.put(k, window);
            cx.notify();
        }
    }

    /// Block `k` a third down the screen.
    fn put(&mut self, k: usize, window: &Window) {
        let State::Ready(r) = &self.state else { return };
        let Some(row) = r.model.starts.get(k).map(|r| *r as u32) else { return };
        self.at = Some(k);
        let ix = r.flat.iter().position(|(i, _)| *i == row).unwrap_or(0);
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.0) });
        let seen = f32::from(self.list.viewport_bounds().size.height);
        let height = if seen > 0.0 { seen } else { f32::from(window.viewport_size().height) - 90.0 };
        self.list.scroll_by(px(-height / 3.0));
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        if self.drag.take().is_some() {
            cx.notify();
        }
    }
}

fn make(abs: String, text: Arc<str>, toggles: DiffToggles, lang: Option<&'static highlight::Lang>) -> Ready {
    let model = diff::view(&abs, &text, toggles);
    let color = |side: &[Text]| lang.map_or(vec![], |l| highlight::lex(&side.iter().skip(1).map(|l| l.as_ref()).collect::<Vec<_>>().join("\n"), l));
    let (runs_a, runs_b) = (color(&model.side_a), color(&model.side_b));
    let mut flat = Vec::with_capacity(model.rows.len());
    for (i, row) in model.rows.iter().enumerate() {
        if model.mode == ViewMode::Inline && matches!(row, Row::Mod { .. }) {
            flat.extend([(i as u32, 1), (i as u32, 2)]);
        } else {
            flat.push((i as u32, 0));
        }
    }
    let mut marks: Vec<Block> = vec![];
    for side in ['a', 'b'] {
        let on = |(i, part): &(u32, u8)| match &model.rows[*i as usize] {
            Row::Mod { .. } => *part == 0 || (*part == 1) == (side == 'a'),
            Row::Del { .. } => side == 'a',
            Row::Ins { .. } => side == 'b',
            _ => false,
        };
        let mut open = false;
        for (ix, f) in flat.iter().enumerate() {
            let now = on(f);
            match marks.last_mut().filter(|_| open && now) {
                Some(m) => m.to = ix + 1,
                None if now => marks.push(Block { side, from: ix, to: ix + 1 }),
                None => {}
            }
            open = now;
        }
    }
    Ready { model: Box::new(model), text, runs_a, runs_b, flat, marks: marks.into() }
}

/// What a side of a row is.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Same,
    /// Removed or inserted: its words are marked, or (`whole`) the line is.
    Changed { whole: bool },
}

struct Cell<'a> {
    side: char,
    n: u32,
    text: &'a str,
    runs: Option<&'a Vec<Run>>,
    marks: &'a [Mark],
    look: Look,
    /// The numbers before it: its own, or both sides' (inline).
    nums: [Option<u32>; 2],
}

/// A place in the text of one side: the line, from 1, and the byte in it.
type Spot = (u32, usize);

/// The selected part of line `n`.
fn picked(sel: &Option<(char, Spot, Spot)>, side: char, n: u32, len: usize) -> Option<Range<usize>> {
    let (s, a, b) = sel.as_ref()?;
    let (from, to) = if a <= b { (a, b) } else { (b, a) };
    if *s != side || n < from.0 || n > to.0 {
        return None;
    }
    let start = if n == from.0 { from.1.min(len) } else { 0 };
    let end = if n == to.0 { to.1.min(len) } else { len };
    (start < end || n != to.0).then_some(start..end)
}

impl DiffPane {
    fn cell(&self, s: Cell, cx: &mut Context<Self>) -> Div {
        let (line_h, ch) = (px(self.line_h), self.ch);
        let deleted = s.side == 'a';
        let cur = self.cursor.is_some_and(|c| (c.line, c.side) == (s.n, s.side));
        let (wash, strong) = if deleted { (look::del(), look::del_t()) } else { (look::ins(), look::ins_t()) };
        let changed = s.look != Look::Same;
        let sel = picked(&self.sel, s.side, s.n, s.text.len());
        let shown = lay(s.text, s.runs, s.marks, changed.then_some(strong), sel, highlight::is_css(&self.spec.path));
        let styled = StyledText::new(shown.text).with_highlights(shown.styles);
        let (layout, map, len, n, side) = (styled.layout().clone(), Rc::new(shown.map), s.text.len(), s.n, s.side);
        // The byte of the line's own text under the mouse.
        let spot = move |at: Point<Pixels>| {
            let ix = layout.index_for_position(at).unwrap_or_else(|near| near);
            map.iter().rev().find(|(shown, _)| *shown <= ix).map_or(0, |(shown, own)| own + (ix - shown)).min(len)
        };
        let (down, over) = (spot.clone(), spot);
        let sign = if !changed { "" } else if deleted { "\u{2212}" } else { "+" };
        let blame = cur.then(|| self.blame.as_ref().map(|b| b.line.clone())).flatten();
        let numbers = if s.nums[1].is_some() || self.mode() == Some(ViewMode::Inline) { 2 } else { 1 };
        let digits = if numbers == 2 { 4.0 } else { 5.0 };
        div()
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .min_h(line_h)
            .pr(px(14.0))
            .overflow_hidden()
            .when(changed, |d| d.bg(wash))
            .when(cur && !changed, |d| d.bg(look::hover()))
            // The stronger wash over the first one, as two layers.
            .when(s.look == Look::Changed { whole: true }, |d| d.child(div().absolute().size_full().top_0().left_0().bg(strong)))
            .children((0..numbers).map(|i| {
                div()
                    .flex_none()
                    .w(px(ch * digits + 3.0))
                    .text_right()
                    .text_color(if cur { look::code_fg() } else { look::ln() })
                    .children(s.nums[i].map(|n| n.to_string()))
            }))
            .child(div().flex_none().w(px(16.0)).pl(px(3.0)).text_color(look::ln()).child(sign))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .pl(px(ch * shown.indent as f32))
                    .cursor_text()
                    .child(div().min_w_0().child(styled))
                    .children(blame.map(|b| {
                        div().flex_1().min_w_0().pl(px(3.0 * self.size)).overflow_hidden().whitespace_nowrap().text_color(ca("a7", 0.45)).child(b)
                    })),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let at = down(ev.position);
                    this.press(side, n, at, ev, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button != Some(MouseButton::Left) || !this.selecting {
                    return;
                }
                if let Some((s, _, head)) = &mut this.sel
                    && *s == side
                {
                    let to = (n, over(ev.position));
                    if *head != to {
                        *head = to;
                        cx.notify();
                    }
                }
            }))
    }

    /// The mouse went down on a line: the cursor is there, and a drag selects from there. Two clicks take the word, three
    /// the line.
    fn press(&mut self, side: char, n: u32, at: usize, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        let text = r.line(side, n).to_string();
        let (from, to) = match ev.click_count {
            1 => (at, at),
            2 => {
                let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                let from = text[..at].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at, |(i, _)| i);
                (from, text[at..].char_indices().find(|(_, c)| !word(*c)).map_or(text.len(), |(i, _)| at + i))
            }
            _ => (0, text.len()),
        };
        self.sel = Some((side, (n, from), (n, to)));
        self.selecting = true;
        let row = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(n)).unwrap_or(0);
        let top = self.list.bounds_for_item(row).map_or(px(0.0), |b| b.top() - self.list.viewport_bounds().top()) - self.list.scroll_px_offset_for_scrollbar().y;
        self.cursor = Some(Cursor { line: n, side, col: text[..at].chars().count() as u32 + 1, top: f32::from(top) });
        self.ask_blame(side, n, cx);
        cx.emit(Changed);
        cx.notify();
    }

    fn ask_blame(&mut self, side: char, line: u32, cx: &mut Context<Self>) {
        self.blame = None;
        self.blame_seq += 1;
        let seq = self.blame_seq;
        let spec = &self.spec;
        // The old side of a commit is its parent's; of a change, the last commit's.
        let at = match (side, spec.commit.is_empty()) {
            ('b', _) => spec.commit.clone(),
            (_, false) => spec.parent.clone().unwrap_or_default(),
            _ => "HEAD".to_string(),
        };
        let (root, path) = (spec.root.clone(), spec.path.clone());
        cx.spawn(async move |this, cx| {
            let b = cx.background_executor().spawn(async move { diff::blame(&root, &path, line, &at).ok() }).await;
            let _ = this.update(cx, |this, cx| {
                if seq == this.blame_seq {
                    this.blame = b;
                    cx.emit(Changed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn copy(&self, cx: &mut App) {
        let State::Ready(r) = &self.state else { return };
        let Some((side, a, b)) = self.sel else { return };
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        let mut out: Vec<&str> = vec![];
        for n in from.0..=to.0 {
            let text = r.line(side, n);
            if let Some(part) = picked(&self.sel, side, n, text.len()).and_then(|p| text.get(p)) {
                out.push(part);
            }
        }
        let text = out.join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let State::Ready(r) = &self.state else { return div().into_any_element() };
        let Some(&(ri, part)) = r.flat.get(ix) else { return div().into_any_element() };
        let row = &r.model.rows[ri as usize];
        let make = |side: char, look: Look, nums: [Option<u32>; 2], cx: &mut Context<Self>| {
            let (n, text, marks): (u32, &Text, &[Mark]) = match (row, side) {
                (Row::Eq { a, ta, .. }, 'a') => (*a, ta, &[]),
                (Row::Eq { b, tb, .. }, _) => (*b, tb, &[]),
                (Row::Mod { a, ta, ma, .. }, 'a') => (*a, ta, ma),
                (Row::Mod { b, tb, mb, .. }, _) => (*b, tb, mb),
                (Row::Del { a, ta }, _) => (*a, ta, &[]),
                (Row::Ins { b, tb }, _) => (*b, tb, &[]),
                (Row::Gap { .. }, _) => return div(),
            };
            let runs = if side == 'a' { &r.runs_a } else { &r.runs_b }.get((n as usize).saturating_sub(1));
            let nums = if nums == [None, None] { [Some(n), None] } else { nums };
            self.cell(Cell { side, n, text, runs, marks, look, nums }, cx)
        };
        let (words, whole) = (Look::Changed { whole: false }, Look::Changed { whole: true });
        let hatch = || div().flex_1().min_w_0().bg(pattern_slash(look::fill(), 1.0, 7.0));
        // A side of the two: the line, and the hatch under it when the other one wraps over more lines.
        let half = |cell: Div| div().flex().flex_col().flex_1().min_w_0().child(cell).child(hatch());
        let mid = || div().flex_none().w(px(35.0)).border_l_1().border_r_1().border_color(hair());
        let both = |a: Div, b: Div| div().w_full().flex().child(a).child(mid()).child(b);
        match (row, r.model.mode) {
            (Row::Gap { n }, _) => div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.0))
                .bg(black().opacity(0.25))
                .text_color(c("dim"))
                .font_family(mono())
                .text_size(u(12.0))
                .child(if *n > 0 { tp("git.ed.hidden", &[("count", &n.to_string())]) } else { "\u{22EF}".to_string() })
                .into_any_element(),
            (_, ViewMode::Single) => make(r.model.single, Look::Same, [None, None], cx).into_any_element(),
            (Row::Eq { a, b, .. }, ViewMode::Inline) => make('b', Look::Same, [Some(*a), Some(*b)], cx).into_any_element(),
            (Row::Del { a, .. }, ViewMode::Inline) => make('a', whole, [Some(*a), None], cx).into_any_element(),
            (Row::Ins { b, .. }, ViewMode::Inline) => make('b', whole, [None, Some(*b)], cx).into_any_element(),
            (Row::Mod { a, .. }, ViewMode::Inline) if part == 1 => make('a', words, [Some(*a), None], cx).into_any_element(),
            (Row::Mod { b, .. }, ViewMode::Inline) => make('b', words, [None, Some(*b)], cx).into_any_element(),
            (Row::Eq { .. }, _) => both(half(make('a', Look::Same, [None, None], cx)), half(make('b', Look::Same, [None, None], cx))).into_any_element(),
            (Row::Mod { .. }, _) => both(half(make('a', words, [None, None], cx)), half(make('b', words, [None, None], cx))).into_any_element(),
            (Row::Del { .. }, _) => both(half(make('a', whole, [None, None], cx)), hatch()).into_any_element(),
            (Row::Ins { .. }, _) => both(hatch(), half(make('b', whole, [None, None], cx))).into_any_element(),
        }
    }

    // ---------- the rulers ----------

    /// How far it is scrolled, the height of all of it, and of the part in view, in pixels.
    fn scroll(&self) -> (f32, f32, f32) {
        let view = f32::from(self.list.viewport_bounds().size.height);
        let max = f32::from(self.list.max_offset_for_scrollbar().y);
        (-f32::from(self.list.scroll_px_offset_for_scrollbar().y), view + max, view)
    }

    fn scroll_to(&mut self, top: f32, cx: &mut Context<Self>) {
        let (now, total, view) = self.scroll();
        self.list.scroll_by(px(top.clamp(0.0, (total - view).max(0.0)) - now));
        cx.notify();
    }

    /// A strip at the right of an editor: its slider, its cursor, or (`changes`) where the changes are.
    fn ruler(&self, id: &'static str, changes: bool, mine: Option<f32>, cx: &mut Context<Self>) -> Stateful<Div> {
        let State::Ready(r) = &self.state else { return div().id(id) };
        let (top, total, view) = self.scroll();
        let total = total.max(1.0);
        let size = (view / total * view).max(if changes { 4.0 } else { 20.0 }).min(view);
        let y = top / (total - view).max(1.0) * (view - size);
        let on = self.drag == Some(id);
        let (rest, strong) = if changes { (0.18, 0.26) } else { (0.22, 0.38) };
        let rows = r.flat.len().max(1) as f32;
        // A short diff doesn't fill the strip: its marks sit where its rows are.
        let span = if total > view + 1.0 { 1.0 } else { (rows * self.line_h / total).min(1.0) };
        // Painted, not laid out: a big diff has thousands of them. Those that touch are one.
        let marks = changes.then(|| r.marks.clone()).map(|marks| {
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let mut quad = |side: char, y: f32, end: f32| {
                        let (x, color) = if side == 'a' { (0.0, "a1") } else { (15.0, "a2") };
                        window.paint_quad(fill(Bounds::new(b.origin + point(px(x), px(y)), gpui::size(px(15.0), px(end - y))), ca(color, 0.65)));
                    };
                    let high = f32::from(b.size.height);
                    for side in ['a', 'b'] {
                        let mut run: Option<(f32, f32)> = None;
                        for m in marks.iter().filter(|m| m.side == side) {
                            let y = m.from as f32 / rows * high * span;
                            let end = (m.to as f32 / rows * high * span).max(y + 2.0);
                            match &mut run {
                                Some((_, last)) if y <= *last => *last = last.max(end),
                                _ => {
                                    if let Some((y, end)) = run.replace((y, end)) {
                                        quad(side, y, end);
                                    }
                                }
                            }
                        }
                        if let Some((y, end)) = run {
                            quad(side, y, end);
                        }
                    }
                },
            )
            .absolute()
            .size_full()
        });
        div()
            .id(id)
            .relative()
            .flex_none()
            .h_full()
            .w(px(if changes { 30.0 } else { 13.0 }))
            .map(|d| if changes { d.bg(look::code_bg()) } else { d.border_l_1().border_color(black().opacity(0.35)) })
            .children(marks)
            .children(mine.map(|at| div().absolute().left_0().right_0().h(px(2.0)).top(px((at + self.line_h / 2.0) / total * view)).bg(c("code-cursor"))))
            .when(changes || total > view + 1.0, |d| {
                d.child(
                    div()
                        .id("slider")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .h(px(size))
                        .bg(ca("a7", if on { strong } else { rest }))
                        .hover(|s| s.bg(ca("a7", if changes { 0.26 } else { 0.30 }))),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let at = f32::from(ev.position.y - this.list.viewport_bounds().top());
                    // On the slider it is held where it was taken; elsewhere its middle comes there.
                    this.grab = if (y..y + size).contains(&at) { at - y } else { size / 2.0 };
                    this.drag = Some(id);
                    this.drag_to(at, size, cx);
                    cx.stop_propagation();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let by = f32::from(ev.delta.pixel_delta(px(this.line_h)).y);
                let (top, ..) = this.scroll();
                this.scroll_to(top - by, cx);
            }))
    }

    fn drag_to(&mut self, at: f32, size: f32, cx: &mut Context<Self>) {
        let (_, total, view) = self.scroll();
        self.scroll_to((at - self.grab) / (view - size).max(1.0) * (total - view), cx);
    }

    // ---------- sticky scroll ----------

    /// The lines opening the blocks the top line sits in: five at most, pinned over the text of a side.
    fn sticky(&self, side: char, cx: &mut Context<Self>) -> Option<Div> {
        let State::Ready(r) = &self.state else { return None };
        if self.scroll().0 <= 0.0 {
            return None;
        }
        let top = self.list.logical_scroll_top().item_ix;
        let line = r.flat.get(top..)?.iter().find_map(|(i, _)| r.model.rows[*i as usize].number(side))?;
        let heads = heads(line, |n| Some(r.line(side, n)));
        if heads.is_empty() {
            return None;
        }
        let shadow = BoxShadow { color: black(), offset: point(px(0.0), px(3.0)), blur_radius: px(4.0), spread_radius: px(-2.0), inset: false };
        Some(div().bg(look::code_bg()).shadow(vec![shadow]).occlude().children(heads.into_iter().map(|n| {
            let text = r.line(side, n);
            let runs = if side == 'a' { &r.runs_a } else { &r.runs_b }.get(n as usize - 1);
            let shown = lay(text, runs, &[], None, None, false);
            div()
                .id(("sticky", n as usize * 2 + usize::from(side == 'b')))
                .flex()
                .h(px(self.line_h))
                .overflow_hidden()
                .cursor_pointer()
                .hover(|s| s.bg(look::hover()))
                .child(div().flex_none().w(px(self.ch * if r.model.mode == ViewMode::Inline { 4.0 } else { 5.0 } + 3.0)).text_right().text_color(look::ln()).child(n.to_string()))
                .child(div().flex_none().w(px(16.0)))
                .child(div().flex_1().min_w_0().pl(px(self.ch * shown.indent as f32)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(shown.text).with_highlights(shown.styles)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let State::Ready(r) = &this.state else { return };
                    if let Some(ix) = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(n)) {
                        this.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.0) });
                        cx.notify();
                    }
                }))
        })))
    }
}

/// The lines (from 1) over `line` whose indents enclose it, the outermost first; five of them, the nearest.
pub fn heads<'a>(line: u32, text: impl Fn(u32) -> Option<&'a str>) -> Vec<u32> {
    let own = text(line).unwrap_or("");
    let mut indent = if own.trim().is_empty() { usize::MAX } else { leading(own).0 };
    let mut out = vec![];
    for n in (1..line).rev() {
        if out.len() == 5 || indent == 0 {
            break;
        }
        let Some(l) = text(n).filter(|l| !l.trim().is_empty()) else { continue };
        let w = leading(l).0;
        if w < indent {
            out.insert(0, n);
            indent = w;
        }
    }
    out
}

/// A line's indent: its columns (a tab goes to the next fourth) and its bytes.
pub fn leading(line: &str) -> (usize, usize) {
    let mut w = 0;
    for (i, b) in line.bytes().enumerate() {
        match b {
            b' ' => w += 1,
            b'\t' => w += 4 - w % 4,
            _ => return (w, i),
        }
    }
    (w, line.len())
}

/// A line made ready to draw.
struct Shown {
    text: SharedString,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    /// Where a byte of the drawn text comes from: (drawn, own), at each place the two run apart.
    map: Vec<(usize, usize)>,
    /// The columns its text starts at: a long line wraps under its own indent.
    indent: usize,
}

fn lay(own: &str, runs: Option<&Vec<Run>>, marks: &[Mark], mark: Option<Hsla>, sel: Option<Range<usize>>, css: bool) -> Shown {
    let (cols, bytes) = leading(own);
    // Nothing is cut away that a mark or the selection has to show.
    let cut = if (mark.is_some() && marks.iter().any(|(s, _)| *s < bytes)) || sel.as_ref().is_some_and(|s| s.start < bytes) { 0 } else { bytes };
    let mut text = String::with_capacity(own.len() + 8);
    let mut map = vec![(0, cut)];
    let mut boxes = vec![];
    let swatches = if css { highlight::swatches(own) } else { vec![] };
    let mut col = if cut == 0 { 0 } else { cols };
    for (i, ch) in own[cut..].char_indices().map(|(i, ch)| (i + cut, ch)) {
        if let Some((_, color)) = swatches.iter().find(|(at, _)| *at == i) {
            boxes.push((text.len()..text.len() + 3, HighlightStyle { color: Some(*color), ..Default::default() }));
            text.push('\u{25A0}');
            map.push((text.len(), i));
        }
        if ch == '\t' {
            let n = 4 - col % 4;
            text.extend(std::iter::repeat_n(' ', n));
            col += n;
            map.push((text.len(), i + 1));
        } else {
            text.push(ch);
            col += 1;
        }
    }
    let to = |at: usize| {
        let (shown, from) = map.iter().rev().find(|(_, o)| *o <= at).copied().unwrap_or((0, cut));
        (shown + at.saturating_sub(from)).min(text.len())
    };
    let span = |r: &Range<usize>| to(r.start.max(cut))..to(r.end.max(cut));
    let better = runs.and_then(|runs| highlight::better(own, runs));
    let syntax = runs.into_iter().flatten().map(|(r, k)| (span(r), if *k == Kind::Comment { better.unwrap_or(highlight::style(*k)) } else { highlight::style(*k) })).filter(|(r, _)| !r.is_empty());
    let mut styles: Vec<_> = combine_highlights(syntax, boxes).collect();
    let mut wash = |r: Range<usize>, color: Hsla| {
        if !r.is_empty() {
            styles = combine_highlights(std::mem::take(&mut styles), [(r, HighlightStyle { background_color: Some(color), ..Default::default() })]).collect();
        }
    };
    if let Some(color) = mark {
        for (s, e) in marks {
            wash(span(&(*s..*e)), color);
        }
    }
    if let Some(s) = sel {
        wash(span(&s), ca("selection", 0.45));
    }
    Shown { text: text.into(), styles, map, indent: if cut == 0 { 0 } else { cols } }
}

impl Focusable for DiffPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.size = look::code_size();
        self.line_h = (self.size * 1.3).max(20.0);
        let font = window.text_system().resolve_font(&gpui::font(look::code_font()));
        self.ch = f32::from(window.text_system().layout_width(font, px(self.size), '0'));
        if let Some(first) = self.first.take() {
            self.put(first, window);
        }
        let body = match &self.state {
            State::Loading => div().into_any_element(),
            State::Note { note, .. } => div().p(u(20.0)).text_color(c("dim")).font_family(mono()).text_size(u(13.0)).child(note.clone()).into_any_element(),
            State::Ready(r) => {
                let (mode, single) = (r.model.mode, r.model.single);
                let this = cx.entity();
                let list = list(self.list.clone(), move |ix, _, cx| this.update(cx, |this, cx| this.item(ix, cx))).size_full();
                let mark = |side: char| self.cursor.filter(|c| mode != ViewMode::Split || c.side == side).map(|c| c.top);
                let split = mode == ViewMode::Split;
                let right = if mode == ViewMode::Single { single } else { 'b' };
                let heads = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .items_start()
                    .when(split, |d| d.child(div().flex_1().min_w_0().pr(px(13.0)).children(self.sticky('a', cx))).child(div().flex_none().w(px(35.0))))
                    .child(div().flex_1().min_w_0().pr(px(13.0)).children(self.sticky(right, cx)));
                // The left editor's own strip lies over its right end, before the space between the two.
                let left_strip = split.then(|| {
                    div().absolute().top_0().bottom_0().left_0().right_0().flex().child(div().flex_1()).child(self.ruler("ruler-a", false, mark('a'), cx)).child(div().flex_none().w(px(35.0))).child(div().flex_1())
                });
                div()
                    .size_full()
                    .flex()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(list)
                            .child(self.heights.keep(&self.list, self.line_h, cx))
                            .child(heads)
                            .children(left_strip)
                            .child(div().absolute().top_0().bottom_0().right_0().child(self.ruler("ruler-b", false, mark('b'), cx))),
                    )
                    .when(mode != ViewMode::Single, |d| d.child(self.ruler("changes", true, None, cx)))
                    .into_any_element()
            }
        };
        div()
            .id("diff-pane")
            .track_focus(&self.focus)
            .key_context("DiffPane")
            .relative()
            .size_full()
            .overflow_hidden()
            .text_color(look::code_fg())
            .font_family(look::code_font())
            .text_size(px(self.size))
            .line_height(px(self.line_h))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.modifiers.secondary(cx) && ev.keystroke.key == "c" {
                    this.copy(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.drag.is_none() {
                    return;
                }
                if ev.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    cx.notify();
                    return;
                }
                let (_, total, view) = this.scroll();
                let size = (view / total.max(1.0) * view).max(if this.drag == Some("changes") { 4.0 } else { 20.0 });
                let at = f32::from(ev.position.y - this.list.viewport_bounds().top());
                this.drag_to(at, size, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.release(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.release(cx)))
            .child(body)
    }
}

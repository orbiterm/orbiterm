//! A file's diff, as git-editor.js draws it: the two sides next to each other or inline, the changed words marked, the
//! unchanged parts folded, the lines wrapped under their own indent, the rulers at the right. Only the rows on the screen
//! are built.

mod line_text;
mod loading;
mod rows;
mod selection;
mod tops;

use rows::*;
use crate::highlight::{self, Kind, Run};
use crate::look::{self, cpx, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::diff::{self, DiffToggles, Mark, Row, Text, ViewMode};
use orbiterm_ui::{c, ca, hair, hand};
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
    Ready(Arc<Ready>),
}

/// The line last clicked.
#[derive(Clone, Copy)]
struct Cursor {
    line: u32,
    side: char,
    col: u32,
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
    /// Where each row starts, and the last one ends.
    tops: Rc<[f32]>,
    /// The width and the text's size those are for.
    fitted: (f32, f32),
    /// They are being worked out aside.
    fitting: bool,
    focus: FocusHandle,
    cursor: Option<Cursor>,
    sel: Option<(char, Spot, Spot)>,
    selecting: bool,
    /// The colour of selected letters, where it is another.
    sel_ink: Option<Hsla>,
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
    /// The screen's pixels in one of the page's.
    dots: f32,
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
            tops: Rc::new([]),
            fitted: (0.0, 0.0),
            fitting: false,
            focus: cx.focus_handle(),
            cursor: None,
            sel: None,
            selecting: false,
            sel_ink: None,
            blame: None,
            blame_seq: 0,
            at: None,
            first: None,
            drag: None,
            grab: 0.0,
            size: 13.0,
            line_h: 20.0,
            ch: 7.8,
            dots: 2.0,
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

impl DiffPane {
    /// The lines with what lies over them, and the scroll bars beside them.
    fn sides(&self, mode: ViewMode, single: char, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let list = list(self.list.clone(), move |ix, _, cx| this.update(cx, |this, cx| this.item(ix, cx))).scroll_bar(orbiterm_ui::scroll::NONE).size_full();
        // Before the first click the cursor is at the top.
        let place = self.cursor.map(|c| (c.side, self.top_of(c.side, c.line) + 9.0 * look::zoom()));
        let mark = |side: char| place.map_or(Some(0.0), |(s, top)| (mode != ViewMode::Split || s == side).then_some(top));
        let split = mode == ViewMode::Split;
        let right = if mode == ViewMode::Single { single } else { 'b' };
        let heads = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .items_start()
            .when(split, |d| d.child(div().flex_1().min_w_0().pr(cpx(14.0)).children(self.sticky('a', cx))).child(div().flex_none().w(cpx(35.0))))
            .child(div().flex_1().min_w_0().pr(cpx(14.0)).children(self.sticky(right, cx)));
        // The left editor's own strip lies over its right end, before the space between the two.
        let left_strip = split.then(|| {
            div().absolute().top_0().bottom_0().left_0().right_0().flex().child(div().flex().flex_1().justify_end().child(self.ruler("ruler-a", false, mark('a'), cx))).child(div().flex_none().w(cpx(35.0))).child(div().flex_1())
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
                    .child(self.measured(cx))
                    .child(heads)
                    .children(left_strip)
                    .child(div().absolute().top_0().bottom_0().right_0().child(self.ruler("ruler-b", false, mark('b'), cx))),
            )
            .when(mode != ViewMode::Single, |d| d.child(self.ruler("changes", true, None, cx)))
            .into_any_element()
    }
}

impl Focusable for DiffPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.size = look::code_size();
        // main's lines are 20 px with a font of any size: a larger one was cut off.
        self.line_h = (self.size * 1.3).max(20.0 * look::zoom());
        let font = window.text_system().resolve_font(&gpui::font(look::code_font()));
        self.ch = f32::from(window.text_system().layout_width(font, px(self.size), '0'));
        self.sel_ink = orbiterm_ui::select::colors(window).1;
        self.dots = window.scale_factor() * look::zoom();
        if let Some(first) = self.first {
            self.put(first, f32::from(window.viewport_size().height) - 90.0);
            // Once more when the rows' heights are known.
            self.first = self.first.filter(|_| self.fitted.0 <= 0.0);
        }
        let body = match &self.state {
            State::Loading => div().into_any_element(),
            State::Note { note, .. } => div().p(u(20.0)).text_color(c("dim")).map(|d| match hand::waits(note, true) {
                Some(words) => d.child(words),
                None => d.child(note.clone()),
            }).into_any_element(),
            State::Ready(r) => div().size_full().when(self.unknown(), |d| d.opacity(0.0)).child(self.sides(r.model.mode, r.model.single, cx)).into_any_element(),
        };
        div()
            .id("diff-pane")
            .text_selectable(false)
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

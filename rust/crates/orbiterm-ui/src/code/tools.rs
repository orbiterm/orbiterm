//! What stands around the text of an editor and what its keys do there, as Monaco has them: the marks of what the cursor is on,
//! the find bar and go to line, the minimap and the scroll bars, the keys for whole lines. The page that owns the text calls
//! `prepare` when it draws, puts `under` before the editor and this over it, and gives it the keys before the app gets them.

mod bar;
mod edge;
mod find;
mod goto;
mod guides;
mod marks;
mod mini;
mod replace;
mod ruler;
mod slide;

use super::brackets::{BracketsOf, Pair};
use super::colors::colors;
use super::lights::{Same, Words, word_of};
use super::minimap::{Cells, Grid};
use super::search::{How, MOST, Search};
use super::*;
use crate::{pt, shape, tip};
use edge::{Edge, Marks, Placed, Scene, Spots, Square, edges};
use find::Find;
pub use find::Kept;
use goto::Goto;
use gpui_base::input::{Beyond, DiagnosticColors, HighlightStyleResolver, InputEditorStyle, Position, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

struct NoStyles;
impl HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

/// An editor's colours: the terminals', as the code in the diff has them.
pub fn style(focused: bool) -> InputEditorStyle {
    let fg = c("code-fg");
    InputEditorStyle {
        foreground: fg,
        muted_foreground: c("a8"),
        background: c("code-bg"),
        border: hair(),
        selection: ca("selection", if focused { 0.33 } else { 0.18 }),
        caret: c("code-cursor"),
        diagnostics: DiagnosticColors { error: c("red"), warning: c("amber"), info: c("sky"), hint: c("dim") },
        highlight_styles: Arc::new(NoStyles),
        editor_invisible: Some(fg.opacity(0.15)),
        // `Tools::under` lights the cursor's line, over the text only.
        editor_active_line: None,
        ..InputEditorStyle::default()
    }
}

/// How far right of the editor's left edge its text begins, after the line numbers.
pub fn text_left(s: &EditorState) -> Option<Pixels> {
    Some(s.text_bounds()?.left() - s.input_bounds().left() + s.text_origin_offset()?)
}

/// How the page draws its text this time.
pub struct Frame {
    pub font: SharedString,
    pub size: f32,
    pub line_h: f32,
    /// How much larger than css's its sizes are: the text-size setting on the main window's pages.
    pub scale: f32,
    /// Room above the first line.
    pub top: f32,
    /// The minimap's lines, and what changes when their colours do (the text's own changes are known here).
    pub cells: Cells,
    pub key: u64,
}

/// How many rows stay in view above and below the cursor (as many as Monaco keeps at the top for the lines of the blocks it is in).
const ROWS: f32 = 5.0;

/// Where to go once the text is on the screen: a line for the middle, always or when it isn't in view, or how far down it was.
enum To {
    Middle(u32),
    Near(u32),
    Share(f64),
}

pub struct Tools {
    state: Entity<EditorState>,
    /// What begins a comment in this text's language.
    pub comment: Option<&'static str>,
    /// How many letters a tab is wide.
    pub tab: usize,
    /// Rows go on in the next one where the text ends at the right.
    pub wraps: bool,
    /// The brackets of a line.
    pub brackets: Option<BracketsOf>,
    /// The page gives a box its border and padding besides its size (Source Control's css): the boxes at the brackets, the cursor and the
    /// line it is on are that much larger.
    pub outside: bool,
    /// What the marks were made for: the text's revision, the selections, whether the text has the keys and whether anything of the
    /// editor has.
    rev: u64,
    sel: Vec<Range<usize>>,
    keys: (bool, bool),
    words: Words,
    same: Same,
    pairs: Vec<Pair>,
    /// The selections that ⌘D made of the word at the cursor.
    word_only: Option<Vec<Range<usize>>>,
    problems: Vec<(Range<usize>, bool)>,
    /// What is lit in the text, what the find bar found, and where it looks.
    lit: RangeDecorationCollection,
    found: RangeDecorationCollection,
    scope: RangeDecorationCollection,
    /// The marks beside the text; the number changes with them.
    marks: Rc<Vec<Marks>>,
    marked: u64,
    edge: Rc<Edge>,
    placed: Placed,
    /// The room above the text while the find bar is open, in css's pixels.
    room: f32,
    cells: Option<(u64, Cells)>,
    find: Option<Find>,
    kept: Kept,
    /// The room for the find bar isn't there yet (`pay_room`).
    owed: bool,
    goto: Option<Goto>,
    to: Option<To>,
    _subs: [Subscription; 3],
}

impl Tools {
    pub fn new(state: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let [lit, found, scope] = state.update(cx, |s, cx| {
            // Monaco's text ends where it ends, and its scroll bars are drawn here.
            s.set_scroll_bounce(false, cx);
            s.set_show_whitespaces(true, window, cx);
            s.set_indent_guides(false, window, cx);
            s.set_rooms(Rc::new(|line| colors(line).into_iter().map(|(at, _)| at).collect()));
            s.set_scrollbar_renderer(Some(Rc::new(|_, _, _| Empty.into_any_element())));
            [(); 3].map(|()| s.create_range_decorations_collection(vec![], cx))
        });
        let subs = [
            cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(false, cx),
                InputEvent::Focus | InputEvent::Blur => this.touched(window, cx),
                _ => {}
            }),
            cx.observe_in(&state, window, |this, _, window, cx| this.touched(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                this.touched(window, cx);
                cx.notify();
            }),
        ];
        let rev = state.read(cx).revision();
        Tools {
            state,
            comment: None,
            tab: 4,
            wraps: true,
            brackets: None,
            outside: false,
            rev,
            sel: vec![],
            keys: (false, false),
            words: Words::default(),
            same: Same::default(),
            pairs: vec![],
            word_only: None,
            problems: vec![],
            lit,
            found,
            scope,
            marks: Rc::default(),
            marked: 0,
            edge: Rc::default(),
            placed: Placed::default(),
            room: 0.0,
            cells: None,
            find: None,
            kept: Kept::default(),
            owed: false,
            goto: None,
            to: None,
            _subs: subs,
        }
    }

    /// The minimap's width.
    pub fn mini_w(&self) -> f32 {
        self.placed.mini_w
    }

    /// The room above the first line.
    pub fn above(&self) -> f32 {
        self.placed.top + self.placed.bar
    }

    /// Where a line begins, from the view's top.
    pub fn line_top(&self, line: usize, cx: &App) -> Pixels {
        let s = self.state.read(cx);
        px((f64::from(self.above()) + s.display_map().buffer_line_to_display_row(line) as f64 * f64::from(self.placed.line_h) + s.scroll_y_f64()) as f32)
    }

    /// The line at a height of the view; None above the first one.
    pub fn line_at(&self, y: Pixels, cx: &App) -> Option<usize> {
        let s = self.state.read(cx);
        let row = (f64::from(f32::from(y) - self.above()) - s.scroll_y_f64()) / f64::from(self.placed.line_h);
        let rows = s.display_map().display_row_count();
        (row >= 0.0 && rows > 0).then(|| s.display_map().display_row_to_buffer_line((row as usize).min(rows - 1)))
    }

    fn writable(&self, cx: &App) -> bool {
        !self.state.read(cx).presentation().is_readonly()
    }

    /// To a line and a column (both from 0), the line in the middle of the view.
    pub fn go_to(&mut self, line: u32, column: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.set_cursor_position(Position::new(line, column), window, cx));
        self.to = Some(To::Middle(line));
        cx.notify();
    }

    /// As far down as this share of the text.
    pub fn go_down(&mut self, share: f64) {
        self.to.get_or_insert(To::Share(share));
    }

    /// Before the page draws its editor: the room around its text, and the place asked for once that has been laid out.
    pub fn prepare(&mut self, frame: Frame, window: &mut Window, cx: &mut Context<Self>) {
        let id = window.text_system().resolve_font(&gpui::font(frame.font));
        let char_w = f32::from(window.text_system().layout_width(id, px(frame.size), '0'));
        let zoom = frame.scale;
        if self.state.read(cx).scroll_y_f64() != 0.0 {
            self.pay_room(cx);
        }
        let mini_w = {
            let s = self.state.read(cx);
            let wide = f32::from(s.input_bounds().size.width) + self.placed.right;
            let text = s.text_origin_offset().map(|x| f64::from((wide - f32::from(x)) / zoom));
            text.map_or(0.0, |text| Grid::new(edge::dpr(window, zoom)).width(text, f64::from(char_w / zoom)) as f32 * zoom)
        };
        // Monaco's rows end 2 before the scroll bar's 14, and a cursor stays 15 before that; the editor keeps 10 of its own.
        let right = mini_w + if self.wraps { 16.0 } else { 29.0 } * zoom - 10.0;
        let placed = Placed { scale: zoom, line_h: frame.line_h, letter: char_w, top: frame.top, bar: self.room * zoom, mini_w, right, square: Square { em: frame.size, outside: self.outside } };
        if placed != self.placed {
            self.placed = placed;
            let gap = px(frame.size * 0.2);
            self.state.update(cx, |s, cx| {
                s.set_fold_placeholder_renderer(Some(Rc::new(move |_| div().mx(gap).text_color(rgb(0x808080)).child("\u{22ef}").into_any_element())), cx);
                s.set_editor_paddings(Edges { top: px(self.above()), right: px(right), ..Default::default() });
                let css = |v: f32| px(v * zoom);
                s.set_beyond(Some(Beyond { right: px(mini_w), after: px(4.0 * char_w) + css(14.0), before: css(30.0), rows: ROWS, gutter: css(26.0), round: css(3.0), css: css(1.0), caret: css(if self.outside { 3.0 } else { 2.0 }), room: px(placed.square.room()) }));
            });
            cx.notify();
        }
        self.cells = Some((frame.key, frame.cells));
        self.place(f64::from(frame.line_h), cx);
    }

    fn place(&mut self, line_h: f64, cx: &mut Context<Self>) {
        if self.to.is_none() {
            return;
        }
        let above = f64::from(self.above());
        let view = f64::from(f32::from(self.state.read(cx).input_bounds().size.height)) + above;
        if view <= above {
            return cx.notify();
        }
        let to = self.to.take();
        // What stays in view above a line, and below it.
        let rows = f64::from(ROWS).min(view / line_h / 2.0);
        let (over, under) = (rows * line_h, rows.max(1.0) * line_h);
        self.state.update(cx, |s, cx| {
            let row = |line: u32| above + s.display_map().buffer_line_to_display_row(line as usize) as f64 * line_h;
            let top = -s.scroll_y_f64();
            let go = match to {
                Some(To::Near(line)) if top <= row(line) - over && row(line) + under <= top + view => return,
                Some(To::Middle(line) | To::Near(line)) => (row(line) - view / 2.0).max(0.0),
                Some(To::Share(share)) => share * s.content_height_f64(),
                None => return,
            };
            s.set_scroll_y_f64(-go, cx);
        });
    }

    /// The room above the text for the find bar, which stands over its first lines; `stay`: the text isn't moved by it.
    fn make_room(&mut self, room: f32, stay: bool, cx: &mut Context<Self>) {
        let by = f64::from((room - self.room) * self.placed.scale);
        self.room = room;
        if stay && by != 0.0 {
            self.state.update(cx, |s, cx| s.set_scroll_y_f64((s.scroll_y_f64() - by).min(0.0), cx));
        }
        cx.notify();
    }

    // ---------- the keys ----------

    /// The editor's keys, before the app's. True: taken.
    pub fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let mac = cfg!(target_os = "macos");
        let command = if mac { m.platform && !m.control } else { m.control && !m.platform };
        let (alone, bare) = (command && !m.alt && !m.shift, !m.control && !m.platform && !m.alt);
        let lifted = m.alt && !m.control && !m.platform;
        let writing = self.state.read(cx).presentation().focus_handle().is_focused(window);
        match k.key.as_str() {
            "f" if alone => self.open_find(false, window, cx),
            "f" if mac && command && m.alt => self.open_find(true, window, cx),
            "h" if !mac && alone => self.open_find(true, window, cx),
            "g" if m.control && !m.platform && !m.alt && !m.shift => self.open_goto(window, cx),
            "g" if mac && command && !m.alt => self.step(m.shift, window, cx),
            "f3" if bare => self.step(m.shift, window, cx),
            "escape" if bare && !m.shift && self.goto.is_some() => {
                self.shut_goto(cx);
                self.state.update(cx, |s, cx| s.focus(window, cx));
            }
            "escape" if bare && !m.shift && self.find.is_some() => self.shut(window, cx),
            _ if !writing => return false,
            "/" if alone => self.lines(LineOp::Comment, window, cx),
            "up" if lifted => self.lines(if m.shift { LineOp::CopyUp } else { LineOp::Up }, window, cx),
            "down" if lifted => self.lines(if m.shift { LineOp::CopyDown } else { LineOp::Down }, window, cx),
            "k" if command && m.shift && !m.alt => self.lines(LineOp::Delete, window, cx),
            "enter" if command && !m.alt => self.lines(if m.shift { LineOp::Above } else { LineOp::Below }, window, cx),
            "l" if alone => self.whole_line(cx),
            "d" if alone => self.next_same(cx),
            _ => return false,
        }
        true
    }

    pub fn lines(&mut self, op: LineOp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.writable(cx) {
            return;
        }
        let mark = self.comment;
        self.state.update(cx, |s, cx| {
            if let Some((range, text, sel)) = lines::line_op(s.text(), s.selected_range(), op, mark) {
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
        let (text, sel, all) = {
            let s = self.state.read(cx);
            (s.text().clone(), s.selected_range(), s.selected_ranges())
        };
        let to = if sel.is_empty() {
            word_of(&text, &sel).map(|w| w.1)
        } else {
            let search = Search::new(&text.slice(sel.clone()).to_string(), self.how());
            let places = search.map_or(vec![], |s| s.all(&text.to_string()));
            let next = places.iter().find(|r| r.start >= sel.end).or(places.first()).cloned();
            next.filter(|r| !all.contains(r))
        };
        let (Some(to), word) = (to, sel.is_empty() || self.word_only.is_some()) else { return };
        self.word_only = self.state.update(cx, |s, cx| {
            if sel.is_empty() {
                s.set_selected_range(to, cx);
            } else {
                s.add_selection(to, cx);
            }
            word.then(|| s.selected_ranges())
        });
    }
}

impl Render for Tools {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scene = self.cells.clone().map(|(key, cells)| {
            let key = {
                let mut h = DefaultHasher::new();
                (self.rev, key).hash(&mut h);
                h.finish()
            };
            let s = self.state.read(cx);
            edges(Scene {
                state: self.state.clone(),
                id: cx.entity_id(),
                edge: self.edge.clone(),
                placed: self.placed,
                tab: self.tab,
                cells,
                key,
                marked: self.marked,
                marks: self.marks.clone(),
                sel: s.selected_ranges(),
                heads: s.cursors(),
            })
        });
        let page = div().absolute().inset_0().children(scene);
        page.children(self.find_bar(window, cx).map(deferred)).children(self.goto_box(cx).map(deferred))
    }
}

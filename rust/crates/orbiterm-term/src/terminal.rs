//! A pane showing one core terminal: bytes in from the core, frames drawn
//! with GPUI, keys and mouse encoded by libghostty-vt and sent back.

// This and terminal/ are taken from Herdr (https://github.com/herdrdev/herdr-app, Apache-2.0, see vendor/LICENSE-HERDR) and changed for Orbiterm.

mod bar;
mod bidi;
mod clipboard;
mod font;
mod keys;
mod mouse;
mod overlay;
mod paint;
mod scroll;
mod search;
mod select;
mod underline;
mod view;

pub use font::cell_size;
pub use scroll::ScrollTarget;
use bar::*;
use bidi::*;
use font::*;
use keys::*;
use mouse::*;
use overlay::*;
use paint::*;
use scroll::*;
use search::*;
use crate::session::{Output, Session};
use crate::vt::{self, CursorShape, Rgb, Select, Vt};
use ghostty_sys::*;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use std::collections::HashMap;
use std::task::Poll;
use crate::links;
use orbiterm_base::{ais, proc};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

// The text fields' own: the Edit menu's items work on whichever has the keyboard.
pub use gpui_base::input::{Copy, Paste, SelectAll};
gpui::actions!(terminal, [Find, FindNext, FindPrevious, ClearBuffer, ScrollToTop, ScrollToBottom, ScrollPageUp, ScrollPageDown, ScrollLineUp, ScrollLineDown, FindSelection]);

const OUTPUT_TIME_PER_TURN: Duration = Duration::from_millis(6);

fn output_turn(
    first: Output,
    rx: &async_channel::Receiver<Output>,
    budget: Duration,
) -> impl Iterator<Item = Output> + '_ {
    let deadline = Instant::now() + budget;
    let mut first = Some(first);
    let mut ended = false;
    std::iter::from_fn(move || {
        let item = if let Some(first) = first.take() {
            first
        } else {
            // Released cores send frames of at most 16 KiB; a turn can overshoot by one frame.
            if ended || Instant::now() >= deadline { return None; }
            rx.try_recv().ok()?
        };
        ended = matches!(item, Output::Ended(_));
        Some(item)
    })
}

/// What stays free round the cells: left, top, right, bottom. The Mac's terminal fills its place; on Windows it is the page's padding, and
/// at the right the room xterm keeps for its scroll bar.
fn pad() -> [f32; 4] {
    if cfg!(windows) { [8.0, 6.0, 4.0 + BAR_ROOM, 4.0] } else { [0.0; 4] }
}

pub fn grid_size(bounds: Size<Pixels>, cell: Size<Pixels>) -> (u16, u16) {
    let [left, top, right, bottom] = pad();
    let cols = ((f32::from(bounds.width) - left - right) / f32::from(cell.width)).floor().max(2.0) as u16;
    let rows = ((f32::from(bounds.height) - top - bottom) / f32::from(cell.height)).floor().max(1.0) as u16;
    (cols, rows)
}

pub fn hsla(c: Rgb) -> Hsla {
    Rgba { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a: 1.0 }.into()
}

pub enum TerminalEvent {
    SelectionChanged,
    /// The program rang the bell.
    Bell,
    /// The person typed or pasted: what was sent.
    Typed,
    /// Files were dropped here: it has the keys now.
    Dropped,
    /// The program ended.
    Ended,
    /// Right-click where the program doesn't take the mouse: the pane menu.
    ContextMenu(Point<Pixels>),
    /// A Cmd/Ctrl-click on a file: the app's own editor may take it, at the line and column the link names.
    OpenFile { path: PathBuf, line: Option<u32>, column: Option<u32> },
    /// A Cmd/Ctrl-click on anything else (a web address, another app's link, a folder): the app decides whether and how it opens.
    OpenLink(links::Target),
    /// Text landed on the clipboard from here: a copy of the selection, or a program's own (OSC 52).
    Copied(String),
    /// The left button went down in a program's own view: a drag may select something there.
    Picking,
    /// It came up after a drag or a double click there: an AI may put what that selected on the clipboard by itself now. When it did.
    Picked(f64),
}

/// Whether the program in front of the shell with this pid is an AI (Claude, Codex, Antigravity...). The app knows which they
/// are; set once at launch. Without it none is.
static AI_IN_FRONT: std::sync::OnceLock<fn(i32) -> bool> = std::sync::OnceLock::new();

pub fn set_ai_probe(probe: fn(i32) -> bool) {
    let _ = AI_IN_FRONT.set(probe);
}

/// What the last drag or double click selected in an AI's own view: the terminal can't see it.
struct Picked {
    /// When, in ms since 1970.
    at: f64,
    /// What the AI copied by itself as the button came up (Codex does).
    text: Option<String>,
}

/// What the canvas closures need, shared outside the entity so prepaint can resize.
struct Grid {
    vt: Vt,
    session: Arc<Session>,
    cell: Size<Pixels>,
    /// The window's scale factor, from the last prepaint. Programs see cells,
    /// images and pixel mouse reports in device pixels, as in Ghostty.
    scale: f32,
    /// The cell in device pixels the local screen was sized with.
    vt_cell: (u32, u32),
    /// Windows: the size it gets once it stays so for `SETTLE`, and since when it is that.
    settling: Option<((u16, u16), Instant)>,
    /// Top-left of the cell grid in window coordinates, from the last paint.
    origin: Point<Pixels>,
    buttons_down: Vec<MouseButton>,
    /// Kitty images uploaded for drawing, by (image, generation, source rect).
    images: HashMap<(u32, u64, [u32; 4]), Arc<RenderImage>>,
    /// Where the pointer is over the pane.
    hover: Option<Point<Pixels>>,
    /// The link under the pointer to underline: (row, first column, last column).
    link_spans: vt::Spans,
    /// Text an input method is still composing ("nihao" before "\u{4f60}\u{597d}"),
    /// drawn at the cursor; the program sees only the finished text.
    marked: Option<String>,
    /// The cursor's cell in window coordinates, from the last paint: where the
    /// input method puts its candidate window.
    cursor_at: Option<Bounds<Pixels>>,
    bar: Bar,
    /// Each row's drawing, kept while the row is the same `Rc`, wherever it moved.
    painted: Vec<PaintedRow>,
    /// The font size, cell size, cell font and loaded fonts they were drawn with.
    painted_with: (u32, Size<Pixels>, Font, u64),
    /// The cursor drawn last blinks, and how strongly it shows now.
    blinks: bool,
    light: f32,
}

pub struct TerminalView {
    /// The session's name, unique among the terminals.
    pub name: String,
    /// Its shell exited, with this code when there is one.
    pub ended: Option<Option<u32>>,
    /// A left-button selection drag is in progress.
    selecting: bool,
    /// That drag began with Shift+click on a selection: it moves the selection's end.
    extending: bool,
    published_selection: Option<vt::SelectionPositions>,
    selection_pointer: Point<Pixels>,
    selection_scroll: Option<Task<()>>,
    /// A drag that an AI's full-screen view has, held past the top or bottom edge: where the pointer is, and what turns the
    /// view under it meanwhile.
    edge_drag: Option<(Point<Pixels>, Task<()>)>,
    /// The left button is down in a program's own view: where, and whether that selects by now (a drag, a double click).
    picking: Option<(Point<Pixels>, bool)>,
    picked: Option<Picked>,
    /// Claude was asked for what is selected in its view: its answer goes there, not onto the clipboard, while somebody waits for it and
    /// the user does nothing here.
    asked: RefCell<Option<async_channel::Sender<String>>>,
    /// Antigravity is the AI running here (the app knows): its own keys then win over the app's (Ctrl+K).
    pub agy: bool,
    /// An AI is running here, as far as the app knows: on Windows which program is in front is a guess.
    pub ai: bool,
    /// The link under the pointer while the link modifier is held.
    link: Option<links::Target>,
    /// Its address, when the program marked it and may show another text.
    address: Option<SharedString>,
    /// Right-clicks go to the program when it takes the mouse (Shift: the menu).
    pub right_click_to_program: bool,
    grid: Rc<RefCell<Grid>>,
    focus: FocusHandle,
    was_focused: bool,
    /// Whether its window draws it: not in a tab behind another, nor closed with ⌘W.
    shown: Cell<bool>,
    /// When the person last typed or sent an active pointer event here.
    typed_at: Cell<Option<Instant>>,
    /// Windows: the cell the pointer was in at its last move (a path under it underlines without a key held).
    hover_cell: Cell<(u16, u16)>,
    /// The Mac: the mouse gesture under way (a press to its release) belongs to an AI's program, as it did at the press.
    ai_mouse: Cell<bool>,
    /// When text, not a lone Esc or key sequence, last went to the program.
    text_at: Cell<Option<Instant>>,
    /// The cursor's beat, and the key it began after.
    beat: Option<(Option<Instant>, Task<()>)>,
    /// The keys down that the program heard of, while it wants to hear of their end too.
    pressed: Vec<String>,
    /// Scrolled this gesture, in lines, toward the next whole one.
    wheel: Wheel,
    /// Its find bar: each terminal has its own.
    finder: Finder,
    _render_hold: Option<(Instant, Task<()>)>,
    _reader: Option<Task<()>>,
}

/// Half of the cursor's beat, and how many halves it goes on for (an even number: it ends shown).
const BLINK: Duration = Duration::from_millis(if cfg!(windows) { 600 } else { 700 });
const BLINKS: usize = 24;
/// How it goes from shown to gone, and back the same way: on Windows at once, on the Mac it fades (SwiftTerm: a layer's ease-in).
const FADE: &[f32] = if cfg!(windows) { &[1.0, 0.0] } else { &[1.0, 0.98, 0.94, 0.87, 0.78, 0.68, 0.57, 0.44, 0.31, 0.16, 0.0] };

thread_local! {
    /// Terminals with output waiting for the next tick of the output clock.
    static OUTPUT_CLOCK: RefCell<Vec<WeakEntity<TerminalView>>> = const { RefCell::new(Vec::new()) };
}

pub fn flush_output_clock(cx: &mut gpui::App) {
    for view in OUTPUT_CLOCK.with(|c| std::mem::take(&mut *c.borrow_mut())) {
        let _ = view.update(cx, |_, cx| cx.notify());
    }
}

impl EventEmitter<TerminalEvent> for TerminalView {}

/// The windows what's behind shows through: they paint the terminals' background themselves, once for the whole window.
#[derive(Default)]
pub struct SeeThrough(pub std::collections::HashSet<WindowId>);
impl Global for SeeThrough {}

pub fn see_through(window: &Window, cx: &App) -> bool {
    cx.try_global::<SeeThrough>().is_some_and(|s| s.0.contains(&window.window_handle().window_id()))
}

/// On Windows every size that reaches ConPTY has Codex and Antigravity draw themselves again, and a bar or a split that comes or goes moves
/// a terminal a few times in a row: it takes its new size when that has settled, together with its shell.
const SETTLE: Duration = Duration::from_millis(80);

impl Grid {
    /// Whether a size waits from now on: then somebody has to look again after `SETTLE`.
    fn settle(&mut self, size: (u16, u16), cell: Size<Pixels>, scale: f32) -> bool {
        let now = (self.vt.cols, self.vt.rows);
        let waits = cfg!(windows) && size != now && device_cell(cell, scale) == self.vt_cell;
        let since = self.settling.filter(|s| waits && s.0 == size).map(|s| s.1);
        let small = cfg!(windows) && (size.0 < 20 || size.1 < 5);
        if !small && (!waits || since.is_some_and(|at| at.elapsed() >= SETTLE)) {
            self.settling = None;
            self.fit(size.0, size.1, cell, scale);
            return false;
        }
        // The same size and the new cell.
        self.fit(now.0, now.1, cell, scale);
        let begins = !small && since.is_none();
        self.settling = (!small).then(|| (size, since.unwrap_or_else(Instant::now)));
        begins
    }

    fn fit(&mut self, cols: u16, rows: u16, cell: Size<Pixels>, scale: f32) {
        (self.cell, self.scale) = (cell, scale);
        self.vt.set_theme(vt::theme());
        let dev = device_cell(cell, scale);
        if (cols, rows) == (self.vt.cols, self.vt.rows) && dev == self.vt_cell {
            return;
        }
        self.vt_cell = dev;
        self.vt.resize(cols, rows, dev.0, dev.1);
        self.session.resize(cols, rows, dev);
        self.session.input(&self.vt.take_replies());
    }
}

impl TerminalView {
    /// Shows `session`, reading what it prints from now on. `history`, printed first, is what an earlier run kept.
    pub fn new(session: Arc<Session>, history: &str, cx: &mut Context<Self>) -> Self {
        let (cols, rows) = session.size();
        let mut vt = Vt::new(cols, rows);
        vt.set_theme(vt::theme());
        if !history.is_empty() {
            vt.write(history.as_bytes());
        }
        let output = session.output();
        let reader = cx.spawn(async move |this, cx| {
            // Keep the first screenful together; live output gets the shorter budget.
            let mut budget = Duration::from_millis(100);
            while let Ok(first) = output.recv().await {
                let alive = this.update(cx, |this, cx| this.ingest(output_turn(first, &output, budget), cx));
                budget = OUTPUT_TIME_PER_TURN;
                if !matches!(alive, Ok(true)) {
                    break;
                }
                if !output.is_empty() {
                    // A ready receiver does not yield to input and painting.
                    let mut yielded = false;
                    std::future::poll_fn(|cx| {
                        if std::mem::replace(&mut yielded, true) {
                            Poll::Ready(())
                        } else {
                            cx.waker().wake_by_ref();
                            Poll::Pending
                        }
                    })
                    .await;
                }
            }
        });
        TerminalView {
            name: session.name(),
            ended: None,
            selecting: false,
            extending: false,
            published_selection: None,
            selection_pointer: Point::default(),
            selection_scroll: None,
            edge_drag: None,
            picking: None,
            picked: None,
            asked: RefCell::default(),
            agy: false,
            ai: false,
            link: None,
            address: None,
            right_click_to_program: false,
            grid: Rc::new(RefCell::new(Grid {
                vt,
                session,
                cell: size(px(9.0), px(18.0)),
                scale: 1.0,
                vt_cell: (9, 18),
                settling: None,
                origin: Point::default(),
                buttons_down: Vec::new(),
                images: HashMap::new(),
                hover: None,
                link_spans: Vec::new(),
                marked: None,
                cursor_at: None,
                bar: Bar::default(),
                painted: Vec::new(),
                painted_with: (0, Size::default(), font(""), 0),
                blinks: false,
                light: 1.0,
            })),
            focus: cx.focus_handle(),
            was_focused: false,
            shown: Cell::new(true),
            typed_at: Cell::new(None),
            ai_mouse: Cell::new(false),
            hover_cell: Cell::new((u16::MAX, u16::MAX)),
            text_at: Cell::new(None),
            beat: None,
            pressed: Vec::new(),
            wheel: Wheel::new(),
            finder: Finder::default(),
            _render_hold: None,
            _reader: Some(reader),
        }
    }

    pub fn session(&self) -> Arc<Session> {
        self.grid.borrow().session.clone()
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// A quiet line under what the program left, once it has ended.
    pub fn note(&mut self, line: &str, cx: &mut Context<Self>) {
        self.grid.borrow_mut().vt.write(format!("\r\n\x1b[2m{line}\x1b[0m\r\n").as_bytes());
        cx.notify();
    }

    /// Feeds relayed bytes in; returns false once the stream is over.
    fn ingest(&mut self, batch: impl IntoIterator<Item = Output>, cx: &mut Context<Self>) -> bool {
        let mut open = true;
        let mut copied = None;
        {
            let mut g = self.grid.borrow_mut();
            for item in batch {
                match item {
                    Output::Data(bytes) => {
                        g.vt.write(&bytes);
                        if let Some(text) = g.vt.take_clipboard() {
                            if !self.asked.take().is_some_and(|answer| answer.try_send(text.clone()).is_ok()) {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                copied = Some(text);
                            }
                        }
                        // What the program asked the terminal itself (colours, sizes, kitty graphics).
                        let replies = g.vt.take_replies();
                        g.session.input(&replies);
                    }
                    Output::Ended(why) => {
                        open = false;
                        self.ended = Some(why);
                    }
                }
            }
        }
        self.selection_changed(cx);
        if let Some(text) = copied {
            cx.emit(TerminalEvent::Copied(text));
        }
        if !open {
            cx.emit(TerminalEvent::Ended);
        }
        // GPUI can retain this pane's drawing while other panes paint.
        // Wake it at the sync deadline even if the program sends no more bytes.
        let deadline = self.grid.borrow().vt.render_hold_deadline();
        if self._render_hold.as_ref().map(|(deadline, _)| *deadline) != deadline {
            self._render_hold = deadline.map(|deadline| (deadline, cx.spawn(async move |this, cx| {
                cx.background_executor().timer(deadline.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    if this.shown.get() {
                        cx.notify();
                    }
                });
            })));
        }
        // Output in a terminal nobody sees doesn't redraw the window; it's
        // drawn fresh when shown again. Nor does output that changed nothing
        // on screen (an agent spinning its title).
        if self.shown.get() && self.grid.borrow_mut().vt.shows_change() {
            self.redraw_soon(cx);
        }
        self.count_soon(cx);
        // The bell rings from there too.
        if self.grid.borrow_mut().vt.take_bell() {
            cx.emit(TerminalEvent::Bell);
        }
        open
    }

    /// Output is drawn on a shared clock (~30 a second), so panes printing
    /// out of step share window frames; right after active input, at once.
    fn redraw_soon(&self, cx: &mut Context<Self>) {
        if self.typed_at.get().is_some_and(|t| t.elapsed() < Duration::from_millis(200)) {
            cx.notify();
            return;
        }
        let me = cx.entity().downgrade();
        let start = OUTPUT_CLOCK.with(|c| {
            let mut c = c.borrow_mut();
            if !c.iter().any(|w| w.entity_id() == me.entity_id()) {
                c.push(me);
            }
            c.len() == 1
        });
        if start {
            cx.spawn(async |_, cx| {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                cx.update(flush_output_clock);
            })
            .detach();
        }
    }

    /// Told by its window with every frame.
    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
    }

    /// It goes off the screen. A hidden pane cannot render its focus loss.
    pub fn blur(&mut self) {
        self.shown.set(false);
        self.set_focused(false);
    }

    /// Tells a program that asked (DEC 1004) whether the terminal has the keyboard.
    fn set_focused(&mut self, focused: bool) {
        if std::mem::replace(&mut self.was_focused, focused) != focused {
            let g = self.grid.borrow();
            let bytes = g.vt.encode_focus(focused);
            g.session.input(bytes);
        }
    }

    /// The cursor blinks for a while after a key or a click, then it stands: a window left alone draws nothing.
    fn blink(&mut self, active: bool, cx: &mut Context<Self>) {
        if !active || !self.grid.borrow().blinks {
            self.beat = None;
            self.grid.borrow_mut().light = 1.0;
            return;
        }
        let typed = self.typed_at.get();
        if self.beat.as_ref().is_some_and(|(since, _)| *since == typed) {
            return;
        }
        self.grid.borrow_mut().light = 1.0;
        let steps = FADE.len() - 1;
        let beat = cx.spawn(async move |this, cx| {
            if steps > 1 {
                cx.background_executor().timer(BLINK).await;
            }
            for n in 0..BLINKS * steps {
                cx.background_executor().timer(BLINK / steps as u32).await;
                let step = n % steps + 1;
                let light = FADE[if (n / steps) % 2 == 0 { step } else { steps - step }];
                let gone = this.update(cx, |this, cx| {
                    this.grid.borrow_mut().light = light;
                    cx.notify();
                });
                if gone.is_err() {
                    return;
                }
            }
        });
        self.beat = Some((typed, beat));
    }

    fn send(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.asked.take();
        self.typed_at.set(Some(Instant::now()));
        if bytes[0] != 0x1b || bytes.starts_with(b"\x1b[200~") {
            self.text_at.set(Some(Instant::now()));
        }
        let mut g = self.grid.borrow_mut();
        g.session.note_typed();
        g.vt.scroll_to_bottom();
        g.session.input(bytes);
    }

    /// Types text in, as the keyboard would.
    pub fn type_text(&self, text: &str) {
        self.send(text.as_bytes());
    }

    fn send_pointer_input(&self, g: &Grid, bytes: &[u8], interactive: bool) {
        if !bytes.is_empty() {
            if interactive {
                self.typed_at.set(Some(Instant::now()));
            }
            g.session.input(bytes);
        }
    }

    /// Antigravity's prompt, at the bottom of the screen, is really empty: nothing typed, only its own placeholder. Anything
    /// unclear is a no. (Text typed that starts like a placeholder must not count as one, so the cursor has to sit where the
    /// placeholder starts.)
    pub fn agy_prompt_empty(&self) -> bool {
        // The status stays "idle" a moment after a prompt is sent: Esc Esc to stop that turn must not open the panel too.
        if self.text_at.get().is_some_and(|t| t.elapsed() <= Duration::from_millis(1500)) {
            return false;
        }
        static PLACEHOLDER: std::sync::LazyLock<fancy_regex::Regex> =
            std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"^[A-Za-z][A-Za-z0-9 \-]* mode: .*\(shift\+tab to cycle\)$").expect("placeholder pattern"));
        let g = self.grid.borrow();
        let (cx_, cy) = g.vt.cursor_cell();
        let boxed = |c: char| matches!(c, '│' | '┃' | '|');
        for y in (0..g.vt.rows).rev().take(30) {
            let Some(cells) = g.vt.viewport_row(y) else { return false };
            let chars: Vec<char> = cells.iter().map(|c| if c.text.is_empty() { ' ' } else { c.text.chars().next().unwrap_or(' ') }).collect();
            let lead = chars.iter().take_while(|c| **c == ' ' || boxed(**c)).count();
            if !chars.get(lead).is_some_and(|c| ">❯›!→".contains(*c)) {
                continue;
            }
            // The bottom-most prompt line decides. Anything but ">" (bash mode: "!") is no.
            if chars[lead] != '>' || cy != y || usize::from(cx_) > lead + 2 {
                return false;
            }
            let mut rest: String = chars[lead + 1..].iter().collect();
            rest = rest.trim().to_owned();
            while rest.ends_with(boxed) {
                rest.pop();
                rest = rest.trim_end().to_owned();
            }
            return rest.is_empty() || PLACEHOLDER.is_match(&rest).unwrap_or(false);
        }
        false
    }

    /// An AI is the program in front here.
    pub fn ai_front(&self) -> bool {
        let pid = self.grid.borrow().session.pid();
        pid.zip(AI_IN_FRONT.get()).is_some_and(|(pid, probe)| probe(pid))
    }

    /// Claude, and no other AI, is the program in front here.
    pub fn claude_front(&self) -> bool {
        let pid = self.grid.borrow().session.pid();
        pid.and_then(|pid| proc::foreground_group(pid).filter(|g| *g != pid)).is_some_and(ais::is_claude)
    }

    /// An AI's full-screen view is in front: it follows the mouse, and its history is its own, not the terminal's.
    fn ai_view(&self) -> bool {
        self.grid.borrow().vt.mouse_tracking() && self.ai_front()
    }

    /// Clears the screen and the history, and has the program draw itself again.
    pub fn clear_buffer(&mut self, cx: &mut Context<Self>) {
        let mut g = self.grid.borrow_mut();
        g.vt.write(b"\x1b[3J");
        g.session.input(b"\x0c");
        drop(g);
        cx.notify();
    }

    /// Everything the terminal holds, its history too, as text.
    pub fn whole_text(&self) -> String {
        self.grid.borrow().vt.text()
    }

    pub fn text_rows(&self, from: u64, count: u64) -> vt::TextRows {
        self.grid.borrow().vt.text_rows(from, count)
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

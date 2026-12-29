//! A pane showing one core terminal: bytes in from the core, frames drawn
//! with GPUI, keys and mouse encoded by libghostty-vt and sent back.

// This and terminal/ are taken from Herdr (https://github.com/herdrdev/herdr-app, Apache-2.0, see vendor/LICENSE-HERDR) and changed for Orbiterm.

mod bidi;
mod clipboard;
mod font;
mod keys;
mod mouse;
mod paint;
mod scroll;
mod search;
mod select;
mod view;

pub use font::cell_size;
pub use scroll::{ScrollMetrics, ScrollTarget};
use bidi::*;
use font::*;
use keys::*;
use mouse::*;
use paint::*;
use scroll::*;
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

fn pad() -> (f32, f32) {
    let p = crate::settings::get().terminal_padding;
    let zoom = crate::settings::zoom();
    (p[0] * zoom, p[1] * zoom)
}

pub fn grid_size(bounds: Size<Pixels>, cell: Size<Pixels>) -> (u16, u16) {
    let (px_, py_) = pad();
    let cols = ((f32::from(bounds.width) - 2.0 * px_) / f32::from(cell.width)).floor().max(2.0) as u16;
    let rows = ((f32::from(bounds.height) - 2.0 * py_) / f32::from(cell.height)).floor().max(1.0) as u16;
    (cols, rows)
}

pub fn hsla(c: Rgb) -> Hsla {
    Rgba { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a: 1.0 }.into()
}

pub enum TerminalEvent {
    TitleChanged,
    SelectionChanged,
    /// The program rang the bell.
    Bell,
    /// The person typed or pasted: what was sent.
    Typed,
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
}

/// Whether the program in front of the shell with this pid is an AI (Claude, Codex, Antigravity...). The app knows which they
/// are; set once at launch. Without it none is.
static AI_IN_FRONT: std::sync::OnceLock<fn(i32) -> bool> = std::sync::OnceLock::new();

pub fn set_ai_probe(probe: fn(i32) -> bool) {
    let _ = AI_IN_FRONT.set(probe);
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
    /// The scroll thumb's grabbable lane from the last paint, in window
    /// coordinates (wider than the few px drawn).
    thumb: Option<Bounds<Pixels>>,
    track: Option<Bounds<Pixels>>,
    /// Each row's drawing, kept while the row is the same `Rc`, wherever it moved.
    painted: Vec<PaintedRow>,
    /// Font size, cell size, cell font, bold weight, loaded fonts, `font_ligatures`, and `terminal_rtl` used to draw.
    painted_with: (u32, Size<Pixels>, Font, u16, u64, bool, bool),
    /// The cursor drawn last blinks, and it is in its dark half now.
    blinks: bool,
    dark: bool,
}

pub struct TerminalView {
    /// The session's name, unique among the terminals.
    pub name: String,
    pub title: String,
    /// Its shell exited, with this code when there is one.
    pub ended: Option<Option<u32>>,
    /// A left-button selection drag is in progress.
    selecting: bool,
    /// That drag began with Shift+click on a selection: it moves the selection's end.
    extending: bool,
    published_selection: Option<vt::SelectionPositions>,
    /// A scroll thumb drag is: the px into the thumb it was grabbed at.
    scrollbar_grab: Option<f32>,
    selection_pointer: Point<Pixels>,
    selection_scroll: Option<Task<()>>,
    /// A drag that an AI's full-screen view has, held past the top or bottom edge: where the pointer is, and what turns the
    /// view under it meanwhile.
    edge_drag: Option<(Point<Pixels>, Task<()>)>,
    /// The terminal's folder, for links to relative paths.
    pub cwd: Option<PathBuf>,
    /// Antigravity is the AI running here (the app knows): its own keys then win over the app's (Ctrl+K).
    pub agy: bool,
    /// The link under the pointer while the link modifier is held.
    link: Option<links::Target>,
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
    /// Scrolled this gesture, in lines, toward the next whole one.
    scrolled: Point<f32>,
    /// Search UI and query belong to this terminal view, not the window. Each
    /// terminal in a tab therefore keeps its own query and match position.
    search_open: bool,
    /// Restore the last keyboard target when returning to this pane.
    search_keys: bool,
    search_query: String,
    search_input: Option<Entity<InputState>>,
    pending_search_nav: Option<bool>,
    search_task: Option<Task<()>>,
    _render_hold: Option<(Instant, Task<()>)>,
    _reader: Option<Task<()>>,
}

/// Half of the cursor's beat, and how many halves it goes on for (an even number: it ends shown).
const BLINK: Duration = Duration::from_millis(530);
const BLINKS: usize = 24;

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

impl Grid {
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
            title: String::new(),
            ended: None,
            selecting: false,
            extending: false,
            published_selection: None,
            scrollbar_grab: None,
            selection_pointer: Point::default(),
            selection_scroll: None,
            edge_drag: None,
            agy: false,
            cwd: Some(session.cwd()),
            link: None,
            right_click_to_program: false,
            grid: Rc::new(RefCell::new(Grid {
                vt,
                session,
                cell: size(px(9.0), px(18.0)),
                scale: 1.0,
                vt_cell: (9, 18),
                origin: Point::default(),
                buttons_down: Vec::new(),
                images: HashMap::new(),
                hover: None,
                link_spans: Vec::new(),
                marked: None,
                cursor_at: None,
                thumb: None,
                track: None,
                painted: Vec::new(),
                painted_with: (0, Size::default(), font(""), 0, 0, false, false),
                blinks: false,
                dark: false,
            })),
            focus: cx.focus_handle(),
            was_focused: false,
            shown: Cell::new(true),
            typed_at: Cell::new(None),
            ai_mouse: Cell::new(false),
            hover_cell: Cell::new((u16::MAX, u16::MAX)),
            text_at: Cell::new(None),
            beat: None,
            scrolled: point(0.0, 0.0),
            search_open: false,
            search_keys: false,
            search_query: String::new(),
            search_input: None,
            pending_search_nav: None,
            search_task: None,
            _render_hold: None,
            _reader: Some(reader),
        }
    }

    pub fn session(&self) -> Arc<Session> {
        self.grid.borrow().session.clone()
    }

    /// Takes the theme's colours, drawn or not.
    pub fn refresh_theme(&self) {
        self.grid.borrow_mut().vt.set_theme(vt::theme());
    }

    /// Its title as shown (see `shown_title`); news only when that changed.
    fn set_title(&mut self, title: &str, cx: &mut Context<Self>) {
        let shown = shown_title(title);
        if shown != self.title {
            self.title = shown.into_owned();
            cx.emit(TerminalEvent::TitleChanged);
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The focused terminal remains the action target while its local find
    /// input owns keyboard focus (notably for search, copy and paste commands).
    pub fn owns_keyboard_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || self.find_field_focused(window, cx)
    }

    pub fn focus_target(&self, cx: &App) -> FocusHandle {
        if self.search_open && self.search_keys
            && let Some(input) = &self.search_input
        {
            return input.read(cx).focus_handle(cx);
        }
        self.focus.clone()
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
        let title = {
            let mut g = self.grid.borrow_mut();
            for item in batch {
                match item {
                    Output::Data(bytes) => {
                        g.vt.allow_clipboard_write(crate::settings::get().clipboard_write);
                        g.vt.write(&bytes);
                        let [clipboard, primary] = g.vt.take_clipboard();
                        if let Some(text) = clipboard {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            copied = Some(text);
                        }
                        #[cfg(target_os = "linux")]
                        if let Some(text) = primary {
                            cx.write_to_primary(ClipboardItem::new_string(text));
                        }
                        #[cfg(not(target_os = "linux"))]
                        let _ = primary;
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
            g.vt.take_title()
        };
        if let Some(title) = title {
            self.set_title(&title, cx);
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
            self.grid.borrow_mut().dark = false;
            return;
        }
        let typed = self.typed_at.get();
        if self.beat.as_ref().is_some_and(|(since, _)| *since == typed) {
            return;
        }
        self.grid.borrow_mut().dark = false;
        let beat = cx.spawn(async move |this, cx| {
            for n in 0..BLINKS {
                cx.background_executor().timer(BLINK).await;
                let gone = this.update(cx, |this, cx| {
                    this.grid.borrow_mut().dark = n % 2 == 0;
                    cx.notify();
                });
                if gone.is_err() {
                    return;
                }
            }
        });
        self.beat = Some((typed, beat));
    }

    /// Sizes a terminal that isn't on screen as its pane would be (`AppWindow::fit_hidden_tabs`).
    pub fn fit(&self, cols: u16, rows: u16, cell: Size<Pixels>, scale: f32) {
        self.grid.borrow_mut().fit(cols, rows, cell, scale);
    }

    fn send(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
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

/// A title as it's shown: an agent's spinner in front of it (`\u{2733} Fix the
/// tests`, braille dots) is no part of it, nor braille dots after a short
/// prefix (`\u{03c0} \u{2839} task`). Herdr draws its own, and a title that
/// spins would redraw every mod that shows titles, 10 times a second.
pub(crate) fn shown_title(title: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    // Frames agents spin, not status icons (\u{2713} build stays): braille dots,
    // Claude Code's stars and its half circles.
    let spinner = |c: char| {
        matches!(c, '\u{2800}'..='\u{28ff}' | '\u{00b7}' | '\u{2722}' | '\u{2733}' | '\u{2736}' | '\u{273b}' | '\u{273d}' | '\u{25d0}'..='\u{25d3}')
    };
    let rest = title.trim_start_matches(|c: char| spinner(c) || c.is_whitespace());
    let led = title.len() - rest.len();
    if !rest.is_empty() && title[..led].chars().any(spinner) && title[..led].ends_with(char::is_whitespace) {
        return Cow::Borrowed(rest);
    }
    let braille = |w: &str| !w.is_empty() && w.chars().all(|c| matches!(c, '\u{2800}'..='\u{28ff}'));
    let mut words = title.splitn(3, ' ');
    match (words.next(), words.next()) {
        (Some(prefix), Some(frame)) if !prefix.is_empty() && prefix.chars().count() <= 3 && !braille(prefix) && braille(frame) => {
            match words.next().map(str::trim_start).filter(|r| !r.is_empty()) {
                Some(rest) => Cow::Owned(format!("{prefix} {rest}")),
                None => Cow::Borrowed(prefix),
            }
        }
        _ => Cow::Borrowed(title),
    }
}


impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

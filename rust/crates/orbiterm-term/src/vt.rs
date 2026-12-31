//! Herdr's view of a core terminal: libghostty-vt fed with the relayed bytes,
//! read back as frames to draw, and asked to encode keys and mouse input.

// This and vt/ are taken from Herdr (https://github.com/herdrdev/herdr-app, Apache-2.0, see vendor/LICENSE-HERDR) and changed for Orbiterm.

mod color;
mod frame;
mod input;
mod kitty;
mod links;
mod search;
mod select;
mod text;

pub use color::{Rgb, Theme, mix, theme};
pub use frame::{Cell, Cursor, CursorShape, Frame, Underline, show_link};
pub use kitty::Placement;
pub use links::{LinkHit, LinkScan};
pub use search::{Look, MOST, Needle, SearchSpan};
pub use select::{CellPosition, Select, SelectionPositions};
pub use text::{TextCell, TextRow, TextRows};
use color::*;
use frame::*;
use kitty::*;
use links::*;
use text::*;
use ghostty_sys::*;
use orbiterm_base::report::{Report, Word};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Holds what the terminal's callbacks write into; boxed so its address is stable.
struct Shared {
    state: GhosttyRenderState,
    captured_alt: bool,
    size: GhosttySizeReportSize,
    held_since: Option<Instant>,
    bell: bool,
    /// Replies the terminal writes back to the program (e.g. kitty graphics acks).
    replies: Vec<u8>,
    core_size_reports: bool,
    /// What the program copied (OSC 52) and nobody took yet.
    clipboard: Option<String>,
    /// What the program says it is doing (OSC 7501), and whether it said something since that was last taken.
    report: Report,
    reported: bool,
}

impl Shared {
    fn capture(&mut self, term: GhosttyTerminal) {
        if unsafe { ghostty_render_state_update(self.state, term) } == GHOSTTY_SUCCESS {
            self.captured_alt = active_screen_is_alt(term);
        }
    }
}

unsafe extern "C" fn on_write_pty(_t: GhosttyTerminal, userdata: *mut c_void, data: *const u8, len: usize) {
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    if !data.is_null() && len > 0 {
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        if !(shared.core_size_reports && bytes.starts_with(b"\x1b[48;") && bytes.ends_with(b"t")) {
            shared.replies.extend_from_slice(bytes);
        }
    }
}

const MAX_CLIPBOARD_BYTES: usize = 1 << 20;

unsafe extern "C" fn on_clipboard_write(_t: GhosttyTerminal, userdata: *mut c_void, request: *const GhosttyClipboardWrite) {
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    let request = unsafe { &*request };
    if request.size < std::mem::size_of::<GhosttyClipboardWrite>() {
        return;
    }
    if request.location != GHOSTTY_CLIPBOARD_LOCATION_STANDARD {
        return;
    }
    let text = if request.contents_len == 0 {
        ""
    } else {
        if request.contents_len != 1 || request.contents.is_null() {
            return;
        }
        let content = unsafe { &*request.contents };
        if content.mime.ptr.is_null() || content.data.len > MAX_CLIPBOARD_BYTES {
            return;
        }
        let mime = unsafe { std::slice::from_raw_parts(content.mime.ptr, content.mime.len) };
        if mime != b"text/plain" {
            return;
        }
        let bytes = if content.data.len == 0 {
            &[][..]
        } else if content.data.ptr.is_null() {
            return;
        } else {
            unsafe { std::slice::from_raw_parts(content.data.ptr, content.data.len) }
        };
        let Ok(text) = std::str::from_utf8(bytes) else { return };
        text
    };
    shared.clipboard = Some(text.to_owned());
    if let Some(reply) = request.reply {
        let result = GhosttyClipboardWriteReply {
            size: std::mem::size_of::<GhosttyClipboardWriteReply>(),
            result: GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS,
            remember: false,
        };
        unsafe { reply(request, &result) };
    }
}

pub struct Vt {
    term: GhosttyTerminal,
    /// All it keeps as lines of text, for a search: read again once something was printed.
    lines: Option<Vec<search::Line>>,
    /// What lights up on the screen while the find bar is open.
    lit: Option<Needle>,
    shared: Box<Shared>,
    rows_it: GhosttyRenderStateRowIterator,
    cells: GhosttyRenderStateRowCells,
    keys: GhosttyKeyEncoder,
    key_event: GhosttyKeyEvent,
    mouse: GhosttyMouseEncoder,
    mouse_event: GhosttyMouseEvent,
    last_mouse_report: Vec<u8>,
    pub cols: u16,
    pub rows: u16,
    theme: Theme,
    /// The cursor until a program picks its own, and whether it blinks.
    usual_cursor: Option<(CursorShape, bool)>,
    /// The built-in 256-color palette, which the theme's 16 colors override.
    base_palette: [GhosttyColorRgb; 256],
    /// Ghostty's own click/double-click/triple-click/drag selection logic.
    gesture: GhosttySelectionGesture,
    press: GhosttySelectionGestureEvent,
    drag: GhosttySelectionGestureEvent,
    release: GhosttySelectionGestureEvent,
    /// The cursor, the kitty images and the colors as last drawn: changes to
    /// them don't mark the render state dirty.
    drawn: (CursorKey, u64, u64),
    rendered_alt: bool,
    /// The rows read last frame by libghostty's row id, with their selection:
    /// one that isn't dirty is the same row and isn't read again.
    seen: HashMap<[u64; 2], (Rc<Vec<Cell>>, Option<(u16, u16)>)>,
    /// The width and colors they were read with: a change reads every row.
    seen_with: (u16, u64),
    placements_cache: RefCell<Option<Vec<Placement>>>,
    moved: bool,
    drawn_placements: Vec<Placement>,
    /// Whether the program wants win32 key events (Ghostty doesn't track it).
    pub win32: crate::win32_keys::Win32Input,
    /// Which of the Mac's Option keys are Alt, for the next key: the view knows.
    #[cfg(target_os = "macos")]
    pub option_as_alt: GhosttyOptionAsAlt,
}

/// Where a link shows: (viewport row, first column, last column) per row.
pub type Spans = Vec<(u16, u16, u16)>;

fn ok(r: GhosttyResult, what: &str) {
    assert!(r == GHOSTTY_SUCCESS, "{what} failed: {r}");
}

fn active_screen_is_alt(term: GhosttyTerminal) -> bool {
    let mut screen: GhosttyTerminalScreen = GHOSTTY_TERMINAL_SCREEN_PRIMARY;
    unsafe { ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &mut screen as *mut _ as *mut c_void) };
    screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE
}

unsafe extern "C" fn on_render_hold(term: GhosttyTerminal, userdata: *mut c_void, held: bool) {
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    if held {
        // Capture the finished frame the program wants on screen before it redraws.
        shared.capture(term);
        shared.held_since = Some(Instant::now());
    } else {
        shared.held_since = None;
    }
}

unsafe extern "C" fn on_size(_t: GhosttyTerminal, userdata: *mut c_void, out: *mut GhosttySizeReportSize) -> bool {
    let shared = unsafe { &*(userdata as *const Shared) };
    if shared.size.cell_width == 0 || shared.size.cell_height == 0 {
        return false;
    }
    unsafe { *out = shared.size };
    true
}

unsafe extern "C" fn on_bell(_t: GhosttyTerminal, userdata: *mut c_void) {
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    shared.bell = true;
}

unsafe extern "C" fn on_program_status(_t: GhosttyTerminal, userdata: *mut c_void, status: *const GhosttyTerminalProgramStatus) {
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    let status = unsafe { &*status };
    // SAFETY: the strings live as long as this call.
    let text = |s: &GhosttyString| if s.ptr.is_null() { String::new() } else { String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.ptr, s.len) }).into_owned() };
    let word = match status.state {
        GHOSTTY_PROGRAM_STATUS_STATE_IDLE => Some(Word::Idle),
        GHOSTTY_PROGRAM_STATUS_STATE_WORKING => Some(Word::Working),
        GHOSTTY_PROGRAM_STATUS_STATE_DONE => Some(Word::Done),
        GHOSTTY_PROGRAM_STATUS_STATE_BLOCKED => Some(Word::Blocked),
        GHOSTTY_PROGRAM_STATUS_STATE_ERROR => Some(Word::Error),
        GHOSTTY_PROGRAM_STATUS_STATE_CLEAR => None,
        _ => return,
    };
    let kind = match status.kind {
        GHOSTTY_PROGRAM_STATUS_KIND_PERMISSION => "permission",
        GHOSTTY_PROGRAM_STATUS_KIND_QUESTION => "question",
        GHOSTTY_PROGRAM_STATUS_KIND_AUTH => "auth",
        _ => "",
    };
    let note = Some(text(&status.message)).filter(|m| !m.is_empty()).or_else(|| (!kind.is_empty()).then(|| kind.to_owned()));
    shared.report.hear(&text(&status.id), word, note);
    shared.reported = true;
}

const SYNC_OUTPUT: GhosttyMode = 2026;
/// On from the start, as in Ghostty: VS16 makes ✍️ two cells wide and in color.
const GRAPHEME_CLUSTER: GhosttyMode = 2027;
const BRACKETED_PASTE: GhosttyMode = 2004;
const FOCUS_EVENTS: GhosttyMode = 1004;
const ALTERNATE_SCROLL: GhosttyMode = 1007;
const APPLICATION_CURSOR: GhosttyMode = 1;
const MAX_HOLD: Duration = Duration::from_millis(1000);
const SCROLLBACK_MAX_LINES: usize = 10_000;
// The lines are the limit, as in today's apps, up to about 400 columns; memory is only taken for what is there.
const SCROLLBACK_MAX_BYTES: usize = 40_000_000;
/// Units per pixel for selection gestures (see `select`).
const SUBPIXEL: f32 = 64.0;

/// What the terminal asks of the app and may do by itself: `shared` is where the answers are.
unsafe fn answer(term: GhosttyTerminal, shared: *const c_void) {
    unsafe {
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_USERDATA, shared);
        let hold: GhosttyTerminalRenderHoldFn = Some(on_render_hold);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_RENDER_HOLD, std::mem::transmute(hold));
        let bell: GhosttyTerminalBellFn = Some(on_bell);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_BELL, std::mem::transmute(bell));
        let size: GhosttyTerminalSizeFn = Some(on_size);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_SIZE, std::mem::transmute(size));
        let write: GhosttyTerminalWritePtyFn = Some(on_write_pty);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_WRITE_PTY, std::mem::transmute(write));
        let status: GhosttyTerminalProgramStatusFn = Some(on_program_status);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS, std::mem::transmute::<GhosttyTerminalProgramStatusFn, *const c_void>(status));
        let clipboard: GhosttyTerminalClipboardWriteFn = Some(on_clipboard_write);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE, std::mem::transmute::<GhosttyTerminalClipboardWriteFn, *const c_void>(clipboard));
        let max_clipboard: usize = MAX_CLIPBOARD_BYTES;
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE_MAX_BYTES, &max_clipboard as *const _ as *const c_void);
        // A window grown taller gets empty rows at the bottom on Windows, as ConPTY's own screen does: with lines brought back from
        // the history the two would lie rows apart, and what an AI draws in place would stay behind twice.
        let pull = !cfg!(windows);
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_RESIZE_PULL_SCROLLBACK, &pull as *const _ as *const c_void);
        // No read callback: programs can never read the local clipboard.
        let images: u64 = 128 << 20;
        ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT, &images as *const _ as *const c_void);
    }
}

impl Vt {
    pub fn new(cols: u16, rows: u16) -> Vt {
        unsafe {
            let mut term = std::ptr::null_mut();
            ok(ghostty_terminal_new(std::ptr::null(), &mut term, cols.max(1), rows.max(1)), "terminal_new");
            let cluster = GhosttyTerminalModeConfig { mode: GRAPHEME_CLUSTER, value: true };
            ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_MODE_DEFAULT, &cluster as *const _ as *const c_void);
            let mut state = std::ptr::null_mut();
            ok(ghostty_render_state_new(std::ptr::null(), &mut state), "render_state_new");
            let mut rows_it = std::ptr::null_mut();
            ok(ghostty_render_state_row_iterator_new(std::ptr::null(), &mut rows_it), "row_iterator_new");
            let mut cells = std::ptr::null_mut();
            ok(ghostty_render_state_row_cells_new(std::ptr::null(), &mut cells), "row_cells_new");
            let mut keys = std::ptr::null_mut();
            ok(ghostty_key_encoder_new(std::ptr::null(), &mut keys), "key_encoder_new");
            let mut key_event = std::ptr::null_mut();
            ok(ghostty_key_event_new(std::ptr::null(), &mut key_event), "key_event_new");
            let mut mouse = std::ptr::null_mut();
            ok(ghostty_mouse_encoder_new(std::ptr::null(), &mut mouse), "mouse_encoder_new");
            let mut mouse_event = std::ptr::null_mut();
            ok(ghostty_mouse_event_new(std::ptr::null(), &mut mouse_event), "mouse_event_new");

            install_png_decoder();
            let mut shared = Box::new(Shared { state, captured_alt: false, size: GhosttySizeReportSize { rows: rows.max(1), columns: cols.max(1), cell_width: 0, cell_height: 0 }, held_since: None, bell: false, replies: Vec::new(), core_size_reports: false, clipboard: None, report: Report::default(), reported: false });
            let ud = &mut *shared as *mut Shared as *const c_void;
            answer(term, ud);
            shared.capture(term);
            let mut colors = GhosttyRenderStateColors { size: std::mem::size_of::<GhosttyRenderStateColors>(), ..Default::default() };
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_COLORS, &mut colors as *mut _ as *mut c_void);

            ok(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &SCROLLBACK_MAX_BYTES as *const _ as *const c_void), "scrollback_max_bytes");
            ok(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &SCROLLBACK_MAX_LINES as *const _ as *const c_void), "scrollback_max_lines");

            let mut gesture = std::ptr::null_mut();
            ok(ghostty_selection_gesture_new(std::ptr::null(), &mut gesture), "selection_gesture_new");
            let ev = |t| {
                let mut e = std::ptr::null_mut();
                ok(ghostty_selection_gesture_event_new(std::ptr::null(), &mut e, t), "gesture_event_new");
                e
            };
            let (press, drag, release) = (
                ev(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_PRESS),
                ev(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_DRAG),
                ev(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_RELEASE),
            );
            let mut vt = Vt {
                term,
                lines: None,
                lit: None,
                shared,
                rows_it,
                cells,
                keys,
                key_event,
                mouse,
                last_mouse_report: Vec::new(),
                mouse_event,
                cols,
                rows,
                theme: theme(),
                usual_cursor: None,
                base_palette: colors.palette,
                gesture,
                press,
                drag,
                release,
                drawn: Default::default(),
                rendered_alt: false,
                seen: HashMap::new(),
                seen_with: (0, 0),
                placements_cache: RefCell::new(None),
                moved: false,
                drawn_placements: Vec::new(),
                win32: Default::default(),
                #[cfg(target_os = "macos")]
                option_as_alt: GHOSTTY_OPTION_AS_ALT_FALSE,
            };
            vt.apply_theme();
            vt.apply_cursor();
            vt
        }
    }

    /// Switches colors live.
    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.apply_theme();
            // Rows carry the theme's own colors too (the selection's).
            self.seen.clear();
        }
        self.apply_cursor();
    }

    /// The user's or the theme's cursor, once it is another than before.
    fn apply_cursor(&mut self) {
        let s = crate::settings::get();
        let usual = (s.cursor, s.cursor_blink);
        if self.usual_cursor.replace(usual) == Some(usual) {
            return;
        }
        let style = match usual.0 {
            CursorShape::Bar => GHOSTTY_TERMINAL_CURSOR_STYLE_BAR,
            CursorShape::Underline => GHOSTTY_TERMINAL_CURSOR_STYLE_UNDERLINE,
            _ => GHOSTTY_TERMINAL_CURSOR_STYLE_BLOCK,
        };
        unsafe {
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_STYLE, &style as *const _ as *const c_void);
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_BLINK, &usual.1 as *const _ as *const c_void);
            // The new default holds from the next reset on: this is one.
            let reset = b"\x1b[0 q";
            ghostty_terminal_vt_write(self.term, reset.as_ptr(), reset.len());
        }
    }

    fn apply_theme(&mut self) {
        let c = |rgb: Rgb| GhosttyColorRgb { r: rgb.0, g: rgb.1, b: rgb.2 };
        let t = &self.theme;
        let (fg, bg, cur) = (c(t.fg), c(t.bg), c(t.cursor));
        let mut palette = self.base_palette;
        for (i, rgb) in t.palette16.iter().enumerate() {
            palette[i] = c(*rgb);
        }
        unsafe {
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &fg as *const _ as *const c_void);
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &bg as *const _ as *const c_void);
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, &cur as *const _ as *const c_void);
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, &palette as *const _ as *const c_void);
        }
    }


    /// What the terminal wants to say back to the program since the last call.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.shared.replies)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.placements_cache.get_mut().take();
        self.win32.watch(bytes);
        self.lines = None;
        unsafe { ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) };
    }

    pub fn take_clipboard(&mut self) -> Option<String> {
        self.shared.clipboard.take()
    }

    /// What the program says it is doing, when it said something since this was last asked.
    pub fn take_report(&mut self) -> Option<Report> {
        std::mem::take(&mut self.shared.reported).then(|| self.shared.report.clone())
    }

    pub fn resize(&mut self, cols: u16, rows: u16, cell_w: u32, cell_h: u32) {
        if cols == 0 || rows == 0 {
            return;
        }
        self.placements_cache.get_mut().take();
        self.cols = cols;
        self.rows = rows;
        self.shared.size = GhosttySizeReportSize { rows, columns: cols, cell_width: cell_w.max(1), cell_height: cell_h.max(1) };
        self.lines = None;
        unsafe { ghostty_terminal_resize(self.term, cols, rows, cell_w.max(1), cell_h.max(1)) };
    }

    /// Whether the program rang the bell since this was last asked.
    pub fn take_bell(&mut self) -> bool {
        std::mem::take(&mut self.shared.bell)
    }

    pub fn kitty_keyboard_flags(&self) -> u8 {
        let mut flags = 0u8;
        unsafe { ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS, &mut flags as *mut _ as *mut c_void) };
        flags
    }

    /// Whether the program wants to hear of keys held and let go.
    pub fn reports_releases(&self) -> bool {
        self.kitty_keyboard_flags() & 2 != 0
    }

    fn get_bool(&self, data: GhosttyTerminalData) -> bool {
        let mut v = false;
        unsafe { ghostty_terminal_get(self.term, data, &mut v as *mut _ as *mut c_void) };
        v
    }

    fn mode(&self, mode: GhosttyMode) -> bool {
        let mut cfg = GhosttyTerminalModeConfig { mode, value: false };
        unsafe { ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_MODE, &mut cfg as *mut _ as *mut c_void) };
        cfg.value
    }

    pub fn mouse_tracking(&self) -> bool {
        self.get_bool(GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING)
    }

    /// A full-screen program that doesn't track the mouse gets the wheel as arrow keys, unless it turned that off.
    pub fn alternate_scroll(&self) -> bool {
        self.mode(ALTERNATE_SCROLL)
    }

    /// The arrows are an application's own (DECCKM): it takes the page keys too.
    pub fn application_cursor(&self) -> bool {
        self.mode(APPLICATION_CURSOR)
    }

    pub fn alt_screen(&self) -> bool {
        active_screen_is_alt(self.term)
    }

    pub fn scroll_viewport(&mut self, delta: isize) {
        let mut s = GhosttyTerminalScrollViewport { tag: GHOSTTY_SCROLL_VIEWPORT_DELTA, ..Default::default() };
        s.value.delta = delta;
        self.move_viewport(s);
    }

    /// Scrolls so `row` (from the scrollback's top) is the first visible row.
    pub fn scroll_to_row(&mut self, row: usize) {
        let mut s = GhosttyTerminalScrollViewport { tag: GHOSTTY_SCROLL_VIEWPORT_ROW, ..Default::default() };
        s.value.row = row;
        self.move_viewport(s);
    }

    /// What a scrollbar needs: the scrollable area's total rows, the viewport's
    /// offset into it, and the viewport's length.
    pub fn scrollbar(&self) -> GhosttyTerminalScrollbar {
        let mut sb = GhosttyTerminalScrollbar::default();
        unsafe { ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &mut sb as *mut _ as *mut c_void) };
        sb
    }

    pub fn scroll_to_bottom(&mut self) {
        self.move_viewport(GhosttyTerminalScrollViewport { tag: GHOSTTY_SCROLL_VIEWPORT_BOTTOM, ..Default::default() });
    }

    pub fn scroll_to_top(&mut self) {
        self.move_viewport(GhosttyTerminalScrollViewport { tag: GHOSTTY_SCROLL_VIEWPORT_TOP, ..Default::default() });
    }

    fn move_viewport(&mut self, to: GhosttyTerminalScrollViewport) {
        self.placements_cache.get_mut().take();
        let before = self.scrollbar().offset;
        unsafe { ghostty_terminal_scroll_viewport(self.term, to) };
        self.moved |= self.scrollbar().offset != before;
    }

    /// Whether the person has moved the view (not the program's output) since this was asked last.
    pub fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }
}

impl Drop for Vt {
    fn drop(&mut self) {
        unsafe {
            ghostty_selection_gesture_event_free(self.press);
            ghostty_selection_gesture_event_free(self.drag);
            ghostty_selection_gesture_event_free(self.release);
            ghostty_selection_gesture_free(self.gesture, self.term);
            ghostty_mouse_event_free(self.mouse_event);
            ghostty_mouse_encoder_free(self.mouse);
            ghostty_key_event_free(self.key_event);
            ghostty_key_encoder_free(self.keys);
            ghostty_render_state_row_cells_free(self.cells);
            ghostty_render_state_row_iterator_free(self.rows_it);
            ghostty_terminal_free(self.term);
            ghostty_render_state_free(self.shared.state);
        }
    }
}

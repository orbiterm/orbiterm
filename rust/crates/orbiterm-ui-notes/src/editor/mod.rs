//! The note editor: a GPUI element of our own over the note's document. It keeps the blocks it draws (a copy of the
//! document's list), asks the library to change the document, and lays out only the blocks that are on the screen.
//!
//! `edit` changes the text, `moves` takes the caret about, `mouse` and `keys` say what the user did, `draw` paints.

mod clip;
pub(crate) mod draw;
mod edit;
mod files;
mod keys;
mod links;
mod marks;
mod mouse;
mod moves;
pub(crate) mod others;
mod rules;
pub mod shape;
mod slash;

use crate::state;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Copy, Cut, Paste, SelectAll};
pub(crate) use orbiterm_base::json::text as str_in;
use orbiterm_notes::document::Block;
use orbiterm_notes::library::Library;
use orbiterm_notes::util::len16;
use serde_json::Value;
use shape::Shaped;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

pub use files::say_for;
pub use slash::Cmd;

/// The text size of the page in CSS pixels, and the others in proportion.
pub const FONT: f32 = 13.0;

/// A place in the note: a block's number and a letter's place in its text (UTF-16 units).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub b: usize,
    pub at: usize,
}

/// What a block of this kind is made of, in CSS pixels times the text's scale.
#[derive(Clone, Copy)]
pub struct Geom {
    pub top: f32,
    pub bottom: f32,
    pub pad_t: f32,
    pub pad_b: f32,
    /// Where the text starts, from the block's left edge.
    pub x: f32,
    pub right: f32,
    pub font_px: f32,
    pub line_h: f32,
    pub bold: bool,
    pub mono: bool,
    pub fixed: Option<f32>,
    /// The place of a to-do's box, a bullet or a number: a little taller than a line, which is whole points (as WebKit has it).
    pub mark: f32,
}

/// A step of indent.
pub(crate) const STEP: f32 = 20.0;

/// A box floating over the note with its top left at `at`. GPUI puts such a box on whole points; the rest is room over it.
fn floating(at: Point<Pixels>, margin: Pixels, child: impl IntoElement) -> AnyElement {
    let whole = at.y.floor();
    deferred(anchored().position(point(at.x, whole)).snap_to_window_with_margin(margin).child(div().pt(at.y - whole).child(child))).with_priority(2).into_any_element()
}

pub fn geom(b: &Block, u: f32, first: bool) -> Geom {
    let ind = b.indent as f32 * STEP * u;
    let mut g = Geom { top: 0.0, bottom: 0.0, pad_t: 0.0, pad_b: 0.0, x: ind, right: 0.0, font_px: FONT * u, line_h: (FONT * 1.5 * u).floor(), bold: false, mono: false, fixed: None, mark: 0.0 };
    let mut heading = |size: f32, top: f32, bottom: f32| {
        g.top = top * u;
        g.bottom = bottom * u;
        g.font_px = FONT * size * u;
        g.line_h = (g.font_px * 1.3).floor();
        g.bold = true;
        g.x = 0.0;
    };
    match b.kind.as_str() {
        "h1" => heading(1.875, 10.0, 2.0),
        "h2" => heading(1.5, 8.0, 1.0),
        "h3" => heading(1.25, 6.0, 0.0),
        "todo" | "bullet" | "num" => {
            g.x += (if b.kind == "num" { 24.0 } else { 20.0 }) * u;
            g.mark = FONT * 1.5 * u;
        }
        "quote" => g.x = 13.0 * u,
        "code" => {
            g.top = 4.0 * u;
            g.bottom = 4.0 * u;
            g.pad_t = 8.0 * u;
            g.pad_b = 8.0 * u;
            g.x = 11.0 * u;
            g.right = 11.0 * u;
            g.font_px = FONT * 0.85 * u;
            g.line_h = (g.font_px * 1.5).floor();
            g.mono = true;
        }
        "divider" => g.fixed = Some(19.0 * u),
        // Until it is drawn, which says how tall it is.
        "file" => g.fixed = Some(if files::is_picture(b) { 260.0 * u } else { 61.0 * u }),
        k if !orbiterm_notes::document::is_known(k) => g.fixed = Some((FONT * 0.9 * 1.5 * u).floor() + 12.0 * u + 2.0),
        _ => {}
    }
    if first {
        g.top = 0.0;
    }
    g
}

pub enum EditorEvent {
    /// The text or the order of the blocks changed by this editor: the name follows the first line.
    Edited,
    /// The caret moved: a shared note tells the others.
    Caret,
    /// Something to tell the user.
    Say(String),
    /// Escape in the editor: the page gives the keyboard back.
    Leave,
}

/// The caret and the far end of a selection as places that stay with their letters, as of the last time they moved: what somebody
/// else writes in the block (before them, after them, or both at once) leaves them where the letters are.
pub(crate) struct Held {
    caret: Pos,
    anchor: Option<Pos>,
    at: Value,
    from: Option<Value>,
}

/// What the pressed button is doing.
pub(crate) enum Drag {
    /// Selecting text, from the place it began at.
    Text { from: Pos },
    /// Selecting whole blocks, from the one it began on.
    Blocks { from: usize },
    /// Pressed under the last block; `slid` once it moved.
    Below { at: Point<Pixels>, slid: bool },
    /// Moving a block and what is indented under it (`unit`, end excluded) to `slot`: the block of the others it lands before.
    Grip { unit: (usize, usize), at: Point<Pixels>, slot: Option<usize> },
    Todo(usize),
}

pub struct NoteEditor {
    pub(crate) lib: Arc<Library>,
    pub(crate) id: String,
    pub(crate) blocks: Vec<Block>,
    index: HashMap<String, usize>,
    /// The number each numbered block carries.
    numbers: Vec<u32>,
    pub(crate) cache: HashMap<String, Rc<Shaped>>,
    /// How tall each block is, and whether that was measured (else it is a guess).
    heights: Vec<(f32, bool)>,
    tops: Vec<f32>,
    tops_dirty: bool,
    pub caret: Pos,
    pub anchor: Option<Pos>,
    held: Option<Held>,
    /// Whole blocks selected (first and last), as they light up.
    pub bsel: Option<(usize, usize)>,
    /// The block a first ⌘A selected the text of: the next one takes every block.
    first_a: Option<usize>,
    pub(crate) focus: FocusHandle,
    /// The window is behind another app's, or another window: nothing hidden is shown.
    away: bool,
    /// Where the page is scrolled to, and where it was when the editor last put it there or saw it.
    scroll: ScrollHandle,
    seen_at: f32,
    /// How far fingers have pulled the page past its end.
    stretch: f32,
    /// What the scroll bar takes of the page's width.
    bar_room: f32,
    /// Shows the caret once the page knows its size.
    show_caret: bool,
    pub(crate) area: Bounds<Pixels>,
    pub(crate) width: f32,
    unit: f32,
    pub(crate) pad: (f32, f32, f32, f32),
    pub(crate) marked: Option<Range<usize>>,
    pub(crate) goal_x: Option<f32>,
    pub(crate) slash: Option<slash::Slash>,
    pub(crate) link: Option<links::LinkInput>,
    /// The box under a link is put away until the caret moves again (a scroll).
    pub(crate) link_off: bool,
    pub(crate) link_down: Option<mouse::LinkPress>,
    pub(crate) drag: Option<Drag>,
    /// Scrolls while the pointer is held past the page's edge.
    pub(crate) edge: Option<Task<()>>,
    pub(crate) pointer: Point<Pixels>,
    pub(crate) remote: Vec<others::Remote>,
    /// Where each of the others is drawn (x, top, end; or the bar at the left), and whose name the pointer brings back.
    others_at: Vec<(u64, (f32, f32, f32, bool))>,
    /// The name tag of the one the pointer is on: it counts as theirs, so the pointer can go up onto it.
    other_tag: Option<Bounds<Pixels>>,
    other_on: Option<u64>,
    names: Option<Task<()>>,
    pub(crate) vis: Vec<(usize, f32, Rc<Shaped>)>,
    pub(crate) hover: Option<usize>,
    pub(crate) capsule: Option<clip::Capsule>,
    pub(crate) menu: Option<(Entity<orbiterm_ui::menu::Menu>, Subscription)>,
    pub(crate) pictures: HashMap<String, files::Picture>,
    /// What this computer is doing with a file, by its SHA-256.
    pub(crate) file_state: HashMap<String, files::FileState>,
    pub(crate) uploading: bool,
    pub(crate) have: HashMap<String, bool>,
    /// The server's names of the files fetched from it.
    names_served: HashMap<String, String>,
    /// The files on the server the blocks name, and who added each.
    seen_files: HashMap<String, String>,
    /// The blocks an AI changed last: marked until the change is kept or undone.
    pub(crate) marks: Option<others::AiMarks>,
    pub(crate) family: SharedString,
    /// Somebody else has the note too: then it is written in the same font for everybody.
    shared: bool,
    pub(crate) mono: SharedString,
    /// The note can't be written in now: it is in a window of its own, or a shared note has not arrived.
    pub read_only: bool,
    /// A shared note's text isn't here yet.
    pub waiting: bool,
    pub(crate) typed_at: Option<std::time::Instant>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for NoteEditor {}

impl Focusable for NoteEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for NoteEditor {
    fn drop(&mut self) {
        // The same note may be on another page of this app (the dashboard's, its own window).
        if crate::state::let_go(&self.id) {
            self.lib.close_doc(&self.id);
        }
    }
}

impl NoteEditor {
    pub fn new(id: &str, window_note: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lib = state::library(cx).expect("the notes are open");
        crate::state::hold(id);
        let focus = cx.focus_handle();
        let mut subs = vec![
            cx.on_blur(&focus, window, |this, _, cx| this.blurred(cx)),
            cx.on_focus(&focus, window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                this.away = !window.is_window_active();
                if this.away {
                    this.capsule = None;
                }
                cx.notify();
            }),
        ];
        // The note changed under us (an AI, another window, the line): drawn again.
        if let Some(notes) = state::global(cx) {
            subs.push(cx.subscribe(&notes, |this, _, ev: &state::NotesEvent, cx| {
                if matches!(ev, state::NotesEvent::Changed(id) if *id == this.id) {
                    this.changed_outside(cx);
                }
            }));
        }
        let mut me = NoteEditor {
            lib,
            id: id.to_owned(),
            blocks: Vec::new(),
            index: HashMap::new(),
            numbers: Vec::new(),
            cache: HashMap::new(),
            heights: Vec::new(),
            tops: vec![0.0],
            tops_dirty: false,
            caret: Pos::default(),
            held: None,
            anchor: None,
            bsel: None,
            first_a: None,
            focus,
            away: false,
            scroll: ScrollHandle::new(),
            seen_at: 0.0,
            stretch: 0.0,
            bar_room: 0.0,
            show_caret: false,
            area: Bounds::default(),
            width: 0.0,
            unit: Self::unit(window),
            pad: if window_note { (12.0, 18.0, 32.0, 32.0) } else { (8.0, 12.0, 28.0, 28.0) },
            marked: None,
            goal_x: None,
            slash: None,
            link: None,
            link_off: false,
            link_down: None,
            drag: None,
            edge: None,
            pointer: Point::default(),
            remote: Vec::new(),
            others_at: Vec::new(),
            other_tag: None,
            other_on: None,
            names: None,
            vis: Vec::new(),
            hover: None,
            capsule: None,
            menu: None,
            pictures: HashMap::new(),
            file_state: HashMap::new(),
            uploading: false,
            have: HashMap::new(),
            names_served: HashMap::new(),
            seen_files: HashMap::new(),
            marks: None,
            family: crate::ink::family(false),
            shared: false,
            mono: orbiterm_ui::mono(),
            read_only: false,
            waiting: false,
            typed_at: None,
            _subs: subs,
        };
        me.reload();
        me.go_to_end();
        me.files_changed(cx);
        cx.on_release(|me, cx| {
            for image in me.pictures.drain().filter_map(|(_, p)| p) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        me
    }

    /// The note the editor shows.
    pub fn note_id(&self) -> &str {
        &self.id
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// The Edit menu's Copy, Cut, Paste and Select All, while the text has the keys and not the link box.
    fn edit_menu(&mut self, act: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        match () {
            _ if act.partial_eq(&Cut) => self.copy(true, window, cx),
            _ if act.partial_eq(&Paste) => self.paste(window, cx),
            _ if act.partial_eq(&SelectAll) => self.select_all(window, cx),
            _ => self.copy(false, window, cx),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// Whether the note can be written in.
    pub fn locked(&self) -> bool {
        self.read_only || self.waiting
    }

    fn blurred(&mut self, cx: &mut Context<Self>) {
        self.slash = None;
        self.capsule = None;
        self.marked = None;
        cx.notify();
    }

    fn go_to_end(&mut self) {
        if let Some(b) = self.blocks.iter().rposition(Block::has_text) {
            self.caret = Pos { b, at: len16(&self.blocks[b].text) };
        }
    }

    /// Reads the blocks again from the document. The caret and the selection stay in their blocks.
    pub fn reload(&mut self) {
        let held = self.held.take().filter(|h| h.caret == self.caret && h.anchor == self.anchor);
        let (list, waiting) = self.lib.with_doc(&self.id, |d| (d.list(), d.waiting())).unwrap_or_default();
        let was = std::mem::replace(&mut self.blocks, list);
        self.waiting = waiting;
        if self.waiting {
            // The last copy this computer kept, to read until the note arrives.
            let kept = self.lib.blocks(&self.id).unwrap_or_default();
            self.blocks = orbiterm_notes::document::live_of(&kept);
        }
        if self.blocks.is_empty() {
            self.blocks.push(Block::new("p", ""));
        }
        let old = std::mem::take(&mut self.index);
        self.index = self.blocks.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
        self.cache.retain(|k, _| self.index.contains_key(k));
        let u = self.unit;
        let heights = std::mem::take(&mut self.heights);
        self.heights = (0..self.blocks.len())
            .map(|i| match old.get(&self.blocks[i].id).filter(|j| was[**j].kind == self.blocks[i].kind) {
                Some(j) => heights[*j],
                None => (self.guess(i, u), false),
            })
            .collect();
        self.count_numbers();
        self.tops_dirty = true;
        let last = self.blocks.len() - 1;
        // A place keeps its letter when somebody else writes before it in the same block.
        let follow = |p: Pos| {
            let old = was.get(p.b);
            let Some(b) = old.and_then(|b| self.index.get(&b.id).copied()) else {
                let b = p.b.min(last);
                return Pos { b, at: p.at.min(len16(&self.blocks[b].text)) };
            };
            let (before, now) = (&was[p.b].text, &self.blocks[b].text);
            let at = if before == now {
                p.at
            } else {
                let (at, del, ins) = orbiterm_notes::document::diff_text(before, now, None);
                match p.at {
                    x if x <= at => x,
                    x if x >= at + del => x - del + len16(&ins),
                    _ => at + len16(&ins),
                }
            };
            Pos { b, at: at.min(len16(now)) }
        };
        // The places the caret and the anchor were held at, where the letters are now; else the change is read from the text.
        let sticky = held.and_then(|h| self.lib.with_doc(&self.id, |d| Some((d.abs_pos(&h.at)?, match &h.from { Some(f) => Some(d.abs_pos(f)?), None => None }))).flatten());
        let place = |(id, at): (String, usize)| self.index.get(&id).map(|b| Pos { b: *b, at: at.min(len16(&self.blocks[*b].text)) });
        let held_at = sticky.and_then(|(c, a)| Some((place(c)?, a.map(place).map_or(Some(None), |p| p.map(Some))?)));
        let (caret, anchor) = held_at.unwrap_or_else(|| (follow(self.caret), self.anchor.map(follow)));
        let marked = self.marked.clone().map(|m| follow(Pos { b: self.caret.b, at: m.start }).at..follow(Pos { b: self.caret.b, at: m.end }).at);
        let bsel = self.bsel.map(|(a, z)| (follow(Pos { b: a, at: 0 }).b, follow(Pos { b: z, at: 0 }).b)).map(|(a, z)| (a.min(z), a.max(z)));
        (self.caret, self.anchor, self.bsel, self.marked) = (caret, anchor, bsel, marked);
        self.hold();
    }

    /// Takes note of where the caret and the anchor are, for the next change that comes from outside.
    pub(crate) fn hold(&mut self) {
        let (caret, anchor) = (self.caret, self.anchor);
        self.held = if self.waiting {
            None
        } else {
            let at = |d: &orbiterm_notes::document::NoteDoc, p: Pos| d.rel_pos(&self.blocks.get(p.b)?.id, p.at, true);
            self.lib.with_doc(&self.id, |d| Some(Held { caret, anchor, at: at(d, caret)?, from: match anchor { Some(a) => Some(at(d, a)?), None => None } })).flatten()
        };
    }

    /// The caret moved: held, and a shared note tells the others.
    pub(crate) fn caret_moved(&mut self, cx: &mut Context<Self>) {
        self.hold();
        cx.emit(EditorEvent::Caret);
    }

    /// The numbers of the numbered blocks, each level counting for itself (as the note's text has them).
    fn count_numbers(&mut self) {
        let mut at: Vec<u32> = Vec::new();
        self.numbers = self
            .blocks
            .iter()
            .map(|b| {
                let ind = b.indent as usize;
                if b.kind == "num" {
                    at.resize(ind + 1, 0);
                    at[ind] += 1;
                    at[ind]
                } else {
                    at.truncate(if b.is_list() { ind } else { 0 });
                    0
                }
            })
            .collect();
    }

    /// One block read again after a change of its text only.
    fn reload_block(&mut self, i: usize) {
        let id = self.blocks[i].id.clone();
        if let Some(Some(b)) = self.lib.with_doc(&self.id, |d| d.block(&id)) {
            self.blocks[i] = b;
        }
    }

    fn changed_outside(&mut self, cx: &mut Context<Self>) {
        self.reload();
        self.place_others();
        self.files_changed(cx);
        self.upload_pending(cx);
        cx.notify();
    }

    // ---------- where things are ----------

    /// How big a CSS pixel of the page is: the app's text size setting comes in through the window's own.
    pub(crate) fn unit(window: &Window) -> f32 {
        f32::from(window.rem_size()) / orbiterm_ui::TEXT
    }

    fn guess(&self, i: usize, u: f32) -> f32 {
        let b = &self.blocks[i];
        let g = geom(b, u, i == 0);
        if let Some(h) = g.fixed {
            return g.top + h + g.bottom;
        }
        let avail = (self.width - g.x - g.right).max(40.0);
        let per = (g.font_px * 0.52).max(1.0);
        let rows: f32 = b.text.split('\n').map(|l| (l.len() as f32 * per / avail).ceil().max(1.0)).sum();
        g.top + g.pad_t + (rows * g.line_h).max(g.mark) + g.pad_b + g.bottom
    }

    fn guess_all(&mut self) {
        self.cache.clear();
        self.heights = (0..self.blocks.len()).map(|i| (self.guess(i, self.unit), false)).collect();
        self.tops_dirty = true;
    }

    pub(crate) fn height_of(&self, i: usize) -> f32 {
        self.heights[i].0
    }

    pub(crate) fn set_height(&mut self, i: usize, h: f32) {
        if (self.heights[i].0 - h).abs() > 0.01 {
            self.tops_dirty = true;
        }
        self.heights[i] = (h, true);
    }

    pub(crate) fn rebuild_tops(&mut self) {
        if !self.tops_dirty && self.tops.len() == self.blocks.len() + 1 {
            return;
        }
        let mut y = 0.0;
        let mut below = 0.0_f32;
        self.tops.clear();
        for (i, (h, _)) in self.heights.iter().enumerate() {
            // Neighbouring blocks' margins fold into the larger one, as boxes in a page do.
            let g = geom(&self.blocks[i], self.unit, i == 0);
            y -= below.min(g.top);
            self.tops.push(y);
            y += h;
            below = g.bottom;
        }
        self.tops.push(y);
        self.tops_dirty = false;
    }

    pub(crate) fn total(&self) -> f32 {
        *self.tops.last().unwrap_or(&0.0)
    }

    pub(crate) fn block_at_y(&self, y: f32) -> usize {
        self.tops.partition_point(|t| *t <= y).saturating_sub(1).min(self.blocks.len().saturating_sub(1))
    }

    /// The part of a block the selection holds (a caret is `(at, at)`).
    fn part_in(&self, i: usize) -> Option<(usize, usize)> {
        if self.bsel.is_some() {
            return None;
        }
        match self.selection() {
            None => (self.caret.b == i).then_some((self.caret.at, self.caret.at)),
            Some((a, z)) => (i >= a.b && i <= z.b).then(|| (if i == a.b { a.at } else { 0 }, if i == z.b { z.at } else { len16(&self.blocks[i].text) })),
        }
    }

    /// The text of a block as drawn, shaped now when it isn't yet.
    pub(crate) fn shaped(&mut self, i: usize, window: &mut Window) -> Rc<Shaped> {
        let b = &self.blocks[i];
        let g = geom(b, self.unit, i == 0);
        // What is hidden shows only while the note is being written in.
        let open = if self.focus.is_focused(window) && !self.away { self.part_in(i) } else { None };
        let mut color = self.color_of(b);
        if matches!(self.drag, Some(Drag::Grip { unit: (a, z), slot: Some(_), .. }) if i >= a && i < z) {
            color.a *= 0.4;
        }
        color.a *= self.risen(i);
        let look = shape::Look {
            width: (self.width - g.x - g.right).max(20.0),
            font_px: g.font_px,
            line_h: g.line_h,
            color,
            bold: g.bold,
            mono: g.mono,
            open,
            done: b.kind == "todo" && b.checked,
            unit: self.unit,
        };
        let key = shape::key_of(b, &look, &g);
        if let Some(s) = self.cache.get(&b.id).filter(|s| s.key == key) {
            return s.clone();
        }
        let family = if g.mono { crate::ink::code_family(self.shared) } else { self.family.clone() };
        let s = Rc::new(Shaped::build(window, b, &look, key, &family));
        if g.fixed.is_none() {
            // An empty block has the height its line is written with (`min-height`), a little more than whole points.
            let least = if b.text.is_empty() { g.font_px * if g.bold { 1.3 } else { 1.5 } } else { g.mark };
            self.set_height(i, g.top + g.pad_t + s.height.max(least) + g.pad_b + g.bottom);
        }
        // Only what is near the screen is worth keeping.
        if self.cache.len() > 600 {
            self.cache.clear();
        }
        self.cache.insert(self.blocks[i].id.clone(), s.clone());
        s
    }

    fn color_of(&self, b: &Block) -> Hsla {
        crate::ink::words(b)
    }

    /// The caret's place: x from the page's left, y from the note's top, and how tall its line is.
    pub(crate) fn place_of(&mut self, p: Pos, window: &mut Window) -> (f32, f32, f32) {
        let s = self.shaped(p.b, window);
        self.rebuild_tops();
        let b = &self.blocks[p.b];
        let g = geom(b, self.unit, p.b == 0);
        let (x, y) = s.point_for(&b.text, p.at);
        (g.x + x, self.tops[p.b] + g.top + g.pad_t + y, s.line_h)
    }

    /// A place of the page (`place_of`'s x and y) on the window.
    pub(crate) fn on_window(&self, x: f32, y: f32) -> Point<Pixels> {
        point(self.area.origin.x + px(self.pad.3 * self.unit + x), self.area.origin.y + px(self.pad.0 * self.unit + y - self.view_top()))
    }

    /// How much of the note is in view.
    fn view_h(&self) -> f32 {
        f32::from(self.area.size.height)
    }

    /// Room under the last line: more while the AI's bar lies there.
    pub(crate) fn set_foot(&mut self, bar: bool, cx: &mut Context<Self>) {
        let foot = if bar { 56.0 } else { self.pad.3 };
        if self.pad.2 != foot {
            self.pad.2 = foot;
            cx.notify();
        }
    }

    /// How tall the page is, with the room around it.
    fn page_h(&self) -> f32 {
        self.total() + (self.pad.0 + self.pad.2) * self.unit
    }

    fn scroll_y(&self) -> f32 {
        -f32::from(self.scroll.offset().y)
    }

    /// The place of the page that is drawn at the upper edge.
    fn view_top(&self) -> f32 {
        self.scroll_y() - self.stretch
    }

    fn scroll_to(&mut self, y: f32) {
        self.seen_at = y.clamp(0.0, (self.page_h() - self.view_h()).max(0.0));
        self.scroll.set_offset(point(px(0.0), px(-self.seen_at)));
    }

    /// Scrolls so the caret is in view.
    pub(crate) fn reveal(&mut self, window: &mut Window) {
        let h = self.view_h();
        if h <= 0.0 {
            self.show_caret = true;
            return;
        }
        let (_, y, lh) = self.place_of(self.caret, window);
        let top = y + self.pad.0 * self.unit;
        if top < self.scroll_y() + lh * 0.25 {
            self.scroll_to(top - lh * 0.25);
        } else if top + lh * 1.25 > self.scroll_y() + h {
            self.scroll_to(top + lh * 1.25 - h);
        }
    }

    /// Takes the page to where a block is in the middle of it; the caret stays where it is.
    fn glide_to(&mut self, b: usize, window: &mut Window, cx: &mut Context<Self>) {
        // What lies on the way is measured first: the page doesn't get longer or shorter under it then.
        let from = self.block_at_y(self.scroll_y());
        for i in from.min(b)..=from.max(b) {
            self.shaped(i, window);
        }
        self.rebuild_tops();
        let g = geom(&self.blocks[b], self.unit, b == 0);
        let middle = self.pad.0 * self.unit + self.tops[b] + (g.top + self.height_of(b) - g.bottom) / 2.0;
        self.scroll.glide(point(px(0.0), px(self.view_h() / 2.0 - middle)), cx);
    }

    // ---------- the selection ----------

    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor.filter(|a| *a != self.caret)?;
        Some((a.min(self.caret), a.max(self.caret)))
    }

    /// The selection when it runs from one block into another.
    pub(crate) fn across(&self) -> Option<(Pos, Pos)> {
        self.selection().filter(|(a, z)| a.b != z.b)
    }

    fn clear_selection(&mut self) {
        self.anchor = None;
        self.bsel = None;
        self.first_a = None;
    }

    pub(crate) fn set_caret(&mut self, p: Pos, extend: bool) {
        self.anchor = if extend { self.anchor.or(Some(self.caret)) } else { None };
        self.bsel = None;
        self.caret = p;
        self.first_a = None;
        self.link_off = false;
    }

    /// What a press on the box of the to-do under the pointer does.
    fn box_tip(&self) -> Option<AnyElement> {
        let i = self.hover.filter(|_| self.drag.is_none() && !self.locked())?;
        let b = self.blocks.get(i).filter(|b| b.kind == "todo")?;
        let g = geom(b, self.unit, i == 0);
        let at = self.on_window(b.indent as f32 * STEP * self.unit, *self.tops.get(i)? + g.top) - self.area.origin;
        let tip = orbiterm_base::t(if b.checked { "notes.todo.untick" } else { "notes.todo.tick" });
        Some(div().id("note-box").absolute().left(at.x).top(at.y).w(px(16.0 * self.unit)).h(px(g.mark)).tooltip(orbiterm_ui::tip(tip)).into_any_element())
    }

    /// Nothing written: one empty line.
    pub fn is_blank(&self) -> bool {
        self.blocks.len() == 1 && self.blocks[0].kind == "p" && self.blocks[0].text.is_empty()
    }

    /// The first line with text, as the note is called by it.
    pub fn title(&self) -> String {
        orbiterm_notes::note::title_of(&self.blocks)
    }
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let u = Self::unit(window);
        if (u - self.unit).abs() > 0.001 {
            self.unit = u;
            self.guess_all();
        }
        self.shared = !self.shared_id().is_empty();
        let family = crate::ink::family(self.shared);
        if family != self.family {
            // Another theme, or the note is shared now: every line is as long as the font makes it.
            self.family = family;
            self.cache.clear();
            self.guess_all();
        }
        if (self.scroll_y() - self.seen_at).abs() > 0.1 {
            self.scrolled();
        }
        let slash = self.render_slash(window, cx);
        let link = self.render_link(window, cx);
        let capsule = self.render_capsule(window, cx);
        let secret_tip = self.secret_tip(window);
        let menu = self.menu.as_ref().map(|m| m.0.clone());
        let hint = self.is_blank().then(|| orbiterm_base::t("notes.ph.blank"));
        div()
            .id("note-editor")
            .key_context("NoteEditor")
            .track_focus(&self.focus)
            .role(Role::MultilineTextInput)
            .aria_label(self.title())
            .when_some(hint, |d, h| d.aria_placeholder(h))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key_down(ev, window, cx)))
            .on_action(cx.listener(|this, a: &Copy, window, cx| this.edit_menu(a, window, cx)))
            .on_action(cx.listener(|this, a: &Cut, window, cx| this.edit_menu(a, window, cx)))
            .on_action(cx.listener(|this, a: &Paste, window, cx| this.edit_menu(a, window, cx)))
            .on_action(cx.listener(|this, a: &SelectAll, window, cx| this.edit_menu(a, window, cx)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.dropped(paths.paths(), window, cx)))
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(self.family.clone())
            .text_size(px(FONT * u))
            .child(Self::canvas(cx.entity()))
            .children(self.grip_at().filter(|_| self.drag.is_none()).map(|r| {
                let keys = if cfg!(target_os = "macos") { "⌥⇧↑ ⌥⇧↓" } else { "Alt+Shift+↑ ↓" };
                let tip = orbiterm_base::tp("notes.grip.tip", &[("keys", keys)]);
                let at = r.origin - self.area.origin;
                let place = orbiterm_ui::menu::ButtonPlace::default();
                div().id("note-grip").absolute().left(at.x).top(at.y).size(r.size.width).h(r.size.height).child(place.mark()).tooltip(crate::pop::tip_at(place, tip))
            }))
            .children(self.box_tip())
            .children(self.link_tips())
            .children(secret_tip)
            .children(slash)
            .children(link)
            .children(capsule)
            .children(menu)
    }
}
